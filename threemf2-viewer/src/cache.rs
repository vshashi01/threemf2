//! What was found out about meshes, kept for the next time that a scene is prepared.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use threemf2::model::domain::mesh::{Mesh, Vertex};
use threemf2_thumbnail::parts::TriangleTree;

use crate::open_edges::open_edges;

/// Most triangles that are kept of meshes that are not shown anymore, which is about 150 MB.
const MAX_UNUSED: usize = 2_000_000;

/// Keeps what takes most of the time to prepare, so that only changed meshes need it again.
///
/// Meshes are recognized by their content, so this never has to be told about changes, and can be used for several
/// packages. See [`Content::from_build_with`](crate::Content::from_build_with).
#[derive(Debug)]
pub struct SceneCache {
    meshes: RefCell<HashMap<MeshKey, CachedMesh>>,
    /// How many scenes were prepared.
    scenes: RefCell<u64>,
    /// See [`MAX_UNUSED`].
    max_unused: usize,
}

impl Default for SceneCache {
    fn default() -> Self {
        Self {
            meshes: RefCell::default(),
            scenes: RefCell::default(),
            max_unused: MAX_UNUSED,
        }
    }
}

/// The number of vertices and triangles, and a hash of both.
type MeshKey = (usize, usize, u64);

#[derive(Debug, Clone)]
struct CachedMesh {
    triangles: Arc<TriangleTree>,
    edges: Rc<OnceCell<Vec<[Vertex; 2]>>>,
    /// The last scene that it was used for.
    scene: u64,
}

/// A mesh that is in a [`SceneCache`].
pub(crate) struct PreparedMesh<'m> {
    mesh: &'m Mesh,
    pub triangles: Arc<TriangleTree>,
    edges: Rc<OnceCell<Vec<[Vertex; 2]>>>,
}

impl PreparedMesh<'_> {
    /// See [`open_edges`].
    pub fn open_edges(&self) -> &[[Vertex; 2]] {
        self.edges.get_or_init(|| open_edges(self.mesh))
    }
}

/// Only what the results depend on: no colors, for example.
fn mesh_key(mesh: &Mesh) -> MeshKey {
    let (vertices, triangles) = (&mesh.vertices.vertex, &mesh.triangles.triangle);
    let mut hasher = DefaultHasher::new();
    for vertex in vertices {
        for value in [&vertex.x, &vertex.y, &vertex.z] {
            hasher.write_u64(value.value().to_bits());
        }
    }
    for triangle in triangles {
        hasher.write_u64(u64::from(triangle.v1) << 32 | u64::from(triangle.v2));
        hasher.write_u32(triangle.v3);
    }
    (vertices.len(), triangles.len(), hasher.finish())
}

impl SceneCache {
    pub(crate) fn mesh<'m>(
        &self,
        mesh: &'m Mesh,
    ) -> Result<PreparedMesh<'m>, threemf2::package::Error> {
        let key = mesh_key(mesh);
        let scene = *self.scenes.borrow();
        let mut meshes = self.meshes.borrow_mut();
        let known = match meshes.get_mut(&key) {
            Some(known) => known,
            None => meshes.entry(key).or_insert(CachedMesh {
                triangles: Arc::new(TriangleTree::new(mesh)?),
                edges: Rc::default(),
                scene,
            }),
        };
        known.scene = scene;
        Ok(PreparedMesh {
            mesh,
            triangles: known.triangles.clone(),
            edges: known.edges.clone(),
        })
    }

    /// Call this once a scene is done. Forgets the meshes that were not used for the longest time, if there are too many.
    pub(crate) fn finish_scene(&self) {
        let mut scenes = self.scenes.borrow_mut();
        let mut meshes = self.meshes.borrow_mut();
        let unused = meshes.iter().filter(|(_, mesh)| mesh.scene < *scenes);
        let mut unused = Vec::from_iter(unused.map(|(key, mesh)| (mesh.scene, *key)));
        unused.sort_unstable_by(|a, b| b.cmp(a));
        let mut count = 0;
        for (_, key) in unused {
            count += key.1;
            if count > self.max_unused {
                meshes.remove(&key);
            }
        }
        *scenes += 1;
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::builder::ModelBuilder;
    use threemf2::model::domain::model::Unit;

    use super::*;

    fn mesh(height: f64, triangles: &[[usize; 3]]) -> Mesh {
        let corners = [
            [0.0; 3],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, height],
        ];
        let mut model = ModelBuilder::new(Unit::Millimeter, true);
        model
            .add_mesh_object(|mesh| {
                mesh.add_vertices(&corners).add_triangles(triangles);
                Ok(())
            })
            .unwrap();
        model.add_build(None).unwrap();
        let model = model.build().unwrap();
        model.resources.object[0].get_mesh().unwrap().clone()
    }

    const SIDES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]];

    #[test]
    fn test_only_equal_meshes_share_their_data() {
        let cache = SceneCache::default();
        let tree = |mesh: &Mesh| cache.mesh(mesh).unwrap().triangles;
        let first = tree(&mesh(1.0, &SIDES));
        assert!(Arc::ptr_eq(&first, &tree(&mesh(1.0, &SIDES))));
        assert!(!Arc::ptr_eq(&first, &tree(&mesh(2.0, &SIDES))));

        // The same numbers of everything, but another triangle
        let open = mesh(1.0, &[SIDES[0], SIDES[1], SIDES[2], SIDES[2]]);
        assert!(!Arc::ptr_eq(&first, &tree(&open)));
        assert_eq!(
            cache.mesh(&mesh(1.0, &SIDES)).unwrap().open_edges().len(),
            0
        );
        assert_eq!(cache.mesh(&open).unwrap().open_edges().len(), 4);
    }

    #[test]
    fn test_wrong_meshes_are_not_kept() {
        let cache = SceneCache::default();
        let wrong = mesh(1.0, &[[0, 1, 9]]);
        for _ in 0..2 {
            assert!(cache.mesh(&wrong).is_err());
        }
        assert!(cache.meshes.borrow().is_empty());
    }

    #[test]
    fn test_too_many_unused_meshes_are_forgotten() {
        let cache = SceneCache {
            max_unused: 6,
            ..Default::default()
        };
        let meshes = [1.0, 2.0, 3.0].map(|height| mesh(height, &SIDES));
        for mesh in &meshes {
            cache.mesh(mesh).unwrap();
            cache.finish_scene();
        }
        let is_known = |mesh: &Mesh| cache.meshes.borrow().contains_key(&mesh_key(mesh));
        // The last one is in use, and only one other fits
        assert_eq!(meshes.each_ref().map(is_known), [false, true, true]);
    }
}
