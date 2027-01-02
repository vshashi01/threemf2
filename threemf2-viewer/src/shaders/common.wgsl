// What all shaders share: the camera, the scene, colors and light.
//
// The scene is one buffer of words, packed by the modules in `scene_data`. Position 0 stands for data that is
// left out.

struct Camera {
    clip_from_world: mat4x4f,
    // Where the rays start; `w` is 1 with perspective
    eye: vec4f,
    // `w` is the near plane
    forward: vec4f,
    // `w` is the far plane
    right: vec4f,
    // `w` is the size of a pixel, at a depth of 1 with perspective
    up: vec4f,
    light: vec4f,
}

struct Settings {
    size: vec2f,
    // Width of the lines of the wireframe in pixels. For OUTPUT_CORNER, how near a corner has to be
    line_width: f32,
    // 1 to use the colors of the model
    model_colors: u32,
    mesh_color: vec4f,
    back_face_color: vec4f,
    lattice_color: vec4f,
    wireframe_color: vec4f,
    // The color of supports. The alpha is 0 if they have none of their own
    support_color: vec4f,
    open_edge_color: vec4f,
    // The plane of the section view: its normal, which points to the side that is cut off, and its distance
    // from the origin. The normal is 0 without one
    section: vec4f,
    // Where the origin of the file is. `w` is the length of the axes there in pixels
    origin: vec4f,
    grid_color: vec4f,
    // The center of the floor of the build platform. `w` is the height
    platform_center: vec4f,
    // Half of its size, and the radius of its corners
    platform_size: vec4f,
    platform_color: vec4f,
    // What to draw, one of the constants below
    output: u32,
    // Which surfaces to draw, one of the constants below
    layer: u32,
    // How visible the nodes with the flag SEE_THROUGH are
    opacity: f32,
    // 1 if there are colors of the model to see through
    transparency: u32,
    // What the colors of toolpaths stand for, see `layers.wgsl`
    line_colors: u32,
    // 1 to leave solids open where the section view cuts them
    open_section: u32,
    // Where in the pixel to look, from its center. The passes of a smooth image differ in it
    sample_offset: vec2f,
    // How many different places there are in both directions
    samples: f32,
    // The size of the unit of the grid
    grid_unit: f32,
    // How to draw displaced triangles, one of the constants below
    displacement: u32,
}

struct Globals {
    camera: Camera,
    settings: Settings,
}

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> words: array<u32>;
// What to do with every node of the tree of objects. The first one stands for objects without a node
@group(0) @binding(2) var<storage, read> nodes: array<u32>;

const OBJECT_SIZE: u32 = 52u;
const NONE: u32 = 0xffffffffu;
const FAR_AWAY: f32 = 1e30;

const HAS_COLOR: u32 = 1u;
const MIRRORED: u32 = 2u;
const KEEP_INSIDE: u32 = 4u;
const LATTICE_COLOR: u32 = 8u;

// What to draw: the image, the numbers of the nodes, or 1 where a selected object is
const OUTPUT_NODES: u32 = 1u;
const OUTPUT_SELECTION: u32 = 2u;
// The bits of the depth in front of the camera
const OUTPUT_DEPTH: u32 = 3u;
// The bits of X of `near_corner`. Y and Z follow
const OUTPUT_CORNER: u32 = 4u;
// The bits of X of the normal, which does not have a length of 1. Y and Z follow
const OUTPUT_NORMAL: u32 = 7u;
// The bits of the 6 numbers of `near_edge`
const OUTPUT_EDGE: u32 = 10u;

// Which surfaces to draw. 0 stands for all of them
const LAYER_OPAQUE: u32 = 1u;
const LAYER_SEE_THROUGH: u32 = 2u;

// Displaced triangles have their real shape, or the image of the displacement on them
const DISPLACEMENT_SHAPE: u32 = 0u;
const DISPLACEMENT_IMAGE: u32 = 1u;

// Surfaces that hide less than this are drawn as see-through
const OPAQUE_FROM: f32 = 0.999;
// Colors of the model are never less visible than this, or objects could disappear
const MIN_OPACITY: f32 = 0.1;

// Flags of the nodes, see `tree.rs`
const SELECTED: u32 = 1u;
const HIDDEN: u32 = 2u;
const HAS_SELECTED: u32 = 4u;
const SEE_THROUGH: u32 = 8u;
const HAS_SEE_THROUGH: u32 = 16u;
const SUPPORT: u32 = 32u;
// The triangles do not have to enclose a solid
const OPEN: u32 = 64u;

// A vertex that is not in the image
const NOWHERE: vec4f = vec4f(0.0, 0.0, -1.0, 1.0);

fn read_f32(i: u32) -> f32 {
    return bitcast<f32>(words[i]);
}

fn read_vec3(i: u32) -> vec3f {
    return vec3f(read_f32(i), read_f32(i + 1u), read_f32(i + 2u));
}

fn read_vec4(i: u32) -> vec4f {
    return vec4f(read_vec3(i), read_f32(i + 3u));
}

// ---- Objects. An object is given by the position of its record

fn object_position(index: u32) -> u32 {
    return index * OBJECT_SIZE;
}

fn object_min(o: u32) -> vec3f { return read_vec3(o + 24u); }
fn object_max(o: u32) -> vec3f { return read_vec3(o + 27u); }
fn object_flags(o: u32) -> u32 { return words[o + 31u]; }
fn object_data(o: u32) -> u32 { return words[o + 32u]; }
fn object_nodes(o: u32) -> u32 { return words[o + 33u]; }
fn object_paint(o: u32) -> u32 { return words[o + 34u]; }
fn object_node(o: u32) -> u32 { return words[o + 49u]; }
fn object_edges(o: u32) -> u32 { return words[o + 50u]; }
// 0 without displaced triangles. Otherwise, there are the positions of the paint without the images of
// displacements, of a bit for every triangle, and of the shells
fn object_displaced(o: u32) -> u32 { return words[o + 51u]; }

// Returns true if an object has the color of supports instead of its own.
fn is_marked_support(o: u32) -> bool {
    return globals.settings.support_color.a > 0.0 && (nodes[object_node(o)] & SUPPORT) != 0u;
}

fn is_hidden(o: u32) -> bool {
    let flags = nodes[object_node(o)];
    let is_left_out = globals.settings.output == OUTPUT_SELECTION
        && (flags & (SELECTED | HAS_SELECTED)) == 0u;
    let layer = globals.settings.layer;
    let is_in_other_layer = (layer == LAYER_OPAQUE && (flags & SEE_THROUGH) != 0u)
        || (layer == LAYER_SEE_THROUGH
            && globals.settings.transparency == 0u
            && (flags & (SEE_THROUGH | HAS_SEE_THROUGH)) == 0u);
    return (flags & HIDDEN) != 0u || is_left_out || is_in_other_layer;
}

fn clip_triangles(o: u32) -> u32 { return words[o + 35u]; }
fn clip_nodes(o: u32) -> u32 { return words[o + 36u]; }
fn clip_paint(o: u32) -> u32 { return words[o + 37u]; }

// The first matrix goes from the coordinates of the object to those around it, the second one back
const OUTWARD: u32 = 0u;
const INWARD: u32 = 12u;

fn transform_point(matrix: u32, p: vec3f) -> vec3f {
    let q = vec4f(p, 1.0);
    return vec3f(
        dot(read_vec4(matrix), q),
        dot(read_vec4(matrix + 4u), q),
        dot(read_vec4(matrix + 8u), q),
    );
}

fn transform_vector(matrix: u32, v: vec3f) -> vec3f {
    return vec3f(
        dot(read_vec3(matrix), v),
        dot(read_vec3(matrix + 4u), v),
        dot(read_vec3(matrix + 8u), v),
    );
}

// Converts a normal of the object to the coordinates around it. The result is not normalized.
fn transform_normal(o: u32, n: vec3f) -> vec3f {
    let m = o + INWARD;
    return read_vec3(m) * n.x + read_vec3(m + 4u) * n.y + read_vec3(m + 8u) * n.z;
}

// ---- Rays. The parameter is the depth in front of the camera, in the coordinates of any object

struct Ray {
    origin: vec3f,
    direction: vec3f,
}

fn pixel_ray(position: vec4f) -> Ray {
    let camera = globals.camera;
    let place = (position.xy + globals.settings.sample_offset) / globals.settings.size;
    let x = 2.0 * place.x - 1.0;
    let y = 1.0 - 2.0 * place.y;
    let offset = camera.right.xyz * x + camera.up.xyz * y;
    if camera.eye.w == 0.0 {
        return Ray(camera.eye.xyz + offset, camera.forward.xyz);
    }
    return Ray(camera.eye.xyz, camera.forward.xyz + offset);
}

fn near_plane() -> f32 { return globals.camera.forward.w; }
fn far_plane() -> f32 { return globals.camera.right.w; }

// A ray in the coordinates of an object, whose origin is moved by `shift` to be near the object.
struct LocalRay {
    origin: vec3f,
    direction: vec3f,
    shift: f32,
}

fn to_local(ray: LocalRay, o: u32) -> LocalRay {
    let origin = transform_point(o + INWARD, ray.origin);
    let direction = transform_vector(o + INWARD, ray.direction);
    let shift = -dot(origin, direction) / dot(direction, direction);
    return LocalRay(origin + direction * shift, direction, ray.shift + shift);
}

fn world_ray(position: vec4f) -> LocalRay {
    let ray = pixel_ray(position);
    return LocalRay(ray.origin, ray.direction, 0.0);
}

// Returns the value for the depth buffer.
fn depth_value(t: f32) -> f32 {
    let far = far_plane();
    if globals.camera.eye.w == 0.0 {
        return clamp(t / far, 0.0, 1.0);
    }
    let near = near_plane();
    return clamp(far * (t - near) / ((far - near) * t), 0.0, 1.0);
}

// Returns the direction from the camera to a point.
fn view_direction(world: vec3f) -> vec3f {
    let camera = globals.camera;
    if camera.eye.w == 0.0 {
        return camera.forward.xyz;
    }
    return normalize(world - camera.eye.xyz);
}

// The size of a pixel at a point.
fn pixel_size(world: vec3f) -> f32 {
    let camera = globals.camera;
    if camera.eye.w == 0.0 {
        return camera.up.w;
    }
    return camera.up.w * max(dot(world - camera.eye.xyz, camera.forward.xyz), near_plane());
}

// How much of a pixel at a point each sample stands for, to choose the detail of textures.
fn sample_size(world: vec3f) -> f32 {
    return pixel_size(world) / globals.settings.samples;
}

// A stretch of a ray. It is empty if the start is not before the end.
struct Span {
    start: f32,
    end: f32,
}

const EMPTY: Span = Span(FAR_AWAY, -FAR_AWAY);

// ---- The section view

// Returns the stretch of a ray in front of the camera that the section view leaves.
fn kept_span(ray: LocalRay) -> Span {
    let plane = globals.settings.section;
    let speed = dot(plane.xyz, ray.direction);
    let room = plane.w - dot(plane.xyz, ray.origin);
    var span = Span(near_plane(), far_plane());
    if speed < 0.0 {
        span.start = max(span.start, room / speed);
    } else if speed > 0.0 {
        span.end = min(span.end, room / speed);
    } else if room < 0.0 {
        return EMPTY;
    }
    return span;
}

// Returns true if the ray starts at the plane of the section view, and the depth is there. A solid
// that is found there is cut open.
fn is_at_section(kept: Span, t: f32) -> bool {
    return kept.start > near_plane() && t <= kept.start;
}

// Returns true if a ray that starts inside a solid goes on to where it leaves it, because the solid is left
// open where the section view cuts it.
fn is_left_open(kept: Span) -> bool {
    return globals.settings.open_section != 0u && kept.start > near_plane();
}

// Returns the color of a surface that is seen from the inside.
fn inside_color(o: u32, color: vec4f) -> vec4f {
    // Walls without a thickness have the same color on both sides
    if is_marked_support(o) {
        return color;
    }
    return vec4f(globals.settings.back_face_color.rgb, color.a);
}

fn is_cut_off(world: vec3f) -> bool {
    let plane = globals.settings.section;
    return dot(plane.xyz, world) > plane.w;
}

// Returns the stretch of a ray inside a box.
fn box_span(ray: LocalRay, low: vec3f, high: vec3f) -> Span {
    let direction = select(ray.direction, vec3f(1e-20), abs(ray.direction) < vec3f(1e-20));
    let a = (low - ray.origin) / direction;
    let b = (high - ray.origin) / direction;
    let near = min(a, b);
    let far = max(a, b);
    return Span(max(near.x, max(near.y, near.z)), min(far.x, min(far.y, far.z)));
}

// ---- Light, the same as in `lighting.rs` of the thumbnails

const HIGHLIGHT: f32 = 0.3;

fn shade(color: vec3f, normal: vec3f, view: vec3f) -> vec4f {
    let n = normalize(normal);
    let light = globals.camera.light.xyz;
    let diffuse = max(dot(n, -light), 0.0);
    var specular = 0.0;
    if diffuse > 0.0 {
        specular = HIGHLIGHT * pow(max(dot(reflect(light, n), -view), 0.0), 32.0);
    }
    return vec4f(min(color * (0.15 + diffuse + specular), vec3f(1.0)), 1.0);
}

// Returns how much a surface hides of what is behind it.
fn surface_opacity(node: u32, alpha: f32) -> f32 {
    return alpha * select(1.0, globals.settings.opacity, (nodes[node] & SEE_THROUGH) != 0u);
}

// What to draw for a point of an object. The coverage only has a target for see-through surfaces.
struct Drawn {
    color: vec4f,
    coverage: vec4f,
}

// The corner of a triangle near the pixel, if there is one.
var<private> near_corner: vec3u = vec3u(NONE);

// The ends of the edge of a triangle that is nearest to the pixel, if there is one.
var<private> near_edge: array<u32, 6> = array<u32, 6>(NONE, NONE, NONE, NONE, NONE, NONE);

// Finds the edge of a triangle that is nearest to a pixel in the image.
fn find_edge(triangle: array<vec3f, 3>, pixel: vec2f) {
    var corners = triangle;
    var nearest = 1e30;
    for (var i = 0u; i < 3u; i++) {
        let start = corners[i];
        let end = corners[(i + 1u) % 3u];
        let a = globals.camera.clip_from_world * vec4f(start, 1.0);
        let b = globals.camera.clip_from_world * vec4f(end, 1.0);
        if a.w <= 0.0 || b.w <= 0.0 {
            continue;
        }
        let along = image_place(b) - image_place(a);
        let offset = pixel - image_place(a);
        let part = clamp(dot(offset, along) / max(dot(along, along), 1e-12), 0.0, 1.0);
        let distance = length(offset - along * part);
        if distance < nearest {
            nearest = distance;
            let from_bits = bitcast<vec3u>(start);
            let to_bits = bitcast<vec3u>(end);
            near_edge = array<u32, 6>(
                from_bits.x, from_bits.y, from_bits.z, to_bits.x, to_bits.y, to_bits.z,
            );
        }
    }
}

// Returns where a point in front of the camera is in the image, in pixels.
fn image_place(clip: vec4f) -> vec2f {
    return (vec2f(0.5, -0.5) * clip.xy / clip.w + 0.5) * globals.settings.size;
}

// Returns what to draw for a point of an object at a depth.
fn draw_point(node: u32, color: vec4f, normal: vec3f, view: vec3f, t: f32) -> Drawn {
    let opacity = surface_opacity(node, color.a);
    let layer = globals.settings.layer;
    if layer != 0u && (layer == LAYER_SEE_THROUGH) != (opacity < OPAQUE_FROM) {
        discard;
    }
    if globals.settings.output == OUTPUT_NODES {
        return Drawn(unpack4x8unorm(node), vec4f(1.0));
    }
    if globals.settings.output == OUTPUT_DEPTH {
        return Drawn(unpack4x8unorm(bitcast<u32>(t)), vec4f(1.0));
    }
    if globals.settings.output >= OUTPUT_EDGE {
        return Drawn(unpack4x8unorm(near_edge[globals.settings.output - OUTPUT_EDGE]), vec4f(1.0));
    }
    if globals.settings.output >= OUTPUT_NORMAL {
        let value = normal[globals.settings.output - OUTPUT_NORMAL];
        return Drawn(unpack4x8unorm(bitcast<u32>(value)), vec4f(1.0));
    }
    if globals.settings.output >= OUTPUT_CORNER {
        return Drawn(unpack4x8unorm(near_corner[globals.settings.output - OUTPUT_CORNER]), vec4f(1.0));
    }
    if globals.settings.output == OUTPUT_SELECTION {
        // The other parts of a boolean shape
        if (nodes[node] & SELECTED) == 0u {
            discard;
        }
        return Drawn(vec4f(1.0), vec4f(1.0));
    }
    let shaded = shade(color.rgb, normal, view);
    if layer != LAYER_SEE_THROUGH {
        return Drawn(shaded, vec4f(1.0));
    }
    // See `see_through.wgsl`. Nearer surfaces count more, but those behind them still have to be visible
    let weight = exp2(-4.0 * clamp(t / far_plane(), 0.0, 1.0));
    return Drawn(vec4f(shaded.rgb, 1.0) * (opacity * weight), vec4f(opacity));
}

// Returns a normal that can be used, facing the camera if there is none.
fn usable_normal(normal: vec3f, view: vec3f) -> vec3f {
    let length_squared = dot(normal, normal);
    if length_squared > 0.0 && length_squared < 1e38 {
        return normal;
    }
    return -view;
}

struct RayOut {
    @location(0) color: vec4f,
    @location(1) coverage: vec4f,
    @builtin(frag_depth) depth: f32,
}

// Returns what to draw for a point that was found by a ray.
fn draw_ray_point(node: u32, color: vec4f, normal: vec3f, view: vec3f, t: f32) -> RayOut {
    let drawn = draw_point(node, color, normal, view, t);
    return RayOut(drawn.color, drawn.coverage, depth_value(t));
}

// ---- Boxes around the objects that are found by rays

// Returns a corner of a side of a box, for the 36 vertices of its triangles. Sides that face the
// camera are left out, so that every pixel is only drawn once, also with the camera inside.
//
// `center` and the half axes are in world space.
fn box_vertex(vertex: u32, center: vec3f, axes: mat3x3f) -> vec4f {
    let axis = vertex / 12u;
    let side = select(-1.0, 1.0, (vertex / 6u) % 2u == 1u);
    let corner = array<vec2f, 6>(
        vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
    )[vertex % 6u];

    let out = axes[axis];
    let u = axes[(axis + 1u) % 3u];
    let v = axes[(axis + 2u) % 3u];
    let middle = center + out * side;
    // The box can be skewed, so its sides are not across the axes
    var normal = cross(u, v);
    normal = normal * (select(-1.0, 1.0, dot(normal, out) > 0.0) * side);
    let camera = globals.camera;
    var view = camera.forward.xyz;
    if camera.eye.w != 0.0 {
        view = middle - camera.eye.xyz;
    }
    if dot(normal, view) <= 0.0 {
        return NOWHERE;
    }

    var position = camera.clip_from_world * vec4f(middle + u * corner.x + v * corner.y, 1.0);
    // Only the depth found by the ray counts
    position.z = min(position.z, position.w);
    return position;
}

struct BoxOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) object: u32,
    @location(1) @interpolate(flat) item: u32,
}

@vertex
fn vertex_object_box(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> BoxOut {
    return object_box(object_position(instance), vertex);
}

fn object_box(o: u32, vertex: u32) -> BoxOut {
    if is_hidden(o) {
        return BoxOut(NOWHERE, o, 0u);
    }
    let low = object_min(o);
    let high = object_max(o);
    let half_size = 0.5 * (high - low);
    let center = transform_point(o + OUTWARD, 0.5 * (low + high));
    let axes = mat3x3f(
        transform_vector(o + OUTWARD, vec3f(half_size.x, 0.0, 0.0)),
        transform_vector(o + OUTWARD, vec3f(0.0, half_size.y, 0.0)),
        transform_vector(o + OUTWARD, vec3f(0.0, 0.0, half_size.z)),
    );
    return BoxOut(box_vertex(vertex, center, axes), o, 0u);
}
