// Meshes, drawn as triangles, and their wireframe.

// Keeps the back faces behind the front faces at the edges they share.
const BACK_FACE_DEPTH_BIAS: f32 = 1e-6;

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
    if is_hidden(o) {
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

@fragment
fn fragment_mesh(in: MeshOut) -> @location(0) vec4f {
    let view = view_direction(in.world);
    let toward = dot(in.normal, view);
    if toward > 0.0 {
        let color = globals.settings.back_face_color.rgb;
        return draw_point(object_node(in.object), color, -in.normal, view);
    }
    let pixel = pixel_size(in.world);
    let pixel_area = 0.5 * -toward / (pixel * pixel);
    let color = paint_color(object_paint(in.object), in.triangle, in.weights, pixel_area);
    return draw_point(object_node(in.object), object_color(in.object, color), in.normal, view);
}

struct LineOut {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) node: u32,
}

// Draws the edges of the triangles as thin rectangles, 18 vertices for every triangle.
@vertex
fn vertex_wireframe(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> LineOut {
    let o = object_position(instance);
    if is_hidden(o) {
        return LineOut(NOWHERE, 0u);
    }
    let triangle = vertex / 18u;
    let edge = (vertex / 6u) % 3u;
    let corner = array<vec2f, 6>(
        vec2f(0.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
        vec2f(0.0, -1.0), vec2f(1.0, 1.0), vec2f(0.0, 1.0),
    )[vertex % 6u];

    let a = line_end(transform_point(o + OUTWARD, corner_position(o, triangle, edge)));
    let b = line_end(transform_point(o + OUTWARD, corner_position(o, triangle, (edge + 1u) % 3u)));
    if a.w <= 0.0 || b.w <= 0.0 {
        return LineOut(NOWHERE, 0u);
    }
    let size = globals.settings.size;
    let along = (b.xy / b.w - a.xy / a.w) * size;
    let length = length(along);
    if length == 0.0 {
        return LineOut(NOWHERE, 0u);
    }
    let across = vec2f(-along.y, along.x) / length;
    var position = mix(a, b, corner.x);
    let offset = across * corner.y * globals.settings.line_width / size;
    position = vec4f(position.xy + offset * position.w, position.zw);
    return LineOut(position, object_node(o));
}

// Moves a point of a line two pixels closer to the camera. A line reaches beyond the edge it stands
// for, where a sloped surface already has another depth.
fn line_end(world: vec3f) -> vec4f {
    let nearer = 2.0 * pixel_size(world) * globals.settings.line_width;
    return globals.camera.clip_from_world * vec4f(world - view_direction(world) * nearer, 1.0);
}

@fragment
fn fragment_wireframe(in: LineOut) -> @location(0) vec4f {
    return vec4f(selection_tint(in.node, globals.settings.wireframe_color.rgb), 1.0);
}
