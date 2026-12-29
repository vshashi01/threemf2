fn to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn to_srgb(c: vec3f) -> vec3f {
    return select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

// Averages the light, not the sRGB values, so that edges and thin parts keep their brightness.
// Shrinks the image to the size of the target, to smooth edges and thin parts.

@group(0) @binding(0) var image: texture_2d<f32>;

@vertex
fn vertex_resolve(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    // A triangle that covers the whole target
    return vec4f(f32(vertex & 1u) * 4.0 - 1.0, f32(vertex >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(1) var<uniform> smoothing: vec4u;

@fragment
fn fragment_resolve(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = smoothing.x;
    let first = vec2u(position.xy) * factor;
    var sum = vec3f(0.0);
    for (var y = 0u; y < factor; y++) {
        for (var x = 0u; x < factor; x++) {
            sum += to_linear(textureLoad(image, first + vec2u(x, y), 0).rgb);
        }
    }
    return vec4f(to_srgb(sum / f32(factor * factor)), 1.0);
}
