use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use threemf2::model::domain::beamlattice::{BeamLattice, ClippingMode};
use threemf2::model::domain::boolean::BooleanShape;
use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::Object;
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::domain::relationship::RelationshipType;
use threemf2::package::{Error, ThreemfPackage};

use crate::beam_lattice::BeamLatticeSurface;
use crate::boolean::{Base, BooleanSolid, Operand};
use crate::clipped::Clipped;
use crate::displacement::undisplaced;
#[cfg(feature = "scene-parts")]
use crate::height_map::Displacement;
use crate::implicit::ImplicitSurface;
use crate::materials::{LatticePalette, MeshPaint, Palette};
use crate::rgba::Rgba;
use crate::triangles::{MeshDistance, TriangleTree};

/// Most objects that may be nested in each other. Files with more are damaged or malicious, and could
/// use up the stack.
const MAX_NESTING: usize = 256;

/// Returns the triangles of a mesh, which may be known from before.
#[cfg(feature = "scene-parts")]
pub type TreeSource<'a> = &'a dyn Fn(&Mesh) -> Result<Arc<TriangleTree>, Error>;

/// The mesh of an object, or one that was made from it.
#[derive(Debug, Clone)]
pub enum SceneMesh<'a> {
    Borrowed(&'a Mesh),
    Shared(Arc<Mesh>),
}

impl Deref for SceneMesh<'_> {
    type Target = Mesh;

    fn deref(&self) -> &Mesh {
        match self {
            Self::Borrowed(mesh) => mesh,
            Self::Shared(mesh) => mesh,
        }
    }
}

/// Why an object is in a [`Scene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRole {
    /// It is an item of the build, or what the scene was made for.
    Item,
    Component,
    /// The base of a boolean shape.
    Base,
    /// An operand of a boolean shape.
    Operand,
}

/// An object in the tree of a [`Scene`]. Each is followed by the ones inside of it.
#[derive(Debug, Clone)]
pub struct SceneNode<'a> {
    /// The path of the model part with the object, or `None` for the root model.
    pub part: Option<&'a PathResource>,
    pub object: &'a Object,
    pub role: NodeRole,
    /// How many others it is inside of.
    pub depth: usize,
}

/// A mesh placed in a [`Scene`].
#[derive(Debug, Clone)]
pub struct MeshEntry<'a> {
    pub mesh: SceneMesh<'a>,
    pub transform: glam::Mat4,
    /// The colors of the model.
    pub paint: Option<Arc<MeshPaint>>,
    /// `None` uses the mesh color of the configuration.
    pub color: Option<Rgba>,
    /// The number of the node of its object, starting at 1, or 0 if it has none.
    pub node: usize,
    /// How the mesh is displaced, which thumbnails do not show.
    #[cfg(feature = "scene-parts")]
    pub displacement: Option<Arc<Displacement>>,
}

/// An implicit surface placed in a [`Scene`].
#[derive(Clone)]
pub struct ImplicitEntry<'a> {
    pub surface: Arc<dyn ImplicitSurface + 'a>,
    /// What the surface was made from, if it is a beam lattice of the model.
    pub lattice: Option<Lattice>,
    pub transform: glam::Mat4,
    /// `None` uses a color of the configuration.
    pub color: Option<Rgba>,
    /// See [`MeshEntry::node`].
    pub node: usize,
}

impl fmt::Debug for ImplicitEntry<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImplicitEntry")
            .field("bounds", &self.surface.bounds())
            .field("transform", &self.transform)
            .field("color", &self.color)
            .finish()
    }
}

/// A boolean shape placed in a [`Scene`].
#[derive(Clone)]
pub struct BooleanEntry {
    pub solid: Arc<BooleanSolid>,
    pub transform: glam::Mat4,
    /// See [`MeshEntry::node`]. The nodes of the base, with everything inside of it, and of the operands
    /// come after it.
    pub node: usize,
}

impl fmt::Debug for BooleanEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BooleanEntry")
            .field("operation", &self.solid.operation)
            .field("operands", &self.solid.operands.len())
            .field("transform", &self.transform)
            .finish()
    }
}

/// The objects to draw in a thumbnail, each with its own transform and an optional color.
///
/// Build it from a package with [`Scene::from_package`] or from a single model with
/// [`Scene::from_model`], or start from an empty scene with [`Scene::new`]. A transform of `None` leaves the object where it is.
#[derive(Debug, Default)]
pub struct Scene<'a> {
    pub(crate) meshes: Vec<MeshEntry<'a>>,
    pub(crate) booleans: Vec<BooleanEntry>,
    /// The beam lattices of the model. Drawn with the beam lattice color unless they have their
    /// own.
    pub(crate) lattices: Vec<ImplicitEntry<'a>>,
    pub(crate) implicits: Vec<ImplicitEntry<'a>>,
    /// The objects that the scene was made from.
    pub(crate) nodes: Vec<SceneNode<'a>>,
}

impl<'a> Scene<'a> {
    /// Creates an empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a scene with everything the build items of the model refer to.
    ///
    /// Fails if they refer to an object in another model part (Production extension). Use
    /// [`Self::from_package`] for those.
    pub fn from_model(model: &'a Model) -> Result<Self, Error> {
        Self::collect(Collector::new(model, None))
    }

    /// Creates a scene with everything the build items of the package refer to, in all of its
    /// model parts.
    ///
    /// The package has to be read with its sub models.
    pub fn from_package(package: &'a ThreemfPackage) -> Result<Self, Error> {
        Self::collect(Collector::new(&package.root, Some(package)))
    }

    /// Creates the same scene as [`Self::from_package`], with the triangles of boolean shapes and clipping meshes from
    /// `trees`.
    #[cfg(feature = "scene-parts")]
    pub fn from_package_with(
        package: &'a ThreemfPackage,
        trees: TreeSource<'a>,
    ) -> Result<Self, Error> {
        let mut collector = Collector::new(&package.root, Some(package));
        collector.tree_source = Some(trees);
        Self::collect(collector)
    }

    /// Creates a scene with the data of a single object as it is stored, in its own coordinates.
    ///
    /// The object does not have to be part of the build. Nothing is cut: beam lattices are complete, and
    /// boolean shapes are shown as their base and operands. `part` is the path of the model part with the
    /// object, or `None` for the root model.
    #[cfg(feature = "scene-parts")]
    pub fn from_object(
        package: &'a ThreemfPackage,
        part: Option<&PathResource>,
        id: ResourceId,
    ) -> Result<Self, Error> {
        let part = match part {
            None => None,
            Some(path) => {
                let (path, _) = package.sub_models.get_key_value(path).ok_or_else(|| {
                    Error::ResourceNotFound(format!("Model part {path} is not in the package"))
                })?;
                Some(path)
            }
        };
        let mut scene = Self::new();
        let mut collector = Collector::new(&package.root, Some(package));
        collector.as_stored = true;
        let key = ObjectKey { part, id };
        collector.collect_object(&mut scene, key, NodeRole::Item, glam::Mat4::IDENTITY)?;
        Ok(scene)
    }

    fn collect(mut collector: Collector<'a>) -> Result<Self, Error> {
        let mut scene = Self::new();

        for item in &collector.root.build.item {
            let transform = to_mat4(item.transform.as_ref());
            let key = collector.resolve(None, item.path.as_ref(), item.objectid)?;
            collector.collect_object(&mut scene, key, NodeRole::Item, transform)?;
        }

        Ok(scene)
    }

    /// Adds a mesh, drawn with the mesh color of the configuration.
    ///
    /// Only the triangles are added. To add its beam lattice as well, pass a
    /// [`BeamLatticeSurface`] to [`Self::with_colored_implicit`].
    pub fn with_mesh(mut self, mesh: &'a Mesh, transform: Option<&Transform>) -> Self {
        self.meshes.push(MeshEntry {
            mesh: SceneMesh::Borrowed(mesh),
            transform: to_mat4(transform),
            paint: None,
            color: None,
            node: 0,
            #[cfg(feature = "scene-parts")]
            displacement: None,
        });
        self
    }

    /// Adds a mesh with its own color, see [`Self::with_mesh`].
    pub fn with_colored_mesh(
        mut self,
        mesh: &'a Mesh,
        transform: Option<&Transform>,
        color: Rgba,
    ) -> Self {
        self.meshes.push(MeshEntry {
            mesh: SceneMesh::Borrowed(mesh),
            transform: to_mat4(transform),
            paint: None,
            color: Some(color),
            node: 0,
            #[cfg(feature = "scene-parts")]
            displacement: None,
        });
        self
    }

    /// Adds an implicit surface, drawn with its own [color](ImplicitSurface::color) or else the
    /// mesh color of the configuration.
    ///
    /// Takes the surface itself or a reference to it.
    pub fn with_implicit(
        self,
        surface: impl ImplicitSurface + 'a,
        transform: Option<&Transform>,
    ) -> Self {
        self.add_implicit(Arc::new(surface), transform, None)
    }

    /// Adds an implicit surface, drawn with the given color.
    pub fn with_colored_implicit(
        self,
        surface: impl ImplicitSurface + 'a,
        transform: Option<&Transform>,
        color: Rgba,
    ) -> Self {
        self.add_implicit(Arc::new(surface), transform, Some(color))
    }

    fn add_implicit(
        mut self,
        surface: Arc<dyn ImplicitSurface + 'a>,
        transform: Option<&Transform>,
        color: Option<Rgba>,
    ) -> Self {
        self.implicits.push(ImplicitEntry {
            surface,
            lattice: None,
            transform: to_mat4(transform),
            color,
            node: 0,
        });
        self
    }

    /// Returns every mesh with the places it is drawn at, in the order in which the meshes first
    /// appear.
    pub(crate) fn mesh_copies(&self) -> Vec<(&Mesh, Vec<&MeshEntry<'a>>)> {
        let mut copies: Vec<(&Mesh, Vec<&MeshEntry<'a>>)> = Vec::new();
        let mut positions = HashMap::new();
        for entry in &self.meshes {
            let mesh: &Mesh = &entry.mesh;
            // The same mesh in memory: comparing the contents would take too long
            let position = *positions
                .entry(std::ptr::from_ref(mesh))
                .or_insert_with(|| {
                    copies.push((mesh, Vec::new()));
                    copies.len() - 1
                });
            copies[position].1.push(entry);
        }
        copies
    }

    /// Returns every mesh with the places it is drawn at.
    #[cfg(feature = "scene-parts")]
    pub fn meshes(&self) -> Vec<(&Mesh, Vec<&MeshEntry<'a>>)> {
        self.mesh_copies()
    }

    #[cfg(feature = "scene-parts")]
    pub fn booleans(&self) -> &[BooleanEntry] {
        &self.booleans
    }

    #[cfg(feature = "scene-parts")]
    pub fn lattices(&self) -> &[ImplicitEntry<'a>] {
        &self.lattices
    }

    #[cfg(feature = "scene-parts")]
    pub fn implicits(&self) -> &[ImplicitEntry<'a>] {
        &self.implicits
    }

    #[cfg(feature = "scene-parts")]
    pub fn nodes(&self) -> &[SceneNode<'a>] {
        &self.nodes
    }

    /// Returns a box around everything in the scene, after applying `transform`. `trees` are those of the
    /// [`Self::meshes`], in the same order.
    #[cfg(feature = "scene-parts")]
    pub fn bounding_box(
        &self,
        transform: &glam::Mat4,
        trees: &[&TriangleTree],
    ) -> Result<crate::bbox::BoundingBox, Error> {
        let mut bounds = crate::thumbnail_generator::bounding_box_without_meshes(self, transform)?;
        for ((_, entries), tree) in self.mesh_copies().into_iter().zip(trees) {
            for entry in entries {
                let transform = *transform * entry.transform;
                bounds.unite(&tree.bounding_box(&transform.as_dmat4()));
            }
        }
        Ok(bounds)
    }

    /// Returns true if there is nothing in the scene.
    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
            && self.booleans.is_empty()
            && self.lattices.is_empty()
            && self.implicits.is_empty()
    }
}

/// The path of a model part, or `None` for the root model.
type Part<'a> = Option<&'a PathResource>;

/// Identifies an object. Ids are only unique within a model part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ObjectKey<'a> {
    part: Part<'a>,
    id: ResourceId,
}

impl fmt::Display for ObjectKey<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.id)?;
        match self.part {
            Some(part) => write!(f, " of {part}"),
            None => Ok(()),
        }
    }
}

/// A beam lattice of the model.
#[derive(Clone)]
pub struct Lattice {
    /// The lattice, cut to its clipping mesh.
    pub surface: Arc<dyn ImplicitSurface>,
    /// All beams, before they are cut.
    pub beams: Arc<BeamLatticeSurface>,
    pub clip: Option<LatticeClip>,
}

/// What a beam lattice is cut to.
#[derive(Clone)]
pub struct LatticeClip {
    pub mesh: MeshDistance,
    /// Whether the parts inside the mesh are kept, or those outside.
    pub keep_inside: bool,
}

/// Collects the objects of a model or package into a [`Scene`].
struct Collector<'a> {
    root: &'a Model,
    /// Where the other model parts are, if known.
    package: Option<&'a ThreemfPackage>,
    /// Leaves out everything that cuts objects, to show their data instead of the result.
    as_stored: bool,
    /// The objects being collected, from the build item down, to find loops of references.
    path: Vec<ObjectKey<'a>>,
    /// The property groups of the model parts, `None` for those without any.
    palettes: HashMap<Part<'a>, Option<Arc<Palette>>>,
    /// The colors of the meshes by their object, `None` for those without any.
    paints: HashMap<ObjectKey<'a>, Option<Arc<MeshPaint>>>,
    /// The beam lattices by their object, built once however often they are placed.
    lattices: HashMap<ObjectKey<'a>, Lattice>,
    /// The triangles by their object.
    trees: HashMap<ObjectKey<'a>, Arc<TriangleTree>>,
    #[cfg(feature = "scene-parts")]
    tree_source: Option<TreeSource<'a>>,
    /// The boolean shapes by their object.
    booleans: HashMap<ObjectKey<'a>, Arc<BooleanSolid>>,
    /// The meshes made from displacement meshes, by their object.
    undisplaced: HashMap<ObjectKey<'a>, Arc<Mesh>>,
    #[cfg(feature = "scene-parts")]
    displacements: HashMap<ObjectKey<'a>, Option<Arc<Displacement>>>,
}

fn load_image(package: &ThreemfPackage, path: &PathResource) -> Option<Vec<u8>> {
    let part = package.unknown_parts.get(path);
    // Files can use the same image as texture and as thumbnail
    part.or_else(|| package.thumbnails.get(path).map(|image| &image.data))
        .cloned()
}

impl<'a> Collector<'a> {
    fn new(root: &'a Model, package: Option<&'a ThreemfPackage>) -> Self {
        Self {
            root,
            package,
            as_stored: false,
            path: Vec::new(),
            palettes: HashMap::new(),
            paints: HashMap::new(),
            lattices: HashMap::new(),
            trees: HashMap::new(),
            #[cfg(feature = "scene-parts")]
            tree_source: None,
            booleans: HashMap::new(),
            undisplaced: HashMap::new(),
            #[cfg(feature = "scene-parts")]
            displacements: HashMap::new(),
        }
    }

    /// Returns the object that a reference in the model part `from` stands for.
    fn resolve(
        &self,
        from: Part<'a>,
        path: Option<&'a PathResource>,
        id: ResourceId,
    ) -> Result<ObjectKey<'a>, Error> {
        let Some(path) = path else {
            return Ok(ObjectKey { part: from, id });
        };

        // The Production extension requires an error here
        if let Some(from) = from {
            return Err(Error::ThumbnailError(format!(
                "Model part {from} refers to an object of {path}, which only the root model may do"
            )));
        }
        let package = self.package.ok_or_else(|| {
            Error::ThumbnailError(format!(
                "Object with ID {id} is in another model part, which needs the whole package: \
                 {path}"
            ))
        })?;
        if package.sub_models.contains_key(path) {
            let part = Some(path);
            return Ok(ObjectKey { part, id });
        }
        if is_root_part(package, path) {
            return Ok(ObjectKey { part: None, id });
        }
        Err(Error::ResourceNotFound(format!(
            "Model part {path} is not in the package, or the package was read without sub models"
        )))
    }

    /// Returns the resources of a model part.
    fn resources(&self, part: Part<'a>) -> Option<&'a Resources> {
        let model = match part {
            Some(path) => self.package?.sub_models.get(path)?,
            None => self.root,
        };
        Some(&model.resources)
    }

    fn find_object(&self, key: ObjectKey<'a>) -> Result<&'a Object, Error> {
        self.resources(key.part)
            .and_then(|resources| resources.object.iter().find(|object| object.id == key.id))
            .ok_or_else(|| Error::ResourceNotFound(format!("Object with ID {key} not found")))
    }

    /// Collects an object and, recursively, its components.
    fn collect_object(
        &mut self,
        scene: &mut Scene<'a>,
        key: ObjectKey<'a>,
        role: NodeRole,
        transform: glam::Mat4,
    ) -> Result<(), Error> {
        let object = self.find_object(key)?;
        let depth = self.path.len();
        self.enter(key)?;
        scene.nodes.push(SceneNode {
            part: key.part,
            object,
            role,
            depth,
        });
        let node = scene.nodes.len();

        if let Some(mesh) = self.mesh(key, object) {
            scene.meshes.push(MeshEntry {
                mesh: mesh.clone(),
                transform,
                paint: self.paint(key, object, &mesh),
                color: None,
                node,
                #[cfg(feature = "scene-parts")]
                displacement: self.displacement(key, object),
            });

            if let Some(lattice) = &mesh.beamlattice {
                let lattice = self.lattice(key, object, &mesh, lattice)?;
                scene.lattices.push(ImplicitEntry {
                    surface: lattice.surface.clone(),
                    lattice: Some(lattice),
                    transform,
                    color: None,
                    node,
                });
            }
        }

        if let Some(shape) = object.get_boolean_shape_object() {
            if self.as_stored {
                let base = self.resolve(key.part, shape.path.as_ref(), shape.objectid)?;
                let base_transform = to_mat4(shape.transform.as_ref());
                self.collect_object(scene, base, NodeRole::Base, transform * base_transform)?;
                for boolean in &shape.booleans {
                    let operand =
                        self.resolve(key.part, boolean.path.as_ref(), boolean.objectid)?;
                    let operand_transform = to_mat4(boolean.transform.as_ref());
                    let transform = transform * operand_transform;
                    self.collect_object(scene, operand, NodeRole::Operand, transform)?;
                }
            } else {
                let solid = self.boolean(key, shape)?;
                scene.booleans.push(BooleanEntry {
                    solid,
                    transform,
                    node,
                });
                self.add_boolean_nodes(scene, key, shape, depth + 1)?;
            }
        }

        if let Some(components) = object.get_components_object() {
            for component in &components.component {
                let component_transform = to_mat4(component.transform.as_ref());
                let component_key =
                    self.resolve(key.part, component.path.as_ref(), component.objectid)?;
                let transform = transform * component_transform;
                self.collect_object(scene, component_key, NodeRole::Component, transform)?;
            }
        }

        self.path.pop();
        Ok(())
    }

    /// Adds the nodes of the base and the operands of a boolean shape. It was collected before, so its
    /// references are known to end.
    fn add_boolean_nodes(
        &self,
        scene: &mut Scene<'a>,
        key: ObjectKey<'a>,
        shape: &'a BooleanShape,
        depth: usize,
    ) -> Result<(), Error> {
        let base = self.resolve(key.part, shape.path.as_ref(), shape.objectid)?;
        let object = self.find_object(base)?;
        scene.nodes.push(SceneNode {
            part: base.part,
            object,
            role: NodeRole::Base,
            depth,
        });
        if let Some(shape) = object.get_boolean_shape_object() {
            self.add_boolean_nodes(scene, base, shape, depth + 1)?;
        }
        for boolean in &shape.booleans {
            let operand = self.resolve(key.part, boolean.path.as_ref(), boolean.objectid)?;
            scene.nodes.push(SceneNode {
                part: operand.part,
                object: self.find_object(operand)?,
                role: NodeRole::Operand,
                depth,
            });
        }
        Ok(())
    }

    /// Returns the mesh of a mesh or displacement mesh object.
    fn mesh(&mut self, key: ObjectKey<'a>, object: &'a Object) -> Option<SceneMesh<'a>> {
        if let Some(mesh) = object.get_mesh() {
            return Some(SceneMesh::Borrowed(mesh));
        }
        let displacement = object.get_displacement_mesh()?;
        if let Some(mesh) = self.undisplaced.get(&key) {
            return Some(SceneMesh::Shared(mesh.clone()));
        }
        let palette = self.palette(key.part);
        let mesh = Arc::new(undisplaced(displacement, palette.as_deref()));
        self.undisplaced.insert(key, mesh.clone());
        Some(SceneMesh::Shared(mesh))
    }

    /// Returns how a displacement mesh object is displaced.
    #[cfg(feature = "scene-parts")]
    fn displacement(
        &mut self,
        key: ObjectKey<'a>,
        object: &'a Object,
    ) -> Option<Arc<Displacement>> {
        let mesh = object.get_displacement_mesh()?;
        if let Some(displacement) = self.displacements.get(&key) {
            return displacement.clone();
        }
        let palette = self.palette(key.part);
        let package = self.package;
        let load = |path: &PathResource| load_image(package?, path);
        let paint = || MeshPaint::new(&palette?, object, &undisplaced(mesh, None)).map(Arc::new);
        let displacement = self
            .resources(key.part)
            .and_then(|resources| Displacement::new(mesh, resources, load, paint))
            .map(Arc::new);
        self.displacements.insert(key, displacement.clone());
        displacement
    }

    /// Returns the property groups of a model part.
    fn palette(&mut self, part: Part<'a>) -> Option<Arc<Palette>> {
        if let Some(palette) = self.palettes.get(&part) {
            return palette.clone();
        }

        let package = self.package;
        let load = |path: &PathResource| load_image(package?, path);
        let palette = self
            .resources(part)
            .and_then(|resources| Palette::new(resources, load))
            .map(Arc::new);
        self.palettes.insert(part, palette.clone());
        palette
    }

    /// Returns the colors of a mesh object.
    fn paint(
        &mut self,
        key: ObjectKey<'a>,
        object: &Object,
        mesh: &Mesh,
    ) -> Option<Arc<MeshPaint>> {
        if let Some(paint) = self.paints.get(&key) {
            return paint.clone();
        }
        let paint = self
            .palette(key.part)
            .and_then(|palette| MeshPaint::new(&palette, object, mesh))
            .map(Arc::new);
        self.paints.insert(key, paint.clone());
        paint
    }

    /// Returns the beam lattice of a mesh object, cut to its clipping mesh.
    fn lattice(
        &mut self,
        key: ObjectKey<'a>,
        object: &Object,
        mesh: &Mesh,
        lattice: &BeamLattice,
    ) -> Result<Lattice, Error> {
        if let Some(lattice) = self.lattices.get(&key) {
            return Ok(lattice.clone());
        }

        let palette = self
            .palette(key.part)
            .map(|palette| LatticePalette::new(&palette, object, lattice));
        let beams = Arc::new(BeamLatticeSurface::with_palette(mesh, palette)?);
        let clip = match &lattice.clippingmode {
            None | Some(ClippingMode::None) => None,
            Some(_) if self.as_stored => None,
            Some(mode) => Some(LatticeClip {
                mesh: self.clipping_mesh(key, lattice)?,
                keep_inside: *mode == ClippingMode::Inside,
            }),
        };
        let surface: Arc<dyn ImplicitSurface> = match clip.clone() {
            None => beams.clone(),
            Some(LatticeClip { mesh, keep_inside }) if keep_inside => {
                Arc::new(Clipped::inside(beams.clone(), mesh))
            }
            Some(LatticeClip { mesh, .. }) => Arc::new(Clipped::outside(beams.clone(), mesh)),
        };
        let lattice = Lattice {
            surface,
            beams,
            clip,
        };
        self.lattices.insert(key, lattice.clone());
        Ok(lattice)
    }

    /// Returns the clipping mesh of the beam lattice of the given object.
    fn clipping_mesh(
        &mut self,
        key: ObjectKey<'a>,
        lattice: &BeamLattice,
    ) -> Result<MeshDistance, Error> {
        let error = |message: String| {
            Error::ThumbnailError(format!("The beam lattice of object {key} {message}"))
        };

        let clip_id = lattice
            .clippingmesh
            .get()
            .ok_or_else(|| error("is clipped but has no clipping mesh".to_string()))?;
        let clip = ObjectKey { id: clip_id, ..key };
        if clip == key {
            return Err(error("uses its own object as clipping mesh".to_string()));
        }
        let object = self.find_object(clip)?;
        let mesh = object.get_mesh().ok_or_else(|| {
            error(format!(
                "uses object {clip_id} as clipping mesh, which is not a mesh"
            ))
        })?;
        if mesh.beamlattice.is_some() {
            return Err(error(format!(
                "uses object {clip_id} as clipping mesh, which has a beam lattice itself"
            )));
        }

        let paint = self.paint(clip, object, mesh);
        Ok(MeshDistance::from_tree(self.tree(clip, mesh)?, paint))
    }

    /// Returns the boolean shape of an object. The object is already on the path of references.
    fn boolean(
        &mut self,
        key: ObjectKey<'a>,
        shape: &'a BooleanShape,
    ) -> Result<Arc<BooleanSolid>, Error> {
        if let Some(solid) = self.booleans.get(&key) {
            return Ok(solid.clone());
        }

        let error =
            |message: String| Error::ThumbnailError(format!("The boolean shape {key} {message}"));

        let base_key = self.resolve(key.part, shape.path.as_ref(), shape.objectid)?;
        let base_object = self.find_object(base_key)?;
        let base = if let Some(shape) = base_object.get_boolean_shape_object() {
            self.enter(base_key)?;
            let solid = self.boolean(base_key, shape)?;
            self.path.pop();
            Base::Boolean(solid)
        } else if let Some(mesh) = self.mesh(base_key, base_object) {
            Base::Mesh {
                #[cfg(feature = "scene-parts")]
                displacement: self.displacement(base_key, base_object),
                triangles: self.tree(base_key, &mesh)?,
                paint: self.paint(base_key, base_object, &mesh),
                lattice: match &mesh.beamlattice {
                    Some(lattice) => Some(self.lattice(base_key, base_object, &mesh, lattice)?),
                    None => None,
                },
            }
        } else {
            return Err(error(format!(
                "uses object {base_key} as its base, which is not a mesh or a boolean shape"
            )));
        };

        let mut operands = Vec::with_capacity(shape.booleans.len());
        for boolean in &shape.booleans {
            let operand_key = self.resolve(key.part, boolean.path.as_ref(), boolean.objectid)?;
            let object = self.find_object(operand_key)?;
            let mesh = object
                .get_mesh()
                .filter(|mesh| mesh.beamlattice.is_none())
                .ok_or_else(|| {
                    error(format!(
                        "uses object {operand_key} as an operand, which is not a plain mesh"
                    ))
                })?;
            operands.push(Operand {
                triangles: self.tree(operand_key, mesh)?,
                paint: self.paint(operand_key, object, mesh),
                transform: to_mat4(boolean.transform.as_ref()),
            });
        }

        let solid = Arc::new(BooleanSolid {
            base,
            base_transform: to_mat4(shape.transform.as_ref()),
            operation: shape.operation,
            operands,
        });
        // The base may have been collected before, from another place
        if solid.depth() > MAX_NESTING {
            return Err(nested_too_deeply(key));
        }
        self.booleans.insert(key, solid.clone());
        Ok(solid)
    }

    /// Returns the triangles of a mesh object.
    fn tree(&mut self, key: ObjectKey<'a>, mesh: &Mesh) -> Result<Arc<TriangleTree>, Error> {
        if let Some(tree) = self.trees.get(&key) {
            return Ok(tree.clone());
        }
        #[cfg(feature = "scene-parts")]
        let known = self.tree_source.map(|trees| trees(mesh)).transpose()?;
        #[cfg(not(feature = "scene-parts"))]
        let known = None;
        let tree = match known {
            Some(tree) => tree,
            None => Arc::new(TriangleTree::new(mesh)?),
        };
        self.trees.insert(key, tree.clone());
        Ok(tree)
    }

    /// Adds an object to the current path of references, unless it is already on it.
    fn enter(&mut self, key: ObjectKey<'a>) -> Result<(), Error> {
        if self.path.contains(&key) {
            return Err(Error::ThumbnailError(format!(
                "Object with ID {key} refers back to itself"
            )));
        }
        if self.path.len() >= MAX_NESTING {
            return Err(nested_too_deeply(key));
        }
        self.path.push(key);
        Ok(())
    }
}

/// Returns true if the path is the one of the root model.
pub fn is_root_part(package: &ThreemfPackage, path: &PathResource) -> bool {
    package
        .relationships
        .iter()
        .filter(|(file, _)| file.as_str() == "/_rels/.rels")
        .flat_map(|(_, relationships)| &relationships.relationships)
        .any(|relationship| {
            relationship.relationship_type == RelationshipType::Model
                && relationship.target == *path
        })
}

fn nested_too_deeply(key: ObjectKey<'_>) -> Error {
    Error::ThumbnailError(format!("Object with ID {key} is nested too deeply"))
}

/// Converts a 3MF transform to a matrix; no transform is the identity.
pub fn to_mat4(transform: Option<&Transform>) -> glam::Mat4 {
    let Some(Transform(t)) = transform else {
        return glam::Mat4::IDENTITY;
    };
    let column = |i: usize, w: f32| [t[i] as f32, t[i + 1] as f32, t[i + 2] as f32, w];
    glam::Mat4::from_cols_array_2d(&[
        column(0, 0.0),
        column(3, 0.0),
        column(6, 0.0),
        column(9, 1.0),
    ])
}

/// Returns a vertex of the mesh, or an error if the index is out of range.
pub fn vertex_position(mesh: &Mesh, index: u32) -> Result<glam::Vec3, Error> {
    let vertex = mesh.vertices.vertex.get(index as usize).ok_or_else(|| {
        Error::ThumbnailError(format!(
            "Vertex index {index} is out of range: the mesh has {} vertices",
            mesh.vertices.vertex.len()
        ))
    })?;
    Ok(glam::Vec3::new(
        vertex.x.value() as f32,
        vertex.y.value() as f32,
        vertex.z.value() as f32,
    ))
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use pretty_assertions::assert_eq;
    use threemf2::model::builder::{ModelBuilder, ObjectId};
    use threemf2::model::domain::boolean::BooleanOperation;
    use threemf2::model::domain::model::Unit;
    use threemf2::package::builder::ThreemfPackageBuilder;

    use super::*;
    use crate::test_util::{cuboid, translation};
    use crate::{ThumbnailConfig, ThumbnailGenerator};

    const OTHER: &str = "/3D/other.model";
    const ROOT: &str = "/3D/3Dmodel.model";
    /// Paths need the Production extension, which needs an UUID everywhere.
    const UUID: &str = "3b2a5a4e-6c0f-4d5e-9a43-5d1c0e8f7a10";

    fn part(is_root: bool) -> ModelBuilder {
        let mut model = ModelBuilder::new(Unit::Millimeter, is_root);
        model.make_production_extension_required().unwrap();
        model
    }

    /// Finishes a root model that builds objects, each in the given model part.
    fn build_root(mut root: ModelBuilder, items: &[(ObjectId, Option<&str>)]) -> Model {
        root.add_build(Some(UUID.into())).unwrap();
        for (object, path) in items {
            root.add_build_item_advanced(*object, |item| {
                item.uuid(UUID);
                if let Some(path) = path {
                    item.path(path)?;
                }
                Ok(())
            })
            .unwrap();
        }
        root.build().unwrap()
    }

    fn package(root: Model, other: ModelBuilder) -> ThreemfPackage {
        let mut package = ThreemfPackageBuilder::new();
        package.set_root_model(root);
        package.add_model(OTHER, other.build().unwrap()).unwrap();
        package.build().unwrap()
    }

    fn add_cube(model: &mut ModelBuilder, size: f64) -> ObjectId {
        model
            .add_mesh_object(|object| {
                object.uuid(UUID);
                cuboid([0.0; 3], [size; 3]).add_to(object);
                Ok(())
            })
            .unwrap()
    }

    fn add_components(model: &mut ModelBuilder, parts: &[(ObjectId, Option<&str>)]) -> ObjectId {
        model
            .add_components_object(|object| {
                object.uuid(UUID);
                for (part, path) in parts {
                    object.add_component_advanced(*part, |component| {
                        component
                            .uuid(UUID)
                            .transform(&translation(1.0, 2.0, 3.0).to_column_major_matrix());
                        if let Some(path) = path {
                            component.path(path)?;
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            })
            .unwrap()
    }

    /// The length of the first edge along x tells the cubes apart.
    fn sizes(scene: &Scene) -> Vec<f64> {
        let size = |entry: &MeshEntry| entry.mesh.vertices.vertex[1].x.value();
        scene.meshes.iter().map(size).collect()
    }

    #[test]
    fn test_copies_of_a_mesh_are_grouped() {
        let [a, b, same_as_a] = [1.0, 2.0, 1.0].map(|size| cuboid([0.0; 3], [size; 3]).mesh());
        let shift = |x| Some(translation(x, 0.0, 0.0));
        let scene = Scene::new()
            .with_mesh(&a, None)
            .with_mesh(&b, shift(1.0).as_ref())
            .with_mesh(&a, shift(2.0).as_ref())
            .with_mesh(&same_as_a, shift(3.0).as_ref());

        let copies: Vec<(*const Mesh, Vec<f32>)> = scene
            .mesh_copies()
            .into_iter()
            .map(|(mesh, entries)| {
                let x = |entry: &&MeshEntry| entry.transform.w_axis.x;
                (std::ptr::from_ref(mesh), entries.iter().map(x).collect())
            })
            .collect();
        let expected: [(*const Mesh, Vec<f32>); 3] = [
            (&a, vec![0.0, 2.0]),
            (&b, vec![1.0]),
            (&same_as_a, vec![3.0]),
        ];
        assert_eq!(copies, expected);
    }

    fn error(result: Result<Scene, Error>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn test_same_ids_in_different_model_parts() {
        let mut root = part(true);
        let cube = add_cube(&mut root, 10.0);
        let parts = [(cube, None), (cube, Some(OTHER)), (cube, Some(ROOT))];
        let components = add_components(&mut root, &parts);

        // The components of the other part refer to objects of the same part
        let mut other = part(false);
        assert_eq!(add_cube(&mut other, 20.0), cube);
        assert_eq!(add_components(&mut other, &[(cube, None)]), components);

        let items = [
            (cube, None),
            (cube, Some(OTHER)),
            (components, None),
            (components, Some(OTHER)),
        ];
        let package = package(build_root(root, &items), other);
        let scene = Scene::from_package(&package).unwrap();
        assert_eq!(sizes(&scene), [10.0, 20.0, 10.0, 20.0, 10.0, 20.0]);
    }

    #[test]
    fn test_boolean_shape_of_other_model_parts() {
        let mut root = part(true);
        let cube = add_cube(&mut root, 10.0);
        let shape = root
            .add_booleanshape_object(|shape| {
                shape.uuid(UUID);
                shape
                    .base_object(cube, BooleanOperation::Union)
                    .add_boolean_advanced(cube, |operand| {
                        operand.path(OTHER)?;
                        Ok(())
                    })?;
                Ok(())
            })
            .unwrap();
        let mut other = part(false);
        add_cube(&mut other, 20.0);

        let package = package(build_root(root, &[(shape, None)]), other);
        let scene = Scene::from_package(&package).unwrap();
        let bounds = scene.booleans[0].solid.bounding_box(&glam::Mat4::IDENTITY);
        assert_eq!(bounds.delta(), glam::Vec3::splat(20.0));
    }

    #[test]
    fn test_invalid_references_to_model_parts_are_errors() {
        let mut other = part(false);
        let cube = add_cube(&mut other, 1.0);
        let components = add_components(&mut other, &[(cube, Some(ROOT))]);

        let root = |id| {
            let mut root = part(true);
            add_cube(&mut root, 1.0);
            build_root(root, &[(id, Some(OTHER))])
        };
        assert!(error(Scene::from_model(&root(cube))).contains("another model part"));

        let mut package = package(root(cube), other);
        assert!(Scene::from_package(&package).is_ok());
        package.root = root(ObjectId(9));
        assert!(error(Scene::from_package(&package)).contains("ID 9 of /3D/other.model not found"));
        package.root = root(components);
        assert!(error(Scene::from_package(&package)).contains("only the root model"));
        // As after reading a package without its sub models
        package.sub_models.clear();
        assert!(error(Scene::from_package(&package)).contains("not in the package"));
    }

    /// The same objects, once in one file and once split up, look the same
    #[test]
    fn test_split_files_match_whole_files() {
        let render = |name: &str| {
            let file = File::open(format!("../threemf2/tests/data/{name}.3mf")).unwrap();
            let package = ThreemfPackage::from_reader(file, true).unwrap();
            let config = ThumbnailConfig::default().with_camera_angles(-135.0, 30.0);
            let scene = Scene::from_package(&package).unwrap();
            let (colors, _) = ThumbnailGenerator::new(config)
                .render_buffers(&scene)
                .unwrap();
            colors.raw().to_vec()
        };

        for name in ["mesh-composedpart", "mesh-composedpart-beamlattice"] {
            let whole = render(name);
            let split = render(&format!("{name}-separate-model-files"));
            let different = whole.iter().zip(&split).filter(|(a, b)| a != b).count();
            assert!(different < whole.len() / 100, "{name}: {different}");
        }
    }
}
