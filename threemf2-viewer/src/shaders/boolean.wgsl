// Boolean shapes. The ray collects where it enters and leaves every part, and follows them from front to
// back to the first point inside the whole shape. See `boolean.rs` of the thumbnails.

// Most levels of boolean shapes in each other, see `MAX_LEVELS` in `scene_data/boolean.rs`.
const MAX_LEVELS: u32 = 16u;

// Most events that are looked at together. If there are more, the ray continues in another round.
// The GPU sets up this memory for every pixel, so more of it is slower.
const MAX_EVENTS: u32 = 16u;
const MAX_ROUNDS: u32 = 64u;

const UNION: u32 = 0u;
const DIFFERENCE: u32 = 1u;

// A place where the ray enters or leaves a part.
struct Event {
    t: f32,
    // Position of the record of the part
    part: u32,
    // 1 where it enters, -1 where it leaves
    change: i32,
    // The triangle, or for a lattice the shape
    item: u32,
    // The part of the shape of a lattice
    shape_part: u32,
}

var<private> events: array<Event, MAX_EVENTS>;
var<private> event_count: u32;
// Only events from this one on are collected
var<private> first_event: Event;

// Returns true if an event comes first. At the same depth the order does not matter, as long as it is always
// the same and no two events are equal: the ray can stop between them and continue later.
fn happens_before(a: Event, b: Event) -> bool {
    if a.t != b.t {
        return a.t < b.t;
    }
    if a.part != b.part {
        return a.part < b.part;
    }
    if a.change != b.change {
        return a.change > b.change;
    }
    if a.item != b.item {
        return a.item < b.item;
    }
    return a.shape_part < b.shape_part;
}

fn add_event(event: Event) {
    if happens_before(event, first_event) {
        return;
    }
    var i = event_count;
    if i == MAX_EVENTS {
        i--;
        if happens_before(events[i], event) {
            return;
        }
    } else {
        event_count++;
    }
    while i > 0u && happens_before(event, events[i - 1u]) {
        events[i] = events[i - 1u];
        i--;
    }
    events[i] = event;
}

// Returns the depth behind which there is no room for more events.
fn events_to() -> f32 {
    if event_count == MAX_EVENTS {
        return events[MAX_EVENTS - 1u].t + 1e-5 * far_plane();
    }
    return FAR_AWAY;
}

// Returns true for a stretch of a ray without events of interest. The margin covers the rounding of boxes:
// the first event must be found again, or a part would never end.
fn is_unneeded(ray: LocalRay, span: Span) -> bool {
    let margin = far_plane() * 1e-5;
    return span.start > span.end
        || span.end + ray.shift < first_event.t - margin
        || span.start + ray.shift > events_to();
}

fn part_is_lattice(part: u32) -> bool { return words[part + 39u] == 1u; }
fn part_level(part: u32) -> u32 { return words[part + 38u]; }

// Adds the stretches inside a mesh.
fn add_mesh_events(part: u32, ray: LocalRay) {
    // The winding number says what is inside before the first event that is still of interest
    var from_crossing = from_depth(first_event.t - 1e-5 * far_plane());
    var winding = 0;
    for (var round = 0u; round < MAX_CROSSING_ROUNDS; round++) {
        let to_t = events_to();
        let around = cross_mesh(ray, object_data(part), object_nodes(part), from_crossing, to_t);
        let around_shells = cross_shells(part, ray, from_crossing, to_t);
        if round == 0u {
            winding = around + around_shells;
        }
        for (var i = 0u; i < crossing_count; i++) {
            let crossing = crossings[i];
            let before = winding > 0;
            winding += crossing.winding;
            if before != (winding > 0) {
                add_event(Event(crossing.t, part, select(1, -1, before), crossing.triangle, 0u));
            }
        }
        if !has_more_crossings {
            return;
        }
        from_crossing = crossings[MAX_CROSSINGS - 1u];
    }
}

// Adds the stretches inside a beam or ball, cut by the clipping mesh of its lattice.
fn add_shape_events(part: u32, ray: LocalRay, index: u32) {
    let shape = read_shape(object_data(part), index);
    let spans = shape_spans(ray, shape);
    let keep_inside = (object_flags(part) & KEEP_INSIDE) != 0u;
    let is_cut = (shape.kind & UNCUT) == 0u;
    var after = -FAR_AWAY;
    // At most three times. A fixed number would make the compiler repeat the code
    loop {
        let span = next_span(spans, after);
        if span.x >= span.y {
            return;
        }
        after = span.y;

        var winding = 0;
        var inside = !is_cut;
        var from_crossing = from_depth(span.x);
        for (var round = 0u; is_cut && round < MAX_CROSSING_ROUNDS; round++) {
            let around = cross_mesh(ray, clip_triangles(part), clip_nodes(part), from_crossing, span.y);
            if round == 0u {
                winding = around;
                inside = (winding > 0) == keep_inside;
                if inside {
                    add_event(Event(span.x, part, 1, index, u32(span.z)));
                }
            }
            for (var c = 0u; c < crossing_count; c++) {
                winding += crossings[c].winding;
                let now = (winding > 0) == keep_inside;
                if now != inside {
                    let change = select(-1, 1, now);
                    add_event(Event(crossings[c].t, part, change, crossings[c].triangle, CUT));
                    inside = now;
                }
            }
            if !has_more_crossings {
                break;
            }
            from_crossing = crossings[MAX_CROSSINGS - 1u];
        }
        if !is_cut {
            add_event(Event(span.x, part, 1, index, u32(span.z)));
        }
        if inside {
            add_event(Event(span.y, part, -1, index, last_part(spans, span.y)));
        }
    }
}

fn add_lattice_events(part: u32, ray: LocalRay) {
    let nodes = object_nodes(part);
    var stack: array<u32, STACK_SIZE>;
    var length = 1u;
    stack[0] = 0u;
    while length > 0u {
        length--;
        let node = nodes + stack[length] * NODE_SIZE;
        let span = box_span(ray, read_vec3(node), read_vec3(node + 4u));
        if is_unneeded(ray, span) {
            continue;
        }
        let first = words[node + 3u];
        let count = words[node + 7u];
        if count == 0u {
            if length + 2u <= STACK_SIZE {
                stack[length] = first;
                stack[length + 1u] = first + 1u;
                length += 2u;
            }
            continue;
        }
        for (var i = first; i < first + count; i++) {
            add_shape_events(part, ray, i);
        }
    }
}

// Collects the events of all parts from `first_event` on.
fn collect_events(o: u32, ray: LocalRay) {
    event_count = 0u;
    var stack: array<u32, STACK_SIZE>;
    var length = 1u;
    stack[0] = 0u;
    while length > 0u {
        length--;
        let node = object_nodes(o) + stack[length] * NODE_SIZE;
        let span = box_span(ray, read_vec3(node), read_vec3(node + 4u));
        if is_unneeded(ray, span) {
            continue;
        }
        let first = words[node + 3u];
        let count = words[node + 7u];
        if count == 0u {
            if length + 2u <= STACK_SIZE {
                stack[length] = first;
                stack[length + 1u] = first + 1u;
                length += 2u;
            }
            continue;
        }
        for (var i = first; i < first + count; i++) {
            let part = object_data(o) + i * OBJECT_SIZE;
            let local = to_local(ray, part);
            if part_is_lattice(part) {
                add_lattice_events(part, local);
            } else {
                add_mesh_events(part, local);
            }
        }
    }
}

fn operation(o: u32, level: u32) -> u32 {
    return words[words[o + 40u] + (level - 1u) * 2u];
}

fn operand_count(o: u32, level: u32) -> i32 {
    return i32(words[words[o + 40u] + (level - 1u) * 2u + 1u]);
}

// Returns true for an event where the surface of the whole shape can start. It can end at all others.
fn can_start(o: u32, event: Event) -> bool {
    let level = part_level(event.part);
    if level > 0u && operation(o, level) == DIFFERENCE {
        return event.change < 0;
    }
    return event.change > 0;
}

// Returns the first point after `from_t` inside the shape. If the shape is already around the start, the
// result is at `from_t` and has the part that is there, or with `is_open` where the ray leaves the shape.
fn first_boolean_hit(o: u32, ray: LocalRay, from_t: f32, is_open: bool) -> Event {
    let nothing = Event(FAR_AWAY, 0u, 0, 0u, 0u);
    let level_count = words[o + 41u];
    // Stretches that are shorter than this are rounding
    let shortest = far_plane() * 1e-6;
    // How many stretches of each level the ray is in. Level 0 is the innermost base
    var depths: array<i32, MAX_LEVELS + 1u>;
    var surface = nothing;
    // Where the ray entered the innermost base and any part that was added to it
    var base = nothing;
    var added = nothing;
    // Whether the start is inside, and where the ray may have left the shape since then
    var leaves = false;
    var end = nothing;

    first_event = Event(-FAR_AWAY, 0u, 0, 0u, 0u);
    for (var round = 0u; round < MAX_ROUNDS; round++) {
        collect_events(o, ray);
        var count = event_count;
        // Full is taken as a sign that there are more
        let has_more = event_count == MAX_EVENTS;
        if has_more {
            // The last one starts the next round, as it is not known what comes after it
            count--;
            first_event = events[count];
        }

        for (var i = 0u; i < count; i++) {
            let event = events[i];
            depths[part_level(event.part)] += event.change;
            if can_start(o, event) {
                surface = event;
            } else {
                end = event;
            }
            if event.change > 0 {
                let level = part_level(event.part);
                if level == 0u {
                    base = event;
                } else if operation(o, level) == UNION {
                    added = event;
                }
            }
            if i + 1u < event_count && events[i + 1u].t - event.t <= shortest {
                continue;
            }

            var inside = depths[0] > 0;
            for (var level = 1u; level <= level_count; level++) {
                let operands = depths[level];
                let kind = operation(o, level);
                if kind == UNION {
                    inside = inside || operands > 0;
                } else if kind == DIFFERENCE {
                    inside = inside && operands == 0;
                } else {
                    inside = inside && operands == operand_count(o, level);
                }
            }
            if leaves && !inside {
                return end;
            }
            if leaves || !inside {
                continue;
            }
            if event.t >= from_t {
                return surface;
            }
            // The start is inside. The solid is cut open there if it does not end before
            if i + 1u >= event_count || events[i + 1u].t > from_t {
                if is_open {
                    leaves = true;
                    continue;
                }
                if depths[0] > 0 {
                    surface = base;
                } else {
                    surface = added;
                }
                surface.t = from_t;
                return surface;
            }
        }
        if !has_more {
            break;
        }
    }
    return nothing;
}

@fragment
fn fragment_boolean(in: BoxOut) -> RayOut {
    let o = in.object;
    let world = world_ray(in.position);
    let ray = to_local(world, o);
    let kept = kept_span(world);
    let hit = first_boolean_hit(o, ray, kept.start, is_left_open(kept));
    if hit.t >= kept.end {
        discard;
    }

    let part = hit.part;
    let part_ray = to_local(ray, part);
    let p = part_ray.origin + part_ray.direction * (hit.t - part_ray.shift);
    let view = normalize(world.direction);

    let is_shell = !part_is_lattice(part) && (hit.item & SHELL) != 0u;
    var normal: vec3f;
    var point: PaintPoint;
    if part_is_lattice(part) {
        let lattice_hit = LatticeHit(hit.t, hit.shape_part, hit.item, false);
        normal = lattice_normal(part, lattice_hit, p);
        point = lattice_paint(part, lattice_hit, p);
    } else if is_at_section(kept, hit.t) {
        point = solid_paint(mesh_paint(part));
    } else if is_shell {
        let pixel = sample_size(world.origin + world.direction * hit.t);
        let surface = shell_surface(o, part, hit.item, p, pixel);
        normal = surface.normal;
        point = surface.point;
    } else {
        normal = triangle_normal(object_data(part), hit.item);
        // Half of the normal is the area of the triangle. In world space it is scaled by the
        // determinant, which the ray already contains
        let across = pixel_step(part, o);
        let pixel_area = 0.5 * abs(dot(normal, part_ray.direction))
            / max(abs(dot(across, part_ray.direction)), 1e-30)
            / area_scale(world.origin + world.direction * hit.t);
        point = triangle_paint(object_data(part), mesh_paint(part), hit.item, p, pixel_area);
        if globals.settings.output >= OUTPUT_EDGE {
            var corners: array<vec3f, 3>;
            for (var i = 0u; i < 3u; i++) {
                let corner = read_vec3(object_data(part) + hit.item * 9u + i * 3u);
                corners[i] = transform_point(o + OUTWARD, transform_point(part + OUTWARD, corner));
            }
            find_edge(corners, in.position.xy);
        }
    }
    normal = transform_normal(o, transform_normal(part, normal));
    if hit.change < 0 {
        // The surface left by a removed part is its own, seen from the inside
        normal = -normal;
    }
    normal = usable_normal(normal, view);
    if is_shell {
        // The slope is taken from around the point, which can be on the other side of a sharp edge
        normal = normalize(normal);
        normal -= view * max(dot(normal, view), 0.0);
        normal = usable_normal(normal, view);
    }
    if is_at_section(kept, hit.t) {
        normal = globals.settings.section.xyz;
    }
    var color = object_color(o, paint_color(point));
    if !can_start(o, hit) {
        color = inside_color(o, color);
    }
    return draw_ray_point(object_node(part), color, normal, view, hit.t);
}

// Returns the cross product of a step of length 1 to the right and one up, in the coordinates of a part.
fn pixel_step(part: u32, o: u32) -> vec3f {
    let right = transform_vector(o + INWARD, normalize(globals.camera.right.xyz));
    let up = transform_vector(o + INWARD, normalize(globals.camera.up.xyz));
    return cross(transform_vector(part + INWARD, right), transform_vector(part + INWARD, up));
}

// Returns the area of a pixel at a point.
fn area_scale(world: vec3f) -> f32 {
    let size = sample_size(world);
    return size * size;
}
