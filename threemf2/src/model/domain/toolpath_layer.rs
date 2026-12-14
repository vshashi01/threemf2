//! 3MF Toolpath Extension layer parts
//!
//! This module provides the data structures of a toolpath layer part (Part II of the 3MF
//! Toolpath Extension 1.0.0): the `<layer>` document stored in its own OPC part, such as
//! `/Toolpath/Layers/layer00001.xml`, and referenced by a
//! [`ToolpathLayer`](crate::model::domain::toolpath::ToolpathLayer) of a toolpath resource.
//!
//! The package keeps layer parts as bytes and parses them only when asked
//! ([`ThreemfPackage::toolpath_layers`](crate::package::ThreemfPackage::toolpath_layers)). Read one
//! with [`Layer::from_xml`](crate::model::domain::toolpath_layer::Layer::from_xml) (or
//! `package::query::get_toolpath_layer`) and write it with
//! [`Layer::to_xml`](crate::model::domain::toolpath_layer::Layer::to_xml) (or
//! `ThreemfPackageBuilder::add_toolpath_layer`). Build one with
//! [`LayerBuilder`](crate::model::builder::LayerBuilder), which checks the segments, and inspect
//! one with [`LayerView`](crate::model::query::LayerView), which also resolves the profiles,
//! lasers and unit factor of its toolpath resource.
//!
//! All coordinates are integer device units; multiply them with the `unitfactor` of the
//! toolpath resource to get document units.
//!
//! # Example XML Structure
//!
//! ```xml
//! <layer xmlns="http://schemas.3mf.io/3dmanufacturing/toolpath/2026/03">
//!   <parts>
//!     <part id="1" uuid="2f1d3c4b-5a6e-4d7c-8b9a-0c1d2e3f4a5b"/>
//!   </parts>
//!   <profiles>
//!     <profile id="1" uuid="54066b90-8346-402b-8bc9-7d7cfdd54686"/>
//!   </profiles>
//!   <segments>
//!     <segment type="hatch" profileid="1" partid="1" laserindex="1">
//!       <hatch x1="0" y1="0" x2="10000" y2="0"/>
//!       <hatch x1="0" y1="100" x2="10000" y2="100"/>
//!     </segment>
//!   </segments>
//! </layer>
//! ```

use crate::model::domain::any_extensions::{
    AnyAttributeExtensions, AnyExtensions, ItemAttributeExtensions,
};
#[cfg(any(feature = "read", feature = "write", feature = "any"))]
use crate::model::domain::xml::xml_struct;
use crate::model::{Double, UuidResource};
#[cfg(any(feature = "read", feature = "write"))]
use crate::threemf_namespaces::TOOLPATH_NS;

#[cfg(feature = "write")]
use instant_xml::ToXml;

#[cfg(feature = "read")]
use crate::model::domain::skipped::{SkippedContent, record_skipped};
#[cfg(feature = "read")]
use instant_xml::FromXml;

/// A toolpath layer part (`<layer>`): the marking geometry of one layer of the build.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Layer {
    /// The build items the segments reference, by layer-local id.
    pub parts: Option<LayerParts>,

    /// The toolpath profiles the segments reference, by layer-local id.
    pub profiles: Option<LayerProfiles>,

    /// Vendor-defined data of the layer (`<data>`), which holds only foreign content.
    pub data: Option<LayerData>,

    /// The segments of the layer, in execution order.
    pub segments: Option<Segments>,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Layer {
        tag: "layer",
        ns: TOOLPATH_NS,
        force_prefix: false,
        attributes: {},
        elements: {
            parts: Option<LayerParts>,
            profiles: Option<LayerProfiles>,
            data: Option<LayerData>,
            segments: Option<Segments>,
        },
        any: AnyAttributeExtensions,
        self_closing: true,
    }
}

#[cfg(feature = "read")]
impl Layer {
    /// Reads a layer part from its XML, with the foreign content dropped while reading it (all
    /// of it without the `any` feature; see
    /// [`SkippedContent`](crate::model::domain::skipped::SkippedContent)).
    pub fn from_xml(xml: &str) -> Result<(Self, SkippedContent), instant_xml::Error> {
        let (layer, skipped) = record_skipped(|| instant_xml::from_str(xml));
        Ok((layer?, skipped))
    }

    /// Reads a layer part from its bytes, which must be UTF-8, like [`from_xml`](Self::from_xml).
    pub fn from_xml_bytes(bytes: &[u8]) -> Result<(Self, SkippedContent), instant_xml::Error> {
        let xml = std::str::from_utf8(bytes)
            .map_err(|e| instant_xml::Error::Other(format!("layer part is not UTF-8: {e}")))?;
        Self::from_xml(xml)
    }
}

#[cfg(feature = "write")]
impl Layer {
    /// Writes the layer as the XML of a layer part, with the XML declaration.
    pub fn to_xml(&self) -> Result<String, instant_xml::Error> {
        const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
        Ok(format!("{XML_HEADER}\n{}", instant_xml::to_string(self)?))
    }
}

/// The build items of a layer (`<parts>`).
#[derive(Debug, PartialEq, Clone, Default)]
pub struct LayerParts {
    /// The build item references.
    pub part: Vec<LayerPart>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LayerParts {
        tag: "parts",
        ns: TOOLPATH_NS,
        attributes: {},
        elements: {
            part: Vec<LayerPart>,
        },
        any: (),
    }
}

/// A layer-local reference to a build item (`<part>`).
#[derive(Debug, PartialEq, Clone)]
pub struct LayerPart {
    /// Identifier unique within the layer, used by [`Segment::partid`].
    pub id: u32,

    /// UUID of the referenced build item.
    pub uuid: UuidResource,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LayerPart {
        tag: "part",
        ns: TOOLPATH_NS,
        attributes: {
            id: u32,
            uuid: UuidResource,
        },
        any: (),
    }
}

/// The toolpath profiles of a layer (`<profiles>`).
#[derive(Debug, PartialEq, Clone, Default)]
pub struct LayerProfiles {
    /// The profile references.
    pub profile: Vec<LayerProfile>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LayerProfiles {
        tag: "profiles",
        ns: TOOLPATH_NS,
        attributes: {},
        elements: {
            profile: Vec<LayerProfile>,
        },
        any: (),
    }
}

/// A layer-local reference to a toolpath profile (`<profile>`).
#[derive(Debug, PartialEq, Clone)]
pub struct LayerProfile {
    /// Identifier unique within the layer, used by [`Segment::profileid`].
    pub id: u32,

    /// UUID of a [`ToolpathProfile`](crate::model::domain::toolpath::ToolpathProfile) of the
    /// toolpath resource.
    pub uuid: UuidResource,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LayerProfile {
        tag: "profile",
        ns: TOOLPATH_NS,
        attributes: {
            id: u32,
            uuid: UuidResource,
        },
        any: (),
    }
}

/// Vendor-defined data of a layer (`<data>`), the counterpart of
/// [`ToolpathData`](crate::model::domain::toolpath::ToolpathData).
#[derive(Debug, PartialEq, Clone, Default)]
pub struct LayerData {
    /// Foreign attributes and child elements (`xs:anyAttribute` / `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LayerData {
        tag: "data",
        ns: TOOLPATH_NS,
        attributes: {},
        any: AnyExtensions,
    }
}

/// The segments of a layer (`<segments>`), in execution order.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Segments {
    /// The segments.
    pub segment: Vec<Segment>,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Segments {
        tag: "segments",
        ns: TOOLPATH_NS,
        attributes: {},
        elements: {
            segment: Vec<Segment>,
        },
        any: AnyAttributeExtensions,
    }
}

/// The geometry form of a segment (`ST_SegmentType`).
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(any(feature = "write", feature = "read"), xml(scalar, ns(TOOLPATH_NS)))]
pub enum SegmentType {
    /// A closed polygon of planar [`Point`]s; the last point connects back to the first.
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "loop"))]
    Loop,

    /// An open chain of planar [`Point`]s.
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "polyline"))]
    Polyline,

    /// Independent planar lines ([`Hatch`]).
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "hatch"))]
    Hatch,

    /// An open chain of [`Point3d`]s (3-axis toolpaths).
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "polyline3d"))]
    Polyline3d,

    /// An open chain of [`Point6d`]s (6-axis toolpaths).
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "polyline6d"))]
    Polyline6d,
}

/// A segment (`<segment>`): one unit of toolpath content.
///
/// Its [`segmenttype`](Segment::segmenttype) says which of the geometry lists it holds:
/// [`point`](Segment::point) for loops and polylines, [`hatch`](Segment::hatch) for hatches,
/// [`point3d`](Segment::point3d) and [`point6d`](Segment::point6d) for the non-planar
/// polylines.
#[derive(Debug, PartialEq, Clone)]
pub struct Segment {
    /// The geometry form of the segment.
    pub segmenttype: SegmentType,

    /// The layer-local id of the profile ([`LayerProfile::id`]).
    pub profileid: u32,

    /// The layer-local id of the build item ([`LayerPart::id`]).
    pub partid: u32,

    /// The laser that marks this segment, overriding the profile's laser.
    pub laserindex: Option<u32>,

    /// The id of a [`SyncGroup`](crate::model::domain::toolpath::SyncGroup) whose lasers must
    /// finish before this segment starts.
    pub lasersync: Option<u32>,

    /// Estimated marking time of the segment, in microseconds.
    pub timeprediction: Option<u32>,

    /// Estimated jump time to the start of the segment, in microseconds.
    pub jumpprediction: Option<u32>,

    /// Producer-defined grouping or ordering hint.
    pub tag: Option<u32>,

    /// The planar points of a loop or polyline segment.
    pub point: Vec<Point>,

    /// The points of a 3-axis polyline segment.
    pub point3d: Vec<Point3d>,

    /// The points of a 6-axis polyline segment.
    pub point6d: Vec<Point6d>,

    /// The lines of a hatch segment.
    pub hatch: Vec<Hatch>,

    /// Foreign attributes of the individual `point` entries, by index in [`Self::point`].
    ///
    /// Only populated with the `any` feature.
    pub point_any_extensions: ItemAttributeExtensions,

    /// Foreign attributes of the individual `point3d` entries, by index in [`Self::point3d`].
    ///
    /// Only populated with the `any` feature.
    pub point3d_any_extensions: ItemAttributeExtensions,

    /// Foreign attributes of the individual `point6d` entries, by index in [`Self::point6d`].
    ///
    /// Only populated with the `any` feature.
    pub point6d_any_extensions: ItemAttributeExtensions,

    /// Foreign attributes of the individual `hatch` entries, by index in [`Self::hatch`].
    ///
    /// Only populated with the `any` feature.
    pub hatch_any_extensions: ItemAttributeExtensions,

    /// Foreign attributes and child elements (`xs:anyAttribute` / `xs:any`), such as geometry
    /// of a binary encoding extension.
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Segment {
        tag: "segment",
        ns: TOOLPATH_NS,
        attributes: {
            segmenttype: SegmentType => "type",
            profileid: u32,
            partid: u32,
            laserindex: Option<u32>,
            lasersync: Option<u32>,
            timeprediction: Option<u32>,
            jumpprediction: Option<u32>,
            tag: Option<u32>,
        },
        items: {
            point: Point => point_any_extensions,
            point3d: Point3d => point3d_any_extensions,
            point6d: Point6d => point6d_any_extensions,
            hatch: Hatch => hatch_any_extensions,
        },
        any: AnyExtensions,
        self_closing: true,
    }
}

/// Generates a geometry entry type (point or hatch) with the shared `tag`, the modifier factors
/// (`AG_ModifierFactors`: `e` … `h` for constant modifiers, `e1`/`e2` … `h1`/`h2` for linear
/// ones, all in `0..=1`) and the `<sub>` children. The entries are numerous, so they are read
/// with the fast entry reader (`fast_item!`) and their foreign attributes are kept by the
/// [`Segment`].
macro_rules! geometry_entry {
    (
        $(#[$meta:meta])*
        $ty:ident, $tag:literal, { $($(#[$fmeta:meta])* $field:ident: $fty:ty = $kind:ident),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, PartialEq, Clone, Default)]
        pub struct $ty {
            $($(#[$fmeta])* pub $field: $fty,)*

            /// Producer-defined marker of the line.
            pub tag: Option<u32>,

            /// Constant `e` modifier factor of the line.
            pub e: Option<Double>,
            /// Constant `f` modifier factor of the line.
            pub f: Option<Double>,
            /// Constant `g` modifier factor of the line.
            pub g: Option<Double>,
            /// Constant `h` modifier factor of the line.
            pub h: Option<Double>,
            /// Linear `e` modifier factor at the start of the line.
            pub e1: Option<Double>,
            /// Linear `e` modifier factor at the end of the line.
            pub e2: Option<Double>,
            /// Linear `f` modifier factor at the start of the line.
            pub f1: Option<Double>,
            /// Linear `f` modifier factor at the end of the line.
            pub f2: Option<Double>,
            /// Linear `g` modifier factor at the start of the line.
            pub g1: Option<Double>,
            /// Linear `g` modifier factor at the end of the line.
            pub g2: Option<Double>,
            /// Linear `h` modifier factor at the start of the line.
            pub h1: Option<Double>,
            /// Linear `h` modifier factor at the end of the line.
            pub h2: Option<Double>,

            /// Support points of nonlinear modifiers along the line.
            pub sub: Vec<Sub>,
        }

        #[cfg(any(feature = "read", feature = "write"))]
        crate::model::domain::xml::fast_item! {
            $ty {
                tag: $tag,
                ns: TOOLPATH_NS,
                attributes: {
                    $($field: $fty = $kind,)*
                    tag: Option<u32> = optional,
                    e: Option<Double> = optional,
                    f: Option<Double> = optional,
                    g: Option<Double> = optional,
                    h: Option<Double> = optional,
                    e1: Option<Double> = optional,
                    e2: Option<Double> = optional,
                    f1: Option<Double> = optional,
                    f2: Option<Double> = optional,
                    g1: Option<Double> = optional,
                    g2: Option<Double> = optional,
                    h1: Option<Double> = optional,
                    h2: Option<Double> = optional,
                },
                elements: {
                    sub: Vec<Sub>,
                },
            }
        }
    };
}

geometry_entry! {
    /// A planar point (`<point>`) of a loop or polyline segment. Its tag and factors apply to
    /// the line that ends at the point.
    Point, "point", {
        /// X coordinate, in device units.
        x: i32 = required,
        /// Y coordinate, in device units.
        y: i32 = required,
    }
}

geometry_entry! {
    /// A point of a 3-axis polyline segment (`<point3d>`).
    Point3d, "point3d", {
        /// X coordinate, in device units.
        x: i32 = required,
        /// Y coordinate, in device units.
        y: i32 = required,
        /// Z coordinate, in device units.
        z: i32 = required,
    }
}

geometry_entry! {
    /// A point of a 6-axis polyline segment (`<point6d>`): a position and the orientation of
    /// the tool as a unit quaternion (`i`, `j`, `k`, `w`).
    Point6d, "point6d", {
        /// X coordinate, in device units.
        x: i32 = required,
        /// Y coordinate, in device units.
        y: i32 = required,
        /// Z coordinate, in device units.
        z: i32 = required,
        /// Quaternion `i` value.
        i: Double = required,
        /// Quaternion `j` value.
        j: Double = required,
        /// Quaternion `k` value.
        k: Double = required,
        /// Quaternion `w` value.
        w: Double = required,
    }
}

geometry_entry! {
    /// A line of a hatch segment (`<hatch>`), from (`x1`, `y1`) to (`x2`, `y2`).
    Hatch, "hatch", {
        /// X coordinate of the start point, in device units.
        x1: i32 = required,
        /// Y coordinate of the start point, in device units.
        y1: i32 = required,
        /// X coordinate of the end point, in device units.
        x2: i32 = required,
        /// Y coordinate of the end point, in device units.
        y2: i32 = required,
    }
}

/// A support point of a nonlinear modifier (`<sub>`): the factor values at parameter `t`
/// along the line.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Sub {
    /// Position along the line, strictly between 0 and 1.
    pub t: Double,
    /// `e` factor at `t`.
    pub e: Option<Double>,
    /// `f` factor at `t`.
    pub f: Option<Double>,
    /// `g` factor at `t`.
    pub g: Option<Double>,
    /// `h` factor at `t`.
    pub h: Option<Double>,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Sub {
        tag: "sub",
        ns: TOOLPATH_NS,
        attributes: {
            t: Double,
            e: Option<Double>,
            f: Option<Double>,
            g: Option<Double>,
            h: Option<Double>,
        },
        any: AnyAttributeExtensions,
    }
}

#[cfg(all(test, feature = "any", feature = "read"))]
mod tests {
    use crate::model::domain::any::namespaces::{ForeignContent, NamespaceCollector};
    use crate::threemf_namespaces::{PROD_NS, TOOLPATH_NS, ThreemfNamespace};

    use super::Layer;

    #[test]
    fn namespace_walk_reaches_the_sub_points() {
        let xml = format!(
            r#"<layer xmlns="{TOOLPATH_NS}" xmlns:p="{PROD_NS}"><segments><segment type="hatch" profileid="1" partid="1"><hatch x1="0" y1="0" x2="10" y2="0"><sub t="0.5" e="1" p:UUID="u"/></hatch></segment></segments></layer>"#
        );
        let (layer, skipped) = Layer::from_xml(&xml).unwrap();
        assert!(skipped.is_empty());

        let mut collector = NamespaceCollector::default();
        layer.collect_namespaces(&mut collector);
        assert_eq!(collector.into_namespaces(), vec![ThreemfNamespace::Prod]);
    }
}

/// Values and their XML shared by the read and write tests.
#[cfg(all(test, any(feature = "read", feature = "write")))]
mod fixtures {
    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::{
        Hatch, Layer, LayerData, LayerPart, LayerParts, LayerProfile, LayerProfiles, Point,
        Point3d, Point6d, Segment, SegmentType, Segments, Sub,
    };

    /// Every `SegmentType` with its XML value.
    pub const SEGMENT_TYPES: [(SegmentType, &str); 5] = [
        (SegmentType::Loop, "loop"),
        (SegmentType::Polyline, "polyline"),
        (SegmentType::Hatch, "hatch"),
        (SegmentType::Polyline3d, "polyline3d"),
        (SegmentType::Polyline6d, "polyline6d"),
    ];

    /// A segment with only its required attributes and no geometry.
    pub fn segment(segmenttype: SegmentType) -> Segment {
        Segment {
            segmenttype,
            profileid: 1,
            partid: 2,
            laserindex: None,
            lasersync: None,
            timeprediction: None,
            jumpprediction: None,
            tag: None,
            point: vec![],
            point3d: vec![],
            point6d: vec![],
            hatch: vec![],
            point_any_extensions: Default::default(),
            point3d_any_extensions: Default::default(),
            point6d_any_extensions: Default::default(),
            hatch_any_extensions: Default::default(),
            any_extensions: Default::default(),
        }
    }

    /// A layer with parts, profiles, data and a segment of every type. The loop segment has
    /// every optional attribute, and its first point every modifier factor; the hatch line has
    /// a `<sub>` with every factor.
    pub fn full_layer() -> (Layer, String) {
        let looped = Segment {
            laserindex: Some(0),
            lasersync: Some(1),
            timeprediction: Some(500),
            jumpprediction: Some(60),
            tag: Some(7),
            point: vec![
                Point {
                    x: 0,
                    y: 0,
                    tag: Some(3),
                    e: Some(0.1.into()),
                    f: Some(0.2.into()),
                    g: Some(0.3.into()),
                    h: Some(0.4.into()),
                    e1: Some(0.0.into()),
                    e2: Some(1.0.into()),
                    f1: Some(0.25.into()),
                    f2: Some(0.75.into()),
                    g1: Some(0.5.into()),
                    g2: Some(0.5.into()),
                    h1: Some(1.0.into()),
                    h2: Some(0.0.into()),
                    sub: vec![],
                },
                Point {
                    x: 100,
                    y: -50,
                    ..Default::default()
                },
                Point {
                    x: 0,
                    y: -50,
                    ..Default::default()
                },
            ],
            ..segment(SegmentType::Loop)
        };
        let polyline = Segment {
            point: vec![
                Point {
                    x: 1,
                    y: 1,
                    ..Default::default()
                },
                Point {
                    x: 2,
                    y: 2,
                    ..Default::default()
                },
            ],
            ..segment(SegmentType::Polyline)
        };
        let hatch = Segment {
            hatch: vec![Hatch {
                x1: 0,
                y1: 0,
                x2: 10,
                y2: 0,
                sub: vec![Sub {
                    t: 0.5.into(),
                    e: Some(1.0.into()),
                    f: Some(0.9.into()),
                    g: Some(0.8.into()),
                    h: Some(0.7.into()),
                    any_extensions: Default::default(),
                }],
                ..Default::default()
            }],
            ..segment(SegmentType::Hatch)
        };
        let polyline3d = Segment {
            point3d: vec![
                Point3d {
                    x: 1,
                    y: 2,
                    z: 3,
                    ..Default::default()
                },
                Point3d {
                    x: 4,
                    y: 5,
                    z: -6,
                    ..Default::default()
                },
            ],
            ..segment(SegmentType::Polyline3d)
        };
        let polyline6d = Segment {
            point6d: vec![
                Point6d {
                    x: 1,
                    y: 2,
                    z: 3,
                    i: 0.0.into(),
                    j: 0.0.into(),
                    k: 0.0.into(),
                    w: 1.0.into(),
                    ..Default::default()
                },
                Point6d {
                    x: 4,
                    y: 5,
                    z: 6,
                    i: 0.5.into(),
                    j: 0.5.into(),
                    k: 0.5.into(),
                    w: 0.5.into(),
                    ..Default::default()
                },
            ],
            ..segment(SegmentType::Polyline6d)
        };

        let layer = Layer {
            parts: Some(LayerParts {
                part: vec![LayerPart {
                    id: 2,
                    uuid: "66666666-6666-6666-6666-666666666666".into(),
                }],
            }),
            profiles: Some(LayerProfiles {
                profile: vec![LayerProfile {
                    id: 1,
                    uuid: "33333333-3333-3333-3333-333333333333".into(),
                }],
            }),
            data: Some(LayerData::default()),
            segments: Some(Segments {
                segment: vec![looped, polyline, hatch, polyline3d, polyline6d],
                any_extensions: Default::default(),
            }),
            any_extensions: Default::default(),
        };
        let xml = format!(
            concat!(
                r#"<layer xmlns="{}">"#,
                r#"<parts><part id="2" uuid="66666666-6666-6666-6666-666666666666" /></parts>"#,
                r#"<profiles><profile id="1" uuid="33333333-3333-3333-3333-333333333333" /></profiles>"#,
                r#"<data />"#,
                r#"<segments>"#,
                r#"<segment type="loop" profileid="1" partid="2" laserindex="0" lasersync="1" timeprediction="500" jumpprediction="60" tag="7">"#,
                r#"<point x="0" y="0" tag="3" e="0.1" f="0.2" g="0.3" h="0.4" e1="0" e2="1" f1="0.25" f2="0.75" g1="0.5" g2="0.5" h1="1" h2="0" />"#,
                r#"<point x="100" y="-50" /><point x="0" y="-50" /></segment>"#,
                r#"<segment type="polyline" profileid="1" partid="2"><point x="1" y="1" /><point x="2" y="2" /></segment>"#,
                r#"<segment type="hatch" profileid="1" partid="2"><hatch x1="0" y1="0" x2="10" y2="0"><sub t="0.5" e="1" f="0.9" g="0.8" h="0.7" /></hatch></segment>"#,
                r#"<segment type="polyline3d" profileid="1" partid="2"><point3d x="1" y="2" z="3" /><point3d x="4" y="5" z="-6" /></segment>"#,
                r#"<segment type="polyline6d" profileid="1" partid="2"><point6d x="1" y="2" z="3" i="0" j="0" k="0" w="1" /><point6d x="4" y="5" z="6" i="0.5" j="0.5" k="0.5" w="0.5" /></segment>"#,
                r#"</segments></layer>"#
            ),
            TOOLPATH_NS
        );
        (layer, xml)
    }

    /// A layer holding one segment, written as XML.
    #[cfg(feature = "read")]
    pub fn layer_with_segment(segment: &str) -> String {
        format!(r#"<layer xmlns="{TOOLPATH_NS}"><segments>{segment}</segments></layer>"#)
    }
}

#[cfg(all(test, feature = "write"))]
mod write_tests {
    use pretty_assertions::assert_eq;

    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::fixtures::{SEGMENT_TYPES, full_layer, segment};
    use super::{Layer, Segments};

    const XML_HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;

    #[test]
    fn toxml_layer_test() {
        let (layer, xml) = full_layer();
        assert_eq!(layer.to_xml().unwrap(), format!("{XML_HEADER}\n{xml}"));
    }

    #[test]
    fn toxml_empty_layer_test() {
        assert_eq!(
            Layer::default().to_xml().unwrap(),
            format!(r#"{XML_HEADER}{}<layer xmlns="{TOOLPATH_NS}" />"#, "\n")
        );
    }

    #[test]
    fn toxml_segmenttype_values_test() {
        for (segmenttype, value) in SEGMENT_TYPES {
            let segments = Segments {
                segment: vec![segment(segmenttype)],
                any_extensions: Default::default(),
            };
            let xml = instant_xml::to_string(&segments).unwrap();
            assert!(
                xml.contains(&format!(r#"<segment type="{value}" "#)),
                "{segmenttype:?}: {xml}"
            );
        }
    }
}

#[cfg(all(test, feature = "read"))]
mod read_tests {
    use pretty_assertions::assert_eq;

    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::Layer;
    use super::fixtures::{SEGMENT_TYPES, full_layer, layer_with_segment, segment};

    #[test]
    fn fromxml_layer_test() {
        let (layer, xml) = full_layer();
        let (read, skipped) = Layer::from_xml(&xml).unwrap();
        assert_eq!(read, layer);
        assert!(skipped.is_empty());
    }

    #[test]
    fn fromxml_layer_with_declaration_and_bytes_test() {
        let (layer, xml) = full_layer();
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{xml}");
        assert_eq!(Layer::from_xml_bytes(xml.as_bytes()).unwrap().0, layer);
    }

    #[test]
    fn fromxml_layer_bytes_not_utf8_fails_test() {
        assert!(Layer::from_xml_bytes(&[0x3c, 0xff, 0xfe]).is_err());
    }

    #[test]
    fn fromxml_empty_layer_test() {
        for xml in [
            format!(r#"<layer xmlns="{TOOLPATH_NS}" />"#),
            format!(r#"<layer xmlns="{TOOLPATH_NS}"><segments></segments></layer>"#),
        ] {
            let (layer, _) = Layer::from_xml(&xml).unwrap();
            assert_eq!(layer.parts, None);
            assert_eq!(layer.profiles, None);
            assert_eq!(layer.data, None);
            assert_eq!(
                layer.segments.map(|s| s.segment.len()).unwrap_or_default(),
                0
            );
        }
    }

    #[test]
    fn fromxml_segmenttype_values_test() {
        for (segmenttype, value) in SEGMENT_TYPES {
            let xml = layer_with_segment(&format!(
                r#"<segment type="{value}" profileid="1" partid="2" />"#
            ));
            let (layer, _) = Layer::from_xml(&xml).unwrap();
            assert_eq!(
                layer.segments.unwrap().segment,
                vec![segment(segmenttype)],
                "{value}"
            );
        }
    }

    #[test]
    fn fromxml_values_with_surrounding_whitespace_test() {
        let plain = Layer::from_xml(&layer_with_segment(
            r#"<segment type="polyline" profileid="1" partid="2"><point x="1" y="2" e="0.5" tag="3" /></segment>"#,
        ))
        .unwrap();
        let spaced = Layer::from_xml(&layer_with_segment(
            r#"<segment type="polyline" profileid="1" partid="2"><point x=" 1" y="2 " e=" 0.5 " tag=" 3" /></segment>"#,
        ))
        .unwrap();
        assert_eq!(spaced, plain);
    }

    #[test]
    fn fromxml_invalid_segment_fails_test() {
        for segment in [
            // Unknown segment type.
            r#"<segment type="spline" profileid="1" partid="2" />"#,
            // Missing required attributes.
            r#"<segment profileid="1" partid="2" />"#,
            r#"<segment type="loop" partid="2" />"#,
            r#"<segment type="loop" profileid="1" />"#,
        ] {
            assert!(
                Layer::from_xml(&layer_with_segment(segment)).is_err(),
                "{segment}"
            );
        }
    }

    #[test]
    fn fromxml_invalid_geometry_fails_test() {
        for (segmenttype, entry) in [
            // A missing coordinate of each entry kind.
            ("polyline", r#"<point x="1" />"#),
            ("hatch", r#"<hatch x1="0" y1="0" x2="10" />"#),
            ("polyline3d", r#"<point3d x="1" y="2" />"#),
            (
                "polyline6d",
                r#"<point6d x="1" y="2" z="3" i="0" j="0" k="0" />"#,
            ),
            // Values that are not numbers.
            ("polyline", r#"<point x="a" y="1" />"#),
            ("polyline", r#"<point x="1" y="1" e="high" />"#),
            (
                "polyline6d",
                r#"<point6d x="1" y="2" z="3" i="0" j="0" k="0" w="one" />"#,
            ),
            // A support point without its position.
            (
                "hatch",
                r#"<hatch x1="0" y1="0" x2="10" y2="0"><sub e="1" /></hatch>"#,
            ),
        ] {
            let xml = layer_with_segment(&format!(
                r#"<segment type="{segmenttype}" profileid="1" partid="2">{entry}</segment>"#
            ));
            assert!(Layer::from_xml(&xml).is_err(), "{entry}");
        }
    }
}
