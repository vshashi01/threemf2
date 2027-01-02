//! The colors of objects, and of everything in them.

use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::types::{OptionalResourceId, OptionalResourceIndex, ResourceId};

/// A reference to a group of colors, and to some in it.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) struct Colors {
    pub(crate) pid: OptionalResourceId,
    pub(crate) indices: [OptionalResourceIndex; 3],
}

impl Colors {
    pub(crate) fn exceeds(&self, count: usize) -> bool {
        let mut indices = self.indices.iter().filter_map(|index| index.get());
        indices.any(|index| index as usize >= count)
    }
}

/// Lets a function change the colors of an object, its lattice, triangles, beams and balls. It gets a number for each,
/// which is 0 for the object itself, and the group that it used before anything changed.
pub(crate) fn visit_colors(
    object: &mut Object,
    mut visit: impl FnMut(usize, Option<ResourceId>, &mut Colors),
) {
    let mut slot = 0;
    let mut visit = |inherited: Option<ResourceId>,
                     pid: &mut OptionalResourceId,
                     indices: &mut [&mut OptionalResourceIndex]| {
        let mut colors = Colors {
            pid: *pid,
            ..Colors::default()
        };
        for (copy, index) in colors.indices.iter_mut().zip(indices.iter()) {
            *copy = **index;
        }
        visit(slot, pid.get().or(inherited), &mut colors);
        slot += 1;
        *pid = colors.pid;
        for (index, copy) in indices.iter_mut().zip(colors.indices) {
            **index = copy;
        }
    };
    let own = object.pid.get();
    visit(None, &mut object.pid, &mut [&mut object.pindex]);
    let lattice = match &mut object.kind {
        Some(ObjectKind::Mesh(mesh)) => {
            for t in &mut mesh.triangles.triangle {
                visit(own, &mut t.pid, &mut [&mut t.p1, &mut t.p2, &mut t.p3]);
            }
            &mut mesh.beamlattice
        }
        Some(ObjectKind::DisplacementMesh(mesh)) => {
            for t in &mut mesh.triangles.triangle {
                visit(own, &mut t.pid, &mut [&mut t.p1, &mut t.p2, &mut t.p3]);
            }
            &mut mesh.beamlattice
        }
        _ => return,
    };
    if let Some(lattice) = lattice {
        let inherited = lattice.pid.get().or(own);
        visit(own, &mut lattice.pid, &mut [&mut lattice.pindex]);
        for beam in &mut lattice.beams.beam {
            visit(inherited, &mut beam.pid, &mut [&mut beam.p1, &mut beam.p2]);
        }
        for ball in lattice.balls.iter_mut().flat_map(|balls| &mut balls.ball) {
            visit(inherited, &mut ball.pid, &mut [&mut ball.p]);
        }
    }
}

/// Returns how many colors a group has, or `None` if there is no group of colors with this id.
pub(crate) fn color_count(resources: &Resources, id: ResourceId) -> Option<usize> {
    let materials = resources.basematerials.iter().map(|g| (g.id, g.base.len()));
    let colors = resources.colorgroup.iter().map(|g| (g.id, g.color.len()));
    let textures = resources.texture2dgroup.iter();
    let textures = textures.map(|g| (g.id, g.tex2coord.len()));
    let mixtures = resources.compositematerials.iter();
    let mixtures = mixtures.map(|g| (g.id, g.composite.len()));
    let layers = resources.multiproperties.iter();
    let layers = layers.map(|g| (g.id, g.multi.len()));
    let mut groups = materials
        .chain(colors)
        .chain(textures)
        .chain(mixtures)
        .chain(layers);
    groups.find(|group| group.0 == id).map(|group| group.1)
}
