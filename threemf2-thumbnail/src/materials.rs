//! The colors that the resources of a model give to its objects (Materials extension).
//!
//! Colors never make a thumbnail fail: whatever refers to missing or damaged resources has no color
//! of its own, and is drawn with the one of the configuration.

use std::collections::HashMap;
use std::sync::Arc;

use glam::{Vec3, Vec4, Vec4Swizzles};
use threemf2::model::domain::beamlattice::{Ball, Beam, BeamLattice};
use threemf2::model::domain::material::{BlendMethod, CompositeMaterials, MultiProperties};
use threemf2::model::domain::mesh::{Mesh, Triangle};
use threemf2::model::domain::object::Object;
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::types::{
    Color, OptionalResourceId, OptionalResourceIndex, PathResource, ResourceId,
};

use crate::rgba::Rgba;
use crate::texture::Texture;

/// The property groups of a model part.
#[derive(Debug, Default)]
pub struct Palette {
    groups: Vec<Group>,
    /// Position in `groups` by id.
    by_id: HashMap<ResourceId, u32>,
}

#[derive(Debug)]
pub enum Group {
    /// Colors in sRGB. An entry without a valid color is `None`.
    Colors {
        colors: Vec<Option<Vec4>>,
        kind: ColorKind,
    },
    Texture {
        texture: Texture,
        coordinates: Vec<[f32; 2]>,
    },
    Multi {
        /// The groups on top of each other, from the bottom up. `None` for a missing group.
        layers: Vec<Option<u32>>,
        /// How each layer but the first is blended with those below.
        blend_methods: Vec<BlendMethod>,
        /// For every entry, the index in each layer.
        indices: Vec<Vec<u32>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorKind {
    /// Base materials, which do not form gradients.
    BaseMaterials,
    CompositeMaterials,
    Colors,
}

/// The properties of a triangle, beam or ball: an entry of a group for each corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint {
    /// Position of the group in the palette. `None` if there are no properties.
    pub group: Option<u32>,
    pub indices: [u32; 3],
}

/// What applies to everything without properties of its own.
#[derive(Debug, Clone, Copy)]
struct Defaults {
    pid: Option<ResourceId>,
    index: Option<u32>,
}

impl Palette {
    /// Collects the groups of a model part, or returns `None` if there are none.
    ///
    /// `load` returns the bytes of a texture.
    pub fn new(
        resources: &Resources,
        load: impl Fn(&PathResource) -> Option<Vec<u8>>,
    ) -> Option<Self> {
        let mut palette = Self::default();

        for materials in &resources.basematerials {
            let color = |hex: &str| Color::from_hex(hex.trim()).map(to_vec4);
            let colors = materials.base.iter().map(|base| color(&base.displaycolor));
            palette.add_colors(materials.id, colors.collect(), ColorKind::BaseMaterials);
        }
        for group in &resources.colorgroup {
            let colors = group.color.iter().map(|entry| Some(to_vec4(entry.color)));
            palette.add_colors(group.id, colors.collect(), ColorKind::Colors);
        }
        for group in &resources.compositematerials {
            let colors = palette.mix_composites(group);
            palette.add_colors(group.id, colors, ColorKind::CompositeMaterials);
        }
        for group in &resources.texture2dgroup {
            let texture = resources.texture2d.iter().find(|t| t.id == group.texid);
            let Some((texture, bytes)) = texture.and_then(|t| Some((t, load(&t.path)?))) else {
                continue;
            };
            let coordinates = group
                .tex2coord
                .iter()
                .map(|coordinate| [coordinate.u.value() as f32, coordinate.v.value() as f32])
                .collect();
            let texture = Texture::new(texture, bytes);
            palette.add(
                group.id,
                Group::Texture {
                    texture,
                    coordinates,
                },
            );
        }
        // The images of displacements are drawn like textures
        for group in &resources.disp2dgroup {
            let image = resources
                .displacement2d
                .iter()
                .find(|image| image.id == group.dispid);
            let Some((image, bytes)) = image.and_then(|i| Some((i, load(&i.path)?))) else {
                continue;
            };
            let coordinates = group
                .disp2dcoord
                .iter()
                .map(|coordinate| [coordinate.u.value() as f32, coordinate.v.value() as f32])
                .collect();
            let texture = Texture::of_displacement(image, bytes);
            palette.add(
                group.id,
                Group::Texture {
                    texture,
                    coordinates,
                },
            );
        }
        // Last, as they refer to the other groups and never to each other
        let multi: Vec<_> = resources
            .multiproperties
            .iter()
            .map(|group| (group.id, palette.multi(group)))
            .collect();
        for (id, group) in multi {
            palette.add(id, group);
        }

        (!palette.groups.is_empty()).then_some(palette)
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Returns true if there is a group with this id.
    pub fn contains(&self, id: ResourceId) -> bool {
        self.by_id.contains_key(&id)
    }

    fn add(&mut self, id: ResourceId, group: Group) {
        self.by_id.insert(id, self.groups.len() as u32);
        self.groups.push(group);
    }

    fn add_colors(&mut self, id: ResourceId, colors: Vec<Option<Vec4>>, kind: ColorKind) {
        self.add(id, Group::Colors { colors, kind });
    }

    /// Mixes the display colors of the base materials in linear space.
    fn mix_composites(&self, group: &CompositeMaterials) -> Vec<Option<Vec4>> {
        let base = match self.by_id.get(&group.matid) {
            Some(&base) => match &self.groups[base as usize] {
                Group::Colors { colors, .. } => colors.as_slice(),
                _ => &[],
            },
            None => &[],
        };
        let constituents: Option<Vec<Vec3>> = group
            .matindices
            .iter()
            .map(|&index| Some(to_linear((*base.get(index as usize)?)?)))
            .collect();

        let mix = |values: Vec<f32>| {
            let constituents = constituents.as_ref().filter(|c| !c.is_empty())?;
            let value = |i: usize| values.get(i).copied().unwrap_or(0.0).max(0.0);
            let sum: f32 = (0..constituents.len()).map(value).sum();
            let color: Vec3 = constituents
                .iter()
                .enumerate()
                .map(|(i, color)| {
                    let share = if sum > 0.0 {
                        value(i) / sum
                    } else {
                        1.0 / constituents.len() as f32
                    };
                    *color * share
                })
                .sum();
            Some(to_srgb(color).extend(1.0))
        };
        group
            .composite
            .iter()
            .map(|composite| mix(composite.values.iter().map(|v| v.value() as f32).collect()))
            .collect()
    }

    fn multi(&self, group: &MultiProperties) -> Group {
        Group::Multi {
            layers: group
                .pids
                .iter()
                .map(|pid| self.by_id.get(pid).copied())
                .collect(),
            blend_methods: group
                .blendmethods
                .iter()
                .flat_map(|methods| methods.split_whitespace())
                .map(|method| BlendMethod::from(method.to_string()))
                .collect(),
            indices: group
                .multi
                .iter()
                .map(|multi| multi.pindices.iter().copied().collect())
                .collect(),
        }
    }

    /// Returns the properties for the given corners. Without a first one the defaults apply, and
    /// without the others the first one applies to all corners.
    fn paint(
        &self,
        defaults: Defaults,
        pid: OptionalResourceId,
        corners: [OptionalResourceIndex; 3],
    ) -> Paint {
        let [first, second, third] = corners.map(|corner| corner.get());
        let (pid, indices) = match (first, second, third) {
            (Some(a), Some(b), Some(c)) => (pid.get().or(defaults.pid), [a, b, c]),
            (Some(a), ..) => (pid.get().or(defaults.pid), [a; 3]),
            (None, ..) => (defaults.pid, [defaults.index.unwrap_or(0); 3]),
        };
        Paint {
            group: pid.and_then(|pid| self.by_id.get(&pid).copied()),
            indices,
        }
    }

    /// Returns the color at a point between the corners.
    fn color(&self, paint: Paint, weights: [f32; 3], pixel_area: f32) -> Option<Rgba> {
        let group = &self.groups[paint.group? as usize];
        let color = self.sample(group, paint.indices, weights, pixel_area)?;
        let [r, g, b] = color
            .xyz()
            .to_array()
            .map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8);
        Some(Rgba([r, g, b, 255]))
    }

    /// Returns the color of a group in sRGB, with its alpha.
    ///
    /// `pixel_area` is the area of the whole triangle in pixels, to find how large the texels are.
    fn sample(
        &self,
        group: &Group,
        indices: [u32; 3],
        weights: [f32; 3],
        pixel_area: f32,
    ) -> Option<Vec4> {
        match group {
            Group::Colors { colors, kind } => {
                let color = |corner: usize| *colors.get(indices[corner] as usize)?;
                if *kind == ColorKind::BaseMaterials {
                    return color(0);
                }
                Some(color(0)? * weights[0] + color(1)? * weights[1] + color(2)? * weights[2])
            }
            Group::Texture {
                texture,
                coordinates,
            } => {
                let corner = |i: usize| {
                    let [u, v] = *coordinates.get(indices[i] as usize)?;
                    Some(glam::Vec2::new(u, v))
                };
                let (a, b, c) = (corner(0)?, corner(1)?, corner(2)?);
                let area = 0.5 * (b - a).perp_dot(c - a).abs();
                let position = a * weights[0] + b * weights[1] + c * weights[2];
                texture.sample(position, area / pixel_area)
            }
            Group::Multi {
                layers,
                blend_methods,
                indices: entries,
            } => {
                let entry = |corner: usize| entries.get(indices[corner] as usize);
                let entries = [entry(0)?, entry(1)?, entry(2)?];
                let layer = |i: usize| {
                    let group = &self.groups[(*layers.get(i)?)? as usize];
                    // Indices that are left out are 0
                    let indices = entries.map(|entry| entry.get(i).copied().unwrap_or(0));
                    let color = self.sample(group, indices, weights, pixel_area)?;
                    Some((to_linear(color), color.w.clamp(0.0, 1.0)))
                };

                let bottom = layer(0)?.0;
                let bottom_group = &self.groups[layers[0]? as usize];
                let has_material = matches!(
                    bottom_group,
                    Group::Colors { kind, .. } if *kind != ColorKind::Colors
                );
                // The layers above a material are blended first, and then cover it
                let (mut color, mut alpha, next) = if has_material && layers.len() > 1 {
                    let (color, alpha) = layer(1)?;
                    (color, alpha, 2)
                } else {
                    (bottom, 1.0, 1)
                };
                for i in next..layers.len() {
                    let (new_color, new_alpha) = layer(i)?;
                    match blend_methods.get(i - 1).unwrap_or(&BlendMethod::Mix) {
                        BlendMethod::Mix => {
                            color = new_color * new_alpha + color * (1.0 - new_alpha);
                            alpha = new_alpha + alpha * (1.0 - new_alpha);
                        }
                        BlendMethod::Multiply => {
                            color *= new_color;
                            alpha *= new_alpha;
                        }
                    }
                }
                Some(to_srgb(color * alpha + bottom * (1.0 - alpha)).extend(1.0))
            }
        }
    }
}

fn to_vec4(color: Color) -> Vec4 {
    let Color { r, g, b, a } = color;
    Vec4::from_array([r, g, b, a].map(f32::from)) / 255.0
}

/// Converts from sRGB. Leaves the alpha out.
fn to_linear(color: Vec4) -> Vec3 {
    color.xyz().map(srgb_to_linear)
}

fn to_srgb(color: Vec3) -> Vec3 {
    color.map(linear_to_srgb)
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// The colors of the triangles of a mesh object.
#[derive(Debug)]
pub struct MeshPaint {
    palette: Arc<Palette>,
    default: Paint,
    /// Empty if all triangles have the default.
    triangles: Vec<Paint>,
}

impl MeshPaint {
    /// Returns `None` if nothing in the mesh has properties.
    pub fn new(palette: &Arc<Palette>, object: &Object, mesh: &Mesh) -> Option<Self> {
        let defaults = Defaults::of_object(object);
        let none = OptionalResourceIndex::none;
        let mut default = palette.paint(defaults, object.pid, [none(), none(), none()]);

        let paint = |t: &Triangle| palette.paint(defaults, t.pid, [t.p1, t.p2, t.p3]);
        let mut triangles = Vec::new();
        if mesh.triangles.triangle.iter().any(|t| t.p1.get().is_some()) {
            triangles = mesh.triangles.triangle.iter().map(paint).collect();
        }
        // Many files repeat the same color for every triangle
        if let Some(&first) = triangles.first()
            && first.indices == [first.indices[0]; 3]
            && triangles.iter().all(|paint| *paint == first)
        {
            default = first;
            triangles = Vec::new();
        }

        if triangles.is_empty() && default.group.is_none() {
            return None;
        }
        Some(Self {
            palette: palette.clone(),
            default,
            triangles,
        })
    }

    /// Returns true if all triangles have the same color, which is then [`Self::default_color`].
    pub fn is_uniform(&self) -> bool {
        self.triangles.is_empty()
    }

    pub fn default_color(&self) -> Option<Rgba> {
        self.palette
            .color(self.default, [1.0, 0.0, 0.0], f32::INFINITY)
    }

    pub fn palette(&self) -> &Arc<Palette> {
        &self.palette
    }

    /// Returns the properties of a triangle.
    pub fn triangle(&self, triangle: usize) -> Paint {
        *self.triangles.get(triangle).unwrap_or(&self.default)
    }

    /// Returns the color at a point of a triangle, given by the weights of its corners.
    /// `pixel_area` is the area of the triangle on the screen, infinite if unknown.
    pub fn color(&self, triangle: usize, weights: [f32; 3], pixel_area: f32) -> Option<Rgba> {
        self.palette
            .color(self.triangle(triangle), weights, pixel_area)
    }
}

/// Finds the colors of the beams and balls of a beam lattice.
#[derive(Debug, Clone)]
pub struct LatticePalette {
    palette: Arc<Palette>,
    defaults: Defaults,
}

/// The color of a beam or ball.
#[derive(Debug, Clone, Copy)]
pub struct LatticePaint(pub Paint);

impl LatticePalette {
    pub fn new(palette: &Arc<Palette>, object: &Object, lattice: &BeamLattice) -> Self {
        let object = Defaults::of_object(object);
        Self {
            palette: palette.clone(),
            defaults: Defaults {
                pid: lattice.pid.get().or(object.pid),
                index: lattice.pindex.get().or(object.index),
            },
        }
    }

    pub fn palette(&self) -> &Arc<Palette> {
        &self.palette
    }

    pub fn beam(&self, beam: &Beam) -> LatticePaint {
        // The last corner stands for the second end as well, and is not used
        let second = if beam.p2.get().is_some() {
            beam.p2
        } else {
            beam.p1
        };
        let corners = [beam.p1, second, second];
        LatticePaint(self.palette.paint(self.defaults, beam.pid, corners))
    }

    /// Returns the color of a ball, or the default one if the ball is not listed in the lattice.
    pub fn ball(&self, ball: Option<&Ball>) -> LatticePaint {
        let none = (OptionalResourceId::none(), OptionalResourceIndex::none());
        let (pid, p) = ball.map_or(none, |ball| (ball.pid, ball.p));
        LatticePaint(self.palette.paint(self.defaults, pid, [p, p, p]))
    }

    /// Returns the color of a beam at a position from 0, its start, to 1, its end.
    pub fn color(&self, paint: LatticePaint, position: f32) -> Option<Rgba> {
        self.palette
            .color(paint.0, [1.0 - position, position, 0.0], f32::INFINITY)
    }
}

impl Defaults {
    fn of_object(object: &Object) -> Self {
        Self {
            pid: object.pid.get(),
            index: object.pindex.get(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use pretty_assertions::assert_eq;
    use threemf2::model::builder::{ModelBuilder, ObjectId};
    use threemf2::model::domain::beamlattice::{BallMode, ClippingMode};
    use threemf2::model::domain::boolean::BooleanOperation;
    use threemf2::model::domain::material::TextureContentType;
    use threemf2::model::domain::model::Model;
    use threemf2::package::ThreemfPackage;
    use threemf2::package::builder::ThreemfPackageBuilder;

    use super::*;
    use crate::implicit::ImplicitSurface;
    use crate::scene::Scene;
    use crate::test_util::{add_boolean, add_mesh, build_model, cuboid, root_model};
    use crate::{ThumbnailConfig, ThumbnailGenerator};

    const RED: Rgba = Rgba([255, 0, 0, 255]);
    const GREEN: Rgba = Rgba([0, 255, 0, 255]);
    const BLUE: Rgba = Rgba([0, 0, 255, 255]);
    const TEXTURE: &str = "/3D/Textures/a.png";

    fn some(index: u32) -> OptionalResourceIndex {
        OptionalResourceIndex::new(index)
    }

    fn id(id: u32) -> OptionalResourceId {
        OptionalResourceId::new(id)
    }

    fn add_colors(model: &mut ModelBuilder, colors: &[&str]) -> ResourceId {
        model.add_color_group(|group| {
            for hex in colors {
                group.add_color(Color::from_hex(hex).unwrap());
            }
        })
    }

    fn add_multi(
        model: &mut ModelBuilder,
        pids: &[u32],
        methods: Option<&str>,
        rows: &[&[u32]],
    ) -> ResourceId {
        model
            .add_multi_properties(|group| {
                group.pids(pids);
                if let Some(methods) = methods {
                    group.blendmethods_raw(methods);
                }
                for row in rows {
                    group.add_multi(row);
                }
            })
            .unwrap()
    }

    /// Starts a model with base materials 1 (red, blue, an invalid color), colors 2 (red, green,
    /// blue and half transparent white), composites 3 of the base materials and the texture
    /// coordinates 4 of the texture 5.
    fn painted_model() -> ModelBuilder {
        let mut model = root_model();
        let materials = model.add_base_materials(|materials| {
            for color in ["#FF0000", "#0000FFFF", "blue"] {
                materials.add_base("material", color);
            }
        });
        let colors = add_colors(&mut model, &["#FF0000", "#00FF00", "#0000FF", "#FFFFFF80"]);
        let composites = model
            .add_composite_materials(|composites| {
                composites
                    .matid(materials)
                    .matindices(&[0, 1])
                    .add_composite(&[2.0, 0.0])
                    .add_composite(&[0.0, 0.0])
                    .add_composite(&[]);
            })
            .unwrap();
        let coordinates = model
            .add_texture2d_group(|group| {
                group
                    .texid(5)
                    .add_tex_coords(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
            })
            .unwrap();
        let texture = model
            .add_texture2d(|texture| {
                texture.path(TEXTURE)?.content_type(TextureContentType::Png);
                Ok(())
            })
            .unwrap();
        let ids = [materials, colors, composites, coordinates, texture];
        assert_eq!(ids, [1, 2, 3, 4, 5]);
        model
    }

    fn resources() -> Resources {
        build_model(painted_model(), &[]).resources
    }

    /// Red and green above blue and white, in blocks of 32 pixels.
    fn image() -> Vec<u8> {
        let image = image::RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba(match (x < 32, y < 32) {
                (true, true) => RED.0,
                (false, true) => GREEN.0,
                (true, false) => BLUE.0,
                (false, false) => [255; 4],
            })
        });
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn palette(resources: &Resources) -> Arc<Palette> {
        Arc::new(Palette::new(resources, |_| Some(image())).unwrap())
    }

    /// Returns the color of a triangle without defaults.
    fn color(palette: &Palette, pid: u32, corners: [u32; 3], weights: [f32; 3]) -> Option<Rgba> {
        let none = Defaults {
            pid: None,
            index: None,
        };
        let paint = palette.paint(none, id(pid), corners.map(some));
        palette.color(paint, weights, f32::INFINITY)
    }

    const MIDDLE: [f32; 3] = [0.5, 0.5, 0.0];

    #[test]
    fn test_gradients() {
        let palette = palette(&resources());
        // Colors are interpolated in sRGB, and are opaque on their own
        let purple = Rgba([128, 0, 128, 255]);
        assert_eq!(color(&palette, 2, [0, 2, 1], MIDDLE), Some(purple));
        let white = Rgba([255; 4]);
        assert_eq!(color(&palette, 2, [3, 3, 3], MIDDLE), Some(white));
        // Base materials have none
        assert_eq!(color(&palette, 1, [0, 1, 1], MIDDLE), Some(RED));
        // Texture coordinates are interpolated, not the colors of the corners
        let below = [0.75, 0.0, 0.25];
        assert_eq!(color(&palette, 4, [0, 0, 2], below), Some(BLUE));
    }

    #[test]
    fn test_missing_colors_are_none() {
        let palette = palette(&resources());
        for (pid, index) in [(1, 2), (1, 3), (2, 4), (3, 3), (4, 4), (9, 0)] {
            assert_eq!(
                color(&palette, pid, [index; 3], MIDDLE),
                None,
                "{pid} {index}"
            );
        }
        assert_eq!(color(&palette, 2, [0, 9, 0], MIDDLE), None);

        assert!(Palette::new(&build_model(root_model(), &[]).resources, |_| None).is_none());
        // A missing or damaged image leaves the other groups alone
        for bytes in [None, Some(vec![1, 2, 3])] {
            let palette = Palette::new(&resources(), |_| bytes.clone()).unwrap();
            assert_eq!(color(&palette, 4, [0; 3], MIDDLE), None);
            assert_eq!(color(&palette, 2, [1; 3], MIDDLE), Some(GREEN));
        }
    }

    #[test]
    fn test_composites_mix_display_colors() {
        let palette = palette(&resources());
        // Half the light of red and blue each is 188 in sRGB
        let mixed = Some(Rgba([188, 0, 188, 255]));
        assert_eq!(color(&palette, 3, [0; 3], MIDDLE), Some(RED));
        assert_eq!(color(&palette, 3, [1; 3], MIDDLE), mixed);
        assert_eq!(color(&palette, 3, [2; 3], MIDDLE), mixed);
    }

    #[test]
    fn test_multi_properties_blend_layers() {
        let mut model = painted_model();
        let half = "#FFFFFF80";
        let white = add_colors(&mut model, &[half, "#00FF0000"]);
        let pink = add_colors(&mut model, &["#FF00FF", half]);
        let mut multi =
            |pids: &[u32], methods, rows: &[&[u32]]| add_multi(&mut model, pids, methods, rows);
        // Colors above a material cover it as far as they are opaque
        let covered = multi(&[1, white], None, &[&[0, 0], &[0, 1], &[1]]);
        // The lowest layer is opaque
        let opaque = multi(&[white, pink], Some("multiply"), &[&[0, 0], &[0, 1, 99]]);
        // The first method belongs to the layer above the material, which is only covered
        let methods = Some("mix multiply");
        let three_layers = multi(&[1, pink, 2], methods, &[&[1, 0, 0], &[1, 0, 2]]);
        let missing_layer = multi(&[1, 99], None, &[&[0, 0]]);
        let nested = multi(&[covered, 2], None, &[&[0, 0]]);
        let single = multi(&[1], None, &[&[1]]);
        let no_layers = multi(&[1], None, &[&[]]);

        let mut resources = build_model(model, &[]).resources;
        // The builder does not allow a group without layers
        resources.multiproperties.last_mut().unwrap().pids = vec![].into();
        let palette = palette(&resources);
        let entry = |pid, index| color(&palette, pid, [index; 3], MIDDLE);

        // White covers 128 / 255 of the light
        let pale_red = Some(Rgba([255, 188, 188, 255]));
        assert_eq!(entry(covered, 0), pale_red);
        assert_eq!(entry(covered, 1), Some(RED));
        // The index that is left out is 0
        assert_eq!(entry(covered, 2), Some(Rgba([188, 188, 255, 255])));
        assert_eq!(entry(opaque, 0), Some(Rgba([255, 0, 255, 255])));
        assert_eq!(entry(opaque, 1), Some(Rgba([255; 4])));
        assert_eq!(entry(three_layers, 0), Some(RED));
        assert_eq!(entry(three_layers, 1), Some(BLUE));
        assert_eq!(entry(single, 0), Some(BLUE));
        for pid in [missing_layer, nested, no_layers] {
            assert_eq!(entry(pid, 0), None, "{pid}");
        }
    }

    #[test]
    fn test_triangles_override_the_object() {
        type Properties = ([Option<u32>; 3], Option<u32>);
        let palette = palette(&resources());
        let cube = cuboid([0.0; 3], [1.0; 3]);
        // Paints the cube, whose object has a color of its own if `pid` is given
        let paint = |pid: Option<u32>, properties: &dyn Fn(usize) -> Properties| {
            let mut model = root_model();
            model
                .add_mesh_object(|object| {
                    if let Some(pid) = pid {
                        object.pid(pid);
                    }
                    object.pindex(2).add_vertices(&cube.vertices);
                    for (i, triangle) in cube.triangles.iter().enumerate() {
                        let (corners, pid) = properties(i);
                        let [p1, p2, p3] = corners.map(OptionalResourceIndex::from);
                        object.add_triangle_with_properties(
                            triangle,
                            p1,
                            p2,
                            p3,
                            pid.map_or(OptionalResourceId::none(), id),
                        );
                    }
                    Ok(())
                })
                .unwrap();
            let object = build_model(model, &[]).resources.object.remove(0);
            MeshPaint::new(&palette, &object, object.get_mesh().unwrap())
        };

        let mixed = paint(Some(2), &|triangle| match triangle {
            1 => ([Some(1), None, None], None),
            // Without p1, the triangle has the properties of the object
            2 => ([None; 3], Some(1)),
            3 => ([Some(1), None, None], Some(1)),
            // Without p3, p1 applies to the whole triangle
            4 => ([Some(0), Some(1), None], None),
            _ => ([None; 3], None),
        })
        .unwrap();
        assert!(!mixed.is_uniform());
        let color = |triangle| mixed.color(triangle, MIDDLE, 1.0).unwrap();
        let colors: Vec<_> = (0..5).map(color).collect();
        assert_eq!(colors, [BLUE, GREEN, BLUE, BLUE, RED]);

        // The same color everywhere is recognized
        let uniform = paint(Some(2), &|_| ([Some(1); 3], Some(2))).unwrap();
        assert!(uniform.is_uniform());
        assert_eq!(uniform.default_color(), Some(GREEN));

        assert!(paint(None, &|_| ([None; 3], None)).is_none());
    }

    /// Adds a cube with a face of texture, one with a gradient and others with single colors.
    fn add_painted_cube(model: &mut ModelBuilder) -> ObjectId {
        let cube = cuboid([0.0; 3], [10.0; 3]);
        add_mesh(model, |mesh| {
            mesh.add_vertices(&cube.vertices);
            for (i, triangle) in cube.triangles.iter().enumerate() {
                let (pid, corners) = match i {
                    // The corners of a side are 0, 1, 2 and 0, 2, 3 in its rectangle
                    4 | 6 | 8 | 10 => (4, [0, 1, 2]),
                    5 | 7 | 9 | 11 => (4, [0, 2, 3]),
                    2 => (2, [0, 1, 2]),
                    3 => (2, [0, 2, 2]),
                    _ => (1, [0; 3]),
                };
                let [p1, p2, p3] = corners.map(some);
                mesh.add_triangle_with_properties(triangle, p1, p2, p3, id(pid));
            }
        })
    }

    fn painted_cube() -> Model {
        let mut model = painted_model();
        let cube = add_painted_cube(&mut model);
        build_model(model, &[cube])
    }

    fn package(root: Model) -> ThreemfPackage {
        let mut package = ThreemfPackageBuilder::new();
        package.set_root_model(root);
        package
            .add_unknown_opc_part(TEXTURE, "image/png", image())
            .unwrap();
        package.build().unwrap()
    }

    /// Triangles and rays find the same colors, for every kind of group
    #[test]
    fn test_mesh_and_boolean_shape_have_the_same_colors() {
        let mesh = package(painted_cube());
        let mut model = painted_model();
        let cube = add_painted_cube(&mut model);
        // Cuts off nothing
        let far_away = cuboid([50.0; 3], [51.0; 3]);
        let far_away = add_mesh(&mut model, |mesh| far_away.add_to(mesh));
        let operands = [(far_away, None)];
        let shape = add_boolean(&mut model, cube, BooleanOperation::Difference, &operands);
        let boolean = package(build_model(model, &[shape]));

        for (yaw, pitch) in [(35.0, 30.0), (215.0, -30.0), (125.0, 20.0)] {
            let config = ThumbnailConfig::default().with_camera_angles(yaw, pitch);
            let render = |package| {
                let scene = Scene::from_package(package).unwrap();
                let generator = ThumbnailGenerator::new(config);
                generator.render_buffers(&scene).unwrap().0.raw().to_vec()
            };
            let (a, b) = (render(&mesh), render(&boolean));
            let close = |(a, b): &(&Rgba, &Rgba)| (0..3).all(|i| a.0[i].abs_diff(b.0[i]) <= 3);
            let different = a.iter().zip(&b).filter(|pair| !close(pair)).count();
            // The outline and the edges of the texture can be a pixel off
            assert!(different < 400, "{yaw}: {different}");

            let mut colors = a.clone();
            colors.sort_unstable_by_key(|color| color.0);
            colors.dedup();
            assert!(colors.len() > 20, "{yaw}: {}", colors.len());
        }
    }

    /// The image is upright on a side that is seen from the front
    #[test]
    fn test_texture_is_upright() {
        let package = package(painted_cube());
        // Looks at the side at x = 0, whose corners start at its lower end
        let config = ThumbnailConfig::default().with_camera_angles(0.0, 0.0);
        let scene = Scene::from_package(&package).unwrap();
        let (colors, _) = ThumbnailGenerator::new(config)
            .render_buffers(&scene)
            .unwrap();
        let mut found = Vec::new();
        for (x, y) in [(100, 100), (155, 100), (100, 155), (155, 155)] {
            let Rgba([r, g, b, _]) = colors.raw()[y * 256 + x];
            found.push([r, g, b].map(|c| c > 128));
        }
        found.sort_unstable();
        // Blue, green, red and white
        let expected = [
            [false, false, true],
            [false, true, false],
            [true, false, false],
            [true, true, true],
        ];
        assert_eq!(found, expected);
    }

    /// Adds the cube of [`add_painted_cube`] as a displacement mesh. Its textured faces are
    /// displaced with the same image and coordinates, and are red without it.
    fn add_displaced_cube(model: &mut ModelBuilder) -> ObjectId {
        let image = model
            .add_displacement2d(|image| {
                image.path(TEXTURE)?;
                Ok(())
            })
            .unwrap();
        let vectors = model.add_norm_vector_group(|group| {
            group.add_norm_vector(0.0, 0.0, 1.0);
        });
        let displacements = model
            .add_disp2d_group(|group| {
                group
                    .displacement_map_id(image)
                    .norm_vector_group_id(vectors)
                    .height(3.0);
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    group.add_coord(u, v, 0, None);
                }
            })
            .unwrap();
        let cube = cuboid([0.0; 3], [10.0; 3]);
        model
            .add_displacement_mesh_object(|mesh| {
                mesh.displacement_id(displacements);
                mesh.add_vertices(&cube.vertices);
                for (i, triangle) in cube.triangles.iter().enumerate() {
                    let ((pid, corners), displaced_by) = match i {
                        4 | 6 | 8 | 10 => ((1, [0; 3]), Some([0, 1, 2])),
                        5 | 7 | 9 | 11 => ((1, [0; 3]), Some([0, 2, 3])),
                        2 => ((2, [0, 1, 2]), None),
                        3 => ((2, [0, 2, 2]), None),
                        _ => ((1, [0; 3]), None),
                    };
                    mesh.add_triangle_advanced(triangle, |builder| {
                        let [p1, p2, p3] = corners.map(some);
                        let builder = builder.pid(pid).pindex_1(p1).pindex_2(p2).pindex_3(p3);
                        let Some(displaced_by) = displaced_by else {
                            return builder;
                        };
                        let [d1, d2, d3] = displaced_by.map(some);
                        builder
                            .displacement_index_1(d1)
                            .displacement_index_2(d2)
                            .displacement_index_3(d3)
                    });
                }
                Ok(())
            })
            .unwrap()
    }

    fn render(scene: &Scene) -> Vec<Rgba> {
        let config = ThumbnailConfig::default().with_camera_angles(35.0, 30.0);
        let generator = ThumbnailGenerator::new(config);
        generator.render_buffers(scene).unwrap().0.raw().to_vec()
    }

    /// The image of a displacement looks like the same image as a texture.
    #[test]
    fn test_displacement_image_is_drawn_as_a_texture() {
        let mut model = painted_model();
        let cube = add_displaced_cube(&mut model);
        let displaced = package(build_model(model, &[cube]));
        let textured = package(painted_cube());
        let [displaced, textured] =
            [&displaced, &textured].map(|package| render(&Scene::from_package(package).unwrap()));
        // Not with assert_eq, which would print every pixel
        assert!(displaced == textured);
    }

    /// A model without its package has no images, so that displaced triangles keep their color.
    #[test]
    fn test_displaced_triangles_without_image_keep_their_color() {
        let mut model = painted_model();
        let cube = add_displaced_cube(&mut model);
        let model = build_model(model, &[cube]);
        let pixels = render(&Scene::from_model(&model).unwrap());
        let is_red = |color: &&Rgba| color.0[0] > 0 && color.0[1..3] == [0, 0];
        let background = ThumbnailConfig::default().background_color;
        let red = pixels.iter().filter(|c| **c != background).filter(is_red);
        assert!(red.count() > 5_000);
    }

    #[test]
    fn test_displacement_mesh_as_base_of_a_boolean_shape() {
        let far_away = cuboid([50.0; 3], [51.0; 3]);
        let shape = |add_cube: fn(&mut ModelBuilder) -> ObjectId| {
            let mut model = painted_model();
            let cube = add_cube(&mut model);
            let far_away = add_mesh(&mut model, |mesh| far_away.add_to(mesh));
            let operands = [(far_away, None)];
            let shape = add_boolean(&mut model, cube, BooleanOperation::Difference, &operands);
            let package = package(build_model(model, &[shape]));
            render(&Scene::from_package(&package).unwrap())
        };
        assert!(shape(add_displaced_cube) == shape(add_painted_cube));
    }

    /// The object of the sample has a displacement mesh with a beam lattice, and is placed 15 times.
    #[test]
    fn test_sample_with_displacement_meshes() {
        let name = "mgx-core-prod-beamlattice-material-displacement-mesh";
        let file = std::fs::File::open(format!("../threemf2/tests/data/{name}.3mf")).unwrap();
        let package = ThreemfPackage::from_reader(file, true).unwrap();
        let scene = Scene::from_package(&package).unwrap();
        assert_eq!((scene.meshes.len(), scene.lattices.len()), (15, 15));
        // The mesh is made only once for all of them
        assert_eq!(scene.mesh_copies().len(), 1);
    }

    #[test]
    fn test_colors_can_be_turned_off() {
        let package = package(painted_cube());
        let render = |scene: &Scene, enable| {
            let config = ThumbnailConfig::default()
                .with_camera_angles(35.0, 30.0)
                .with_model_colors(enable);
            let generator = ThumbnailGenerator::new(config);
            generator.render_buffers(scene).unwrap().0.raw().to_vec()
        };
        let mesh = package.root.resources.object[0].get_mesh().unwrap();
        let plain = Scene::new().with_mesh(mesh, None);
        let painted = Scene::from_package(&package).unwrap();
        assert_eq!(render(&painted, false), render(&plain, true));
        assert_ne!(render(&painted, true), render(&plain, true));
    }

    #[test]
    fn test_beam_lattice_colors() {
        let mut model = painted_model();
        let clip = model
            .add_mesh_object(|object| {
                object.pid(2).pindex(2);
                cuboid([-5.0; 3], [30.0, 30.0, 0.5]).add_to(object);
                Ok(())
            })
            .unwrap();
        let point = |i: usize| [(i % 2) as f64 * 20.0, (i / 2) as f64 * 10.0, 0.0];
        let vertices: Vec<_> = (0..6).map(point).collect();
        let lattice = add_mesh(&mut model, |mesh| {
            mesh.add_vertices(&vertices).add_beam_lattice(|lattice| {
                lattice
                    .radius(1.0)
                    .pid(1)
                    .pindex(0)
                    .add_beam_advanced(0, 1, |beam| beam.pid(2).pindex_1(some(0)).pindex_2(some(1)))
                    .add_beam_advanced(2, 3, |beam| beam.pindex_1(some(1)))
                    .add_beam(4, 5)
                    .ballmode(BallMode::All)
                    .ballradius(2.0)
                    .add_ball_advanced(5, |ball| ball.pid(2).pindex(some(1)))
                    .clippingmode(ClippingMode::Inside)
                    .clippingmesh(clip);
            });
        });
        let model = build_model(model, &[lattice]);

        let scene = Scene::from_model(&model).unwrap();
        let color = |p| scene.lattices[0].surface.color(p);
        // The colors change along the axis of the beam
        assert_eq!(color([10.0, 0.0, -1.0]), Some(Rgba([128, 128, 0, 255])));
        assert_eq!(color([5.0, 0.0, -1.0]), Some(Rgba([191, 64, 0, 255])));
        assert_eq!(color([10.0, 10.0, -1.0]), Some(BLUE));
        assert_eq!(color([10.0, 20.0, -1.0]), Some(RED));
        assert_eq!(color([0.0, 20.0, -2.0]), Some(RED));
        assert_eq!(color([20.0, 20.0, -2.0]), Some(GREEN));
        // Cut faces have the color of the clipping mesh
        assert_eq!(color([10.0, 20.0, 0.5]), Some(BLUE));
    }
}
