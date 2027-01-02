//! Changes a package step by step, and remembers how to undo them.

use std::iter::once;

use threemf2::model::domain::boolean::Boolean;
use threemf2::model::domain::build::Item;
use threemf2::model::domain::component::Component;
use threemf2::model::domain::model::{Model, ThreemfExtensions};
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::types::{PathResource, ResourceId, UuidResource};
use threemf2::package::ThreemfPackage;
use threemf2::threemf_namespaces::ThreemfNamespace;

use crate::error::problem;
use crate::{Error, Graph, NodeKey};

pub(crate) type Step = Box<dyn FnOnce(&mut ThreemfPackage) + Send>;

/// Takes a [`Change`](crate::Change) back. The package has to be as it was right after it.
#[derive(Default)]
pub struct Undo(pub(crate) Vec<Step>);

impl Undo {
    pub fn apply(self, package: &mut ThreemfPackage) {
        for step in self.0.into_iter().rev() {
            step(package);
        }
    }
}

/// Takes back what a change has done before it failed.
pub(crate) fn undo_failed<T>(editor: Editor, error: Error) -> Result<T, Error> {
    Undo(editor.undo).apply(editor.package);
    Err(error)
}

pub(crate) struct Editor<'a> {
    pub(crate) package: &'a mut ThreemfPackage,
    pub(crate) undo: Vec<Step>,
    pub(crate) uuid: &'a str,
}

impl Editor<'_> {
    pub(crate) fn model(&self, part: &Option<PathResource>) -> Result<&Model, Error> {
        let model = match part {
            None => Some(&self.package.root),
            Some(path) => self.package.sub_models.get(path),
        };
        model.map_or_else(|| problem("its model file is missing"), Ok)
    }

    pub(crate) fn object(&self, node: &NodeKey) -> Option<&Object> {
        let model = self.model(&node.part).ok()?;
        let mut objects = model.resources.object.iter();
        objects.find(|object| Some(object.id) == node.id)
    }

    /// Returns an id that nothing has or refers to.
    pub(crate) fn new_id(&self, part: &Option<PathResource>) -> Result<ResourceId, Error> {
        self.model(part)?;
        let nodes = Graph::new(self.package).nodes;
        let ids = nodes.iter().filter(|node| node.part == *part);
        let last = ids.filter_map(|node| node.id).max().unwrap_or(0);
        if last >= i32::MAX as u32 {
            return problem("the file has no ids left");
        }
        Ok(last + 1)
    }

    /// Returns the given UUID if others in the model part have one.
    pub(crate) fn new_uuid(&self, user: &NodeKey) -> Option<UuidResource> {
        let model = self.model(&user.part).ok()?;
        let extensions = model.requiredextensions.get();
        let has_uuids = extensions.contains(&ThreemfNamespace::Prod)
            || model.build.uuid.is_some()
            || (model.resources.object.iter()).any(|object| object.uuid.is_some());
        has_uuids.then(|| self.uuid.into())
    }

    /// Lists an extension as required.
    pub(crate) fn require(
        &mut self,
        part: &Option<PathResource>,
        extension: ThreemfNamespace,
    ) -> Result<(), Error> {
        let old = self.model(part)?.requiredextensions.clone();
        if old.get().contains(&extension) {
            return Ok(());
        }
        let new = ThreemfExtensions::new_from_iter(old.get().iter().chain(once(&extension)));
        let part = part.clone();
        if let Some(model) = model_mut(self.package, &part) {
            model.requiredextensions = new;
        }
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                model.requiredextensions = old;
            }
        }));
        Ok(())
    }

    pub(crate) fn push<T: 'static>(
        &mut self,
        user: &NodeKey,
        list: Entries<T>,
        new: T,
    ) -> Result<(), Error> {
        let Some(entries) = list(self.package, user) else {
            return problem("this cannot contain anything");
        };
        entries.push(new);
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            list(package, &user).and_then(Vec::pop);
        }));
        Ok(())
    }

    /// Removes entries by their ascending indices. `needed` tells why there has to be one left.
    pub(crate) fn remove<T: Send + 'static>(
        &mut self,
        user: &NodeKey,
        list: Entries<T>,
        indices: &[usize],
        needed: Option<&str>,
    ) -> Result<(), Error> {
        let missing = || Error::InvalidEdit("this link is not there anymore".to_string());
        let entries = list(self.package, user).ok_or_else(missing)?;
        if indices.last().is_none_or(|last| *last >= entries.len()) {
            return Err(missing());
        }
        if let Some(needed) = needed.filter(|_| indices.len() == entries.len()) {
            return problem(needed);
        }
        let mut removed = Vec::with_capacity(indices.len());
        let mut wanted = indices.iter().peekable();
        let mut kept = Vec::with_capacity(entries.len() - indices.len());
        for (i, entry) in std::mem::take(entries).into_iter().enumerate() {
            if wanted.next_if_eq(&&i).is_some() {
                removed.push((i, entry));
            } else {
                kept.push(entry);
            }
        }
        *entries = kept;
        let user = user.clone();
        self.undo.push(Box::new(move |package| {
            let Some(entries) = list(package, &user) else {
                return;
            };
            let mut kept = std::mem::take(entries).into_iter();
            for (i, entry) in removed {
                let missing = i - entries.len();
                entries.extend(kept.by_ref().take(missing));
                entries.push(entry);
            }
            entries.extend(kept);
        }));
        Ok(())
    }

    /// Sets the data of an object of the root model. Its id and UUID stay.
    pub(crate) fn replace_object(&mut self, mut new: Object) -> Result<(), Error> {
        let mut objects = self.package.root.resources.object.iter_mut();
        let Some(object) = objects.find(|object| object.id == new.id) else {
            return problem("an object is not there anymore");
        };
        new.uuid = object.uuid.clone();
        let old = std::mem::replace(object, new);
        self.undo.push(Box::new(move |package| {
            let mut objects = package.root.resources.object.iter_mut();
            if let Some(object) = objects.find(|object| object.id == old.id) {
                *object = old;
            }
        }));
        Ok(())
    }

    pub(crate) fn push_resource<T: 'static>(
        &mut self,
        part: &Option<PathResource>,
        list: fn(&mut Resources) -> &mut Vec<T>,
        new: T,
    ) -> Result<(), Error> {
        self.model(part)?;
        let part = part.clone();
        if let Some(model) = model_mut(self.package, &part) {
            list(&mut model.resources).push(new);
        }
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                list(&mut model.resources).pop();
            }
        }));
        Ok(())
    }

    pub(crate) fn take_resource<T: Send + 'static>(
        &mut self,
        part: &Option<PathResource>,
        list: fn(&mut Resources) -> &mut Vec<T>,
        is_it: impl Fn(&T) -> bool,
    ) -> Result<(), Error> {
        let part = part.clone();
        let model = model_mut(self.package, &part);
        let entries = model.map(|model| list(&mut model.resources));
        let index = entries.and_then(|entries| {
            let index = entries.iter().position(is_it)?;
            Some((index, entries.remove(index)))
        });
        let Some((index, resource)) = index else {
            return problem("it is not there anymore");
        };
        self.undo.push(Box::new(move |package| {
            if let Some(model) = model_mut(package, &part) {
                list(&mut model.resources).insert(index, resource);
            }
        }));
        Ok(())
    }
}

pub(crate) fn model_mut<'a>(
    package: &'a mut ThreemfPackage,
    part: &Option<PathResource>,
) -> Option<&'a mut Model> {
    match part {
        None => Some(&mut package.root),
        Some(path) => package.sub_models.get_mut(path),
    }
}

pub(crate) fn object_mut<'a>(
    package: &'a mut ThreemfPackage,
    node: &NodeKey,
) -> Option<&'a mut Object> {
    let mut objects = model_mut(package, &node.part)?.resources.object.iter_mut();
    objects.find(|object| Some(object.id) == node.id)
}

/// Finds the places of one kind in a node.
pub(crate) type Entries<T> = for<'a> fn(&'a mut ThreemfPackage, &NodeKey) -> Option<&'a mut Vec<T>>;

pub(crate) fn items<'a>(
    package: &'a mut ThreemfPackage,
    user: &NodeKey,
) -> Option<&'a mut Vec<Item>> {
    let is_build = user.id.is_none() && user.part.is_none();
    is_build.then_some(&mut package.root.build.item)
}

pub(crate) fn components<'a>(
    package: &'a mut ThreemfPackage,
    user: &NodeKey,
) -> Option<&'a mut Vec<Component>> {
    match object_mut(package, user)?.kind.as_mut()? {
        ObjectKind::Components(components) => Some(&mut components.component),
        _ => None,
    }
}

pub(crate) fn operands<'a>(
    package: &'a mut ThreemfPackage,
    user: &NodeKey,
) -> Option<&'a mut Vec<Boolean>> {
    match object_mut(package, user)?.kind.as_mut()? {
        ObjectKind::BooleanShape(shape) => Some(&mut shape.booleans),
        _ => None,
    }
}

/// Returns another UUID for each number, for things that are created together.
pub(crate) fn next_uuid(uuid: &UuidResource, number: u64) -> UuidResource {
    const DIGITS: usize = 12;
    let text = uuid.to_string().unwrap_or_default();
    let split = text.len().saturating_sub(DIGITS);
    let end = text
        .get(split..)
        .and_then(|end| u64::from_str_radix(end, 16).ok());
    match (text.get(..split), end) {
        (Some(start), Some(end)) => {
            let end = (end + number) % (1 << (4 * DIGITS));
            format!("{start}{end:012x}").into()
        }
        _ => uuid.clone(),
    }
}
