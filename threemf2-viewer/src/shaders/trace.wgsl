// Rays through the triangles of a mesh, see `triangles.rs` of the thumbnails.

const NODE_SIZE: u32 = 8u;
const STACK_SIZE: u32 = 32u;

// Most places where a ray goes through a mesh that are looked at together. The nearest ones are kept, and
// callers continue behind them. The GPU sets up this memory for every pixel, so more of it is slower.
const MAX_CROSSINGS: u32 = 8u;

// Limits the time for damaged meshes.
const MAX_CROSSING_ROUNDS: u32 = 32u;

struct Crossing {
    t: f32,
    // How the winding number changes: 1 where the ray goes in, -1 where it comes out
    winding: i32,
    triangle: u32,
}

var<private> crossings: array<Crossing, MAX_CROSSINGS>;
var<private> crossing_count: u32;
// Whether there are more crossings behind those
var<private> has_more_crossings: bool;

// Returns true if a crossing comes first. At the same depth, going in comes first, so that touching shells
// join. The triangle decides the rest, so that no two crossings are equal.
fn crosses_before(a: Crossing, b: Crossing) -> bool {
    if a.t != b.t {
        return a.t < b.t;
    }
    if a.winding != b.winding {
        return a.winding > b.winding;
    }
    return a.triangle < b.triangle;
}

// Collects all crossings between two depths, see `cross_mesh_after`.
fn cross_mesh(ray: LocalRay, triangles: u32, nodes: u32, from_t: f32, to_t: f32) -> i32 {
    // Comes after every crossing at its depth
    return cross_mesh_after(ray, triangles, nodes, Crossing(from_t, -2, 0u), to_t);
}

// Continues behind the last of the `crossings`, if there are more. Returns false if not.
fn next_crossings(ray: LocalRay, triangles: u32, nodes: u32, to_t: f32) -> bool {
    if !has_more_crossings {
        return false;
    }
    cross_mesh_after(ray, triangles, nodes, crossings[MAX_CROSSINGS - 1u], to_t);
    return true;
}

fn is_before(a: vec2f, b: vec2f) -> bool {
    return a.x < b.x || (a.x == b.x && a.y < b.y);
}

// Returns twice the area of the triangle between the origin and an edge. Swapping the ends always gives
// exactly the opposite number, however the GPU rounds.
fn edge_weight(p: vec2f, q: vec2f) -> f32 {
    if is_before(q, p) {
        return -(q.x * p.y - q.y * p.x);
    }
    return p.x * q.y - p.y * q.x;
}

// Returns on which side of the edge the origin is: 1 for the left, -1 for the right. An origin on the line
// counts as moved by a tiny distance along x and a much tinier one along y, the same for every edge.
fn edge_side(weight: f32, p: vec2f, q: vec2f) -> i32 {
    if weight != 0.0 {
        return select(-1, 1, weight > 0.0);
    }
    if p.y != q.y {
        return select(-1, 1, p.y > q.y);
    }
    return i32(sign(q.x - p.x));
}

// Collects the crossings with a mesh behind another one and before a depth into `crossings`, from front to
// back.
//
// Returns the winding number at the start: every way out that has no way in ahead of a point means that
// the point is inside.
fn cross_mesh_after(ray: LocalRay, triangles: u32, nodes: u32, after: Crossing, to_t: f32) -> i32 {
    crossing_count = 0u;
    has_more_crossings = false;
    var winding = 0;

    // Shear space so that the ray becomes the z axis, with the depth as z
    let size = abs(ray.direction);
    var z = 2u;
    if size.x >= size.y && size.x >= size.z {
        z = 0u;
    } else if size.y >= size.z {
        z = 1u;
    }
    let x = (z + 1u) % 3u;
    let y = (z + 2u) % 3u;
    let forward = select(-1, 1, ray.direction[z] > 0.0);
    let to_depth = 1.0 / ray.direction[z];
    let shear = vec2f(ray.direction[x], ray.direction[y]) * to_depth;

    let inverse = 1.0 / select(ray.direction, vec3f(1e-20), size < vec3f(1e-20));
    var stack: array<u32, STACK_SIZE>;
    var length = 1u;
    stack[0] = 0u;
    while length > 0u {
        length--;
        let node = nodes + stack[length] * NODE_SIZE;
        let a = (read_vec3(node) - ray.origin) * inverse;
        let b = (read_vec3(node + 4u) - ray.origin) * inverse;
        let low = min(a, b);
        let high = max(a, b);
        let start = max(low.x, max(low.y, low.z));
        let end = min(high.x, min(high.y, high.z));
        // The margin covers the rounding for flat boxes
        let margin = 1e-6 * (abs(start) + abs(end));
        if start > end + margin || end + margin + ray.shift < after.t {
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
            let corners = triangles + i * 9u;
            let pa = read_vec3(corners) - ray.origin;
            let pb = read_vec3(corners + 3u) - ray.origin;
            let pc = read_vec3(corners + 6u) - ray.origin;
            let qa = vec2f(pa[x], pa[y]) - shear * pa[z];
            let qb = vec2f(pb[x], pb[y]) - shear * pb[z];
            let qc = vec2f(pc[x], pc[y]) - shear * pc[z];
            let weights = vec3f(edge_weight(qb, qc), edge_weight(qc, qa), edge_weight(qa, qb));
            let side = edge_side(weights.x, qb, qc);
            if side == 0 || edge_side(weights.y, qc, qa) != side || edge_side(weights.z, qa, qb) != side {
                continue;
            }

            let area = weights.x + weights.y + weights.z;
            var depth = pa[z];
            if area != 0.0 {
                depth = dot(weights, vec3f(pa[z], pb[z], pc[z])) / area;
            }
            let t = depth * to_depth + ray.shift;
            let crossing = Crossing(t, -side * forward, i);
            if !crosses_before(after, crossing) {
                continue;
            }
            winding -= crossing.winding;
            if t < to_t {
                add_crossing(crossing);
            }
        }
    }
    return winding;
}

fn add_crossing(crossing: Crossing) {
    var i = crossing_count;
    if i == MAX_CROSSINGS {
        has_more_crossings = true;
        i--;
        if crosses_before(crossings[i], crossing) {
            return;
        }
    } else {
        crossing_count++;
    }
    while i > 0u && crosses_before(crossing, crossings[i - 1u]) {
        crossings[i] = crossings[i - 1u];
        i--;
    }
    crossings[i] = crossing;
}

// Returns the outward normal of a triangle, not normalized.
fn triangle_normal(triangles: u32, triangle: u32) -> vec3f {
    let corners = triangles + triangle * 9u;
    let a = read_vec3(corners);
    return cross(read_vec3(corners + 3u) - a, read_vec3(corners + 6u) - a);
}

// Returns the color of a triangle at a point on it.
fn triangle_color(triangles: u32, paint: u32, triangle: u32, p: vec3f, pixel_area: f32) -> vec4f {
    let corners = triangles + triangle * 9u;
    let a = read_vec3(corners) - p;
    let b = read_vec3(corners + 3u) - p;
    let c = read_vec3(corners + 6u) - p;
    let normal = triangle_normal(triangles, triangle);
    // Rounding can put the point slightly outside
    let weights = max(
        vec3f(dot(cross(b, c), normal), dot(cross(c, a), normal), dot(cross(a, b), normal)),
        vec3f(0.0),
    );
    let sum = weights.x + weights.y + weights.z;
    if sum <= 0.0 {
        return paint_color(paint, triangle, vec3f(1.0, 0.0, 0.0), pixel_area);
    }
    return paint_color(paint, triangle, weights / sum, pixel_area);
}
