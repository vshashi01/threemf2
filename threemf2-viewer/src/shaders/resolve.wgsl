// Shrinks the image to the size of the target, to smooth edges and thin parts, and draws an outline
// around the selected objects.

struct Resolve {
    outline_color: vec4f,
    // In pixels of the target, 0 for no outline
    outline_width: f32,
    // How many times larger the image is
    factor: u32,
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var<uniform> resolve: Resolve;
// Not 0 where a selected object is, in the size of the target
@group(0) @binding(2) var selection: texture_2d<f32>;

@vertex
fn vertex_resolve(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    // A triangle that covers the whole target
    return vec4f(f32(vertex & 1u) * 4.0 - 1.0, f32(vertex >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn to_srgb(c: vec3f) -> vec3f {
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

fn is_selected(pixel: vec2i) -> bool {
    if any(pixel < vec2i(0)) || any(pixel >= vec2i(textureDimensions(selection))) {
        return false;
    }
    return textureLoad(selection, pixel, 0).r > 0.5;
}

// Returns whether a selected object is found from a pixel along a direction.
fn finds_selected(pixel: vec2i, direction: vec2i, steps: i32) -> bool {
    for (var i = 1; i <= steps; i++) {
        if is_selected(pixel + i * direction) {
            return true;
        }
    }
    return false;
}

// Returns how much of a pixel the outline covers.
fn outline(pixel: vec2i) -> f32 {
    if resolve.outline_width <= 0.0 || is_selected(pixel) {
        return 0.0;
    }
    let reach = i32(ceil(resolve.outline_width));
    var nearest = 1e6;
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            let offset = vec2i(x, y);
            if is_selected(pixel + offset) {
                nearest = min(nearest, length(vec2f(offset)));
            }
        }
    }
    let covered = clamp(resolve.outline_width + 0.5 - nearest, 0.0, 1.0);
    if covered == 0.0 {
        return 0.0;
    }
    // Small gaps, such as those between the beams of a lattice, would be filled by the outline
    let steps = 4 * reach;
    let is_gap = finds_selected(pixel, vec2i(1, 0), steps)
        && finds_selected(pixel, vec2i(-1, 0), steps)
        && finds_selected(pixel, vec2i(0, 1), steps)
        && finds_selected(pixel, vec2i(0, -1), steps);
    return select(covered, 0.0, is_gap);
}

@fragment
fn fragment_resolve(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = resolve.factor;
    let pixel = vec2u(position.xy);
    // Averages the light, not the sRGB values, so that edges and thin parts keep their brightness
    var sum = vec3f(0.0);
    for (var y = 0u; y < factor; y++) {
        for (var x = 0u; x < factor; x++) {
            sum += to_linear(textureLoad(image, pixel * factor + vec2u(x, y), 0).rgb);
        }
    }
    let color = sum / f32(factor * factor);
    let outlined = mix(color, to_linear(resolve.outline_color.rgb), outline(vec2i(pixel)));
    return vec4f(to_srgb(outlined), 1.0);
}
