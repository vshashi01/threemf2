//! Example: Implicit Surface
//!
//! This example draws a gyroid, a surface given by a formula, and a ball that passes through it.
//!
//! Run with: cargo run --release -p threemf2-thumbnail --example implicit_surface

use threemf2::model::domain::transform::Transform;
use threemf2_thumbnail::{Bounds, Rgba, Scene, ThumbnailConfig, ThumbnailGenerator, from_fn};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A gyroid with thin walls, cut to a cube of 50 mm. The function is negative inside the walls.
    let scale = std::f32::consts::TAU / 12.5;
    let gyroid = from_fn(Bounds::new([0.0; 3], [50.0; 3]), move |[x, y, z]| {
        let (x, y, z) = (x * scale, y * scale, z * scale);
        (x.sin() * y.cos() + y.sin() * z.cos() + z.sin() * x.cos()).abs() - 0.3
    });

    // A ball with a radius of 20 mm. Its function is a true distance, which makes it faster to draw
    let ball = from_fn(Bounds::new([-20.0; 3], [20.0; 3]), |[x, y, z]| {
        (x * x + y * y + z * z).sqrt() - 20.0
    })
    .with_max_slope(1.0);
    let on_corner = Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 50.0, 0.0, 50.0]);

    let scene = Scene::new()
        .with_implicit(gyroid, None)
        .with_colored_implicit(ball, Some(&on_corner), Rgba([255, 165, 0, 255]));

    let config = ThumbnailConfig::new()
        .with_dimensions(512, 512)
        .with_background_color(240, 240, 240, 255)
        .with_camera_angles(-135.0, 30.0);
    let thumbnail = ThumbnailGenerator::new(config).render(&scene)?;

    std::fs::write("implicit_surface_output.png", &thumbnail.data)?;
    println!("Saved to: implicit_surface_output.png");

    Ok(())
}
