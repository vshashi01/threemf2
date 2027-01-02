//! Packs the colors and images of a model.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use threemf2::model::domain::material::{BlendMethod, Filter, TileStyle};
use threemf2_thumbnail::parts::{
    ColorKind, Group, MeshPaint, Paint, Palette, Texture, TriangleTree,
};

use super::packer::Packer;
use super::record::NONE;

impl Packer {
    /// Packs the properties of the triangles of a mesh, in the order of the tree.
    pub(super) fn mesh_paint(
        &mut self,
        paint: Option<&MeshPaint>,
        tree: &TriangleTree,
        count: usize,
    ) -> u32 {
        let Some(paint) = paint else {
            return 0;
        };
        let key = (std::ptr::from_ref(paint), std::ptr::from_ref(tree));
        if let Some(position) = self.mesh_paints.get(&key) {
            return *position;
        }

        let palette = self.palette(paint.palette());
        let items = if paint.is_uniform() {
            // Also without any triangles, as for meshes that only have a lattice
            vec![paint.triangle(0)]
        } else {
            let order = tree.order()[..count].iter();
            order.map(|i| paint.triangle(*i as usize)).collect()
        };
        let position = self.paints(palette, items);
        self.mesh_paints.insert(key, position);
        position
    }

    /// Packs the properties of triangles, beams or balls. A single one applies to all of them.
    pub(super) fn paints(&mut self, palette: u32, mut items: Vec<Paint>) -> u32 {
        if items.iter().all(|item| *item == items[0]) {
            items.truncate(1);
        }
        let position = self.position();
        self.words.extend([palette, (items.len() > 1) as u32]);
        self.words.reserve(items.len() * 4);
        for paint in items {
            self.words.push(paint.group.unwrap_or(NONE));
            self.words.extend(paint.indices);
        }
        position
    }

    pub(super) fn palette(&mut self, palette: &Arc<Palette>) -> u32 {
        const GROUP_SIZE: usize = 6;
        let key = Arc::as_ptr(palette);
        if let Some(position) = self.palettes.get(&key) {
            return *position;
        }

        let position = self.position();
        let groups = palette.groups();
        self.words
            .resize(self.words.len() + groups.len() * GROUP_SIZE, 0);
        for (i, group) in groups.iter().enumerate() {
            let record = match group {
                Group::Colors { colors, kind } => {
                    let data = self.position();
                    for color in colors {
                        self.has_transparency |= color.is_some_and(|c| c.to_array()[3] < 1.0);
                        // A negative alpha stands for a missing color
                        self.floats(color.map_or([0.0, 0.0, 0.0, -1.0], |c| c.to_array()));
                    }
                    let kind = match kind {
                        ColorKind::BaseMaterials => 0,
                        ColorKind::CompositeMaterials => 1,
                        ColorKind::Colors => 2,
                    };
                    [kind, colors.len() as u32, data, 0, 0, 0]
                }
                Group::Texture {
                    texture,
                    coordinates,
                } => {
                    let data = self.position();
                    self.floats(coordinates.iter().flatten().copied());
                    [
                        3,
                        coordinates.len() as u32,
                        data,
                        self.texture(texture),
                        0,
                        0,
                    ]
                }
                Group::Multi {
                    layers,
                    blend_methods,
                    indices,
                } => {
                    let data = self.position();
                    for entry in indices {
                        let index = |i| entry.get(i).copied().unwrap_or(0);
                        self.words.extend((0..layers.len()).map(index));
                    }
                    let layer_data = self.position();
                    for (i, layer) in layers.iter().enumerate() {
                        let method = i.checked_sub(1).and_then(|i| blend_methods.get(i));
                        let multiply = matches!(method, Some(BlendMethod::Multiply)) as u32;
                        self.words.extend([layer.unwrap_or(NONE), multiply]);
                    }
                    let (count, layers) = (indices.len() as u32, layers.len() as u32);
                    [4, count, data, 0, layers, layer_data]
                }
            };
            let start = position as usize + i * GROUP_SIZE;
            self.words[start..start + GROUP_SIZE].copy_from_slice(&record);
        }
        self.palettes.insert(key, position);
        position
    }

    /// Packs a texture, whose images can be shared with others.
    fn texture(&mut self, texture: &Texture) -> u32 {
        let levels = texture.levels();
        if levels.is_empty() {
            let problem = format!("The image {} cannot be read", texture.name());
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
        let mut images = Vec::new();
        self.has_transparency |= levels
            .first()
            .is_some_and(|image| image.pixels().any(|texel| texel.0[3] < 255));
        for image in levels {
            let mut hasher = DefaultHasher::new();
            image.dimensions().hash(&mut hasher);
            image.as_raw().hash(&mut hasher);
            let key = hasher.finish();
            let position = match self.images.get(&key) {
                Some(position) => *position,
                None => {
                    let position = self.position();
                    let texels = image.as_raw().as_chunks::<4>().0.iter();
                    self.words
                        .extend(texels.map(|t| u32::from_le_bytes([t[0], t[1], t[2], t[3]])));
                    self.images.insert(key, position);
                    position
                }
            };
            images.extend([image.width(), image.height(), position]);
        }

        let position = self.position();
        let style = |style| match style {
            TileStyle::Wrap => 0,
            TileStyle::Mirror => 1,
            TileStyle::Clamp => 2,
            TileStyle::None => 3,
        };
        let [u, v] = texture.tile_styles().map(style);
        let nearest = (texture.filter() == Filter::Nearest) as u32;
        self.words.extend([levels.len() as u32, u, v, nearest]);
        self.words.extend(images);
        position
    }
}
