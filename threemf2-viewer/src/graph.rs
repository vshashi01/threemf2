//! Everything in a file as nodes, with a link for every reference between them.

use std::collections::{BTreeSet, HashMap};

use threemf2::model::domain::beamlattice::BeamLattice;
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::Object;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{Color, PathResource, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::parts::is_root_part;

use crate::ObjectInfo;

/// How many colors and places are listed at most, as there can be very many.
const MAX_LISTED: usize = 12;

/// What a node stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphNodeKind {
    /// The build of the root model, which is always the first node.
    Build,
    Object,
    /// Base or composite materials, colors, texture coordinates or multi-properties.
    Colors,
    /// The settings of a texture or displacement image, or a group for displacements.
    Image,
    Slices,
    Toolpath,
    /// A file in the package, such as an image.
    File,
    /// Something that is used, but not there.
    Missing,
}

/// Something in a file that others can use.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub kind: GraphNodeKind,
    /// The path of the model part it is in, or `None` for the root model.
    pub part: Option<PathResource>,
    /// Only unique within the model part. The build and files have none.
    pub id: Option<ResourceId>,
    pub name: String,
    /// What it is, more exactly than `kind`.
    pub description: String,
    /// The names and values of what else is known about it.
    pub details: Vec<(String, String)>,
    /// The first of its colors.
    pub colors: Vec<Color>,
    /// The position in [`list_objects`](crate::list_objects) if it is an object.
    pub object: Option<usize>,
}

/// Where an object is placed in its user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkPlace {
    /// In the unit of the file.
    pub position: [f64; 3],
    pub is_turned_or_scaled: bool,
}

/// A node uses another one.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphLink {
    /// The position of the node that is used.
    pub source: usize,
    /// The position of the node that uses it.
    pub user: usize,
    /// What it is used for, such as `component` or `clipping mesh`.
    pub role: &'static str,
    /// How often it is used this way.
    pub count: usize,
    /// Where the first ones are placed.
    pub places: Vec<LinkPlace>,
    /// Leads back to a node that uses this one, which is not allowed. Without these links, there are no circles.
    pub is_circular: bool,
}

/// The nodes and links of a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub links: Vec<GraphLink>,
}

impl Graph {
    /// Collects everything in all model parts of a package, also what the build does not use.
    pub fn new(package: &ThreemfPackage) -> Self {
        let mut parts: Vec<(&PathResource, &Model)> = package.sub_models.iter().collect();
        parts.sort_by_key(|(path, _)| path.to_string());
        let models: Vec<Part> = std::iter::once((None, &package.root))
            .chain(parts.iter().map(|(path, model)| (Some(*path), *model)))
            .collect();

        let mut builder = Builder {
            package,
            graph: Self::default(),
            objects: 0,
            resources: HashMap::new(),
            files: HashMap::new(),
            links: HashMap::new(),
        };
        builder.graph.nodes.push(GraphNode {
            details: vec![("Items".into(), package.root.build.item.len().to_string())],
            ..node(GraphNodeKind::Build, "Build", "what is made")
        });
        // Links can go to something that comes later
        for part in &models {
            builder.add_nodes(*part);
        }
        builder.link_build();
        for part in &models {
            builder.link_resources(*part);
        }
        let mut graph = builder.graph;
        graph.mark_circles();
        graph
    }

    fn mark_circles(&mut self) {
        let mut outgoing = vec![Vec::new(); self.nodes.len()];
        for (i, link) in self.links.iter().enumerate() {
            outgoing[link.user].push(i);
        }
        #[derive(Clone, Copy, PartialEq)]
        enum State {
            New,
            Open,
            Done,
        }
        let mut states = vec![State::New; self.nodes.len()];
        // Not recursive, as the file decides how deep this goes
        for start in 0..self.nodes.len() {
            if states[start] != State::New {
                continue;
            }
            states[start] = State::Open;
            let mut path = vec![(start, 0)];
            while let Some((node, next)) = path.last_mut() {
                let Some(link) = outgoing[*node].get(*next) else {
                    states[*node] = State::Done;
                    path.pop();
                    continue;
                };
                *next += 1;
                let link = &mut self.links[*link];
                match states[link.source] {
                    State::New => {
                        states[link.source] = State::Open;
                        path.push((link.source, 0));
                    }
                    State::Open => link.is_circular = true,
                    State::Done => {}
                }
            }
        }
    }
}

type Part<'a> = (Option<&'a PathResource>, &'a Model);

fn node(kind: GraphNodeKind, name: impl ToString, description: impl ToString) -> GraphNode {
    GraphNode {
        kind,
        part: None,
        id: None,
        name: name.to_string(),
        description: description.to_string(),
        details: Vec::new(),
        colors: Vec::new(),
        object: None,
    }
}

struct Builder<'a> {
    package: &'a ThreemfPackage,
    graph: Graph,
    /// How many objects there are so far.
    objects: usize,
    /// The nodes by model part and id.
    resources: HashMap<(Option<PathResource>, ResourceId), usize>,
    files: HashMap<PathResource, usize>,
    /// The links by source, user and role.
    links: HashMap<(usize, usize, &'static str), usize>,
}

impl<'a> Builder<'a> {
    fn add_nodes(&mut self, (part, model): Part<'a>) {
        let resources = &model.resources;
        let count = |name: &str, count: usize| (name.to_string(), count.to_string());

        for object in &resources.object {
            let info = ObjectInfo::new(part, object);
            let operation = match info.operation {
                Some(BooleanOperation::Union) => ", union",
                Some(BooleanOperation::Difference) => ", difference",
                Some(BooleanOperation::Intersection) => ", intersection",
                None => "",
            };
            let mut details = Vec::new();
            let counts = info.counts;
            for (name, number) in [
                ("Beams", counts.beams),
                ("Balls", counts.balls),
                ("Triangles", counts.triangles),
                ("Vertices", counts.vertices),
            ] {
                if number > 0 {
                    details.push(count(name, number));
                }
            }
            let part_number = info.part_number.clone();
            details.extend(part_number.map(|number| ("Part number".into(), number)));
            let description = format!("{}{operation}", info.kind_text());
            let name = info.name.unwrap_or(format!("Object {}", info.id));
            let object = GraphNode {
                details,
                object: Some(self.objects),
                ..node(GraphNodeKind::Object, name, description)
            };
            self.add(part, info.id, object);
            self.objects += 1;
        }

        for group in &resources.basematerials {
            let names: Vec<_> = group
                .base
                .iter()
                .map(|base| base.name.to_string())
                .collect();
            let colors = group.base.iter().take(MAX_LISTED);
            let materials = GraphNode {
                colors: colors
                    .filter_map(|base| Color::from_hex(base.displaycolor.trim()))
                    .collect(),
                details: vec![count("Materials", names.len())],
                ..node(
                    GraphNodeKind::Colors,
                    list_names(&names, "Materials"),
                    "base materials",
                )
            };
            self.add(part, group.id, materials);
        }
        for group in &resources.colorgroup {
            let colors = group.color.iter().take(MAX_LISTED);
            let colors = GraphNode {
                colors: colors.map(|color| color.color).collect(),
                details: vec![count("Colors", group.color.len())],
                ..node(
                    GraphNodeKind::Colors,
                    format!("Colors {}", group.id),
                    "color group",
                )
            };
            self.add(part, group.id, colors);
        }
        let groups = [
            resources
                .texture2dgroup
                .iter()
                .map(|group| {
                    (
                        group.id,
                        group.tex2coord.len(),
                        "Texture group",
                        "texture coordinates",
                    )
                })
                .collect::<Vec<_>>(),
            resources
                .compositematerials
                .iter()
                .map(|group| {
                    (
                        group.id,
                        group.composite.len(),
                        "Mixture",
                        "composite materials",
                    )
                })
                .collect(),
            resources
                .multiproperties
                .iter()
                .map(|group| (group.id, group.multi.len(), "Layers", "multi-properties"))
                .collect(),
        ];
        for (id, entries, name, description) in groups.into_iter().flatten() {
            let group = GraphNode {
                details: vec![count("Entries", entries)],
                ..node(GraphNodeKind::Colors, format!("{name} {id}"), description)
            };
            self.add(part, id, group);
        }

        for texture in &resources.texture2d {
            let name = format!("Texture {}", texture.id);
            self.add(
                part,
                texture.id,
                node(GraphNodeKind::Image, name, "texture"),
            );
        }
        for image in &resources.displacement2d {
            let name = format!("Displacement {}", image.id);
            let image_node = node(GraphNodeKind::Image, name, "displacement image");
            self.add(part, image.id, image_node);
        }
        for group in &resources.normvectorgroup {
            let vectors = GraphNode {
                details: vec![count("Vectors", group.normvector.len())],
                ..node(
                    GraphNodeKind::Image,
                    format!("Directions {}", group.id),
                    "displacement directions",
                )
            };
            self.add(part, group.id, vectors);
        }
        for group in &resources.disp2dgroup {
            let coordinates = GraphNode {
                details: vec![count("Entries", group.disp2dcoord.len())],
                ..node(
                    GraphNodeKind::Image,
                    format!("Displacement group {}", group.id),
                    "displacement coordinates",
                )
            };
            self.add(part, group.id, coordinates);
        }
        for stack in &resources.slicestack {
            let slices = GraphNode {
                details: vec![count("Slices", stack.slice.len())],
                ..node(
                    GraphNodeKind::Slices,
                    format!("Slices {}", stack.id),
                    "slice stack",
                )
            };
            self.add(part, stack.id, slices);
        }
        for toolpath in &resources.toolpathresource {
            let layers = toolpath.toolpathlayers.as_ref();
            let layers = layers.map_or(0, |layers| layers.toolpathlayer.len());
            let toolpath_node = GraphNode {
                details: vec![count("Layers", layers)],
                ..node(
                    GraphNodeKind::Toolpath,
                    format!("Toolpath {}", toolpath.id),
                    "toolpath",
                )
            };
            self.add(part, toolpath.id, toolpath_node);
        }
    }

    fn add(&mut self, part: Option<&PathResource>, id: ResourceId, node: GraphNode) -> usize {
        let index = self.graph.nodes.len();
        self.graph.nodes.push(GraphNode {
            part: part.cloned(),
            id: Some(id),
            ..node
        });
        // Ids that are used twice are not allowed. The first one counts, as when the file is drawn
        self.resources.entry((part.cloned(), id)).or_insert(index);
        index
    }

    /// Returns the node with an id, or a new one that stands for what is missing.
    fn find(&mut self, part: Option<&PathResource>, id: ResourceId) -> usize {
        let known = self.resources.get(&(part.cloned(), id));
        known.copied().unwrap_or_else(|| {
            let missing = node(GraphNodeKind::Missing, format!("Id {id}"), "missing");
            self.add(part, id, missing)
        })
    }

    /// Returns the node of an object or slice stack that can be in another model part.
    fn find_in(
        &mut self,
        part: Option<&PathResource>,
        path: Option<&PathResource>,
        id: ResourceId,
    ) -> usize {
        match path {
            None => self.find(part, id),
            Some(path) if self.package.sub_models.contains_key(path) => self.find(Some(path), id),
            Some(path) if is_root_part(self.package, path) => self.find(None, id),
            Some(path) => self.find(Some(path), id),
        }
    }

    fn find_file(&mut self, path: &PathResource) -> usize {
        if let Some(index) = self.files.get(path) {
            return *index;
        }
        let package = self.package;
        let bytes = package.unknown_parts.get(path).map(Vec::len);
        let is_there = bytes.is_some() || package.thumbnails.contains_key(path);
        let path_text = path.to_string();
        let name = path_text.rsplit('/').next().unwrap_or(&path_text);
        let mut file = if is_there {
            node(GraphNodeKind::File, name, "file")
        } else {
            node(GraphNodeKind::Missing, name, "missing file")
        };
        file.details.push(("Path".into(), path_text.clone()));
        if let Some(bytes) = bytes {
            let size = format!("{:.1} kB", bytes as f64 / 1000.0);
            file.details.push(("Size".into(), size));
        }
        let index = self.graph.nodes.len();
        self.graph.nodes.push(file);
        self.files.insert(path.clone(), index);
        index
    }

    /// Adds a link, or counts it if there is the same one already.
    fn link(&mut self, source: usize, user: usize, role: &'static str, place: Option<LinkPlace>) {
        let links = &mut self.graph.links;
        let index = *self.links.entry((source, user, role)).or_insert_with(|| {
            links.push(GraphLink {
                source,
                user,
                role,
                count: 0,
                places: Vec::new(),
                is_circular: false,
            });
            links.len() - 1
        });
        let link = &mut links[index];
        link.count += 1;
        if link.places.len() < MAX_LISTED {
            link.places.extend(place);
        }
    }

    fn link_build(&mut self) {
        let build = &self.package.root.build;
        for item in &build.item {
            let object = self.find_in(None, item.path.as_ref(), item.objectid);
            self.link(object, 0, "item", Some(place(item.transform.as_ref())));
        }
        if let Some(id) = build.toolpathid.get() {
            let toolpath = self.find(None, id);
            self.link(toolpath, 0, "toolpath", None);
        }
    }

    fn link_resources(&mut self, (part, model): Part<'a>) {
        let resources = &model.resources;
        for object in &resources.object {
            self.link_object(part, object);
        }
        for group in &resources.compositematerials {
            let user = self.find(part, group.id);
            let materials = self.find(part, group.matid);
            self.link(materials, user, "materials", None);
        }
        for group in &resources.multiproperties {
            let user = self.find(part, group.id);
            for pid in group.pids.iter() {
                let layer = self.find(part, *pid);
                self.link(layer, user, "layer", None);
            }
        }
        for group in &resources.texture2dgroup {
            let user = self.find(part, group.id);
            let texture = self.find(part, group.texid);
            self.link(texture, user, "texture", None);
        }
        for group in &resources.disp2dgroup {
            let user = self.find(part, group.id);
            let image = self.find(part, group.dispid);
            self.link(image, user, "displacement image", None);
            let directions = self.find(part, group.nid);
            self.link(directions, user, "directions", None);
        }
        let textures = resources.texture2d.iter().map(|t| (t.id, &t.path));
        let images = resources.displacement2d.iter().map(|i| (i.id, &i.path));
        for (id, path) in textures.chain(images) {
            let user = self.find(part, id);
            let file = self.find_file(path);
            self.link(file, user, "image", None);
        }
        for stack in &resources.slicestack {
            let user = self.find(part, stack.id);
            for other in &stack.sliceref {
                let slices = self.find_in(part, Some(&other.slicepath), other.slicestackid);
                self.link(slices, user, "slices", None);
            }
        }
    }

    fn link_object(&mut self, part: Option<&PathResource>, object: &Object) {
        let user = self.find(part, object.id);
        if let Some(id) = object.slicestackid.get() {
            let slices = self.find_in(part, object.slicepath.as_ref(), id);
            self.link(slices, user, "slices", None);
        }
        if let Some(components) = object.get_components_object() {
            for component in &components.component {
                let used = self.find_in(part, component.path.as_ref(), component.objectid);
                let place = place(component.transform.as_ref());
                self.link(used, user, "component", Some(place));
            }
        }
        if let Some(shape) = object.get_boolean_shape_object() {
            let base = self.find_in(part, shape.path.as_ref(), shape.objectid);
            let base_place = place(shape.transform.as_ref());
            self.link(base, user, "base", Some(base_place));
            for operand in &shape.booleans {
                let used = self.find_in(part, operand.path.as_ref(), operand.objectid);
                let place = place(operand.transform.as_ref());
                self.link(used, user, "operand", Some(place));
            }
        }

        // Every group only once, however many triangles use it
        let mut colors = BTreeSet::from_iter(object.pid.get());
        let mut displacements = BTreeSet::new();
        let mut lattice = None;
        if let Some(mesh) = object.get_mesh() {
            let triangles = mesh.triangles.triangle.iter();
            colors.extend(triangles.filter_map(|triangle| triangle.pid.get()));
            lattice = mesh.beamlattice.as_ref();
        } else if let Some(mesh) = object.get_displacement_mesh() {
            displacements.extend(mesh.triangles.did.get());
            for triangle in &mesh.triangles.triangle {
                colors.extend(triangle.pid.get());
                displacements.extend(triangle.did.get());
            }
            lattice = mesh.beamlattice.as_ref();
        }
        if let Some(lattice) = lattice {
            self.link_lattice(part, user, lattice, &mut colors);
        }
        for (ids, role) in [(colors, "colors"), (displacements, "displacement")] {
            for id in ids {
                let used = self.find(part, id);
                self.link(used, user, role, None);
            }
        }
    }

    fn link_lattice(
        &mut self,
        part: Option<&PathResource>,
        user: usize,
        lattice: &BeamLattice,
        colors: &mut BTreeSet<ResourceId>,
    ) {
        colors.extend(lattice.pid.get());
        colors.extend(lattice.beams.beam.iter().filter_map(|beam| beam.pid.get()));
        let balls = lattice.balls.iter().flat_map(|balls| &balls.ball);
        colors.extend(balls.filter_map(|ball| ball.pid.get()));
        for (id, role) in [
            (lattice.clippingmesh.get(), "clipping mesh"),
            (lattice.representationmesh.get(), "representation mesh"),
        ] {
            if let Some(id) = id {
                let mesh = self.find(part, id);
                self.link(mesh, user, role, None);
            }
        }
    }
}

/// Returns the only name, or the first one and how many others there are.
fn list_names(names: &[String], none: &str) -> String {
    match names {
        [] => none.to_string(),
        [name] => name.clone(),
        [name, others @ ..] => format!("{name} + {}", others.len()),
    }
}

fn place(transform: Option<&Transform>) -> LinkPlace {
    const UNTURNED: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    transform.map_or(
        LinkPlace {
            position: [0.0; 3],
            is_turned_or_scaled: false,
        },
        |Transform(t)| LinkPlace {
            position: [t[9], t[10], t[11]],
            is_turned_or_scaled: t[..9] != UNTURNED,
        },
    )
}
