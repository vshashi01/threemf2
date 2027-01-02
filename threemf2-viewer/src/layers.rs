//! The layers of a file: its slices, or the toolpaths that build it.

use std::collections::hash_map::{Entry, HashMap};

use glam::{DMat4, DVec2, DVec3};
use lyon_tessellation::geom::Point;
use lyon_tessellation::path::Path;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers,
};
use threemf2::model::domain::model::{Model, Unit};
use threemf2::model::domain::object::Object;
use threemf2::model::domain::slice::{Slice, SliceStack};
use threemf2::model::domain::toolpath_layer::SegmentType;
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{PathResource, ResourceId};
use threemf2::model::query::{ToolpathResourceView, get_toolpath_resources_from_model};
use threemf2::package::ThreemfPackage;
use threemf2::package::query::get_toolpath_layer;
use threemf2_thumbnail::parts::is_root_part;

use crate::Error;
use crate::scene_data::SceneBounds;
use crate::transfer::{transfer_enum, transfer_struct};

/// Colors that are easy to tell apart, on a light and a dark background.
const PALETTE: [[u8; 3]; 10] = [
    [78, 121, 217],
    [242, 142, 43],
    [40, 165, 90],
    [225, 87, 89],
    [150, 105, 200],
    [30, 175, 185],
    [220, 110, 170],
    [160, 115, 80],
    [190, 165, 30],
    [125, 130, 140],
];

/// Where the copies start in the words, after the colors. See `shaders/layers.wgsl`.
const HEADER_SIZE: usize = 1 + PALETTE.len();
const COPY_SIZE: usize = 10;

/// Assemblies are not followed further than this.
const MAX_DEPTH: usize = 64;

/// Which layers to draw, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerView {
    /// The lowest layer.
    pub first: usize,
    /// The highest layer, which stands out from those below.
    pub last: usize,
    pub line_colors: LineColors,
}

impl Default for LayerView {
    fn default() -> Self {
        Self {
            first: 0,
            last: usize::MAX,
            line_colors: LineColors::Profile,
        }
    }
}

/// What the colors of toolpaths stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineColors {
    #[default]
    Profile,
    Laser,
    /// Loops, polylines and hatches.
    Kind,
}

/// What a color of the toolpaths stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendEntry {
    pub name: String,
    pub color: [u8; 3],
}

/// What a [`LayerData`] is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Slices,
    Toolpaths,
}

/// Slices or toolpaths, packed for the GPU.
#[derive(Debug)]
pub struct LayerData {
    pub(crate) words: Vec<u32>,
    pub(crate) kind: LayerKind,
    pub(crate) copies: Vec<LayerCopy>,
    stacks: Vec<Stack>,
    heights: Vec<f64>,
    bounds: SceneBounds,
    /// For each of the [`LineColors`].
    legends: [Vec<LegendEntry>; 3],
    notes: Vec<String>,
}

// The words are transferred on their own
transfer_struct!(
    LayerData {
        kind,
        copies,
        stacks,
        heights,
        bounds,
        legends,
        notes,
    } + { words }
);
transfer_enum!(LayerKind { Slices, Toolpaths });
transfer_struct!(LegendEntry { name, color });
transfer_struct!(LayerCopy { stack, layers });
transfer_struct!(Stack {
    layers,
    outlines,
    fills,
    min,
    max,
});
transfer_struct!(StackLayer {
    top,
    outlines_end,
    fills_end,
});

/// A stack of layers at one of its places.
#[derive(Debug)]
pub(crate) struct LayerCopy {
    stack: usize,
    /// The place of every layer of the stack among those of the whole file, in increasing order.
    layers: Vec<usize>,
}

impl LayerData {
    /// Prepares the slices of everything in the build.
    ///
    /// Slices only fit objects that stand upright. Others are left out, like those without slices, which
    /// [`Self::notes`] tells.
    pub fn from_slices(package: &ThreemfPackage) -> Result<Self, Error> {
        let mut collector = SliceCollector::new(package);
        for item in &package.root.build.item {
            let part = collector.resolve(None, item.path.as_ref())?;
            let transform = to_dmat4(item.transform.as_ref());
            collector.collect(part, item.objectid, transform, 0)?;
        }
        let SliceCollector {
            stacks,
            placed,
            without_slices,
            tilted,
            unfilled,
            ..
        } = collector;

        let mut notes = Vec::new();
        let mut note = |count: usize, one: &str, many: &str| match count {
            0 => {}
            1 => notes.push(format!("1 {one}")),
            _ => notes.push(format!("{count} {many}")),
        };
        note(
            without_slices,
            "object without slices is not shown",
            "objects without slices are not shown",
        );
        note(
            tilted,
            "tilted object is not shown, as its slices do not fit",
            "tilted objects are not shown, as their slices do not fit",
        );
        note(
            unfilled,
            "slice could not be filled",
            "slices could not be filled",
        );
        Self::pack(
            LayerKind::Slices,
            stacks,
            &placed,
            Default::default(),
            notes,
        )
    }

    /// Prepares the toolpaths of the build, or the first ones in the file if the build has none.
    pub fn from_toolpaths(package: &ThreemfPackage) -> Result<Self, Error> {
        let used: Option<ResourceId> = package.root.build.toolpathid.into();
        let resource = match used {
            Some(id) => get_toolpath_resources_from_model(&package.root)
                .find(|resource| resource.id() == id)
                .ok_or_else(|| Error::InvalidLayers(format!("there is no toolpath {id}")))?,
            None => get_toolpath_resources_from_model(&package.root)
                .next()
                .ok_or(Error::Empty)?,
        };
        let (stack, origin, legends) = collect_toolpaths(package, &resource)?;
        let placed = [(0, DMat4::from_translation(origin))];
        Self::pack(LayerKind::Toolpaths, vec![stack], &placed, legends, vec![])
    }

    pub fn kind(&self) -> LayerKind {
        self.kind
    }

    /// Returns the top of every layer in the units of the model, from the bottom up.
    pub fn heights(&self) -> &[f64] {
        &self.heights
    }

    pub fn bounds(&self) -> &SceneBounds {
        &self.bounds
    }

    /// Returns what the colors of the toolpaths stand for. It is empty for slices.
    pub fn legend(&self, colors: LineColors) -> &[LegendEntry] {
        &self.legends[colors as usize]
    }

    /// Returns what is missing, for the user.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    fn pack(
        kind: LayerKind,
        mut stacks: Vec<Stack>,
        placed: &[(usize, DMat4)],
        legends: [Vec<LegendEntry>; 3],
        notes: Vec<String>,
    ) -> Result<Self, Error> {
        let mut min = DVec3::INFINITY;
        let mut max = DVec3::NEG_INFINITY;
        for (stack, transform) in placed {
            let stack = &stacks[*stack];
            if stack.min.x > stack.max.x {
                continue;
            }
            for corner in 0..8 {
                let pick = |axis: usize| [stack.min, stack.max][corner >> axis & 1][axis];
                let point = DVec3::new(pick(0), pick(1), pick(2));
                let point = transform.transform_point3(point);
                min = min.min(point);
                max = max.max(point);
            }
        }
        if min.x > max.x {
            return Err(Error::Empty);
        }
        if !(min.is_finite() && max.is_finite()) {
            return Err(Error::InvalidLayers("a coordinate is not finite".into()));
        }
        let center = 0.5 * (min + max);

        let tops = |(stack, transform): &(usize, DMat4)| -> Vec<f64> {
            let layers = stacks[*stack].layers.iter();
            layers
                .map(|layer| layer.top * transform.z_axis.z + transform.w_axis.z)
                .collect()
        };
        let mut heights = Vec::new();
        let mut copies = Vec::with_capacity(placed.len());
        if kind == LayerKind::Toolpaths {
            // Layers may have no height of their own, but still follow each other
            for copy in placed {
                heights = tops(copy);
                let layers = (0..heights.len()).collect();
                copies.push(LayerCopy {
                    stack: copy.0,
                    layers,
                });
            }
        } else {
            heights = placed.iter().flat_map(tops).collect();
            heights.sort_by(f64::total_cmp);
            // Rounding must not split the layers of objects at different places
            let tolerance = 1e-6 * (max - min).max_element();
            heights.dedup_by(|a, b| *a - *b <= tolerance);
            for copy in placed {
                let find = |top: f64| {
                    let next = heights.partition_point(|height| *height <= top);
                    next.saturating_sub(1)
                };
                let layers = tops(copy).into_iter().map(find).collect();
                copies.push(LayerCopy {
                    stack: copy.0,
                    layers,
                });
            }
        }

        let mut words = vec![0];
        words.extend(PALETTE.map(|[r, g, b]| u32::from_le_bytes([r, g, b, 255])));
        words.resize(HEADER_SIZE + placed.len() * COPY_SIZE, 0);
        let mut starts = Vec::with_capacity(stacks.len());
        for stack in &mut stacks {
            let outlines = words.len();
            // The words are not needed twice
            words.append(&mut stack.outlines);
            starts.push([outlines, words.len()]);
            words.append(&mut stack.fills);
        }
        if u32::try_from(words.len()).is_err() {
            return Err(Error::TooLarge {
                needed: words.len() as u64 * 4,
                available: u64::from(u32::MAX) * 4,
            });
        }
        for (i, (stack, transform)) in placed.iter().enumerate() {
            let offset = transform.w_axis.truncate() - center;
            let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis];
            let values = [x.x, x.y, y.x, y.y, offset.x, offset.y, z.z, offset.z];
            let start = HEADER_SIZE + i * COPY_SIZE;
            for (word, value) in words[start..].iter_mut().zip(values) {
                *word = (value as f32).to_bits();
            }
            words[start + 8] = starts[*stack][0] as u32;
            words[start + 9] = starts[*stack][1] as u32;
        }

        Ok(Self {
            words,
            kind,
            copies,
            stacks,
            heights,
            bounds: SceneBounds::around_box(center.as_vec3(), (0.5 * (max - min)).as_vec3()),
            legends,
            notes,
        })
    }

    pub(crate) fn size_in_bytes(&self) -> u64 {
        self.words.len() as u64 * 4
    }

    /// Returns what to draw of every copy for some layers.
    pub(crate) fn ranges(&self) -> Vec<CopyRanges> {
        let ranges = |copy: &LayerCopy| {
            let ends = |end: fn(&StackLayer) -> u32| {
                let layers = self.stacks[copy.stack].layers.iter();
                std::iter::once(0).chain(layers.map(end)).collect()
            };
            CopyRanges {
                layers: copy.layers.clone(),
                outlines: ends(|layer| layer.outlines_end),
                fills: ends(|layer| layer.fills_end),
            }
        };
        self.copies.iter().map(ranges).collect()
    }
}

/// Where the layers of a copy are in its buffers.
pub(crate) struct CopyRanges {
    layers: Vec<usize>,
    /// The first outline or line of every layer, and the end of the last one.
    outlines: Vec<u32>,
    /// The same for the triangles.
    fills: Vec<u32>,
}

impl CopyRanges {
    /// Returns the ranges of the outlines and of the triangles for layers of the whole file.
    pub(crate) fn of(&self, layers: std::ops::Range<usize>) -> [std::ops::Range<u32>; 2] {
        let start = self.layers.partition_point(|layer| *layer < layers.start);
        let end = self.layers.partition_point(|layer| *layer < layers.end);
        let end = end.max(start);
        [&self.outlines, &self.fills].map(|ends| ends[start]..ends[end])
    }
}

/// Returns true if some object of the file has slices.
pub fn has_slices(package: &ThreemfPackage) -> bool {
    std::iter::once(&package.root)
        .chain(package.sub_models.values())
        .flat_map(|model| &model.resources.object)
        .any(|object| Option::<ResourceId>::from(object.slicestackid).is_some())
}

/// Returns true if the file has toolpaths.
pub fn has_toolpaths(package: &ThreemfPackage) -> bool {
    get_toolpath_resources_from_model(&package.root).any(|resource| resource.layer_count() > 0)
}

/// Layers above each other, in their own coordinates.
#[derive(Debug, Default)]
struct Stack {
    /// From the bottom up.
    layers: Vec<StackLayer>,
    /// The sides of slices, or the lines of toolpaths, packed for the shader.
    outlines: Vec<u32>,
    /// The triangles that fill the slices.
    fills: Vec<u32>,
    min: DVec3,
    max: DVec3,
}

#[derive(Debug)]
struct StackLayer {
    top: f64,
    outlines_end: u32,
    fills_end: u32,
}

impl Stack {
    const LINE_SIZE: usize = 8;
    const SIDE_SIZE: usize = 6;
    const FILL_SIZE: usize = 8;

    fn new() -> Self {
        Self {
            min: DVec3::INFINITY,
            max: DVec3::NEG_INFINITY,
            ..Default::default()
        }
    }

    fn grow(&mut self, point: DVec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    fn end_layer(&mut self, top: f64, outline_size: usize) {
        self.layers.push(StackLayer {
            top,
            outlines_end: (self.outlines.len() / outline_size) as u32,
            fills_end: (self.fills.len() / Self::FILL_SIZE) as u32,
        });
    }
}

/// The path of a model part, or `None` for the root model.
type Part<'a> = Option<&'a PathResource>;

struct SliceCollector<'a> {
    package: &'a ThreemfPackage,
    tessellator: FillTessellator,
    stacks: Vec<Stack>,
    /// The position of every stack that was read already.
    known: HashMap<(Part<'a>, ResourceId), usize>,
    placed: Vec<(usize, DMat4)>,
    without_slices: usize,
    tilted: usize,
    unfilled: usize,
}

impl<'a> SliceCollector<'a> {
    fn new(package: &'a ThreemfPackage) -> Self {
        Self {
            package,
            tessellator: FillTessellator::new(),
            stacks: Vec::new(),
            known: HashMap::new(),
            placed: Vec::new(),
            without_slices: 0,
            tilted: 0,
            unfilled: 0,
        }
    }

    /// Returns the model part that a reference in the part `from` leads to.
    fn resolve(&self, from: Part<'a>, path: Option<&'a PathResource>) -> Result<Part<'a>, Error> {
        match path {
            None => Ok(from),
            Some(path) if self.package.sub_models.contains_key(path) => Ok(Some(path)),
            Some(path) if is_root_part(self.package, path) => Ok(None),
            Some(path) => Err(Error::InvalidLayers(format!(
                "the model part {path} is missing"
            ))),
        }
    }

    fn model(&self, part: Part<'a>) -> &'a Model {
        part.and_then(|path| self.package.sub_models.get(path))
            .unwrap_or(&self.package.root)
    }

    fn collect(
        &mut self,
        part: Part<'a>,
        id: ResourceId,
        transform: DMat4,
        depth: usize,
    ) -> Result<(), Error> {
        if depth > MAX_DEPTH {
            return Err(Error::InvalidLayers(format!(
                "object {id} is nested too deeply"
            )));
        }
        let objects: &'a [Object] = &self.model(part).resources.object;
        let object = objects
            .iter()
            .find(|object| object.id == id)
            .ok_or_else(|| Error::InvalidLayers(format!("object {id} is missing")))?;

        if let Some(stack) = Option::<ResourceId>::from(object.slicestackid) {
            if !is_upright(&transform) {
                self.tilted += 1;
                return Ok(());
            }
            let part = self.resolve(part, object.slicepath.as_ref())?;
            let stack = self.stack(part, stack)?;
            self.placed.push((stack, transform));
        } else if let Some(components) = object.get_components_object() {
            for component in &components.component {
                let part = self.resolve(part, component.path.as_ref())?;
                let transform = transform * to_dmat4(component.transform.as_ref());
                self.collect(part, component.objectid, transform, depth + 1)?;
            }
        } else {
            self.without_slices += 1;
        }
        Ok(())
    }

    /// Returns the position of a stack, and reads it the first time.
    fn stack(&mut self, part: Part<'a>, id: ResourceId) -> Result<usize, Error> {
        if let Some(stack) = self.known.get(&(part, id)) {
            return Ok(*stack);
        }
        let stack = self.find_stack(part, id)?;
        let mut slices = add_bottoms(stack);
        for reference in &stack.sliceref {
            let part = self.resolve(part, Some(&reference.slicepath))?;
            slices.extend(add_bottoms(self.find_stack(part, reference.slicestackid)?));
        }
        slices.sort_by(|a, b| a.1.ztop.value().total_cmp(&b.1.ztop.value()));

        let mut result = Stack::new();
        for (bottom, slice) in slices {
            self.add_slice(&mut result, bottom, slice)?;
        }
        self.stacks.push(result);
        self.known.insert((part, id), self.stacks.len() - 1);
        Ok(self.stacks.len() - 1)
    }

    fn find_stack(&self, part: Part<'a>, id: ResourceId) -> Result<&'a SliceStack, Error> {
        let stacks: &'a [SliceStack] = &self.model(part).resources.slicestack;
        stacks
            .iter()
            .find(|stack| stack.id == id)
            .ok_or_else(|| Error::InvalidLayers(format!("the slice stack {id} is missing")))
    }

    fn add_slice(&mut self, stack: &mut Stack, bottom: f64, slice: &Slice) -> Result<(), Error> {
        let top = slice.ztop.value();
        let heights = [bottom, top].map(|z| (z as f32).to_bits());
        let points: Vec<DVec2> = slice
            .vertices
            .iter()
            .flat_map(|vertices| &vertices.vertex)
            .map(|vertex| DVec2::new(vertex.x.value(), vertex.y.value()))
            .collect();
        let point = |index: u32| {
            points.get(index as usize).copied().ok_or_else(|| {
                Error::InvalidLayers(format!("a slice at {top} has no vertex {index}"))
            })
        };

        let mut path = Path::builder();
        // Small coordinates keep their precision
        let origin = points.first().copied().unwrap_or_default();
        let near = |p: DVec2| {
            let p = (p - origin).as_vec2();
            Point::new(p.x, p.y)
        };
        for polygon in &slice.polygon {
            let start = point(polygon.startv)?;
            // Contours that are not closed have sides, but nothing to fill
            let is_closed = polygon.segment.last().is_some_and(|last| {
                last.v2 == polygon.startv || point(last.v2).is_ok_and(|end| end == start)
            });
            if is_closed {
                path.begin(near(start));
            }
            let mut last = start;
            stack.grow(start.extend(bottom));
            for segment in &polygon.segment {
                let next = point(segment.v2)?;
                stack.grow(next.extend(top));
                for value in [last.x, last.y, next.x, next.y] {
                    stack.outlines.push((value as f32).to_bits());
                }
                stack.outlines.extend(heights);
                if is_closed {
                    path.line_to(near(next));
                }
                last = next;
            }
            if is_closed {
                path.end(true);
            }
        }

        let mut buffers: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
        let options = FillOptions::default().with_fill_rule(FillRule::NonZero);
        let filled = self.tessellator.tessellate_path(
            &path.build(),
            &options,
            &mut BuffersBuilder::new(&mut buffers, |vertex: FillVertex| {
                let p = vertex.position();
                (origin + DVec2::new(p.x.into(), p.y.into()))
                    .as_vec2()
                    .into()
            }),
        );
        if filled.is_ok() {
            for triangle in buffers.indices.as_chunks::<3>().0 {
                for index in triangle {
                    let point = buffers.vertices[*index as usize];
                    stack.fills.extend(point.map(f32::to_bits));
                }
                stack.fills.extend(heights);
            }
        } else {
            self.unfilled += 1;
        }
        stack.end_layer(top, Stack::SIDE_SIZE);
        Ok(())
    }
}

/// Returns the slices that a stack has itself, with the height where each one starts.
fn add_bottoms(stack: &SliceStack) -> Vec<(f64, &Slice)> {
    let mut bottom = stack.zbottom.map_or(0.0, |z| z.value());
    let slices = stack.slice.iter();
    slices
        .map(|slice| (std::mem::replace(&mut bottom, slice.ztop.value()), slice))
        .collect()
}

/// Returns true if slices stay flat with a transform, and in the same order.
pub(crate) fn is_upright(transform: &DMat4) -> bool {
    let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis];
    let tilt = [x.z, y.z, z.x, z.y];
    let size = z.truncate().length();
    z.z > 0.0 && tilt.iter().all(|value| value.abs() <= 1e-5 * size)
}

pub(crate) fn to_dmat4(transform: Option<&Transform>) -> DMat4 {
    let Some(Transform(t)) = transform else {
        return DMat4::IDENTITY;
    };
    let column = |i: usize, w: f64| [t[i], t[i + 1], t[i + 2], w];
    DMat4::from_cols_array_2d(&[
        column(0, 0.0),
        column(3, 0.0),
        column(6, 0.0),
        column(9, 1.0),
    ])
}

pub(crate) fn from_dmat4(transform: &DMat4) -> Transform {
    let axes = [
        transform.x_axis,
        transform.y_axis,
        transform.z_axis,
        transform.w_axis,
    ];
    Transform(std::array::from_fn(|i| axes[i / 3][i % 3]))
}

pub(crate) fn millimeters(unit: Option<&Unit>) -> f64 {
    match unit.unwrap_or(&Unit::Millimeter) {
        Unit::Micron => 0.001,
        Unit::Millimeter => 1.0,
        Unit::Centimeter => 10.0,
        Unit::Inch => 25.4,
        Unit::Foot => 304.8,
        Unit::Meter => 1000.0,
    }
}

/// Numbers things by when they come up first, and names them.
#[derive(Default)]
struct Numbers<K> {
    known: HashMap<K, u32>,
    names: Vec<String>,
}

impl<K: std::hash::Hash + Eq> Numbers<K> {
    fn get(&mut self, key: K, name: impl FnOnce() -> String) -> u32 {
        match self.known.entry(key) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                self.names.push(name());
                *entry.insert(self.names.len() as u32 - 1)
            }
        }
    }

    fn legend(self) -> Vec<LegendEntry> {
        let color = |i: usize| PALETTE[i % PALETTE.len()];
        let names = self.names.into_iter().enumerate();
        names
            .map(|(i, name)| LegendEntry {
                name,
                color: color(i),
            })
            .collect()
    }
}

/// Reads all layers of a toolpath. Returns its lines relative to a point, that point, and the legends.
fn collect_toolpaths(
    package: &ThreemfPackage,
    resource: &ToolpathResourceView<'_>,
) -> Result<(Stack, DVec3, [Vec<LegendEntry>; 3]), Error> {
    let unit = resource.unit_factor();
    // The widths in profiles are always in millimeters
    let per_millimeter = millimeters(package.root.unit.as_ref()).recip();
    let mut stack = Stack::new();
    let mut origin: Option<DVec3> = None;
    let mut profiles = Numbers::default();
    let mut lasers = Numbers::default();
    let mut kinds = Numbers::default();
    let mut top = f64::from(resource.z_bottom().unwrap_or(0));

    for reference in resource.layers() {
        top = reference.z_top().map_or(top, f64::from);
        let (layer, _) = get_toolpath_layer(package, reference.path())?;
        let view = resource.layer_view(&layer);
        for segment in view.segments() {
            let profile = segment.profile();
            let uuid = segment.profile_uuid();
            let profile_number = profiles.get(uuid.clone(), || match &profile {
                Some(profile) => profile.name().to_string(),
                None => "Unknown profile".into(),
            });
            let laser = segment.effective_laser_index();
            let laser_number = lasers.get(laser, || match laser {
                Some(index) => match resource.laser_source(index) {
                    Some(source) => source.name.to_string(),
                    None => format!("Laser {index}"),
                },
                None => "No laser".into(),
            });
            let kind = segment.segment_type();
            let name = match kind {
                SegmentType::Loop => "Loops",
                SegmentType::Hatch => "Hatches",
                SegmentType::Polyline | SegmentType::Polyline3d | SegmentType::Polyline6d => {
                    "Polylines"
                }
            };
            let kind_number = kinds.get(name, || name.into());
            // What does not fit gets the color of another one, but there are never that many
            let numbers = profile_number & 0xfff | (laser_number & 0xfff) << 12 | kind_number << 24;
            let width = profile.map_or(0.0, |profile| {
                let spot = profile.spot_radius().map(|radius| 2.0 * radius);
                profile.bead_width().or(spot).unwrap_or(0.0) * per_millimeter
            });

            let mut add_line = |a: DVec3, b: DVec3| {
                let [a, b] = [a * unit, b * unit];
                let origin = *origin.get_or_insert(a);
                let [a, b] = [a - origin, b - origin];
                stack.grow(a);
                stack.grow(b);
                let ends = [a, b].map(|p| p.as_vec3().to_array().map(f32::to_bits));
                stack.outlines.extend(ends.as_flattened());
                stack.outlines.extend([(width as f32).to_bits(), numbers]);
            };
            let mut add_chain = |points: &mut dyn Iterator<Item = DVec3>, is_closed: bool| {
                let Some(first) = points.next() else {
                    return;
                };
                let mut last = first;
                for next in points {
                    add_line(last, next);
                    last = next;
                }
                if is_closed && last != first {
                    add_line(last, first);
                }
            };
            let flat = |x: i32, y: i32| DVec3::new(x.into(), y.into(), top);
            match kind {
                SegmentType::Loop | SegmentType::Polyline => {
                    let mut points = segment.points().iter().map(|p| flat(p.x, p.y));
                    add_chain(&mut points, kind == SegmentType::Loop);
                }
                SegmentType::Hatch => {
                    for hatch in segment.hatches() {
                        add_line(flat(hatch.x1, hatch.y1), flat(hatch.x2, hatch.y2));
                    }
                }
                SegmentType::Polyline3d => {
                    let points = segment.points3d().iter();
                    let mut points = points.map(|p| DVec3::new(p.x.into(), p.y.into(), p.z.into()));
                    add_chain(&mut points, false);
                }
                SegmentType::Polyline6d => {
                    let points = segment.points6d().iter();
                    let mut points = points.map(|p| DVec3::new(p.x.into(), p.y.into(), p.z.into()));
                    add_chain(&mut points, false);
                }
            }
        }
        stack.end_layer(top * unit, Stack::LINE_SIZE);
    }
    let origin = origin.ok_or(Error::Empty)?;
    for layer in &mut stack.layers {
        layer.top -= origin.z;
    }
    let legends = [profiles.legend(), lasers.legend(), kinds.legend()];
    Ok((stack, origin, legends))
}
