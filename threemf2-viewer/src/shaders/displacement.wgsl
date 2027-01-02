// Displaced triangles. Each is drawn as a box around the space its surface can reach, and pixels find the surface
// in it with a ray. See `displacement.rs`.
//
// A point there is given by its place in the triangle and its height along the direction there. With the same
// direction at all corners, a ray is also straight in these coordinates.

const SHELL_SIZE: u32 = 38u;

// Stretches of a ray that count as straight, for shells with different directions.
const BENT_PARTS: u32 = 16u;

// Most steps through an image. They become longer after every few steps, so that all rays get through.
const MAX_SHELL_STEPS: u32 = 640u;
const STEPS_PER_LEVEL: u32 = 40u;
const REFINEMENTS: u32 = 14u;

// What was hit instead of an edge
const TOP: u32 = 3u;

const WALL_TO_ORIGINAL: u32 = 0u;

fn shell_normal(s: u32) -> vec3f {
    let a = read_vec3(s);
    return normalize(cross(read_vec3(s + 3u) - a, read_vec3(s + 6u) - a));
}

// The axes of the box around a shell: along an edge, across it, and out of the triangle.
fn shell_axes(s: u32) -> mat3x3f {
    let normal = shell_normal(s);
    let along = normalize(read_vec3(s + 3u) - read_vec3(s));
    return mat3x3f(along, cross(normal, along), normal);
}

struct ShellBox {
    low: vec3f,
    high: vec3f,
}

// Returns the box along the axes, from the first corner.
fn shell_box(s: u32, axes: mat3x3f) -> ShellBox {
    var box = ShellBox(vec3f(FAR_AWAY), vec3f(-FAR_AWAY));
    let first = read_vec3(s);
    for (var i = 0u; i < 6u; i++) {
        let corner = i % 3u;
        let distance = read_f32(s + 33u + i / 3u);
        let p = read_vec3(s + corner * 3u) + read_vec3(s + 9u + corner * 3u) * distance;
        let place = (p - first) * axes;
        box.low = min(box.low, place);
        box.high = max(box.high, place);
    }
    let margin = read_f32(s + 37u) + 1e-3 * length(box.high - box.low);
    return ShellBox(box.low - margin, box.high + margin);
}

@vertex
fn vertex_shell(
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
) -> BoxOut {
    let o = object_position(instance);
    let s = words[object_displaced(o) + 2u] + vertex / 36u * SHELL_SIZE;
    if is_hidden(o) {
        return BoxOut(NOWHERE, o, s);
    }
    let axes = shell_axes(s);
    let box = shell_box(s, axes);
    let half_size = 0.5 * (box.high - box.low);
    let center = read_vec3(s) + axes * (0.5 * (box.low + box.high));
    let world_axes = mat3x3f(
        transform_vector(o + OUTWARD, axes[0] * half_size.x),
        transform_vector(o + OUTWARD, axes[1] * half_size.y),
        transform_vector(o + OUTWARD, axes[2] * half_size.z),
    );
    return BoxOut(box_vertex(vertex % 36u, transform_point(o + OUTWARD, center), world_axes), o, s);
}

// ---- The image

fn height_texel(map: u32, position: vec2i) -> f32 {
    let x = tile(words[map + 2u], position.x, i32(words[map]));
    let y = tile(words[map + 3u], position.y, i32(words[map + 1u]));
    let i = u32(y) * words[map] + u32(x);
    return unpack2x16unorm(words[words[map + 6u] + i / 2u])[i & 1u];
}

fn shell_uv(s: u32, weights: vec3f) -> vec2f {
    let a = vec2f(read_f32(s + 18u), read_f32(s + 19u));
    let b = vec2f(read_f32(s + 20u), read_f32(s + 21u));
    let c = vec2f(read_f32(s + 22u), read_f32(s + 23u));
    return a * weights.x + b * weights.y + c * weights.z;
}

fn image_size(map: u32) -> vec2f {
    return vec2f(f32(words[map]), f32(words[map + 1u]));
}

// Returns whether there is no displacement at a place, because the image ends there and does not repeat.
fn is_beyond(map: u32, uv: vec2f) -> bool {
    let beyond = (uv < vec2f(0.0)) | (uv > vec2f(1.0));
    return (words[map + 2u] == 3u && beyond.x) || (words[map + 3u] == 3u && beyond.y);
}

// Returns the displacement at a place in the image, before the factor of the corners.
fn image_displacement(s: u32, uv: vec2f) -> f32 {
    let map = words[s + 29u];
    if is_beyond(map, uv) {
        return 0.0;
    }
    // The coordinates start at the lower left corner, the image at the upper left one
    let scaled = vec2f(uv.x, 1.0 - uv.y) * image_size(map);
    var corner = floor(scaled);
    var part = vec2f(0.0);
    var count = 1u;
    if words[map + 4u] != 1u {
        corner = floor(scaled - 0.5);
        part = scaled - 0.5 - corner;
        count = 4u;
    }
    var value = 0.0;
    for (var i = 0u; i < count; i++) {
        let offset = vec2u(i & 1u, i >> 1u);
        let weight = select(1.0 - part, part, offset == vec2u(1u));
        value += height_texel(map, vec2i(corner) + vec2i(offset)) * weight.x * weight.y;
    }
    return value * read_f32(s + 27u) + read_f32(s + 28u);
}

fn displacement(s: u32, weights: vec3f) -> f32 {
    return dot(read_vec3(s + 24u), weights) * image_displacement(s, shell_uv(s, weights));
}

// Returns the lowest and highest displacement between two places in the image that are at most as far apart as
// an area of the level.
fn displacement_range(s: u32, from_uv: vec2f, to_uv: vec2f, factors: vec2f, level: u32) -> vec2f {
    let map = words[s + 29u];
    let size = image_size(map);
    let a = vec2f(from_uv.x, 1.0 - from_uv.y) * size;
    let b = vec2f(to_uv.x, 1.0 - to_uv.y) * size;
    // With the texels around the places, and a little more for rounding
    var low = vec2i(floor(min(a, b) - 0.51));
    var high = vec2i(floor(max(a, b) + 0.51));
    let whole = vec2i(size);
    let last_level = words[map + 5u] - 1u;
    var used = min(level, last_level);
    for (var axis = 0u; axis < 2u; axis++) {
        let style = words[map + 2u + axis];
        if style <= 1u {
            let n = f32(whole[axis]);
            if floor(f32(low[axis]) / n) != floor(f32(high[axis]) / n) {
                // Across the edge of the image, which has the values of the whole image as its area
                used = last_level;
            }
        }
        let first = tile(style, low[axis], whole[axis]);
        let last = tile(style, high[axis], whole[axis]);
        low[axis] = min(first, last);
        high[axis] = max(first, last);
    }

    var values = vec2f(1.0, 0.0);
    let start = words[map + 6u + used];
    if used == 0u {
        for (var y = low.y; y <= high.y; y++) {
            for (var x = low.x; x <= high.x; x++) {
                let i = u32(y) * words[map] + u32(x);
                let value = unpack2x16unorm(words[start + i / 2u])[i & 1u];
                values = vec2f(min(values.x, value), max(values.y, value));
            }
        }
    } else {
        let width = (words[map] + (1u << used) - 1u) >> used;
        let first = vec2u(low) >> vec2u(used);
        let last = vec2u(high) >> vec2u(used);
        for (var y = first.y; y <= last.y; y++) {
            for (var x = first.x; x <= last.x; x++) {
                let value = unpack2x16unorm(words[start + y * width + x]);
                values = vec2f(min(values.x, value.x), max(values.y, value.y));
            }
        }
    }

    let ends = values * read_f32(s + 27u) + read_f32(s + 28u);
    var range = vec2f(min(ends.x, ends.y), max(ends.x, ends.y));
    if is_beyond(map, from_uv) || is_beyond(map, to_uv) {
        range = vec2f(min(range.x, 0.0), max(range.y, 0.0));
    }
    let x = range * factors.x;
    let y = range * factors.y;
    return vec2f(min(min(x.x, x.y), min(y.x, y.y)), max(max(x.x, x.y), max(y.x, y.y)));
}

// ---- The coordinates in a shell: the weights of the second and third corner, and the height

fn corner_weights(q: vec3f) -> vec3f {
    return vec3f(1.0 - q.x - q.y, q.x, q.y);
}

// Solves for how much of each column makes up a vector.
fn solve(columns: mat3x3f, v: vec3f) -> vec3f {
    let bc = cross(columns[1], columns[2]);
    let volume = dot(columns[0], bc);
    let ca = cross(columns[2], columns[0]);
    let ab = cross(columns[0], columns[1]);
    return vec3f(dot(bc, v), dot(ca, v), dot(ab, v)) / volume;
}

// The triangle of a shell: a corner with the edges from there, and the direction there with its changes along them.
struct ShellCorners {
    a: vec3f,
    ab: vec3f,
    ac: vec3f,
    d: vec3f,
    along_b: vec3f,
    along_c: vec3f,
}

fn read_shell(s: u32) -> ShellCorners {
    let a = read_vec3(s);
    let d = read_vec3(s + 9u);
    return ShellCorners(
        a,
        read_vec3(s + 3u) - a,
        read_vec3(s + 6u) - a,
        d,
        read_vec3(s + 12u) - d,
        read_vec3(s + 15u) - d,
    );
}

fn to_shell(s: u32, p: vec3f) -> vec3f {
    let shell = read_shell(s);
    let middle = normalize(shell.d + (shell.along_b + shell.along_c) / 3.0);
    var q = solve(mat3x3f(shell.ab, shell.ac, middle), p - shell.a);
    if words[s + 36u] == 1u {
        return q;
    }
    for (var i = 0u; i < 5u; i++) {
        let direction = shell.d + shell.along_b * q.x + shell.along_c * q.y;
        let size = max(length(direction), 1e-3);
        let n = direction / size;
        let missing = p - (shell.a + shell.ab * q.x + shell.ac * q.y + n * q.z);
        // How the direction turns, which always has a length of 1
        let turn_b = (shell.along_b - n * dot(n, shell.along_b)) / size;
        let turn_c = (shell.along_c - n * dot(n, shell.along_c)) / size;
        q += solve(mat3x3f(shell.ab + turn_b * q.z, shell.ac + turn_c * q.z, n), missing);
    }
    return q;
}

struct ShellHit {
    // Negative for none
    t: f32,
    // The edge of a wall, or TOP
    part: u32,
    weights: vec3f,
    // Whether the surface is seen from the inside of the solid
    is_inside: bool,
    // Whether the wall belongs to a solid outside of the shell
    is_turned: bool,
}

const NO_SHELL_HIT: ShellHit = ShellHit(-1.0, TOP, vec3f(0.0), false, false);

// Returns whether there is a wall where a ray crosses an edge.
fn wall_hit(s: u32, edge: u32, q: vec3f, enters: bool) -> ShellHit {
    let wall = words[s + 30u + edge];
    if wall == NONE {
        return NO_SHELL_HIT;
    }
    var weights = max(corner_weights(q), vec3f(0.0));
    weights[edge] = 0.0;
    weights /= weights[(edge + 1u) % 3u] + weights[(edge + 2u) % 3u];

    var ends = vec2f(0.0);
    let count = select(2u, 1u, wall == WALL_TO_ORIGINAL);
    for (var i = 0u; i < count; i++) {
        var shell = s;
        var place = weights;
        if i == 1u {
            shell = words[s + 30u + edge] >> 2u;
            let other = (wall & 3u) - 1u;
            place = vec3f(0.0);
            place[(other + 1u) % 3u] = weights[(edge + 2u) % 3u];
            place[(other + 2u) % 3u] = weights[(edge + 1u) % 3u];
        }
        ends[i] = displacement(shell, place);
    }
    if !(q.z > min(ends.x, ends.y) && q.z < max(ends.x, ends.y)) {
        return NO_SHELL_HIT;
    }
    let is_turned = ends.x < ends.y;
    return ShellHit(0.0, edge, weights, enters == is_turned, is_turned);
}

// Follows a straight stretch between two points in the coordinates of a shell. The `t` of the result goes from
// 0 to 1.
fn cross_shell(s: u32, start: vec3f, end: vec3f) -> ShellHit {
    // Neighbors overlap a little, so that there is nothing to see between them
    let overlap = select(5e-4, 1e-5, words[s + 36u] == 1u);
    let from_weights = corner_weights(start) + overlap;
    let to_weights = corner_weights(end) + overlap;
    var span = Span(0.0, 1.0);
    var edges = vec2u(TOP);
    for (var i = 0u; i < 3u; i++) {
        let a = from_weights[i];
        let b = to_weights[i];
        if a < 0.0 && b < 0.0 {
            return NO_SHELL_HIT;
        }
        let place = a / (a - b);
        if a < 0.0 && place > span.start {
            span.start = place;
            edges.x = i;
        } else if b < 0.0 && place < span.end {
            span.end = place;
            edges.y = i;
        }
    }
    if span.start >= span.end {
        return NO_SHELL_HIT;
    }

    for (var i = 0u; i < 2u; i++) {
        if i == 1u {
            let hit = cross_top(s, start, end, span);
            if hit.t >= 0.0 {
                return hit;
            }
        }
        if edges[i] != TOP {
            let place = select(span.start, span.end, i == 1u);
            var hit = wall_hit(s, edges[i], mix(start, end, place), i == 0u);
            if hit.t >= 0.0 {
                hit.t = place;
                return hit;
            }
        }
    }
    return NO_SHELL_HIT;
}

// Returns how far it is along a ray to the next line between two values of the image, where the slope changes. It is
// smooth between these lines. `place` and `across` are in texels.
fn next_texel_line(map: u32, place: vec2f, across: vec2f) -> f32 {
    var distance = FAR_AWAY;
    for (var axis = 0u; axis < 2u; axis++) {
        if abs(across[axis]) < 1e-12 {
            continue;
        }
        let forward = sign(across[axis]);
        // Lines through the centers of the texels, and those at their edges if the values change there
        for (var i = 0u; i < 2u; i++) {
            let is_used = select(words[map + 2u + axis] == 3u || words[map + 4u] == 1u, words[map + 4u] != 1u, i == 0u);
            if !is_used {
                continue;
            }
            let shift = select(0.0, 0.5, i == 0u);
            // A line that is reached already does not count
            let reached = (place[axis] - shift) * forward + 1e-3;
            distance = min(distance, (floor(reached) + 1.0 - (place[axis] - shift) * forward) / abs(across[axis]));
        }
    }
    return distance;
}

// Returns how far a point on a stretch is above the displaced surface.
fn height_above(s: u32, start: vec3f, across: vec3f, at: f32) -> f32 {
    let p = start + across * at;
    return p.z - displacement(s, corner_weights(p));
}

// Returns where the curve through four evenly spaced values from 0 to 1 is highest and lowest in between, in this
// order. Without such a place, the number is 1.
fn turning_points(v: vec4f) -> vec2f {
    let a = 13.5 * (v.w - v.x + 3.0 * (v.y - v.z));
    let b = 4.5 * (2.0 * v.x - 5.0 * v.y + 4.0 * v.z - v.w);
    let c = 0.5 * (-11.0 * v.x + 18.0 * v.y - 9.0 * v.z + 2.0 * v.w);
    let d = b * b - a * c;
    if d <= 0.0 {
        return vec2f(1.0);
    }
    let q = -(b + select(-1.0, 1.0, b >= 0.0) * sqrt(d));
    var places = vec2f(1.0);
    if abs(a) > 1e-20 {
        places.x = q / a;
    }
    if abs(q) > 1e-20 {
        places.y = c / q;
    }
    places = select(vec2f(1.0), places, (places > vec2f(0.0)) & (places < vec2f(1.0)));
    return vec2f(min(places.x, places.y), max(places.x, places.y));
}

fn shell_top(q: vec3f, t: f32, from_above: bool) -> ShellHit {
    let weights = max(corner_weights(q), vec3f(0.0));
    return ShellHit(t, TOP, weights / (weights.x + weights.y + weights.z), !from_above, false);
}

// Finds the displaced surface on a stretch between two points.
fn cross_top(s: u32, start: vec3f, end: vec3f, inside: Span) -> ShellHit {
    let across = end - start;
    // Only where the surface can be
    let limits = vec2f(read_f32(s + 33u), read_f32(s + 34u));
    let size = length(read_vec3(s + 3u) - read_vec3(s));
    let margin = (limits.y - limits.x) * 1e-3 + size * 1e-4;
    let speed = select(across.z, 1e-20, abs(across.z) < 1e-20);
    let a = (limits.x - margin - start.z) / speed;
    let b = (limits.y + margin - start.z) / speed;
    var place = max(inside.start, min(a, b));
    let first = place;
    let last = min(inside.end, max(a, b));
    if place >= last {
        return NO_SHELL_HIT;
    }

    let map = words[s + 29u];
    let first_uv = shell_uv(s, corner_weights(start));
    let uv_across = shell_uv(s, corner_weights(end)) - first_uv;
    let factors = read_vec3(s + 24u);
    let size_in_texels = image_size(map);
    let first_texel = vec2f(first_uv.x, 1.0 - first_uv.y) * size_in_texels;
    let texels_across = vec2f(uv_across.x, -uv_across.y) * size_in_texels;
    let texels = abs(texels_across);
    // How many texels the whole stretch has
    let length = max(max(texels.x, texels.y), 1e-6);
    let last_level = words[map + 5u] - 1u;
    var level = min(u32(ceil(log2(max(length * (last - place), 1.0)))), last_level);
    // The side of the surface where the last step ended: 1 above, -1 below, 0 not known
    var side = 0;
    for (var i = 0u; i < MAX_SHELL_STEPS; i++) {
        let finest = i / STEPS_PER_LEVEL;
        level = max(level, finest);
        var step = exp2(f32(level)) / length;
        if level == 0u {
            step = min(step, next_texel_line(map, first_texel + texels_across * place, texels_across));
        }
        let next = min(place + step, last);
        let p = start + across * place;
        let q = start + across * next;
        let range = displacement_range(
            s,
            first_uv + uv_across * place,
            first_uv + uv_across * next,
            vec2f(dot(factors, corner_weights(p)), dot(factors, corner_weights(q))),
            level,
        );
        let is_free = min(p.z, q.z) > range.y || max(p.z, q.z) < range.x;
        if !is_free && level > finest {
            level -= 1u;
            continue;
        }
        if is_free {
            side = select(-1, 1, max(p.z, q.z) >= range.x);
        } else {
            // Values can jump at the lines, so this stays away from them. At the ends, the neighbors continue
            let inset = min(1e-3 / length, 0.1 * (next - place));
            let begin = place + select(inset, 0.0, place == first);
            let size = next - select(inset, 0.0, next >= last) - begin;
            // The image is read in as few places of the code as possible, which browsers prepare much faster
            var values: vec4f;
            for (var j = 0u; j < 4u; j++) {
                values[j] = height_above(s, start, across, begin + size * f32(j) / 3.0);
            }
            let is_above = values.x > 0.0;
            var found = -1.0;
            if side != 0 && (side > 0) != is_above {
                return shell_top(start + across * place, place, side > 0);
            }
            let turns = turning_points(values);
            let ends = vec3f(turns, 1.0);
            var low = 0.0;
            for (var j = 0u; j < 3u && found < 0.0; j++) {
                // First the end itself, then ever closer to the surface if it is on the other side
                var high = ends[j];
                var at = high;
                for (var k = 0u; k <= REFINEMENTS; k++) {
                    if (height_above(s, start, across, begin + size * at) > 0.0) != is_above {
                        high = at;
                        found = begin + size * high;
                    } else {
                        low = at;
                        if k == 0u {
                            break;
                        }
                    }
                    at = 0.5 * (low + high);
                }
            }
            if found >= 0.0 {
                return shell_top(start + across * found, found, is_above);
            }
            side = select(-1, 1, is_above);
        }
        if next >= last {
            break;
        }
        place = next;
        if is_free {
            level = min(level + 1u, last_level);
        }
    }
    return NO_SHELL_HIT;
}

// Returns whether a hit is where the ray is. Where the directions differ a lot, `to_shell` cannot always find
// the coordinates of points outside of the shell.
fn is_on_ray(s: u32, ray: LocalRay, hit: ShellHit, height: f32) -> bool {
    if words[s + 36u] == 1u {
        return true;
    }
    let base = mat3x3f(read_vec3(s), read_vec3(s + 3u), read_vec3(s + 6u));
    let directions = mat3x3f(read_vec3(s + 9u), read_vec3(s + 12u), read_vec3(s + 15u));
    let p = base * hit.weights + normalize(directions * hit.weights) * height;
    let size = length(base[1] - base[0]) + abs(height);
    return distance(p, ray.origin + ray.direction * hit.t) < 0.03 * size;
}

// Returns the first point of a ray on the surface or the walls of a shell.
fn trace_shell(s: u32, ray: LocalRay, kept: Span) -> ShellHit {
    let axes = shell_axes(s);
    let box = shell_box(s, axes);
    let turned = LocalRay((ray.origin - read_vec3(s)) * axes, ray.direction * axes, 0.0);
    let inside = box_span(turned, box.low, box.high);
    let start = max(inside.start, kept.start - ray.shift);
    let end = min(inside.end, kept.end - ray.shift);
    if start >= end {
        return NO_SHELL_HIT;
    }
    let count = select(BENT_PARTS, 1u, words[s + 36u] == 1u);
    let part = (end - start) / f32(count);
    var q = vec3f(0.0);
    for (var i = 0u; i <= count; i++) {
        let next = to_shell(s, ray.origin + ray.direction * (start + part * f32(i)));
        if i > 0u {
            var hit = cross_shell(s, q, next);
            if hit.t >= 0.0 {
                let height = mix(q.z, next.z, hit.t);
                hit.t = start + part * (f32(i - 1u) + hit.t);
                if is_on_ray(s, ray, hit, height) {
                    hit.t += ray.shift;
                    return hit;
                }
            }
        }
        q = next;
    }
    return NO_SHELL_HIT;
}

// Returns the normal out of the solid.
fn shell_hit_normal(s: u32, hit: ShellHit) -> vec3f {
    let shell = read_shell(s);
    let direction = shell.d + shell.along_b * hit.weights.y + shell.along_c * hit.weights.z;
    if hit.part != TOP {
        let from_corner = (hit.part + 1u) % 3u;
        let to_corner = (hit.part + 2u) % 3u;
        let along = read_vec3(s + to_corner * 3u) - read_vec3(s + from_corner * 3u);
        return cross(along, direction) * select(1.0, -1.0, hit.is_turned);
    }

    let size = max(length(direction), 1e-3);
    let n = direction / size;
    let map = words[s + 29u];
    let uv = shell_uv(s, hit.weights);
    // Only across a small part of a texel, as the slope changes at each of them
    let reach = 0.02 / image_size(map);
    var values = array<f32, 5>();
    for (var i = 0u; i < 5u; i++) {
        let offset = array<vec2f, 5>(
            vec2f(0.0), vec2f(-1.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, -1.0), vec2f(0.0, 1.0),
        )[i];
        values[i] = image_displacement(s, uv + offset * reach);
    }
    let slope = vec2f(values[2] - values[1], values[4] - values[3]) / (2.0 * reach);
    let first_uv = shell_uv(s, vec3f(1.0, 0.0, 0.0));
    let uv_b = shell_uv(s, vec3f(0.0, 1.0, 0.0)) - first_uv;
    let uv_c = shell_uv(s, vec3f(0.0, 0.0, 1.0)) - first_uv;
    let factors = read_vec3(s + 24u);
    let factor = dot(factors, hit.weights);
    let height = factor * values[0];
    let rise_b = (factors.y - factors.x) * values[0] + factor * dot(slope, uv_b);
    let rise_c = (factors.z - factors.x) * values[0] + factor * dot(slope, uv_c);
    let turn_b = (shell.along_b - n * dot(n, shell.along_b)) / size;
    let turn_c = (shell.along_c - n * dot(n, shell.along_c)) / size;
    return cross(shell.ab + turn_b * height + n * rise_b, shell.ac + turn_c * height + n * rise_c);
}

@fragment
fn fragment_shell(in: BoxOut) -> RayOut {
    let o = in.object;
    let s = in.item;
    let world = world_ray(in.position);
    let hit = trace_shell(s, to_local(world, o), kept_span(world));
    if hit.t < 0.0 {
        discard;
    }
    let node = object_node(o);
    let view = normalize(world.direction);
    var normal = usable_normal(transform_normal(o, shell_hit_normal(s, hit)), view);
    normal = normalize(normal) * select(1.0, -1.0, hit.is_inside);
    // The slope is taken from around the point, which can be on the other side of a sharp edge
    let away = dot(normal, view);
    if away > 0.0 {
        normal -= view * away;
    }

    let m = o + OUTWARD;
    let a = read_vec3(s);
    let area = 0.5 * length(cross(
        transform_vector(m, read_vec3(s + 3u) - a),
        transform_vector(m, read_vec3(s + 6u) - a),
    ));
    let pixel = sample_size(world.origin + world.direction * hit.t);
    let paint = words[object_displaced(o)];
    let point = PaintPoint(paint, words[s + 35u], hit.weights, area / (pixel * pixel));
    var color = object_color(o, paint_color(point));
    if hit.is_inside {
        // The same as for other triangles of meshes
        let is_open = (nodes[node] & OPEN) != 0u || globals.settings.open_section != 0u;
        if !is_open && surface_opacity(node, color.a) < OPAQUE_FROM {
            discard;
        }
        color = inside_color(o, color);
    }
    var out = draw_ray_point(node, color, usable_normal(normal, view), view, hit.t);
    if hit.is_inside || hit.part != TOP {
        // Walls can be exactly on another triangle, and the one that is seen from the front counts then
        let size = length(transform_vector(m, read_vec3(s + 3u) - a));
        out.depth = depth_value(hit.t + select(-1e-4, 1e-4, hit.is_inside) * size);
    }
    return out;
}
