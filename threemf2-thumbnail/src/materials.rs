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
enum Group {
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
enum ColorKind {
    /// Base materials, which do not form gradients.
    BaseMaterials,
    CompositeMaterials,
    Colors,
}

/// The properties of a triangle, beam or ball: an entry of a group for each corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Paint {
    /// Position of the group in the palette. `None` if there are no properties.
    group: Option<u32>,
    indices: [u32; 3],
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

    /// Returns the color at a point of a triangle, given by the weights of its corners.
    /// `pixel_area` is the area of the triangle on the screen, infinite if unknown.
    pub fn color(&self, triangle: usize, weights: [f32; 3], pixel_area: f32) -> Option<Rgba> {
        let paint = self.triangles.get(triangle).unwrap_or(&self.default);
        self.palette.color(*paint, weights, pixel_area)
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
pub struct LatticePaint(Paint);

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
    use threemf2::model::domain::beamlattice::{BallMode, ClippingMode};
    use threemf2::model::domain::boolean::BooleanOperation;
    use threemf2::model::domain::material::{
        ColorElement, ColorGroup, Composite, Multi, Tex2Coord, Texture2D, Texture2DGroup,
        TextureContentType,
    };
    use threemf2::model::domain::model::Model;
    use threemf2::model::domain::object::ObjectKind;
    use threemf2::model::domain::resources::{Base, BaseMaterials};
    use threemf2::model::domain::types::Double;
    use threemf2::package::ThreemfPackage;
    use threemf2::package::domain::content_types::ContentTypes;

    use super::*;
    use crate::implicit::ImplicitSurface;
    use crate::scene::Scene;
    use crate::test_util::{
        ball, beam, boolean_shape, box_mesh, lattice, lattice_mesh, model, object,
    };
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

    fn color_group(id: ResourceId, colors: &[&str]) -> ColorGroup {
        let color = |hex: &&str| ColorElement {
            color: Color::from_hex(hex).unwrap(),
        };
        ColorGroup {
            id,
            color: colors.iter().map(color).collect(),
            any_extensions: Default::default(),
        }
    }

    fn multi(
        id: ResourceId,
        pids: &[u32],
        methods: Option<&str>,
        rows: &[&[u32]],
    ) -> MultiProperties {
        MultiProperties {
            id,
            pids: pids.to_vec().into(),
            blendmethods: methods.map(|methods| methods.into()),
            multi: rows
                .iter()
                .map(|row| Multi {
                    pindices: row.to_vec().into(),
                })
                .collect(),
            any_extensions: Default::default(),
            multi_any_extensions: Default::default(),
        }
    }

    /// Base materials 1 (red, blue, an invalid color), colors 2 (red, green, blue and half
    /// transparent white), composites 3 of the base materials and the texture coordinates 4.
    fn resources() -> Resources {
        let mut resources = model(vec![], &[]).resources;
        let base = |color: &str| Base {
            name: "material".into(),
            displaycolor: color.into(),
            any_extensions: Default::default(),
        };
        resources.basematerials.push(BaseMaterials {
            id: 1,
            base: vec![base("#FF0000"), base("#0000FFFF"), base("blue")],
            any_extensions: Default::default(),
        });
        let colors = ["#FF0000", "#00FF00", "#0000FF", "#FFFFFF80"];
        resources.colorgroup.push(color_group(2, &colors));
        let composite = |values: &[f64]| Composite {
            values: values.iter().map(|&v| Double::new(v)).collect(),
        };
        resources.compositematerials.push(CompositeMaterials {
            id: 3,
            matid: 1,
            matindices: vec![0, 1].into(),
            composite: vec![
                composite(&[2.0, 0.0]),
                composite(&[0.0, 0.0]),
                composite(&[]),
            ],
            any_extensions: Default::default(),
        });
        let coordinate = |u, v| Tex2Coord {
            u: Double::new(u),
            v: Double::new(v),
        };
        resources.texture2dgroup.push(Texture2DGroup {
            id: 4,
            texid: 5,
            tex2coord: vec![
                coordinate(0.0, 0.0),
                coordinate(1.0, 0.0),
                coordinate(1.0, 1.0),
                coordinate(0.0, 1.0),
            ],
            any_extensions: Default::default(),
            tex2coord_any_extensions: Default::default(),
        });
        resources.texture2d.push(Texture2D {
            id: 5,
            path: PathResource::new(TEXTURE, true).unwrap(),
            contenttype: TextureContentType::Png,
            tilestyleu: None,
            tilestylev: None,
            filter: None,
            any_extensions: Default::default(),
        });
        resources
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

        assert!(Palette::new(&model(vec![], &[]).resources, |_| None).is_none());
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
        let mut resources = resources();
        let half = "#FFFFFF80";
        resources
            .colorgroup
            .push(color_group(6, &[half, "#00FF0000"]));
        resources
            .colorgroup
            .push(color_group(7, &["#FF00FF", half]));
        resources.multiproperties = vec![
            // Colors above a material cover it as far as they are opaque
            multi(10, &[1, 6], None, &[&[0, 0], &[0, 1], &[1]]),
            // The lowest layer is opaque
            multi(11, &[6, 7], Some("multiply"), &[&[0, 0], &[0, 1, 99]]),
            // The first method belongs to the layer above the material, which is only covered
            multi(
                12,
                &[1, 7, 2],
                Some("mix multiply"),
                &[&[1, 0, 0], &[1, 0, 2]],
            ),
            multi(13, &[1, 99], None, &[&[0, 0]]),
            multi(14, &[10, 2], None, &[&[0, 0]]),
            multi(15, &[1], None, &[&[1]]),
            multi(16, &[], None, &[&[]]),
        ];
        let palette = palette(&resources);
        let entry = |pid, index| color(&palette, pid, [index; 3], MIDDLE);

        // White covers 128 / 255 of the light
        let pink = Some(Rgba([255, 188, 188, 255]));
        assert_eq!(entry(10, 0), pink);
        assert_eq!(entry(10, 1), Some(RED));
        // The index that is left out is 0
        assert_eq!(entry(10, 2), Some(Rgba([188, 188, 255, 255])));
        assert_eq!(entry(11, 0), Some(Rgba([255, 0, 255, 255])));
        assert_eq!(entry(11, 1), Some(Rgba([255; 4])));
        assert_eq!(entry(12, 0), Some(RED));
        assert_eq!(entry(12, 1), Some(BLUE));
        assert_eq!(entry(15, 0), Some(BLUE));
        for pid in [13, 14, 16] {
            assert_eq!(entry(pid, 0), None, "{pid}");
        }
    }

    #[test]
    fn test_triangles_override_the_object() {
        let mut mesh = box_mesh([0.0; 3], [1.0; 3]);
        let triangles = &mut mesh.triangles.triangle;
        triangles[1].p1 = some(1);
        // Without p1, the triangle has the properties of the object
        triangles[2].pid = id(1);
        triangles[3].pid = id(1);
        triangles[3].p1 = some(1);
        // Without p3, p1 applies to the whole triangle
        triangles[4].p1 = some(0);
        triangles[4].p2 = some(1);
        let mut object = object(1, ObjectKind::Mesh(mesh.clone()));
        object.pid = id(2);
        object.pindex = some(2);

        let palette = palette(&resources());
        let paint = MeshPaint::new(&palette, &object, &mesh).unwrap();
        assert!(!paint.is_uniform());
        let color = |triangle| paint.color(triangle, MIDDLE, 1.0).unwrap();
        let colors: Vec<_> = (0..5).map(color).collect();
        assert_eq!(colors, [BLUE, GREEN, BLUE, BLUE, RED]);

        // The same color everywhere is recognized
        for triangle in &mut mesh.triangles.triangle {
            (triangle.pid, triangle.p1) = (id(2), some(1));
            (triangle.p2, triangle.p3) = (some(1), some(1));
        }
        let paint = MeshPaint::new(&palette, &object, &mesh).unwrap();
        assert!(paint.is_uniform());
        assert_eq!(paint.default_color(), Some(GREEN));

        object.pid = OptionalResourceId::none();
        let plain = box_mesh([0.0; 3], [1.0; 3]);
        assert!(MeshPaint::new(&palette, &object, &plain).is_none());
    }

    /// A cube with a face of texture, one with a gradient and others with single colors.
    fn painted_cube() -> Model {
        let mut cube = box_mesh([0.0; 3], [10.0; 3]);
        for (i, triangle) in cube.triangles.triangle.iter_mut().enumerate() {
            let (pid, corners) = match i {
                // The corners of a side are 0, 1, 2 and 0, 2, 3 in its rectangle
                4 | 6 | 8 | 10 => (4, [0, 1, 2]),
                5 | 7 | 9 | 11 => (4, [0, 2, 3]),
                2 => (2, [0, 1, 2]),
                3 => (2, [0, 2, 2]),
                _ => (1, [0; 3]),
            };
            triangle.pid = id(pid);
            [triangle.p1, triangle.p2, triangle.p3] = corners.map(some);
        }
        let mut model = model(vec![object(100, ObjectKind::Mesh(cube))], &[100]);
        let objects = std::mem::take(&mut model.resources.object);
        model.resources = resources();
        model.resources.object = objects;
        model
    }

    fn package(root: Model) -> ThreemfPackage {
        let path = PathResource::new(TEXTURE, true).unwrap();
        ThreemfPackage::new(
            root,
            HashMap::new(),
            HashMap::new(),
            HashMap::from([(path, image())]),
            HashMap::new(),
            ContentTypes { defaults: vec![] },
        )
    }

    /// Triangles and rays find the same colors, for every kind of group
    #[test]
    fn test_mesh_and_boolean_shape_have_the_same_colors() {
        let mut model = painted_cube();
        let shape = boolean_shape(100, BooleanOperation::Difference, &[]);
        model
            .resources
            .object
            .push(object(101, ObjectKind::BooleanShape(shape)));
        let mesh = package(model.clone());
        model.build.item[0].objectid = 101;
        let boolean = package(model);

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
        let config = ThumbnailConfig::default();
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
        let ObjectKind::Mesh(mesh) = package.root.resources.object[0].kind.as_ref().unwrap() else {
            unreachable!()
        };
        let plain = Scene::new().with_mesh(mesh, None);
        let painted = Scene::from_package(&package).unwrap();
        assert_eq!(render(&painted, false), render(&plain, true));
        assert_ne!(render(&painted, true), render(&plain, true));
    }

    #[test]
    fn test_beam_lattice_colors() {
        let mut painted = beam(0, 1);
        (painted.pid, painted.p1, painted.p2) = (id(2), some(0), some(1));
        let mut single = beam(2, 3);
        single.p1 = some(1);
        let mut lattice = lattice(1.0, vec![painted, single, beam(4, 5)]);
        (lattice.pid, lattice.pindex) = (id(1), some(0));
        lattice.ballmode = Some(BallMode::All);
        lattice.ballradius = Some(Double::new(2.0));
        let mut own = ball(5, None);
        (own.pid, own.p) = (id(2), some(1));
        lattice.balls = crate::test_util::balls(vec![own]);
        let point = |i: usize| [(i % 2) as f64 * 20.0, (i / 2) as f64 * 10.0, 0.0];
        let vertices: Vec<_> = (0..6).map(point).collect();

        lattice.clippingmode = Some(ClippingMode::Inside);
        lattice.clippingmesh = id(50);
        let mesh = lattice_mesh(&vertices, lattice);
        let mut clip = object(50, ObjectKind::Mesh(box_mesh([-5.0; 3], [30.0, 30.0, 0.5])));
        (clip.pid, clip.pindex) = (id(2), some(2));
        let mut model = model(vec![], &[1]);
        model.resources = resources();
        model.resources.object = vec![object(1, ObjectKind::Mesh(mesh)), clip];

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
