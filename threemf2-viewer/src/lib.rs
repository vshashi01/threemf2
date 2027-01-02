//! A 3D viewer for 3MF files that runs in the browser with WebGPU.
//!
//! It draws the same [`Scene`](threemf2_thumbnail::Scene) as the thumbnails of `threemf2-thumbnail`, with
//! the same colors and lighting. Meshes are drawn as triangles. Beam lattices, boolean shapes and implicit
//! surfaces are found by a ray for every pixel, and are never turned into meshes.
//!
//! [`LayerData`] shows the slices or toolpaths of a file instead, layer by layer.

mod bounds;
mod cache;
mod camera;
mod change;
mod colors;
mod content;
mod copies;
mod displacement;
mod edit;
mod editor;
mod error;
mod foreign;
mod gizmo;
mod graph;
mod images;
mod import;
mod layer_rules;
mod layers;
mod mesh_file;
mod node_places;
mod objects;
mod open_edges;
mod places;
mod platform;
mod problems;
mod project;
mod renderer;
mod replace;
mod rotation;
mod save;
mod scene_data;
mod section;
mod settings;
mod surface;
mod transfer;
mod transforms;
mod tree;
mod units;
#[cfg(target_arch = "wasm32")]
mod web;

pub use bounds::{SceneBounds, SceneBox};
pub use cache::SceneCache;
pub use camera::Camera;
pub use change::{Change, NewNode, apply_change};
pub use content::{Content, NodeDetails, Shown};
pub use edit::{Field, FieldKind, FieldPage, restore_field, set_field};
pub use editor::Undo;
pub use error::Error;
pub use gizmo::{
    Drag, DragAmount, DragSteps, Gizmo, GizmoHandle, HandleShape, center_to_move, places_to_move,
};
pub use graph::{Graph, GraphLink, GraphNode, GraphNodeKind, LinkPlace};
pub use import::{ImportItems, Imported, ObjectCopy, import_objects};
pub use layers::{
    LayerData, LayerKind, LayerView, LegendEntry, LineColors, has_slices, has_toolpaths,
};
pub use mesh_file::{CompanionFile, ResourceFormat, list_companions};
pub use node_places::NodePlace;
pub use objects::{Counts, ObjectInfo, ObjectKind, list_objects};
pub use places::{FieldKey, LinkKey, NodeKey};
pub use platform::{Platform, PlatformOrigin, PlatformShape};
pub use problems::list_problems;
pub use project::{
    Project, ProjectOrigin, ProjectPlatform, ProjectResource, ProjectSettings, ResourceFile,
    UsedObjects,
};
pub use renderer::{DirectionKind, Renderer, SurfaceDirection, SurfacePoint, request_device};
pub use replace::Replacement;
pub use save::{empty_package, list_losses, save_package};
pub use scene_data::SceneData;
pub use section::Section;
pub use settings::{DisplacementView, Settings};
pub use surface::ShaderSurface;
pub use threemf2_thumbnail::parts::NodeRole;
pub use tree::{ObjectTree, Selection, SelectionMode, TreeNode};
