//! The real shape of displacement meshes, for [`crate::parts`]. Thumbnails do not need it.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use glam::Vec3;
use image::ImageReader;
use threemf2::model::domain::displacement::{ChannelName, Displacement2D, DisplacementMesh};
use threemf2::model::domain::material::{Filter, TileStyle};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::types::{PathResource, ResourceId};

use crate::materials::MeshPaint;
use crate::texture::Texture;

/// The channel of an image that displaces a surface.
#[derive(Debug)]
pub struct HeightMap {
    /// The width and height in texels.
    pub size: [u32; 2],
    /// From 0 to 65535, row by row from the top.
    pub values: Vec<u16>,
    pub tile_styles: [TileStyle; 2],
    pub is_nearest: bool,
}

impl HeightMap {
    /// Returns `None` if the image cannot be read.
    fn new(displacement: &Displacement2D, bytes: Vec<u8>) -> Option<Self> {
        // The reader limits how much memory a damaged image can use
        let image = ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        let size = [image.width(), image.height()];
        if size.contains(&0) {
            return None;
        }
        let channel = match displacement.channel {
            Some(ChannelName::R) => 0,
            None | Some(ChannelName::G) => 1,
            Some(ChannelName::B) => 2,
            Some(ChannelName::A) => 3,
        };
        let color = image.color();
        let values = if color.bytes_per_pixel() > color.channel_count() {
            image.to_rgba16().pixels().map(|p| p.0[channel]).collect()
        } else {
            let widen = |p: &image::Rgba<u8>| u16::from(p.0[channel]) * 257;
            image.to_rgba8().pixels().map(widen).collect()
        };
        let texture = Texture::of_displacement(displacement, Vec::new());
        Some(Self {
            size,
            values,
            tile_styles: texture.tile_styles(),
            is_nearest: texture.filter() == Filter::Nearest,
        })
    }
}

/// How the triangles of a displacement mesh are displaced.
#[derive(Debug)]
pub struct Displacement {
    /// In the order of the mesh, `None` for flat triangles.
    pub triangles: Vec<Option<DisplacedTriangle>>,
    /// The colors of the mesh itself. The paint of its entry has the images of the displacements instead.
    pub paint: Option<Arc<MeshPaint>>,
}

#[derive(Debug, Clone)]
pub struct DisplacedTriangle {
    pub map: Arc<HeightMap>,
    /// The displacement is the value of the image from 0 to 1, times the height, plus the offset.
    pub height: f32,
    pub offset: f32,
    pub corners: [DisplacedCorner; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplacedCorner {
    /// The place in the image, from its lower left corner.
    pub uv: [f32; 2],
    /// Has a length of 1.
    pub direction: Vec3,
    pub factor: f32,
}

impl Displacement {
    /// Returns `None` if no triangle is displaced. Triangles whose displacement is incomplete stay flat.
    pub fn new(
        mesh: &DisplacementMesh,
        resources: &Resources,
        load: impl Fn(&PathResource) -> Option<Vec<u8>>,
        paint: impl FnOnce() -> Option<Arc<MeshPaint>>,
    ) -> Option<Self> {
        let mut maps: HashMap<ResourceId, Option<Arc<HeightMap>>> = HashMap::new();
        let mut map = |id: ResourceId| {
            let read = || {
                let image = resources.displacement2d.iter().find(|i| i.id == id)?;
                HeightMap::new(image, load(&image.path)?).map(Arc::new)
            };
            maps.entry(id).or_insert_with(read).clone()
        };

        let default_group = mesh.triangles.did;
        let triangles: Vec<_> = mesh
            .triangles
            .triangle
            .iter()
            .map(|t| {
                let first = t.d1.get()?;
                let id = t.did.get().or(default_group.get())?;
                let group = resources.disp2dgroup.iter().find(|g| g.id == id)?;
                let directions = resources
                    .normvectorgroup
                    .iter()
                    .find(|g| g.id == group.nid)?;
                let corner = |index: u32| {
                    let coordinate = group.disp2dcoord.get(index as usize)?;
                    let direction = directions.normvector.get(coordinate.n as usize)?;
                    let direction = Vec3::from(
                        [&direction.x, &direction.y, &direction.z].map(|v| v.value() as f32),
                    );
                    let corner = DisplacedCorner {
                        uv: [coordinate.u.value() as f32, coordinate.v.value() as f32],
                        direction: direction.try_normalize()?,
                        factor: coordinate.f.as_ref().map_or(1.0, |f| f.value() as f32),
                    };
                    let is_finite = corner.uv[0].is_finite()
                        && corner.uv[1].is_finite()
                        && corner.factor.is_finite();
                    is_finite.then_some(corner)
                };
                // The first corner stands for the others if one of them is left out
                let indices = match (t.d2.get(), t.d3.get()) {
                    (Some(second), Some(third)) => [first, second, third],
                    _ => [first; 3],
                };
                let [Some(a), Some(b), Some(c)] = indices.map(corner) else {
                    return None;
                };
                Some(DisplacedTriangle {
                    map: map(group.dispid)?,
                    height: group.height.value() as f32,
                    offset: group.offset.as_ref().map_or(0.0, |o| o.value() as f32),
                    corners: [a, b, c],
                })
            })
            .collect();
        triangles.iter().any(Option::is_some).then(|| Self {
            triangles,
            paint: paint(),
        })
    }
}
