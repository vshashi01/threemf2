// Puts the see-through surfaces over the image.
//
// They are drawn in any order: one target adds up their colors, weighted by how visible and how near they are,
// and the other one multiplies how much light they let through. What is behind them is exact, and so is a
// single surface. The colors of several surfaces behind each other are mixed approximately.

@group(0) @binding(0) var colors: texture_2d<f32>;
@group(0) @binding(1) var transmitted: texture_2d<f32>;

@vertex
fn vertex_see_through(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    // A triangle that covers the whole target
    return vec4f(f32(vertex & 1u) * 4.0 - 1.0, f32(vertex >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fragment_see_through(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(position.xy);
    let sum = textureLoad(colors, pixel, 0);
    if sum.a <= 0.0 {
        discard;
    }
    return vec4f(sum.rgb / sum.a, 1.0 - textureLoad(transmitted, pixel, 0).r);
}
