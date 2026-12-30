//! Edges that make a mesh not manifold.

use std::collections::HashMap;

use threemf2::model::domain::mesh::{Mesh, Vertex};

/// Returns the ends of every edge that does not join exactly two triangles.
///
/// Triangles are also joined where they have vertices of their own at the same place, unless more than two
/// meet there. All vertices of the triangles must exist.
pub(crate) fn open_edges(mesh: &Mesh) -> Vec<[Vertex; 2]> {
    // Sorting is much faster than a map, and nearly all edges are done then
    let mut edges = Vec::with_capacity(mesh.triangles.triangle.len() * 3);
    for triangle in &mesh.triangles.triangle {
        let [a, b, c] = [triangle.v1, triangle.v2, triangle.v3];
        // Triangles without an area have no sides to join
        if a != b && b != c && c != a {
            edges.extend([[a, b], [b, c], [c, a]].map(|[a, b]| [a.min(b), a.max(b)]));
        }
    }
    edges.sort_unstable();

    let vertices = &mesh.vertices.vertex;
    // The number of triangles, with the first vertices that were found for a place
    let mut places: HashMap<_, (usize, [Vertex; 2])> = HashMap::new();
    for same in edges.chunk_by(|a, b| a == b).filter(|same| same.len() != 2) {
        let ends = same[0].map(|i| vertices[i as usize].clone());
        // Adding 0 turns -0 into 0
        let mut key = [&ends[0], &ends[1]]
            .map(|v| [&v.x, &v.y, &v.z].map(|value| (value.value() + 0.0).to_bits()));
        if key[0] == key[1] {
            continue;
        }
        key.sort_unstable();
        places.entry(key).or_insert((0, ends)).0 += same.len();
    }
    let mut open: Vec<_> = places
        .into_iter()
        .filter(|(_, (count, _))| *count != 2)
        .collect();
    // The order of the map is random
    open.sort_unstable_by_key(|(key, _)| *key);
    open.into_iter().map(|(_, (_, ends))| ends).collect()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use threemf2::model::builder::ModelBuilder;
    use threemf2::model::domain::model::Unit;

    use super::*;

    /// Returns the number of open edges.
    fn count(vertices: &[[f64; 3]], triangles: &[[usize; 3]]) -> usize {
        let mut model = ModelBuilder::new(Unit::Millimeter, true);
        model
            .add_mesh_object(|mesh| {
                mesh.add_vertices(vertices).add_triangles(triangles);
                Ok(())
            })
            .unwrap();
        model.add_build(None).unwrap();
        let model = model.build().unwrap();
        open_edges(model.resources.object[0].get_mesh().unwrap()).len()
    }

    const CORNERS: [[f64; 3]; 5] = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    const TETRAHEDRON: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];

    #[test]
    fn test_closed_meshes_have_none() {
        assert_eq!(count(&CORNERS, &TETRAHEDRON), 0);

        // Every triangle has its own vertices, once with a negative zero
        let mut vertices: Vec<_> = TETRAHEDRON.iter().flatten().map(|i| CORNERS[*i]).collect();
        vertices[0][0] = -0.0;
        let triangles: Vec<_> = (0..4).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
        assert_eq!(count(&vertices, &triangles), 0);
    }

    #[test]
    fn test_sides_of_a_hole_are_open() {
        assert_eq!(count(&CORNERS, &TETRAHEDRON[1..]), 3);
    }

    #[test]
    fn test_edges_of_more_than_two_triangles_are_open() {
        let mut triangles = TETRAHEDRON.to_vec();
        // Its other two edges have only one triangle
        triangles.push([0, 1, 4]);
        assert_eq!(count(&CORNERS, &triangles), 3);
    }

    #[test]
    fn test_triangles_without_an_area_are_ignored() {
        let mut triangles = TETRAHEDRON.to_vec();
        triangles.push([0, 1, 1]);
        assert_eq!(count(&CORNERS, &triangles), 0);
    }
}
