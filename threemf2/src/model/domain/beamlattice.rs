use crate::model::domain::any_extensions::{
    AnyElementExtensions, AnyExtensions, ItemAnyExtensions,
};
#[cfg(any(feature = "read", feature = "write", feature = "any"))]
use crate::model::domain::xml::xml_struct;
use crate::{
    model::{Double, OptionalResourceId, OptionalResourceIndex, ResourceIndex, StrResource},
    threemf_namespaces::{BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_NS},
};

#[cfg(feature = "write")]
use crate::threemf_namespaces::BEAM_LATTICE_BALLS_PREFIX;
#[cfg(feature = "write")]
use instant_xml::ToXml;

#[cfg(feature = "read")]
use instant_xml::FromXml;

/// A beam lattice provides information about lattice data, in the form of a simplistic node-beam model
#[derive(Debug, PartialEq, Clone)]
pub struct BeamLattice {
    /// A producer MUST specify the minimal length of all beams in the lattice.
    /// The producer SHOULD NOT produce zero length beams (i.e. shorter than minlength).
    /// The consumer MUST ignore all beams with length shorter than minlength.
    pub minlength: Double,

    /// Default uniform radius value for the beams.
    pub radius: Double,

    /// Specifies whether balls are created at beam vertices
    pub ballmode: Option<BallMode>,

    /// Default uniform radius value for the balls. Required if ballmode is different to "none".
    pub ballradius: Option<Double>,

    /// Specifies the clipping mode of the beam lattice
    pub clippingmode: Option<ClippingMode>,

    /// References the clippingmesh object. Required if clippingmode is different to "none".
    pub clippingmesh: OptionalResourceId,

    /// References a mesh object that represents the intentional shape of the lattice geometry
    pub representationmesh: OptionalResourceId,

    /// Overrides the object-level pid as default for all beams
    pub pid: OptionalResourceId,

    /// Overrides the object-level pindex as default for all beams
    pub pindex: OptionalResourceIndex,

    /// Default capping mode for beam ends
    ///
    /// See [`CapMode`] for more details.
    pub cap: Option<CapMode>,

    /// Beams in this beam lattice.
    pub beams: Beams,

    /// Optional balls in this beam lattice.
    pub balls: Option<Balls>,

    /// Optional beam sets in this beam lattice.
    pub beamsets: Option<BeamSets>,

    /// Foreign attributes and child elements (`xs:anyAttribute` / `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    BeamLattice {
        tag: "beamlattice",
        ns: BEAM_LATTICE_NS,
        prefixes: [(BEAM_LATTICE_BALLS_PREFIX, BEAM_LATTICE_BALLS_NS)],
        force_prefix: false,
        attributes: {
            minlength: Double,
            radius: Double,
            ballmode: Option<BallMode> => (BEAM_LATTICE_BALLS_NS),
            ballradius: Option<Double> => (BEAM_LATTICE_BALLS_NS),
            clippingmode: Option<ClippingMode> => (BEAM_LATTICE_NS),
            clippingmesh: OptionalResourceId,
            representationmesh: OptionalResourceId,
            pid: OptionalResourceId,
            pindex: OptionalResourceIndex,
            cap: Option<CapMode> => (BEAM_LATTICE_NS),
        },
        elements: {
            beams: Beams,
            balls: Option<Balls> => (BEAM_LATTICE_BALLS_NS),
            beamsets: Option<BeamSets>,
        },
        any: AnyExtensions,
    }
}

/// Ball mode for beam lattices - specifies whether balls are created at beam vertices
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Default, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, ns(BEAM_LATTICE_BALLS_NS), rename_all = "lowercase")
)]
pub enum BallMode {
    /// No balls are created at beam vertices
    #[default]
    None,

    /// Balls are created at vertices with a corresponding ball element specified in [`Ball`].
    /// Other vertices do not get a ball.
    Mixed,

    /// Balls are created at every vertex that maps to the end of a beam
    All,
}

impl From<String> for BallMode {
    fn from(value: String) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "none" => BallMode::None,
            "mixed" => BallMode::Mixed,
            "all" => BallMode::All,
            _ => BallMode::None,
        }
    }
}

/// Clipping mode for beam lattices
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Default, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, rename_all = "lowercase")
)]
pub enum ClippingMode {
    /// The lattice is not clipped at any mesh boundary
    #[default]
    None,

    /// The lattice is clipped by the volume described by the referenced clippingmesh.
    /// All geometry inside the volume (according to the positive fill rule) is retained.
    Inside,

    /// The lattice is clipped by the volume described by the referenced clippingmesh.
    /// All geometry outside the volume (according to the positive fill rule) is retained.
    Outside,
}

impl From<String> for ClippingMode {
    fn from(value: String) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "none" => ClippingMode::None,
            "inside" => ClippingMode::Inside,
            "outside" => ClippingMode::Outside,
            _ => ClippingMode::None,
        }
    }
}

/// Capping mode for beam ends
#[cfg_attr(feature = "read", derive(FromXml))]
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Default, Debug, PartialEq, Eq, Clone)]
#[cfg_attr(
    any(feature = "write", feature = "read"),
    xml(scalar, rename_all = "lowercase")
)]
pub enum CapMode {
    /// The beam end will be closed at its end nodes by a half sphere
    Hemisphere,

    /// The beam end will be closed at its end nodes by a sphere
    #[default]
    Sphere,

    /// The beam end will be closed with a flat end and therefore have a cylindrical or conical shape
    Butt,
}

/// The names of the schema (`ST_CapMode`), exactly as written: an enumeration of `xs:string` keeps
/// its whitespace, so a name with whitespace around it is invalid, as with the derived reader.
#[cfg(feature = "read")]
impl crate::model::domain::types::XmlValue for CapMode {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        match bytes {
            b"sphere" => Some(Self::Sphere),
            b"hemisphere" => Some(Self::Hemisphere),
            b"butt" => Some(Self::Butt),
            _ => None,
        }
    }
}

impl From<String> for CapMode {
    fn from(value: String) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "hemisphere" => CapMode::Hemisphere,
            "sphere" => CapMode::Sphere,
            "butt" => CapMode::Butt,
            _ => CapMode::Sphere,
        }
    }
}

/// A container for beams
#[derive(Debug, PartialEq, Clone)]
pub struct Beams {
    /// Field of beams
    pub beam: Vec<Beam>,

    /// Foreign child elements (`xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyElementExtensions,
    /// Foreign attributes and child elements of the individual `beam` entries, by index in [`Self::beam`].
    ///
    /// Only populated with the `any` feature.
    pub beam_any_extensions: ItemAnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Beams {
        tag: "beams",
        ns: BEAM_LATTICE_NS,
        force_prefix: false,
        attributes: {
        },
        items: {
            beam: Beam => beam_any_extensions,
        },
        any: AnyElementExtensions,
    }
}

/// A single beam of the beamlattice
///
/// A beam is the core geometry within beam lattice. It has 2 vertices that defines
/// the end of the beam usually called beam nodes. Each beam nodes can have its own
/// thickness.
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Clone)]
#[cfg_attr(feature = "write", xml(ns(BEAM_LATTICE_NS), rename = "beam"))]
pub struct Beam {
    /// References a zero-based index into the vertices of this mesh. Defines the first vertex of the beam.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub v1: ResourceIndex,

    /// References a zero-based index into the vertices of this mesh. Defines the second vertex of the beam.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub v2: ResourceIndex,

    /// Defines the radius of the first vertex of beam. If not given, defaults to beamlattice radius.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub r1: Option<Double>,

    /// Defines the radius of the second vertex of the beam. If not given, defaults to r1.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub r2: Option<Double>,

    /// Overrides the beamlattice-level pindex for the first vertex of the beam
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p1: OptionalResourceIndex,

    /// Overrides the beamlattice-level pindex for the second vertex of the beam
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p2: OptionalResourceIndex,

    /// Overrides the beamlattice-level pid for the beam
    #[cfg_attr(feature = "write", xml(attribute))]
    pub pid: OptionalResourceId,

    /// Capping mode for the first end of the beam
    #[cfg_attr(feature = "write", xml(attribute))]
    pub cap1: Option<CapMode>,

    /// Capping mode for the second end of the beam
    #[cfg_attr(feature = "write", xml(attribute))]
    pub cap2: Option<CapMode>,
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    Beam {
        tag: "beam",
        ns: BEAM_LATTICE_NS,
        force_prefix: false,
        attributes: {
            v1: ResourceIndex = required,
            v2: ResourceIndex = required,
            r1: Option<Double> = optional,
            r2: Option<Double> = optional,
            p1: OptionalResourceIndex = optional,
            p2: OptionalResourceIndex = optional,
            pid: OptionalResourceId = optional,
            cap1: Option<CapMode> = optional,
            cap2: Option<CapMode> = optional,
        },
    }
}

/// A Collection of Ball elements. See [`Ball`] for more details.
#[derive(Debug, PartialEq, Clone)]
pub struct Balls {
    /// Field of balls
    pub ball: Vec<Ball>,

    /// Foreign child elements (`xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyElementExtensions,
    /// Foreign attributes and child elements of the individual `ball` entries, by index in [`Self::ball`].
    ///
    /// Only populated with the `any` feature.
    pub ball_any_extensions: ItemAnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Balls {
        tag: "balls",
        ns: BEAM_LATTICE_BALLS_NS,
        attributes: {
        },
        items: {
            ball: Ball => ball_any_extensions,
        },
        any: AnyElementExtensions,
    }
}

/// A ball element defines a sphere of a given radius centered at the position of the vertex
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Clone)]
#[cfg_attr(
    feature = "write",
    xml(ns(BEAM_LATTICE_BALLS_NS), rename = "ball", force_prefix)
)]
pub struct Ball {
    /// References a zero-based index into the vertices of this mesh.
    /// Defines the vertex that serves as the center for this ball.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub vindex: ResourceIndex,

    /// The radius of this ball. If not given, uses default ballradius of the enclosing beamlattice.
    #[cfg_attr(feature = "write", xml(attribute))]
    pub r: Option<Double>,

    /// Overrides the beamlattice-level pindex for this ball
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p: OptionalResourceIndex,

    /// Overrides the beamlattice-level pid for this ball
    #[cfg_attr(feature = "write", xml(attribute))]
    pub pid: OptionalResourceId,
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    Ball {
        tag: "ball",
        ns: BEAM_LATTICE_BALLS_NS,
        attributes: {
            vindex: ResourceIndex = required,
            r: Option<Double> = optional,
            p: OptionalResourceIndex = optional,
            pid: OptionalResourceId = optional,
        },
    }
}

/// A container for beam sets
#[derive(Debug, PartialEq, Clone)]
pub struct BeamSets {
    /// Field of beamsets
    pub beamset: Vec<BeamSet>,

    /// Foreign child elements (`xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyElementExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    BeamSets {
        tag: "beamsets",
        ns: BEAM_LATTICE_NS,
        force_prefix: false,
        attributes: {
        },
        elements: {
            beamset: Vec<BeamSet>,
        },
        any: AnyElementExtensions,
    }
}

/// A beam set contains a reference list to a subset of beams and a reference list to a subset of balls
#[derive(Debug, PartialEq, Clone)]
pub struct BeamSet {
    /// Human-readable name of the beam collection
    pub name: Option<StrResource>,

    /// Might be used for external identification of the beam collection data.
    /// The identifier attribute MUST be unique within the beam lattice.
    pub identifier: Option<StrResource>,

    /// References to beams in this set
    pub refs: Vec<BeamRef>,

    /// References to balls in this set  
    pub ballref: Vec<BallRef>,

    /// Foreign attributes and child elements (`xs:anyAttribute` / `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
    /// Foreign attributes and child elements of the individual `ref` entries, by index in [`Self::refs`].
    ///
    /// Only populated with the `any` feature.
    pub refs_any_extensions: ItemAnyExtensions,

    /// Foreign attributes and child elements of the individual `ballref` entries, by index in [`Self::ballref`].
    ///
    /// Only populated with the `any` feature.
    pub ballref_any_extensions: ItemAnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    BeamSet {
        tag: "beamset",
        ns: BEAM_LATTICE_NS,
        force_prefix: false,
        attributes: {
            name: Option<StrResource>,
            identifier: Option<StrResource>,
        },
        items: {
            refs: BeamRef => refs_any_extensions,
            ballref: BallRef => ballref_any_extensions,
        },
        any: AnyExtensions,
    }
}

/// A reference to a beam element
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Clone)]
#[cfg_attr(feature = "write", xml(ns(BEAM_LATTICE_NS), rename = "ref"))]
pub struct BeamRef {
    /// References an index in the beamlattice beam list
    #[cfg_attr(feature = "write", xml(attribute))]
    pub index: ResourceIndex,
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    BeamRef {
        tag: "ref",
        ns: BEAM_LATTICE_NS,
        force_prefix: false,
        attributes: {
            index: ResourceIndex = required,
        },
    }
}

/// A reference to a ball element
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(Debug, PartialEq, Clone)]
#[cfg_attr(feature = "write", xml(ns(BEAM_LATTICE_BALLS_NS), rename = "ballref"))]
pub struct BallRef {
    /// References an index in the beamlattice ball list
    #[cfg_attr(feature = "write", xml(attribute))]
    pub index: ResourceIndex,
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    BallRef {
        tag: "ballref",
        ns: BEAM_LATTICE_BALLS_NS,
        force_prefix: false,
        attributes: {
            index: ResourceIndex = required,
        },
    }
}

#[cfg(feature = "write")]
#[cfg(test)]
mod write_tests {
    use instant_xml::to_string;
    use pretty_assertions::assert_eq;

    use crate::threemf_namespaces::{
        BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_BALLS_PREFIX, BEAM_LATTICE_NS,
    };

    use super::*;

    #[test]
    pub fn toxml_beam_test() {
        let xml_string = format!(
            r#"<beam xmlns="{}" v1="0" v2="1" r1="1.5" r2="1.6" />"#,
            BEAM_LATTICE_NS
        );
        let beam = Beam {
            v1: 0,
            v2: 1,
            r1: Some(Double::new(1.5)),
            r2: Some(Double::new(1.6)),
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
            cap1: None,
            cap2: None,
        };
        let beam_string = to_string(&beam).unwrap();

        assert_eq!(beam_string, xml_string);
    }

    #[test]
    pub fn toxml_ball_test() {
        let xml_string = format!(
            r#"<ball xmlns="{}" vindex="0" r="0.5" />"#,
            BEAM_LATTICE_BALLS_NS
        );
        let ball = Ball {
            vindex: 0,
            r: Some(Double::new(0.5)),
            p: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        };
        let ball_string = to_string(&ball).unwrap();

        assert_eq!(ball_string, xml_string);
    }

    #[test]
    pub fn toxml_simple_beamlattice_test() {
        let xml_string = format!(
            r#"<beamlattice xmlns="{}" xmlns:{}="{}" minlength="0.0001" radius="1" cap="sphere"><beams><beam v1="0" v2="1" r1="1.5" r2="1.6" /></beams></beamlattice>"#,
            BEAM_LATTICE_NS, BEAM_LATTICE_BALLS_PREFIX, BEAM_LATTICE_BALLS_NS
        );
        let beamlattice = BeamLattice {
            minlength: Double::new(0.0001),
            radius: Double::new(1.0),
            ballmode: None,
            ballradius: None,
            clippingmode: None,
            clippingmesh: OptionalResourceId::none(),
            representationmesh: OptionalResourceId::none(),
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            cap: Some(CapMode::Sphere),
            beams: Beams {
                beam: vec![Beam {
                    v1: 0,
                    v2: 1,
                    r1: Some(Double::new(1.5)),
                    r2: Some(Double::new(1.6)),
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                    cap1: None,
                    cap2: None,
                }],
                any_extensions: Default::default(),
                beam_any_extensions: Default::default(),
            },
            balls: None,
            beamsets: None,
            any_extensions: Default::default(),
        };
        let beamlattice_string = to_string(&beamlattice).unwrap();

        assert_eq!(beamlattice_string, xml_string);
    }

    #[test]
    pub fn toxml_beamlattice_with_balls_test() {
        let xml_string = format!(
            r#"<beamlattice xmlns="{}" xmlns:{}="{}" minlength="0.0001" radius="1" {}:ballmode="mixed" {}:ballradius="0.25" cap="sphere"><beams><beam v1="0" v2="1" r1="1.5" r2="1.6" /></beams><{}:balls><{}:ball vindex="0" r="0.5" /></{}:balls></beamlattice>"#,
            BEAM_LATTICE_NS,
            BEAM_LATTICE_BALLS_PREFIX,
            BEAM_LATTICE_BALLS_NS,
            BEAM_LATTICE_BALLS_PREFIX,
            BEAM_LATTICE_BALLS_PREFIX,
            BEAM_LATTICE_BALLS_PREFIX,
            BEAM_LATTICE_BALLS_PREFIX,
            BEAM_LATTICE_BALLS_PREFIX,
        );
        let beamlattice = BeamLattice {
            minlength: Double::new(0.0001),
            radius: Double::new(1.0),
            ballmode: Some(BallMode::Mixed),
            ballradius: Some(Double::new(0.25)),
            clippingmode: None,
            clippingmesh: OptionalResourceId::none(),
            representationmesh: OptionalResourceId::none(),
            pid: OptionalResourceId::none(),
            pindex: OptionalResourceIndex::none(),
            cap: Some(CapMode::Sphere),
            beams: Beams {
                beam: vec![Beam {
                    v1: 0,
                    v2: 1,
                    r1: Some(Double::new(1.5)),
                    r2: Some(Double::new(1.6)),
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                    cap1: None,
                    cap2: None,
                }],
                any_extensions: Default::default(),
                beam_any_extensions: Default::default(),
            },
            balls: Some(Balls {
                ball: vec![Ball {
                    vindex: 0,
                    r: Some(Double::new(0.5)),
                    p: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                }],
                any_extensions: Default::default(),
                ball_any_extensions: Default::default(),
            }),
            beamsets: None,
            any_extensions: Default::default(),
        };
        let beamlattice_string = to_string(&beamlattice).unwrap();

        assert_eq!(beamlattice_string, xml_string);
    }

    #[derive(Debug, ToXml, PartialEq, Eq)]
    #[xml(ns(b2 = BEAM_LATTICE_BALLS_NS))]
    struct EnumTestType {
        ballmode: Vec<BallMode>,

        clippingmode: Vec<ClippingMode>,

        capmode: Vec<CapMode>,
    }

    #[test]
    pub fn toxml_enums_test() {
        let xml_string = format!(
            r#"<EnumTestType xmlns:b2="{BEAM_LATTICE_BALLS_NS}"><b2:ballmode>none</b2:ballmode><b2:ballmode>mixed</b2:ballmode><b2:ballmode>all</b2:ballmode><clippingmode>none</clippingmode><clippingmode>inside</clippingmode><clippingmode>outside</clippingmode><capmode>hemisphere</capmode><capmode>sphere</capmode><capmode>butt</capmode></EnumTestType>"#
        );
        let enum_test = EnumTestType {
            ballmode: vec![BallMode::None, BallMode::Mixed, BallMode::All],
            clippingmode: vec![
                ClippingMode::None,
                ClippingMode::Inside,
                ClippingMode::Outside,
            ],
            capmode: vec![CapMode::Hemisphere, CapMode::Sphere, CapMode::Butt],
        };
        let enum_test_string = to_string(&enum_test).unwrap();

        assert_eq!(enum_test_string, xml_string);
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod memory_optimized_read_tests {
    use instant_xml::from_str;
    use pretty_assertions::assert_eq;

    use crate::{
        model::OptionalResourceIndex,
        model::domain::{
            build::Build,
            mesh::{Mesh, Triangles, Vertex, Vertices},
            model::{Model, ThreemfExtensions},
            object::{Object, ObjectKind},
            resources::Resources,
        },
        threemf_namespaces::{
            BEAM_LATTICE_BALLS_NS, BEAM_LATTICE_BALLS_PREFIX, BEAM_LATTICE_NS, BEAM_LATTICE_PREFIX,
            CORE_NS, ThreemfNamespace,
        },
    };

    use super::*;

    #[test]
    pub fn fromxml_beam_test() {
        let xml_string = format!(
            r#"<beam xmlns="{}" v1="0" v2="1" r1="1.5" r2="1.6" />"#,
            BEAM_LATTICE_NS
        );
        let beam = from_str::<Beam>(&xml_string).unwrap();

        assert_eq!(
            beam,
            Beam {
                v1: 0,
                v2: 1,
                r1: Some(Double::new(1.5)),
                r2: Some(Double::new(1.6)),
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
                cap1: None,
                cap2: None,
            }
        );
    }

    #[test]
    pub fn fromxml_ball_test() {
        let xml_string = format!(
            r#"<ball xmlns="{}" vindex="0" r="0.5" />"#,
            BEAM_LATTICE_BALLS_NS
        );
        let ball = from_str::<Ball>(&xml_string).unwrap();

        assert_eq!(
            ball,
            Ball {
                vindex: 0,
                r: Some(Double::new(0.5)),
                p: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }
        );
    }

    #[test]
    pub fn fromxml_beam_all_attributes_test() {
        let beam = from_str::<Beam>(&format!(
            r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="3" v2="4" r1="1" r2="2" p1="5" p2="6" pid="7" cap1="hemisphere" cap2="butt" />"#
        ))
        .unwrap();
        assert_eq!(
            beam,
            Beam {
                v1: 3,
                v2: 4,
                r1: Some(Double::new(1.0)),
                r2: Some(Double::new(2.0)),
                p1: OptionalResourceIndex::new(5),
                p2: OptionalResourceIndex::new(6),
                pid: OptionalResourceId::new(7),
                cap1: Some(CapMode::Hemisphere),
                cap2: Some(CapMode::Butt),
            }
        );
    }

    #[test]
    pub fn fromxml_beam_cap_modes_test() {
        for (value, cap) in [
            ("sphere", CapMode::Sphere),
            ("hemisphere", CapMode::Hemisphere),
            ("butt", CapMode::Butt),
        ] {
            let beam = from_str::<Beam>(&format!(
                r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="1" cap1="{value}" />"#
            ))
            .unwrap();
            assert_eq!(beam.cap1, Some(cap));
            assert_eq!(beam.cap2, None);
        }
        // Unknown names and names with whitespace around them are invalid, as in the schema.
        for value in ["round", "Sphere", " sphere", ""] {
            let xml = format!(r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="1" cap2="{value}" />"#);
            assert!(from_str::<Beam>(&xml).is_err(), "{value:?}");
        }
    }

    #[test]
    pub fn fromxml_entries_missing_required_attributes_test() {
        for xml in [
            format!(r#"<beam xmlns="{BEAM_LATTICE_NS}" v2="1" />"#),
            format!(r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" />"#),
            format!(r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="x" />"#),
            format!(r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="1" p1="3000000000" />"#),
        ] {
            assert!(from_str::<Beam>(&xml).is_err(), "{xml}");
        }
        for xml in [
            format!(r#"<ball xmlns="{BEAM_LATTICE_BALLS_NS}" r="1" />"#),
            format!(r#"<ball xmlns="{BEAM_LATTICE_BALLS_NS}" vindex="-1" />"#),
        ] {
            assert!(from_str::<Ball>(&xml).is_err(), "{xml}");
        }
        assert!(from_str::<BeamRef>(&format!(r#"<ref xmlns="{BEAM_LATTICE_NS}" />"#)).is_err());
        assert!(
            from_str::<BallRef>(&format!(r#"<ballref xmlns="{BEAM_LATTICE_BALLS_NS}" />"#))
                .is_err()
        );
    }

    #[test]
    pub fn fromxml_refs_test() {
        assert_eq!(
            from_str::<BeamRef>(&format!(r#"<ref xmlns="{BEAM_LATTICE_NS}" index=" 4 " />"#))
                .unwrap(),
            BeamRef { index: 4 }
        );
        assert_eq!(
            from_str::<BallRef>(&format!(
                r#"<ballref xmlns="{BEAM_LATTICE_BALLS_NS}" index="2" />"#
            ))
            .unwrap(),
            BallRef { index: 2 }
        );
    }

    #[test]
    pub fn fromxml_beam_and_ball_numbers_test() {
        // Numbers are read as everywhere else (`Double`): whitespace around them is accepted.
        let beam = from_str::<Beam>(&format!(
            r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="1" r1=" 1.5 " r2="2e-1" />"#
        ))
        .unwrap();
        assert_eq!(beam.r1, Some(Double::new(1.5)));
        assert_eq!(beam.r2, Some(Double::new(0.2)));

        let ball = from_str::<Ball>(&format!(
            r#"<ball xmlns="{BEAM_LATTICE_BALLS_NS}" vindex="0" r="&#x9;0.5" />"#
        ))
        .unwrap();
        assert_eq!(ball.r, Some(Double::new(0.5)));
    }

    #[test]
    pub fn fromxml_beam_and_ball_invalid_numbers_test() {
        let error = from_str::<Beam>(&format!(
            r#"<beam xmlns="{BEAM_LATTICE_NS}" v1="0" v2="1" r1="abc" />"#
        ))
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            r#"unexpected value: 'invalid value for r1: "abc"'"#
        );

        let error = from_str::<Ball>(&format!(
            r#"<ball xmlns="{BEAM_LATTICE_BALLS_NS}" vindex="0" r="1,5" />"#
        ))
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            r#"unexpected value: 'invalid value for r: "1,5"'"#
        );

        for attributes in [r#"minlength="x" radius="1""#, r#"minlength="1" radius="""#] {
            let xml = format!(
                r#"<beamlattice xmlns="{BEAM_LATTICE_NS}" {attributes}><beams/></beamlattice>"#
            );
            assert!(from_str::<BeamLattice>(&xml).is_err(), "{attributes}");
        }
    }

    #[test]
    pub fn fromxml_simple_beamlattice_test() {
        let xml_string = format!(
            r#"<beamlattice xmlns="{}" xmlns:{}="{}" minlength="0.0001" radius="1" cap="sphere"><beams><beam v1="0" v2="1" r1="1.5" r2="1.6" /></beams></beamlattice>"#,
            BEAM_LATTICE_NS, BEAM_LATTICE_BALLS_PREFIX, BEAM_LATTICE_BALLS_NS
        );
        let beamlattice = from_str::<BeamLattice>(&xml_string).unwrap();

        assert_eq!(
            beamlattice,
            BeamLattice {
                minlength: Double::new(0.0001),
                radius: Double::new(1.0),
                ballmode: None,
                ballradius: None,
                clippingmode: None,
                clippingmesh: OptionalResourceId::none(),
                representationmesh: OptionalResourceId::none(),
                pid: OptionalResourceId::none(),
                pindex: OptionalResourceIndex::none(),
                cap: Some(CapMode::Sphere),
                beams: Beams {
                    beam: vec![Beam {
                        v1: 0,
                        v2: 1,
                        r1: Some(Double::new(1.5)),
                        r2: Some(Double::new(1.6)),
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                        cap1: None,
                        cap2: None,
                    }],
                    any_extensions: Default::default(),
                    beam_any_extensions: Default::default(),
                },
                balls: None,
                beamsets: None,
                any_extensions: Default::default(),
            }
        );
    }

    #[test]
    pub fn fromxml_beamlattice_with_balls_test() {
        let xml_string = format!(
            r#"<beamlattice xmlns="{bl_ns}" xmlns:{bl2_prefix}="{bl2_ns}" minlength="0.0001" radius="1" cap="sphere" {bl2_prefix}:ballmode="mixed" {bl2_prefix}:ballradius="0.25"><beams><beam v1="0" v2="1" r1="1.5" r2="1.6" /></beams><{bl2_prefix}:balls><{bl2_prefix}:ball vindex="0" r="0.5" /></{bl2_prefix}:balls></beamlattice>"#,
            bl_ns = BEAM_LATTICE_NS,
            bl2_prefix = BEAM_LATTICE_BALLS_PREFIX,
            bl2_ns = BEAM_LATTICE_BALLS_NS,
        );
        let beamlattice = from_str::<BeamLattice>(&xml_string).unwrap();

        assert_eq!(
            beamlattice,
            BeamLattice {
                minlength: Double::new(0.0001),
                radius: Double::new(1.0),
                ballmode: Some(BallMode::Mixed),
                ballradius: Some(Double::new(0.25)),
                clippingmode: None,
                clippingmesh: OptionalResourceId::none(),
                representationmesh: OptionalResourceId::none(),
                pid: OptionalResourceId::none(),
                pindex: OptionalResourceIndex::none(),
                cap: Some(CapMode::Sphere),
                beams: Beams {
                    beam: vec![Beam {
                        v1: 0,
                        v2: 1,
                        r1: Some(Double::new(1.5)),
                        r2: Some(Double::new(1.6)),
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                        cap1: None,
                        cap2: None,
                    }],
                    any_extensions: Default::default(),
                    beam_any_extensions: Default::default(),
                },
                balls: Some(Balls {
                    ball: vec![Ball {
                        vindex: 0,
                        r: Some(Double::new(0.5)),
                        p: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                    }],
                    any_extensions: Default::default(),
                    ball_any_extensions: Default::default(),
                }),
                beamsets: None,
                any_extensions: Default::default(),
            }
        );
    }

    #[derive(FromXml, Debug, PartialEq, Eq)]
    #[xml(ns(b2 = BEAM_LATTICE_BALLS_NS))]
    struct EnumTestType {
        ballmode: Vec<BallMode>,
        clippingmode: Vec<ClippingMode>,
        capmode: Vec<CapMode>,
    }

    #[test]
    pub fn fromxml_enums_test() {
        let xml_string = format!(
            r#"<EnumTestType xmlns:b2="{BEAM_LATTICE_BALLS_NS}"><b2:ballmode>none</b2:ballmode><b2:ballmode>mixed</b2:ballmode><b2:ballmode>all</b2:ballmode><clippingmode>none</clippingmode><clippingmode>inside</clippingmode><clippingmode>outside</clippingmode><capmode>hemisphere</capmode><capmode>sphere</capmode><capmode>butt</capmode></EnumTestType>"#
        );
        let enum_test = from_str::<EnumTestType>(&xml_string).unwrap();

        assert_eq!(
            enum_test,
            EnumTestType {
                ballmode: vec![BallMode::None, BallMode::Mixed, BallMode::All],
                clippingmode: vec![
                    ClippingMode::None,
                    ClippingMode::Inside,
                    ClippingMode::Outside
                ],
                capmode: vec![CapMode::Hemisphere, CapMode::Sphere, CapMode::Butt],
            }
        );
    }

    #[test]
    pub fn fromxml_mesh_with_beam_lattice_test() {
        let xml_string = format!(
            r##"<mesh xmlns="{}" xmlns:{}="{}"><vertices><vertex x="-1" y="-1" z="0" /><vertex x="1" y="-1" z="0" /><vertex x="1" y="1" z="0" /><vertex x="-1" y="1" z="0" /></vertices><triangles/><b:beamlattice minlength="0.0001" radius="0.25" cap="hemisphere"><b:beams><b:beam v1="0" v2="1" /><b:beam v1="1" v2="2" /><b:beam v1="0" v2="2" /></b:beams></b:beamlattice></mesh>"##,
            CORE_NS, BEAM_LATTICE_PREFIX, BEAM_LATTICE_NS
        );

        let mesh = from_str::<Mesh>(&xml_string).unwrap();

        assert_eq!(
            mesh,
            Mesh {
                vertices: Vertices {
                    vertex: vec![
                        Vertex::new(-1.0, -1.0, 0.0),
                        Vertex::new(1.0, -1.0, 0.0),
                        Vertex::new(1.0, 1.0, 0.0),
                        Vertex::new(-1.0, 1.0, 0.0),
                    ],
                    any_extensions: Default::default(),
                    vertex_any_extensions: Default::default(),
                },
                triangles: Triangles {
                    triangle: vec![],
                    any_extensions: Default::default(),
                    triangle_any_extensions: Default::default(),
                },
                trianglesets: None,
                beamlattice: Some(BeamLattice {
                    minlength: Double::new(0.0001),
                    radius: Double::new(0.25),
                    ballmode: None,
                    ballradius: None,
                    clippingmode: None,
                    clippingmesh: OptionalResourceId::none(),
                    representationmesh: OptionalResourceId::none(),
                    pid: OptionalResourceId::none(),
                    pindex: OptionalResourceIndex::none(),
                    cap: Some(CapMode::Hemisphere),
                    beams: Beams {
                        beam: vec![
                            Beam {
                                v1: 0,
                                v2: 1,
                                r1: None,
                                r2: None,
                                p1: OptionalResourceIndex::none(),
                                p2: OptionalResourceIndex::none(),
                                pid: OptionalResourceId::none(),
                                cap1: None,
                                cap2: None
                            },
                            Beam {
                                v1: 1,
                                v2: 2,
                                r1: None,
                                r2: None,
                                p1: OptionalResourceIndex::none(),
                                p2: OptionalResourceIndex::none(),
                                pid: OptionalResourceId::none(),
                                cap1: None,
                                cap2: None
                            },
                            Beam {
                                v1: 0,
                                v2: 2,
                                r1: None,
                                r2: None,
                                p1: OptionalResourceIndex::none(),
                                p2: OptionalResourceIndex::none(),
                                pid: OptionalResourceId::none(),
                                cap1: None,
                                cap2: None
                            }
                        ],
                        any_extensions: Default::default(),
                        beam_any_extensions: Default::default(),
                    },
                    balls: None,
                    beamsets: None,
                    any_extensions: Default::default(),
                }),
                any_extensions: Default::default(),
            }
        )
    }

    #[test]
    pub fn fromxml_model_with_beam_lattice_with_balls_test() {
        let xml_string = format!(
            r##"<model xmlns="{core_ns}" xmlns:{bl_prefix}="{bl_ns}" xmlns:{bl2_prefix}="{bl2_ns}" requiredextensions="b b2"><resources><object id="1"><mesh><vertices><vertex x="-1" y="-1" z="0" /><vertex x="1" y="-1" z="0" /><vertex x="1" y="1" z="0" /><vertex x="-1" y="1" z="0" /></vertices><triangles/><{bl_prefix}:beamlattice minlength="0.0001" radius="0.25" cap="hemisphere" {bl2_prefix}:ballmode="mixed" {bl2_prefix}:ballradius="0.25"><{bl_prefix}:beams><b:beam v1="0" v2="1" /><{bl_prefix}:beam v1="1" v2="2" /><{bl_prefix}:beam v1="0" v2="2" /></{bl_prefix}:beams><{bl2_prefix}:balls><{bl2_prefix}:ball vindex="0" r="0.5" /></{bl2_prefix}:balls></{bl_prefix}:beamlattice></mesh></object></resources><build></build></model>"##,
            core_ns = CORE_NS,
            bl_prefix = BEAM_LATTICE_PREFIX,
            bl_ns = BEAM_LATTICE_NS,
            bl2_prefix = BEAM_LATTICE_BALLS_PREFIX,
            bl2_ns = BEAM_LATTICE_BALLS_NS
        );

        let mesh = from_str::<Model>(&xml_string).unwrap();

        assert_eq!(
            mesh,
            Model {
                lang: None,
                unit: None,
                requiredextensions: ThreemfExtensions::new(&[
                    ThreemfNamespace::BeamLattice,
                    ThreemfNamespace::BeamLatticeBalls
                ]),
                recommendedextensions: ThreemfExtensions::default(),
                metadata: vec![],
                resources: Resources {
                    object: vec![Object {
                        id: 1,
                        objecttype: None,
                        thumbnail: None,
                        partnumber: None,
                        name: None,
                        pid: OptionalResourceId::none(),
                        pindex: OptionalResourceIndex::none(),
                        uuid: None,
                        slicestackid: OptionalResourceId::none(),
                        slicepath: None,
                        meshresolution: None,
                        kind: Some(ObjectKind::Mesh(Mesh {
                            vertices: Vertices {
                                vertex: vec![
                                    Vertex::new(-1.0, -1.0, 0.0),
                                    Vertex::new(1.0, -1.0, 0.0),
                                    Vertex::new(1.0, 1.0, 0.0),
                                    Vertex::new(-1.0, 1.0, 0.0),
                                ],
                                any_extensions: Default::default(),
                                vertex_any_extensions: Default::default(),
                            },
                            triangles: Triangles {
                                triangle: vec![],
                                any_extensions: Default::default(),
                                triangle_any_extensions: Default::default(),
                            },
                            trianglesets: None,
                            beamlattice: Some(BeamLattice {
                                minlength: Double::new(0.0001),
                                radius: Double::new(0.25),
                                ballmode: Some(BallMode::Mixed),
                                ballradius: Some(Double::new(0.25)),
                                clippingmode: None,
                                clippingmesh: OptionalResourceId::none(),
                                representationmesh: OptionalResourceId::none(),
                                pid: OptionalResourceId::none(),
                                pindex: OptionalResourceIndex::none(),
                                cap: Some(CapMode::Hemisphere),
                                beams: Beams {
                                    beam: vec![
                                        Beam {
                                            v1: 0,
                                            v2: 1,
                                            r1: None,
                                            r2: None,
                                            p1: OptionalResourceIndex::none(),
                                            p2: OptionalResourceIndex::none(),
                                            pid: OptionalResourceId::none(),
                                            cap1: None,
                                            cap2: None
                                        },
                                        Beam {
                                            v1: 1,
                                            v2: 2,
                                            r1: None,
                                            r2: None,
                                            p1: OptionalResourceIndex::none(),
                                            p2: OptionalResourceIndex::none(),
                                            pid: OptionalResourceId::none(),
                                            cap1: None,
                                            cap2: None
                                        },
                                        Beam {
                                            v1: 0,
                                            v2: 2,
                                            r1: None,
                                            r2: None,
                                            p1: OptionalResourceIndex::none(),
                                            p2: OptionalResourceIndex::none(),
                                            pid: OptionalResourceId::none(),
                                            cap1: None,
                                            cap2: None
                                        }
                                    ],
                                    any_extensions: Default::default(),
                                    beam_any_extensions: Default::default(),
                                },
                                balls: Some(Balls {
                                    ball: vec![Ball {
                                        vindex: 0,
                                        r: Some(Double::new(0.5)),
                                        p: OptionalResourceIndex::none(),
                                        pid: OptionalResourceId::none()
                                    }],
                                    any_extensions: Default::default(),
                                    ball_any_extensions: Default::default(),
                                }),
                                beamsets: None,
                                any_extensions: Default::default(),
                            }),
                            any_extensions: Default::default(),
                        })),
                        any_extensions: Default::default(),
                        metadatagroup: Default::default(),
                    }],
                    basematerials: vec![],
                    slicestack: vec![],
                    colorgroup: Vec::new(),
                    texture2dgroup: Vec::new(),
                    compositematerials: Vec::new(),
                    multiproperties: Vec::new(),
                    texture2d: Vec::new(),
                    displacement2d: Vec::new(),
                    normvectorgroup: Vec::new(),
                    disp2dgroup: Vec::new(),
                    toolpathresource: Default::default(),
                    any_extensions: Default::default(),
                },
                build: Build {
                    uuid: None,
                    toolpathid: Default::default(),
                    item: vec![],
                    any_extensions: Default::default(),
                },
                any_extensions: Default::default(),
            }
        )
    }
}

#[cfg(test)]
mod from_string_tests {
    use super::{BallMode, CapMode, ClippingMode};

    #[test]
    fn ball_mode_from_string() {
        assert_eq!(BallMode::from("none".to_string()), BallMode::None);
        assert_eq!(BallMode::from("NONE".to_string()), BallMode::None);
        assert_eq!(BallMode::from("mixed".to_string()), BallMode::Mixed);
        assert_eq!(BallMode::from("all".to_string()), BallMode::All);
        assert_eq!(BallMode::from("unknown".to_string()), BallMode::None);
    }

    #[test]
    fn clipping_mode_from_string() {
        assert_eq!(ClippingMode::from("none".to_string()), ClippingMode::None);
        assert_eq!(
            ClippingMode::from("inside".to_string()),
            ClippingMode::Inside
        );
        assert_eq!(
            ClippingMode::from("outside".to_string()),
            ClippingMode::Outside
        );
        assert_eq!(
            ClippingMode::from("OUTSIDE".to_string()),
            ClippingMode::Outside
        );
        assert_eq!(
            ClippingMode::from("unknown".to_string()),
            ClippingMode::None
        );
    }

    #[test]
    fn cap_mode_from_string() {
        assert_eq!(CapMode::from("hemisphere".to_string()), CapMode::Hemisphere);
        assert_eq!(CapMode::from("sphere".to_string()), CapMode::Sphere);
        assert_eq!(CapMode::from("butt".to_string()), CapMode::Butt);
        assert_eq!(CapMode::from("BUTT".to_string()), CapMode::Butt);
        assert_eq!(CapMode::from("unknown".to_string()), CapMode::Sphere);
    }
}
