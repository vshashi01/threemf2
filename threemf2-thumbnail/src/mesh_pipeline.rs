use glam::{Vec3, Vec4Swizzles};

use crate::{
    euc::{
        self,
        math::WeightedSum,
        pipeline::{AaMode, CoordinateMode, DepthMode, Pipeline},
        primitives::{LineTriangleList, TriangleList},
        rasterizer::{CullMode, TriangleConfig},
    },
    lighting::Lighting,
    materials::MeshPaint,
    rgba::Rgba,
};

/// How much farther away back faces are drawn. More than the rounding errors of the depth.
const BACK_FACE_DEPTH_BIAS: f32 = 1e-6;

#[derive(Debug)]
pub struct VertexIn {
    pub pos: Vec3,
    pub normal: Vec3,
    /// Position of the triangle in the mesh.
    pub triangle: u32,
    /// Which corner of the triangle this is, from 0 to 2.
    pub corner: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct SurfaceVertexOut {
    pub world_pos: Vec3,
    pub world_normal: Vec3,
    pub color: Rgba,
    pub is_back_face: bool,
    pub light_ndc: Vec3,
    pub triangle: u32,
    /// How much each corner of the triangle counts.
    pub weights: Vec3,
}

impl WeightedSum for SurfaceVertexOut {
    fn weighted_sum<const N: usize>(values: [Self; N], weights: [f32; N]) -> Self {
        let mut world_pos = Vec3::ZERO;
        let mut world_normal = Vec3::ZERO;
        let mut light_ndc = Vec3::ZERO;
        let mut corner_weights = Vec3::ZERO;
        let mut r: f32 = 0.0;
        let mut g: f32 = 0.0;
        let mut b: f32 = 0.0;
        let mut a: f32 = 0.0;

        for i in 0..N {
            let w = weights[i];
            world_pos += values[i].world_pos * w;
            world_normal += values[i].world_normal * w;
            light_ndc += values[i].light_ndc * w;
            corner_weights += values[i].weights * w;
            r += values[i].color.0[0] as f32 * w;
            g += values[i].color.0[1] as f32 * w;
            b += values[i].color.0[2] as f32 * w;
            a += values[i].color.0[3] as f32 * w;
        }

        Self {
            world_pos,
            world_normal,
            light_ndc,
            color: Rgba([r as u8, g as u8, b as u8, a as u8]),
            is_back_face: values[0].is_back_face,
            triangle: values[0].triangle,
            weights: corner_weights,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WireframeVertexOut {
    pub world_pos: Vec3,
    //pub world_normal: Vec3,
    pub vertex_color: Rgba,
}

impl WeightedSum for WireframeVertexOut {
    fn weighted_sum<const N: usize>(values: [Self; N], weights: [f32; N]) -> Self {
        let mut world_pos = Vec3::ZERO;
        //let mut world_normal = Vec3::ZERO;
        let mut r: f32 = 0.0;
        let mut g: f32 = 0.0;
        let mut b: f32 = 0.0;
        let mut a: f32 = 0.0;

        for i in 0..N {
            let w = weights[i];
            world_pos += values[i].world_pos * w;
            // world_normal += values[i].world_normal * w;
            r += values[i].vertex_color.0[0] as f32 * w;
            g += values[i].vertex_color.0[1] as f32 * w;
            b += values[i].vertex_color.0[2] as f32 * w;
            a += values[i].vertex_color.0[3] as f32 * w;
        }

        Self {
            world_pos,
            //world_normal,
            vertex_color: Rgba([r as u8, g as u8, b as u8, a as u8]),
        }
    }
}

/// The colors of a mesh that differ between its triangles or within them.
pub struct TrianglePaint<'a> {
    pub paint: &'a MeshPaint,
    /// The area of every triangle on the screen, in pixels.
    pub pixel_areas: Vec<f32>,
}

pub struct ColoredMesh<'a> {
    // Transforms
    pub model: glam::Mat4,           // Instance transforms
    pub view_proj: glam::Mat4,       // Projection * View
    pub light_view_proj: glam::Mat4, // LightProjection * LightView
    pub normal_matrix: glam::Mat3,   // transpose(inverse(model))

    // Light and camera
    pub lighting: Lighting,

    pub mesh_color: Rgba,
    /// Used for the triangles that are seen from behind.
    pub back_face_color: Rgba,
    /// The direction in which the camera looks, in world space.
    pub view_direction: Vec3,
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

    fn coordinate_mode(&self) -> CoordinateMode {
        // Bottom Left is 0,0
        CoordinateMode::OPENGL
    }

    fn vertex(&self, vs_in: &VertexIn) -> ([f32; 4], SurfaceVertexOut) {
        let local_pos = glam::Vec4::new(vs_in.pos[0], vs_in.pos[1], vs_in.pos[2], 1.0);

        // ---- Model → World
        let world_pos4 = self.model * local_pos;
        let world_pos = world_pos4.xyz();

        // ---- Normal → World
        let mut world_normal = (self.normal_matrix * vs_in.normal).normalize();
        let is_back_face = world_normal.dot(self.view_direction) > 0.0;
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

        // ---- World → Light Clip (shadows)
        let light_clip = self.light_view_proj * world_pos4;
        let light_ndc = light_clip.xyz() / light_clip.w;

        (
            [clip_pos.x, clip_pos.y, clip_pos.z, clip_pos.w],
            SurfaceVertexOut {
                world_pos,
                world_normal,
                light_ndc,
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
            let area = colors.pixel_areas[triangle];
            colors
                .paint
                .color(triangle, vs_out.weights.to_array(), area)
        });
        self.lighting.shade(
            own_color.unwrap_or(vs_out.color),
            vs_out.world_pos,
            vs_out.world_normal,
        )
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
            mirrored: self.model.determinant() < 0.0,
        }
    }
}

pub struct WireframeMesh {
    pub model: glam::Mat4,
    pub view_proj: glam::Mat4,
    pub wireframe_color: Rgba,
    /// How much nearer the lines are drawn, so that surfaces do not hide their own edges.
    pub depth_bias: f32,
    /// Moves the lines on the screen, in clip space.
    pub offset: glam::Vec2,
}

impl<'r> Pipeline<'r> for WireframeMesh {
    type Vertex = VertexIn;

    type VertexData = WireframeVertexOut;

    type Primitives = LineTriangleList;

    type Fragment = Rgba;

    type Pixel = Rgba;

    fn depth_mode(&self) -> DepthMode {
        // Hidden edges are left out, but edges do not hide anything themselves
        DepthMode::LESS_PASS
    }

    fn coordinate_mode(&self) -> CoordinateMode {
        CoordinateMode::OPENGL
    }

    fn vertex(&self, vertex: &VertexIn) -> ([f32; 4], Self::VertexData) {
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
            WireframeVertexOut {
                world_pos: glam::Vec3::new(world_pos.x, world_pos.y, world_pos.z),
                vertex_color: self.wireframe_color,
            },
        )
    }

    fn fragment(&self, vs_out: Self::VertexData) -> Self::Fragment {
        vs_out.vertex_color
    }

    fn blend(&self, _old: Self::Pixel, new: Self::Fragment) -> Self::Pixel {
        new
    }

    fn aa_mode(&self) -> euc::pipeline::AaMode {
        AaMode::Msaa { level: 2 }
    }
}
