//! A tree of bounding boxes, to find the items near a point or along a ray without looking at all
//! of them.

use std::ops::Range;

use glam::{DVec3, Vec3};

use crate::ray::Ray;

const LEAF_SIZE: usize = 4;

/// The tree halves its items at every level, so this is enough for 2^32 of them.
const MAX_DEPTH: usize = 48;

#[derive(Debug, Clone, Copy)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn include(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    fn distance_squared(&self, point: Vec3) -> f32 {
        (self.min - point)
            .max(point - self.max)
            .max(Vec3::ZERO)
            .length_squared()
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub bounds: Aabb,
    /// First item of a leaf, or first of the two children, which are next to each other.
    pub first: u32,
    /// Number of items of a leaf, 0 for a node with children.
    pub count: u32,
}

/// The tree. It refers to items by their position after sorting, see [`Bvh::build`].
#[derive(Debug, Clone)]
pub struct Bvh {
    nodes: Vec<Node>,
}

impl Bvh {
    /// Builds the tree over the boxes of the items.
    ///
    /// Also returns the order the items have to be stored in: the item at position `i` is the one
    /// with the original index `order[i]`.
    pub fn build(boxes: &[Aabb]) -> (Self, Vec<u32>) {
        // The centers are next to their items, as looking them up in the boxes is slow for many items
        let mut items: Vec<(Vec3, u32)> = boxes.iter().map(Aabb::center).zip(0..).collect();
        // The bounds follow at the end
        let node = |first, count| Node {
            bounds: Aabb::EMPTY,
            first,
            count,
        };

        let mut nodes = vec![node(0, items.len() as u32)];
        let mut open = vec![0];
        while let Some(index) = open.pop() {
            let Node { first, count, .. } = nodes[index];
            if count as usize <= LEAF_SIZE {
                continue;
            }

            let items = &mut items[first as usize..(first + count) as usize];
            let mut centers = Aabb::EMPTY;
            for (center, _) in items.iter() {
                centers.include(*center);
            }
            let axis = (centers.max - centers.min).max_position();
            let half = items.len() / 2;
            items.select_nth_unstable_by(half, |(a, _), (b, _)| a[axis].total_cmp(&b[axis]));

            let child = nodes.len() as u32;
            let half = half as u32;
            nodes.extend([node(first, half), node(first + half, count - half)]);
            nodes[index].first = child;
            nodes[index].count = 0;
            open.extend([child as usize, child as usize + 1]);
        }

        // Children come after their parents
        for index in (0..nodes.len()).rev() {
            let Node { first, count, .. } = nodes[index];
            let first = first as usize;
            nodes[index].bounds = if count == 0 && !items.is_empty() {
                nodes[first].bounds.union(&nodes[first + 1].bounds)
            } else {
                items[first..first + count as usize]
                    .iter()
                    .fold(Aabb::EMPTY, |bounds, (_, item)| {
                        bounds.union(&boxes[*item as usize])
                    })
            };
        }

        let order = items.into_iter().map(|(_, item)| item).collect();
        (Self { nodes }, order)
    }

    /// Returns all nodes, starting with the root.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Returns the box around all items.
    pub fn bounds(&self) -> Aabb {
        self.nodes[0].bounds
    }

    /// Finds the item with the smallest distance to a point, and that distance.
    ///
    /// `distance` may return negative values for items that contain the point. Items must not reach
    /// out of their boxes.
    pub fn nearest(&self, point: Vec3, distance: impl Fn(usize) -> f32) -> Option<(usize, f32)> {
        let mut best = None;
        let mut best_distance = f32::INFINITY;
        // Once the point is inside an item, only boxes that contain it can improve the result
        let useful = |box_distance: f32, best: f32| {
            box_distance == 0.0 || (best > 0.0 && box_distance < best * best)
        };

        let mut stack = [(0u32, 0.0f32); MAX_DEPTH];
        stack[0] = (0, self.nodes[0].bounds.distance_squared(point));
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let (index, box_distance) = stack[len];
            if !useful(box_distance, best_distance) {
                continue;
            }

            let node = &self.nodes[index as usize];
            if let Some(items) = node.items() {
                for item in items {
                    let distance = distance(item);
                    if distance < best_distance {
                        best_distance = distance;
                        best = Some(item);
                    }
                }
                continue;
            }

            let mut children = [node.first, node.first + 1].map(|child| {
                let bounds = &self.nodes[child as usize].bounds;
                (child, bounds.distance_squared(point))
            });
            // The nearer child is on top of the stack
            if children[0].1 < children[1].1 {
                children.swap(0, 1);
            }
            for child in children {
                if useful(child.1, best_distance) {
                    stack[len] = child;
                    len += 1;
                }
            }
        }

        best.map(|item| (item, best_distance))
    }

    /// Calls `visit` with the items in every leaf that the ray touches before `end`.
    pub fn along_ray(&self, ray: &Ray, end: f64, mut visit: impl FnMut(Range<usize>)) {
        // A direction that is not quite zero avoids 0 * infinity below
        let inverse = DVec3::from_array(
            ray.direction
                .to_array()
                .map(|d| if d.abs() < 1e-200 { 1e200 } else { d.recip() }),
        );
        let touches = |bounds: &Aabb| {
            let (min, max) = (bounds.min.as_dvec3(), bounds.max.as_dvec3());
            // The margin covers the rounding for flat boxes
            let margin = (min.abs().max(max.abs()) + ray.origin.abs()) * 1e-14;
            let a = (min - margin - ray.origin) * inverse;
            let b = (max + margin - ray.origin) * inverse;
            a.min(b).max_element() <= a.max(b).min_element().min(end)
        };

        let mut stack = [0u32; MAX_DEPTH];
        let mut len = 1;
        while len > 0 {
            len -= 1;
            let node = &self.nodes[stack[len] as usize];
            if !touches(&node.bounds) {
                continue;
            }
            match node.items() {
                Some(items) => visit(items),
                None => {
                    stack[len] = node.first;
                    stack[len + 1] = node.first + 1;
                    len += 2;
                }
            }
        }
    }
}

impl Node {
    /// Returns the positions of the items, or `None` for a node with children.
    fn items(&self) -> Option<Range<usize>> {
        let first = self.first as usize;
        // Only the root of a tree without items has neither items nor children
        (self.count > 0 || self.first == 0).then(|| first..first + self.count as usize)
    }
}
