//! Shrinks an image that was drawn larger, which smooths its edges.

use crate::materials::{linear_to_srgb, srgb_to_linear};
use crate::rgba::Rgba;

/// Averages blocks of `factor` by `factor` pixels. `width` is the width of the large image, a
/// multiple of the factor, like its height.
///
/// The light is averaged, not the sRGB values, so that edges and thin parts keep their brightness.
pub fn shrink(pixels: &[Rgba], width: usize, factor: usize) -> Vec<Rgba> {
    let to_linear: [f32; 256] = std::array::from_fn(|c| srgb_to_linear(c as f32 / 255.0));

    let mut result = Vec::with_capacity(pixels.len() / (factor * factor));
    for rows in pixels.chunks_exact(width * factor) {
        for x in (0..width).step_by(factor) {
            let block = rows.chunks_exact(width).flat_map(|row| &row[x..x + factor]);
            result.push(average(block, &to_linear));
        }
    }
    result
}

fn average<'a>(block: impl Iterator<Item = &'a Rgba> + Clone, to_linear: &[f32; 256]) -> Rgba {
    // Most blocks have a single color, which has to stay exactly the same
    let mut others = block.clone();
    if let Some(first) = others.next()
        && others.all(|pixel| pixel == first)
    {
        return *first;
    }

    let mut color = [0.0; 3];
    let (mut alpha, mut count) = (0.0, 0.0);
    for Rgba([r, g, b, a]) in block {
        // The color of transparent pixels does not show
        let a = *a as f32 / 255.0;
        for (sum, c) in color.iter_mut().zip([r, g, b]) {
            *sum += to_linear[*c as usize] * a;
        }
        alpha += a;
        count += 1.0;
    }
    if alpha == 0.0 {
        return Rgba([0; 4]);
    }

    let to_byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    let [r, g, b] = color.map(|sum| to_byte(linear_to_srgb(sum / alpha)));
    Rgba([r, g, b, to_byte(alpha / count)])
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const BLACK: Rgba = Rgba([0, 0, 0, 255]);
    const WHITE: Rgba = Rgba([255, 255, 255, 255]);
    const ODD: Rgba = Rgba([1, 77, 203, 91]);
    const CLEAR: Rgba = Rgba([255, 0, 0, 0]);

    #[test]
    fn test_blocks_are_averaged_separately() {
        #[rustfmt::skip]
        let pixels = [
            ODD, ODD, BLACK, WHITE,
            ODD, ODD, WHITE, BLACK,
            WHITE, WHITE, CLEAR, CLEAR,
            WHITE, WHITE, BLACK, BLACK,
        ];
        // Half the light of white is 188 in sRGB
        let gray = Rgba([188, 188, 188, 255]);
        // Transparent red does not tint the result
        let half_black = Rgba([0, 0, 0, 128]);
        assert_eq!(shrink(&pixels, 4, 2), [ODD, gray, WHITE, half_black]);
        assert_eq!(
            shrink(&[CLEAR, Rgba([0; 4]), CLEAR, CLEAR], 2, 2),
            [Rgba([0; 4])]
        );
        assert_eq!(shrink(&pixels, 4, 1), pixels);
    }
}
