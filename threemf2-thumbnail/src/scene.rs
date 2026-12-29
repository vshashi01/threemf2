use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use threemf2::model::domain::beamlattice::{BeamLattice, ClippingMode};
use threemf2::model::domain::boolean::BooleanShape;
use threemf2::model::domain::mesh::Mesh;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectKind};
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::package::Error;

use crate::beam_lattice::BeamLatticeSurface;
use crate::boolean::{Base, BooleanSolid, Operand};
use crate::clipped::Clipped;
use crate::implicit::ImplicitSurface;
use crate::rgba::Rgba;
use crate::triangles::{MeshDistance, TriangleTree};

/// Most objects that may be nested in each other. Files with more are damaged or malicious, and could
/// use up the stack.
const MAX_NESTING: usize = 256;

/// A mesh placed in a [`Scene`].
#[derive(Debug, Clone)]
pub(crate) struct MeshEntry<'a> {
    pub mesh: &'a Mesh,
    pub transform: glam::Mat4,
    /// `None` uses the mesh color of the configuration.
    pub color: Option<Rgba>,
}

/// An implicit surface placed in a [`Scene`].
#[derive(Clone)]
pub(crate) struct ImplicitEntry<'a> {
    pub surface: Arc<dyn ImplicitSurface + 'a>,
    pub transform: glam::Mat4,
    /// `None` uses a color of the configuration.
    pub color: Option<Rgba>,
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
pub(crate) struct BooleanEntry {
    pub solid: Arc<BooleanSolid>,
    pub transform: glam::Mat4,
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
/// Build it from a model with [`Scene::from_model`], or start from an empty scene with
/// [`Scene::new`]. A transform of `None` leaves the object where it is.
#[derive(Debug, Default)]
pub struct Scene<'a> {
    pub(crate) meshes: Vec<MeshEntry<'a>>,
    pub(crate) booleans: Vec<BooleanEntry>,
    /// Drawn with the beam lattice color unless they have their own.
    pub(crate) lattices: Vec<ImplicitEntry<'a>>,
    pub(crate) implicits: Vec<ImplicitEntry<'a>>,
}

impl<'a> Scene<'a> {
    /// Creates an empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a scene with everything the build items of the model refer to.
    pub fn from_model(model: &'a Model) -> Result<Self, Error> {
        let mut scene = Self::new();
        let mut collector = Collector {
            resources: &model.resources,
            path: Vec::new(),
            lattices: HashMap::new(),
            trees: HashMap::new(),
            booleans: HashMap::new(),
        };

        for item in &model.build.item {
            let transform = to_mat4(item.transform.as_ref());
            collector.collect_object(&mut scene, item.objectid, transform)?;
        }

        Ok(scene)
    }

    /// Adds a mesh, drawn with the mesh color of the configuration.
    ///
    /// Only the triangles are added. To add its beam lattice as well, pass a
    /// [`BeamLatticeSurface`] to [`Self::with_colored_implicit`].
    pub fn with_mesh(mut self, mesh: &'a Mesh, transform: Option<&Transform>) -> Self {
        self.meshes.push(MeshEntry {
            mesh,
            transform: to_mat4(transform),
            color: None,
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
            mesh,
            transform: to_mat4(transform),
            color: Some(color),
        });
        self
    }

    /// Adds an implicit surface, drawn with the mesh color of the configuration.
    ///
    /// Takes the surface itself or a reference to it.
    pub fn with_implicit(
        self,
        surface: impl ImplicitSurface + 'a,
        transform: Option<&Transform>,
    ) -> Self {
        self.add_implicit(Arc::new(surface), transform, None)
    }

    /// Adds an implicit surface with its own color.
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
            transform: to_mat4(transform),
            color,
        });
        self
    }

    /// Returns true if there is nothing in the scene.
    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
            && self.booleans.is_empty()
            && self.lattices.is_empty()
            && self.implicits.is_empty()
    }
}

/// Collects the objects of a model into a [`Scene`].
struct Collector<'a> {
    resources: &'a Resources,
    /// The objects being collected, from the build item down, to find loops of references.
    path: Vec<ResourceId>,
    /// The beam lattices by the id of their object, built once however often they are placed.
    lattices: HashMap<ResourceId, Arc<dyn ImplicitSurface>>,
    /// The triangles by the id of their object.
    trees: HashMap<ResourceId, Arc<TriangleTree>>,
    /// The boolean shapes by the id of their object.
    booleans: HashMap<ResourceId, Arc<BooleanSolid>>,
}

impl<'a> Collector<'a> {
    fn find_object(&self, id: ResourceId) -> Result<&'a Object, Error> {
        find_object(self.resources, id)
    }

    /// Collects an object and, recursively, its components.
    fn collect_object(
        &mut self,
        scene: &mut Scene<'a>,
        id: ResourceId,
        transform: glam::Mat4,
    ) -> Result<(), Error> {
        let object = self.find_object(id)?;
        self.enter(id)?;

        if let Some(mesh) = object.get_mesh() {
            scene.meshes.push(MeshEntry {
                mesh,
                transform,
                color: None,
            });

            if let Some(lattice) = &mesh.beamlattice {
                let surface = self.lattice(id, mesh, lattice)?;
                scene.lattices.push(ImplicitEntry {
                    surface,
                    transform,
                    color: None,
                });
            }
        }

        if let Some(shape) = object.get_boolean_shape_object() {
            let solid = self.boolean(id, shape)?;
            scene.booleans.push(BooleanEntry { solid, transform });
        }

        if let Some(components) = object.get_components_object() {
            for component in &components.component {
                let component_transform = to_mat4(component.transform.as_ref());
                self.collect_object(scene, component.objectid, transform * component_transform)?;
            }
        }

        self.path.pop();
        Ok(())
    }

    /// Returns the beam lattice of a mesh object, cut to its clipping mesh.
    fn lattice(
        &mut self,
        id: ResourceId,
        mesh: &Mesh,
        lattice: &BeamLattice,
    ) -> Result<Arc<dyn ImplicitSurface>, Error> {
        if let Some(surface) = self.lattices.get(&id) {
            return Ok(surface.clone());
        }

        let surface = BeamLatticeSurface::new(mesh)?;
        let surface: Arc<dyn ImplicitSurface> = match lattice.clippingmode {
            None | Some(ClippingMode::None) => Arc::new(surface),
            Some(ClippingMode::Inside) => {
                Arc::new(Clipped::inside(surface, self.clipping_mesh(id, lattice)?))
            }
            Some(ClippingMode::Outside) => {
                Arc::new(Clipped::outside(surface, self.clipping_mesh(id, lattice)?))
            }
        };
        self.lattices.insert(id, surface.clone());
        Ok(surface)
    }

    /// Returns the clipping mesh of the beam lattice of the object with the given id.
    fn clipping_mesh(
        &mut self,
        id: ResourceId,
        lattice: &BeamLattice,
    ) -> Result<MeshDistance, Error> {
        let error = |message: String| {
            Error::ThumbnailError(format!("The beam lattice of object {id} {message}"))
        };

        let clip_id = lattice
            .clippingmesh
            .get()
            .ok_or_else(|| error("is clipped but has no clipping mesh".to_string()))?;
        if clip_id == id {
            return Err(error("uses its own object as clipping mesh".to_string()));
        }
        let mesh = self.find_object(clip_id)?.get_mesh().ok_or_else(|| {
            error(format!(
                "uses object {clip_id} as clipping mesh, which is not a mesh"
            ))
        })?;
        if mesh.beamlattice.is_some() {
            return Err(error(format!(
                "uses object {clip_id} as clipping mesh, which has a beam lattice itself"
            )));
        }

        Ok(MeshDistance::from_tree(self.tree(clip_id, mesh)?))
    }

    /// Returns the boolean shape of an object. The object is already on the path of references.
    fn boolean(
        &mut self,
        id: ResourceId,
        shape: &BooleanShape,
    ) -> Result<Arc<BooleanSolid>, Error> {
        if let Some(solid) = self.booleans.get(&id) {
            return Ok(solid.clone());
        }

        let error =
            |message: String| Error::ThumbnailError(format!("The boolean shape {id} {message}"));
        let in_this_file = |path: &Option<PathResource>| match path {
            Some(path) => Err(error(format!(
                "uses an object of another model file, which is not supported: {}",
                path.as_str()
            ))),
            None => Ok(()),
        };

        in_this_file(&shape.path)?;
        let base_id = shape.objectid;
        let base = match &self.find_object(base_id)?.kind {
            Some(ObjectKind::Mesh(mesh)) => Base::Mesh {
                triangles: self.tree(base_id, mesh)?,
                lattice: match &mesh.beamlattice {
                    Some(lattice) => Some(self.lattice(base_id, mesh, lattice)?),
                    None => None,
                },
            },
            Some(ObjectKind::BooleanShape(shape)) => {
                self.enter(base_id)?;
                let solid = self.boolean(base_id, shape)?;
                self.path.pop();
                Base::Boolean(solid)
            }
            _ => {
                return Err(error(format!(
                    "uses object {base_id} as its base, which is not a mesh or a boolean shape"
                )));
            }
        };

        let mut operands = Vec::with_capacity(shape.booleans.len());
        for boolean in &shape.booleans {
            in_this_file(&boolean.path)?;
            let operand_id = boolean.objectid;
            let mesh = self
                .find_object(operand_id)?
                .get_mesh()
                .filter(|mesh| mesh.beamlattice.is_none())
                .ok_or_else(|| {
                    error(format!(
                        "uses object {operand_id} as an operand, which is not a plain mesh"
                    ))
                })?;
            operands.push(Operand {
                triangles: self.tree(operand_id, mesh)?,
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
            return Err(nested_too_deeply(id));
        }
        self.booleans.insert(id, solid.clone());
        Ok(solid)
    }

    /// Returns the triangles of a mesh object.
    fn tree(&mut self, id: ResourceId, mesh: &Mesh) -> Result<Arc<TriangleTree>, Error> {
        if let Some(tree) = self.trees.get(&id) {
            return Ok(tree.clone());
        }
        let tree = Arc::new(TriangleTree::new(mesh)?);
        self.trees.insert(id, tree.clone());
        Ok(tree)
    }

    /// Adds an object to the current path of references, unless it is already on it.
    fn enter(&mut self, id: ResourceId) -> Result<(), Error> {
        if self.path.contains(&id) {
            return Err(Error::ThumbnailError(format!(
                "Object with ID {id} refers back to itself"
            )));
        }
        if self.path.len() >= MAX_NESTING {
            return Err(nested_too_deeply(id));
        }
        self.path.push(id);
        Ok(())
    }
}

fn nested_too_deeply(id: ResourceId) -> Error {
    Error::ThumbnailError(format!("Object with ID {id} is nested too deeply"))
}

fn find_object(resources: &Resources, id: ResourceId) -> Result<&Object, Error> {
    resources
        .object
        .iter()
        .find(|o| o.id == id)
        .ok_or_else(|| Error::ResourceNotFound(format!("Object with ID {id} not found")))
}

/// Converts a 3MF transform to a matrix; no transform is the identity.
pub(crate) fn to_mat4(transform: Option<&Transform>) -> glam::Mat4 {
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
pub(crate) fn vertex_position(mesh: &Mesh, index: u32) -> Result<glam::Vec3, Error> {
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
