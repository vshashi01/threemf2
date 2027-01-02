// Implicit surfaces, found by stepping along the ray. See `march.rs` of the thumbnails.
//
// This comes after the code of the surface, and after three functions made by `renderer/pipelines.rs`:
// `value_at`, `gradient_at` and `color_at`.

// Most steps along a ray for surfaces with a known slope. They only take many where the ray follows
// the surface closely.
const MAX_MARCH_STEPS: u32 = 10000u;

// Shortest step along the ray, as a fraction of the longest side of the box.
const MIN_STEP: f32 = 1e-5;

// How exactly the surface is located, as a fraction of the longest side of the box.
const TOLERANCE: f32 = 5e-7;

fn estimate_gradient(p: vec3f, size: f32) -> vec3f {
    // Far from the origin, single precision needs a wider distance between the samples
    let far = max(abs(p.x), max(abs(p.y), abs(p.z)));
    let distance = max(size * 2.5e-4, far * 1e-5);
    let x = vec3f(distance, 0.0, 0.0);
    let y = vec3f(0.0, distance, 0.0);
    let z = vec3f(0.0, 0.0, distance);
    return vec3f(
        value_at(p + x) - value_at(p - x),
        value_at(p + y) - value_at(p - y),
        value_at(p + z) - value_at(p - z),
    ) / distance;
}

@fragment
fn fragment_implicit(in: BoxOut) -> RayOut {
    let o = in.object;
    let world = world_ray(in.position);
    let ray = to_local(world, o);
    let center = read_vec3(o + 42u);
    let fixed_step = read_f32(o + 45u);
    let step_per_value = read_f32(o + 46u);
    let size = read_f32(o + 47u);
    let view = normalize(world.direction);

    let low = object_min(o);
    let high = object_max(o);
    let span = box_span(ray, low, high);
    let kept = kept_span(world);
    let start = max(span.start, kept.start - ray.shift);
    let end = min(span.end, kept.end - ray.shift);
    if start >= end {
        discard;
    }

    let origin = ray.origin + center;
    let speed = length(ray.direction);
    var t = start;
    var value = value_at(origin + ray.direction * t);
    var normal = vec3f(0.0);
    let is_section = value < 0.0 && start > span.start && kept.start > near_plane();
    let leaves = is_section && is_left_open(kept);
    // The box can cut through the solid
    var is_side = value < 0.0 && start == span.start;
    if value >= 0.0 || leaves {
        // From the inside, everything is the other way around
        let outside = select(1.0, -1.0, leaves);
        value *= outside;
        var found = false;
        var steps = 0u;
        while t < end && steps < MAX_MARCH_STEPS {
            steps++;
            var step = fixed_step;
            if step_per_value > 0.0 {
                step = max(value * step_per_value, size * MIN_STEP);
            }
            let next = min(t + step / speed, end);
            let next_value = outside * value_at(origin + ray.direction * next);
            if next_value < 0.0 {
                var near = t;
                t = next;
                while (t - near) * speed > size * TOLERANCE {
                    let middle = 0.5 * (near + t);
                    if middle <= near || middle >= t {
                        break;
                    }
                    if outside * value_at(origin + ray.direction * middle) < 0.0 {
                        t = middle;
                    } else {
                        near = middle;
                    }
                }
                found = true;
                break;
            }
            t = next;
            value = next_value;
        }
        is_side = !found && leaves && t >= end && end == span.end;
        if !found && !is_side {
            discard;
        }
        normal = outside * gradient_at(origin + ray.direction * t, size);
    }
    if is_side {
        let p = ray.origin + ray.direction * t;
        let to_side = min(abs(p - low), abs(p - high));
        let nearest = min(to_side.x, min(to_side.y, to_side.z));
        let axis = select(vec3f(0.0), vec3f(1.0), to_side == vec3f(nearest));
        normal = -axis * sign(ray.direction);
    }

    var color = object_color(o, color_at(origin + ray.direction * t));
    normal = usable_normal(transform_normal(o, normal), view);
    if leaves {
        color = inside_color(o, color);
    } else if is_section {
        normal = globals.settings.section.xyz;
    }
    return draw_ray_point(object_node(o), color, normal, view, t + ray.shift);
}
