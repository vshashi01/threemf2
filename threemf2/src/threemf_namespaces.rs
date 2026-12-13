use crate::model::StrResource;

////////////////////////////////////////////////////////////////////////////////////
///  Namespaces & Prefixes related to the Core specification and its extensions
/// Core 3MF namespace URI.
pub const CORE_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";

/// Namespace URI bound to the reserved `xml` prefix, as in `xml:lang`.
pub const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// Triangle Set extension namespace URI.
pub const CORE_TRIANGLESET_NS: &str =
    "http://schemas.microsoft.com/3dmanufacturing/trianglesets/2021/07";
/// Triangle Set extension XML prefix.
pub const CORE_TRIANGLESET_PREFIX: &str = "t";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Slice extension
/// Slice extension namespace URI.
pub const SLICE_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/slice/2015/07";
/// Slice extension XML prefix.
pub const SLICE_PREFIX: &str = "s";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Boolean operations extension
/// Boolean operations extension namespace URI.
pub const BOOLEAN_NS: &str = "http://schemas.3mf.io/3dmanufacturing/booleanoperations/2023/07";
/// Boolean operations extension XML prefix.
pub const BOOLEAN_PREFIX: &str = "bo";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Production extension
/// Production extension namespace URI.
pub const PROD_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";
/// Production extension XML prefix.
pub const PROD_PREFIX: &str = "p";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Beam Lattice extension
/// Beam Lattice extension namespace URI.
pub const BEAM_LATTICE_NS: &str =
    "http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02";
/// Beam Lattice extension XML prefix.
pub const BEAM_LATTICE_PREFIX: &str = "b";

/// Beam Lattice balls extension namespace URI.
pub const BEAM_LATTICE_BALLS_NS: &str =
    "http://schemas.microsoft.com/3dmanufacturing/beamlattice/balls/2020/07";
/// Beam Lattice balls extension XML prefix.
pub const BEAM_LATTICE_BALLS_PREFIX: &str = "b2";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Material extension
/// Material extension namespace URI.
pub const MATERIAL_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/material/2015/02";
/// Material extension XML prefix.
pub const MATERIAL_PREFIX: &str = "m";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Displacement extension
/// Displacement extension namespace URI.
pub const DISPLACEMENT_NS: &str = "http://schemas.3mf.io/3dmanufacturing/displacement/2023/10";
/// Displacement extension XML prefix.
pub const DISPLACEMENT_PREFIX: &str = "d";

////////////////////////////////////////////////////////////////////////////////////
/// Namespaces & Prefixes related to the Toolpath extension
/// Toolpath extension namespace URI.
pub const TOOLPATH_NS: &str = "http://schemas.3mf.io/3dmanufacturing/toolpath/2026/03";
/// Toolpath extension XML prefix.
pub const TOOLPATH_PREFIX: &str = "tp";
/// OPC relationship type from a model part to the layer parts of its toolpath resources.
pub const TOOLPATH_LAYER_RELATIONSHIP_TYPE: &str =
    "http://schemas.3mf.io/3dmanufacturing/toolpath/2026/03/layer";

/// The extensions modeled by this library. Their prefixes are declared on `<model>` and are
/// never assigned to foreign namespaces.
pub(crate) static KNOWN_EXTENSIONS: [ThreemfNamespace; 9] = [
    ThreemfNamespace::BeamLattice,
    ThreemfNamespace::BeamLatticeBalls,
    ThreemfNamespace::Boolean,
    ThreemfNamespace::Displacement,
    ThreemfNamespace::Material,
    ThreemfNamespace::Prod,
    ThreemfNamespace::Slice,
    ThreemfNamespace::CoreTriangleSet,
    ThreemfNamespace::Toolpath,
];

/// `(prefix, namespace)` pairs of [`KNOWN_EXTENSIONS`].
#[cfg(feature = "write")]
pub(crate) fn known_extension_prefixes() -> [(&'static str, &'static str); 9] {
    KNOWN_EXTENSIONS
        .each_ref()
        .map(|n| (n.prefix().unwrap_or_default(), n.uri()))
}

/// Enum representing the different 3MF specifications supported by this library
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ThreemfNamespace {
    /// Core 3MF
    Core,

    /// Slice extension specification
    Slice,

    /// Boolean operations extension specification
    Boolean,

    /// Production extension specification
    Prod,

    /// Beam Lattice extension
    BeamLattice,

    /// Beam Lattice balls extension
    BeamLatticeBalls,

    /// Triangle Set extension (Part of the Core Spec)
    CoreTriangleSet,

    /// Material extension
    Material,

    /// Displacement extension
    Displacement,

    /// Toolpath extension
    Toolpath,

    /// Unknown namespace
    Unknown {
        /// XML prefix for the unknown namespace.
        prefix: StrResource,
        /// Namespace URI.
        uri: StrResource,
    },
}

impl ThreemfNamespace {
    /// Returns the namespace Uri
    pub fn uri(&self) -> &str {
        match self {
            Self::Core => CORE_NS,
            Self::Slice => SLICE_NS,
            Self::Boolean => BOOLEAN_NS,
            Self::Prod => PROD_NS,
            Self::BeamLattice => BEAM_LATTICE_NS,
            Self::BeamLatticeBalls => BEAM_LATTICE_BALLS_NS,
            Self::CoreTriangleSet => CORE_TRIANGLESET_NS,
            Self::Material => MATERIAL_NS,
            Self::Displacement => DISPLACEMENT_NS,
            Self::Toolpath => TOOLPATH_NS,
            Self::Unknown { prefix: _, uri } => uri,
        }
    }

    /// Returns the default prefix used by this library for this namespace
    /// Note: This is not reflective of prefix that maybe used by other
    /// producers.
    pub fn prefix(&self) -> Option<&str> {
        match self {
            Self::Core => None, // default namespace
            Self::Slice => Some(SLICE_PREFIX),
            Self::Boolean => Some(BOOLEAN_PREFIX),
            Self::Prod => Some(PROD_PREFIX),
            Self::BeamLattice => Some(BEAM_LATTICE_PREFIX),
            Self::BeamLatticeBalls => Some(BEAM_LATTICE_BALLS_PREFIX),
            Self::CoreTriangleSet => Some(CORE_TRIANGLESET_PREFIX),
            Self::Material => Some(MATERIAL_PREFIX),
            Self::Displacement => Some(DISPLACEMENT_PREFIX),
            Self::Toolpath => Some(TOOLPATH_PREFIX),
            Self::Unknown { prefix, uri: _ } => Some(prefix),
        }
    }

    /// Attempts to create a ThreemfNamespace from a URI.
    pub fn try_from_uri(uri: &str, assigned_prefix: Option<&str>) -> Option<Self> {
        if uri == CORE_NS {
            return Some(Self::Core);
        }
        match KNOWN_EXTENSIONS.iter().find(|n| n.uri() == uri) {
            Some(known) => Some(known.clone()),
            None => assigned_prefix.map(|prefix| Self::Unknown {
                prefix: prefix.into(),
                uri: uri.into(),
            }),
        }
    }

    /// Attempts to create a ThreemfNamespace from a prefix.
    pub fn try_from_prefix(prefix: &str, specified_uri: Option<&str>) -> Option<Self> {
        match KNOWN_EXTENSIONS.iter().find(|n| n.prefix() == Some(prefix)) {
            Some(known) => Some(known.clone()),
            None => Some(Self::Unknown {
                prefix: prefix.into(),
                uri: specified_uri.unwrap_or_default().into(),
            }),
        }
    }

    /// Utility to return XML Namespace definition as String
    pub fn xmlns_declaration(&self) -> String {
        match self.prefix() {
            Some(prefix) => format!(r#" xmlns:{}="{}""#, prefix, self.uri()),
            None => format!(r#" xmlns="{}""#, self.uri()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ThreemfNamespace;

    #[test]
    fn try_from_prefix_known() {
        assert_eq!(
            ThreemfNamespace::try_from_prefix("b", None),
            Some(ThreemfNamespace::BeamLattice)
        );
        assert_eq!(
            ThreemfNamespace::try_from_prefix("b2", None),
            Some(ThreemfNamespace::BeamLatticeBalls)
        );
        assert_eq!(
            ThreemfNamespace::try_from_prefix("s", None),
            Some(ThreemfNamespace::Slice)
        );
    }

    #[test]
    fn try_from_prefix_unknown_with_uri() {
        let ns = ThreemfNamespace::try_from_prefix("custom", Some("http://example.com"));
        assert!(
            matches!(ns, Some(ThreemfNamespace::Unknown { prefix, uri }) if prefix.as_ref() == "custom" && uri.as_ref() == "http://example.com")
        );
    }

    #[test]
    fn try_from_prefix_unknown_without_uri() {
        let ns = ThreemfNamespace::try_from_prefix("custom", None);
        assert!(
            matches!(ns, Some(ThreemfNamespace::Unknown { prefix, uri }) if prefix.as_ref() == "custom" && uri.as_ref() == "")
        );
    }

    #[test]
    fn xmlns_declaration_core() {
        let decl = ThreemfNamespace::Core.xmlns_declaration();
        assert_eq!(
            decl,
            format!(r#" xmlns="{}""#, ThreemfNamespace::Core.uri())
        );
    }

    #[test]
    fn xmlns_declaration_slice() {
        let decl = ThreemfNamespace::Slice.xmlns_declaration();
        assert_eq!(
            decl,
            format!(r#" xmlns:s="{}""#, ThreemfNamespace::Slice.uri())
        );
    }
}
