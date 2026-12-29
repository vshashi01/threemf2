//! Displacement meshes, drawn without their displacement: the image that displaces a triangle is
//! drawn on it instead, as displacements are mostly too small to see in a thumbnail.

use threemf2::model::domain::displacement::{DisplacementMesh, Triangle};
use threemf2::model::domain::mesh::{self, Mesh};
use threemf2::model::domain::types::OptionalResourceId;

use crate::materials::Palette;

/// Returns the undisplaced mesh. Displaced triangles have the displacement group as their
/// properties, or keep their own if the palette does not have it, for example without its image.
pub fn undisplaced(displacement: &DisplacementMesh, palette: Option<&Palette>) -> Mesh {
    let default_group = displacement.triangles.did;
    let triangle = |t: &Triangle| {
        let displaced_by =
            t.d1.get()
                .and_then(|_| t.did.get().or(default_group.get()))
                .filter(|id| palette.is_some_and(|palette| palette.contains(*id)));
        let (pid, [p1, p2, p3]) = match displaced_by {
            Some(id) => (OptionalResourceId::new(id), [t.d1, t.d2, t.d3]),
            None => (t.pid, [t.p1, t.p2, t.p3]),
        };
        mesh::Triangle {
            v1: t.v1,
            v2: t.v2,
            v3: t.v3,
            p1,
            p2,
            p3,
            pid,
        }
    };

    Mesh {
        vertices: mesh::Vertices {
            vertex: displacement
                .vertices
                .vertex
                .iter()
                .map(|v| mesh::Vertex {
                    x: v.x,
                    y: v.y,
                    z: v.z,
                })
                .collect(),
            any_extensions: Default::default(),
            vertex_any_extensions: Default::default(),
        },
        triangles: mesh::Triangles {
            triangle: displacement
                .triangles
                .triangle
                .iter()
                .map(triangle)
                .collect(),
            any_extensions: Default::default(),
            triangle_any_extensions: Default::default(),
        },
        trianglesets: None,
        beamlattice: displacement.beamlattice.clone(),
        any_extensions: Default::default(),
    }
}
