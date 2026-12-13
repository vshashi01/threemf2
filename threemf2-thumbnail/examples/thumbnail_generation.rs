//! Example: Thumbnail Generation
//!
//! This example demonstrates how to generate a thumbnail from a 3MF model
//! and save it to a file.
//!
//! Run with: cargo run --example thumbnail_generation --features thumbnail-generation

use threemf2::model::domain::{
    model::{Model, ThreemfExtensions},
    object::ObjectKind,
};
use threemf2_thumbnail::{ThumbnailConfig, ThumbnailGenerator};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Create a simple cube model for demonstration
    let model = create_cube_model();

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
fn create_cube_model() -> Model {
    use threemf2::model::domain::build::{Build, Item};
    use threemf2::model::domain::mesh::{Mesh, Triangle, Triangles, Vertex, Vertices};
    use threemf2::model::domain::object::Object;
    use threemf2::model::domain::resources::Resources;
    use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex};

    // Define vertices for a cube
    let vertices = Vertices {
        vertex: vec![
            Vertex::new(-1.0, -1.0, -1.0), // 0
            Vertex::new(1.0, -1.0, -1.0),  // 1
            Vertex::new(1.0, 1.0, -1.0),   // 2
            Vertex::new(-1.0, 1.0, -1.0),  // 3
            Vertex::new(-1.0, -1.0, 1.0),  // 4
            Vertex::new(1.0, -1.0, 1.0),   // 5
            Vertex::new(1.0, 1.0, 1.0),    // 6
            Vertex::new(-1.0, 1.0, 1.0),   // 7
        ],
        any_extensions: Default::default(),
        vertex_any_extensions: Default::default(),
    };

    // Define triangles for the cube (6 faces * 2 triangles each = 12 triangles)
    let triangles = Triangles {
        triangle: vec![
            // Front face
            Triangle {
                v1: 0,
                v2: 1,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 0,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            // Back face
            Triangle {
                v1: 5,
                v2: 4,
                v3: 7,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 5,
                v2: 7,
                v3: 6,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            // Top face
            Triangle {
                v1: 3,
                v2: 2,
                v3: 6,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 3,
                v2: 6,
                v3: 7,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            // Bottom face
            Triangle {
                v1: 4,
                v2: 5,
                v3: 1,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 4,
                v2: 1,
                v3: 0,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            // Left face
            Triangle {
                v1: 4,
                v2: 0,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 4,
                v2: 3,
                v3: 7,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            // Right face
            Triangle {
                v1: 1,
                v2: 5,
                v3: 6,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
            Triangle {
                v1: 1,
                v2: 6,
                v3: 2,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            },
        ],
        any_extensions: Default::default(),
        triangle_any_extensions: Default::default(),
    };

    let mesh = Mesh {
        vertices,
        triangles,
        trianglesets: None,
        beamlattice: None,
        any_extensions: Default::default(),
    };

    let object = Object {
        id: 1,
        kind: Some(ObjectKind::Mesh(mesh)),
        name: Some("Cube".into()),
        pid: OptionalResourceId::none(),
        pindex: OptionalResourceIndex::none(),
        thumbnail: None,
        partnumber: None,
        uuid: None,
        objecttype: None,
        meshresolution: None,
        slicestackid: OptionalResourceId::none(),
        slicepath: None,
        any_extensions: Default::default(),
        metadatagroup: Default::default(),
    };

    let resources = Resources {
        object: vec![object],
        basematerials: vec![],
        slicestack: vec![],
        colorgroup: vec![],
        compositematerials: vec![],
        texture2dgroup: vec![],
        multiproperties: vec![],
        texture2d: vec![],
        disp2dgroup: vec![],
        toolpathresource: Default::default(),
        normvectorgroup: vec![],
        displacement2d: vec![],
        any_extensions: Default::default(),
    };

    let build = Build {
        uuid: None,
        toolpathid: Default::default(),
        item: vec![Item {
            objectid: 1,
            transform: None,
            partnumber: None,
            uuid: None,
            path: None,
            ..Default::default()
        }],
        any_extensions: Default::default(),
    };

    Model {
        lang: None,
        unit: None,
        metadata: vec![],
        resources,
        build,
        recommendedextensions: ThreemfExtensions::default(),
        requiredextensions: ThreemfExtensions::default(),
        any_extensions: Default::default(),
    }
}
