// The colors of the model, the same as in `materials.rs` and `texture.rs` of the thumbnails.

const GROUP_SIZE: u32 = 6u;
const PAINT_HEADER: u32 = 2u;

const BASE_MATERIALS: u32 = 0u;
const COMPOSITE_MATERIALS: u32 = 1u;
const COLORS: u32 = 2u;
const TEXTURE: u32 = 3u;
const MULTI: u32 = 4u;

// Compilers copy every function to all places that call it, so what looks up colors and textures is only
// called from one place. Otherwise, browsers take many seconds to prepare the shaders.

// What to find a color for: a point between the corners of a triangle, or the ends of a beam.
struct PaintPoint {
    // 0 for no color
    paint: u32,
    item: u32,
    weights: vec3f,
    // The area of the whole triangle in pixels, to find how large the texels are
    pixel_area: f32,
}

const NOT_PAINTED: PaintPoint = PaintPoint(0u, 0u, vec3f(1.0, 0.0, 0.0), 1.0);

// A negative alpha stands for no color.
const NO_COLOR: vec4f = vec4f(0.0, 0.0, 0.0, -1.0);

fn to_linear(c: vec3f) -> vec3f {
    let low = c / 12.92;
    let high = pow((max(c, vec3f(0.0)) + 0.055) / 1.055, vec3f(2.4));
    return select(high, low, c <= vec3f(0.04045));
}

fn to_srgb(c: vec3f) -> vec3f {
    let low = c * 12.92;
    let high = 1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3f(0.0031308));
}

// Returns the texel of the image to use for any texel, also outside of it.
fn tile(style: u32, texel: i32, size: i32) -> i32 {
    if style == 0u {
        return ((texel % size) + size) % size;
    }
    if style == 1u {
        let twice = 2 * size;
        let wrapped = ((texel % twice) + twice) % twice;
        return min(wrapped, twice - 1 - wrapped);
    }
    return clamp(texel, 0, size - 1);
}

fn texel(texture: u32, image: vec3u, position: vec2i) -> vec4f {
    let x = tile(words[texture + 1u], position.x, i32(image.x));
    let y = tile(words[texture + 2u], position.y, i32(image.y));
    return unpack4x8unorm(words[image.z + u32(y) * image.x + u32(x)]);
}

// `area` is how much of the texture a pixel covers. Large textures are averaged over it.
fn sample_texture(texture: u32, coordinates: vec2f, area: f32) -> vec4f {
    let level_count = words[texture];
    if level_count == 0u {
        return NO_COLOR;
    }
    let first = texture + 4u;
    let texels = area * f32(words[first]) * f32(words[first + 1u]);
    var level = 0u;
    if texels > 1.0 {
        level = min(u32(round(0.5 * log2(texels))), level_count - 1u);
    }
    let entry = first + level * 3u;
    let image = vec3u(words[entry], words[entry + 1u], words[entry + 2u]);

    // The coordinates start at the lower left corner, the image at the upper left one
    let position = vec2f(coordinates.x, 1.0 - coordinates.y);
    let scaled = position * vec2f(image.xy);
    // The nearest texel, or the four around the point
    var corner = floor(scaled);
    var part = vec2f(0.0);
    var count = 1u;
    if words[texture + 3u] != 1u {
        corner = floor(scaled - 0.5);
        part = scaled - 0.5 - corner;
        count = 4u;
    }
    var color = vec4f(0.0);
    for (var i = 0u; i < count; i++) {
        let offset = vec2u(i & 1u, i >> 1u);
        let weight = select(1.0 - part, part, offset == vec2u(1u));
        color += texel(texture, image, vec2i(corner) + vec2i(offset)) * (weight.x * weight.y);
    }

    // Beyond the edge there is only the color, which matters where layers are blended
    let beyond = (position < vec2f(0.0)) | (position > vec2f(1.0));
    if (words[texture + 1u] == 3u && beyond.x) || (words[texture + 2u] == 3u && beyond.y) {
        color.a = 0.0;
    }
    return color;
}

// Returns the color of a group that is not a multi-property.
fn sample_group(group: u32, indices: vec3u, weights: vec3f, pixel_area: f32) -> vec4f {
    let kind = words[group];
    let count = words[group + 1u];
    let data = words[group + 2u];
    if kind == BASE_MATERIALS {
        if indices.x >= count {
            return NO_COLOR;
        }
        return read_vec4(data + indices.x * 4u);
    }
    if any(indices >= vec3u(count)) {
        return NO_COLOR;
    }
    if kind == TEXTURE {
        let a = vec2f(read_f32(data + indices.x * 2u), read_f32(data + indices.x * 2u + 1u));
        let b = vec2f(read_f32(data + indices.y * 2u), read_f32(data + indices.y * 2u + 1u));
        let c = vec2f(read_f32(data + indices.z * 2u), read_f32(data + indices.z * 2u + 1u));
        let ab = b - a;
        let ac = c - a;
        let area = 0.5 * abs(ab.x * ac.y - ab.y * ac.x);
        let position = a * weights.x + b * weights.y + c * weights.z;
        return sample_texture(words[group + 3u], position, area / pixel_area);
    }
    let a = read_vec4(data + indices.x * 4u);
    let b = read_vec4(data + indices.y * 4u);
    let c = read_vec4(data + indices.z * 4u);
    if a.a < 0.0 || b.a < 0.0 || c.a < 0.0 {
        return NO_COLOR;
    }
    return a * weights.x + b * weights.y + c * weights.z;
}

// Returns the color at a point, or `NO_COLOR`.
fn paint_color(point: PaintPoint) -> vec4f {
    let paint = point.paint;
    if paint == 0u || globals.settings.model_colors == 0u {
        return NO_COLOR;
    }
    let palette = words[paint];
    // A single entry applies to all items
    let entry = paint + PAINT_HEADER + select(0u, point.item, words[paint + 1u] == 1u) * 4u;
    if words[entry] == NONE {
        return NO_COLOR;
    }
    let group = palette + words[entry] * GROUP_SIZE;
    let indices = vec3u(words[entry + 1u], words[entry + 2u], words[entry + 3u]);

    // A multi-property has several layers, everything else is a single one
    let is_multi = words[group] == MULTI;
    let layers = words[group + 5u];
    var layer_count = 1u;
    if is_multi {
        layer_count = words[group + 4u];
        if any(indices >= vec3u(words[group + 1u])) {
            return NO_COLOR;
        }
    }
    var bottom = vec3f(0.0);
    var color = NO_COLOR;
    // The layers above a material are blended first, and then cover it
    var has_material = false;
    for (var i = 0u; i < layer_count; i++) {
        var layer_group = group;
        var corners = indices;
        if is_multi {
            if words[layers + i * 2u] == NONE {
                return NO_COLOR;
            }
            layer_group = palette + words[layers + i * 2u] * GROUP_SIZE;
            let first = words[group + 2u] + indices * words[group + 4u] + i;
            corners = vec3u(words[first.x], words[first.y], words[first.z]);
        }
        let sampled = sample_group(layer_group, corners, point.weights, point.pixel_area);
        if !is_multi || sampled.a < 0.0 {
            return sampled;
        }

        let layer = vec4f(to_linear(sampled.rgb), min(sampled.a, 1.0));
        if i == 0u {
            bottom = layer.rgb;
            color = vec4f(bottom, 1.0);
            has_material = words[layer_group] <= COMPOSITE_MATERIALS;
        } else if i == 1u && has_material {
            color = layer;
        } else if words[layers + i * 2u + 1u] == 1u {
            color = color * layer;
        } else {
            color = vec4f(
                mix(color.rgb, layer.rgb, layer.a),
                layer.a + color.a * (1.0 - layer.a),
            );
        }
    }
    if layer_count == 0u {
        return NO_COLOR;
    }
    return vec4f(to_srgb(mix(bottom, color.rgb, color.a)), 1.0);
}

// Returns where to find the color of the inside of a mesh, where it is cut: the one that all of its surface
// has.
fn solid_paint(paint: u32) -> PaintPoint {
    if paint == 0u || words[paint + 1u] == 1u {
        return NOT_PAINTED;
    }
    let indices = paint + PAINT_HEADER + 1u;
    let first = words[indices];
    if words[indices + 1u] != first || words[indices + 2u] != first {
        return NOT_PAINTED;
    }
    return PaintPoint(paint, 0u, vec3f(1.0, 0.0, 0.0), FAR_AWAY);
}

// Returns the color to draw: the one the object has as a whole, the given one, or the default. The alpha is
// 1 unless the colors of the model can be seen through.
fn object_color(o: u32, color: vec4f) -> vec4f {
    if is_marked_support(o) {
        return globals.settings.support_color;
    }
    var result = color;
    if (object_flags(o) & HAS_COLOR) != 0u {
        result = unpack4x8unorm(words[o + 30u]);
    } else if color.a < 0.0 {
        if (object_flags(o) & LATTICE_COLOR) != 0u {
            return vec4f(globals.settings.lattice_color.rgb, 1.0);
        }
        return vec4f(globals.settings.mesh_color.rgb, 1.0);
    }
    let is_opaque = globals.settings.transparency == 0u;
    return vec4f(result.rgb, select(clamp(result.a, MIN_OPACITY, 1.0), 1.0, is_opaque));
}
