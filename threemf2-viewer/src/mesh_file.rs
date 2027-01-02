//! Reads STL and OBJ files as packages, so that their objects can be used like those of 3MF files.

use std::collections::HashMap;

use threemf2::model::builder::{ModelBuilder, ObjectId};
use threemf2::model::domain::material::TextureContentType;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2::package::builder::ThreemfPackageBuilder;

use crate::Error;
use crate::error::problem;
use crate::images::{image_extension, simple_name};

/// What kind of file a resource is, judged by its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceFormat {
    /// A 3MF file, or something else that cannot be used.
    Package,
    /// A PNG or JPEG file.
    Image,
    Stl,
    /// Can use a [`CompanionFile`] with materials, and others with their images.
    Obj,
}

/// A file that an OBJ file needs: a list of materials, or an image for one of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionFile {
    pub name: String,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

const STL_HEADER: usize = 84;
const STL_TRIANGLE: usize = 50;

impl ResourceFormat {
    pub fn of(bytes: &[u8]) -> Self {
        if bytes.starts_with(b"PK") {
            return Self::Package;
        }
        if image_extension(bytes).is_some() {
            return Self::Image;
        }
        if binary_stl_count(bytes).is_some() {
            return Self::Stl;
        }
        let start = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
        if start.trim_start().starts_with("solid") && start.contains("facet") {
            return Self::Stl;
        }
        let is = |line: &[u8], word: &[u8]| {
            let line = line.trim_ascii_start();
            line.starts_with(word) && line.get(word.len()).is_some_and(u8::is_ascii_whitespace)
        };
        let mut lines = bytes.split(|byte| *byte == b'\n');
        // The same iterator, as faces come after their vertices
        match lines.any(|line| is(line, b"v")) && lines.any(|line| is(line, b"f")) {
            true => Self::Obj,
            false => Self::Package,
        }
    }

    /// Returns whether files of this kind do not tell the unit of their sizes.
    pub fn needs_unit(self) -> bool {
        matches!(self, Self::Stl | Self::Obj)
    }
}

fn binary_stl_count(bytes: &[u8]) -> Option<usize> {
    let count = bytes.get(STL_HEADER - 4..STL_HEADER)?;
    let count = u32::from_le_bytes(count.try_into().ok()?) as usize;
    let size = count.checked_mul(STL_TRIANGLE)?.checked_add(STL_HEADER)?;
    (size == bytes.len()).then_some(count)
}

/// Returns the name of a file without its extension.
pub(crate) fn file_stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Returns a package with the objects of an STL or OBJ file, and what could not be used of it. An OBJ file with several
/// objects also gets an assembly with all of them, as the last one. The ids only depend on the files.
pub(crate) fn read_mesh_file(
    name: &str,
    bytes: &[u8],
    unit: Unit,
    files: &[CompanionFile],
) -> Result<(ThreemfPackage, Vec<String>), Error> {
    let stem = file_stem(name);
    let mut notes = Vec::new();
    let (shapes, materials) = match ResourceFormat::of(bytes) {
        ResourceFormat::Stl => (vec![read_stl(stem, bytes)?], Vec::new()),
        ResourceFormat::Obj => read_obj(stem, bytes, files, &mut notes)?,
        _ => return problem("this is not an STL or OBJ file"),
    };
    let package = build(stem, unit, shapes, &materials, files, &mut notes)?;
    Ok((package, notes))
}

/// Returns the names of those files that an OBJ file uses.
pub fn list_companions(bytes: &[u8], files: &[CompanionFile]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut used = Vec::new();
    for library in libraries(&text).filter_map(|name| find_file(files, name)) {
        used.push(library.name.clone());
        let materials = read_materials(&String::from_utf8_lossy(&library.bytes));
        let images = materials.iter().filter_map(|m| m.image.as_ref());
        let images = images.filter_map(|name| find_file(files, name));
        used.extend(images.map(|image| image.name.clone()));
    }
    used.sort();
    used.dedup();
    used
}

#[derive(Default)]
struct Shape {
    name: String,
    vertices: Vec<[f64; 3]>,
    /// The vertices by their exact position. Both formats can have the same one several times.
    known: HashMap<[u64; 3], usize>,
    triangles: Vec<Corners>,
}

struct Corners {
    vertices: [usize; 3],
    material: Option<usize>,
    /// The positions in the image.
    image: Option<[[f64; 2]; 3]>,
}

impl Shape {
    fn vertex(&mut self, position: [f64; 3]) -> usize {
        // Zero has two signs
        let key = position.map(|number| (number + 0.0).to_bits());
        *self.known.entry(key).or_insert_with(|| {
            self.vertices.push(position);
            self.vertices.len() - 1
        })
    }

    /// Adds a triangle, unless it is only a line or point, which 3MF does not allow.
    fn add(
        &mut self,
        corners: [[f64; 3]; 3],
        material: Option<usize>,
        image: Option<[[f64; 2]; 3]>,
    ) {
        let vertices = corners.map(|corner| self.vertex(corner));
        let [a, b, c] = vertices;
        if a != b && b != c && c != a {
            self.triangles.push(Corners {
                vertices,
                material,
                image,
            });
        }
    }
}

fn number(text: Option<&str>) -> Result<f64, Error> {
    let number = text.and_then(|text| text.parse().ok());
    let number = number.filter(|number: &f64| number.is_finite());
    number.map_or_else(
        || problem("it is damaged: a number is missing or wrong"),
        Ok,
    )
}

// ---- STL

fn read_stl(name: &str, bytes: &[u8]) -> Result<Shape, Error> {
    let mut shape = Shape {
        name: name.into(),
        ..Default::default()
    };
    if binary_stl_count(bytes).is_some() {
        for triangle in bytes[STL_HEADER..].as_chunks::<STL_TRIANGLE>().0 {
            let mut corners = [[0.0; 3]; 3];
            // The normal comes first
            let numbers = triangle[12..48].as_chunks::<4>().0;
            for (target, bytes) in corners.as_flattened_mut().iter_mut().zip(numbers) {
                let number = f32::from_le_bytes(*bytes);
                if !number.is_finite() {
                    return problem("it is damaged: a number is wrong");
                }
                *target = f64::from(number);
            }
            shape.add(corners, None, None);
        }
        // With the digits that were meant, such as 0.1 and not 0.10000000149011612
        for number in shape.vertices.as_flattened_mut() {
            *number = (*number as f32).to_string().parse().unwrap_or(*number);
        }
        return Ok(shape);
    }
    let text = String::from_utf8_lossy(bytes);
    let mut corners = Vec::new();
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        let word = words.next().unwrap_or_default();
        if word.eq_ignore_ascii_case("vertex") {
            let mut next = || number(words.next());
            corners.push([next()?, next()?, next()?]);
        } else if word.eq_ignore_ascii_case("endloop") {
            let Ok(triangle) = corners.as_slice().try_into() else {
                return problem("it is damaged: a facet is no triangle");
            };
            shape.add(triangle, None, None);
            corners.clear();
        }
    }
    if !corners.is_empty() {
        return problem("it is incomplete");
    }
    Ok(shape)
}

// ---- OBJ

struct Material {
    name: String,
    color: [f64; 3],
    opacity: f64,
    image: Option<String>,
}

/// Returns the names of the files with materials.
fn libraries(text: &str) -> impl Iterator<Item = &str> {
    let names = text.lines().filter_map(|line| {
        let (word, name) = line.trim().split_once(char::is_whitespace)?;
        (word == "mtllib").then(|| name.trim())
    });
    // Each of a list can be a file, but so can one name with spaces
    names.flat_map(|name| match name.matches(".mtl").count() {
        0 | 1 => vec![name],
        _ => name.split_whitespace().collect(),
    })
}

/// Finds a file by its name, without the folder that it had on another computer.
fn find_file<'a>(files: &'a [CompanionFile], name: &str) -> Option<&'a CompanionFile> {
    let short = |name: &str| {
        let name = name.trim().trim_matches('"');
        name.rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    files.iter().find(|file| short(&file.name) == short(name))
}

fn read_materials(text: &str) -> Vec<Material> {
    let mut materials: Vec<Material> = Vec::new();
    for line in text.lines() {
        let Some((word, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        if word == "newmtl" {
            materials.push(Material {
                name: rest.into(),
                color: [0.8; 3],
                opacity: 1.0,
                image: None,
            });
            continue;
        }
        let Some(material) = materials.last_mut() else {
            continue;
        };
        let numbers = rest.split_whitespace().map(|number| number.parse::<f64>());
        let numbers = Vec::from_iter(numbers.map_while(Result::ok));
        match (word, numbers.as_slice()) {
            ("Kd", [red, green, blue, ..]) => material.color = [*red, *green, *blue],
            ("Kd", [gray]) => material.color = [*gray; 3],
            ("d", [opacity]) => material.opacity = *opacity,
            ("Tr", [transparency]) => material.opacity = 1.0 - transparency,
            ("map_Kd", _) => material.image = image_name(rest).map(Into::into),
            _ => {}
        }
    }
    materials
}

/// Returns the name after the options of an image.
fn image_name(text: &str) -> Option<&str> {
    let mut rest = text.trim();
    let split = |text: &str| text.find(char::is_whitespace).unwrap_or(text.len());
    while rest.starts_with('-') {
        let (option, after) = rest.split_at(split(rest));
        let (least, most) = match option {
            "-o" | "-s" | "-t" => (1, 3),
            "-mm" => (2, 2),
            "-blendu" | "-blendv" | "-boost" | "-cc" | "-clamp" | "-bm" | "-imfchan"
            | "-texres" | "-type" => (1, 1),
            // A name can start like this as well
            _ => break,
        };
        rest = after.trim_start();
        for i in 0..most {
            let (value, after) = rest.split_at(split(rest));
            if i >= least && value.parse::<f64>().is_err() {
                break;
            }
            rest = after.trim_start();
        }
    }
    (!rest.is_empty()).then_some(rest)
}

fn read_obj(
    name: &str,
    bytes: &[u8],
    files: &[CompanionFile],
    notes: &mut Vec<String>,
) -> Result<(Vec<Shape>, Vec<Material>), Error> {
    let text = String::from_utf8_lossy(bytes);
    // A line can go on in the next one
    let text = match text.contains("\\\n") || text.contains("\\\r\n") {
        true => text.replace("\\\r\n", " ").replace("\\\n", " ").into(),
        false => text,
    };
    let mut materials = Vec::new();
    for library in libraries(&text) {
        match find_file(files, library) {
            Some(file) => {
                materials.extend(read_materials(&String::from_utf8_lossy(&file.bytes)));
            }
            None => notes.push(format!(
                "its materials are missing. Choose {library} together with it"
            )),
        }
    }
    let names = materials.iter().map(|material| material.name.clone());
    let lookup: HashMap<String, usize> = names.zip(0..).collect();

    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut shapes = vec![Shape {
        name: name.into(),
        ..Default::default()
    }];
    let mut material = None;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                let mut next = || number(words.next());
                vertices.push([next()?, next()?, next()?]);
            }
            Some("vt") => {
                let u = number(words.next())?;
                // Images with a single row need no second one
                points.push([u, words.next().map_or(Ok(0.0), |v| number(Some(v)))?]);
            }
            Some("o") => {
                let name = line[1..].trim();
                shapes.push(Shape {
                    name: if name.is_empty() { "Object" } else { name }.into(),
                    ..Default::default()
                });
            }
            Some("usemtl") => material = lookup.get(line["usemtl".len()..].trim()).copied(),
            Some("f") => {
                let Some(shape) = shapes.last_mut() else {
                    continue;
                };
                let mut corners = Vec::new();
                let mut image = Vec::new();
                for word in words {
                    let mut indices = word.split('/');
                    corners.push(find(&vertices, indices.next().unwrap_or_default())?);
                    if let Some(point) = indices.next().filter(|index| !index.is_empty()) {
                        image.push(find(&points, point)?);
                    }
                }
                let has_image = image.len() == corners.len();
                for triangle in triangulate(&corners) {
                    let image = has_image.then(|| triangle.map(|i| image[i]));
                    shape.add(triangle.map(|i| corners[i]), material, image);
                }
            }
            _ => {}
        }
    }
    shapes.retain(|shape| !shape.triangles.is_empty());
    Ok((shapes, materials))
}

/// Returns an entry by its number in an OBJ file, which starts at 1, or counts back from the last one.
fn find<T: Copy>(entries: &[T], number: &str) -> Result<T, Error> {
    let index = match number.parse::<i64>() {
        Ok(number @ 1..) => usize::try_from(number - 1).ok(),
        Ok(0) | Err(_) => None,
        Ok(number) => entries.len().checked_sub(number.unsigned_abs() as usize),
    };
    let entry = index.and_then(|index| entries.get(index)).copied();
    entry.map_or_else(
        || problem("it is damaged: a face uses something that is not there"),
        Ok,
    )
}

/// Splits a polygon into triangles, also if it has corners that point inwards.
fn triangulate(corners: &[[f64; 3]]) -> Vec<[usize; 3]> {
    let count = corners.len();
    if count < 3 {
        return Vec::new();
    }
    // The direction that the polygon faces, which is also right for one that is not flat
    let mut normal = [0.0; 3];
    for i in 0..count {
        let (a, b) = (corners[i], corners[(i + 1) % count]);
        for (axis, sum) in normal.iter_mut().enumerate() {
            let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
            *sum += (a[next] - b[next]) * (a[last] + b[last]);
        }
    }
    // Looks along the axis that it faces most
    let axis = (0..3).max_by(|a, b| normal[*a].abs().total_cmp(&normal[*b].abs()));
    let axis = axis.unwrap_or(0);
    let sign = if normal[axis] < 0.0 { -1.0 } else { 1.0 };
    let flat = |i: usize| [corners[i][(axis + 1) % 3], corners[i][(axis + 2) % 3]];
    let turn = |a: usize, b: usize, c: usize| {
        let [a, b, c] = [a, b, c].map(flat);
        sign * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
    };
    let mut left = Vec::from_iter(0..count);
    let mut triangles = Vec::with_capacity(count - 2);
    while left.len() > 3 {
        let len = left.len();
        let at = |i: usize| [left[(i + len - 1) % len], left[i], left[(i + 1) % len]];
        let is_ear = |i: &usize| {
            let [a, b, c] = at(*i);
            turn(a, b, c) > 0.0
                && left.iter().all(|other| {
                    let is_corner = [a, b, c].iter().any(|i| corners[*i] == corners[*other]);
                    let is_inside = turn(a, b, *other) >= 0.0
                        && turn(b, c, *other) >= 0.0
                        && turn(c, a, *other) >= 0.0;
                    is_corner || !is_inside
                })
        };
        // A polygon that crosses itself may have none. The second corner keeps a normal one the same as a fan
        let ear = (1..len).chain([0]).find(is_ear).unwrap_or(1);
        triangles.push(at(ear));
        left.remove(ear);
    }
    triangles.push([left[0], left[1], left[2]]);
    triangles
}

// ---- The package

/// What a material has become.
struct Colors {
    /// The position in the group of plain colors.
    index: u32,
    /// The texture, and the group with positions in it as well as its entries.
    texture: Option<ResourceId>,
}

/// Positions in an image, and where each of them is in the list.
type ImagePoints = (Vec<(f64, f64)>, HashMap<[u64; 2], u32>);

fn build(
    stem: &str,
    unit: Unit,
    shapes: Vec<Shape>,
    materials: &[Material],
    files: &[CompanionFile],
    notes: &mut Vec<String>,
) -> Result<ThreemfPackage, Error> {
    if shapes.iter().all(|shape| shape.triangles.is_empty()) {
        return problem("it has no triangles");
    }
    let failed = |error: &dyn std::fmt::Display| Error::InvalidEdit(error.to_string());
    let mut model = ModelBuilder::new(unit, true);
    let mut package = ThreemfPackageBuilder::new();

    let all = || shapes.iter().flat_map(|shape| &shape.triangles);
    let has_plain = all().any(|triangle| triangle.material.is_none());
    let mut used = Vec::from_iter(all().filter_map(|triangle| triangle.material));
    used.sort_unstable();
    used.dedup();
    let mut colors: HashMap<Option<usize>, Colors> = HashMap::new();
    let mut group = 0;
    if !used.is_empty() {
        group = model.add_base_materials(|group| {
            for (index, used) in (0..).zip(&used) {
                let material = &materials[*used];
                group.add_base(&material.name, &material.color());
                let texture = None;
                colors.insert(Some(*used), Colors { index, texture });
            }
            // As an object with colors has some everywhere
            if has_plain {
                group.add_base("No material", "#CCCCCC");
                let index = used.len() as u32;
                let texture = None;
                colors.insert(None, Colors { index, texture });
            }
        });
    }
    let mut textures: HashMap<&str, ResourceId> = HashMap::new();
    let mut paths = Vec::new();
    for used in &used {
        let material = &materials[*used];
        let Some(name) = &material.image else {
            continue;
        };
        let Some(file) = find_file(files, name) else {
            notes.push(format!(
                "the image of {} is missing. Choose {name} together with it",
                material.name
            ));
            continue;
        };
        let texture = match textures.get(file.name.as_str()) {
            Some(texture) => *texture,
            None => {
                let Some(extension) = image_extension(&file.bytes) else {
                    notes.push(format!("{} is not a PNG or JPEG file", file.name));
                    continue;
                };
                let name = simple_name(&file.name);
                let mut path = format!("/3D/Textures/{name}.{extension}");
                if paths.contains(&path.to_ascii_lowercase()) {
                    path = format!("/3D/Textures/{name}-{}.{extension}", paths.len());
                }
                paths.push(path.to_ascii_lowercase());
                let (kind, text) = match extension {
                    "png" => (TextureContentType::Png, "image/png"),
                    _ => (TextureContentType::Jpeg, "image/jpeg"),
                };
                let texture = model.add_texture2d(|texture| {
                    texture.path(&path)?.content_type(kind);
                    Ok(())
                });
                let texture = texture.map_err(|error| failed(&error))?;
                let added = package.add_unknown_opc_part(&path, text, file.bytes.to_vec());
                added.map_err(|error| failed(&error))?;
                textures.insert(&file.name, texture);
                texture
            }
        };
        if let Some(colors) = colors.get_mut(&Some(*used)) {
            colors.texture = Some(texture);
        }
    }

    let mut objects: Vec<ObjectId> = Vec::new();
    for shape in &shapes {
        // The positions in the image for each texture
        let mut groups: HashMap<ResourceId, ImagePoints> = HashMap::new();
        let mut order = Vec::new();
        // The texture of each triangle, and its entries in the group for it
        let mut entries = Vec::new();
        for triangle in &shape.triangles {
            let texture = colors.get(&triangle.material).and_then(|c| c.texture);
            entries.push(texture.zip(triangle.image).map(|(texture, image)| {
                let (points, known) = groups.entry(texture).or_insert_with(|| {
                    order.push(texture);
                    Default::default()
                });
                let indices = image.map(|[u, v]| {
                    *known.entry([u.to_bits(), v.to_bits()]).or_insert_with(|| {
                        points.push((u, v));
                        points.len() as u32 - 1
                    })
                });
                (texture, indices)
            }));
        }
        let mut ids = HashMap::new();
        for texture in order {
            let id = model.add_texture2d_group(|group| {
                group.texid(texture).add_tex_coords(&groups[&texture].0);
            });
            ids.insert(texture, id.map_err(|error| failed(&error))?);
        }

        let object = model.add_mesh_object(|mesh| {
            mesh.name(&shape.name).add_vertices(&shape.vertices);
            let has_colors = shape.triangles.iter().any(|t| t.material.is_some());
            for (i, (triangle, entry)) in shape.triangles.iter().zip(&entries).enumerate() {
                let Some(colors) = colors.get(&triangle.material).filter(|_| has_colors) else {
                    mesh.add_triangle(&triangle.vertices);
                    continue;
                };
                let (group, indices) = match entry {
                    Some((texture, indices)) => (ids[texture], *indices),
                    None => (group, [colors.index; 3]),
                };
                if i == 0 {
                    mesh.pid(group).pindex(indices[0]);
                }
                let [a, b, c] = indices.map(OptionalResourceIndex::new);
                let group = OptionalResourceId::new(group);
                mesh.add_triangle_with_properties(&triangle.vertices, a, b, c, group);
            }
            Ok(())
        });
        objects.push(object.map_err(|error| failed(&error))?);
    }
    if objects.len() > 1 {
        let all = model.add_components_object(|all| {
            all.name(stem);
            for object in &objects {
                all.add_component(*object);
            }
            Ok(())
        });
        objects.push(all.map_err(|error| failed(&error))?);
    }
    model.add_build(None).map_err(|error| failed(&error))?;
    package.set_root_model(model.build().map_err(|error| failed(&error))?);
    package.build().map_err(|error| failed(&error))
}

impl Material {
    /// Returns the color as in 3MF files.
    fn color(&self) -> String {
        let byte = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [red, green, blue] = self.color.map(byte);
        match byte(self.opacity) {
            255 => format!("#{red:02X}{green:02X}{blue:02X}"),
            opacity => format!("#{red:02X}{green:02X}{blue:02X}{opacity:02X}"),
        }
    }
}
