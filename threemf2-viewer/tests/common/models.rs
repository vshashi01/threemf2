//! Parts of models for tests.

use threemf2::model::builder::{MeshObjectBuilder, ObjectId};
use threemf2::model::domain::beamlattice::ClippingMode;

/// Adds a lattice of a single beam along X, which is clipped by a mesh.
pub fn add_clipped_beam(object: &mut MeshObjectBuilder, mesh: ObjectId) {
    object
        .add_vertices(&[[0.0; 3], [20.0, 0.0, 0.0]])
        .add_beam_lattice(|lattice| {
            lattice
                .radius(1.0)
                .add_beams(&[(0, 1)])
                .clippingmode(ClippingMode::Inside)
                .clippingmesh(mesh);
        });
}
