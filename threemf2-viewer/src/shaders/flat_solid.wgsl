// Takes the place of `displaced_solid.wgsl` for boolean shapes without displaced triangles.

const SHELL: u32 = 0x80000000u;

fn cross_shells(part: u32, ray: LocalRay, after: Crossing, to_t: f32) -> i32 {
    return 0;
}

struct ShellSurface {
    normal: vec3f,
    point: PaintPoint,
}

fn shell_surface(o: u32, part: u32, item: u32, p: vec3f, pixel: f32) -> ShellSurface {
    return ShellSurface(vec3f(0.0), solid_paint(0u));
}
