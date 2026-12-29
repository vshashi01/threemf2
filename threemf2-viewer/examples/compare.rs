//! Draws 3MF files with the viewer and as thumbnails, next to each other, and prints how much they
//! differ.
//!
//! Run with: cargo run --release -p threemf2-viewer --example compare -- <output folder> <files...>

use std::error::Error;
use std::fs::File;
use std::path::Path;
use std::time::Instant;

use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::{Scene, ThumbnailConfig, ThumbnailGenerator};
use threemf2_viewer::{Camera, Renderer, SceneData, Settings, request_device};

const SIZE: u32 = 512;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let folder = arguments.next().ok_or("the output folder is missing")?;
    let mut renderer = pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await?;
        println!("{:?}", adapter.get_info());
        let (device, queue) = request_device(&adapter).await?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        Ok::<_, Box<dyn Error>>(Renderer::new(device, queue, format))
    })?;

    for file in arguments {
        let name = Path::new(&file).file_stem().unwrap_or_default();
        let name = name.to_string_lossy();
        if let Err(error) = compare(&mut renderer, &file, &format!("{folder}/{name}.png")) {
            println!("{name}: {error}");
        }
    }
    Ok(())
}

fn compare(renderer: &mut Renderer, file: &str, output: &str) -> Result<(), Box<dyn Error>> {
    let package = ThreemfPackage::from_reader(File::open(file)?, true)?;
    let scene = Scene::from_package(&package)?;

    let start = Instant::now();
    let config = ThumbnailConfig::new().with_dimensions(SIZE, SIZE);
    let thumbnail = ThumbnailGenerator::new(config).render(&scene)?;
    let thumbnail_time = start.elapsed();
    let thumbnail = image::load_from_memory(&thumbnail.data)?.to_rgba8();

    let start = Instant::now();
    let data = SceneData::new(&scene, &[])?;
    pollster::block_on(renderer.set_scene(&data))?;
    let prepare_time = start.elapsed();
    let mut camera = Camera::new(&data);
    camera.fit(1.0);
    // Thumbnails sample the corner of each pixel, the viewer its center
    camera.pan(0.5 / SIZE as f32, -0.5 / SIZE as f32);
    let settings = Settings::default();
    renderer.render_to_pixels([SIZE; 2], &camera, &settings)?;
    // The GPU needs a while to reach its full speed
    let warm_up = Instant::now();
    while warm_up.elapsed().as_millis() < 300 {
        renderer.render_to_pixels([SIZE; 2], &camera, &settings)?;
    }
    let start = Instant::now();
    let pixels = renderer.render_to_pixels([SIZE; 2], &camera, &settings)?;
    let time = start.elapsed();

    let different = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(thumbnail.as_raw().as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24))
        .count();
    println!(
        "{:5.2} % differ, thumbnail {thumbnail_time:7.1?}, viewer {time:7.1?} + {prepare_time:.1?}, \
         {:.1} MB: {output}",
        100.0 * different as f64 / f64::from(SIZE * SIZE),
        data.size_in_bytes() as f64 / 1e6,
    );

    let mut both = image::RgbaImage::new(2 * SIZE, SIZE);
    let viewer = image::RgbaImage::from_raw(SIZE, SIZE, pixels).ok_or("wrong size")?;
    image::imageops::replace(&mut both, &viewer, 0, 0);
    image::imageops::replace(&mut both, &thumbnail, i64::from(SIZE), 0);
    both.save(output)?;
    Ok(())
}
