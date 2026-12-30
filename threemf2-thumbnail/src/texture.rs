//! Texture images, sampled at texture coordinates.

use std::fmt;
use std::io::Cursor;
use std::sync::OnceLock;

use glam::{Vec2, Vec4};
use image::{ImageReader, RgbaImage};
use threemf2::model::domain::displacement::{self, Displacement2D};
use threemf2::model::domain::material::{Filter, Texture2D, TileStyle};

/// A texture image. It is only decoded when it is first needed.
pub struct Texture {
    /// The path of the image in the package.
    name: String,
    bytes: Vec<u8>,
    /// The image, followed by versions of half the size each. Empty if it cannot be decoded.
    levels: OnceLock<Vec<RgbaImage>>,
    tile_styles: [TileStyle; 2],
    filter: Filter,
}

impl fmt::Debug for Texture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Texture")
            .field("bytes", &self.bytes.len())
            .field("tile_styles", &self.tile_styles)
            .field("filter", &self.filter)
            .finish()
    }
}

impl Texture {
    pub fn new(texture: &Texture2D, bytes: Vec<u8>) -> Self {
        Self {
            name: texture.path.to_string(),
            bytes,
            levels: OnceLock::new(),
            tile_styles: [&texture.tilestyleu, &texture.tilestylev]
                .map(|style| style.unwrap_or_default()),
            filter: texture.filter.unwrap_or_default(),
        }
    }

    /// Creates a texture that shows the image of a displacement.
    pub fn of_displacement(displacement: &Displacement2D, bytes: Vec<u8>) -> Self {
        let tile_style = |style: &Option<displacement::TileStyle>| match style {
            None | Some(displacement::TileStyle::Wrap) => TileStyle::Wrap,
            Some(displacement::TileStyle::Mirror) => TileStyle::Mirror,
            Some(displacement::TileStyle::Clamp) => TileStyle::Clamp,
            Some(displacement::TileStyle::None) => TileStyle::None,
        };
        Self {
            name: displacement.path.to_string(),
            bytes,
            levels: OnceLock::new(),
            tile_styles: [&displacement.tilestyleu, &displacement.tilestylev].map(tile_style),
            filter: match displacement.filter {
                None | Some(displacement::Filter::Auto) => Filter::Auto,
                Some(displacement::Filter::Linear) => Filter::Linear,
                Some(displacement::Filter::Nearest) => Filter::Nearest,
            },
        }
    }

    /// Returns the path of the image in the package.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn tile_styles(&self) -> [TileStyle; 2] {
        self.tile_styles
    }

    pub fn filter(&self) -> Filter {
        self.filter
    }

    /// Returns the image, followed by versions of half the size each. Empty if it cannot be read.
    pub fn levels(&self) -> &[RgbaImage] {
        self.levels.get_or_init(|| {
            // The reader limits how much memory a damaged image can use
            let image = ImageReader::new(Cursor::new(&self.bytes))
                .with_guessed_format()
                .ok()
                .and_then(|reader| reader.decode().ok())
                .map(|image| image.to_rgba8())
                .filter(|image| image.width() > 0 && image.height() > 0);

            let mut levels = Vec::from_iter(image);
            // Other filters always use the original size
            if self.filter == Filter::Auto {
                while let Some(last) = levels.last()
                    && (last.width() > 1 || last.height() > 1)
                {
                    levels.push(half_size(last));
                }
            }
            levels
        })
    }

    /// Returns the color in sRGB with its alpha, or `None` if the image cannot be read.
    ///
    /// `area_per_pixel` is how much of the texture a pixel of the thumbnail covers. Large textures
    /// are averaged over it.
    pub fn sample(&self, position: Vec2, area_per_pixel: f32) -> Option<Vec4> {
        let levels = self.levels();
        let original = levels.first()?;
        if !position.is_finite() {
            return None;
        }

        let texels = area_per_pixel * original.width() as f32 * original.height() as f32;
        let level = if texels > 1.0 {
            (0.5 * texels.log2()).round() as usize
        } else {
            0
        };
        let image = &levels[level.min(levels.len() - 1)];

        // The coordinates start at the lower left corner, the image at the upper left one
        let position = Vec2::new(position.x, 1.0 - position.y);
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        let mut color = if self.filter == Filter::Nearest {
            let texel = (position * size).floor();
            self.texel(image, texel.x as i64, texel.y as i64)
        } else {
            let position = position * size - 0.5;
            let corner = position.floor();
            let part = position - corner;
            let (x, y) = (corner.x as i64, corner.y as i64);
            let row = |y: i64| {
                let (left, right) = (
                    self.texel(image, x, y),
                    self.texel(image, x.saturating_add(1), y),
                );
                left.lerp(right, part.x)
            };
            row(y).lerp(row(y.saturating_add(1)), part.y)
        };

        // Beyond the edge there is only the color, which matters where layers are blended
        let beyond = |i: usize| {
            self.tile_styles[i] == TileStyle::None && !(0.0..=1.0).contains(&position[i])
        };
        if beyond(0) || beyond(1) {
            color.w = 0.0;
        }
        Some(color)
    }

    fn texel(&self, image: &RgbaImage, x: i64, y: i64) -> Vec4 {
        let x = tile(self.tile_styles[0], x, image.width());
        let y = tile(self.tile_styles[1], y, image.height());
        Vec4::from_array(image.get_pixel(x, y).0.map(f32::from)) / 255.0
    }
}

/// Returns the texel of the image to use for any texel, also outside of it.
fn tile(style: TileStyle, texel: i64, size: u32) -> u32 {
    let size = size as i64;
    let texel = match style {
        TileStyle::Wrap => texel.rem_euclid(size),
        TileStyle::Mirror => {
            let texel = texel.rem_euclid(2 * size);
            texel.min(2 * size - 1 - texel)
        }
        TileStyle::Clamp | TileStyle::None => texel.clamp(0, size - 1),
    };
    texel as u32
}

/// Averages blocks of 2 by 2 texels.
fn half_size(image: &RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    RgbaImage::from_fn((width / 2).max(1), (height / 2).max(1), |x, y| {
        let mut sum = [0u32; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let texel = image.get_pixel((2 * x + dx).min(width - 1), (2 * y + dy).min(height - 1));
            for (sum, channel) in sum.iter_mut().zip(texel.0) {
                *sum += channel as u32;
            }
        }
        image::Rgba(sum.map(|sum| ((sum + 2) / 4) as u8))
    })
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::domain::material::TextureContentType;

    use super::*;
    use crate::test_util::{build_model, root_model};

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const WHITE: [u8; 4] = [255; 4];

    /// Red and green above blue and white.
    fn image() -> RgbaImage {
        RgbaImage::from_vec(2, 2, [RED, GREEN, BLUE, WHITE].concat()).unwrap()
    }

    fn texture(image: &RgbaImage, style: TileStyle, filter: Filter) -> Texture {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let mut model = root_model();
        model
            .add_texture2d(|texture| {
                texture
                    .path("/3D/Textures/a.png")?
                    .content_type(TextureContentType::Png)
                    .tilestyle_u(style)
                    .tilestyle_v(style)
                    .filter(filter);
                Ok(())
            })
            .unwrap();
        let resources = build_model(model, &[]).resources;
        Texture::new(&resources.texture2d[0], bytes.into_inner())
    }

    fn sample(texture: &Texture, u: f32, v: f32) -> [u8; 4] {
        let color = texture.sample(Vec2::new(u, v), 0.0).unwrap();
        color.to_array().map(|c| (c * 255.0).round() as u8)
    }

    #[test]
    fn test_origin_is_lower_left() {
        for filter in [Filter::Auto, Filter::Linear, Filter::Nearest] {
            let texture = texture(&image(), TileStyle::Wrap, filter);
            assert_eq!(sample(&texture, 0.25, 0.25), BLUE);
            assert_eq!(sample(&texture, 0.75, 0.25), WHITE);
            assert_eq!(sample(&texture, 0.25, 0.75), RED);
            assert_eq!(sample(&texture, 0.75, 0.75), GREEN);
        }
    }

    #[test]
    fn test_filters_between_texels() {
        let linear = texture(&image(), TileStyle::Clamp, Filter::Linear);
        assert_eq!(sample(&linear, 0.5, 0.75), [128, 128, 0, 255]);
        let nearest = texture(&image(), TileStyle::Clamp, Filter::Nearest);
        assert_eq!(sample(&nearest, 0.49, 0.75), RED);
        assert_eq!(sample(&nearest, 0.51, 0.75), GREEN);
    }

    #[test]
    fn test_tile_styles_beyond_the_edges() {
        let at = |style, u| sample(&texture(&image(), style, Filter::Nearest), u, 0.75);
        for (u, wrap, mirror, clamp) in [
            (-1.25, GREEN, GREEN, RED),
            (-0.75, RED, GREEN, RED),
            (-0.25, GREEN, RED, RED),
            (1.25, RED, GREEN, GREEN),
            (1.75, GREEN, RED, GREEN),
            (2.25, RED, RED, GREEN),
        ] {
            assert_eq!(at(TileStyle::Wrap, u), wrap, "{u}");
            assert_eq!(at(TileStyle::Mirror, u), mirror, "{u}");
            assert_eq!(at(TileStyle::Clamp, u), clamp, "{u}");
            assert_eq!(at(TileStyle::None, u), [clamp[0], clamp[1], clamp[2], 0]);
        }
        assert_eq!(at(TileStyle::None, 0.75), GREEN);
    }

    #[test]
    fn test_large_textures_are_averaged() {
        let checkers = RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba(if (x + y) % 2 == 0 {
                WHITE
            } else {
                [0, 0, 0, 255]
            })
        });
        let position = Vec2::splat(0.3);
        let color = |filter, area| {
            let texture = texture(&checkers, TileStyle::Wrap, filter);
            texture.sample(position, area).unwrap().x
        };
        for area in [0.01, 1.0, f32::INFINITY] {
            assert!((color(Filter::Auto, area) - 0.5).abs() < 0.01, "{area}");
        }
        // Up close, and with other filters, the original is used
        assert!([0.0, 1.0].contains(&color(Filter::Nearest, 1.0)));
    }

    #[test]
    fn test_unreadable_images_and_positions_have_no_color() {
        let mut damaged = texture(&image(), TileStyle::Wrap, Filter::Auto);
        assert_eq!(damaged.sample(Vec2::new(f32::NAN, 0.0), 0.0), None);
        // Far away positions are no problem
        assert!(damaged.sample(Vec2::new(1e30, -1e30), 0.0).is_some());

        damaged.levels = OnceLock::new();
        damaged.bytes.truncate(40);
        assert_eq!(damaged.sample(Vec2::ZERO, 0.0), None);
    }
}
