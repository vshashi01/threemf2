//! The objects in a scene as a tree, and which of them are selected or hidden.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use glam::Vec3;
use threemf2_thumbnail::parts::{NodeRole, SceneNode};

use crate::transfer::transfer_struct;
use crate::{Counts, ObjectInfo, ObjectKind, SceneBox};

// Flags for the shaders, see `shaders/common.wgsl`
const SELECTED: u32 = 1;
const HIDDEN: u32 = 2;
/// Something inside of it is selected.
const HAS_SELECTED: u32 = 4;
const SEE_THROUGH: u32 = 8;
const HAS_SEE_THROUGH: u32 = 16;
const SUPPORT: u32 = 32;
const OPEN: u32 = 64;

/// An object at one place in the scene. An object that is used several times has several nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeNode {
    pub object: ObjectInfo,
    pub role: NodeRole,
    /// How many others it is inside of: 0 for the items of the build.
    pub depth: usize,
    /// How many edges of its mesh do not join exactly two triangles, see
    /// [`Settings::open_edge_color`](crate::Settings::open_edge_color). It is 0 for objects that can be open.
    pub open_edges: usize,
}

transfer_struct!(TreeNode {
    object,
    role,
    depth,
    open_edges,
});
transfer_struct!(ObjectTree { nodes });

/// The objects in a scene. A node is given by its position in [`Self::nodes`].
#[derive(Debug, Clone, Default)]
pub struct ObjectTree {
    nodes: Vec<TreeNode>,
}

/// What to select for a point in the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    /// The item of the build, with everything inside of it.
    Item,
    /// The mesh, beam lattice or boolean shape.
    #[default]
    Object,
    /// Like `Object`, but in a boolean shape the base or operand that the surface comes from.
    Part,
}

impl ObjectTree {
    pub(crate) fn new(nodes: &[SceneNode]) -> Self {
        let node = |node: &SceneNode| TreeNode {
            object: ObjectInfo::new(node.part, node.object),
            role: node.role,
            depth: node.depth,
            open_edges: 0,
        };
        Self {
            nodes: nodes.iter().map(node).collect(),
        }
    }

    /// Returns whether the mesh of a node, if there is one, can have open edges.
    pub(crate) fn is_open(&self, node: usize) -> bool {
        let node = self.nodes.get(node.wrapping_sub(1));
        node.is_some_and(|node| node.object.is_open())
    }

    pub(crate) fn set_open_edges(&mut self, node: usize, count: usize) {
        if let Some(node) = self.nodes.get_mut(node.wrapping_sub(1)) {
            node.open_edges = count;
        }
    }

    /// Returns whether a mesh is not manifold.
    pub fn has_open_edges(&self) -> bool {
        self.nodes.iter().any(|node| node.open_edges > 0)
    }

    /// Returns all nodes. Each is followed by the ones inside of it.
    pub fn nodes(&self) -> &[TreeNode] {
        &self.nodes
    }

    /// Returns the positions of a node and all nodes inside of it.
    pub fn inside(&self, node: usize) -> Range<usize> {
        let Some(start) = self.nodes.get(node) else {
            return node..node;
        };
        let others = self.nodes[node + 1..].iter();
        let count = others.take_while(|other| other.depth > start.depth).count();
        node..node + 1 + count
    }

    /// Returns the exact box around nodes with everything that is drawn inside of them, or `None` if that is
    /// nothing. `boxes` are those of [`SceneData::boxes`](crate::SceneData::boxes).
    pub fn bounds(&self, nodes: &BTreeSet<usize>, boxes: &[SceneBox]) -> Option<(Vec3, Vec3)> {
        let with_box: HashSet<usize> = boxes.iter().map(|b| b.node).collect();
        let is_included = |mut node: usize| {
            // The parts of a shape reach further than what is left of them
            while !nodes.contains(&node) {
                let Some(parent) = self.parent(node) else {
                    return false;
                };
                let is_shape = self.nodes[parent].object.kind == ObjectKind::BooleanShape;
                if is_shape && with_box.contains(&parent) {
                    return false;
                }
                node = parent;
            }
            true
        };
        boxes
            .iter()
            .filter(|b| is_included(b.node))
            .map(|b| (b.min, b.max))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Returns how much nodes are made of, with everything inside of them, and how many open edges they have.
    pub fn counts(&self, nodes: &BTreeSet<usize>) -> (Counts, usize) {
        // Nodes come before those inside of them, which only count once
        let mut end = 0;
        let mut inside = Vec::new();
        for node in nodes {
            let range = self.inside(*node);
            if range.start >= end && range.end <= self.nodes.len() {
                end = range.end;
                inside.extend(&self.nodes[range]);
            }
        }
        let open_edges = inside.iter().map(|node| node.open_edges).sum();
        (
            inside.iter().map(|node| node.object.counts).sum(),
            open_edges,
        )
    }

    /// Returns whether there are supports, see [`Settings::support_color`](crate::Settings::support_color).
    pub fn has_supports(&self) -> bool {
        self.nodes.iter().any(|node| node.object.is_support())
    }

    /// Returns the node that a node is directly inside of.
    pub fn parent(&self, node: usize) -> Option<usize> {
        let depth = self.nodes.get(node)?.depth;
        if depth == 0 {
            return None;
        }
        self.nodes[..node]
            .iter()
            .rposition(|other| other.depth < depth)
    }

    /// Returns the node to select for one that was [picked](crate::Renderer::pick).
    pub fn to_select(&self, picked: usize, mode: SelectionMode) -> usize {
        let mut node = picked;
        while let Some(parent) = self.parent(node) {
            let goes_on = match mode {
                SelectionMode::Item => true,
                SelectionMode::Object => {
                    matches!(self.nodes[node].role, NodeRole::Base | NodeRole::Operand)
                }
                SelectionMode::Part => false,
            };
            if !goes_on {
                break;
            }
            node = parent;
        }
        node
    }
}

impl ObjectTree {
    /// Returns what to select for a frame around a part of the image.
    ///
    /// `visible` are the nodes that were [picked](crate::Renderer::pick_area) in the frame and outside of it. With
    /// `only_inside`, nothing of what is selected is visible outside of it.
    ///
    /// Things that are covered by others are found with their boxes. `is_inside` tells whether the box of a node is
    /// completely in the frame, or `None` if the node is not drawn.
    pub fn in_frame(
        &self,
        boxes: &[SceneBox],
        mode: SelectionMode,
        visible: &[BTreeSet<usize>; 2],
        only_inside: bool,
        is_inside: impl Fn(&SceneBox) -> Option<bool>,
    ) -> BTreeSet<usize> {
        let with_box: HashSet<usize> = boxes.iter().map(|b| b.node).collect();
        let is_shape = |node: usize| {
            self.nodes[node].object.kind == ObjectKind::BooleanShape && with_box.contains(&node)
        };
        let mut found: BTreeMap<usize, bool> = BTreeMap::new();
        for scene_box in boxes.iter().filter(|b| b.node < self.nodes.len()) {
            let node = scene_box.node;
            // A shape is either one thing or its parts, which reach further than what is left of them
            let is_ignored = if mode == SelectionMode::Part {
                is_shape(node) && self.inside(node).skip(1).any(|n| with_box.contains(&n))
            } else {
                std::iter::successors(self.parent(node), |node| self.parent(*node)).any(is_shape)
            };
            if is_ignored {
                continue;
            }
            if let Some(is_inside) = is_inside(scene_box) {
                let all = found.entry(self.to_select(node, mode)).or_insert(true);
                *all &= is_inside;
            }
        }
        let inside = found
            .into_iter()
            .filter_map(|(node, all)| all.then_some(node));
        let [mut touched, outside] = visible.each_ref().map(|nodes| {
            let nodes = nodes.iter().filter(|node| **node < self.nodes.len());
            nodes
                .map(|node| self.to_select(*node, mode))
                .collect::<BTreeSet<_>>()
        });
        if only_inside {
            touched.retain(|node| !outside.contains(node));
        }
        inside.chain(touched).collect()
    }
}

/// What is selected, hidden and see-through in an [`ObjectTree`]. This also applies to everything inside of a
/// node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    pub selected: BTreeSet<usize>,
    /// Nodes that are not drawn. This has no effect on the parts of a boolean shape in the build, which are
    /// not drawn on their own.
    pub hidden: BTreeSet<usize>,
    /// Nodes to see through, see [`Settings::opacity`](crate::Settings::opacity).
    pub see_through: BTreeSet<usize>,
    /// Hides everything that is not selected, if something is.
    pub only_selected: bool,
}

impl Selection {
    /// Returns the flags to draw only what is visible of some nodes, as see-through.
    pub(crate) fn preview_flags(&self, tree: &ObjectTree, nodes: &[usize]) -> Vec<u32> {
        let all = self.flags(tree);
        let mut flags = vec![HIDDEN; all.len()];
        for node in nodes {
            let inside = tree.inside(*node);
            for i in inside.start + 1..inside.end + 1 {
                flags[i] = all[i] | SEE_THROUGH;
            }
        }
        flags
    }

    /// Returns which nodes are not drawn.
    pub fn hidden_nodes(&self, tree: &ObjectTree) -> Vec<bool> {
        let flags = self.flags(tree);
        flags[1..].iter().map(|flags| flags & HIDDEN != 0).collect()
    }

    /// Returns the flags for the shaders. The first one is for objects that are not in the tree.
    pub(crate) fn flags(&self, tree: &ObjectTree) -> Vec<u32> {
        let mut flags = vec![0; tree.nodes.len() + 1];
        // What is inside of a support is a part of it
        let mut support_end = 0;
        for (i, node) in tree.nodes.iter().enumerate() {
            if i >= support_end && node.object.is_support() {
                support_end = tree.inside(i).end;
            }
            if i < support_end {
                flags[i + 1] |= SUPPORT;
            }
            if node.object.is_open() {
                flags[i + 1] |= OPEN;
            }
        }
        for (nodes, flag) in [
            (&self.selected, SELECTED),
            (&self.hidden, HIDDEN),
            (&self.see_through, SEE_THROUGH),
        ] {
            // Nodes come before those inside of them, which are done then
            let mut done = 0;
            for node in nodes.iter().filter(|node| **node < tree.nodes.len()) {
                if *node >= done {
                    let inside = tree.inside(*node);
                    done = inside.end;
                    flags[inside.start + 1..inside.end + 1]
                        .iter_mut()
                        .for_each(|flags| *flags |= flag);
                }
            }
        }

        for (nodes, flag) in [
            (&self.selected, HAS_SELECTED),
            (&self.see_through, HAS_SEE_THROUGH),
        ] {
            for node in nodes {
                let mut next = tree.parent(*node);
                while let Some(node) = next.filter(|node| flags[node + 1] & flag == 0) {
                    flags[node + 1] |= flag;
                    next = tree.parent(node);
                }
            }
        }

        if self.only_selected && !self.selected.is_empty() {
            // A boolean shape is only drawn as a whole, so it stays if one of its parts is selected
            for flags in &mut flags[1..] {
                if *flags & (SELECTED | HAS_SELECTED) == 0 {
                    *flags |= HIDDEN;
                }
            }
        }
        flags
    }
}
