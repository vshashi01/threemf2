//! Example: Thumbnail Generation
//!
//! This example demonstrates how to generate a thumbnail from a 3MF model
//! and save it to a file.
//!
//! Run with: cargo run -p threemf2-thumbnail --example thumbnail_generation

use threemf2::model::builder::ModelBuilder;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::model::Unit;
use threemf2_thumbnail::{ThumbnailConfig, ThumbnailGenerator};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Create a simple cube model for demonstration
    let model = create_cube_model()?;

    // Configure the thumbnail generator
    let config = ThumbnailConfig::new()
        .with_dimensions(256, 256) // 256x256 pixels
        .with_padding(0.1) // 10% padding around the model
        .with_background_color(240, 240, 240, 255) // Light gray background
        .with_mesh_color(100, 149, 237, 255) // Cornflower blue mesh
        .with_camera_angles(45.0, 30.0); // Camera angles in degrees

    // Create the generator and generate the thumbnail
    let generator = ThumbnailGenerator::new(config);
    let thumbnail = generator.generate(&model)?;

    // Save the thumbnail to a file
    std::fs::write("thumbnail_output.png", &thumbnail.data)?;

    println!("Thumbnail generated successfully!");
    println!("Saved to: thumbnail_output.png");
    println!("Format: {:?}", thumbnail.format);
    println!("Size: {} bytes", thumbnail.data.len());

    Ok(())
}

/// Creates a simple cube model for demonstration
fn create_cube_model() -> Result<Model, Box<dyn std::error::Error>> {
    let mut model = ModelBuilder::new(Unit::Millimeter, true);

    let cube = model.add_mesh_object(|object| {
        object.name("Cube");
        object
            .add_vertices(&[
                [-1.0, -1.0, -1.0], // 0
                [1.0, -1.0, -1.0],  // 1
                [1.0, 1.0, -1.0],   // 2
                [-1.0, 1.0, -1.0],  // 3
                [-1.0, -1.0, 1.0],  // 4
                [1.0, -1.0, 1.0],   // 5
                [1.0, 1.0, 1.0],    // 6
                [-1.0, 1.0, 1.0],   // 7
            ])
            // Two triangles for each of the six faces
            .add_triangles(&[
                // Bottom face
                [0, 2, 1],
                [0, 3, 2],
                // Top face
                [4, 5, 6],
                [4, 6, 7],
                // Front face
                [0, 1, 5],
                [0, 5, 4],
                // Back face
                [3, 7, 6],
                [3, 6, 2],
                // Left face
                [0, 4, 7],
                [0, 7, 3],
                // Right face
                [1, 2, 6],
                [1, 6, 5],
            ]);
        Ok(())
    })?;

    model.add_build(None)?;
    model.add_build_item(cube)?;
    Ok(model.build()?)
}
