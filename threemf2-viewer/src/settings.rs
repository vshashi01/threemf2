//! How to draw a scene.

use crate::layers::LayerView;
use crate::platform::Platform;
use crate::section::Section;

const MAX_SMOOTHING: u32 = 4;
/// Shares no divisor with the number of samples, so that every sample gets its turn.
const SAMPLE_STEP: u32 = 7;
/// How to draw a scene. The defaults are those of the thumbnails.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub background_color: [u8; 3],
    /// Color of everything without a color of its own, except beam lattices.
    pub mesh_color: [u8; 3],
    /// Color of the triangles of meshes that are seen from behind.
    pub back_face_color: [u8; 3],
    pub beam_lattice_color: [u8; 3],
    pub wireframe_color: [u8; 3],
    /// Width of thin lines, such as the wireframe and the grid, in pixels. Open edges and others are wider by the
    /// same factor. Larger images need wider lines to look the same.
    pub line_width: f32,
    /// Color of the outline around selected objects. It is also visible through other objects.
    pub outline_color: [u8; 3],
    /// Width of the outline in pixels, at most 16.
    pub outline_width: f32,
    /// Color of everything that is a support, instead of its own colors. `None` draws supports like all other
    /// objects, as thumbnails do.
    pub support_color: Option<[u8; 3]>,
    /// Color of the edges of meshes that do not join exactly two triangles, which a manifold mesh does not have.
    /// They show through whatever is in front of them. `None` does not draw them, as in thumbnails.
    pub open_edge_color: Option<[u8; 3]>,
    /// Draws arrows along the axes at the origin of the file, with this length in pixels: X in red, Y in green
    /// and Z in blue. They are faint where something is in front of them.
    pub origin_axes: Option<f32>,
    /// Draws an endless grid on the XY plane through the origin in this color. Its cells are 1, 10, 100 and so on
    /// times [`grid_unit`](Self::grid_unit) wide, depending on the zoom.
    pub grid_color: Option<[u8; 3]>,
    /// The size of the unit of the grid, in the unit of the file.
    pub grid_unit: f32,
    /// Draws the edges and the floor of a build platform, unless it has [wrong sizes](Platform::is_valid).
    pub platform: Option<Platform>,
    pub platform_color: [u8; 3],
    /// How to draw displacement meshes.
    pub displacement: DisplacementView,
    /// Draws the objects with the colors of the model.
    pub model_colors: bool,
    /// Draws the edges of meshes. Other kinds of objects have none.
    pub wireframe: bool,
    /// Draws the surface of everything but beam lattices, which are always drawn.
    pub surface: bool,
    /// Draws colors of the model that are not opaque as see-through. Thumbnails do not.
    pub transparency: bool,
    /// How visible the objects in [`Selection::see_through`](crate::Selection::see_through) are, from 0.05 to 0.95.
    pub opacity: f32,
    /// Which layers of slices or toolpaths to draw.
    pub layers: LayerView,
    /// Cuts the scene open. Slices and toolpaths are not cut.
    pub section: Option<Section>,
    /// Smooths edges and thin parts with this many samples in both directions of a pixel, from 1 to 4.
    /// Each takes a pass over the scene, see [`Settings::passes`].
    pub smoothing: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            background_color: [245, 245, 245],
            mesh_color: [100, 149, 237],
            back_face_color: [128, 128, 128],
            beam_lattice_color: [255, 255, 0],
            wireframe_color: [0, 0, 0],
            line_width: 1.0,
            outline_color: [255, 0, 170],
            outline_width: 3.0,
            support_color: None,
            open_edge_color: None,
            origin_axes: None,
            grid_color: None,
            grid_unit: 1.0,
            platform: None,
            platform_color: [70, 130, 180],
            displacement: DisplacementView::Image,
            model_colors: true,
            wireframe: false,
            surface: true,
            transparency: false,
            opacity: 0.3,
            layers: LayerView::default(),
            section: None,
            smoothing: 1,
        }
    }
}

/// How to draw the displaced triangles of displacement meshes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplacementView {
    /// Where the displacement puts them, in the colors of the mesh. While a [filled](Section::is_filled) section
    /// cuts the scene, they are drawn like [`Image`](Self::Image).
    Shape,
    /// Flat, with the image of the displacement on them, as in thumbnails.
    Image,
    /// Flat, in the colors of the mesh.
    Off,
}

impl Settings {
    /// Returns how displaced triangles are really drawn.
    pub(crate) fn displacement_view(&self) -> DisplacementView {
        let is_filled = self.section.is_some_and(|section| section.is_filled);
        if is_filled && self.displacement == DisplacementView::Shape {
            return DisplacementView::Image;
        }
        self.displacement
    }

    /// Returns how many passes an image takes, see [`Renderer::render_pass`](crate::Renderer::render_pass).
    pub fn passes(&self) -> u32 {
        self.samples().pow(2)
    }

    pub(crate) fn samples(&self) -> u32 {
        self.smoothing.clamp(1, MAX_SMOOTHING)
    }

    /// Returns where a pass looks in a pixel, from its center.
    pub(crate) fn sample_offset(&self, pass: u32) -> [f32; 2] {
        let samples = self.samples();
        // Starts near the center and jumps around it, as the image is also shown before the last pass
        let index = (self.passes() / 2 + pass * SAMPLE_STEP) % self.passes();
        [index % samples, index / samples].map(|i| (i as f32 + 0.5) / samples as f32 - 0.5)
    }

    /// Returns settings that draw all surfaces and no lines, to find out where objects are.
    pub(crate) fn only_surfaces(&self) -> Self {
        Self {
            surface: true,
            wireframe: false,
            open_edge_color: None,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pass looks at another place, and together they cover the pixel evenly
    #[test]
    fn test_samples_of_passes() {
        for smoothing in 1..=MAX_SMOOTHING {
            let settings = Settings {
                smoothing,
                ..Default::default()
            };
            let mut offsets: Vec<_> = (0..settings.passes())
                .map(|pass| settings.sample_offset(pass))
                .collect();
            let sum = offsets
                .iter()
                .fold([0.0; 2], |sum, [x, y]| [sum[0] + x, sum[1] + y]);
            assert!(sum.iter().all(|sum| sum.abs() < 1e-5), "{sum:?}");
            offsets.sort_by(|a, b| a.partial_cmp(b).unwrap());
            offsets.dedup();
            assert_eq!(offsets.len(), smoothing.pow(2) as usize);
        }
    }
}
