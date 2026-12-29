// Slices as solids with straight sides, and toolpaths as lines.
//
// The words are packed by `layers.rs`: a palette, the copies of the stacks, and then their sides or lines
// and the triangles that fill the slices. Every instance is a copy, and whether it is the highest layer.

const PALETTE: u32 = 1u;
const PALETTE_SIZE: u32 = 10u;
const COPIES: u32 = 11u;
const COPY_SIZE: u32 = 10u;
const SIDE_SIZE: u32 = 6u;
const FILL_SIZE: u32 = 8u;
const LINE_SIZE: u32 = 8u;

// The highest layer of slices
const HIGHLIGHTED: vec3f = vec3f(0.95, 0.56, 0.17);
// How much the toolpaths below the highest layer keep of their color
const FADED: f32 = 0.45;

const CORNERS: array<vec2f, 6> = array<vec2f, 6>(
    vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
);

struct LayerOut {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) @interpolate(flat) normal: vec3f,
    @location(2) @interpolate(flat) color: vec3f,
}

fn copy_position(instance: u32) -> u32 {
    return COPIES + (instance / 2u) * COPY_SIZE;
}

fn is_highest(instance: u32) -> bool {
    return instance % 2u == 1u;
}

// Moves a point of a stack to its place. Stacks always stand upright.
fn place(copy: u32, p: vec3f) -> vec3f {
    let m = read_vec4(copy);
    let offset = read_vec4(copy + 4u);
    return vec3f(m.xy * p.x + m.zw * p.y + offset.xy, p.z * offset.z + offset.w);
}

fn slice_color(instance: u32) -> vec3f {
    return select(globals.settings.mesh_color.rgb, HIGHLIGHTED, is_highest(instance));
}

// Without a normal, the color is the same from everywhere.
fn slice_vertex(world: vec3f, normal: vec3f, instance: u32) -> LayerOut {
    let position = globals.camera.clip_from_world * vec4f(world, 1.0);
    return LayerOut(position, world, normal, slice_color(instance));
}

@vertex
fn vertex_slice_side(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> LayerOut {
    let copy = copy_position(instance);
    let side = words[copy + 8u] + (vertex / 6u) * SIDE_SIZE;
    var corners = CORNERS;
    let corner = corners[vertex % 6u];

    let ends = read_vec4(side);
    let z = read_f32(side + select(4u, 5u, corner.y > 0.0));
    let start = place(copy, vec3f(ends.xy, z));
    let end = place(copy, vec3f(ends.zw, z));
    let along = end - start;
    return slice_vertex(select(start, end, corner.x > 0.0), vec3f(along.y, -along.x, 0.0), instance);
}

// The top of a slice, or its bottom from below.
@vertex
fn vertex_slice_fill(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> LayerOut {
    let copy = copy_position(instance);
    let fill = words[copy + 9u] + (vertex / 3u) * FILL_SIZE;
    let corner = fill + (vertex % 3u) * 2u;
    let xy = vec2f(read_f32(corner), read_f32(corner + 1u));
    let top = place(copy, vec3f(xy, read_f32(fill + 7u)));
    // The same for the whole slice, as it is flat
    let camera = globals.camera;
    let is_above = select(camera.forward.z <= 0.0, camera.eye.z >= top.z, camera.eye.w != 0.0);
    let normal = vec3f(0.0, 0.0, select(1.0, 0.0, is_highest(instance)));
    if is_above {
        return slice_vertex(top, normal, instance);
    }
    let bottom = place(copy, vec3f(xy, read_f32(fill + 6u)));
    return slice_vertex(bottom, normal, instance);
}

@fragment
fn fragment_slice(in: LayerOut) -> @location(0) vec4f {
    let view = view_direction(in.world);
    var normal = in.normal;
    if all(normal == vec3f(0.0)) {
        return vec4f(in.color, 1.0);
    }
    // Contours can go either way
    if dot(normal, view) > 0.0 {
        normal = -normal;
    }
    return shade(in.color, normal, view);
}

struct PathOut {
    @builtin(position) position: vec4f,
    // From -1 to 1 across the line
    @location(0) @interpolate(linear) across: f32,
    @location(1) @interpolate(flat) color: vec3f,
    // 0 for lines that are too thin to look round
    @location(2) @interpolate(flat) roundness: f32,
}

// Returns a corner of a line that faces the camera, at least as wide as `min_width` in pixels, and
// moved closer to the camera by `lift` in pixels.
fn line_vertex(
    start: vec3f,
    end: vec3f,
    vertex: u32,
    width: f32,
    min_width: f32,
    lift: f32,
    color: vec3f,
) -> PathOut {
    var out: PathOut;
    out.position = NOWHERE;
    var corners = CORNERS;
    let corner = corners[vertex % 6u];

    let a = globals.camera.clip_from_world * vec4f(closer(start, lift), 1.0);
    let b = globals.camera.clip_from_world * vec4f(closer(end, lift), 1.0);
    if a.w <= 0.0 || b.w <= 0.0 {
        return out;
    }
    let size = globals.settings.size;
    let along = (b.xy / b.w - a.xy / a.w) * size;
    let length = length(along);
    var direction = vec2f(1.0, 0.0);
    if length > 1e-4 {
        direction = along / length;
    }
    let across = vec2f(-direction.y, direction.x);

    let world = select(start, end, corner.x > 0.0);
    let pixels = max(width / pixel_size(world), min_width * globals.settings.line_width);
    // Half a line longer at both ends, which fills the corners
    let ahead = direction * (2.0 * corner.x - 1.0) * pixels * 0.5;
    let offset = (across * corner.y * pixels * 0.5 + ahead) * 2.0 / size;
    let position = select(a, b, corner.x > 0.0);
    out.position = vec4f(position.xy + offset * position.w, position.zw);
    out.across = corner.y;
    out.color = color;
    out.roundness = smoothstep(2.0, 5.0, pixels / globals.settings.line_width);
    return out;
}

fn closer(world: vec3f, lift: f32) -> vec3f {
    return world - view_direction(world) * lift * pixel_size(world) * globals.settings.line_width;
}

@vertex
fn vertex_toolpath(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> PathOut {
    let copy = copy_position(instance);
    let line = words[copy + 8u] + (vertex / 6u) * LINE_SIZE;
    let start = place(copy, read_vec3(line));
    let end = place(copy, read_vec3(line + 3u));

    let numbers = words[line + 7u];
    // In the order of `LineColors`
    let choices = vec3u(numbers & 0xfffu, (numbers >> 12u) & 0xfffu, numbers >> 24u);
    let number = choices[min(globals.settings.line_colors, 2u)];
    var color = unpack4x8unorm(words[PALETTE + number % PALETTE_SIZE]).rgb;
    if !is_highest(instance) {
        color = mix(vec3f(0.5), color, FADED);
    }
    return line_vertex(start, end, vertex, read_f32(line + 6u), 1.0, 1.0, color);
}

// The contours of the highest slice.
@vertex
fn vertex_slice_outline(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> PathOut {
    let copy = copy_position(instance);
    let side = words[copy + 8u] + (vertex / 6u) * SIDE_SIZE;
    let ends = read_vec4(side);
    let z = read_f32(side + 5u);
    let start = place(copy, vec3f(ends.xy, z));
    let end = place(copy, vec3f(ends.zw, z));
    return line_vertex(start, end, vertex, 0.0, 1.5, 4.0, globals.settings.wireframe_color.rgb);
}

@fragment
fn fragment_line(in: PathOut) -> @location(0) vec4f {
    // Wide lines look like tubes
    let height = sqrt(max(1.0 - in.across * in.across, 0.0));
    let light = mix(1.0, 0.45 + 0.55 * height, in.roundness);
    return vec4f(in.color * light, 1.0);
}
