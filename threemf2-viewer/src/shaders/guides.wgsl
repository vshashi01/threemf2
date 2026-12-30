// The axes at the origin and the grid on the plane through it. They can be far away from the scene.

// Points along an arrow of length 1: where the head starts, and how thick its parts are.
const HEAD_START: f32 = 0.72;
const SHAFT_RADIUS: f32 = 0.022;
const HEAD_RADIUS: f32 = 0.075;
const SEGMENTS: f32 = 16.0;

// How visible the axes are behind something else.
const COVERED_OPACITY: f32 = 0.3;

const AXIS_COLORS: array<vec3f, 3> = array<vec3f, 3>(
    vec3f(0.92, 0.22, 0.2),
    vec3f(0.24, 0.7, 0.26),
    vec3f(0.2, 0.45, 0.98),
);

// Returns the value for the depth buffer. In front of the scene and behind it, the order stays right.
fn guide_depth(t: f32) -> f32 {
    const MARGIN: f32 = 1e-5;
    let near = near_plane();
    let far = far_plane();
    if t > far {
        return 1.0 - MARGIN * far / t;
    }
    if t < near {
        if globals.camera.eye.w == 0.0 {
            return MARGIN * far / (far - t);
        }
        return MARGIN * t / near;
    }
    return clamp(depth_value(t), MARGIN, 1.0 - MARGIN);
}

struct AxisOut {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) @interpolate(flat) axis: u32,
}

// Draws one arrow for every instance, with 12 vertices for each of its segments.
@vertex
fn vertex_axis(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) axis: u32,
) -> AxisOut {
    // The position along the arrow, the radius, and the side of the segment
    let point = array<vec3f, 12>(
        vec3f(0.0, SHAFT_RADIUS, 0.0), vec3f(HEAD_START, SHAFT_RADIUS, 0.0), vec3f(HEAD_START, SHAFT_RADIUS, 1.0),
        vec3f(0.0, SHAFT_RADIUS, 0.0), vec3f(HEAD_START, SHAFT_RADIUS, 1.0), vec3f(0.0, SHAFT_RADIUS, 1.0),
        vec3f(HEAD_START, HEAD_RADIUS, 0.0), vec3f(HEAD_START, HEAD_RADIUS, 1.0), vec3f(1.0, 0.0, 0.5),
        vec3f(HEAD_START, HEAD_RADIUS, 0.0), vec3f(HEAD_START, HEAD_RADIUS, 1.0), vec3f(HEAD_START, 0.0, 0.5),
    )[vertex % 12u];
    let angle = (f32(vertex / 12u) + point.z) / SEGMENTS * 6.2831853;
    var along = vec3f(0.0);
    var u = vec3f(0.0);
    var v = vec3f(0.0);
    along[axis] = 1.0;
    u[(axis + 1u) % 3u] = 1.0;
    v[(axis + 2u) % 3u] = 1.0;
    let around = u * cos(angle) + v * sin(angle);

    let origin = globals.settings.origin;
    let length = origin.w * pixel_size(origin.xyz);
    var out: AxisOut;
    out.world = origin.xyz + (along * point.x + around * point.y) * length;
    out.position = globals.camera.clip_from_world * vec4f(out.world, 1.0);
    // The fragments have their own depth
    out.position.z = 0.5 * out.position.w;
    out.normal = around;
    if vertex % 12u >= 9u {
        out.normal = -along;
    } else if vertex % 12u >= 6u {
        out.normal = around * (1.0 - HEAD_START) + along * HEAD_RADIUS;
    }
    out.axis = axis;
    return out;
}

struct GuideOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}

fn axis_point(in: AxisOut, opacity: f32) -> GuideOut {
    let view = view_direction(in.world);
    // Without this, both sides would be mixed where something covers them
    if dot(in.normal, view) > 0.0 {
        discard;
    }
    var colors = AXIS_COLORS;
    let color = shade(colors[in.axis], in.normal, view).rgb;
    let t = dot(in.world - globals.camera.eye.xyz, globals.camera.forward.xyz);
    return GuideOut(vec4f(color, opacity), guide_depth(t));
}

@fragment
fn fragment_axis(in: AxisOut) -> GuideOut {
    return axis_point(in, 1.0);
}

@fragment
fn fragment_covered_axis(in: AxisOut) -> GuideOut {
    return axis_point(in, COVERED_OPACITY);
}

@vertex
fn vertex_grid(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    // One triangle around the whole image
    return vec4f(f32(vertex & 1u) * 4.0 - 1.0, f32(vertex >> 1u) * 4.0 - 1.0, 0.5, 1.0);
}

// Cells smaller than this many pixels are not visible.
const MIN_CELL: f32 = 10.0;

const FINE: f32 = 0.22;
const COARSE: f32 = 0.5;

// Returns how much of a pixel the lines at whole numbers cover in both directions. `pixel` is its size.
fn line_coverage(p: vec2f, pixel: vec2f) -> vec2f {
    let distance = abs(fract(p - 0.5) - 0.5) / pixel;
    return clamp(0.5 * globals.settings.line_width + 0.5 - distance, vec2f(0.0), vec2f(1.0));
}

@fragment
fn fragment_grid(@builtin(position) position: vec4f) -> GuideOut {
    let ray = pixel_ray(position);
    let origin = globals.settings.origin.xyz;
    let t = (origin.z - ray.origin.z) / ray.direction.z;
    let p = ray.origin.xy + ray.direction.xy * t - origin.xy;
    let pixel = fwidth(p);
    let slope = abs(ray.direction.z) / length(ray.direction);
    let largest = max(pixel.x, pixel.y);
    // From the side there is nothing to see, and with perspective nothing is behind the camera
    if slope < 0.01 || (globals.camera.eye.w != 0.0 && t <= 0.0) || !(largest > 0.0 && largest < 1e30) {
        discard;
    }

    // Three sizes of cells. The smallest one fades out before it gets too small, and the next one takes its place
    let level = log2(largest * MIN_CELL * globals.settings.line_width) / log2(10.0);
    let part = fract(level);
    var cell = pow(10.0, floor(level) + 1.0);
    let strengths = vec3f(FINE * (1.0 - part), mix(COARSE, FINE, part), COARSE);
    var opacity = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let lines = line_coverage(p / cell, pixel / cell);
        opacity = max(opacity, max(lines.x, lines.y) * strengths[i]);
        cell *= 10.0;
    }
    var color = globals.settings.grid_color.rgb;

    // The axes in the plane
    let on_axis = clamp(globals.settings.line_width + 0.5 - abs(p.yx) / pixel.yx, vec2f(0.0), vec2f(1.0));
    let axis = select(0u, 1u, on_axis.y > on_axis.x);
    if on_axis[axis] > 0.0 {
        var colors = AXIS_COLORS;
        color = mix(color, colors[axis], on_axis[axis]);
        opacity = max(opacity, 0.8 * on_axis[axis]);
    }
    opacity *= smoothstep(0.01, 0.12, slope);
    if opacity <= 0.0 {
        discard;
    }
    // Models often stand on the plane, and cover it there
    return GuideOut(vec4f(color, opacity), guide_depth(t + 2e-5 * far_plane()));
}
