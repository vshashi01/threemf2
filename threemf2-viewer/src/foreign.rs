//! Content of extensions that this library does not know. It is kept for saving, but not shown.

use std::collections::BTreeSet;

use threemf2::model::domain::any::{AnyAttributes, AnyElement};
use threemf2::model::domain::any_extensions::{AnyAttributeExtensions, AnyExtensions};
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectKind};

/// Something with content of other extensions.
trait Slot {
    fn attributes(&self) -> &AnyAttributes;
    fn elements(&self) -> &[AnyElement];
}

impl Slot for AnyExtensions {
    fn attributes(&self) -> &AnyAttributes {
        self.attributes()
    }

    fn elements(&self) -> &[AnyElement] {
        self.elements()
    }
}

impl Slot for AnyAttributes {
    fn attributes(&self) -> &AnyAttributes {
        self
    }

    fn elements(&self) -> &[AnyElement] {
        &[]
    }
}

impl Slot for AnyAttributeExtensions {
    fn attributes(&self) -> &AnyAttributes {
        self.attributes()
    }

    fn elements(&self) -> &[AnyElement] {
        &[]
    }
}

/// Collects the namespaces of the unknown content of a model. Leaves out what is in unusual places, such as in
/// single points of slices.
pub(crate) fn collect_namespaces(model: &Model, namespaces: &mut BTreeSet<String>) {
    let mut add = |slot: &dyn Slot| {
        let attributes = slot.attributes().iter().map(|attribute| attribute.ns());
        let elements = slot.elements().iter().map(|element| element.ns());
        for namespace in attributes.chain(elements) {
            if !namespaces.contains(namespace) {
                namespaces.insert(namespace.to_string());
            }
        }
    };
    add(&model.any_extensions);
    model.metadata.iter().for_each(|m| add(&m.any_extensions));
    add(&model.build.any_extensions);
    for item in &model.build.item {
        add(&item.any_extensions);
        if let Some(group) = &item.metadatagroup {
            add(&group.any_extensions);
        }
    }

    let resources = &model.resources;
    add(&resources.any_extensions);
    for group in &resources.basematerials {
        add(&group.any_extensions);
        group.base.iter().for_each(|base| add(&base.any_extensions));
    }
    let groups = resources.colorgroup.iter();
    groups.for_each(|group| add(&group.any_extensions));
    let groups = resources.texture2dgroup.iter();
    groups.for_each(|group| add(&group.any_extensions));
    let groups = resources.multiproperties.iter();
    groups.for_each(|group| add(&group.any_extensions));
    let stacks = resources.slicestack.iter();
    stacks.for_each(|stack| add(&stack.any_extensions));
    for object in &resources.object {
        add_object(object, &mut add);
    }
}

fn add_object(object: &Object, add: &mut impl FnMut(&dyn Slot)) {
    add(&object.any_extensions);
    if let Some(group) = &object.metadatagroup {
        add(&group.any_extensions);
    }
    match &object.kind {
        Some(ObjectKind::Mesh(mesh)) => {
            add(&mesh.any_extensions);
            add(&mesh.vertices.any_extensions);
            add(&mesh.triangles.any_extensions);
            let entries = mesh.vertices.vertex_any_extensions.iter();
            entries.for_each(|(_, entry)| add(entry));
            let entries = mesh.triangles.triangle_any_extensions.iter();
            entries.for_each(|(_, entry)| add(entry));
        }
        Some(ObjectKind::DisplacementMesh(mesh)) => add(&mesh.any_extensions),
        Some(ObjectKind::Components(components)) => {
            add(&components.any_extensions);
            let components = components.component.iter();
            components.for_each(|component| add(&component.any_extensions));
        }
        Some(ObjectKind::BooleanShape(shape)) => {
            add(&shape.any_extensions);
            let operands = shape.booleans.iter();
            operands.for_each(|operand| add(&operand.any_extensions));
        }
        _ => {}
    }
    let lattice = match &object.kind {
        Some(ObjectKind::Mesh(mesh)) => mesh.beamlattice.as_ref(),
        Some(ObjectKind::DisplacementMesh(mesh)) => mesh.beamlattice.as_ref(),
        _ => None,
    };
    if let Some(lattice) = lattice {
        add(&lattice.any_extensions);
    }
}
