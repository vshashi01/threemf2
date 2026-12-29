use std::ops::Range;
use std::thread::{self, ScopedJoinHandle};

use threemf2::model::domain::mesh::Mesh;
use threemf2::package::Error;

use crate::euc::buffer::Buffer2d;
use crate::euc::texture::{Target, Texture};
use crate::mesh_pipeline::VertexIn;
use crate::rgba::Rgba;
use crate::scene::{MeshEntry, Scene, vertex_position};

/// A thread with fewer triangles takes longer to start than it saves.
const MIN_TRIANGLES_PER_THREAD: usize = 1000;

/// Every thread but the first fills and merges an image of its own. It needs one more triangle for
/// this many pixels to be worth that.
const PIXELS_PER_TRIANGLE: usize = 256;

/// The most memory that the images of the threads take together, in bytes.
const MAX_IMAGE_MEMORY: usize = 256 * 1024 * 1024;

/// The meshes of a scene as one long list of triangles, copy after copy, which threads can share.
pub struct MeshList<'s, 'a> {
    /// Every mesh with the places it is drawn at.
    meshes: Vec<(&'s Mesh, Vec<&'s MeshEntry<'a>>)>,
    triangle_count: usize,
}

impl<'s, 'a> MeshList<'s, 'a> {
    pub fn new(scene: &'s Scene<'a>) -> Self {
        let meshes = scene.mesh_copies();
        let triangle_count = meshes
            .iter()
            .map(|(mesh, entries)| mesh.triangles.triangle.len() * entries.len())
            .sum();
        Self {
            meshes,
            triangle_count,
        }
    }

    /// Returns how many threads to use for an image with this many pixels.
    pub fn thread_count(&self, pixels: usize) -> usize {
        let available = thread::available_parallelism().map_or(1, |n| n.get());
        self.limit_threads(available, pixels)
    }

    fn limit_threads(&self, available: usize, pixels: usize) -> usize {
        let triangles_per_thread = MIN_TRIANGLES_PER_THREAD + pixels / PIXELS_PER_TRIANGLE;
        let image_memory = pixels * (size_of::<Rgba>() + size_of::<f32>());
        // The first thread draws into the final image
        let images = MAX_IMAGE_MEMORY / image_memory.max(1);
        available
            .min(self.triangle_count / triangles_per_thread)
            .min(images.saturating_add(1))
            .max(1)
    }

    /// Draws all triangles into buffers that nothing was drawn into yet. The result does not depend
    /// on the number of threads.
    ///
    /// `draw` gets some of the triangles of a copy, and has to keep the nearest depth, and the first
    /// one of equal depths.
    pub fn draw_surfaces(
        &self,
        threads: usize,
        color_buffer: &mut Buffer2d<Rgba>,
        depth_buffer: &mut Buffer2d<f32>,
        draw: impl Fn(&MeshEntry, &[VertexIn], &mut Buffer2d<Rgba>, &mut Buffer2d<f32>) + Sync,
    ) -> Result<(), Error> {
        let size = color_buffer.size();
        let draw_range = |range, colors: &mut Buffer2d<Rgba>, depths: &mut Buffer2d<f32>| {
            self.for_each_copy(range, |entry, vertices| {
                draw(entry, vertices, colors, depths)
            })
        };

        let mut ranges = self.ranges(threads);
        let first_range = ranges.next().unwrap_or_default();
        let images = thread::scope(|scope| {
            let handles: Vec<_> = ranges
                .map(|range| {
                    scope.spawn(|| {
                        // Only what is nearer than the far end is copied from it
                        let mut colors = Buffer2d::fill(size, Rgba([0; 4]));
                        let mut depths = Buffer2d::fill(size, 1.0);
                        draw_range(range, &mut colors, &mut depths)?;
                        Ok::<_, Error>((colors, depths))
                    })
                })
                .collect();
            draw_range(first_range, color_buffer, depth_buffer)?;
            handles.into_iter().map(join).collect::<Result<Vec<_>, _>>()
        })?;

        if !images.is_empty() {
            merge(&images, color_buffer, depth_buffer);
        }
        Ok(())
    }

    /// Paints the pixels that `draw` marks in one color. `draw` gets some of the triangles of a
    /// copy, and must not write to the depth.
    pub fn draw_wireframes(
        &self,
        threads: usize,
        color: Rgba,
        color_buffer: &mut Buffer2d<Rgba>,
        depth_buffer: &Buffer2d<f32>,
        draw: impl Fn(&MeshEntry, &[VertexIn], &mut Buffer2d<bool>, &mut ReadOnlyDepth) + Sync,
    ) -> Result<(), Error> {
        let size = color_buffer.size();
        let marks = thread::scope(|scope| {
            let handles: Vec<_> = self
                .ranges(threads)
                .map(|range| {
                    scope.spawn(|| {
                        let mut marks = Buffer2d::fill(size, false);
                        self.for_each_copy(range, |entry, vertices| {
                            draw(
                                entry,
                                vertices,
                                &mut marks,
                                &mut ReadOnlyDepth(depth_buffer),
                            )
                        })?;
                        Ok::<_, Error>(marks)
                    })
                })
                .collect();
            handles.into_iter().map(join).collect::<Result<Vec<_>, _>>()
        })?;

        for marks in &marks {
            for (pixel, marked) in color_buffer.raw_mut().iter_mut().zip(marks.raw()) {
                if *marked {
                    *pixel = color;
                }
            }
        }
        Ok(())
    }

    /// Splits the triangles into a range for each thread.
    fn ranges(&self, threads: usize) -> impl Iterator<Item = Range<usize>> + use<> {
        let count = self.triangle_count;
        let length = count.div_ceil(threads.max(1)).max(1);
        (0..count)
            .step_by(length)
            .map(move |start| start..(start + length).min(count))
    }

    /// Calls `draw` for every copy with triangles in the range, with only these triangles. The
    /// triangles of a mesh are prepared once for all of its copies, and only kept that long.
    fn for_each_copy(
        &self,
        range: Range<usize>,
        mut draw: impl FnMut(&MeshEntry, &[VertexIn]),
    ) -> Result<(), Error> {
        let mut start = 0;
        for (mesh, entries) in &self.meshes {
            let count = mesh.triangles.triangle.len();
            let end = start + count * entries.len();
            let covered = range.start.max(start)..range.end.min(end);
            if !covered.is_empty() {
                let first = (covered.start - start) / count;
                let last = (covered.end - 1 - start) / count;
                let triangles_of = |copy: usize| {
                    let copy_start = start + copy * count;
                    let first = covered.start.max(copy_start) - copy_start;
                    first..covered.end.min(copy_start + count) - copy_start
                };
                let prepared = if first == last {
                    triangles_of(first)
                } else {
                    0..count
                };
                let vertices = triangle_vertices(mesh, prepared.clone())?;
                for (copy, entry) in entries.iter().enumerate().take(last + 1).skip(first) {
                    let triangles = triangles_of(copy);
                    let corner = |triangle: usize| (triangle - prepared.start) * 3;
                    draw(
                        entry,
                        &vertices[corner(triangles.start)..corner(triangles.end)],
                    );
                }
            }
            start = end;
        }
        Ok(())
    }
}

/// The depth for pipelines that only compare with it, so that several threads can use it.
pub struct ReadOnlyDepth<'a>(&'a Buffer2d<f32>);

impl Texture<2> for ReadOnlyDepth<'_> {
    type Index = usize;
    type Texel = f32;

    fn size(&self) -> [usize; 2] {
        self.0.size()
    }

    fn read(&self, index: [usize; 2]) -> f32 {
        self.0.read(index)
    }
}

impl Target for ReadOnlyDepth<'_> {
    unsafe fn read_exclusive_unchecked(&self, x: usize, y: usize) -> f32 {
        // Safety: the caller keeps to the size, and nothing writes while this is borrowed
        unsafe { self.0.read_unchecked([x, y]) }
    }

    unsafe fn write_exclusive_unchecked(&self, _x: usize, _y: usize, _texel: f32) {
        unreachable!("the depth is read only");
    }
}

fn join<T>(handle: ScopedJoinHandle<'_, T>) -> T {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Adds the nearer pixels of the images. The first one of equal depths stays, as if everything was
/// drawn in this order.
fn merge(
    images: &[(Buffer2d<Rgba>, Buffer2d<f32>)],
    color_buffer: &mut Buffer2d<Rgba>,
    depth_buffer: &mut Buffer2d<f32>,
) {
    let threads = images.len() + 1;
    let length = color_buffer.raw().len().div_ceil(threads).max(1);
    let parts = color_buffer
        .raw_mut()
        .chunks_mut(length)
        .zip(depth_buffer.raw_mut().chunks_mut(length))
        .enumerate();
    thread::scope(|scope| {
        for (index, (colors, depths)) in parts {
            scope.spawn(move || {
                let pixels = index * length..index * length + colors.len();
                for (new_colors, new_depths) in images {
                    let new_colors = &new_colors.raw()[pixels.clone()];
                    let new_depths = &new_depths.raw()[pixels.clone()];
                    for i in 0..colors.len() {
                        if new_depths[i] < depths[i] {
                            depths[i] = new_depths[i];
                            colors[i] = new_colors[i];
                        }
                    }
                }
            });
        }
    });
}

/// Returns the corners of some triangles of the mesh, with the normals of the triangles.
fn triangle_vertices(mesh: &Mesh, range: Range<usize>) -> Result<Vec<VertexIn>, Error> {
    let mut vertices = Vec::with_capacity(range.len() * 3);

    let triangles = &mesh.triangles.triangle[range.clone()];
    for (index, triangle) in range.zip(triangles) {
        let p0 = vertex_position(mesh, triangle.v1)?;
        let p1 = vertex_position(mesh, triangle.v2)?;
        let p2 = vertex_position(mesh, triangle.v3)?;

        //all threemf Mesh is expected to have CCW winding order (Right hand rule)
        let [a, b, c] = [p0, p1, p2].map(|p| p.as_dvec3());
        let normal = (b - a)
            .cross(c - a)
            .try_normalize()
            .map_or(glam::Vec3::ZERO, |normal| normal.as_vec3());

        vertices.extend([(p0, 0), (p1, 1), (p2, 2)].map(|(pos, corner)| VertexIn {
            pos,
            normal,
            triangle: index as u32,
            corner,
        }));
    }

    Ok(vertices)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::test_util::{cuboid, translation};

    /// However the triangles are split, every one of every copy is drawn once and in order.
    #[test]
    fn test_ranges_cover_every_triangle_once() {
        let [a, b] = [1.0, 2.0].map(|size| cuboid([0.0; 3], [size; 3]).mesh());
        let shifts = [0.0, 1.0, 2.0].map(|x| translation(x, 0.0, 0.0));
        let scene = Scene::new()
            .with_mesh(&a, Some(&shifts[0]))
            .with_mesh(&a, Some(&shifts[1]))
            .with_mesh(&b, Some(&shifts[2]));
        let list = MeshList::new(&scene);
        let expected: Vec<(f32, u32)> = [0.0, 1.0, 2.0]
            .into_iter()
            .flat_map(|x| (0..12).map(move |triangle| (x, triangle)))
            .collect();
        for threads in 1..=40 {
            let mut drawn = Vec::new();
            for range in list.ranges(threads) {
                list.for_each_copy(range, |entry, vertices| {
                    let x = entry.transform.w_axis.x;
                    drawn.extend(vertices.chunks(3).map(|corners| (x, corners[0].triangle)));
                })
                .unwrap();
            }
            assert_eq!(drawn, expected, "{threads} threads");
            assert!(list.ranges(threads).count() <= threads);
        }
    }

    #[test]
    fn test_thread_count() {
        let list = |triangle_count| MeshList {
            meshes: Vec::new(),
            triangle_count,
        };
        assert_eq!(list(0).limit_threads(16, 256 * 256), 1);
        assert_eq!(list(1000).limit_threads(16, 256 * 256), 1);
        assert_eq!(list(1_000_000).limit_threads(16, 256 * 256), 16);
        assert_eq!(list(1_000_000).limit_threads(1, 256 * 256), 1);
        // 32 MB for each image
        assert_eq!(list(100_000_000).limit_threads(16, 2048 * 2048), 9);
        assert_eq!(list(100_000_000).limit_threads(16, 8000 * 8000), 1);
    }
}
