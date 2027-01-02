//! What can be changed about the nodes of a [`Graph`](crate::Graph), as fields with a text for their value.

use threemf2::model::domain::boolean::{BooleanOperation, BooleanShape};
use threemf2::model::domain::component::Components;
use threemf2::model::domain::displacement::{ChannelName, Filter, TileStyle};
use threemf2::model::domain::model::Model;
use threemf2::model::domain::object::{Object, ObjectKind, ObjectType};
use threemf2::model::domain::transform::Transform;
use threemf2::model::domain::types::{
    Color, Double, OptionalResourceIndex, PathResource, ResourceId, StrResource,
};
use threemf2::package::ThreemfPackage;
use threemf2_thumbnail::parts::is_root_part;

use crate::change::color_count;
use crate::{Error, rotation};

/// How the value of a [`Field`] is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// `model`, `solidsupport`, `support`, `surface` or `other`.
    ObjectType,
    /// `union`, `difference` or `intersection`.
    Operation,
    /// Which color of a group is used, where the first one is 1.
    ColorNumber,
    /// `#RRGGBB` or `#RRGGBBAA`.
    Color,
    /// Three numbers with a space between them, in the unit of the model.
    Position,
    /// Three angles in degrees with a space between them, around the X, Y and Z axis, one after the other.
    Rotation,
    /// A number in the unit of the model.
    Length,
    /// `R`, `G`, `B` or `A`.
    Channel,
    /// `wrap`, `mirror`, `clamp` or `none`.
    TileStyle,
    /// `auto`, `linear` or `nearest`.
    Filter,
}

/// Names a value in a package that can be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldKey {
    /// The path of the model part, or `None` for the root model.
    pub part: Option<PathResource>,
    /// The resource that has the value, or `None` for the build.
    pub id: Option<ResourceId>,
    /// Which value it is, such as `name` or `component.2.position`.
    pub name: String,
}

/// A value that can be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// Fields with the same group belong together. Those about the whole node have an empty one.
    pub group: String,
    pub label: String,
    pub kind: FieldKind,
    pub key: FieldKey,
    pub value: String,
}

/// Some of the fields of a node, as there can be very many.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldPage {
    pub fields: Vec<Field>,
    /// How many groups the node has.
    pub group_count: usize,
}

impl FieldPage {
    /// Returns the fields of a resource, or of the build for no `id`, for `count` groups from `first`.
    ///
    /// An object also has the positions of all places where it is used.
    pub fn new(
        package: &ThreemfPackage,
        part: Option<&PathResource>,
        id: Option<ResourceId>,
        first: usize,
        count: usize,
    ) -> Self {
        let mut page = Pager {
            page: Self::default(),
            range: first..first.saturating_add(count),
        };
        let Some(model) = find_model(package, part) else {
            return page.page;
        };
        let Some(id) = id else {
            for place in places(package).filter(|place| place.owner.is_none()) {
                page.add(|| place_fields(package, &place, false));
            }
            return page.page;
        };

        let key = |name: String| FieldKey {
            part: part.cloned(),
            id: Some(id),
            name,
        };
        let field = |group: &str, label: &str, kind, name: String, value: String| Field {
            group: group.to_string(),
            label: label.to_string(),
            kind,
            key: key(name),
            value,
        };
        let resources = &model.resources;
        if let Some(object) = resources.object.iter().find(|object| object.id == id) {
            page.add(|| {
                let text = |value: &Option<StrResource>| {
                    value.as_ref().map(ToString::to_string).unwrap_or_default()
                };
                let object_type = object.objecttype.as_ref().unwrap_or(&ObjectType::Model);
                let mut fields = vec![
                    field(
                        "",
                        "Name",
                        FieldKind::Text,
                        "name".into(),
                        text(&object.name),
                    ),
                    field(
                        "",
                        "Part number",
                        FieldKind::Text,
                        "partnumber".into(),
                        text(&object.partnumber),
                    ),
                    field(
                        "",
                        "Type",
                        FieldKind::ObjectType,
                        "type".into(),
                        type_text(object_type).into(),
                    ),
                ];
                if let Some(shape) = object.get_boolean_shape_object() {
                    let value = operation_text(&shape.operation).to_string();
                    let kind = FieldKind::Operation;
                    fields.push(field("", "Operation", kind, "operation".into(), value));
                }
                if object.pid.is_some() {
                    let value = number_text(object.pindex);
                    let kind = FieldKind::ColorNumber;
                    fields.push(field("", "Color no.", kind, "pindex".into(), value));
                }
                fields
            });
            for place in places(package) {
                if place.used == (part.cloned(), id) {
                    page.add(|| place_fields(package, &place, true));
                }
            }
            // After its own, those of what is in it
            for place in places(package) {
                if place.owner == Some(id) && place.part.as_ref() == part {
                    page.add(|| place_fields(package, &place, false));
                }
            }
        } else if let Some(group) = resources.basematerials.iter().find(|g| g.id == id) {
            for (i, base) in group.base.iter().enumerate() {
                page.add(|| {
                    let title = format!("Material {}", i + 1);
                    let color = Color::from_hex(base.displaycolor.trim());
                    let color = color.map_or(String::new(), |color| color.to_hex_compact());
                    let name = base.name.to_string();
                    vec![
                        field(
                            &title,
                            "Name",
                            FieldKind::Text,
                            format!("base.{i}.name"),
                            name,
                        ),
                        field(
                            &title,
                            "Color",
                            FieldKind::Color,
                            format!("base.{i}.color"),
                            color,
                        ),
                    ]
                });
            }
        } else if let Some(group) = resources.colorgroup.iter().find(|g| g.id == id) {
            for (i, color) in group.color.iter().enumerate() {
                page.add(|| {
                    let label = format!("Color {}", i + 1);
                    let value = color.color.to_hex_compact();
                    let name = format!("color.{i}");
                    vec![field(&label, "Color", FieldKind::Color, name, value)]
                });
            }
        } else if let Some(image) = resources.displacement2d.iter().find(|i| i.id == id) {
            page.add(|| {
                let channel = channel_text(&image.channel.unwrap_or_default());
                let [across, up] = [&image.tilestyleu, &image.tilestylev]
                    .map(|style| tile_style_text(&style.unwrap_or_default()).to_string());
                let filter = filter_text(&image.filter.unwrap_or_default());
                let style = FieldKind::TileStyle;
                [
                    ("Channel", FieldKind::Channel, "channel", channel.into()),
                    ("Tiling U", style, "tilestyleu", across),
                    ("Tiling V", style, "tilestylev", up),
                    ("Filter", FieldKind::Filter, "filter", filter.into()),
                ]
                .map(|(label, kind, name, value)| field("", label, kind, name.into(), value))
                .into()
            });
        } else if let Some(group) = resources.disp2dgroup.iter().find(|g| g.id == id) {
            page.add(|| {
                let offset = group.offset.as_ref().map_or(0.0, Double::value);
                [
                    ("Height", "height", group.height.value()),
                    ("Offset", "offset", offset),
                ]
                .map(|(label, name, value)| {
                    let value = value.to_string();
                    field("", label, FieldKind::Length, name.into(), value)
                })
                .into()
            });
        }
        page.page
    }
}

struct Pager {
    page: FieldPage,
    range: std::ops::Range<usize>,
}

impl Pager {
    fn add(&mut self, fields: impl FnOnce() -> Vec<Field>) {
        if self.range.contains(&self.page.group_count) {
            self.page.fields.extend(fields());
        }
        self.page.group_count += 1;
    }
}

/// Changes a value, and returns the one before for [`restore_field`]. Nothing changes if the new one is not valid.
pub fn set_field(
    package: &mut ThreemfPackage,
    key: &FieldKey,
    value: &str,
) -> Result<String, Error> {
    let problem = |text: &str| Err(Error::InvalidEdit(text.to_string()));
    let is_color = key.name.starts_with("color.") || key.name.ends_with(".color");
    if is_color && Color::from_hex(value).is_none() {
        return problem("the color has to look like #RRGGBB or #RRGGBBAA");
    }
    if key.name.ends_with(".position") && value.is_empty() {
        return problem("the position needs three numbers");
    }
    // Nine are those of the matrix, which are more exact than angles
    let is_rotation = |value: &str| {
        parse_numbers(value).is_some_and(|numbers| {
            matches!(numbers.len(), 3 | 9) && numbers.iter().all(|number| number.is_finite())
        })
    };
    if key.name.ends_with(".rotation") && !is_rotation(value) {
        return problem("the rotation needs three numbers");
    }
    if matches!(key.name.as_str(), "height" | "offset") && parse_length(value).is_none() {
        return problem(&format!("the {} needs a number", key.name));
    }
    if key.name.starts_with("base.") && key.name.ends_with(".name") && value.trim().is_empty() {
        return problem("a material needs a name");
    }
    if key.name == "type" && value == "other" {
        let used = (key.part.clone(), key.id);
        if places(package)
            .any(|place| place.owner.is_none() && (place.used.0, Some(place.used.1)) == used)
        {
            return problem("objects of the type \"other\" cannot be in the build");
        }
    }
    if key.name == "type" && !matches!(value, "" | "model") {
        let used = (key.part.clone(), key.id);
        let is_in_shape = places(package).any(|place| {
            let is_shape = place.name == "base" || place.name.starts_with("operand.");
            is_shape && (place.used.0, Some(place.used.1)) == used
        });
        if is_in_shape {
            return problem(
                "a boolean shape uses this object, and can only use those of the type \"model\"",
            );
        }
        let model = find_model(package, key.part.as_ref());
        let mut objects = model.into_iter().flat_map(|model| &model.resources.object);
        let object = objects.find(|object| Some(object.id) == key.id);
        if object.is_some_and(|object| object.get_displacement_mesh().is_some()) {
            return problem("objects with a displacement have to be of the type \"model\"");
        }
    }
    if key.name == "pindex" {
        let model = find_model(package, key.part.as_ref());
        let count = model.and_then(|model| {
            let mut objects = model.resources.object.iter();
            let object = objects.find(|object| Some(object.id) == key.id)?;
            color_count(&model.resources, object.pid.get()?)
        });
        let count = count.unwrap_or(0);
        if !value
            .parse()
            .is_ok_and(|number| (1..=count).contains(&number))
        {
            return problem(&format!("the number has to be between 1 and {count}"));
        }
    }
    write_field(package, key, value)
}

/// Sets a value back to what [`set_field`] returned, also if it was not valid.
pub fn restore_field(
    package: &mut ThreemfPackage,
    key: &FieldKey,
    value: &str,
) -> Result<(), Error> {
    write_field(package, key, value).map(|_| ())
}

fn write_field(package: &mut ThreemfPackage, key: &FieldKey, value: &str) -> Result<String, Error> {
    let missing = || Error::InvalidEdit(format!("there is no {}", key.name));
    let invalid = || Error::InvalidEdit(format!("\"{value}\" is not possible here"));
    let model = match &key.part {
        None => &mut package.root,
        Some(path) => package.sub_models.get_mut(path).ok_or_else(missing)?,
    };
    let names: Vec<&str> = key.name.split('.').collect();
    let index = |text: &str| text.parse::<usize>().map_err(|_| missing());

    let Some(id) = key.id else {
        let ["item", i, name] = names[..] else {
            return Err(missing());
        };
        let item = model.build.item.get_mut(index(i)?).ok_or_else(missing)?;
        return match name {
            "partnumber" => Ok(write_text(&mut item.partnumber, value)),
            _ => {
                let write = transform_writer(name).ok_or_else(missing)?;
                write(&mut item.transform, value).ok_or_else(invalid)
            }
        };
    };

    let resources = &mut model.resources;
    match names[..] {
        ["base", i, name] => {
            let mut groups = resources.basematerials.iter_mut();
            let group = groups.find(|group| group.id == id).ok_or_else(missing)?;
            let base = group.base.get_mut(index(i)?).ok_or_else(missing)?;
            let text = match name {
                "name" => &mut base.name,
                "color" => &mut base.displaycolor,
                _ => return Err(missing()),
            };
            Ok(std::mem::replace(text, value.into()).to_string())
        }
        ["color", i] => {
            let mut groups = resources.colorgroup.iter_mut();
            let group = groups.find(|group| group.id == id).ok_or_else(missing)?;
            let color = group.color.get_mut(index(i)?).ok_or_else(missing)?;
            let new = Color::from_hex(value).ok_or_else(invalid)?;
            Ok(std::mem::replace(&mut color.color, new).to_hex())
        }
        [name @ ("channel" | "tilestyleu" | "tilestylev" | "filter")] => {
            let mut images = resources.displacement2d.iter_mut();
            let image = images.find(|image| image.id == id).ok_or_else(missing)?;
            let old = match name {
                "channel" => write_choice(&mut image.channel, value, &CHANNELS, channel_text),
                "filter" => write_choice(&mut image.filter, value, &FILTERS, filter_text),
                "tilestyleu" => {
                    write_choice(&mut image.tilestyleu, value, &TILE_STYLES, tile_style_text)
                }
                _ => write_choice(&mut image.tilestylev, value, &TILE_STYLES, tile_style_text),
            };
            old.ok_or_else(invalid)
        }
        [name @ ("height" | "offset")] => {
            let mut groups = resources.disp2dgroup.iter_mut();
            let group = groups.find(|group| group.id == id).ok_or_else(missing)?;
            // Only the offset can be left out
            let new = match value {
                "" if name == "offset" => None,
                value => Some(Double::new(parse_length(value).ok_or_else(invalid)?)),
            };
            let old = match new {
                Some(new) if name == "height" => Some(std::mem::replace(&mut group.height, new)),
                new => std::mem::replace(&mut group.offset, new),
            };
            Ok(old.map_or(String::new(), |old| old.value().to_string()))
        }
        _ => {
            let mut objects = resources.object.iter_mut();
            let object = objects.find(|object| object.id == id).ok_or_else(missing)?;
            match names[..] {
                ["name"] => Ok(write_text(&mut object.name, value)),
                ["partnumber"] => Ok(write_text(&mut object.partnumber, value)),
                ["operation"] => {
                    let Some(ObjectKind::BooleanShape(shape)) = &mut object.kind else {
                        return Err(missing());
                    };
                    let new = operation_from_text(value).ok_or_else(invalid)?;
                    let old = std::mem::replace(&mut shape.operation, new);
                    Ok(operation_text(&old).to_string())
                }
                ["pindex"] => {
                    let new = match value {
                        "" => OptionalResourceIndex::none(),
                        value => {
                            let number = value.parse::<u32>().ok();
                            let index = number.and_then(|number| number.checked_sub(1));
                            let index = index.filter(|index| *index <= i32::MAX as u32);
                            OptionalResourceIndex::new(index.ok_or_else(invalid)?)
                        }
                    };
                    Ok(number_text(std::mem::replace(&mut object.pindex, new)))
                }
                ["type"] => {
                    let new = match value {
                        "" => None,
                        value => Some(type_from_text(value).ok_or_else(invalid)?),
                    };
                    let old = std::mem::replace(&mut object.objecttype, new);
                    Ok(old.as_ref().map(type_text).unwrap_or_default().to_string())
                }
                _ => {
                    let (name, place) = names.split_last().ok_or_else(missing)?;
                    let write = transform_writer(name).ok_or_else(missing)?;
                    let transform = object_transform(object, place).ok_or_else(missing)?;
                    write(transform, value).ok_or_else(invalid)
                }
            }
        }
    }
}

type TransformWriter = fn(&mut Option<Transform>, &str) -> Option<String>;

fn transform_writer(name: &str) -> Option<TransformWriter> {
    match name {
        "position" => Some(write_position),
        "rotation" => Some(write_rotation),
        _ => None,
    }
}

/// Returns the transform of a place, such as `component.2`.
fn object_transform<'a>(
    object: &'a mut Object,
    place: &[&str],
) -> Option<&'a mut Option<Transform>> {
    match (object.kind.as_mut()?, place) {
        (ObjectKind::Components(components), ["component", i]) => {
            let component = components.component.get_mut(i.parse::<usize>().ok()?)?;
            Some(&mut component.transform)
        }
        (ObjectKind::BooleanShape(shape), ["base"]) => Some(&mut shape.transform),
        (ObjectKind::BooleanShape(shape), ["operand", i]) => {
            let operand = shape.booleans.get_mut(i.parse::<usize>().ok()?)?;
            Some(&mut operand.transform)
        }
        _ => None,
    }
}

/// Sets an optional text, where an empty one is none.
fn write_text(text: &mut Option<StrResource>, value: &str) -> String {
    let new = (!value.is_empty()).then(|| value.into());
    std::mem::replace(text, new)
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// Sets an optional value to one of all possible ones by its text, where an empty one is none.
fn write_choice<T: Clone>(
    choice: &mut Option<T>,
    value: &str,
    all: &[T],
    text: fn(&T) -> &'static str,
) -> Option<String> {
    let new = match value {
        "" => None,
        value => Some(all.iter().find(|choice| text(choice) == value)?.clone()),
    };
    let old = std::mem::replace(choice, new);
    Some(old.as_ref().map(text).unwrap_or_default().to_string())
}

/// Returns `None` for numbers that the GPU cannot have.
fn parse_length(text: &str) -> Option<f64> {
    let length = text.trim().parse::<f64>().ok()?;
    (length.abs() <= 1e30).then_some(length)
}

/// Moves a transform to a position, and returns the one before. That is empty without a transform, and removes it.
fn write_position(transform: &mut Option<Transform>, value: &str) -> Option<String> {
    let old = transform.as_ref().map_or(String::new(), position_text);
    if value.is_empty() {
        *transform = None;
        return Some(old);
    }
    let numbers = parse_numbers(value)?;
    let position = <[f64; 3]>::try_from(numbers).ok()?;
    // The GPU has no larger numbers
    if position
        .iter()
        .any(|value| value.is_nan() || value.abs() > 1e30)
    {
        return None;
    }
    let Transform(values) = transform.get_or_insert(IDENTITY);
    values[9..].copy_from_slice(&position);
    Some(old)
}

/// Turns a transform around its position to three angles. Returns the nine numbers from before, as angles are rounded and
/// say nothing about the scale. It takes them as well. Like for the position, an empty text is no transform.
fn write_rotation(transform: &mut Option<Transform>, value: &str) -> Option<String> {
    let old = transform.as_ref().map_or(String::new(), |transform| {
        linear(transform).map(|value| value.to_string()).join(" ")
    });
    if value.is_empty() {
        *transform = None;
        return Some(old);
    }
    let numbers = parse_numbers(value)?;
    let new = match <[f64; 9]>::try_from(numbers) {
        Ok(new) => new,
        Err(numbers) => {
            let angles = <[f64; 3]>::try_from(numbers).ok()?;
            if angles.iter().any(|angle| !angle.is_finite()) {
                return None;
            }
            rotation::rotate(&linear(transform.as_ref().unwrap_or(&IDENTITY)), angles)?
        }
    };
    transform.get_or_insert(IDENTITY).0[..9].copy_from_slice(&new);
    Some(old)
}

fn parse_numbers(text: &str) -> Option<Vec<f64>> {
    let numbers = text.split_whitespace();
    numbers.map(|number| number.parse().ok()).collect()
}

/// Returns the numbers of a transform without its position.
fn linear(Transform(values): &Transform) -> [f64; 9] {
    std::array::from_fn(|i| values[i])
}

pub(crate) const IDENTITY: Transform =
    Transform([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);

fn position_text(Transform(values): &Transform) -> String {
    format!("{} {} {}", values[9], values[10], values[11])
}

fn type_text(object_type: &ObjectType) -> &'static str {
    match object_type {
        ObjectType::Model => "model",
        ObjectType::Support => "support",
        ObjectType::SolidSupport => "solidsupport",
        ObjectType::Surface => "surface",
        ObjectType::Other => "other",
    }
}

fn type_from_text(text: &str) -> Option<ObjectType> {
    let all = [
        ObjectType::Model,
        ObjectType::Support,
        ObjectType::SolidSupport,
        ObjectType::Surface,
        ObjectType::Other,
    ];
    all.into_iter()
        .find(|object_type| type_text(object_type) == text)
}

fn operation_text(operation: &BooleanOperation) -> &'static str {
    match operation {
        BooleanOperation::Union => "union",
        BooleanOperation::Difference => "difference",
        BooleanOperation::Intersection => "intersection",
    }
}

pub(crate) fn operation_from_text(text: &str) -> Option<BooleanOperation> {
    let all = [
        BooleanOperation::Union,
        BooleanOperation::Difference,
        BooleanOperation::Intersection,
    ];
    all.into_iter()
        .find(|operation| operation_text(operation) == text)
}

const CHANNELS: [ChannelName; 4] = [
    ChannelName::R,
    ChannelName::G,
    ChannelName::B,
    ChannelName::A,
];

fn channel_text(channel: &ChannelName) -> &'static str {
    match channel {
        ChannelName::R => "R",
        ChannelName::G => "G",
        ChannelName::B => "B",
        ChannelName::A => "A",
    }
}

const TILE_STYLES: [TileStyle; 4] = [
    TileStyle::Wrap,
    TileStyle::Mirror,
    TileStyle::Clamp,
    TileStyle::None,
];

fn tile_style_text(style: &TileStyle) -> &'static str {
    match style {
        TileStyle::Wrap => "wrap",
        TileStyle::Mirror => "mirror",
        TileStyle::Clamp => "clamp",
        TileStyle::None => "none",
    }
}

const FILTERS: [Filter; 3] = [Filter::Auto, Filter::Linear, Filter::Nearest];

fn filter_text(filter: &Filter) -> &'static str {
    match filter {
        Filter::Auto => "auto",
        Filter::Linear => "linear",
        Filter::Nearest => "nearest",
    }
}

/// Returns the number of a color for the user, who counts from 1.
fn number_text(index: OptionalResourceIndex) -> String {
    let number = index.get().map(|index| (index + 1).to_string());
    number.unwrap_or_default()
}

pub(crate) fn find_model<'a>(
    package: &'a ThreemfPackage,
    part: Option<&PathResource>,
) -> Option<&'a Model> {
    match part {
        None => Some(&package.root),
        Some(path) => package.sub_models.get(path),
    }
}

/// Where an object is used.
pub(crate) struct Place<'a> {
    /// The model part of the user.
    pub(crate) part: Option<PathResource>,
    /// The object that uses it, or `None` for the build.
    pub(crate) owner: Option<ResourceId>,
    /// The model part and id of what is used.
    pub(crate) used: (Option<PathResource>, ResourceId),
    /// What the names of its fields start with.
    pub(crate) name: String,
    title: String,
    pub(crate) transform: Option<&'a Transform>,
    /// Only items of the build have one.
    part_number: Option<String>,
}

/// Returns all places of a package: first the build, and then those in objects.
pub(crate) fn places(package: &ThreemfPackage) -> impl Iterator<Item = Place<'_>> {
    let items = package.root.build.item.iter().enumerate();
    let items = items.map(|(i, item)| Place {
        part: None,
        owner: None,
        used: resolve(package, None, item.path.as_ref(), item.objectid),
        name: format!("item.{i}"),
        title: format!("Item {}", i + 1),
        transform: item.transform.as_ref(),
        part_number: Some(
            item.partnumber
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
        ),
    });
    let mut parts: Vec<_> = package.sub_models.iter().collect();
    parts.sort_by_key(|(path, _)| path.to_string());
    let models = std::iter::once((None, &package.root))
        .chain(parts.into_iter().map(|(path, model)| (Some(path), model)));
    let inside = models.flat_map(move |(part, model)| {
        let objects = model.resources.object.iter();
        objects.flat_map(move |object| match &object.kind {
            Some(ObjectKind::Components(components)) => {
                component_places(package, part, object.id, components)
            }
            Some(ObjectKind::BooleanShape(shape)) => {
                boolean_places(package, part, object.id, shape)
            }
            _ => Vec::new(),
        })
    });
    items.chain(inside)
}

fn component_places<'a>(
    package: &'a ThreemfPackage,
    part: Option<&'a PathResource>,
    owner: ResourceId,
    components: &'a Components,
) -> Vec<Place<'a>> {
    let components = components.component.iter().enumerate();
    components
        .map(|(i, component)| Place {
            part: part.cloned(),
            owner: Some(owner),
            used: resolve(package, part, component.path.as_ref(), component.objectid),
            name: format!("component.{i}"),
            title: format!("Component {}", i + 1),
            transform: component.transform.as_ref(),
            part_number: None,
        })
        .collect()
}

fn boolean_places<'a>(
    package: &'a ThreemfPackage,
    part: Option<&'a PathResource>,
    owner: ResourceId,
    shape: &'a BooleanShape,
) -> Vec<Place<'a>> {
    let base = Place {
        part: part.cloned(),
        owner: Some(owner),
        used: resolve(package, part, shape.path.as_ref(), shape.objectid),
        name: "base".into(),
        title: "Base".into(),
        transform: shape.transform.as_ref(),
        part_number: None,
    };
    let operands = shape.booleans.iter().enumerate();
    let operands = operands.map(|(i, operand)| Place {
        part: part.cloned(),
        owner: Some(owner),
        used: resolve(package, part, operand.path.as_ref(), operand.objectid),
        name: format!("operand.{i}"),
        title: format!("Operand {}", i + 1),
        transform: operand.transform.as_ref(),
        part_number: None,
    });
    std::iter::once(base).chain(operands).collect()
}

/// Returns the model part and id of an object that is used from a model part.
pub(crate) fn resolve(
    package: &ThreemfPackage,
    from: Option<&PathResource>,
    path: Option<&PathResource>,
    id: ResourceId,
) -> (Option<PathResource>, ResourceId) {
    match path {
        None => (from.cloned(), id),
        Some(path) if !package.sub_models.contains_key(path) && is_root_part(package, path) => {
            (None, id)
        }
        Some(path) => (Some(path.clone()), id),
    }
}

/// Returns the fields of a place. The title names who uses it, or else what is used.
fn place_fields(package: &ThreemfPackage, place: &Place, names_owner: bool) -> Vec<Field> {
    let name = |part: Option<&PathResource>, id: ResourceId| {
        let objects = find_model(package, part).map(|model| &model.resources.object);
        let object = objects.and_then(|objects| objects.iter().find(|object| object.id == id));
        let name = object.and_then(|object| object.name.as_ref());
        name.map_or(format!("Object {id}"), ToString::to_string)
    };
    let group = match (names_owner, place.owner) {
        (true, None) => format!("{} of the build", place.title),
        (true, Some(owner)) => format!("{} of {}", place.title, name(place.part.as_ref(), owner)),
        (false, _) => format!(
            "{}: {}",
            place.title,
            name(place.used.0.as_ref(), place.used.1)
        ),
    };
    let field = |label: &str, kind, name: &str, value| Field {
        group: group.clone(),
        label: label.to_string(),
        kind,
        key: FieldKey {
            part: place.part.clone(),
            id: place.owner,
            name: format!("{}.{name}", place.name),
        },
        value,
    };
    let transform = place.transform.unwrap_or(&IDENTITY);
    let position = position_text(transform);
    let mut fields = vec![field("Position", FieldKind::Position, "position", position)];
    if let Some(angles) = rotation::angles(&linear(transform)) {
        let angles = angles.map(|angle| angle.to_string()).join(" ");
        fields.push(field("Rotation", FieldKind::Rotation, "rotation", angles));
    }
    if let Some(number) = &place.part_number {
        fields.push(field(
            "Part number",
            FieldKind::Text,
            "partnumber",
            number.clone(),
        ));
    }
    fields
}
