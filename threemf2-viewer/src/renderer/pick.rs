//! Finds out what is visible at a pixel, by drawing numbers instead of colors.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use glam::Vec3;

use super::Renderer;
use super::globals::{
    Globals, LAYER_OPAQUE, LAYER_SEE_THROUGH, MAIN, OUTPUT_CORNER, OUTPUT_DEPTH, OUTPUT_EDGE,
    OUTPUT_NODES, OUTPUT_NORMAL,
};
use super::target::{COLOR_FORMAT, DEPTH_FORMAT, OwnedBuffer, scene_pass};
use crate::Error;
use crate::camera::Camera;
use crate::settings::Settings;

/// A point on the surface of something, see [`Renderer::pick_point`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfacePoint {
    /// In the coordinates of the file.
    pub position: Vec3,
    /// Whether it is exactly a corner of a mesh.
    pub is_corner: bool,
}

/// Which direction to find with [`Renderer::pick_direction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionKind {
    /// The normal of the surface. That of an implicit surface is its gradient.
    Normal,
    /// The nearest edge of the triangle.
    Edge,
}

/// A direction on the surface of something, see [`Renderer::pick_direction`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceDirection {
    /// The point on the surface, in the coordinates of the file.
    pub position: Vec3,
    /// Points to the side that the camera is on, with a length of 1.
    pub direction: Vec3,
    /// The ends of the edge, if it is one.
    pub edge: Option<[Vec3; 2]>,
}

impl Renderer {
    /// Returns the node of the tree that is visible at a pixel of an image of the given size, or `None` for
    /// the background. For a boolean shape, it is the base or operand that the surface comes from.
    ///
    /// What is visible through a see-through surface comes first.
    pub async fn pick(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [x, y]: [u32; 2],
    ) -> Result<Option<usize>, Error> {
        let values = self
            .pick_values(size, camera, settings, [x, y], 1.0, [OUTPUT_NODES])
            .await?;
        Ok(values.map(|[node]| node as usize - 1))
    }

    /// Returns the nodes of the tree that are visible somewhere in a part of an image, from its left top pixel to
    /// before its right bottom pixel, and those that are visible outside of it. They are those of [`Self::pick`], and
    /// include what is visible through see-through surfaces.
    pub async fn pick_area(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [start, end]: [[u32; 2]; 2],
    ) -> Result<[BTreeSet<usize>; 2], Error> {
        let mut nodes = [BTreeSet::new(), BTreeSet::new()];
        let Some(scene) = &self.scene else {
            return Ok(nodes);
        };
        let [width, height] = size;
        let settings = settings.only_surfaces();
        let layers: &[u32] = if scene.is_see_through(&settings) {
            &[LAYER_OPAQUE, LAYER_SEE_THROUGH]
        } else {
            &[0]
        };

        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color_usage = usage | wgpu::TextureUsages::COPY_SRC;
        let color = self.owned_view(size, COLOR_FORMAT, color_usage);
        let depth = self.owned_view(size, DEPTH_FORMAT, usage);
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        for layer in layers {
            let buffer = OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("picked area"),
                size: u64::from(row) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            let globals = Globals {
                output: OUTPUT_NODES,
                line_width: 1.0,
                layer: *layer,
                transparency: scene.transparency(&settings),
                ..Globals::new(camera, size, &settings)
            };
            self.queue
                .write_buffer(&self.globals[MAIN], 0, bytemuck::bytes_of(&globals));
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let mut pass = scene_pass(&mut encoder, &color, &depth, wgpu::Color::TRANSPARENT);
            scene.draw(&mut pass, MAIN, &self.pipelines, &settings);
            drop(pass);
            encoder.copy_texture_to_buffer(
                color.texture().as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.queue.submit([encoder.finish()]);
            self.wait_for(&buffer).await?;
            let bytes = buffer
                .get_mapped_range(..)
                .map_err(|error| Error::NoGpu(error.to_string()))?;
            let values: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
            // Neighbors mostly show the same
            let mut last = (0, false);
            for (y, row) in (0..).zip(values.chunks(row as usize / 4)) {
                let is_row = (start[1]..end[1]).contains(&y);
                for (x, value) in (0..width).zip(row) {
                    let now = (*value, is_row && (start[0]..end[0]).contains(&x));
                    if now != last && *value != 0 {
                        nodes[usize::from(!now.1)].insert(*value as usize - 1);
                    }
                    last = now;
                }
            }
        }
        Ok(nodes)
    }

    /// Returns the point of the surface that is visible at a pixel, or `None` for the background. What is visible
    /// through a see-through surface comes first.
    ///
    /// If the triangle there has a corner at most `snap` pixels away, that corner is returned.
    pub async fn pick_point(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
        snap: f32,
    ) -> Result<Option<SurfacePoint>, Error> {
        let outputs = [
            OUTPUT_DEPTH,
            OUTPUT_CORNER,
            OUTPUT_CORNER + 1,
            OUTPUT_CORNER + 2,
        ];
        let values = self
            .pick_values(size, camera, settings, pixel, snap, outputs)
            .await?;
        Ok(values.map(|values| {
            let [depth, x, y, z] = values.map(f32::from_bits);
            let corner = Vec3::new(x, y, z);
            // It has no numbers if there is none
            let is_corner = corner.is_finite();
            SurfacePoint {
                position: if is_corner {
                    corner - camera.origin()
                } else {
                    camera.point_at(size, pixel, depth)
                },
                is_corner,
            }
        }))
    }

    /// Returns where the surface is that is visible at a pixel, or `None` for the background. This is faster than
    /// [`Self::pick_point`], which also looks for corners.
    pub async fn pick_position(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
    ) -> Result<Option<Vec3>, Error> {
        let values = self
            .pick_values(size, camera, settings, pixel, 1.0, [OUTPUT_DEPTH])
            .await?;
        Ok(values.map(|[depth]| camera.point_at(size, pixel, f32::from_bits(depth))))
    }

    /// Returns a direction at the surface that is visible at a pixel, or `None` for the background. Only meshes and
    /// boolean shapes of them have edges.
    pub async fn pick_direction(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        pixel: [u32; 2],
        kind: DirectionKind,
    ) -> Result<Option<SurfaceDirection>, Error> {
        let vector =
            |values: &[u32]| Vec3::from_array(std::array::from_fn(|i| f32::from_bits(values[i])));
        let (depth, direction, edge) = match kind {
            DirectionKind::Normal => {
                let [x, y, z] = [0, 1, 2].map(|i| OUTPUT_NORMAL + i);
                let values = self
                    .pick_values(size, camera, settings, pixel, 1.0, [OUTPUT_DEPTH, x, y, z])
                    .await?;
                let Some(values) = values else {
                    return Ok(None);
                };
                (values[0], vector(&values[1..]), None)
            }
            DirectionKind::Edge => {
                let outputs = std::array::from_fn::<_, 7, _>(|i| match i {
                    0 => OUTPUT_DEPTH,
                    _ => OUTPUT_EDGE + i as u32 - 1,
                });
                let values = self
                    .pick_values(size, camera, settings, pixel, 1.0, outputs)
                    .await?;
                let Some(values) = values else {
                    return Ok(None);
                };
                let ends = [&values[1..4], &values[4..]].map(vector);
                let edge = ends.map(|end| end - camera.origin());
                (values[0], ends[1] - ends[0], Some(edge))
            }
        };
        // It has no numbers if there is no edge. The normals of small triangles are very short
        let Some(direction) = direction.as_dvec3().try_normalize() else {
            return Ok(None);
        };
        let direction = direction.as_vec3();
        let is_away = edge.is_some() && direction.dot(camera.toward()) < 0.0;
        Ok(Some(SurfaceDirection {
            position: camera.point_at(size, pixel, f32::from_bits(depth)),
            direction: if is_away { -direction } else { direction },
            edge,
        }))
    }

    /// Draws a pixel once for each output and returns the values there, or `None` for the background, where the
    /// first one is 0. `line_width` means what the outputs use it for.
    async fn pick_values<const N: usize>(
        &self,
        size: [u32; 2],
        camera: &Camera,
        settings: &Settings,
        [x, y]: [u32; 2],
        line_width: f32,
        outputs: [u32; N],
    ) -> Result<Option<[u32; N]>, Error> {
        let Some(scene) = &self.scene else {
            return Ok(None);
        };
        if x >= size[0] || y >= size[1] {
            return Ok(None);
        }
        // Lines are hard to hit, so what is between them counts
        let settings = settings.only_surfaces();
        let layers: &[u32] = if scene.is_see_through(&settings) {
            &[LAYER_OPAQUE, LAYER_SEE_THROUGH]
        } else {
            &[0]
        };

        let owned_view = |format, usage| self.owned_view(size, format, usage);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let color = owned_view(COLOR_FORMAT, usage | wgpu::TextureUsages::COPY_SRC);
        let depth = owned_view(DEPTH_FORMAT, usage);
        for layer in layers {
            let buffer = OwnedBuffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("picked"),
                size: size_of::<[u32; N]>() as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            for (i, output) in outputs.into_iter().enumerate() {
                let globals = Globals {
                    output,
                    line_width,
                    layer: *layer,
                    transparency: scene.transparency(&settings),
                    ..Globals::new(camera, size, &settings)
                };
                self.queue
                    .write_buffer(&self.globals[MAIN], 0, bytemuck::bytes_of(&globals));
                let mut encoder = self.device.create_command_encoder(&Default::default());
                let mut pass = scene_pass(&mut encoder, &color, &depth, wgpu::Color::TRANSPARENT);
                pass.set_scissor_rect(x, y, 1, 1);
                scene.draw(&mut pass, MAIN, &self.pipelines, &settings);
                drop(pass);
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        ..color.texture().as_image_copy()
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 4 * i as u64,
                            ..Default::default()
                        },
                    },
                    wgpu::Extent3d::default(),
                );
                // The globals change for the next output
                self.queue.submit([encoder.finish()]);
            }
            self.wait_for(&buffer).await?;
            let bytes = buffer
                .get_mapped_range(..)
                .map_err(|error| Error::NoGpu(error.to_string()))?;
            let values: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
            let values = std::array::from_fn(|i| values[i]);
            if values[0] != 0 {
                return Ok(Some(values));
            }
        }
        Ok(None)
    }

    /// Waits until a buffer can be read.
    async fn wait_for(&self, buffer: &wgpu::Buffer) -> Result<(), Error> {
        type State = (Option<Result<(), wgpu::BufferAsyncError>>, Option<Waker>);
        let state = Arc::new(Mutex::new(State::default()));
        let shared = state.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let mut state = shared.lock().unwrap_or_else(|error| error.into_inner());
            state.0 = Some(result);
            let waker = state.1.take();
            drop(state);
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        // Browsers do this on their own
        #[cfg(not(target_arch = "wasm32"))]
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| Error::NoGpu(error.to_string()))?;
        std::future::poll_fn(|context| {
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            match state.0.take() {
                Some(result) => Poll::Ready(result),
                None => {
                    state.1 = Some(context.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
        .map_err(|error| Error::NoGpu(error.to_string()))
    }
}
