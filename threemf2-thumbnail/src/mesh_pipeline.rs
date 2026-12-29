use glam::{Vec3, Vec4Swizzles};

use crate::{
    euc::{
        self,
        math::{Unit, WeightedSum},
        pipeline::{AaMode, CoordinateMode, DepthMode, Pipeline},
        primitives::{LineTriangleList, TriangleList},
        rasterizer::{CullMode, TriangleConfig},
    },
    lighting::Lighting,
    materials::MeshPaint,
    ray::ScreenRect,
    rgba::Rgba,
};

/// How much farther away back faces are drawn. More than the rounding errors of the depth.
const BACK_FACE_DEPTH_BIAS: f32 = 1e-6;

#[derive(Debug)]
pub struct VertexIn {
    pub pos: Vec3,
    /// Normal of the triangle, zero if it has no area.
    pub normal: Vec3,
    /// Position of the triangle in the mesh.
    pub triangle: u32,
    /// Which corner of the triangle this is, from 0 to 2.
    pub corner: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct SurfaceVertexOut {
    pub world_normal: Vec3,
    pub color: Rgba,
    pub is_back_face: bool,
    pub triangle: u32,
    /// How much each corner of the triangle counts.
    pub weights: Vec3,
}

impl WeightedSum for SurfaceVertexOut {
    fn weighted_sum<const N: usize>(values: [Self; N], weights: [f32; N]) -> Self {
        let mut world_normal = Vec3::ZERO;
        let mut corner_weights = Vec3::ZERO;
        let mut r: f32 = 0.0;
        let mut g: f32 = 0.0;
        let mut b: f32 = 0.0;
        let mut a: f32 = 0.0;

        for i in 0..N {
            let w = weights[i];
            world_normal += values[i].world_normal * w;
            corner_weights += values[i].weights * w;
            r += values[i].color.0[0] as f32 * w;
            g += values[i].color.0[1] as f32 * w;
            b += values[i].color.0[2] as f32 * w;
            a += values[i].color.0[3] as f32 * w;
        }

        Self {
            world_normal,
            color: Rgba([r as u8, g as u8, b as u8, a as u8]),
            is_back_face: values[0].is_back_face,
            triangle: values[0].triangle,
            weights: corner_weights,
        }
    }
}

/// The colors of a mesh that differ between its triangles or within them.
pub struct TrianglePaint<'a> {
    pub paint: &'a MeshPaint,
    /// The first triangle that is drawn.
    pub first_triangle: u32,
    /// The area of every drawn triangle on the screen, in pixels.
    pub pixel_areas: Vec<f32>,
}

pub struct ColoredMesh<'a> {
    // Transforms
    pub model: glam::Mat4,         // Instance transforms
    pub view_proj: glam::Mat4,     // Projection * View
    pub normal_matrix: glam::Mat3, // transpose(inverse(model))

    // Light and camera
    pub lighting: Lighting,

    pub mesh_color: Rgba,
    /// Used for the triangles that are seen from behind.
    pub back_face_color: Rgba,
    /// The pixels that the triangles can cover.
    pub area: ScreenRect,
    /// Used instead of `mesh_color` where it has a color.
    pub paint: Option<TrianglePaint<'a>>,
}

impl<'r> Pipeline<'r> for ColoredMesh<'_> {
    type Vertex = VertexIn;

    type VertexData = SurfaceVertexOut;

    type Primitives = TriangleList;

    type Fragment = Rgba;

    type Pixel = Rgba;

    fn depth_mode(&self) -> DepthMode {
        DepthMode::LESS_WRITE
    }

    fn target_area(&self, _target_size: [usize; 2]) -> ([usize; 2], [usize; 2]) {
        (self.area.min, self.area.max)
    }

    fn coordinate_mode(&self) -> CoordinateMode {
        // Bottom Left is 0,0
        CoordinateMode::OPENGL
    }

    fn vertex(&self, vs_in: &VertexIn) -> ([f32; 4], SurfaceVertexOut) {
        let local_pos = glam::Vec4::new(vs_in.pos[0], vs_in.pos[1], vs_in.pos[2], 1.0);

        // ---- Model → World
        let world_pos4 = self.model * local_pos;

        // ---- Normal → World
        let mut world_normal = (self.normal_matrix * vs_in.normal).normalize_or_zero();
        let is_back_face = world_normal.dot(self.lighting.view_dir) > 0.0;
        if is_back_face {
            // Lit from the side that is seen
            world_normal = -world_normal;
        }

        // ---- World → Clip (camera)
        let mut clip_pos = self.view_proj * world_pos4;
        if is_back_face {
            // Where a back face meets a front face, the front face is drawn
            clip_pos.z += BACK_FACE_DEPTH_BIAS * clip_pos.w;
        }

        if vs_in.normal == Vec3::ZERO {
            // All corners in one place, which the rasterizer leaves out: rounding could give the
            // triangle an area on the screen, but it has no side to light
            clip_pos = glam::Vec4::W;
        }

        (
            [clip_pos.x, clip_pos.y, clip_pos.z, clip_pos.w],
            SurfaceVertexOut {
                world_normal,
                color: if is_back_face {
                    self.back_face_color
                } else {
                    self.mesh_color
                },
                is_back_face,
                triangle: vs_in.triangle,
                weights: Vec3::AXES[vs_in.corner as usize],
            },
        )
    }

    fn fragment(&self, vs_out: Self::VertexData) -> Rgba {
        let paint = self.paint.as_ref().filter(|_| !vs_out.is_back_face);
        let own_color = paint.and_then(|colors| {
            let triangle = vs_out.triangle as usize;
            let area = colors.pixel_areas[triangle - colors.first_triangle as usize];
            colors
                .paint
                .color(triangle, vs_out.weights.to_array(), area)
        });
        self.lighting
            .shade(own_color.unwrap_or(vs_out.color), vs_out.world_normal)
    }

    fn blend(&self, _old: Self::Pixel, new: Self::Fragment) -> Self::Pixel {
        new
    }

    fn aa_mode(&self) -> euc::pipeline::AaMode {
        match self.paint {
            // This mode takes the color only at every fourth pixel, which would blur the paint
            Some(_) => AaMode::None,
            None => AaMode::Msaa { level: 2 },
        }
    }

    fn rasterizer_config(
            &self,
    ) -> <<Self::Primitives as euc::primitives::PrimitiveKind<Self::VertexData>>::Rasterizer as euc::rasterizer::Rasterizer>::Config{
        TriangleConfig {
            cull_mode: CullMode::None,
            // The camera mirrors as well, because clip space has another handedness
            mirrored: (self.model.determinant() < 0.0) == (self.view_proj.determinant() < 0.0),
        }
    }
}

/// Marks the pixels that the edges of the triangles cover.
pub struct WireframeMesh {
    pub model: glam::Mat4,
    pub view_proj: glam::Mat4,
    /// How much nearer the lines are drawn, so that surfaces do not hide their own edges.
    pub depth_bias: f32,
    /// Moves the lines on the screen, in clip space.
    pub offset: glam::Vec2,
}

impl<'r> Pipeline<'r> for WireframeMesh {
    type Vertex = VertexIn;

    type VertexData = Unit;

    type Primitives = LineTriangleList;

    type Fragment = Unit;

    type Pixel = bool;

    fn depth_mode(&self) -> DepthMode {
        // Hidden edges are left out, but edges do not hide anything themselves
        DepthMode::LESS_PASS
    }

    fn coordinate_mode(&self) -> CoordinateMode {
        CoordinateMode::OPENGL
    }

    fn vertex(&self, vertex: &VertexIn) -> ([f32; 4], Unit) {
        let local_pos = glam::Vec4::new(vertex.pos.x, vertex.pos.y, vertex.pos.z, 1.0);
        let world_pos = self.model * local_pos;
        let clip_pos = self.view_proj * world_pos;

        (
            [
                clip_pos.x + self.offset.x,
                clip_pos.y + self.offset.y,
                clip_pos.z - self.depth_bias,
                clip_pos.w,
            ],
            Unit,
        )
    }

    fn fragment(&self, _: Unit) -> Unit {
        Unit
    }

    fn blend(&self, _old: bool, _new: Unit) -> bool {
        true
    }
}
