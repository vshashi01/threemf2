#[cfg(feature = "write")]
use instant_xml::ToXml;

use crate::model::domain::any_extensions::{
    AnyAttributeExtensions, AnyExtensions, ItemAttributeExtensions,
};
use crate::model::domain::beamlattice::BeamLattice;
#[cfg(feature = "read")]
use crate::model::domain::constants;
use crate::model::domain::triangle_set::TriangleSets;
#[cfg(any(feature = "read", feature = "write", feature = "any"))]
use crate::model::domain::xml::xml_struct;
use crate::model::{Double, OptionalResourceId, OptionalResourceIndex, ResourceIndex};
use crate::threemf_namespaces::BEAM_LATTICE_NS;
#[cfg(feature = "write")]
use crate::threemf_namespaces::{BEAM_LATTICE_PREFIX, CORE_TRIANGLESET_PREFIX};
use crate::threemf_namespaces::{CORE_NS, CORE_TRIANGLESET_NS};

/// A triangle mesh
///
/// It is expected that users of this library will use their own mesh type,
/// and the simplicity of [`Mesh`] provides an easy target for conversion to and from.
#[derive(PartialEq, Clone, Debug)]
pub struct Mesh {
    /// The vertices of the mesh
    ///
    /// This defines the vertices that are part of the mesh, but not the mesh's
    /// structure. See the [`Mesh::triangles`] field.
    pub vertices: Vertices,

    /// The triangles that make up the mesh
    ///
    /// Each triangle consists of indices that refer back to the `vertices`
    /// field.
    pub triangles: Triangles,

    /// Optional TriangleSets that allows to create identifiable group of triangles
    ///
    /// See [`TriangleSet`](crate::model::domain::triangle_set::TriangleSet) for more details
    pub trianglesets: Option<TriangleSets>,

    /// Optional Beam Lattice geometry that is part of this mesh
    ///
    /// See [`BeamLattice`] for more details
    pub beamlattice: Option<BeamLattice>,

    /// Foreign attributes and trailing child elements of the mesh (`xs:anyAttribute` / `xs:any`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
xml_struct! {
    Mesh {
        tag: "mesh",
        ns: CORE_NS,
        prefixes: [
            (BEAM_LATTICE_PREFIX, BEAM_LATTICE_NS),
            (CORE_TRIANGLESET_PREFIX, CORE_TRIANGLESET_NS),
        ],
        attributes: {},
        elements: {
            vertices: Vertices,
            triangles: Triangles,
            trianglesets: Option<TriangleSets> => (CORE_TRIANGLESET_NS),
            beamlattice: Option<BeamLattice> => (BEAM_LATTICE_NS),
        },
        any: AnyExtensions,
    }
}

/// Collection of Vertex
///
/// See [`Vertex`] for more details
#[derive(PartialEq, Clone, Debug)]
pub struct Vertices {
    /// Field containing the collection
    pub vertex: Vec<Vertex>,

    /// Foreign attributes of the `vertices` element (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,

    /// Foreign attributes of the individual `vertex` entries, by index in [`Self::vertex`].
    ///
    /// Only populated with the `any` feature.
    pub vertex_any_extensions: ItemAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
crate::model::domain::xml::xml_list! {
    Vertices {
        tag: "vertices",
        ns: CORE_NS,
        attributes: {},
        items: vertex: Vertex => vertex_any_extensions,
        capacity: constants::MAX_VERTEX_BUFFER,
        any: AnyAttributeExtensions,
    }
}

/// A vertex in a mesh
///
/// A vertex is defined as a Point coordinate in 3D coordinate system.
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(PartialEq, Clone, Debug)]
#[cfg_attr(feature = "write", xml(ns(CORE_NS), rename = "vertex"))]
pub struct Vertex {
    /// X position
    #[cfg_attr(feature = "write", xml(attribute))]
    pub x: Double,

    /// Y position
    #[cfg_attr(feature = "write", xml(attribute))]
    pub y: Double,

    /// Z position
    #[cfg_attr(feature = "write", xml(attribute))]
    pub z: Double,
}

impl Vertex {
    /// Easy constructor from [`f64`] values
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self {
            x: Double::new(x),
            y: Double::new(y),
            z: Double::new(z),
        }
    }
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    Vertex {
        tag: "vertex",
        ns: CORE_NS,
        attributes: {
            x: Double = default,
            y: Double = default,
            z: Double = default,
        },
    }
}

/// Collection of Triangle
///
/// See [`Triangle`] for more details.
#[derive(PartialEq, Clone, Debug)]
pub struct Triangles {
    /// Field containing the triangles
    pub triangle: Vec<Triangle>,

    /// Foreign attributes of the `triangles` element (`xs:anyAttribute`).
    ///
    /// Only populated with the `any` feature.
    pub any_extensions: AnyAttributeExtensions,

    /// Foreign attributes of the individual `triangle` entries, by index in [`Self::triangle`].
    ///
    /// Only populated with the `any` feature.
    pub triangle_any_extensions: ItemAttributeExtensions,
}

#[cfg(any(feature = "read", feature = "write", feature = "any"))]
crate::model::domain::xml::xml_list! {
    Triangles {
        tag: "triangles",
        ns: CORE_NS,
        attributes: {},
        items: triangle: Triangle => triangle_any_extensions,
        capacity: constants::MAX_TRIANGLE_BUFFER,
        any: AnyAttributeExtensions,
    }
}

/// A triangle in Mesh
///
/// The triangle consists of indices that refer to the vertices of the mesh.
/// Each vertex of the triangle are defined as an index into [`Vertices`]
/// additional indices into other resources can be specified
/// for each vertex of the triangle as well.
#[cfg_attr(feature = "write", derive(ToXml))]
#[derive(PartialEq, Clone, Debug)]
#[cfg_attr(feature = "write", xml(ns(CORE_NS), rename = "triangle"))]
pub struct Triangle {
    /// Vertex 1
    #[cfg_attr(feature = "write", xml(attribute))]
    pub v1: ResourceIndex,

    /// Vertex 2
    #[cfg_attr(feature = "write", xml(attribute))]
    pub v2: ResourceIndex,

    /// Vertex 3
    #[cfg_attr(feature = "write", xml(attribute))]
    pub v3: ResourceIndex,

    /// Overrides the object level pindex for Vertex 1 of this [`Triangle`]
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p1: OptionalResourceIndex,

    /// Overrides the object level pindex for Vertex 2 of this [`Triangle`]
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p2: OptionalResourceIndex,

    /// Overrides the object level pindex for Vertex 3 of this [`Triangle`]
    #[cfg_attr(feature = "write", xml(attribute))]
    pub p3: OptionalResourceIndex,

    /// Overrides the object level pid for this [`Triangle`]
    #[cfg_attr(feature = "write", xml(attribute))]
    pub pid: OptionalResourceId,
}

#[cfg(any(feature = "read", feature = "write"))]
crate::model::domain::xml::fast_item! {
    Triangle {
        tag: "triangle",
        ns: CORE_NS,
        attributes: {
            v1: ResourceIndex = default,
            v2: ResourceIndex = default,
            v3: ResourceIndex = default,
            p1: OptionalResourceIndex = default,
            p2: OptionalResourceIndex = default,
            p3: OptionalResourceIndex = default,
            pid: OptionalResourceId = default,
        },
    }
}

#[cfg(feature = "write")]
#[cfg(test)]
mod write_tests {
    use instant_xml::to_string;
    use pretty_assertions::assert_eq;

    use crate::model::{OptionalResourceId, OptionalResourceIndex};
    use crate::threemf_namespaces::{
        BEAM_LATTICE_NS, BEAM_LATTICE_PREFIX, CORE_NS, CORE_TRIANGLESET_NS, CORE_TRIANGLESET_PREFIX,
    };

    use super::{Mesh, Triangle, Triangles, Vertex, Vertices};

    #[test]
    pub fn toxml_vertex_test() {
        let xml_string = format!(r#"<vertex xmlns="{}" x="100.5" y="100" z="0" />"#, CORE_NS);
        let vertex = Vertex::new(100.5, 100.0, 0.0);
        let vertex_string = to_string(&vertex).unwrap();

        assert_eq!(vertex_string, xml_string);
    }

    #[test]
    pub fn toxml_vertices_test() {
        let xml_string = format!(
            r#"<vertices xmlns="{}"><vertex x="100" y="110.5" z="0" /><vertex x="0.156" y="55.6896" z="-10" /></vertices>"#,
            CORE_NS
        );
        let vertices = Vertices {
            vertex: vec![
                Vertex::new(100., 110.5, 0.0),
                Vertex::new(0.156, 55.6896, -10.0),
            ],
            any_extensions: Default::default(),
            vertex_any_extensions: Default::default(),
        };
        let vertices_string = to_string(&vertices).unwrap();

        assert_eq!(vertices_string, xml_string)
    }

    #[test]
    pub fn toxml_required_fields_triangle_test() {
        let xml_string = format!(r#"<triangle xmlns="{}" v1="1" v2="2" v3="3" />"#, CORE_NS);
        let triangle = Triangle {
            v1: 1,
            v2: 2,
            v3: 3,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            p3: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        };
        let triangle_string = to_string(&triangle).unwrap();

        assert_eq!(triangle_string, xml_string);
    }

    #[test]
    pub fn toxml_triangles_test() {
        let xml_string = format!(
            r#"<triangles xmlns="{}"><triangle v1="1" v2="2" v3="3" /><triangle v1="2" v2="3" v3="4" /></triangles>"#,
            CORE_NS
        );
        let triangles = Triangles {
            triangle: vec![
                Triangle {
                    v1: 1,
                    v2: 2,
                    v3: 3,
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    p3: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                },
                Triangle {
                    v1: 2,
                    v2: 3,
                    v3: 4,
                    p1: OptionalResourceIndex::none(),
                    p2: OptionalResourceIndex::none(),
                    p3: OptionalResourceIndex::none(),
                    pid: OptionalResourceId::none(),
                },
            ],
            any_extensions: Default::default(),
            triangle_any_extensions: Default::default(),
        };
        let triangles_string = to_string(&triangles).unwrap();

        assert_eq!(triangles_string, xml_string);
    }

    #[test]
    pub fn toxml_mesh_test() {
        let xml_string = format!(
            r##"<mesh xmlns="{core_ns}" xmlns:{bl_prefix}="{bl_ns}" xmlns:{ts_prefix}="{ts_ns}"><vertices><vertex x="-1" y="-1" z="0" /><vertex x="1" y="-1" z="0" /><vertex x="1" y="1" z="0" /><vertex x="-1" y="1" z="0" /></vertices><triangles><triangle v1="0" v2="1" v3="2" /><triangle v1="0" v2="2" v3="3" /></triangles></mesh>"##,
            core_ns = CORE_NS,
            ts_prefix = CORE_TRIANGLESET_PREFIX,
            ts_ns = CORE_TRIANGLESET_NS,
            bl_prefix = BEAM_LATTICE_PREFIX,
            bl_ns = BEAM_LATTICE_NS,
        );
        let mesh = Mesh {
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
                triangle: vec![
                    Triangle {
                        v1: 0,
                        v2: 1,
                        v3: 2,
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        p3: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                    },
                    Triangle {
                        v1: 0,
                        v2: 2,
                        v3: 3,
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        p3: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                    },
                ],
                any_extensions: Default::default(),
                triangle_any_extensions: Default::default(),
            },
            trianglesets: None,
            beamlattice: None,
            any_extensions: Default::default(),
        };
        let mesh_string = to_string(&mesh).unwrap();

        assert_eq!(mesh_string, xml_string);
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod memory_optimized_read_tests {
    use instant_xml::from_str;
    use pretty_assertions::assert_eq;

    use crate::model::{OptionalResourceId, OptionalResourceIndex};
    use crate::threemf_namespaces::CORE_NS;

    use super::{Mesh, Triangle, Triangles, Vertex, Vertices};

    #[test]
    pub fn fromxml_vertex_test() {
        let xml_string = format!(r#"<vertex xmlns="{}" x="100.5" y="100" z="0" />"#, CORE_NS);
        let vertex = from_str::<Vertex>(&xml_string).unwrap();

        assert_eq!(vertex, Vertex::new(100.5, 100.0, 0.0,));
    }

    #[test]
    pub fn fromxml_vertex_ignores_foreign_attributes_test() {
        let xml_string = format!(
            r#"<vertex xmlns="{}" xmlns:f="urn:foreign" x="1" y="2" z="3" f:x="9" f:yaw="8" zeta="7" />"#,
            CORE_NS
        );
        let vertex = from_str::<Vertex>(&xml_string).unwrap();

        assert_eq!(vertex, Vertex::new(1.0, 2.0, 3.0));
    }

    #[test]
    pub fn fromxml_triangle_ignores_foreign_attributes_test() {
        let xml_string = format!(
            r#"<triangle xmlns="{}" xmlns:f="urn:foreign" v1="1" v2="2" v3="3" f:v1="9" f:pid="4" />"#,
            CORE_NS
        );
        let triangle = from_str::<Triangle>(&xml_string).unwrap();

        assert_eq!(
            triangle,
            Triangle {
                v1: 1,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }
        );
    }

    #[test]
    pub fn fromxml_vertices_test() {
        let xml_string = format!(
            r#"<vertices xmlns="{}"><vertex x="100" y="110.5" z="0" /><vertex x="0.156" y="55.6896" z="-10" /></vertices>"#,
            CORE_NS
        );
        let vertices = from_str::<Vertices>(&xml_string).unwrap();

        assert_eq!(
            vertices,
            Vertices {
                vertex: vec![
                    Vertex::new(100., 110.5, 0.0,),
                    Vertex::new(0.156, 55.6896, -10.0,),
                ],
                any_extensions: Default::default(),
                vertex_any_extensions: Default::default(),
            }
        )
    }

    #[test]
    pub fn fromxml_vertices_skips_other_elements_test() {
        let xml_string = format!(
            r#"<vertices xmlns="{CORE_NS}" xmlns:x="urn:x"><vertex x="1" y="2" z="3" /><foo x="9"><vertex x="9" y="9" z="9" /></foo><x:vertex x="8" y="8" z="8" /><vertex x="4" y="5" z="6" /></vertices>"#
        );
        let vertices = from_str::<Vertices>(&xml_string).unwrap();

        assert_eq!(
            vertices.vertex,
            vec![Vertex::new(1.0, 2.0, 3.0), Vertex::new(4.0, 5.0, 6.0)]
        );
        #[cfg(feature = "any")]
        assert!(vertices.vertex_any_extensions.is_empty());
    }

    #[test]
    pub fn fromxml_required_fields_triangle_test() {
        let xml_string = format!(r#"<triangle xmlns="{}" v1="1" v2="2" v3="3" />"#, CORE_NS);
        let triangle = from_str::<Triangle>(&xml_string).unwrap();

        assert_eq!(
            triangle,
            Triangle {
                v1: 1,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::none(),
                p2: OptionalResourceIndex::none(),
                p3: OptionalResourceIndex::none(),
                pid: OptionalResourceId::none(),
            }
        );
    }

    /// Missing or invalid values fall back to their defaults instead of dropping the entry, so
    /// the indices of the following entries do not shift.
    #[test]
    pub fn fromxml_lists_keep_entries_with_malformed_values_test() {
        let vertices = from_str::<Vertices>(&format!(
            r#"<vertices xmlns="{CORE_NS}"><vertex x="1" y="2" /><vertex x="abc" y="2" z="3" /><vertex x=" 1" y="2 " z="3" /><vertex x="1e3" y="-0.5" z="+2" /></vertices>"#
        ))
        .unwrap();
        assert_eq!(
            vertices.vertex,
            vec![
                Vertex::new(1.0, 2.0, 0.0),
                Vertex::new(0.0, 2.0, 3.0),
                Vertex::new(1.0, 2.0, 3.0),
                Vertex::new(1000.0, -0.5, 2.0),
            ]
        );

        let triangles = from_str::<Triangles>(&format!(
            r#"<triangles xmlns="{CORE_NS}"><triangle v1="0" v2="1" /><triangle v1="-1" v2="1" v3="2" p1="x" pid="0" /></triangles>"#
        ))
        .unwrap();
        let triangle = |v1, v2, v3| Triangle {
            v1,
            v2,
            v3,
            p1: OptionalResourceIndex::none(),
            p2: OptionalResourceIndex::none(),
            p3: OptionalResourceIndex::none(),
            pid: OptionalResourceId::none(),
        };
        assert_eq!(
            triangles.triangle,
            vec![triangle(0, 1, 0), triangle(0, 1, 2)]
        );
    }

    #[test]
    pub fn fromxml_values_with_surrounding_whitespace_test() {
        let vertex = from_str::<Vertex>(&format!(
            "<vertex xmlns=\"{CORE_NS}\" x=\" 1.5\" y=\"2 \" z=\"\t-3\n\" />"
        ))
        .unwrap();
        assert_eq!(vertex, Vertex::new(1.5, 2.0, -3.0));

        let triangle = from_str::<Triangle>(&format!(
            r#"<triangle xmlns="{CORE_NS}" v1=" 1" v2="2 " v3=" 3 " p1="0 " p2=" 1" p3=" 2 " pid=" 4" />"#
        ))
        .unwrap();
        assert_eq!(
            triangle,
            Triangle {
                v1: 1,
                v2: 2,
                v3: 3,
                p1: OptionalResourceIndex::new(0),
                p2: OptionalResourceIndex::new(1),
                p3: OptionalResourceIndex::new(2),
                pid: OptionalResourceId::new(4),
            }
        );
    }

    #[test]
    pub fn fromxml_out_of_range_indices_are_none_test() {
        let triangle = from_str::<Triangle>(&format!(
            r#"<triangle xmlns="{CORE_NS}" v1="0" v2="1" v3="2" p1="3000000000" pid="3000000000" />"#
        ))
        .unwrap();
        assert_eq!(triangle.p1, OptionalResourceIndex::none());
        assert_eq!(triangle.pid, OptionalResourceId::none());
    }

    #[test]
    pub fn fromxml_triangles_test() {
        let xml_string = format!(
            r#"<triangles xmlns="{}"><triangle v1="1" v2="2" v3="3" /><triangle v1="2" v2="3" v3="4" /></triangles>"#,
            CORE_NS
        );
        let triangles = from_str::<Triangles>(&xml_string).unwrap();

        assert_eq!(
            triangles,
            Triangles {
                triangle: vec![
                    Triangle {
                        v1: 1,
                        v2: 2,
                        v3: 3,
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        p3: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                    },
                    Triangle {
                        v1: 2,
                        v2: 3,
                        v3: 4,
                        p1: OptionalResourceIndex::none(),
                        p2: OptionalResourceIndex::none(),
                        p3: OptionalResourceIndex::none(),
                        pid: OptionalResourceId::none(),
                    },
                ],
                any_extensions: Default::default(),
                triangle_any_extensions: Default::default(),
            }
        );
    }

    #[test]
    pub fn fromxml_mesh_test() {
        let xml_string = format!(
            r##"<mesh xmlns="{}"><vertices><vertex x="-1" y="-1" z="0" /><vertex x="1" y="-1" z="0" /><vertex x="1" y="1" z="0" /><vertex x="-1" y="1" z="0" /></vertices><triangles><triangle v1="0" v2="1" v3="2" /><triangle v1="0" v2="2" v3="3" /></triangles></mesh>"##,
            CORE_NS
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
                    triangle: vec![
                        Triangle {
                            v1: 0,
                            v2: 1,
                            v3: 2,
                            p1: OptionalResourceIndex::none(),
                            p2: OptionalResourceIndex::none(),
                            p3: OptionalResourceIndex::none(),
                            pid: OptionalResourceId::none(),
                        },
                        Triangle {
                            v1: 0,
                            v2: 2,
                            v3: 3,
                            p1: OptionalResourceIndex::none(),
                            p2: OptionalResourceIndex::none(),
                            p3: OptionalResourceIndex::none(),
                            pid: OptionalResourceId::none(),
                        }
                    ],
                    any_extensions: Default::default(),
                    triangle_any_extensions: Default::default(),
                },
                trianglesets: None,
                beamlattice: None,
                any_extensions: Default::default(),
            }
        )
    }
}
