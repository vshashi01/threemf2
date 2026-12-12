//! 3MF Toolpath Extension types
//!
//! This module provides the data structures of the 3MF Toolpath Extension 1.0.0
//! (`http://schemas.3mf.io/3dmanufacturing/toolpath/2026/03`), which describes how a build is
//! fabricated: the process profiles, the laser sources and the per-layer toolpath parts.
//!
//! This module holds the part of the extension that lives in the model document: the
//! [`ToolpathResource`](crate::model::domain::toolpath::ToolpathResource) in `<resources>`
//! and the `tp:toolpathid` attribute on `<build>`
//! ([`Build::toolpathid`](crate::model::domain::build::Build::toolpathid)). The layer parts
//! that a [`ToolpathLayer`](crate::model::domain::toolpath::ToolpathLayer) points to are
//! separate OPC parts, kept as bytes in `ThreemfPackage::toolpath_layers`; their types are in
//! [`toolpath_layer`](crate::model::domain::toolpath_layer).
//!
//! # Example XML Structure
//!
//! ```xml
//! <tp:toolpathresource id="10" uuid="..." unitfactor="0.001">
//!   <tp:lasersources default="0">
//!     <tp:lasersource index="0" name="laser 1"/>
//!   </tp:lasersources>
//!   <tp:toolpathprofiles>
//!     <tp:toolpathprofile uuid="..." name="contour" laserpower="200" laserspeed="800">
//!       <tp:modifier attribute="laserpower" type="linear" minvalue="0" maxvalue="300" factor="e"/>
//!     </tp:toolpathprofile>
//!   </tp:toolpathprofiles>
//!   <tp:toolpathlayers zbottom="0">
//!     <tp:toolpathlayer ztop="30" path="/Toolpath/Layers/layer00001.xml"/>
//!   </tp:toolpathlayers>
//! </tp:toolpathresource>
//! ```

use crate::model::domain::any_extensions::{AnyAttributeExtensions, AnyExtensions};
#[cfg(any(feature = "read", feature = "write", feature = "any"))]
use crate::model::domain::xml::xml_struct;
use crate::model::{
    Double, PathResource, ResourceId, ResourceIndexCollection, StrResource, UuidResource,
};
#[cfg(any(feature = "read", feature = "write"))]
use crate::threemf_namespaces::TOOLPATH_NS;

#[cfg(feature = "write")]
use instant_xml::ToXml;

#[cfg(feature = "read")]
use instant_xml::FromXml;

/// The kind of motion a toolpath resource describes (`ST_ToolpathType`).
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(any(feature = "write", feature = "read"), xml(scalar, ns(TOOLPATH_NS)))]
pub enum ToolpathType {
    /// Planar (2.5-axis) toolpaths: 2D geometry per layer at a fixed z height. The default.
    #[default]
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "planar"))]
    Planar,

    /// 3-axis toolpaths: polylines whose points carry a full z coordinate.
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "3axis"))]
    ThreeAxis,

    /// 6-axis toolpaths: points with 3 linear and 3 rotational values.
    #[cfg_attr(any(feature = "write", feature = "read"), xml(rename = "6axis"))]
    SixAxis,
}

/// How a profile modifier maps its factor onto the profile attribute (`ST_ModifierType`).
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, ns(TOOLPATH_NS), rename_all = "lowercase")
)]
pub enum ModifierType {
    /// One factor value per point or hatch.
    Constant,

    /// A factor value at the start and at the end of a line, interpolated linearly.
    Linear,

    /// Factor values at support points (`<sub>`) along a line.
    Nonlinear,
}

/// The per-point factor a profile modifier reads (`ST_ModifierFactor`).
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, ns(TOOLPATH_NS), rename_all = "lowercase")
)]
pub enum ModifierFactor {
    /// The `e` factor.
    E,
    /// The `f` factor.
    F,
    /// The `g` factor.
    G,
    /// The `h` factor.
    H,
}

/// A toolpath resource (`<tp:toolpathresource>`): the profiles, laser sources and layer
/// references of one fabrication process.
#[derive(Debug, PartialEq, Clone)]
pub struct ToolpathResource {
    /// Resource id, unique in the model document.
    pub id: ResourceId,

    /// Globally unique identifier of the resource.
    pub uuid: UuidResource,

    /// Positive factor that scales the integer toolpath coordinates to document units.
    pub unitfactor: Double,

    /// The kind of toolpath. `None` means [`ToolpathType::Planar`].
    pub toolpathtype: Option<ToolpathType>,

    /// The laser sources of the machine, if declared.
    pub lasersources: Option<LaserSources>,

    /// The process profiles that the layer segments reference.
    pub toolpathprofiles: Option<ToolpathProfiles>,

    /// The references to the layer parts.
    pub toolpathlayers: Option<ToolpathLayers>,

    /// Vendor-defined data (`<tp:toolpathdata>`), which holds only foreign content.
    pub toolpathdata: Option<ToolpathData>,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathResource {
        tag: "toolpathresource",
        ns: TOOLPATH_NS,
        attributes: {
            id: ResourceId,
            uuid: UuidResource,
            unitfactor: Double,
            toolpathtype: Option<ToolpathType>,
        },
        elements: {
            lasersources: Option<LaserSources>,
            toolpathprofiles: Option<ToolpathProfiles>,
            toolpathlayers: Option<ToolpathLayers>,
            toolpathdata: Option<ToolpathData>,
        },
        any: AnyAttributeExtensions,
        self_closing: true,
    }
}

/// The list of toolpath profiles (`<tp:toolpathprofiles>`).
#[derive(Debug, PartialEq, Clone, Default)]
pub struct ToolpathProfiles {
    /// The profiles. Each name is unique within the toolpath resource.
    pub toolpathprofile: Vec<ToolpathProfile>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathProfiles {
        tag: "toolpathprofiles",
        ns: TOOLPATH_NS,
        attributes: {},
        elements: { toolpathprofile: Vec<ToolpathProfile> },
        any: (),
    }
}

/// A process profile (`<tp:toolpathprofile>`) that a machine uses to turn toolpath geometry into
/// machine instructions.
///
/// Speeds are in mm/s, lengths in mm, power in W and wait times in microseconds. Machine-specific
/// parameters are foreign attributes in the vendor's namespace (see
/// [`any_extensions`](Self::any_extensions)).
#[derive(Debug, PartialEq, Clone)]
pub struct ToolpathProfile {
    /// Unique identifier of the profile; layer parts reference profiles by it.
    pub uuid: UuidResource,

    /// Name of the profile, unique within the toolpath resource.
    pub name: StrResource,

    /// Laser processes: laser power in W. `0` means no laser output.
    pub laserpower: Option<Double>,

    /// Laser processes: speed of the laser spot while marking, in mm/s.
    pub laserspeed: Option<Double>,

    /// Laser processes: speed of the laser spot while not marking, in mm/s.
    pub jumpspeed: Option<Double>,

    /// Laser processes: offset of the focal plane in mm, positive above the powder bed.
    pub laserfocus: Option<Double>,

    /// Laser processes: radius of the laser spot in mm.
    pub spotradius: Option<Double>,

    /// Laser processes: index of the laser source to use.
    pub laserindex: Option<u32>,

    /// Deposition processes: speed of the deposition head while extruding, in mm/s.
    pub depositionspeed: Option<Double>,

    /// Deposition processes: width of the deposited bead.
    pub beadwidth: Option<Double>,

    /// Deposition processes: height of the deposited bead.
    pub beadheight: Option<Double>,

    /// Additional wait time before the segment, in microseconds.
    pub prewaittime: Option<Double>,

    /// Additional wait time after the segment, in microseconds.
    pub postwaittime: Option<Double>,

    /// Modifiers that scale a profile attribute by per-point factors of the layer data.
    pub modifier: Vec<ToolpathProfileModifier>,

    /// Foreign attributes (`xs:anyAttribute`), such as machine-specific parameters.
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathProfile {
        tag: "toolpathprofile",
        ns: TOOLPATH_NS,
        attributes: {
            uuid: UuidResource,
            name: StrResource,
            laserpower: Option<Double>,
            laserspeed: Option<Double>,
            jumpspeed: Option<Double>,
            laserfocus: Option<Double>,
            spotradius: Option<Double>,
            laserindex: Option<u32>,
            depositionspeed: Option<Double>,
            beadwidth: Option<Double>,
            beadheight: Option<Double>,
            prewaittime: Option<Double>,
            postwaittime: Option<Double>,
        },
        elements: { modifier: Vec<ToolpathProfileModifier> },
        any: AnyAttributeExtensions,
        self_closing: true,
    }
}

/// A profile modifier (`<tp:modifier>`): scales the profile attribute named by
/// [`attribute`](Self::attribute) between [`minvalue`](Self::minvalue) and
/// [`maxvalue`](Self::maxvalue) by a per-point factor of the layer data.
#[derive(Debug, PartialEq, Clone)]
pub struct ToolpathProfileModifier {
    /// Name of the profile attribute that is modulated, such as `laserpower`.
    pub attribute: StrResource,

    /// How the factor is applied along a segment.
    pub modifiertype: ModifierType,

    /// Value of the attribute at factor `0`.
    pub minvalue: Double,

    /// Value of the attribute at factor `1`.
    pub maxvalue: Double,

    /// The per-point factor that drives the modifier.
    pub factor: ModifierFactor,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathProfileModifier {
        tag: "modifier",
        ns: TOOLPATH_NS,
        attributes: {
            attribute: StrResource,
            modifiertype: ModifierType => "type",
            minvalue: Double,
            maxvalue: Double,
            factor: ModifierFactor,
        },
        any: AnyAttributeExtensions,
    }
}

/// The references to the layer parts (`<tp:toolpathlayers>`), bottom to top.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct ToolpathLayers {
    /// Bottom of the first layer in toolpath units. `None` means `0`.
    pub zbottom: Option<u32>,

    /// The layers, in increasing height.
    pub toolpathlayer: Vec<ToolpathLayer>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathLayers {
        tag: "toolpathlayers",
        ns: TOOLPATH_NS,
        attributes: { zbottom: Option<u32> },
        elements: { toolpathlayer: Vec<ToolpathLayer> },
        any: (),
    }
}

/// A reference to a layer part (`<tp:toolpathlayer>`).
///
/// The model part also has an OPC relationship of type
/// [`TOOLPATH_LAYER_RELATIONSHIP_TYPE`](crate::threemf_namespaces::TOOLPATH_LAYER_RELATIONSHIP_TYPE)
/// whose target is [`path`](Self::path).
#[derive(Debug, PartialEq, Clone)]
pub struct ToolpathLayer {
    /// Top of the layer in toolpath units.
    pub ztop: Option<u32>,

    /// Absolute path of the layer part in the package.
    pub path: PathResource,

    /// Foreign attributes (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathLayer {
        tag: "toolpathlayer",
        ns: TOOLPATH_NS,
        attributes: {
            ztop: Option<u32>,
            path: PathResource,
        },
        any: AnyAttributeExtensions,
    }
}

/// Vendor-defined data of a toolpath resource (`<tp:toolpathdata>`).
///
/// Its content is foreign markup only, kept in [`any_extensions`](Self::any_extensions) with the
/// `any` feature. Without it, the element is read and written back empty.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct ToolpathData {
    /// Foreign attributes and child elements (`xs:anyAttribute` / `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    ToolpathData {
        tag: "toolpathdata",
        ns: TOOLPATH_NS,
        attributes: {},
        any: AnyExtensions,
    }
}

/// The laser sources of the machine (`<tp:lasersources>`).
#[derive(Debug, PartialEq, Clone, Default)]
pub struct LaserSources {
    /// Index of the laser used when neither a segment nor its profile selects one.
    pub default_laser: Option<u32>,

    /// The laser sources. The schema requires at least one.
    pub lasersource: Vec<LaserSource>,

    /// Groups of lasers that run synchronously.
    pub syncgroup: Vec<SyncGroup>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LaserSources {
        tag: "lasersources",
        ns: TOOLPATH_NS,
        attributes: { default_laser: Option<u32> => "default" },
        elements: {
            lasersource: Vec<LaserSource>,
            syncgroup: Vec<SyncGroup>,
        },
        any: (),
    }
}

/// A laser source (`<tp:lasersource>`) with its optional scan field, in toolpath units.
///
/// The scan field bounds (`minx`, `maxx`, `miny`, `maxy`) are given all together or not at all,
/// as are `centerx` and `centery`.
#[derive(Debug, PartialEq, Clone)]
pub struct LaserSource {
    /// Index of the laser, referenced by profiles, segments and sync groups.
    pub index: u32,

    /// Name of the laser.
    pub name: StrResource,

    /// Lower x bound of the scan field.
    pub minx: Option<i32>,

    /// Upper x bound of the scan field.
    pub maxx: Option<i32>,

    /// Lower y bound of the scan field.
    pub miny: Option<i32>,

    /// Upper y bound of the scan field.
    pub maxy: Option<i32>,

    /// x coordinate of the scan field center.
    pub centerx: Option<i32>,

    /// y coordinate of the scan field center.
    pub centery: Option<i32>,

    /// Radius that rounds the corners of the scan field.
    pub cornerradius: Option<u32>,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    LaserSource {
        tag: "lasersource",
        ns: TOOLPATH_NS,
        attributes: {
            index: u32,
            name: StrResource,
            minx: Option<i32>,
            maxx: Option<i32>,
            miny: Option<i32>,
            maxy: Option<i32>,
            centerx: Option<i32>,
            centery: Option<i32>,
            cornerradius: Option<u32>,
        },
        any: (),
    }
}

/// A group of lasers that run synchronously (`<tp:syncgroup>`).
#[derive(Debug, PartialEq, Clone)]
pub struct SyncGroup {
    /// Id of the group, referenced by the `lasersync` attribute of layer segments.
    pub id: u32,

    /// Indices of the lasers in the group.
    pub lasers: ResourceIndexCollection,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    SyncGroup {
        tag: "syncgroup",
        ns: TOOLPATH_NS,
        attributes: {
            id: u32,
            lasers: ResourceIndexCollection,
        },
        any: (),
    }
}
