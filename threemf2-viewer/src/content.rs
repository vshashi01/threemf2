//! What to show of a file, prepared without a GPU.

use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Unit;
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::Scene;

use crate::node_places::node_places;
use crate::objects::metadata_entries;
use crate::transfer::{Transfer, transfer_struct};
use crate::{
    Error, ImportItems, LayerData, NodeKey, NodePlace, NodeRole, ObjectInfo, ObjectTree,
    SceneCache, SceneData, empty_package, import_objects, list_objects,
};

/// Something to show of a file. It does not need the file anymore.
///
/// Preparing it takes most of the time of loading a file. In the browser, a web worker can do that and send
/// the [parts](Self::into_parts) to the page.
#[derive(Debug)]
pub struct Content {
    pub shown: Shown,
    /// The unit of all lengths.
    pub unit: Unit,
    /// Whether this is a single object in its own coordinates.
    pub is_object: bool,
    /// More about the nodes of the tree, in the same order.
    pub details: Vec<NodeDetails>,
}

/// What a [`Content`] draws.
#[derive(Debug)]
pub enum Shown {
    Scene(SceneData),
    Layers(LayerData),
}

/// What is known about a node of the [`ObjectTree`] from other parts of the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeDetails {
    /// That of the item of the build, or else of the object.
    pub part_number: Option<String>,
    /// The names and values of the metadata, first those of the item of the build.
    pub metadata: Vec<(String, String)>,
    /// The name of the base material of the whole object.
    pub material: Option<String>,
    /// Where the node is used, if that is in the file.
    pub place: Option<NodePlace>,
}

transfer_struct!(NodeDetails {
    part_number,
    metadata,
    material,
    place,
});

impl Content {
    /// Prepares the final result: everything in the build, placed, clipped and with boolean operations done.
    pub fn from_build(package: &ThreemfPackage) -> Result<Self, Error> {
        Self::from_build_with(package, &SceneCache::default())
    }

    /// Does the same as [`Self::from_build`], but is much faster for meshes that are in the cache from before.
    pub fn from_build_with(package: &ThreemfPackage, cache: &SceneCache) -> Result<Self, Error> {
        let trees = |mesh: &Mesh| Ok(cache.mesh(mesh)?.triangles);
        let scene = Scene::from_package_with(package, &trees)?;
        let data = SceneData::with_cache(&scene, &[], cache)?;
        cache.finish_scene();
        let details = node_details(package, data.tree(), true);
        Ok(Self::new(package, Shown::Scene(data), false, details))
    }

    /// Prepares the data of an object as it is stored, see [`ObjectInfo::scene`].
    pub fn from_object(package: &ThreemfPackage, object: &ObjectInfo) -> Result<Self, Error> {
        Self::from_object_with(package, object, &SceneCache::default())
    }

    /// Does the same as [`Self::from_object`] with a cache, see [`Self::from_build_with`].
    pub fn from_object_with(
        package: &ThreemfPackage,
        object: &ObjectInfo,
        cache: &SceneCache,
    ) -> Result<Self, Error> {
        let data = SceneData::with_cache(&object.scene(package)?, &[], cache)?;
        cache.finish_scene();
        let details = node_details(package, data.tree(), false);
        Ok(Self::new(package, Shown::Scene(data), true, details))
    }

    /// Prepares an object of another package as it would be after [`import_objects`] into one with this unit. Its nodes have
    /// no places, as it is not in the package.
    pub fn from_import(
        source: &ThreemfPackage,
        object: &ObjectInfo,
        unit: Unit,
    ) -> Result<Self, Error> {
        Self::from_import_with(source, object, unit, &SceneCache::default())
    }

    /// Does the same as [`Self::from_import`] with a cache, see [`Self::from_build_with`].
    pub fn from_import_with(
        source: &ThreemfPackage,
        object: &ObjectInfo,
        unit: Unit,
        cache: &SceneCache,
    ) -> Result<Self, Error> {
        let key = NodeKey {
            part: object.part.clone(),
            id: Some(object.id),
        };
        let mut package = empty_package(unit)?;
        let imported = import_objects(&mut package, source, &[key], &[], ImportItems::None, "")?;
        let mut copies = imported.copies.iter();
        let copy = copies.find(|copy| (&copy.part, copy.id) == (&object.part, object.id));
        let id = copy.map(|copy| copy.copy);
        let mut objects = list_objects(&package).into_iter();
        let object = objects.find(|object| Some(object.id) == id);
        let mut content = Self::from_object_with(&package, &object.ok_or(Error::Empty)?, cache)?;
        for details in &mut content.details {
            details.place = None;
        }
        Ok(content)
    }

    /// Prepares the slices of everything in the build.
    pub fn from_slices(package: &ThreemfPackage) -> Result<Self, Error> {
        let shown = Shown::Layers(LayerData::from_slices(package)?);
        Ok(Self::new(package, shown, false, Vec::new()))
    }

    /// Prepares the toolpaths of the build.
    pub fn from_toolpaths(package: &ThreemfPackage) -> Result<Self, Error> {
        let shown = Shown::Layers(LayerData::from_toolpaths(package)?);
        Ok(Self::new(package, shown, false, Vec::new()))
    }

    fn new(
        package: &ThreemfPackage,
        shown: Shown,
        is_object: bool,
        details: Vec<NodeDetails>,
    ) -> Self {
        Self {
            shown,
            unit: package.root.unit.clone().unwrap_or_default(),
            is_object,
            details,
        }
    }

    /// Returns what was found wrong with the file while preparing this, as texts for the user.
    pub fn problems(&self) -> &[String] {
        match &self.shown {
            Shown::Scene(data) => data.problems(),
            // They have notes of their own
            Shown::Layers(_) => &[],
        }
    }

    /// Returns everything but the problems as bytes, and the data for the GPU, which is most of it.
    pub fn into_parts(self) -> (Vec<u8>, Vec<u32>) {
        let mut bytes = Vec::new();
        self.unit.write(&mut bytes);
        self.is_object.write(&mut bytes);
        self.details.write(&mut bytes);
        let words = match self.shown {
            Shown::Scene(mut data) => {
                true.write(&mut bytes);
                data.write(&mut bytes);
                std::mem::take(&mut data.words)
            }
            Shown::Layers(mut data) => {
                false.write(&mut bytes);
                data.write(&mut bytes);
                std::mem::take(&mut data.words)
            }
        };
        (bytes, words)
    }

    /// Returns the content that [`Self::into_parts`] was called for, or `None` if it was not from this
    /// version of the crate.
    pub fn from_parts(mut bytes: &[u8], words: Vec<u32>) -> Option<Self> {
        let input = &mut bytes;
        let unit = Transfer::read(input)?;
        let is_object = Transfer::read(input)?;
        let details = Transfer::read(input)?;
        let shown = if bool::read(input)? {
            let mut data = SceneData::read(input)?;
            data.words = words;
            Shown::Scene(data)
        } else {
            let mut data = LayerData::read(input)?;
            data.words = words;
            Shown::Layers(data)
        };
        input.is_empty().then_some(Self {
            shown,
            unit,
            is_object,
            details,
        })
    }
}

fn node_details(package: &ThreemfPackage, tree: &ObjectTree, is_build: bool) -> Vec<NodeDetails> {
    // There is a node for every item, in the same order
    let mut items = package.root.build.item.iter();
    let nodes = tree.nodes().iter();
    nodes
        .zip(node_places(package, tree, is_build))
        .map(|(node, place)| {
            let object = &node.object;
            let mut details = NodeDetails {
                part_number: object.part_number.clone(),
                metadata: object.metadata.clone(),
                material: object.material(package),
                place,
            };
            let is_item = is_build && node.role == NodeRole::Item;
            if let Some(item) = is_item.then(|| items.next()).flatten() {
                // What the item says is about this copy
                let own = item.partnumber.as_ref().map(ToString::to_string);
                details.part_number = own.or(details.part_number);
                let own = metadata_entries(item.metadatagroup.as_ref());
                details.metadata.splice(0..0, own);
            }
            details
        })
        .collect()
}
