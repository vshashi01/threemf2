//! What is wrong with a file, or not supported, without keeping it from being shown.

use std::collections::{BTreeSet, HashMap};

use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::Object;
use threemf2::model::domain::resources::Resources;
use threemf2::model::domain::types::{Color, PathResource, ResourceId};
use threemf2::package::ThreemfPackage;
use threemf2::threemf_namespaces::ThreemfNamespace;

use crate::foreign::collect_namespaces;
use crate::{ObjectInfo, ObjectKind};

/// Returns everything in a package that is ignored or drawn differently than the file intends, as texts for the
/// user.
///
/// Images that are there but cannot be read are only found when they are used, see
/// [`SceneData::problems`](crate::SceneData::problems). Open edges are part of the
/// [tree](crate::TreeNode::open_edges).
pub fn list_problems(package: &ThreemfPackage) -> Vec<String> {
    let mut problems = Problems::default();
    let mut parts: Vec<(&PathResource, &Model)> = package.sub_models.iter().collect();
    parts.sort_by_key(|(path, _)| path.to_string());
    let models = || {
        let parts = parts.iter().map(|(path, model)| (Some(*path), *model));
        std::iter::once((None, &package.root)).chain(parts)
    };

    let mut required = BTreeSet::new();
    for (_, model) in models() {
        for extension in model.requiredextensions.get() {
            if let ThreemfNamespace::Unknown { prefix, uri } = extension {
                required.insert(uri.to_string());
                let name = if uri.is_empty() { prefix } else { uri };
                problems.add(format!(
                    "The file requires an extension that is not supported: {name}"
                ));
            }
        }
    }
    let mut namespaces = BTreeSet::new();
    for skipped in package.skipped_content.values() {
        namespaces.extend(skipped.namespaces().map(ToString::to_string));
    }
    for (_, model) in models() {
        collect_namespaces(model, &mut namespaces);
    }
    for namespace in namespaces {
        if !required.contains(&namespace) {
            problems.add(format!(
                "Content of an unknown extension is not shown: {namespace}"
            ));
        }
    }

    for (part, model) in models() {
        let place = part.map_or(String::new(), |part| format!(" in {part}"));
        let groups = check_groups(package, &model.resources, &place, &mut problems);
        for object in &model.resources.object {
            check_object(part, object, &groups, &mut problems);
        }
    }
    problems.0
}

/// The problems in the order in which they were found.
#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, problem: String) {
        // The same image can be used many times
        if !self.0.contains(&problem) {
            self.0.push(problem);
        }
    }
}

/// Checks everything that gives colors to objects, and returns how many entries each group has.
fn check_groups(
    package: &ThreemfPackage,
    resources: &Resources,
    place: &str,
    problems: &mut Problems,
) -> HashMap<ResourceId, usize> {
    let mut groups = HashMap::new();
    for materials in &resources.basematerials {
        groups.insert(materials.id, materials.base.len());
        for base in &materials.base {
            if Color::from_hex(base.displaycolor.trim()).is_none() {
                problems.add(format!(
                    "The material \"{}\"{place} has a color that is not valid: \"{}\"",
                    base.name, base.displaycolor
                ));
            }
        }
    }
    for group in &resources.colorgroup {
        groups.insert(group.id, group.color.len());
    }
    for group in &resources.compositematerials {
        groups.insert(group.id, group.composite.len());
        if !resources.basematerials.iter().any(|m| m.id == group.matid) {
            problems.add(format!(
                "The composite materials {}{place} mix materials that are missing: {}",
                group.id, group.matid
            ));
        }
    }

    let mut check_image = |kind: &str, id: ResourceId, path: Option<&PathResource>| {
        let Some(path) = path else {
            problems.add(format!("The {kind} {id}{place} is missing"));
            return;
        };
        let has_image =
            package.unknown_parts.contains_key(path) || package.thumbnails.contains_key(path);
        if !has_image {
            problems.add(format!("The image {path} is missing"));
        }
    };
    for group in &resources.texture2dgroup {
        groups.insert(group.id, group.tex2coord.len());
        let texture = resources.texture2d.iter().find(|t| t.id == group.texid);
        check_image("texture", group.texid, texture.map(|t| &t.path));
    }
    for group in &resources.disp2dgroup {
        groups.insert(group.id, group.disp2dcoord.len());
        let mut images = resources.displacement2d.iter();
        let image = images.find(|image| image.id == group.dispid);
        check_image("displacement", group.dispid, image.map(|i| &i.path));
    }

    for group in &resources.multiproperties {
        for pid in group.pids.iter().filter(|pid| !groups.contains_key(pid)) {
            problems.add(format!(
                "The multi-properties {}{place} use colors that are missing: {pid}",
                group.id
            ));
        }
    }
    for group in &resources.multiproperties {
        groups.insert(group.id, group.multi.len());
    }
    groups
}

fn check_object(
    part: Option<&PathResource>,
    object: &Object,
    groups: &HashMap<ResourceId, usize>,
    problems: &mut Problems,
) {
    let mut colors = ColorCheck {
        groups,
        last: None,
        missing: BTreeSet::new(),
        wrong: 0,
    };
    let pid = object.pid.get();
    colors.check(pid, [object.pindex.get(), None, None]);

    let mut flat = 0;
    let mut lattice = None;
    if let Some(mesh) = object.get_mesh() {
        for t in &mesh.triangles.triangle {
            flat += (t.v1 == t.v2 || t.v2 == t.v3 || t.v1 == t.v3) as usize;
            let indices = [t.p1, t.p2, t.p3].map(|index| index.get());
            colors.check_own(t.pid.get().or(pid), indices);
        }
        lattice = mesh.beamlattice.as_ref();
    } else if let Some(mesh) = object.get_displacement_mesh() {
        let default_group = mesh.triangles.did.get();
        for t in &mesh.triangles.triangle {
            flat += (t.v1 == t.v2 || t.v2 == t.v3 || t.v1 == t.v3) as usize;
            let indices = [t.p1, t.p2, t.p3].map(|index| index.get());
            colors.check_own(t.pid.get().or(pid), indices);
            let indices = [t.d1, t.d2, t.d3].map(|index| index.get());
            colors.check_own(t.did.get().or(default_group), indices);
        }
        lattice = mesh.beamlattice.as_ref();
    }
    if let Some(lattice) = lattice {
        let pid = lattice.pid.get().or(pid);
        colors.check(pid, [lattice.pindex.get(), None, None]);
        for beam in &lattice.beams.beam {
            let indices = [beam.p1.get(), beam.p2.get(), None];
            colors.check_own(beam.pid.get().or(pid), indices);
        }
        for ball in lattice.balls.iter().flat_map(|balls| &balls.ball) {
            colors.check_own(ball.pid.get().or(pid), [ball.p.get(), None, None]);
        }
    }

    let ColorCheck { missing, wrong, .. } = colors;
    let info = ObjectInfo::new(part, object);
    if info.kind == ObjectKind::Unknown {
        problems.add(format!("{info}: its shape is not supported"));
    }
    if !missing.is_empty() {
        let ids: Vec<String> = missing.iter().map(ToString::to_string).collect();
        let ids = ids.join(", ");
        problems.add(format!("{info}: its colors are missing: {ids}"));
    }
    match wrong {
        0 => {}
        1 => problems.add(format!("{info}: 1 place uses a color that does not exist")),
        _ => problems.add(format!(
            "{info}: {wrong} places use colors that do not exist"
        )),
    }
    match flat {
        0 => {}
        1 => problems.add(format!(
            "{info}: 1 triangle uses the same corner twice and is not drawn"
        )),
        _ => problems.add(format!(
            "{info}: {flat} triangles use the same corner twice and are not drawn"
        )),
    }
}

/// Finds references to colors that do not exist.
struct ColorCheck<'a> {
    groups: &'a HashMap<ResourceId, usize>,
    /// The group that was looked up last, as neighbors mostly have the same.
    last: Option<(ResourceId, Option<usize>)>,
    missing: BTreeSet<ResourceId>,
    wrong: usize,
}

impl ColorCheck<'_> {
    /// Checks something that only has its own colors if it has a first index.
    fn check_own(&mut self, pid: Option<ResourceId>, indices: [Option<u32>; 3]) {
        if indices[0].is_some() {
            self.check(pid, indices);
        }
    }

    fn check(&mut self, pid: Option<ResourceId>, indices: [Option<u32>; 3]) {
        let Some(pid) = pid else {
            return;
        };
        let length = match self.last {
            Some((last, length)) if last == pid => length,
            _ => self.groups.get(&pid).copied(),
        };
        self.last = Some((pid, length));
        match length {
            None => {
                self.missing.insert(pid);
            }
            Some(length) => {
                let mut indices = indices.iter().flatten();
                self.wrong += indices.any(|index| *index as usize >= length) as usize;
            }
        }
    }
}
