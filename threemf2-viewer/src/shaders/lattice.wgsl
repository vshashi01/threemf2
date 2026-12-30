// Beam lattices. Every beam and ball is drawn as a box, whose pixels find the exact shape with a ray.
// See `beam_lattice.rs` and `clipped.rs` of the thumbnails.

const SHAPE_SIZE: u32 = 12u;
const BALL: u32 = 16u;
// Set for shapes that the clipping mesh does not touch: all of the shape is left, or nothing
const UNCUT: u32 = 32u;
const REMOVED: u32 = 64u;
const BUTT: u32 = 0u;
const SPHERE: u32 = 1u;

// The parts of a shape: the round caps at its ends, and the cone section between them. CUT stands for
// the triangles of the clipping mesh.
const CUT: u32 = 3u;
const FRUSTUM: u32 = 2u;

struct Shape {
    start: vec3f,
    radii: vec2f,
    axis: vec3f,
    length: f32,
    kind: u32,
}

fn read_shape(data: u32, index: u32) -> Shape {
    let s = data + index * SHAPE_SIZE;
    return Shape(
        read_vec3(s),
        vec2f(read_f32(s + 3u), read_f32(s + 8u)),
        read_vec3(s + 4u),
        read_f32(s + 7u),
        words[s + 9u],
    );
}

fn shape_cap(shape: Shape, end: u32) -> u32 {
    return (shape.kind >> (2u * end)) & 3u;
}

fn sphere_span(ray: LocalRay, center: vec3f, radius: f32) -> Span {
    let offset = ray.origin - center;
    let speed = dot(ray.direction, ray.direction);
    let middle = -dot(offset, ray.direction) / speed;
    let nearest = offset + ray.direction * middle;
    let square = radius * radius - dot(nearest, nearest);
    if square <= 0.0 {
        return EMPTY;
    }
    let reach = sqrt(square / speed);
    return Span(middle - reach, middle + reach);
}

// The section of a cone between the ends of a beam.
fn frustum_span(ray: LocalRay, shape: Shape) -> Span {
    let axis = shape.axis;
    let offset = ray.origin - shape.start;
    let x = dot(offset, axis);
    let dx = dot(ray.direction, axis);
    var span = Span(-FAR_AWAY, FAR_AWAY);
    if abs(dx) > 1e-9 * length(ray.direction) {
        let a = -x / dx;
        let b = (shape.length - x) / dx;
        span = Span(min(a, b), max(a, b));
    } else if x < 0.0 || x > shape.length {
        return EMPTY;
    }

    // The distance from the axis is at most the radius: a t^2 + 2 b t + c <= 0
    let slope = (shape.radii.y - shape.radii.x) / shape.length;
    let radius = shape.radii.x + slope * x;
    let away = offset - axis * x;
    let direction = ray.direction - axis * dx;
    let a = dot(direction, direction) - slope * slope * dx * dx;
    let b = dot(away, direction) - slope * dx * radius;
    let c = dot(away, away) - radius * radius;
    let speed = dot(ray.direction, ray.direction);

    if abs(a) <= 1e-10 * speed {
        if abs(b) <= 1e-10 * speed {
            if c > 0.0 {
                return EMPTY;
            }
            return span;
        }
        let root = -0.5 * c / b;
        if b > 0.0 {
            return Span(span.start, min(span.end, root));
        }
        return Span(max(span.start, root), span.end);
    }

    let square = b * b - a * c;
    if square <= 0.0 {
        if a > 0.0 {
            return EMPTY;
        }
        return span;
    }
    let q = -(b + select(-1.0, 1.0, b >= 0.0) * sqrt(square));
    let r1 = q / a;
    var r2 = r1;
    if q != 0.0 {
        r2 = c / q;
    }
    let low = min(r1, r2);
    let high = max(r1, r2);
    if a > 0.0 {
        return Span(max(span.start, low), min(span.end, high));
    }
    // The ray is outside between the roots. Only one side of it is between the ends of the beam
    let before = Span(span.start, min(span.end, low));
    if before.start < before.end {
        return before;
    }
    return Span(max(span.start, high), span.end);
}

fn cap_span(ray: LocalRay, shape: Shape, end: u32) -> Span {
    let cap = shape_cap(shape, end);
    if cap == BUTT {
        return EMPTY;
    }
    let center = shape.start + shape.axis * (shape.length * f32(end));
    var span = sphere_span(ray, center, shape.radii[end]);
    if cap == SPHERE || span.start >= span.end {
        return span;
    }

    // Only the half beyond the end
    let out = shape.axis * select(-1.0, 1.0, end == 1u);
    let x = dot(ray.origin - center, out);
    let dx = dot(ray.direction, out);
    if dx > 0.0 {
        span.start = max(span.start, -x / dx);
    } else if dx < 0.0 {
        span.end = min(span.end, -x / dx);
    } else if x < 0.0 {
        return EMPTY;
    }
    return span;
}

// The stretches of a ray inside the parts of a shape, with the depths of the camera.
fn shape_spans(ray: LocalRay, shape: Shape) -> array<Span, 3> {
    // Rounding is best near the shape
    let to_middle = shape.start + shape.axis * (0.5 * shape.length) - ray.origin;
    let advance = dot(to_middle, ray.direction) / dot(ray.direction, ray.direction);
    let near = LocalRay(ray.origin + ray.direction * advance, ray.direction, ray.shift + advance);

    var spans: array<Span, 3>;
    if (shape.kind & REMOVED) != 0u {
        return array<Span, 3>(EMPTY, EMPTY, EMPTY);
    }
    if (shape.kind & BALL) != 0u {
        spans = array<Span, 3>(sphere_span(near, shape.start, shape.radii.x), EMPTY, EMPTY);
    } else {
        spans = array<Span, 3>(
            cap_span(near, shape, 0u),
            cap_span(near, shape, 1u),
            frustum_span(near, shape),
        );
    }
    for (var i = 0u; i < 3u; i++) {
        if spans[i].start < spans[i].end {
            spans[i] = Span(spans[i].start + near.shift, spans[i].end + near.shift);
        } else {
            spans[i] = EMPTY;
        }
    }
    return spans;
}

// Returns the outward normal of a part of a shape at a point on it.
fn shape_normal(shape: Shape, part: u32, p: vec3f) -> vec3f {
    if part < FRUSTUM {
        return p - (shape.start + shape.axis * (shape.length * f32(part)));
    }
    let offset = p - shape.start;
    let x = dot(offset, shape.axis);
    let away = offset - shape.axis * x;
    let side = normalize(vec2f(shape.radii.x - shape.radii.y, shape.length));
    let to_side = side.x * x + side.y * (length(away) - shape.radii.x);
    if -x > to_side && -x > x - shape.length {
        return -shape.axis;
    }
    if x - shape.length > to_side {
        return shape.axis;
    }
    let distance = length(away);
    if distance == 0.0 {
        return shape.axis;
    }
    return shape.axis * side.x + away * (side.y / distance);
}

fn shape_paint(paint: u32, index: u32, shape: Shape, p: vec3f) -> PaintPoint {
    var position = 0.0;
    if shape.length > 0.0 {
        position = clamp(dot(p - shape.start, shape.axis) / shape.length, 0.0, 1.0);
    }
    return PaintPoint(paint, index, vec3f(1.0 - position, position, 0.0), FAR_AWAY);
}

// Where a ray meets a lattice.
struct LatticeHit {
    t: f32,
    part: u32,
    // The triangle of the clipping mesh for CUT, otherwise the shape
    item: u32,
    // Whether the ray leaves the lattice there
    leaves: bool,
}

// Returns the normal of a lattice at a hit, in its own coordinates.
fn lattice_normal(o: u32, hit: LatticeHit, p: vec3f) -> vec3f {
    if hit.part == CUT {
        let normal = triangle_normal(clip_triangles(o), hit.item);
        return select(-normal, normal, (object_flags(o) & KEEP_INSIDE) != 0u);
    }
    return shape_normal(read_shape(object_data(o), hit.item), hit.part, p);
}

fn lattice_paint(o: u32, hit: LatticeHit, p: vec3f) -> PaintPoint {
    if hit.part == CUT {
        return triangle_paint(clip_triangles(o), clip_paint(o), hit.item, p, FAR_AWAY);
    }
    return shape_paint(object_paint(o), hit.item, read_shape(object_data(o), hit.item), p);
}

// Joins the stretches of the parts that overlap. Returns the first joined stretch that ends after
// `after`, and the part it starts with.
fn next_span(spans: array<Span, 3>, after: f32) -> vec3f {
    var all = spans;
    var part = NONE;
    var start = FAR_AWAY;
    for (var i = 0u; i < 3u; i++) {
        if all[i].start < all[i].end && all[i].end > after && all[i].start < start {
            start = all[i].start;
            part = i;
        }
    }
    if part == NONE {
        return vec3f(FAR_AWAY, -FAR_AWAY, 0.0);
    }
    var end = all[part].end;
    for (var step = 0u; step < 2u; step++) {
        for (var i = 0u; i < 3u; i++) {
            if all[i].start <= end {
                end = max(end, all[i].end);
            }
        }
    }
    return vec3f(start, end, f32(part));
}

// Returns the part that a joined stretch ends with.
fn last_part(spans: array<Span, 3>, end: f32) -> u32 {
    var all = spans;
    for (var i = 0u; i < 2u; i++) {
        if all[i].end == end {
            return i;
        }
    }
    return FRUSTUM;
}

// Returns the first point of a shape after `from_t` that the clipping mesh of the lattice leaves. With
// `is_open`, a shape that is already around the start is hit where the ray leaves it.
fn first_shape_hit(o: u32, ray: LocalRay, index: u32, from_t: f32, is_open: bool) -> LatticeHit {
    let shape = read_shape(object_data(o), index);
    let spans = shape_spans(ray, shape);
    let keep_inside = (object_flags(o) & KEEP_INSIDE) != 0u;
    var after = from_t;
    // At most three times. A fixed number would make the compiler repeat the code
    loop {
        let span = next_span(spans, after);
        if span.x >= span.y {
            break;
        }
        let start = max(span.x, from_t);
        let at_start = LatticeHit(start, u32(span.z), index, false);
        let at_end = LatticeHit(span.y, last_part(spans, span.y), index, true);
        let starts_inside = is_open && span.x < from_t;
        if (shape.kind & UNCUT) != 0u {
            if starts_inside {
                return at_end;
            }
            return at_start;
        }
        var leaves = false;
        var winding = 0;
        var from_crossing = from_depth(start);
        for (var round = 0u; round < MAX_CROSSING_ROUNDS; round++) {
            let around = cross_mesh(ray, clip_triangles(o), clip_nodes(o), from_crossing, span.y);
            if round == 0u {
                winding = around;
                if (winding > 0) == keep_inside {
                    if !starts_inside {
                        return at_start;
                    }
                    leaves = true;
                }
            }
            for (var c = 0u; c < crossing_count; c++) {
                winding += crossings[c].winding;
                if ((winding > 0) == keep_inside) != leaves {
                    return LatticeHit(crossings[c].t, CUT, crossings[c].triangle, leaves);
                }
            }
            if !has_more_crossings {
                break;
            }
            from_crossing = crossings[MAX_CROSSINGS - 1u];
        }
        if leaves {
            return at_end;
        }
        after = span.y;
    }
    return LatticeHit(FAR_AWAY, 0u, 0u, false);
}

@vertex
fn vertex_lattice(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> BoxOut {
    let o = object_position(instance);
    if is_hidden(o) {
        return BoxOut(NOWHERE, o, 0u);
    }
    let index = words[words[o + 48u] + vertex / 36u];
    let shape = read_shape(object_data(o), index);

    let radius = max(shape.radii.x, shape.radii.y) * 1.001;
    var low = -shape.radii.x;
    var high = shape.length + shape.radii.y;
    if (shape.kind & BALL) != 0u {
        high = shape.radii.x;
    } else {
        low = select(low, 0.0, shape_cap(shape, 0u) == BUTT);
        high = select(high, shape.length, shape_cap(shape, 1u) == BUTT);
    }
    let across = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(shape.axis.x) > 0.7);
    let u = normalize(cross(shape.axis, across));
    let v = cross(shape.axis, u);
    let half_length = 0.5005 * (high - low);
    let center = transform_point(o + OUTWARD, shape.start + shape.axis * (0.5 * (low + high)));
    let axes = mat3x3f(
        transform_vector(o + OUTWARD, shape.axis * half_length),
        transform_vector(o + OUTWARD, u * radius),
        transform_vector(o + OUTWARD, v * radius),
    );
    return BoxOut(box_vertex(vertex % 36u, center, axes), o, index);
}

// Draws shapes that are not cut. It leaves the clipping mesh out completely, because the GPU would
// set up its memory for every pixel, which takes longer than everything else here.
@fragment
fn fragment_uncut_lattice(in: BoxOut) -> RayOut {
    let o = in.object;
    let world = world_ray(in.position);
    let ray = to_local(world, o);
    let shape = read_shape(object_data(o), in.item);
    let kept = kept_span(world);
    let spans = shape_spans(ray, shape);
    let span = next_span(spans, kept.start);
    let leaves = is_left_open(kept) && span.x < kept.start;
    var t = max(span.x, kept.start);
    var part = u32(span.z);
    if leaves {
        t = span.y;
        part = last_part(spans, span.y);
    }
    if span.x >= span.y || t >= kept.end {
        discard;
    }

    let p = ray.origin + ray.direction * (t - ray.shift);
    let view = normalize(world.direction);
    var normal = globals.settings.section.xyz;
    if !is_at_section(kept, t) {
        let outward = shape_normal(shape, part, p) * select(1.0, -1.0, leaves);
        normal = usable_normal(transform_normal(o, outward), view);
    }
    var color = object_color(o, paint_color(shape_paint(object_paint(o), in.item, shape, p)));
    if leaves {
        color = inside_color(o, color);
    }
    return draw_ray_point(object_node(o), color, normal, view, t);
}

@fragment
fn fragment_cut_lattice(in: BoxOut) -> RayOut {
    let o = in.object;
    let world = world_ray(in.position);
    let ray = to_local(world, o);
    let kept = kept_span(world);
    let hit = first_shape_hit(o, ray, in.item, kept.start, is_left_open(kept));
    if hit.t >= kept.end {
        discard;
    }

    let p = ray.origin + ray.direction * (hit.t - ray.shift);
    let view = normalize(world.direction);
    var normal = globals.settings.section.xyz;
    if !is_at_section(kept, hit.t) {
        let outward = lattice_normal(o, hit, p) * select(1.0, -1.0, hit.leaves);
        normal = usable_normal(transform_normal(o, outward), view);
    }
    var color = object_color(o, paint_color(lattice_paint(o, hit, p)));
    if hit.leaves {
        color = inside_color(o, color);
    }
    return draw_ray_point(object_node(o), color, normal, view, hit.t);
}
