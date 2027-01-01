// The inside of displacement meshes, for boolean shapes.
//
// A displaced triangle adds the space between itself and its surface to the mesh, or takes it away where the surface
// is below. So the winding number is that of the flat mesh and 1 more or less for every such space around a point.
// A ray enters and leaves each of them equally often, so small errors at its borders never reach any further.

// Marks the number of a shell in a crossing, with the part of its border in the lowest bits.
const SHELL: u32 = 0x80000000u;
const SHELL_PART_BITS: u32 = 3u;

// The flat triangle as a part of the border, besides the edges and TOP
const BASE: u32 = 4u;

// Most stretches between two borders. It limits the time for damaged images.
const MAX_STRETCHES: u32 = 64u;

// Returns how far the space reaches through the flat triangle, which closes the gaps there.
fn base_overlap(s: u32) -> f32 {
    return 1e-4 * length(read_vec3(s + 3u) - read_vec3(s));
}

// Returns what a shell adds to the winding number at a point between its edges.
fn shell_winding(s: u32, q: vec3f, overlap: f32) -> i32 {
    let height = displacement(s, corner_weights(q));
    if height > 0.0 {
        return select(0, 1, q.z > -overlap && q.z < height);
    }
    return select(0, -1, height < 0.0 && q.z < overlap && q.z > height);
}

var<private> shell_winding_start: i32;

// Adds a crossing, or counts it for the start if it comes before.
fn cross_border(t: f32, change: i32, item: u32, after: Crossing, to_t: f32) {
    let crossing = Crossing(t, change, item);
    if !crosses_before(after, crossing) {
        shell_winding_start += change;
    } else if t < to_t {
        add_crossing(crossing);
    }
}

// Follows a ray through a shell. It always starts at the same place, so that the crossings are exactly the same each
// time.
fn cross_solid_shell(s: u32, number: u32, ray: LocalRay, after: Crossing, to_t: f32) {
    let axes = shell_axes(s);
    let box = shell_box(s, axes);
    let turned = LocalRay((ray.origin - read_vec3(s)) * axes, ray.direction * axes, 0.0);
    let inside = box_span(turned, box.low, box.high);
    if inside.start >= inside.end || inside.start + ray.shift >= to_t {
        return;
    }
    let is_straight = words[s + 36u] == 1u;
    let count = select(BENT_PARTS, 1u, is_straight);
    let length = (inside.end - inside.start) / f32(count);
    let overlap = base_overlap(s);
    // Neighbors overlap a little, which closes the gaps between them. Inside both of them is still inside
    let edge_overlap = select(5e-4, 1e-4, is_straight);
    let item = SHELL | (number << SHELL_PART_BITS);

    var winding = 0;
    var q = to_shell(s, ray.origin + ray.direction * inside.start);
    for (var i = 0u; i < count; i++) {
        let from_t = inside.start + length * f32(i);
        let next = to_shell(s, ray.origin + ray.direction * (from_t + length));
        let start = q;
        q = next;

        // The stretch between the edges
        let from_weights = corner_weights(start) + edge_overlap;
        let to_weights = corner_weights(next) + edge_overlap;
        var span = Span(0.0, 1.0);
        var edges = vec2u(TOP);
        for (var edge = 0u; edge < 3u; edge++) {
            let a = from_weights[edge];
            let b = to_weights[edge];
            if a < 0.0 && b < 0.0 {
                span.end = -1.0;
            } else if a < 0.0 && a / (a - b) > span.start {
                span.start = a / (a - b);
                edges.x = edge;
            } else if b < 0.0 && a / (a - b) < span.end {
                span.end = a / (a - b);
                edges.y = edge;
            }
        }

        var at = span.start;
        var border = edges.x;
        var is_done = span.start >= span.end;
        for (var j = 0u; j < MAX_STRETCHES && !is_done; j++) {
            var to = span.end;
            var next_border = edges.y;
            for (var side = -1.0; side < 2.0; side += 2.0) {
                let place = (side * overlap - start.z) / (next.z - start.z);
                if place > at && place < to {
                    to = place;
                    next_border = BASE;
                }
            }
            // Behind the last border, or it could be found again
            let top = cross_top(s, start, next, Span(at + select(1e-5, 0.0, j == 0u), to));
            if top.t > at && top.t < to {
                to = top.t;
                next_border = TOP;
            }

            let middle = mix(start, next, 0.5 * (at + to));
            var now = shell_winding(s, middle, overlap);
            if now != 0 && !is_straight {
                let weights = max(corner_weights(middle), vec3f(0.0));
                let t = from_t + length * 0.5 * (at + to);
                let hit = ShellHit(t, TOP, weights / (weights.x + weights.y + weights.z), false, false);
                if !is_on_ray(s, ray, hit, middle.z) {
                    now = 0;
                }
            }
            if now != winding {
                let t = from_t + length * at + ray.shift;
                cross_border(t, now - winding, item | border, after, to_t);
                winding = now;
            }
            is_done = to >= span.end;
            at = to;
            border = next_border;
        }
        // Behind an edge, there is nothing in the rest of this part
        let is_outside = span.start >= span.end || span.end < 1.0;
        if winding != 0 && (is_outside || i + 1u == count) {
            let end = select(0.0, span.end, span.start < span.end);
            cross_border(from_t + length * end + ray.shift, -winding, item | edges.y, after, to_t);
            winding = 0;
        }
    }
}

// Adds the crossings with the borders of all shells of a mesh to those of `cross_mesh`. Returns their winding number
// at the start.
fn cross_shells(part: u32, ray: LocalRay, after: Crossing, to_t: f32) -> i32 {
    let displaced = object_displaced(part);
    if displaced == 0u {
        return 0;
    }
    let first_shell = words[displaced + 2u];
    let nodes = words[displaced + 3u];
    let list = words[displaced + 4u];
    let margin = far_plane() * 1e-5;
    shell_winding_start = 0;
    var stack: array<u32, STACK_SIZE>;
    var length = 1u;
    stack[0] = 0u;
    while length > 0u {
        length--;
        let node = nodes + stack[length] * NODE_SIZE;
        let span = box_span(ray, read_vec3(node), read_vec3(node + 4u));
        // Those that end before the start count as nothing there
        if span.start > span.end || span.end + ray.shift < after.t - margin
            || span.start + ray.shift > to_t + margin {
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
            let number = words[list + i];
            cross_solid_shell(first_shell + number * SHELL_SIZE, number, ray, after, to_t);
        }
    }
    return shell_winding_start;
}

struct ShellSurface {
    // Out of the mesh, in its coordinates
    normal: vec3f,
    point: PaintPoint,
}

// Returns what is at a point on the border of a shell. `pixel` is the size of a pixel there.
fn shell_surface(o: u32, part: u32, item: u32, p: vec3f, pixel: f32) -> ShellSurface {
    let displaced = object_displaced(part);
    let number = (item & ~SHELL) >> SHELL_PART_BITS;
    let s = words[displaced + 2u] + number * SHELL_SIZE;
    var border = item & ((1u << SHELL_PART_BITS) - 1u);
    let q = to_shell(s, p);
    var weights = max(corner_weights(q), vec3f(0.0));
    if border < TOP {
        weights[border] = 0.0;
    }
    weights /= max(weights.x + weights.y + weights.z, 1e-20);

    // A ray can reach the surface right between two neighbors, where it enters one of them through the edge
    if border < TOP && words[s + 30u + border] != WALL_TO_ORIGINAL
        && abs(q.z - displacement(s, weights)) < 5.0 * base_overlap(s) {
        border = TOP;
    }

    var normal = shell_normal(s);
    if border != BASE {
        // Below the flat triangle, the mesh is on the other side of a wall
        let is_turned = displacement(s, weights) < 0.0;
        normal = shell_hit_normal(s, ShellHit(0.0, border, weights, false, is_turned));
    }

    let a = read_vec3(s);
    let along_b = transform_vector(part + OUTWARD, read_vec3(s + 3u) - a);
    let along_c = transform_vector(part + OUTWARD, read_vec3(s + 6u) - a);
    let area = 0.5 * length(cross(
        transform_vector(o + OUTWARD, along_b),
        transform_vector(o + OUTWARD, along_c),
    ));
    let point = PaintPoint(words[displaced], words[s + 35u], weights, area / (pixel * pixel));
    return ShellSurface(normal, point);
}
