// Meshes, drawn as triangles, and their wireframe.

// Keeps the back faces behind the front faces at the edges they share.
const BACK_FACE_DEPTH_BIAS: f32 = 1e-6;

// Returns true for a triangle that is drawn by `displacement.wgsl` instead.
fn is_displaced(o: u32, triangle: u32) -> bool {
    let displaced = object_displaced(o);
    if displaced == 0u || globals.settings.displacement != DISPLACEMENT_SHAPE {
        return false;
    }
    let flags = words[words[displaced + 1u] + triangle / 32u];
    return ((flags >> (triangle % 32u)) & 1u) != 0u;
}

fn mesh_paint(o: u32) -> u32 {
    let displaced = object_displaced(o);
    if displaced == 0u || globals.settings.displacement == DISPLACEMENT_IMAGE {
        return object_paint(o);
    }
    return words[displaced];
}

struct MeshOut {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
    @location(1) weights: vec3f,
    // The cross product of two edges in world space, pointing out of the mesh
    @location(2) @interpolate(flat) normal: vec3f,
    @location(3) @interpolate(flat) object: u32,
    @location(4) @interpolate(flat) triangle: u32,
}

fn corner_position(o: u32, triangle: u32, corner: u32) -> vec3f {
    return read_vec3(object_data(o) + triangle * 9u + corner * 3u);
}

@vertex
fn vertex_mesh(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> MeshOut {
    let o = object_position(instance);
    if is_hidden(o) || is_displaced(o, vertex / 3u) {
        var hidden: MeshOut;
        hidden.position = NOWHERE;
        return hidden;
    }
    let triangle = vertex / 3u;
    let corner = vertex % 3u;
    let corners = array<vec3f, 3>(
        corner_position(o, triangle, 0u),
        corner_position(o, triangle, 1u),
        corner_position(o, triangle, 2u),
    );
    let ab = transform_vector(o + OUTWARD, corners[1] - corners[0]);
    let ac = transform_vector(o + OUTWARD, corners[2] - corners[0]);
    var normal = cross(ab, ac);
    if (object_flags(o) & MIRRORED) != 0u {
        normal = -normal;
    }

    var out: MeshOut;
    out.world = transform_point(o + OUTWARD, corners[corner]);
    out.position = globals.camera.clip_from_world * vec4f(out.world, 1.0);
    out.weights = vec3f(vec3u(corner) == vec3u(0u, 1u, 2u));
    out.normal = normal;
    out.object = o;
    out.triangle = triangle;
    if dot(normal, view_direction(out.world)) > 0.0 {
        // Not behind the far plane, which can be near with perspective
        let moved = out.position.z + BACK_FACE_DEPTH_BIAS * out.position.w;
        out.position.z = max(out.position.z, min(moved, out.position.w));
    }
    return out;
}

// Finds the corner of a triangle that is nearest to the pixel in the image.
fn find_corner(in: MeshOut) {
    var nearest = globals.settings.line_width;
    for (var i = 0u; i < 3u; i++) {
        let corner = transform_point(in.object + OUTWARD, corner_position(in.object, in.triangle, i));
        let clip = globals.camera.clip_from_world * vec4f(corner, 1.0);
        if clip.w <= 0.0 || is_cut_off(corner) {
            continue;
        }
        let distance = distance(image_place(clip), in.position.xy);
        if distance <= nearest {
            nearest = distance;
            near_corner = bitcast<vec3u>(corner);
        }
    }
}

struct MeshPoint {
    @location(0) color: vec4f,
    @location(1) coverage: vec4f,
}

@fragment
fn fragment_mesh(in: MeshOut) -> MeshPoint {
    if is_cut_off(in.world) {
        discard;
    }
    let node = object_node(in.object);
    let view = view_direction(in.world);
    let toward = dot(in.normal, view);
    let pixel = sample_size(in.world);
    let pixel_area = 0.5 * abs(toward) / (pixel * pixel);
    let point = PaintPoint(mesh_paint(in.object), in.triangle, in.weights, pixel_area);
    var color = object_color(in.object, paint_color(point));
    var normal = in.normal;
    if toward > 0.0 {
        // Other kinds of objects do not show their inside either, unless they are cut open
        let is_open = (nodes[node] & OPEN) != 0u || globals.settings.open_section != 0u;
        if !is_open && surface_opacity(node, color.a) < OPAQUE_FROM {
            discard;
        }
        color = inside_color(in.object, color);
        normal = -normal;
    }
    let t = dot(in.world - globals.camera.eye.xyz, globals.camera.forward.xyz);
    if globals.settings.output >= OUTPUT_EDGE {
        let m = in.object + OUTWARD;
        let corners = array<vec3f, 3>(
            transform_point(m, corner_position(in.object, in.triangle, 0u)),
            transform_point(m, corner_position(in.object, in.triangle, 1u)),
            transform_point(m, corner_position(in.object, in.triangle, 2u)),
        );
        find_edge(corners, in.position.xy);
    } else if globals.settings.output >= OUTPUT_CORNER {
        find_corner(in);
    }
    let drawn = draw_point(node, color, normal, view, t);
    return MeshPoint(drawn.color, drawn.coverage);
}

// Draws where the section view cuts through meshes, as boxes around those that reach across its plane.
@vertex
fn vertex_mesh_section(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> BoxOut {
    let o = object_position(instance);
    let plane = globals.settings.section;
    let low = object_min(o);
    let high = object_max(o);
    let center = transform_point(o + OUTWARD, 0.5 * (low + high));
    // The normal in the coordinates of the object
    let m = o + OUTWARD;
    let normal = read_vec3(m) * plane.x + read_vec3(m + 4u) * plane.y + read_vec3(m + 8u) * plane.z;
    let reach = dot(abs(normal), 0.5 * (high - low));
    // An object that is flattened or open has no inside
    let is_flat = all(read_vec3(o + INWARD) == vec3f(0.0));
    let is_open = (nodes[object_node(o)] & OPEN) != 0u;
    if is_flat || is_open || !(abs(dot(plane.xyz, center) - plane.w) <= reach) {
        return BoxOut(NOWHERE, o, 0u);
    }
    return object_box(o, vertex);
}

@fragment
fn fragment_mesh_section(in: BoxOut) -> RayOut {
    let o = in.object;
    let world = world_ray(in.position);
    let kept = kept_span(world);
    let t = kept.start;
    if !is_at_section(kept, t) || t >= far_plane() {
        discard;
    }
    let ray = to_local(world, o);
    // Everything that the ray leaves behind the plane without entering it there is cut open
    if cross_mesh(ray, object_data(o), object_nodes(o), from_depth(t), t) <= 0 {
        discard;
    }
    let color = object_color(o, paint_color(solid_paint(mesh_paint(o))));
    let normal = globals.settings.section.xyz;
    return draw_ray_point(object_node(o), color, normal, normalize(world.direction), t);
}

struct LineOut {
    @builtin(position) position: vec4f,
    @location(0) world: vec3f,
}

const NO_LINE: LineOut = LineOut(NOWHERE, vec3f(0.0));

// Draws the edges of the triangles as thin rectangles, 18 vertices for every triangle.
@vertex
fn vertex_wireframe(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> LineOut {
    let o = object_position(instance);
    if is_hidden(o) {
        return NO_LINE;
    }
    let triangle = vertex / 18u;
    let edge = (vertex / 6u) % 3u;
    let start = transform_point(o + OUTWARD, corner_position(o, triangle, edge));
    let end = transform_point(o + OUTWARD, corner_position(o, triangle, (edge + 1u) % 3u));
    return line_vertex(vertex % 6u, start, end, globals.settings.line_width);
}

// Returns a corner of a line as a thin rectangle. The width is in pixels.
fn line_vertex(vertex: u32, start: vec3f, end: vec3f, width: f32) -> LineOut {
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[vertex];

    let a = line_end(start, width);
    let b = line_end(end, width);
    if a.w <= 0.0 || b.w <= 0.0 {
        return NO_LINE;
    }
    let size = globals.settings.size;
    let along = (b.xy / b.w - a.xy / a.w) * size;
    let length = length(along);
    if length == 0.0 {
        return NO_LINE;
    }
    let across = vec2f(-along.y, along.x) / length;
    var position = mix(a, b, corner.x);
    let offset = across * corner.y * width / size;
    position = vec4f(position.xy + offset * position.w, position.zw);
    return LineOut(position, mix(start, end, corner.x));
}

// Moves a point of a line twice its width closer to the camera. A line reaches beyond the edge it stands
// for, where a sloped surface already has another depth.
fn line_end(world: vec3f, width: f32) -> vec4f {
    let nearer = 2.0 * pixel_size(world) * width;
    return globals.camera.clip_from_world * vec4f(world - view_direction(world) * nearer, 1.0);
}

@fragment
fn fragment_wireframe(in: LineOut) -> @location(0) vec4f {
    if is_cut_off(in.world) {
        discard;
    }
    return vec4f(globals.settings.wireframe_color.rgb, 1.0);
}

const OPEN_EDGE_WIDTH: f32 = 3.0;

// Draws the edges that do not join exactly two triangles, also those of see-through objects.
@vertex
fn vertex_open_edge(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> LineOut {
    let o = object_position(instance);
    if (nodes[object_node(o)] & (HIDDEN | OPEN)) != 0u {
        return NO_LINE;
    }
    let edge = object_edges(o) + vertex / 6u * 6u;
    let start = transform_point(o + OUTWARD, read_vec3(edge));
    let end = transform_point(o + OUTWARD, read_vec3(edge + 3u));
    return line_vertex(vertex % 6u, start, end, OPEN_EDGE_WIDTH * globals.settings.line_width);
}

@fragment
fn fragment_open_edge(in: LineOut) -> @location(0) vec4f {
    if is_cut_off(in.world) {
        discard;
    }
    return vec4f(globals.settings.open_edge_color.rgb, 1.0);
}
