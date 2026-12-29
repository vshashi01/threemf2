// The colors of the model, the same as in `materials.rs` and `texture.rs` of the thumbnails.

const GROUP_SIZE: u32 = 6u;
const PAINT_HEADER: u32 = 2u;

const BASE_MATERIALS: u32 = 0u;
const COMPOSITE_MATERIALS: u32 = 1u;
const COLORS: u32 = 2u;
const TEXTURE: u32 = 3u;
const MULTI: u32 = 4u;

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
    var color: vec4f;
    if words[texture + 3u] == 1u {
        color = texel(texture, image, vec2i(floor(scaled)));
    } else {
        let corner = floor(scaled - 0.5);
        let part = scaled - 0.5 - corner;
        let c = vec2i(corner);
        color = mix(
            mix(texel(texture, image, c), texel(texture, image, c + vec2i(1, 0)), part.x),
            mix(texel(texture, image, c + vec2i(0, 1)), texel(texture, image, c + vec2i(1, 1)), part.x),
            part.y,
        );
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

// Returns the color of a layer of a multi-property in linear space.
fn sample_layer(
    palette: u32,
    group: u32,
    layer: u32,
    indices: vec3u,
    weights: vec3f,
    pixel_area: f32,
) -> vec4f {
    let layer_group = words[words[group + 5u] + layer * 2u];
    if layer_group == NONE {
        return NO_COLOR;
    }
    let entries = words[group + 2u];
    let entry = entries + indices * words[group + 4u] + layer;
    let corners = vec3u(words[entry.x], words[entry.y], words[entry.z]);
    let color = sample_group(palette + layer_group * GROUP_SIZE, corners, weights, pixel_area);
    if color.a < 0.0 {
        return NO_COLOR;
    }
    return vec4f(to_linear(color.rgb), min(color.a, 1.0));
}

fn sample_multi(palette: u32, group: u32, indices: vec3u, weights: vec3f, pixel_area: f32) -> vec4f {
    let layer_count = words[group + 4u];
    let layers = words[group + 5u];
    if any(indices >= vec3u(words[group + 1u])) || layer_count == 0u {
        return NO_COLOR;
    }
    let bottom = sample_layer(palette, group, 0u, indices, weights, pixel_area);
    if bottom.a < 0.0 {
        return NO_COLOR;
    }

    // The layers above a material are blended first, and then cover it
    var color = vec4f(bottom.rgb, 1.0);
    var next = 1u;
    let bottom_kind = words[palette + words[layers] * GROUP_SIZE];
    if bottom_kind <= COMPOSITE_MATERIALS && layer_count > 1u {
        color = sample_layer(palette, group, 1u, indices, weights, pixel_area);
        next = 2u;
        if color.a < 0.0 {
            return NO_COLOR;
        }
    }
    for (var i = next; i < layer_count; i++) {
        let layer = sample_layer(palette, group, i, indices, weights, pixel_area);
        if layer.a < 0.0 {
            return NO_COLOR;
        }
        if words[layers + i * 2u + 1u] == 1u {
            color = color * layer;
        } else {
            color = vec4f(
                mix(color.rgb, layer.rgb, layer.a),
                layer.a + color.a * (1.0 - layer.a),
            );
        }
    }
    return vec4f(to_srgb(mix(bottom.rgb, color.rgb, color.a)), 1.0);
}

// Returns the color of a triangle, beam or ball at a point between its corners, or `NO_COLOR`.
//
// `pixel_area` is the area of the whole triangle in pixels, to find how large the texels are.
fn paint_color(paint: u32, item: u32, weights: vec3f, pixel_area: f32) -> vec4f {
    if paint == 0u || globals.settings.model_colors == 0u {
        return NO_COLOR;
    }
    let palette = words[paint];
    // A single entry applies to all items
    let entry = paint + PAINT_HEADER + select(0u, item, words[paint + 1u] == 1u) * 4u;
    if words[entry] == NONE {
        return NO_COLOR;
    }
    let group = palette + words[entry] * GROUP_SIZE;
    let indices = vec3u(words[entry + 1u], words[entry + 2u], words[entry + 3u]);
    if words[group] == MULTI {
        return sample_multi(palette, group, indices, weights, pixel_area);
    }
    return sample_group(group, indices, weights, pixel_area);
}

// Returns the color of the inside of a mesh, where it is cut: the one that all of its surface has.
fn solid_color(paint: u32) -> vec4f {
    if paint == 0u || words[paint + 1u] == 1u {
        return NO_COLOR;
    }
    let indices = paint + PAINT_HEADER + 1u;
    let first = words[indices];
    if words[indices + 1u] != first || words[indices + 2u] != first {
        return NO_COLOR;
    }
    return paint_color(paint, 0u, vec3f(1.0, 0.0, 0.0), FAR_AWAY);
}

// Returns the color to draw: the one the object has as a whole, the given one, or the default. The alpha is
// 1 unless the colors of the model can be seen through.
fn object_color(o: u32, color: vec4f) -> vec4f {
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
