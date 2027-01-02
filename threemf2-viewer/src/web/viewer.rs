//! Draws files in a canvas.

use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use glam::{Vec2, Vec3};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2_thumbnail::Scene;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use super::js_object;
use crate::transforms::millimeters;
use crate::{
    Camera, Content, DirectionKind, DisplacementView, Drag, DragAmount, DragSteps, Error, Gizmo,
    GizmoHandle, LayerKind, LineColors, NodeDetails, NodePlace, NodeRole, ObjectKind, ObjectTree,
    Platform, PlatformOrigin, PlatformShape, Renderer, SceneBounds, SceneBox, SceneData, Section,
    Selection, SelectionMode, Settings, ShaderSurface, Shown, center_to_move, places_to_move,
    request_device, rotation,
};

/// A strong blue, which is easy to tell from the default color of meshes.
const SUPPORT_COLOR: [u8; 3] = [0, 60, 255];

const OPEN_EDGE_COLOR: [u8; 3] = [255, 225, 0];

/// Red, as it is common in software for 3D printing. Thumbnails use gray.
const BACK_FACE_COLOR: [u8; 3] = [220, 30, 30];

/// How long the axes at the origin are on the page.
const AXES_LENGTH: f32 = 70.0;

/// How near a corner has to be to measure from there, in pixels of the page.
const SNAP_DISTANCE: f32 = 10.0;

/// Easy to see on light and dark backgrounds.
const GRID_COLOR: [u8; 3] = [128, 128, 128];

/// Shows 3MF files in a canvas. Nothing is drawn until `render` is called.
#[wasm_bindgen]
pub struct Viewer {
    canvas: HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    configuration: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    camera: Option<Camera>,
    /// The last angles, to look at the next thing from there.
    angles: Option<Vec<f32>>,
    /// Why the browser took the GPU away, once it did.
    lost: Arc<Mutex<Option<String>>>,
    unit: Unit,
    tree: ObjectTree,
    has_displacement: bool,
    /// More about the nodes of the tree.
    details: Vec<NodeDetails>,
    selection: Selection,
    /// How far the selected node was dragged.
    drag: Option<Drag>,
    /// Boxes around the nodes of the tree, to look at them.
    boxes: Vec<SceneBox>,
    bounds: Option<SceneBounds>,
    /// The slices or toolpaths, if they are shown.
    layers: Option<Layers>,
    /// The normal and position of the section view.
    section: Option<([f32; 3], f32)>,
    is_section_filled: bool,
    /// The build platform in millimeters.
    platform: Option<Platform>,
    /// Whether a single object is shown, in its own coordinates.
    shows_object: bool,
    perspective: bool,
    /// Whether everything was fitted into the view, and it was not moved or zoomed since.
    is_fitted: bool,
    settings: Settings,
}

/// What the page needs to know about the layers.
struct Layers {
    kind: LayerKind,
    heights: Vec<f64>,
    notes: Vec<String>,
    legends: [Vec<crate::LegendEntry>; 3],
}

#[wasm_bindgen]
impl Viewer {
    /// Creates a viewer for a canvas. Fails if the browser has no WebGPU.
    pub async fn create(canvas: HtmlCanvasElement) -> Result<Viewer, JsValue> {
        let no_gpu = |error: &dyn std::fmt::Display| Error::NoGpu(error.to_string());
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
            .map_err(|error| no_gpu(&error))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|error| no_gpu(&error))?;
        let (device, queue) = request_device(&adapter).await?;

        let lost = Arc::new(Mutex::new(None));
        let set_lost = Arc::clone(&lost);
        device.set_device_lost_callback(move |_, reason| {
            *set_lost.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
        });

        let (width, height) = (canvas.width().max(1), canvas.height().max(1));
        let mut configuration = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| no_gpu(&"the canvas cannot be used"))?;
        configuration.format = configuration.format.remove_srgb_suffix();
        surface.configure(&device, &configuration);

        Ok(Self {
            canvas,
            surface,
            renderer: Renderer::new(device, queue, configuration.format),
            configuration,
            camera: None,
            angles: None,
            lost,
            unit: Unit::default(),
            tree: ObjectTree::default(),
            has_displacement: false,
            details: Vec::new(),
            selection: Selection::default(),
            drag: None,
            boxes: Vec::new(),
            bounds: None,
            layers: None,
            section: None,
            is_section_filled: true,
            platform: None,
            shows_object: false,
            perspective: false,
            is_fitted: true,
            settings: Settings {
                displacement: DisplacementView::Shape,
                transparency: true,
                back_face_color: BACK_FACE_COLOR,
                support_color: Some(SUPPORT_COLOR),
                open_edge_color: Some(OPEN_EDGE_COLOR),
                origin_axes: Some(AXES_LENGTH),
                ..Default::default()
            },
        })
    }

    /// Shows what a `Loader` prepared, given by the `description` and `words` of its result.
    ///
    /// Fails without changing anything if it is larger than the GPU allows. If the graphics memory is full, nothing
    /// is shown anymore.
    pub async fn show(&mut self, description: Vec<u8>, words: Vec<u32>) -> Result<(), JsValue> {
        let content = Content::from_parts(&description, words)
            .ok_or_else(|| JsError::new("the content is from another version of the viewer"))?;
        self.show_content(content).await
    }

    /// Shows a changed version of what is shown, like `show`. The camera and the section stay where they are, but
    /// nothing is selected, hidden or see-through anymore.
    pub async fn update(&mut self, description: Vec<u8>, words: Vec<u32>) -> Result<(), JsValue> {
        let before = self.camera.zip(self.bounds);
        let is_fitted = self.is_fitted;
        self.show(description, words).await?;
        let Some(((mut camera, old), new)) = before.zip(self.bounds) else {
            return Ok(());
        };
        camera.keep_view(&new);
        self.camera = Some(camera);
        self.is_fitted = is_fitted && old == new;
        if let Some((normal, position)) = &mut self.section {
            let plane = Section::new(&old, *normal, *position);
            let point = old.center() + Vec3::from(plane.normal) * plane.distance;
            *position = Section::position_at(&new, *normal, point.to_array()).unwrap_or(*position);
        }
        self.update_section();
        Ok(())
    }

    /// Returns the position of the section, see `setSection`. It changes with the size of the scene.
    #[wasm_bindgen(js_name = sectionPosition)]
    pub fn section_position(&self) -> Option<f32> {
        self.section.map(|(_, position)| position)
    }

    /// Returns the top of every layer that is shown, from the bottom up. It is empty for other modes.
    #[wasm_bindgen(js_name = layerHeights)]
    pub fn layer_heights(&self) -> Vec<f64> {
        let layers = self.layers.as_ref();
        layers.map_or(vec![], |layers| layers.heights.clone())
    }

    /// Returns what is missing from the layers, as texts for the user.
    #[wasm_bindgen(js_name = layerNotes)]
    pub fn layer_notes(&self) -> Vec<String> {
        let layers = self.layers.as_ref();
        layers.map_or(vec![], |layers| layers.notes.clone())
    }

    /// Draws the layers from `first` to `last`, which stands out from the others.
    #[wasm_bindgen(js_name = setLayers)]
    pub fn set_layers(&mut self, first: usize, last: usize) {
        self.settings.layers.first = first;
        self.settings.layers.last = last;
    }

    /// Sets what the colors of toolpaths stand for: `profile`, `laser` or `kind`.
    #[wasm_bindgen(js_name = setLineColors)]
    pub fn set_line_colors(&mut self, colors: &str) -> Result<(), JsValue> {
        self.settings.layers.line_colors = match colors {
            "profile" => LineColors::Profile,
            "laser" => LineColors::Laser,
            "kind" => LineColors::Kind,
            _ => return Err(JsError::new("the colors are not profile, laser or kind").into()),
        };
        Ok(())
    }

    /// Returns what the colors of the toolpaths stand for, as an array of `{ name, color }` with colors
    /// for CSS. It is empty if there are none.
    pub fn legend(&self) -> js_sys::Array {
        let layers = self.layers.as_ref();
        let layers = layers.filter(|layers| layers.kind == LayerKind::Toolpaths);
        let legend =
            layers.map(|layers| &layers.legends[self.settings.layers.line_colors as usize]);
        let entry = |entry: &crate::LegendEntry| {
            let [r, g, b] = entry.color;
            js_object([
                ("name", entry.name.as_str().into()),
                ("color", format!("rgb({r}, {g}, {b})").into()),
            ])
        };
        legend.into_iter().flatten().map(entry).collect()
    }

    /// Shows an implicit surface given by WGSL code with a function
    /// `surface_value(p: vec3f) -> f32`, which is negative inside the solid.
    ///
    /// `min` and `max` are the corners of the box to search. `maxSlope` is the most the value can change
    /// per unit of distance, if known.
    #[wasm_bindgen(js_name = loadSurface)]
    pub async fn load_surface(
        &mut self,
        wgsl: String,
        min: Vec<f32>,
        max: Vec<f32>,
        max_slope: Option<f32>,
    ) -> Result<(), JsValue> {
        let corner = |corner: Vec<f32>| <[f32; 3]>::try_from(corner);
        let (Ok(min), Ok(max)) = (corner(min), corner(max)) else {
            return Err(Error::InvalidBounds.into());
        };
        let mut surface = ShaderSurface::new(wgsl, min, max);
        if let Some(slope) = max_slope {
            surface = surface.with_max_slope(slope);
        }
        let data = SceneData::new(&Scene::new(), &[surface])?;
        self.show_content(Content {
            shown: Shown::Scene(data),
            unit: Unit::default(),
            is_object: false,
            details: Vec::new(),
        })
        .await
    }

    /// Returns the tree of the objects that are shown, as an array of
    /// `{ name, kind, description, role, depth, openEdges, id, part }`. `id` and `part` are those of the graph.
    ///
    /// Every node is followed by the ones inside of it, whose `depth` is larger. The `role` is `item`,
    /// `component`, `base` or `operand`. Other functions take the position in this array for a node.
    pub fn tree(&self) -> js_sys::Array {
        let node = |node: &crate::TreeNode| {
            let object = &node.object;
            let name = match &object.name {
                Some(name) => name.clone(),
                None => format!("Object {}", object.id),
            };
            let role = match node.role {
                NodeRole::Item => "item",
                NodeRole::Component => "component",
                NodeRole::Base => "base",
                NodeRole::Operand => "operand",
            };
            js_object([
                ("name", name.into()),
                ("kind", object.kind_text().into()),
                ("description", object.to_string().into()),
                ("role", role.into()),
                ("depth", (node.depth as u32).into()),
                ("openEdges", (node.open_edges as u32).into()),
                ("id", object.id.into()),
                ("part", object.part.as_ref().map(ToString::to_string).into()),
            ])
        };
        self.tree.nodes().iter().map(node).collect()
    }

    /// Outlines nodes of the tree with everything inside of them, instead of those before.
    pub fn select(&mut self, nodes: Vec<usize>) {
        self.end_drag();
        self.selection.selected = nodes.into_iter().collect();
        self.renderer.select(&self.tree, &self.selection);
    }

    /// Returns what is known about the selected nodes, or nothing if there are none.
    ///
    /// The result always has `vertices`, `triangles`, `beams`, `balls` and `openEdges` of everything in the
    /// nodes, and their `size` along the axes as they are placed, unless they are empty. For a single node
    /// there are also `id`, `metadata` as an array of names and values, and `part`, `partNumber`, `uuid`,
    /// `material` and `operation` if the file has them.
    #[wasm_bindgen(js_name = selectionDetails)]
    pub fn selection_details(&self) -> Option<js_sys::Object> {
        let nodes = &self.selection.selected;
        let first = self.tree.nodes().get(*nodes.first()?)?;
        let (counts, open_edges) = self.tree.counts(nodes);
        let number = |count: usize| JsValue::from(count as f64);
        let size = self.tree.bounds(nodes, &self.boxes).map(|(min, max)| {
            let size = (max - min).to_array().map(JsValue::from);
            js_sys::Array::from_iter(size)
        });
        let details = js_object([
            ("vertices", number(counts.vertices)),
            ("triangles", number(counts.triangles)),
            ("beams", number(counts.beams)),
            ("balls", number(counts.balls)),
            ("openEdges", number(open_edges)),
            ("size", size.into()),
        ]);
        if nodes.len() > 1 {
            return Some(details);
        }

        let object = &first.object;
        let known = self.details.get(*nodes.first()?);
        let NodeDetails {
            part_number,
            metadata,
            material,
            place: _,
        } = known.cloned().unwrap_or_default();
        let metadata = metadata.into_iter().map(|(name, value)| {
            js_sys::Array::from_iter([JsValue::from(name), JsValue::from(value)])
        });
        let operation = object.operation.map(|operation| match operation {
            BooleanOperation::Union => "union",
            BooleanOperation::Difference => "difference",
            BooleanOperation::Intersection => "intersection",
        });
        let single = js_object([
            ("id", object.id.into()),
            ("part", object.part.as_ref().map(ToString::to_string).into()),
            ("partNumber", part_number.into()),
            ("uuid", object.uuid.clone().into()),
            ("material", material.into()),
            ("operation", operation.into()),
            ("metadata", js_sys::Array::from_iter(metadata).into()),
        ]);
        Some(js_sys::Object::assign(&details, &single))
    }

    /// Hides nodes of the tree with everything inside of them, and shows all others.
    pub fn hide(&mut self, nodes: Vec<usize>) {
        self.selection.hidden = nodes.into_iter().collect();
        self.renderer.select(&self.tree, &self.selection);
    }

    /// Makes nodes of the tree see-through with everything inside of them, and all others solid.
    #[wasm_bindgen(js_name = setSeeThrough)]
    pub fn set_see_through(&mut self, nodes: Vec<usize>) {
        self.selection.see_through = nodes.into_iter().collect();
        self.renderer.select(&self.tree, &self.selection);
    }

    /// Cuts the scene open with a plane. Its normal `(x, y, z)` points to the side that is cut off, and
    /// `position` goes from 0, where everything is cut off, to 1, where everything is left.
    ///
    /// It stays when another scene is shown.
    #[wasm_bindgen(js_name = setSection)]
    pub fn set_section(&mut self, x: f32, y: f32, z: f32, position: f32) {
        self.section = Some(([x, y, z], position));
        self.update_section();
    }

    /// Returns the `position` for `setSection` that puts the plane through a point in the coordinates of the file,
    /// or nothing if the normal `(x, y, z)` has no length.
    #[wasm_bindgen(js_name = sectionPositionAt)]
    pub fn section_position_at(&self, x: f32, y: f32, z: f32, point: &[f32]) -> Option<f32> {
        let point = point.try_into().ok()?;
        Section::position_at(&self.bounds?, [x, y, z], point)
    }

    /// Closes solids with a flat face where the section cuts them, or leaves them open to show their inside.
    #[wasm_bindgen(js_name = setSectionFilled)]
    pub fn set_section_filled(&mut self, enable: bool) {
        self.is_section_filled = enable;
        self.update_section();
    }

    #[wasm_bindgen(js_name = clearSection)]
    pub fn clear_section(&mut self) {
        self.section = None;
        self.update_section();
    }

    /// Returns the direction from the scene to the camera, for a section across the view.
    #[wasm_bindgen(js_name = towardCamera)]
    pub fn toward_camera(&self) -> Vec<f32> {
        let toward = self.camera.map_or(Vec3::Z, |camera| camera.toward());
        toward.to_array().to_vec()
    }

    /// Hides everything that is not selected, as long as something is.
    #[wasm_bindgen(js_name = setOnlySelected)]
    pub fn set_only_selected(&mut self, enable: bool) {
        self.selection.only_selected = enable;
        self.renderer.select(&self.tree, &self.selection);
    }

    /// Returns the node of the tree at a point of the canvas, or nothing for the background. The point is
    /// given by fractions of its size, from the top left corner.
    ///
    /// `mode` is `item` for the whole item of the build, `object` for the mesh, beam lattice or boolean
    /// shape, or `part` for the base or operand of a boolean shape.
    pub async fn pick(&mut self, x: f32, y: f32, mode: &str) -> Result<Option<usize>, JsValue> {
        let mode = selection_mode(mode)?;
        let Some(camera) = &self.camera else {
            return Ok(None);
        };
        let size = [self.canvas.width(), self.canvas.height()];
        let pixel = [x * size[0] as f32, y * size[1] as f32].map(|position| position as u32);
        let picked = self
            .renderer
            .pick(size, camera, &self.settings, pixel)
            .await?;
        Ok(picked.map(|node| self.tree.to_select(node, mode)))
    }

    /// Returns the nodes of the tree in a frame on the canvas, from its left top corner to its right bottom corner.
    /// These are given like the point of `pick`, and `mode` is the same.
    ///
    /// This is everything that is visible in the frame or completely in it, also behind other things. With
    /// `only_inside`, things that are also visible outside of the frame are left out.
    #[wasm_bindgen(js_name = pickFrame)]
    pub async fn pick_frame(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        mode: &str,
        only_inside: bool,
    ) -> Result<Vec<usize>, JsValue> {
        let mode = selection_mode(mode)?;
        let (Some(camera), Some(bounds)) = (&self.camera, self.bounds) else {
            return Ok(Vec::new());
        };
        let size = [self.canvas.width(), self.canvas.height()];
        let corner = |x: f32, y: f32, round: fn(f32) -> f32| {
            [round(x * size[0] as f32), round(y * size[1] as f32)].map(|position| position as u32)
        };
        let area = [
            corner(left, top, f32::floor),
            corner(right, bottom, f32::ceil),
        ];
        let picked = self
            .renderer
            .pick_area(size, camera, &self.settings, area)
            .await?;

        let aspect_ratio = self.aspect_ratio();
        let hidden = self.selection.hidden_nodes(&self.tree);
        let is_in_frame = |point: Vec3| {
            let place = camera.project(bounds.center() + point, aspect_ratio);
            place.is_some_and(|place| {
                (left..=right).contains(&place.x) && (top..=bottom).contains(&place.y)
            })
        };
        let found = self
            .tree
            .in_frame(&self.boxes, mode, &picked, only_inside, |scene_box| {
                let (min, max) = (scene_box.min, scene_box.max);
                let section = self.settings.section;
                if hidden[scene_box.node] || section.is_some_and(|s| s.cuts_off(min, max)) {
                    return None;
                }
                let corner = |i: usize| {
                    Vec3::from_array(std::array::from_fn(|axis| [min, max][i >> axis & 1][axis]))
                };
                Some((0..8).map(corner).all(is_in_frame))
            });
        Ok(found.into_iter().collect())
    }

    /// Returns the point of the surface at a point of the canvas as `{ position, isCorner }`, or nothing for the
    /// background. The position is in the coordinates of the file, and is exactly a corner of a mesh if there is
    /// one next to it. `x` and `y` are those of `pick`.
    #[wasm_bindgen(js_name = pickPoint)]
    pub async fn pick_point(&mut self, x: f32, y: f32) -> Result<JsValue, JsValue> {
        let Some(camera) = &self.camera else {
            return Ok(JsValue::UNDEFINED);
        };
        let size = [self.canvas.width(), self.canvas.height()];
        let pixel = [x * size[0] as f32, y * size[1] as f32].map(|position| position as u32);
        let snap = SNAP_DISTANCE * self.canvas_scale();
        let point = self
            .renderer
            .pick_point(size, camera, &self.settings, pixel, snap)
            .await?;
        Ok(point.map_or(JsValue::UNDEFINED, |point| {
            let position = js_sys::Float32Array::from(&point.position.to_array()[..]);
            js_object([
                ("position", position.into()),
                ("isCorner", point.is_corner.into()),
            ])
            .into()
        }))
    }

    /// Returns the position of the surface at a point of the canvas in the coordinates of the file, or nothing for the
    /// background. `x` and `y` are those of `pick`.
    #[wasm_bindgen(js_name = pickPosition)]
    pub async fn pick_position(&mut self, x: f32, y: f32) -> Result<Option<Vec<f32>>, JsValue> {
        let Some(camera) = &self.camera else {
            return Ok(None);
        };
        let size = [self.canvas.width(), self.canvas.height()];
        let pixel = [x * size[0] as f32, y * size[1] as f32].map(|position| position as u32);
        let position = self
            .renderer
            .pick_position(size, camera, &self.settings, pixel)
            .await?;
        Ok(position.map(|position| position.to_array().to_vec()))
    }

    /// Returns the normal of the surface at a point of the canvas as `{ position, direction }`, or nothing for the
    /// background. That of an implicit surface is its gradient. The direction has a length of 1 and points to the
    /// side that the camera is on. `x` and `y` are those of `pick`.
    #[wasm_bindgen(js_name = pickNormal)]
    pub async fn pick_normal(&mut self, x: f32, y: f32) -> Result<JsValue, JsValue> {
        self.pick_direction(x, y, DirectionKind::Normal).await
    }

    /// Returns the nearest edge of the triangle at a point of the canvas like `pickNormal`, with the 6 coordinates
    /// of its ends as `edge`. Only meshes and boolean shapes of them have edges.
    #[wasm_bindgen(js_name = pickEdge)]
    pub async fn pick_edge(&mut self, x: f32, y: f32) -> Result<JsValue, JsValue> {
        self.pick_direction(x, y, DirectionKind::Edge).await
    }

    /// Returns the yaw and pitch from which a direction points to the camera, for `setAngles`, or nothing if the
    /// direction has no length.
    #[wasm_bindgen(js_name = anglesToward)]
    pub fn angles_toward(&self, x: f32, y: f32, z: f32) -> Option<Vec<f32>> {
        let angles = self.camera.as_ref()?.angles_toward(Vec3::new(x, y, z))?;
        Some(angles.to_vec())
    }

    /// Lets the camera turn around the depth of a point in the coordinates of the file, so that the point stays in
    /// view.
    #[wasm_bindgen(js_name = turnAround)]
    pub fn turn_around(&mut self, x: f32, y: f32, z: f32) {
        if let Some(camera) = &mut self.camera {
            camera.turn_around(Vec3::new(x, y, z));
        }
    }

    /// Returns where points in the coordinates of the file are on the canvas, as fractions of its size from the
    /// top left corner. Every point has 3 numbers and gets 2, which are `NaN` behind the camera.
    pub fn project(&self, positions: &[f32]) -> Vec<f32> {
        let (points, _) = positions.as_chunks::<3>();
        let place = |point: &[f32; 3]| {
            let camera = self.camera.as_ref();
            camera.and_then(|camera| camera.project((*point).into(), self.aspect_ratio()))
        };
        let places = points.iter().map(place);
        places
            .flat_map(|place| place.unwrap_or(Vec2::NAN).to_array())
            .collect()
    }

    /// Returns the handles to move and turn the selected nodes, or nothing if they have no positions in the file, or none
    /// with the same things around them. The size is that of the canvas in pixels of the page.
    ///
    /// The result is `{ handles, origin, box, count, copies, isItem }`. The handles are an array of `{ name, points, isClosed }`,
    /// with names such as `move-x`, `across-x` for a square across the X axis, and `turn-x`. All points are like those of
    /// `project`. `box` has the ends of the edges of boxes where nodes were dragged to that are not drawn there, such as
    /// parts of a boolean shape. `count` is how many nodes move, without those inside of others. `copies` is how many
    /// change with each of them, including itself. `lockedBy` is the name of an object around them whose slices keep them
    /// from changing, and `uprightFor` of one in them whose slices keep them from being tilted. `isBuilt` tells if the
    /// toolpaths of the build keep them from changing.
    pub fn gizmo(&self, width: f32, height: f32) -> Option<js_sys::Object> {
        let places = self.places_to_move()?;
        let (_, place) = places.first()?;
        let (transforms, center) = match &self.drag {
            Some(drag) => (drag.transforms.clone(), drag.center),
            None => self.to_move(&places)?,
        };
        let gizmo = self.gizmo_at([width, height], &places, transforms, center)?;
        let numbers = |points: &[Vec2]| {
            let numbers: Vec<f32> = points.iter().flat_map(|point| point.to_array()).collect();
            JsValue::from(js_sys::Float32Array::from(&numbers[..]))
        };
        let handles = gizmo.shapes().into_iter().map(|shape| {
            js_object([
                ("name", handle_name(shape.handle).into()),
                ("points", numbers(&shape.points)),
                ("isClosed", shape.is_closed.into()),
            ])
        });
        let box_edges = self
            .drag
            .as_ref()
            .map(|drag| self.dragged_boxes(&places, drag));
        let upright_for = places
            .iter()
            .find_map(|(_, place)| place.upright_for.as_ref());
        Some(js_object([
            ("handles", js_sys::Array::from_iter(handles).into()),
            ("origin", numbers(&[gizmo.origin()?])),
            (
                "box",
                box_edges
                    .map(|points| js_sys::Float32Array::from(&self.project(&points)[..]))
                    .into(),
            ),
            ("count", (places.len() as u32).into()),
            ("copies", (place.copies as u32).into()),
            ("isItem", place.id.is_none().into()),
            ("lockedBy", place.locked_by.clone().into()),
            ("uprightFor", upright_for.cloned().into()),
            ("isBuilt", place.is_built.into()),
        ]))
    }

    /// Shows where the selected nodes would be if one of the handles was dragged between two points of the canvas, which
    /// have 4 numbers together. This goes on until `endDrag`, or until something else is shown.
    ///
    /// `unit` is the size of the unit to work in, in the unit of the file. With `isRound`, it goes in large, round steps.
    /// With `turnsEach`, every node turns around its own origin, instead of all around their center.
    ///
    /// Returns `{ part, id, keys, values, isChanged, axes, amount }` with the values for `setAll` of the `Loader`, the axes
    /// of the handle as numbers, and the lengths along all three. To turn something, there are `degrees` instead, and for
    /// a single node `angles` as they are in `fields`. Returns nothing if the handle does not work from this side.
    #[wasm_bindgen(js_name = dragGizmo)]
    #[allow(clippy::too_many_arguments)]
    pub fn drag_gizmo(
        &mut self,
        handle: &str,
        points: &[f32],
        width: f32,
        height: f32,
        unit: f64,
        is_round: bool,
        turns_each: bool,
    ) -> Option<js_sys::Object> {
        let handle = handle_with_name(handle)?;
        let [x, y, to_x, to_y] = *points else {
            return None;
        };
        let places = self.places_to_move()?;
        let (_, place) = places.first()?;
        let (transforms, center) = self.to_move(&places)?;
        let gizmo = self
            .gizmo_at([width, height], &places, transforms, center)?
            .with_turns_each(turns_each);
        let steps = DragSteps { unit, is_round };
        let drag = gizmo.drag(handle, Vec2::new(x, y), Vec2::new(to_x, to_y), steps)?;

        let text = |numbers: &[f64]| {
            let numbers: Vec<_> = numbers.iter().map(ToString::to_string).collect();
            JsValue::from(numbers.join(" "))
        };
        let mut values = Vec::new();
        let mut is_changed = false;
        for ((_, place), transform) in places.iter().zip(&drag.transforms) {
            is_changed |= *transform != place.transform;
            if let DragAmount::Turn(..) = drag.amount {
                values.push((format!("{}.rotation", place.name), text(&transform[..9])));
            }
            if transform[9..] != place.transform[9..] {
                values.push((format!("{}.position", place.name), text(&transform[9..])));
            }
        }
        let (keys, values): (js_sys::Array, js_sys::Array) = values
            .into_iter()
            .map(|(key, value)| (JsValue::from(key), value))
            .unzip();
        let axes: &[u32] = match handle {
            GizmoHandle::MoveAcross(0) => &[1, 2],
            GizmoHandle::MoveAcross(1) => &[0, 2],
            GizmoHandle::MoveAcross(_) => &[0, 1],
            GizmoHandle::Move(axis) | GizmoHandle::Turn(axis) => &[[0], [1], [2]][axis],
        };
        let result = js_object([
            ("part", place.part.as_ref().map(ToString::to_string).into()),
            ("id", place.id.into()),
            ("keys", keys.into()),
            ("values", values.into()),
            ("isChanged", is_changed.into()),
            (
                "axes",
                js_sys::Array::from_iter(axes.iter().map(|axis| JsValue::from(*axis))).into(),
            ),
        ]);
        let amount = match drag.amount {
            DragAmount::Move(amount) => js_object([(
                "amount",
                js_sys::Array::from_iter(amount.map(JsValue::from)).into(),
            )]),
            DragAmount::Turn(_, degrees) => {
                let angles = match &drag.transforms[..] {
                    [transform] => rotation::angles(&std::array::from_fn(|i| transform[i])),
                    _ => None,
                };
                js_object([
                    ("degrees", degrees.into()),
                    ("angles", angles.map(|angles| text(&angles)).into()),
                ])
            }
        };
        let nodes = places.iter().map(|(node, _)| *node);
        let previews = match has_previews(&drag) {
            false => Vec::new(),
            true if moves_as_one(&drag) => vec![(nodes.collect(), *drag.moved.first()?)],
            true => nodes
                .zip(&drag.moved)
                .map(|(node, moved)| (vec![node], *moved))
                .collect(),
        };
        self.renderer
            .set_previews(&self.tree, &self.selection, &previews);
        self.drag = Some(drag);
        Some(js_sys::Object::assign(&result, &amount))
    }

    /// Removes what `dragGizmo` shows.
    #[wasm_bindgen(js_name = endDrag)]
    pub fn end_drag(&mut self) {
        self.drag = None;
        self.renderer.clear_previews();
    }

    /// Returns how much of the scene fits in the height of the canvas, in the unit of the file, or nothing without
    /// a scene. With perspective, this is at the depth of the point that the camera turns around.
    #[wasm_bindgen(js_name = visibleHeight)]
    pub fn visible_height(&self) -> Option<f32> {
        self.camera.as_ref().map(Camera::visible_height)
    }

    /// Returns the symbol of the unit that the file has.
    pub fn unit(&self) -> String {
        let symbol = match self.unit {
            Unit::Micron => "µm",
            Unit::Millimeter => "mm",
            Unit::Centimeter => "cm",
            Unit::Inch => "in",
            Unit::Foot => "ft",
            Unit::Meter => "m",
        };
        symbol.into()
    }

    /// Shows the selected nodes as large as possible, or everything if there are none.
    #[wasm_bindgen(js_name = fitSelection)]
    pub fn fit_selection(&mut self) {
        let aspect_ratio = self.aspect_ratio();
        let Some(camera) = &mut self.camera else {
            return;
        };
        let around = self.tree.bounds(&self.selection.selected, &self.boxes);
        self.is_fitted = around.is_none();
        match around {
            Some((min, max)) => camera.fit_box(min, max, aspect_ratio),
            None => camera.fit(aspect_ratio),
        }
    }

    /// Removes everything that is shown and frees its memory. The next thing is shown from the same angles.
    pub fn clear(&mut self) {
        self.renderer.clear();
        self.forget();
    }

    /// Like `clear`, but the next thing is shown like the first one: from the default angles, without a section, and
    /// with everything visible. Other settings stay.
    pub fn reset(&mut self) {
        self.clear();
        self.angles = None;
        self.selection = Selection::default();
        self.clear_section();
    }

    /// Draws the scene in the size of the canvas.
    pub fn render(&mut self) {
        self.draw(0..self.settings.passes());
    }

    /// Draws one pass of an image, starting with 0, and shows the average of the passes so far. Returns
    /// whether there are more, as set with `setSmoothing`. Start again when something changes.
    #[wasm_bindgen(js_name = renderPass)]
    pub fn render_pass(&mut self, pass: u32) -> bool {
        self.draw(pass..pass + 1);
        pass + 1 < self.settings.passes()
    }

    fn draw(&mut self, passes: Range<u32>) {
        let Some(camera) = &self.camera else {
            return;
        };
        let size = [self.canvas.width(), self.canvas.height()];
        if size.contains(&0) {
            return;
        }
        let configured = [self.configuration.width, self.configuration.height];
        if size != configured {
            [self.configuration.width, self.configuration.height] = size;
            self.configure();
        }

        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Suboptimal, Success};
        let texture = match self.surface.get_current_texture() {
            Success(texture) | Suboptimal(texture) => texture,
            Outdated | Lost => {
                self.configure();
                return;
            }
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        let scale = self.canvas_scale();
        let settings = Settings {
            outline_width: (self.settings.outline_width * scale).max(1.0),
            origin_axes: self.settings.origin_axes.map(|length| length * scale),
            line_width: scale.max(1.0),
            ..self.settings
        };
        for pass in passes {
            self.renderer
                .render_pass(&view, size, camera, &settings, pass);
        }
        self.renderer.queue().present(texture);
    }

    /// Makes the browser check now whether the GPU is done, see `finished`. Firefox otherwise only checks every
    /// 100 ms.
    #[wasm_bindgen(js_name = checkFinished)]
    pub fn check_finished(&self) {
        // Firefox checks whenever something is submitted, also if there is nothing in it
        self.renderer.queue().submit([]);
    }

    /// Returns a promise for when the GPU is done with everything drawn so far.
    pub fn finished(&self) -> js_sys::Promise {
        js_sys::Promise::new(&mut |resolve, _| {
            self.renderer.queue().on_submitted_work_done(move || {
                // There is nothing to do if the page is gone
                let _ = resolve.call0(&JsValue::UNDEFINED);
            });
        })
    }

    /// Returns a promise for whether the graphics memory was enough for the images since the last call. If not, they
    /// can be empty, and a canvas with fewer pixels can help.
    #[wasm_bindgen(js_name = checkMemory)]
    pub fn check_memory(&mut self) -> js_sys::Promise {
        let check = self.renderer.check_memory();
        wasm_bindgen_futures::future_to_promise(async move { Ok(check.await.into()) })
    }

    /// Returns why the browser took the GPU away, or nothing if it did not. Only a new viewer can draw again then.
    #[wasm_bindgen(js_name = lostReason)]
    pub fn lost_reason(&self) -> Option<String> {
        let lost = self.lost.lock();
        lost.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Turns the camera around the scene, by angles in degrees.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        if let Some(camera) = &mut self.camera {
            camera.orbit(yaw, pitch);
        }
    }

    /// Turns the camera around a point in the coordinates of the file, by angles in degrees. The point stays where it
    /// is on the canvas.
    #[wasm_bindgen(js_name = orbitAround)]
    pub fn orbit_around(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32) {
        if let Some(camera) = &mut self.camera {
            camera.orbit_around(Vec3::new(x, y, z), yaw, pitch);
        }
    }

    /// Moves the scene in the image, by fractions of the height of the canvas.
    pub fn pan(&mut self, right: f32, up: f32) {
        if let Some(camera) = &mut self.camera {
            camera.pan(right, up);
            self.is_fitted = false;
        }
    }

    /// Makes everything larger by a factor. The given point stays where it is: (0, 0) is the middle of
    /// the canvas, and 1 its height.
    pub fn zoom(&mut self, factor: f32, x: f32, y: f32) {
        if let Some(camera) = &mut self.camera {
            camera.zoom(factor, Vec2::new(x, y));
            self.is_fitted = false;
        }
    }

    /// Shows the whole scene from the given angles in degrees. A yaw of 90 is the front view, and a
    /// positive pitch looks down.
    #[wasm_bindgen(js_name = setView)]
    pub fn set_view(&mut self, yaw: f32, pitch: f32) {
        let aspect_ratio = self.aspect_ratio();
        if let Some(camera) = &mut self.camera {
            camera.set_angles(yaw, pitch);
            camera.fit(aspect_ratio);
            self.is_fitted = true;
        }
    }

    /// Returns the yaw and pitch of the camera in degrees, or nothing if nothing is shown.
    pub fn angles(&self) -> Option<Vec<f32>> {
        self.camera.map(|camera| camera.angles().to_vec())
    }

    /// Turns the camera around the scene to the given angles in degrees, see `setView`. If the
    /// whole scene was fitted into the view, it is again, unless the view was moved or zoomed since.
    /// Turning around a point can have moved it away from there. `part` is how much of that to undo.
    #[wasm_bindgen(js_name = setAngles)]
    pub fn set_angles(&mut self, yaw: f32, pitch: f32, part: f32) {
        let aspect_ratio = self.aspect_ratio();
        if let Some(camera) = &mut self.camera {
            if self.is_fitted {
                camera.turn_to_fit(yaw, pitch, part, aspect_ratio);
            } else {
                camera.set_angles(yaw, pitch);
            }
        }
    }

    /// Shows the whole scene from the current angles.
    pub fn fit(&mut self) {
        let aspect_ratio = self.aspect_ratio();
        if let Some(camera) = &mut self.camera {
            camera.fit(aspect_ratio);
            self.is_fitted = true;
        }
    }

    #[wasm_bindgen(js_name = setPerspective)]
    pub fn set_perspective(&mut self, enable: bool) {
        self.perspective = enable;
        if let Some(camera) = &mut self.camera {
            camera.set_perspective(enable);
        }
    }

    #[wasm_bindgen(js_name = setWireframe)]
    pub fn set_wireframe(&mut self, enable: bool) {
        self.settings.wireframe = enable;
    }

    #[wasm_bindgen(js_name = setSurface)]
    pub fn set_surface(&mut self, enable: bool) {
        self.settings.surface = enable;
    }

    #[wasm_bindgen(js_name = setModelColors)]
    pub fn set_model_colors(&mut self, enable: bool) {
        self.settings.model_colors = enable;
    }

    /// Returns whether something that is shown is displaced by an image.
    #[wasm_bindgen(js_name = hasDisplacement)]
    pub fn has_displacement(&self) -> bool {
        self.has_displacement
    }

    /// Sets how to draw displaced triangles: `shape` for their real shape, `image` for the image on the flat
    /// triangles, or `off`. While a filled section cuts the scene, `shape` is like `image`.
    #[wasm_bindgen(js_name = setDisplacement)]
    pub fn set_displacement(&mut self, view: &str) -> Result<(), JsValue> {
        self.settings.displacement = match view {
            "shape" => DisplacementView::Shape,
            "image" => DisplacementView::Image,
            "off" => DisplacementView::Off,
            _ => return Err(JsError::new("the view is not shape, image or off").into()),
        };
        Ok(())
    }

    /// Returns whether a mesh that is shown is not manifold.
    #[wasm_bindgen(js_name = hasOpenEdges)]
    pub fn has_open_edges(&self) -> bool {
        self.tree.has_open_edges()
    }

    /// Draws the edges that do not join exactly two triangles in yellow.
    #[wasm_bindgen(js_name = setOpenEdges)]
    pub fn set_open_edges(&mut self, enable: bool) {
        self.settings.open_edge_color = enable.then_some(OPEN_EDGE_COLOR);
    }

    /// Draws arrows along the axes at the origin of the file.
    #[wasm_bindgen(js_name = setAxes)]
    pub fn set_axes(&mut self, enable: bool) {
        self.settings.origin_axes = enable.then_some(AXES_LENGTH);
    }

    /// Sets the size of the unit of the grid in the unit of the file. The cells are 1, 10, 100 and so on times as wide.
    #[wasm_bindgen(js_name = setGridUnit)]
    pub fn set_grid_unit(&mut self, size: f32) {
        self.settings.grid_unit = size;
    }

    /// Draws an endless grid on the XY plane through the origin.
    #[wasm_bindgen(js_name = setGrid)]
    pub fn set_grid(&mut self, enable: bool) {
        self.settings.grid_color = enable.then_some(GRID_COLOR);
    }

    /// Shows a build platform with its floor on the XY plane through the origin, except in `showObject`.
    ///
    /// The shape is `cuboid`, `rounded` for round corners, or `cylinder`, whose diameter is the width. All sizes
    /// are in millimeters, whatever unit the file has. The origin is in the center of the floor or at its corner
    /// with the smallest coordinates.
    #[wasm_bindgen(js_name = setPlatform)]
    pub fn set_platform(
        &mut self,
        shape: &str,
        width: f32,
        depth: f32,
        height: f32,
        corner_radius: f32,
        is_centered: bool,
    ) -> Result<(), JsValue> {
        let shape = match shape {
            "cuboid" => PlatformShape::Cuboid { width, depth },
            "rounded" => PlatformShape::RoundedCuboid {
                width,
                depth,
                corner_radius,
            },
            "cylinder" => PlatformShape::Cylinder { diameter: width },
            _ => return Err(JsError::new("the shape is not cuboid, rounded or cylinder").into()),
        };
        let platform = Platform {
            shape,
            height,
            origin: if is_centered {
                PlatformOrigin::Center
            } else {
                PlatformOrigin::Corner
            },
        };
        if !platform.is_valid() {
            return Err(JsError::new("the sizes of the platform are not positive numbers").into());
        }
        self.platform = Some(platform);
        self.update_platform();
        Ok(())
    }

    #[wasm_bindgen(js_name = clearPlatform)]
    pub fn clear_platform(&mut self) {
        self.platform = None;
        self.update_platform();
    }

    /// Shows the whole build platform, together with the model.
    #[wasm_bindgen(js_name = fitPlatform)]
    pub fn fit_platform(&mut self) {
        let aspect_ratio = self.aspect_ratio();
        let shown = self.camera.as_mut().zip(self.settings.platform);
        let Some((camera, platform)) = shown else {
            return;
        };
        let Some(bounds) = self.bounds else {
            return;
        };
        let (min, max) = platform.bounds();
        let (min, max) = (min - bounds.center(), max - bounds.center());
        let half_size = bounds.half_size();
        camera.fit_box(min.min(-half_size), max.max(half_size), aspect_ratio);
        self.is_fitted = false;
    }

    /// Returns whether something that is shown is a support.
    #[wasm_bindgen(js_name = hasSupports)]
    pub fn has_supports(&self) -> bool {
        self.tree.has_supports()
    }

    /// Draws supports in blue instead of their own colors.
    #[wasm_bindgen(js_name = setMarkSupports)]
    pub fn set_mark_supports(&mut self, enable: bool) {
        self.settings.support_color = enable.then_some(SUPPORT_COLOR);
    }

    /// Sets how much edges are smoothed, from 1 for not at all to 4. An image takes the square of it in
    /// passes.
    #[wasm_bindgen(js_name = setSmoothing)]
    pub fn set_smoothing(&mut self, smoothing: u32) {
        self.settings.smoothing = smoothing;
    }

    #[wasm_bindgen(js_name = setBackground)]
    pub fn set_background(&mut self, r: u8, g: u8, b: u8) {
        self.settings.background_color = [r, g, b];
    }

    #[wasm_bindgen(js_name = setWireframeColor)]
    pub fn set_wireframe_color(&mut self, r: u8, g: u8, b: u8) {
        self.settings.wireframe_color = [r, g, b];
    }
}

const HANDLES: [(GizmoHandle, &str); 9] = [
    (GizmoHandle::Move(0), "move-x"),
    (GizmoHandle::Move(1), "move-y"),
    (GizmoHandle::Move(2), "move-z"),
    (GizmoHandle::MoveAcross(0), "across-x"),
    (GizmoHandle::MoveAcross(1), "across-y"),
    (GizmoHandle::MoveAcross(2), "across-z"),
    (GizmoHandle::Turn(0), "turn-x"),
    (GizmoHandle::Turn(1), "turn-y"),
    (GizmoHandle::Turn(2), "turn-z"),
];

/// The most nodes that are drawn when each moves in its own way, as the whole scene is drawn for each of them.
const MAX_PREVIEWS: usize = 12;

fn moves_as_one(drag: &Drag) -> bool {
    drag.moved.iter().all(|moved| *moved == drag.moved[0])
}

fn selection_mode(name: &str) -> Result<SelectionMode, JsValue> {
    match name {
        "item" => Ok(SelectionMode::Item),
        "object" => Ok(SelectionMode::Object),
        "part" => Ok(SelectionMode::Part),
        _ => Err(JsError::new("the mode is not item, object or part").into()),
    }
}

/// Returns whether dragged nodes are drawn where they would be. Otherwise, they have boxes.
fn has_previews(drag: &Drag) -> bool {
    drag.moved.len() <= MAX_PREVIEWS || moves_as_one(drag)
}

fn handle_name(handle: GizmoHandle) -> Option<&'static str> {
    HANDLES
        .iter()
        .find(|(other, _)| *other == handle)
        .map(|(_, name)| *name)
}

fn handle_with_name(name: &str) -> Option<GizmoHandle> {
    HANDLES
        .iter()
        .find(|(_, other)| *other == name)
        .map(|(handle, _)| *handle)
}

impl Viewer {
    /// Shows something from the angles of the last one, if there is one.
    async fn show_content(&mut self, content: Content) -> Result<(), JsValue> {
        let shown = match &content.shown {
            Shown::Scene(data) => self.renderer.set_scene(data).await,
            Shown::Layers(data) => self.renderer.set_layers(data).await,
        };
        if let Err(error) = shown {
            if let Error::OutOfMemory(_) = error {
                // The last one is gone too
                self.forget();
            }
            return Err(error.into());
        }

        self.forget();
        self.unit = content.unit;
        self.shows_object = content.is_object;
        self.details = content.details;
        match content.shown {
            Shown::Scene(data) => {
                self.tree = data.tree().clone();
                self.has_displacement = data.has_displacement();
                self.boxes = data.boxes().to_vec();
                self.look_at(data.bounds());
            }
            Shown::Layers(data) => {
                // All of them at first
                self.set_layers(0, usize::MAX);
                let colors = [LineColors::Profile, LineColors::Laser, LineColors::Kind];
                self.layers = Some(Layers {
                    kind: data.kind(),
                    heights: data.heights().to_vec(),
                    notes: data.notes().to_vec(),
                    legends: colors.map(|colors| data.legend(colors).to_vec()),
                });
                self.look_at(data.bounds());
            }
        }
        Ok(())
    }

    /// Returns the selected nodes that can be moved together, see [`places_to_move`].
    fn places_to_move(&self) -> Option<Vec<(usize, &NodePlace)>> {
        places_to_move(&self.tree, &self.details, &self.selection.selected)
    }

    /// Returns the handles for places with these transforms, on a canvas of this size.
    fn gizmo_at(
        &self,
        size: [f32; 2],
        places: &[(usize, &NodePlace)],
        transforms: Vec<[f64; 12]>,
        center: [f64; 3],
    ) -> Option<Gizmo<'_>> {
        let around = places.first()?.1.around;
        Gizmo::around_center(self.camera.as_ref()?, size, transforms, around, center)
    }

    /// Returns the transforms of places, and the center to turn them around. That of a single one is its origin.
    fn to_move(&self, places: &[(usize, &NodePlace)]) -> Option<(Vec<[f64; 12]>, [f64; 3])> {
        let transforms: Vec<_> = places.iter().map(|(_, place)| place.transform).collect();
        let origin = |transform: &[f64; 12]| std::array::from_fn(|axis| transform[9 + axis]);
        let first = transforms.first()?;
        if places.len() == 1 {
            return Some((transforms.clone(), origin(first)));
        }
        let nodes = places.iter().map(|(node, _)| *node).collect();
        let center = match (self.tree.bounds(&nodes, &self.boxes), self.bounds) {
            (Some((min, max)), Some(bounds)) => {
                let corners = (bounds.center() + min, bounds.center() + max);
                center_to_move(corners, &places[0].1.around)
            }
            _ => origin(first),
        };
        Some((transforms, center))
    }

    /// Returns the ends of the edges of boxes where nodes were dragged to, for `project`. These are only those that have
    /// no preview, such as parts of a boolean shape.
    fn dragged_boxes(&self, places: &[(usize, &NodePlace)], drag: &Drag) -> Vec<f32> {
        // All of them are used by the same object
        let first = places.first().map(|(node, _)| *node);
        let mut around = std::iter::successors(first, |node| self.tree.parent(*node)).skip(1);
        let is_shape =
            |node: usize| self.tree.nodes()[node].object.kind == ObjectKind::BooleanShape;
        let is_drawn = self.shows_object || !around.any(is_shape);
        let Some(bounds) = self.bounds else {
            return Vec::new();
        };
        if is_drawn && has_previews(drag) {
            return Vec::new();
        }
        let center = bounds.center();
        let mut points = Vec::new();
        for ((node, _), moved) in places.iter().zip(&drag.moved) {
            let Some((min, max)) = self.tree.bounds(&[*node].into(), &self.boxes) else {
                continue;
            };
            let corner = |i: usize| {
                let corner =
                    Vec3::from_array(std::array::from_fn(|axis| [min, max][i >> axis & 1][axis]));
                moved
                    .transform_point3((center + corner).as_dvec3())
                    .as_vec3()
            };
            for axis in 0..3 {
                for i in (0..8).filter(|i| i >> axis & 1 == 0) {
                    points.extend(corner(i).to_array());
                    points.extend(corner(i | 1 << axis).to_array());
                }
            }
        }
        points
    }

    /// Forgets what is shown, except for the angles of the camera.
    fn forget(&mut self) {
        self.angles = self.angles().or(self.angles.take());
        self.camera = None;
        self.tree = ObjectTree::default();
        self.has_displacement = false;
        self.details.clear();
        self.drag = None;
        self.boxes.clear();
        self.layers = None;
        self.bounds = None;
    }

    /// Points the camera at something new, which has nothing selected yet.
    fn look_at(&mut self, bounds: &SceneBounds) {
        let mut camera = Camera::around(bounds);
        if let Some([yaw, pitch]) = self.angles.as_deref() {
            camera.set_angles(*yaw, *pitch);
        }
        camera.set_perspective(self.perspective);
        camera.fit(self.aspect_ratio());
        self.camera = Some(camera);
        self.is_fitted = true;
        self.bounds = Some(*bounds);
        self.update_section();
        self.update_platform();
        self.selection = Selection {
            only_selected: self.selection.only_selected,
            ..Default::default()
        };
    }

    fn update_section(&mut self) {
        let section = self.section.zip(self.bounds);
        self.settings.section = section.map(|((normal, position), bounds)| Section {
            is_filled: self.is_section_filled,
            ..Section::new(&bounds, normal, position)
        });
    }

    async fn pick_direction(
        &self,
        x: f32,
        y: f32,
        kind: DirectionKind,
    ) -> Result<JsValue, JsValue> {
        let Some(camera) = &self.camera else {
            return Ok(JsValue::UNDEFINED);
        };
        let size = [self.canvas.width(), self.canvas.height()];
        let pixel = [x * size[0] as f32, y * size[1] as f32].map(|position| position as u32);
        let picked = self
            .renderer
            .pick_direction(size, camera, &self.settings, pixel, kind)
            .await?;
        let numbers = |values: &[f32]| js_sys::Float32Array::from(values);
        Ok(picked.map_or(JsValue::UNDEFINED, |picked| {
            let edge = picked
                .edge
                .map(|ends| numbers(&ends.map(|end| end.to_array()).concat()));
            js_object([
                ("position", numbers(&picked.position.to_array()).into()),
                ("direction", numbers(&picked.direction.to_array()).into()),
                ("edge", edge.into()),
            ])
            .into()
        }))
    }

    /// Objects have coordinates of their own, which say nothing about their place on the platform.
    fn update_platform(&mut self) {
        let platform = self.platform.filter(|_| !self.shows_object);
        let factor = millimeters(Some(&self.unit)).recip() as f32;
        self.settings.platform = platform.map(|platform| platform.scaled(factor));
    }

    /// Returns how many pixels the canvas has for each one of the page: more on some screens, or fewer while the
    /// camera moves.
    fn canvas_scale(&self) -> f32 {
        self.canvas.width() as f32 / self.canvas.client_width().max(1) as f32
    }

    fn configure(&self) {
        self.surface
            .configure(self.renderer.device(), &self.configuration);
    }

    fn aspect_ratio(&self) -> f32 {
        self.canvas.width().max(1) as f32 / self.canvas.height().max(1) as f32
    }
}
