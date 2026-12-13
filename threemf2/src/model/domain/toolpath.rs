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

/// Values and their XML shared by the read and write tests.
#[cfg(all(test, any(feature = "read", feature = "write")))]
mod fixtures {
    use crate::model::ResourceIndexCollection;
    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::{
        LaserSource, LaserSources, ModifierFactor, ModifierType, SyncGroup, ToolpathData,
        ToolpathLayer, ToolpathLayers, ToolpathProfile, ToolpathProfileModifier, ToolpathProfiles,
        ToolpathResource, ToolpathType,
    };

    /// Every `ToolpathType` with its XML value.
    pub const TOOLPATH_TYPES: [(ToolpathType, &str); 3] = [
        (ToolpathType::Planar, "planar"),
        (ToolpathType::ThreeAxis, "3axis"),
        (ToolpathType::SixAxis, "6axis"),
    ];

    /// A resource with only its required attributes.
    pub fn minimal_resource() -> (ToolpathResource, String) {
        (
            ToolpathResource {
                id: 10,
                uuid: "22222222-2222-2222-2222-222222222222".into(),
                unitfactor: 0.001.into(),
                toolpathtype: None,
                lasersources: None,
                toolpathprofiles: None,
                toolpathlayers: None,
                toolpathdata: None,
                any_extensions: Default::default(),
            },
            format!(
                r#"<toolpathresource xmlns="{TOOLPATH_NS}" id="10" uuid="22222222-2222-2222-2222-222222222222" unitfactor="0.001" />"#
            ),
        )
    }

    /// A resource with every child element.
    pub fn full_resource() -> (ToolpathResource, String) {
        let (profiles, _) = profiles();
        let (lasers, _) = laser_sources();
        let (layers, _) = layers();
        (
            ToolpathResource {
                toolpathtype: Some(ToolpathType::ThreeAxis),
                lasersources: Some(lasers),
                toolpathprofiles: Some(profiles),
                toolpathlayers: Some(layers),
                toolpathdata: Some(ToolpathData::default()),
                ..minimal_resource().0
            },
            format!(
                r#"<toolpathresource xmlns="{TOOLPATH_NS}" id="10" uuid="22222222-2222-2222-2222-222222222222" unitfactor="0.001" toolpathtype="3axis">{}{}{}<toolpathdata /></toolpathresource>"#,
                LASER_SOURCES_XML, PROFILES_XML, LAYERS_XML
            ),
        )
    }

    const LASER_SOURCES_XML: &str = r#"<lasersources default="1"><lasersource index="0" name="left" minx="-100" maxx="100" miny="-50" maxy="50" cornerradius="5" /><lasersource index="1" name="right" centerx="200" centery="0" /><syncgroup id="1" lasers="0 1" /></lasersources>"#;

    /// Two lasers, one with a scan field and one with a center, and a sync group.
    pub fn laser_sources() -> (LaserSources, String) {
        (
            LaserSources {
                default_laser: Some(1),
                lasersource: vec![
                    LaserSource {
                        index: 0,
                        name: "left".into(),
                        minx: Some(-100),
                        maxx: Some(100),
                        miny: Some(-50),
                        maxy: Some(50),
                        centerx: None,
                        centery: None,
                        cornerradius: Some(5),
                    },
                    LaserSource {
                        index: 1,
                        name: "right".into(),
                        minx: None,
                        maxx: None,
                        miny: None,
                        maxy: None,
                        centerx: Some(200),
                        centery: Some(0),
                        cornerradius: None,
                    },
                ],
                syncgroup: vec![SyncGroup {
                    id: 1,
                    lasers: ResourceIndexCollection::from_vec(vec![0, 1]),
                }],
            },
            with_ns(LASER_SOURCES_XML, "lasersources"),
        )
    }

    const PROFILES_XML: &str = r#"<toolpathprofiles><toolpathprofile uuid="33333333-3333-3333-3333-333333333333" name="laser" laserpower="200" laserspeed="800" jumpspeed="2000" laserfocus="-0.5" spotradius="0.05" laserindex="0" prewaittime="10" postwaittime="20"><modifier attribute="laserpower" type="constant" minvalue="0" maxvalue="300" factor="e" /><modifier attribute="laserspeed" type="linear" minvalue="100" maxvalue="900" factor="f" /><modifier attribute="laserfocus" type="nonlinear" minvalue="-1" maxvalue="1" factor="g" /><modifier attribute="spotradius" type="constant" minvalue="0.01" maxvalue="0.1" factor="h" /></toolpathprofile><toolpathprofile uuid="44444444-4444-4444-4444-444444444444" name="bead" depositionspeed="25" beadwidth="0.4" beadheight="0.2" /></toolpathprofiles>"#;

    fn modifier(
        attribute: &str,
        modifiertype: ModifierType,
        minvalue: f64,
        maxvalue: f64,
        factor: ModifierFactor,
    ) -> ToolpathProfileModifier {
        ToolpathProfileModifier {
            attribute: attribute.into(),
            modifiertype,
            minvalue: minvalue.into(),
            maxvalue: maxvalue.into(),
            factor,
            any_extensions: Default::default(),
        }
    }

    /// A laser profile with every laser attribute and modifiers using every modifier type and
    /// factor, and a deposition profile.
    pub fn profiles() -> (ToolpathProfiles, String) {
        (
            ToolpathProfiles {
                toolpathprofile: vec![
                    ToolpathProfile {
                        uuid: "33333333-3333-3333-3333-333333333333".into(),
                        name: "laser".into(),
                        laserpower: Some(200.0.into()),
                        laserspeed: Some(800.0.into()),
                        jumpspeed: Some(2000.0.into()),
                        laserfocus: Some((-0.5).into()),
                        spotradius: Some(0.05.into()),
                        laserindex: Some(0),
                        depositionspeed: None,
                        beadwidth: None,
                        beadheight: None,
                        prewaittime: Some(10.0.into()),
                        postwaittime: Some(20.0.into()),
                        modifier: vec![
                            modifier(
                                "laserpower",
                                ModifierType::Constant,
                                0.0,
                                300.0,
                                ModifierFactor::E,
                            ),
                            modifier(
                                "laserspeed",
                                ModifierType::Linear,
                                100.0,
                                900.0,
                                ModifierFactor::F,
                            ),
                            modifier(
                                "laserfocus",
                                ModifierType::Nonlinear,
                                -1.0,
                                1.0,
                                ModifierFactor::G,
                            ),
                            modifier(
                                "spotradius",
                                ModifierType::Constant,
                                0.01,
                                0.1,
                                ModifierFactor::H,
                            ),
                        ],
                        any_extensions: Default::default(),
                    },
                    ToolpathProfile {
                        uuid: "44444444-4444-4444-4444-444444444444".into(),
                        name: "bead".into(),
                        laserpower: None,
                        laserspeed: None,
                        jumpspeed: None,
                        laserfocus: None,
                        spotradius: None,
                        laserindex: None,
                        depositionspeed: Some(25.0.into()),
                        beadwidth: Some(0.4.into()),
                        beadheight: Some(0.2.into()),
                        prewaittime: None,
                        postwaittime: None,
                        modifier: vec![],
                        any_extensions: Default::default(),
                    },
                ],
            },
            with_ns(PROFILES_XML, "toolpathprofiles"),
        )
    }

    const LAYERS_XML: &str = r#"<toolpathlayers zbottom="0"><toolpathlayer ztop="30" path="/Toolpath/Layers/layer00001.xml" /><toolpathlayer path="/Toolpath/Layers/layer00002.xml" /></toolpathlayers>"#;

    /// Two layer references, the second without `ztop`.
    pub fn layers() -> (ToolpathLayers, String) {
        (
            ToolpathLayers {
                zbottom: Some(0),
                toolpathlayer: vec![
                    ToolpathLayer {
                        ztop: Some(30),
                        path: "/Toolpath/Layers/layer00001.xml".try_into().unwrap(),
                        any_extensions: Default::default(),
                    },
                    ToolpathLayer {
                        ztop: None,
                        path: "/Toolpath/Layers/layer00002.xml".try_into().unwrap(),
                        any_extensions: Default::default(),
                    },
                ],
            },
            with_ns(LAYERS_XML, "toolpathlayers"),
        )
    }

    /// Adds the default namespace declaration to the root element of `xml`.
    pub fn with_ns(xml: &str, tag: &str) -> String {
        xml.replacen(
            &format!("<{tag}"),
            &format!(r#"<{tag} xmlns="{TOOLPATH_NS}""#),
            1,
        )
    }
}

#[cfg(all(test, feature = "write"))]
mod write_tests {
    use instant_xml::to_string;
    use pretty_assertions::assert_eq;

    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::fixtures::{
        TOOLPATH_TYPES, full_resource, laser_sources, layers, minimal_resource, profiles,
    };
    use super::{ToolpathData, ToolpathResource};

    #[test]
    fn toxml_minimal_toolpathresource_test() {
        let (resource, xml) = minimal_resource();
        assert_eq!(to_string(&resource).unwrap(), xml);
    }

    #[test]
    fn toxml_full_toolpathresource_test() {
        let (resource, xml) = full_resource();
        assert_eq!(to_string(&resource).unwrap(), xml);
    }

    #[test]
    fn toxml_toolpathtype_values_test() {
        for (toolpathtype, value) in TOOLPATH_TYPES {
            let resource = ToolpathResource {
                toolpathtype: Some(toolpathtype),
                ..minimal_resource().0
            };
            let xml = to_string(&resource).unwrap();
            assert!(
                xml.contains(&format!(r#" toolpathtype="{value}""#)),
                "{toolpathtype:?}: {xml}"
            );
        }
    }

    #[test]
    fn toxml_lasersources_test() {
        let (lasers, xml) = laser_sources();
        assert_eq!(to_string(&lasers).unwrap(), xml);
    }

    #[test]
    fn toxml_toolpathprofiles_test() {
        let (profiles, xml) = profiles();
        assert_eq!(to_string(&profiles).unwrap(), xml);
    }

    #[test]
    fn toxml_toolpathlayers_test() {
        let (layers, xml) = layers();
        assert_eq!(to_string(&layers).unwrap(), xml);
    }

    #[test]
    fn toxml_empty_toolpathdata_test() {
        assert_eq!(
            to_string(&ToolpathData::default()).unwrap(),
            format!(r#"<toolpathdata xmlns="{TOOLPATH_NS}" />"#)
        );
    }
}

#[cfg(all(test, feature = "read"))]
mod read_tests {
    use instant_xml::from_str;
    use pretty_assertions::assert_eq;

    use crate::threemf_namespaces::TOOLPATH_NS;

    use super::fixtures::{
        TOOLPATH_TYPES, full_resource, laser_sources, layers, minimal_resource, profiles, with_ns,
    };
    use super::{
        LaserSources, ToolpathData, ToolpathLayers, ToolpathProfiles, ToolpathResource,
        ToolpathType,
    };

    #[test]
    fn fromxml_minimal_toolpathresource_test() {
        let (resource, xml) = minimal_resource();
        assert_eq!(from_str::<ToolpathResource>(&xml).unwrap(), resource);
    }

    #[test]
    fn fromxml_full_toolpathresource_test() {
        let (resource, xml) = full_resource();
        assert_eq!(from_str::<ToolpathResource>(&xml).unwrap(), resource);
    }

    #[test]
    fn fromxml_toolpathtype_values_test() {
        for (toolpathtype, value) in TOOLPATH_TYPES {
            let xml = format!(
                r#"<toolpathresource xmlns="{TOOLPATH_NS}" id="1" uuid="u" unitfactor="1" toolpathtype="{value}" />"#
            );
            let resource = from_str::<ToolpathResource>(&xml).unwrap();
            assert_eq!(resource.toolpathtype, Some(toolpathtype), "{value}");
        }
        assert_eq!(ToolpathType::default(), ToolpathType::Planar);
    }

    #[test]
    fn fromxml_unknown_toolpathtype_fails_test() {
        let xml = format!(
            r#"<toolpathresource xmlns="{TOOLPATH_NS}" id="1" uuid="u" unitfactor="1" toolpathtype="4axis" />"#
        );
        assert!(from_str::<ToolpathResource>(&xml).is_err());
    }

    #[test]
    fn fromxml_lasersources_test() {
        let (lasers, xml) = laser_sources();
        assert_eq!(from_str::<LaserSources>(&xml).unwrap(), lasers);
    }

    #[test]
    fn fromxml_toolpathprofiles_test() {
        let (profiles, xml) = profiles();
        assert_eq!(from_str::<ToolpathProfiles>(&xml).unwrap(), profiles);
    }

    #[test]
    fn fromxml_unknown_modifier_values_fail_test() {
        for modifier in [
            r#"<modifier attribute="laserpower" type="cubic" minvalue="0" maxvalue="1" factor="e" />"#,
            r#"<modifier attribute="laserpower" type="linear" minvalue="0" maxvalue="1" factor="x" />"#,
            r#"<modifier attribute="laserpower" type="linear" minvalue="0" maxvalue="1" />"#,
        ] {
            let xml = with_ns(
                &format!(
                    r#"<toolpathprofiles><toolpathprofile uuid="u" name="n">{modifier}</toolpathprofile></toolpathprofiles>"#
                ),
                "toolpathprofiles",
            );
            assert!(from_str::<ToolpathProfiles>(&xml).is_err(), "{modifier}");
        }
    }

    #[test]
    fn fromxml_toolpathlayers_test() {
        let (layers, xml) = layers();
        assert_eq!(from_str::<ToolpathLayers>(&xml).unwrap(), layers);
    }

    #[test]
    fn fromxml_required_attributes_test() {
        // A layer reference without a path and a laser source without a name.
        let layer = with_ns(
            r#"<toolpathlayers><toolpathlayer ztop="30" /></toolpathlayers>"#,
            "toolpathlayers",
        );
        assert!(from_str::<ToolpathLayers>(&layer).is_err());

        let laser = with_ns(
            r#"<lasersources><lasersource index="0" /></lasersources>"#,
            "lasersources",
        );
        assert!(from_str::<LaserSources>(&laser).is_err());
    }

    #[test]
    fn fromxml_empty_toolpathdata_test() {
        let xml = format!(r#"<toolpathdata xmlns="{TOOLPATH_NS}"></toolpathdata>"#);
        assert_eq!(
            from_str::<ToolpathData>(&xml).unwrap(),
            ToolpathData::default()
        );
    }
}
