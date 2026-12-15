//! 3MF Specification-compliant type aliases or New types
//!
//! These types map directly to the 3MF XSD schema simple types:
//! - ResourceId = ST_ResourceID: Object IDs, property group IDs (1 to 2^31-1)
//! - ResourceIndex = ST_ResourceIndex: Vertex indices, property indices (0 to 2^31-1)
//! - Double = ST_Number: All number inputs in the form of 64-byte float number

use compact_str::CompactString;

use std::{borrow::Borrow, fmt, num::NonZeroU32, ops::Deref, str::FromStr};

#[cfg(feature = "write")]
use instant_xml::{Id, Serializer, ToXml};

#[cfg(feature = "read")]
use instant_xml::{Error, FromXml, Kind};

use thiserror::Error;
#[cfg(feature = "uuid")]
use uuid::Uuid;

/// 3MF Resource ID type
/// XSD: ST_ResourceID (xs:positiveInteger, maxExclusive="2147483648")
/// Used for: object IDs, property group IDs, material IDs
pub type ResourceId = u32;

/// 3MF Resource Index type
/// XSD: ST_ResourceIndex (xs:nonNegativeInteger, maxExclusive="2147483648")
/// Used for: vertex indices (v1, v2, v3), property indices (p1, p2, p3, pindex)
pub type ResourceIndex = u32;

/// Compact string wrapper used for model resource values.
#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct StrResource(CompactString);

impl StrResource {
    /// Creates a new StrResource from a string-like value.
    pub fn new(value: impl Into<CompactString>) -> Self {
        Self(value.into())
    }
}

impl Deref for StrResource {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.0.as_str()
    }
}

impl AsRef<str> for StrResource {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

impl Borrow<str> for StrResource {
    fn borrow(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for StrResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_str())
    }
}

impl From<&str> for StrResource {
    fn from(value: &str) -> Self {
        Self(CompactString::new(value))
    }
}

impl From<String> for StrResource {
    fn from(value: String) -> Self {
        Self(CompactString::from(value))
    }
}

impl From<CompactString> for StrResource {
    fn from(value: CompactString) -> Self {
        Self(value)
    }
}

impl From<StrResource> for String {
    fn from(value: StrResource) -> Self {
        value.0.into_string()
    }
}

impl FromStr for StrResource {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::from(s))
    }
}

#[cfg(feature = "write")]
impl ToXml for StrResource {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        // `str` escapes the XML special characters.
        self.0.as_str().serialize(field, serializer)
    }

    fn present(&self) -> bool {
        true
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for StrResource {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        if let Some(value) = deserializer.take_str()? {
            *into = Some(StrResource::from(value.as_ref()));
        }

        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = Kind::Scalar;
}

/// Path to a resource inside the 3MF package.
///
/// - Multiple slashes collapse into a single slash.
/// - A leading slash is enforced.
/// - All path should be a path to a file and not a folder
/// - Dot segments ("." or "..") are not allowed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PathResource(StrResource);

/// Errors that can occur when parsing or validating a package path.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PathResourceError {
    /// Empty path is not a valid path resource.
    #[error("Empty path is not a valid Path Resource")]
    EmptyPathNotAllowed,

    /// Relative path segments (. or ..) are not allowed.
    #[error("Relative path is not a valid Path Resource")]
    DotSegmentNotAllowed,

    /// Path resource must be a file with an extension.
    #[error("Path Resource is required to be a file extension")]
    PathMustBeAFileWithExtension,

    /// Path resource cannot contain backslashes.
    #[error("Path Resource cannot contain backslashes")]
    BackslashesNotAllowed,
}

impl PathResource {
    /// Creates a new PathResource after normalizing the input path.
    pub fn new(value: &str, path_must_have_extension: bool) -> Result<Self, PathResourceError> {
        match normalize_path_resource(value, path_must_have_extension) {
            Ok(normalized) => Ok(Self(StrResource::new(normalized))),
            Err(err) => Err(err),
        }
    }

    /// Returns the path as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0.0
    }

    /// Returns the path without the leading slash, if present.
    pub fn as_str_without_leading_slash(&self) -> &str {
        if self.as_str().starts_with('/') {
            &self.as_str()[1..]
        } else {
            self.as_str()
        }
    }
}

impl fmt::Display for PathResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<&str> for PathResource {
    type Error = PathResourceError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        PathResource::new(value, false)
    }
}

impl TryFrom<String> for PathResource {
    type Error = PathResourceError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        PathResource::new(&value, false)
    }
}

impl From<PathResource> for String {
    fn from(value: PathResource) -> Self {
        value.0.0.into_string()
    }
}

#[cfg(feature = "write")]
impl ToXml for PathResource {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        // `str` escapes the XML special characters; package paths may contain `&`.
        (*self.0).serialize(field, serializer)
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for PathResource {
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        let value = match deserializer.take_str()? {
            Some(value) => value,
            None => {
                *into = None;
                return Err(Error::MissingValue("PathResource value is not specified"));
            }
        };

        if value.trim().is_empty() {
            return Err(Error::MissingValue("Empty PathResource value"));
        }

        let value = PathResource::try_from(value.as_ref())
            .map_err(|_| Error::UnexpectedValue("Invalid PathResource value".to_owned()))?;

        *into = Some(value);
        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = Kind::Scalar;
}

fn normalize_path_resource(
    input: &str,
    path_must_have_extension: bool,
) -> Result<CompactString, PathResourceError> {
    //ToDo: Remove the allocation here
    if input.contains('\\') {
        return Err(PathResourceError::BackslashesNotAllowed);
    }
    // let original = input.into();
    // let replaced = original.replace('\\', "/");
    let mut final_path = CompactString::new("");

    if input.split('/').count() == 1 {
        //this is a file in the current working directory
        if is_dot_segment(input) {
            return Err(PathResourceError::DotSegmentNotAllowed);
        } else if path_must_have_extension && !has_extension(input) {
            return Err(PathResourceError::PathMustBeAFileWithExtension);
        } else {
            final_path.push_str(input);
        }
    } else {
        let mut peekable = input.split('/').peekable();
        let mut visited_first_item = false;
        while let Some(part) = peekable.next() {
            let next_available = peekable.peek().is_some();
            if path_must_have_extension && !next_available {
                // this is the final part so it should be a file name with extension split with period
                if is_dot_segment(part) {
                    return Err(PathResourceError::DotSegmentNotAllowed);
                } else if !has_extension(part) {
                    return Err(PathResourceError::PathMustBeAFileWithExtension);
                } else {
                    final_path.push_str(part);
                    // this is the last item in the list
                }
            } else if part.is_empty() {
                continue;
            } else if is_dot_segment(part) {
                return Err(PathResourceError::DotSegmentNotAllowed);
            } else {
                if !visited_first_item && next_available {
                    final_path.push('/');
                    visited_first_item = true;
                }
                final_path.push_str(part);
                if next_available {
                    final_path.push('/');
                }
                // visited_valid_parts += 1;
            }
        }
    }

    if final_path.is_empty() {
        return Err(PathResourceError::EmptyPathNotAllowed);
    }

    Ok(final_path)
}

/// Returns `true` for the relative path segments `.` and `..`.
fn is_dot_segment(segment: &str) -> bool {
    segment == "." || segment == ".."
}

/// Returns `true` if the file name `name` ends in a non-empty extension. The part before the dot
/// may be empty, as in OPC's `.rels`.
fn has_extension(name: &str) -> bool {
    matches!(name.rsplit_once('.'), Some((_, extension)) if !extension.is_empty())
}

/// Optional UUID resource value used by the Production extension.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UuidResource {
    /// UUID string present but not validated.
    #[cfg(not(feature = "uuid"))]
    MaybeUuid(StrResource),
    /// UUID string present but failed validation (only when uuid feature enabled).
    #[cfg(feature = "uuid")]
    NotUuid(StrResource),
    /// Valid UUID parsed from the string (only when uuid feature enabled).
    #[cfg(feature = "uuid")]
    Uuid(Uuid),
}

impl UuidResource {
    /// Returns the UUID string if available.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            #[cfg(not(feature = "uuid"))]
            Self::MaybeUuid(value) => Some(value),
            #[cfg(feature = "uuid")]
            Self::NotUuid(value) => Some(value),
            #[cfg(feature = "uuid")]
            Self::Uuid(_) => None,
        }
    }

    /// Returns the UUID as a String if available.
    pub fn to_string(&self) -> Option<String> {
        match self {
            #[cfg(not(feature = "uuid"))]
            Self::MaybeUuid(value) => Some(value.to_string()),
            #[cfg(feature = "uuid")]
            Self::NotUuid(value) => Some(value.to_string()),
            #[cfg(feature = "uuid")]
            Self::Uuid(value) => Some(value.to_string()),
        }
    }

    #[cfg(feature = "uuid")]
    fn from_string_with_uuid(value: &str) -> Self {
        match Uuid::parse_str(value) {
            Ok(parsed) => Self::Uuid(parsed),
            Err(_) => Self::NotUuid(StrResource::new(value)),
        }
    }

    #[cfg(not(feature = "uuid"))]
    fn from_string_with_uuid(value: &str) -> Self {
        Self::MaybeUuid(StrResource::new(value))
    }
}

impl From<String> for UuidResource {
    fn from(value: String) -> Self {
        Self::from_string_with_uuid(value.as_str())
    }
}

impl From<&str> for UuidResource {
    fn from(value: &str) -> Self {
        Self::from_string_with_uuid(value)
    }
}

#[cfg(feature = "write")]
impl ToXml for UuidResource {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        if let Some(value) = self.to_string() {
            // A value that is not a UUID is free text, so escape it.
            value.as_str().serialize(field, serializer)?;
        }
        Ok(())
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for UuidResource {
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        let value = deserializer
            .take_str()?
            .map(|value| Self::from(value.trim()));

        *into = value;
        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = Kind::Scalar;
}

/// Compact Optional type for ResourceId with [`Option<NonZeroU32>`]
/// (4 bytes vs 8 bytes for [`Option<u32>`])
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OptionalResourceId(Option<NonZeroU32>);

impl OptionalResourceId {
    /// Create from u32 value
    /// - 0 → None
    /// - 1..=2_147_483_647 → Some(NonZeroU32)
    /// - > 2_147_483_647 → panic
    pub fn new(value: u32) -> Self {
        if value == 0 {
            Self::none()
        } else {
            assert!(
                value <= 2_147_483_647,
                "ResourceId {} exceeds 3MF spec limit (2,147,483,647)",
                value
            );
            Self(Some(NonZeroU32::new(value).unwrap()))
        }
    }

    /// Creates a None value.
    pub const fn none() -> Self {
        Self(None)
    }
    /// Returns true if the value is None.
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }
    /// Returns true if the value is Some.
    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }
    /// Returns the inner u32 value if Some.
    pub fn get(&self) -> Option<u32> {
        self.0.map(|nz| nz.get())
    }
    /// Returns the inner u32 value or a default.
    pub fn unwrap_or(&self, default: u32) -> u32 {
        self.get().unwrap_or(default)
    }
}

impl Default for OptionalResourceId {
    fn default() -> Self {
        Self::none()
    }
}

impl From<&[u8]> for OptionalResourceId {
    /// Parses the text of an attribute; anything that is not a valid id is `none()`.
    fn from(value: &[u8]) -> Self {
        Self::from_xml_bytes(value).unwrap_or_default()
    }
}

impl From<Option<NonZeroU32>> for OptionalResourceId {
    fn from(value: Option<NonZeroU32>) -> Self {
        Self(value)
    }
}

impl From<OptionalResourceId> for Option<NonZeroU32> {
    fn from(value: OptionalResourceId) -> Self {
        value.0
    }
}

impl From<OptionalResourceId> for Option<u32> {
    fn from(value: OptionalResourceId) -> Self {
        value.0.map(|v| v.get())
    }
}

#[cfg(feature = "write")]
impl ToXml for OptionalResourceId {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        if let Some(id) = self.0 {
            serializer.write_str(&id.get().to_string())?;
        }
        Ok(())
    }

    fn present(&self) -> bool {
        self.is_some()
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for OptionalResourceId {
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        let value = match deserializer.take_str()? {
            // The same rule as the list entries: `0` and an id above the 3MF limit are invalid.
            Some(value) => Self::from_xml_bytes(value.as_bytes()).ok_or_else(|| {
                Error::UnexpectedValue(format!("invalid value for {field}: {value:?}"))
            })?,
            None => Self::none(),
        };

        *into = value;
        Ok(())
    }

    type Accumulator = Self;
    const KIND: Kind = Kind::Scalar;
}

#[cfg(feature = "read")]
impl instant_xml::Accumulate<OptionalResourceId> for OptionalResourceId {
    fn try_done(self, _: &'static str) -> Result<OptionalResourceId, Error> {
        Ok(self)
    }
}

/// Sentinel value representing "None" for OptionalResourceIndex
const OPTIONAL_RESOURCE_INDEX_NONE: u32 = u32::MAX;

/// Compact Optional type for ResourceIndex (4 bytes vs 8 bytes for [`Option<u32>`])
/// Uses sentinel value instead of enum discriminant
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OptionalResourceIndex(u32);

impl OptionalResourceIndex {
    /// Create from raw u32 value
    /// - Sentinel (u32::MAX) → None
    /// - Valid index (0-2_147_483_647) → Some
    /// - Out of range (>2_147_483_647, not sentinel) → panic
    pub fn new(value: u32) -> Self {
        if value == OPTIONAL_RESOURCE_INDEX_NONE {
            Self::none()
        } else {
            assert!(
                value <= 2_147_483_647,
                "ResourceIndex {} exceeds 3MF spec limit (2,147,483,647)",
                value
            );
            Self(value)
        }
    }

    /// Create None value
    pub const fn none() -> Self {
        Self(OPTIONAL_RESOURCE_INDEX_NONE)
    }

    /// Check if None
    pub fn is_none(&self) -> bool {
        self.0 == OPTIONAL_RESOURCE_INDEX_NONE
    }

    /// Check if Some
    pub fn is_some(&self) -> bool {
        !self.is_none()
    }

    /// Get the value
    pub fn get(&self) -> Option<ResourceIndex> {
        if self.is_none() { None } else { Some(self.0) }
    }

    /// Unwrap with default
    pub fn unwrap_or(&self, default: ResourceIndex) -> ResourceIndex {
        self.get().unwrap_or(default)
    }
}

impl Default for OptionalResourceIndex {
    fn default() -> Self {
        Self::none()
    }
}

impl From<&[u8]> for OptionalResourceIndex {
    /// Parses the text of an attribute; anything that is not a valid index is `none()`.
    fn from(value: &[u8]) -> Self {
        Self::from_xml_bytes(value).unwrap_or_default()
    }
}

#[cfg(feature = "write")]
impl ToXml for OptionalResourceIndex {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        if self.is_some() {
            let value = self.0.to_string();
            serializer.write_str(&value)?;
        }

        Ok(())
    }

    fn present(&self) -> bool {
        self.is_some()
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for OptionalResourceIndex {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        // Match if the attribute name matches the field name
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        let value = match deserializer.take_str()? {
            // The same rule as the list entries: an index above the 3MF limit is invalid (it
            // would make `new` panic).
            Some(value) => Self::from_xml_bytes(value.as_bytes()).ok_or_else(|| {
                Error::UnexpectedValue(format!("invalid value for {field}: {value:?}"))
            })?,
            None => Self::none(),
        };

        *into = value;
        Ok(())
    }

    type Accumulator = Self;
    const KIND: Kind = instant_xml::Kind::Scalar;
}

#[cfg(feature = "read")]
impl instant_xml::Accumulate<OptionalResourceIndex> for OptionalResourceIndex {
    fn try_done(self, _: &'static str) -> Result<OptionalResourceIndex, Error> {
        Ok(self)
    }
}

impl From<Option<u32>> for OptionalResourceIndex {
    fn from(value: Option<u32>) -> Self {
        match value {
            Some(val) => Self::new(val),
            None => Self::none(),
        }
    }
}

impl From<OptionalResourceIndex> for Option<u32> {
    fn from(value: OptionalResourceIndex) -> Self {
        if value.is_some() { value.get() } else { None }
    }
}

/// A collection of ResourceId values serialized as space-delimited string.
///
/// Used for attributes like `pids` in MultiProperties that contain multiple
/// resource IDs separated by spaces (e.g., "10 20 30").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceIdCollection(Vec<u32>);

impl ResourceIdCollection {
    /// Create a new empty collection
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Create from a vector of u32 values
    pub fn from_vec(values: Vec<u32>) -> Self {
        Self(values)
    }
}

impl From<Vec<u32>> for ResourceIdCollection {
    fn from(values: Vec<u32>) -> Self {
        Self(values)
    }
}

impl AsRef<[u32]> for ResourceIdCollection {
    fn as_ref(&self) -> &[u32] {
        &self.0
    }
}

impl std::ops::Deref for ResourceIdCollection {
    type Target = [u32];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl FromIterator<u32> for ResourceIdCollection {
    fn from_iter<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

#[cfg(feature = "write")]
impl ToXml for ResourceIdCollection {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        if !self.0.is_empty() {
            let value = self
                .0
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            serializer.write_str(&value)?;
        }
        Ok(())
    }

    fn present(&self) -> bool {
        !self.0.is_empty()
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for ResourceIdCollection {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        if let Some(value) = deserializer.take_str()? {
            if value.is_empty() {
                *into = Some(ResourceIdCollection::new());
            } else {
                let values: Vec<u32> = value
                    .split_whitespace()
                    .map(|s| lexical_core::parse(s.as_bytes()).unwrap_or(0))
                    .collect();
                *into = Some(ResourceIdCollection(values));
            }
        } else {
            *into = Some(ResourceIdCollection::new());
        }

        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = Kind::Scalar;
}

impl From<String> for ResourceIdCollection {
    fn from(value: String) -> Self {
        if value.is_empty() {
            Self::new()
        } else {
            value
                .split_whitespace()
                .map(|s| s.parse().unwrap_or(0))
                .collect()
        }
    }
}

/// A collection of ResourceIndex values serialized as space-delimited string.
///
/// Used for attributes like `pindices` in Multi and `matindices` in CompositeMaterials
/// that contain multiple resource indices separated by spaces (e.g., "0 1 2").
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceIndexCollection(Vec<u32>);

impl ResourceIndexCollection {
    /// Create a new empty collection
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Create from a vector of u32 values
    pub fn from_vec(values: Vec<u32>) -> Self {
        Self(values)
    }
}

impl From<Vec<u32>> for ResourceIndexCollection {
    fn from(values: Vec<u32>) -> Self {
        Self(values)
    }
}

impl AsRef<[u32]> for ResourceIndexCollection {
    fn as_ref(&self) -> &[u32] {
        &self.0
    }
}

impl std::ops::Deref for ResourceIndexCollection {
    type Target = [u32];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl FromIterator<u32> for ResourceIndexCollection {
    fn from_iter<I: IntoIterator<Item = u32>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

#[cfg(feature = "write")]
impl ToXml for ResourceIndexCollection {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        if !self.0.is_empty() {
            let value = self
                .0
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            serializer.write_str(&value)?;
        }
        Ok(())
    }

    fn present(&self) -> bool {
        !self.0.is_empty()
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for ResourceIndexCollection {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        if let Some(value) = deserializer.take_str()? {
            if value.is_empty() {
                *into = Some(ResourceIndexCollection::new());
            } else {
                let values: Vec<u32> = value
                    .split_whitespace()
                    .map(|s| lexical_core::parse(s.as_bytes()).unwrap_or(0))
                    .collect();
                *into = Some(ResourceIndexCollection(values));
            }
        } else {
            *into = Some(ResourceIndexCollection::new());
        }

        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = Kind::Scalar;
}

impl From<String> for ResourceIndexCollection {
    fn from(value: String) -> Self {
        if value.is_empty() {
            Self::new()
        } else {
            value
                .split_whitespace()
                .map(|s| s.parse().unwrap_or(0))
                .collect()
        }
    }
}

/// Trait for converting a type into a usize index.
pub trait IntoIndex {
    /// Converts the value into a usize index.
    fn into(self) -> usize;
}

impl IntoIndex for u32 {
    #[inline]
    fn into(self) -> usize {
        self as usize
    }
}

/// A value read from the text of an XML attribute.
pub(crate) trait XmlValue: Sized {
    /// Parses `bytes`, ignoring the XML whitespace (space, tab, CR, LF) around them, which the
    /// 3MF schemas allow (`whiteSpace="collapse"`). Returns `None` for anything that is not a
    /// valid value.
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self>;
}

/// `bytes` without the XML whitespace (space, tab, CR, LF) around them.
pub(crate) fn trim_xml_space(bytes: &[u8]) -> &[u8] {
    let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
    let start = bytes
        .iter()
        .position(|b| !is_space(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !is_space(b))
        .map_or(start, |i| i + 1);
    &bytes[start..end]
}

impl XmlValue for u32 {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        lexical_core::parse(trim_xml_space(bytes)).ok()
    }
}

impl XmlValue for i32 {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        lexical_core::parse(trim_xml_space(bytes)).ok()
    }
}

impl XmlValue for Double {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        f64::from_xml_bytes(bytes).map(Double)
    }
}

impl XmlValue for f64 {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        lexical_core::parse(trim_xml_space(bytes)).ok()
    }
}

impl XmlValue for OptionalResourceIndex {
    /// An index above the 3MF limit is not a valid value.
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        let value = u32::from_xml_bytes(bytes)?;
        (value <= 2_147_483_647).then_some(Self(value))
    }
}

impl XmlValue for OptionalResourceId {
    /// Ids are positive (`ST_ResourceID`): `0` and an id above the 3MF limit are not valid values.
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        let value = u32::from_xml_bytes(bytes)?;
        if value > 2_147_483_647 {
            return None;
        }
        NonZeroU32::new(value).map(|id| Self(Some(id)))
    }
}

impl<T: XmlValue> XmlValue for Option<T> {
    fn from_xml_bytes(bytes: &[u8]) -> Option<Self> {
        T::from_xml_bytes(bytes).map(Some)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
/// A new type wrapping the f64 so that a custom (de)serializer can be implemented using
/// the lexical_core::f64 for better performance. This maybe renamed in the future to Number
/// to align with the 3MF Naming conventions.
/// [`From<f64>`] is implemented on this type and [`From<Double>`] is implemented for f64 for ease of use.
pub struct Double(f64);

impl Double {
    /// Creates a new Double from an f64 value.
    pub fn new(value: f64) -> Self {
        Self(value)
    }

    /// Returns the inner f64 value.
    pub fn value(&self) -> f64 {
        self.0
    }
}

#[cfg(feature = "write")]
impl ToXml for Double {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        let value = self.0.to_string();
        serializer.write_str(&value)?;

        Ok(())
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for Double {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        // Match if the attribute name matches the field name
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        if let Some(value) = deserializer.take_str()? {
            let number = Double::from_xml_bytes(value.as_bytes()).ok_or_else(|| {
                Error::UnexpectedValue(format!("invalid number for {field}: {value:?}"))
            })?;
            *into = Some(number);
        }

        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = instant_xml::Kind::Scalar;
}

impl From<f64> for Double {
    fn from(value: f64) -> Self {
        Double(value)
    }
}

impl From<Double> for f64 {
    fn from(value: Double) -> Self {
        value.0
    }
}

/// sRGB color value with optional alpha channel.
/// Format: #RRGGBB or #RRGGBBAA as defined in the 3MF Materials extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// Red channel (0-255)
    pub r: u8,
    /// Green channel (0-255)
    pub g: u8,
    /// Blue channel (0-255)
    pub b: u8,
    /// Alpha channel (0-255), defaults to 255 (fully opaque)
    pub a: u8,
}

#[cfg(feature = "write")]
impl ToXml for Color {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        _field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), instant_xml::Error> {
        let value = self.to_hex();
        serializer.write_str(&value)?;

        Ok(())
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for Color {
    #[inline]
    fn matches(id: instant_xml::Id<'_>, field: Option<instant_xml::Id<'_>>) -> bool {
        // Match if the attribute name matches the field name
        if let Some(field_id) = field {
            id == field_id
        } else {
            false
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut instant_xml::Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        if let Some(value) = deserializer.take_str()? {
            if let Some(color_value) = Self::from_hex(&value) {
                *into = Some(color_value);
            } else {
                return Err(Error::UnexpectedValue(format!(
                    "invalid color for {field}: {value:?}"
                )));
            }
        }

        Ok(())
    }

    type Accumulator = Option<Self>;
    const KIND: Kind = instant_xml::Kind::Scalar;
}

impl From<String> for Color {
    fn from(value: String) -> Self {
        Self::from_hex(&value).unwrap_or_default()
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::new(0, 0, 0)
    }
}

impl Color {
    /// Create a new opaque color with the given RGB values.
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Create a new color with RGBA values.
    pub fn with_alpha(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse a color from a hex string like "#RRGGBB" or "#RRGGBBAA".
    /// Returns None if the format is invalid, including any character that is not a hex digit.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.strip_prefix('#').unwrap_or(hex);
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }

        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::new(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::with_alpha(r, g, b, a))
            }
            _ => None,
        }
    }

    /// Format the color as a hex string.
    /// Always outputs 8 characters (RRGGBBAA format).
    pub fn to_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
    }

    /// Format the color as a hex string, omitting alpha if fully opaque.
    pub fn to_hex_compact(&self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            self.to_hex()
        }
    }

    /// Convert to linear RGB values (0.0-1.0 range) for blending operations.
    /// Uses the inverse color component transfer function from the 3MF spec.
    pub fn to_linear(&self) -> (f64, f64, f64) {
        fn to_linear_channel(c: u8) -> f64 {
            let c_srgb = c as f64 / 255.0;
            if c_srgb <= 0.04045 {
                c_srgb / 12.92
            } else {
                ((c_srgb + 0.055) / 1.055).powf(2.4)
            }
        }
        (
            to_linear_channel(self.r),
            to_linear_channel(self.g),
            to_linear_channel(self.b),
        )
    }

    /// Create from linear RGB values (0.0-1.0 range).
    /// Uses the forward color component transfer function from the 3MF spec.
    pub fn from_linear(r: f64, g: f64, b: f64) -> Self {
        fn from_linear_channel(c: f64) -> u8 {
            let c_srgb = if c <= 0.0031308 {
                c * 12.92
            } else {
                (c.powf(1.0 / 2.4) * 1.055) - 0.055
            };
            (c_srgb * 255.0).round().clamp(0.0, 255.0) as u8
        }
        Self::new(
            from_linear_channel(r),
            from_linear_channel(g),
            from_linear_channel(b),
        )
    }
}

#[cfg(test)]
mod xml_value_tests {
    use pretty_assertions::assert_eq;

    use super::{Double, OptionalResourceId, OptionalResourceIndex, XmlValue, trim_xml_space};

    #[test]
    fn trims_xml_whitespace_only() {
        assert_eq!(trim_xml_space(b" \t\r\n1 2\n "), b"1 2");
        assert_eq!(trim_xml_space(b"   "), b"");
        assert_eq!(trim_xml_space(b"\x0c1"), b"\x0c1");
    }

    #[test]
    fn parses_values_with_surrounding_whitespace() {
        assert_eq!(u32::from_xml_bytes(b" 3 "), Some(3));
        assert_eq!(i32::from_xml_bytes(b"\t-3\n"), Some(-3));
        assert_eq!(Double::from_xml_bytes(b" 1.5\r\n"), Some(Double::new(1.5)));
        assert_eq!(
            OptionalResourceIndex::from_xml_bytes(b"0 "),
            Some(OptionalResourceIndex::new(0))
        );
        assert_eq!(
            OptionalResourceId::from_xml_bytes(b" 7"),
            Some(OptionalResourceId::new(7))
        );
    }

    #[test]
    fn rejects_values_that_are_not_numbers() {
        for bytes in [&b""[..], b" ", b"1 2", b"abc", b"1.5x"] {
            assert_eq!(u32::from_xml_bytes(bytes), None, "{bytes:?}");
            assert_eq!(Double::from_xml_bytes(bytes), None, "{bytes:?}");
        }
        assert_eq!(u32::from_xml_bytes(b"-1"), None);
    }

    #[test]
    fn optional_resources_check_their_range() {
        assert_eq!(OptionalResourceIndex::from_xml_bytes(b"3000000000"), None);
        assert_eq!(OptionalResourceId::from_xml_bytes(b"3000000000"), None);
        // Ids are positive.
        assert_eq!(OptionalResourceId::from_xml_bytes(b"0"), None);
        assert_eq!(Option::<u32>::from_xml_bytes(b" 4"), Some(Some(4)));
        // The conversions from bytes give `none()` instead of panicking.
        assert_eq!(
            OptionalResourceIndex::from(&b"3000000000"[..]),
            OptionalResourceIndex::none()
        );
        assert_eq!(
            OptionalResourceId::from(&b"3000000000"[..]),
            OptionalResourceId::none()
        );
    }

    #[cfg(feature = "read")]
    #[test]
    fn double_reads_attributes_with_surrounding_whitespace() {
        use instant_xml::FromXml;

        #[derive(Debug, PartialEq, FromXml)]
        #[xml(rename = "a")]
        struct Holder {
            #[xml(attribute)]
            x: Double,
        }

        let holder = instant_xml::from_str::<Holder>(r#"<a x=" 2.5 " />"#).unwrap();
        assert_eq!(holder.x, Double::new(2.5));

        let error = instant_xml::from_str::<Holder>(r#"<a x="abc" />"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            r#"unexpected value: 'invalid number for Holder::x: "abc"'"#
        );
    }
}

#[cfg(test)]
mod uuid_resource_tests {
    use super::UuidResource;

    #[cfg(not(feature = "uuid"))]
    #[test]
    fn uuid_resource_from_string_without_uuid_feature() {
        let value = UuidResource::from("not-a-uuid");
        assert!(matches!(value, UuidResource::MaybeUuid(_)));
        assert_eq!(value.to_string().as_deref(), Some("not-a-uuid"));
    }

    #[cfg(feature = "uuid")]
    #[test]
    fn uuid_resource_from_valid_uuid() {
        let value = UuidResource::from("550e8400-e29b-41d4-a716-446655440000");
        assert!(matches!(value, UuidResource::Uuid(_)));
        assert_eq!(
            value.to_string().as_deref(),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
    }

    #[cfg(feature = "uuid")]
    #[test]
    fn uuid_resource_from_invalid_uuid() {
        let value = UuidResource::from("not-a-uuid");
        assert!(matches!(value, UuidResource::NotUuid(_)));
        assert_eq!(value.to_string().as_deref(), Some("not-a-uuid"));
    }
}

#[cfg(test)]
mod color_tests {
    use super::Color;

    #[test]
    fn color_new_defaults_to_opaque() {
        let c = Color::new(128, 64, 32);
        assert_eq!(c.r, 128);
        assert_eq!(c.g, 64);
        assert_eq!(c.b, 32);
        assert_eq!(c.a, 255);
    }

    #[test]
    fn color_from_hex_6char() {
        let c = Color::from_hex("#FF8000").unwrap();
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 128);
        assert_eq!(c.b, 0);
        assert_eq!(c.a, 255);
    }

    #[test]
    fn color_from_hex_8char() {
        let c = Color::from_hex("#FF800080").unwrap();
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 128);
        assert_eq!(c.b, 0);
        assert_eq!(c.a, 128);
    }

    #[test]
    fn color_from_hex_rejects_non_hex_characters() {
        for hex in [
            "#12љ456",   // multi-byte character at a split position
            "#FF80000љ", // 8 bytes with a multi-byte character at the end
            "#+F8000",
            "#FF 800",
            "#GG8000",
            "#FF8000\n",
            "#FF80",
            "",
        ] {
            assert_eq!(Color::from_hex(hex), None, "{hex:?}");
        }
    }

    #[cfg(feature = "read")]
    #[test]
    fn fromxml_color_invalid() {
        use instant_xml::{FromXml, from_str};

        #[derive(FromXml, Debug)]
        struct TestColor {
            #[allow(dead_code)]
            #[xml(attribute)]
            color: Color,
        }

        let error = from_str::<TestColor>(r##"<TestColor color="#12љ456"/>"##).unwrap_err();
        assert_eq!(
            error.to_string(),
            r##"unexpected value: 'invalid color for TestColor::color: "#12љ456"'"##
        );
    }

    #[test]
    fn color_from_hex_no_hash() {
        let c = Color::from_hex("FF8000").unwrap();
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 128);
        assert_eq!(c.b, 0);
    }

    #[test]
    fn color_to_hex() {
        let c = Color::with_alpha(255, 128, 64, 200);
        assert_eq!(c.to_hex(), "#FF8040C8");
    }

    #[test]
    fn color_to_hex_compact_opaque() {
        let c = Color::new(255, 128, 64);
        assert_eq!(c.to_hex_compact(), "#FF8040");
    }

    #[test]
    fn color_to_hex_compact_with_alpha() {
        let c = Color::with_alpha(255, 128, 64, 200);
        assert_eq!(c.to_hex_compact(), "#FF8040C8");
    }

    #[test]
    fn color_roundtrip_hex() {
        let original = Color::with_alpha(100, 150, 200, 250);
        let hex = original.to_hex();
        let parsed = Color::from_hex(&hex).unwrap();
        assert_eq!(original, parsed);
    }

    #[test]
    fn color_linear_conversion() {
        // Test that linear conversion and back produces approximately the same value
        let original = Color::new(128, 64, 32);
        let linear = original.to_linear();
        let back = Color::from_linear(linear.0, linear.1, linear.2);
        // Allow for small rounding errors
        assert!((original.r as i16 - back.r as i16).abs() <= 1);
        assert!((original.g as i16 - back.g as i16).abs() <= 1);
        assert!((original.b as i16 - back.b as i16).abs() <= 1);
    }
}

#[test]
fn str_resource_option_size() {
    use std::mem::size_of;
    assert_eq!(size_of::<Option<StrResource>>(), size_of::<StrResource>());
}

#[cfg(test)]
mod types_tests {
    use super::{PathResource, PathResourceError, StrResource, UuidResource};

    #[test]
    fn str_resource_from_str() {
        let res: StrResource = "hello".parse().unwrap();
        assert_eq!(res.as_ref(), "hello");
    }

    #[test]
    fn path_resource_try_from() {
        let res = PathResource::try_from("/3D/model.model").unwrap();
        assert_eq!(res.as_str(), "/3D/model.model");
    }

    #[test]
    fn path_resource_rejects_dot_segments() {
        for path in [
            ".",
            "..",
            "/.",
            "/..",
            "/3D/.",
            "/3D/..",
            "/3D/../a.model",
            "./a.model",
        ] {
            for must_have_extension in [false, true] {
                assert_eq!(
                    PathResource::new(path, must_have_extension),
                    Err(PathResourceError::DotSegmentNotAllowed),
                    "{path} (extension required: {must_have_extension})"
                );
            }
        }
    }

    #[test]
    fn path_resource_requires_an_extension_when_asked() {
        for path in ["/3D/", "/3D/model", "/3D/model.", "model", "model."] {
            assert_eq!(
                PathResource::new(path, true),
                Err(PathResourceError::PathMustBeAFileWithExtension),
                "{path}"
            );
            // Without the requirement, only the dot segments and empty paths are rejected.
            assert!(PathResource::new(path, false).is_ok(), "{path}");
        }
    }

    #[test]
    fn path_resource_accepts_file_names_with_extensions() {
        for (path, normalized) in [
            ("_rels/.rels", "/_rels/.rels"),
            ("/3D/3dmodel.model", "/3D/3dmodel.model"),
            (
                "3D/_rels/3dmodel.model.rels",
                "/3D/_rels/3dmodel.model.rels",
            ),
            ("model.model", "model.model"),
            (".rels", ".rels"),
        ] {
            assert_eq!(
                PathResource::new(path, true).unwrap().as_str(),
                normalized,
                "{path}"
            );
        }
        assert_eq!(
            PathResource::new("//somePath//Item", false)
                .unwrap()
                .as_str(),
            "/somePath/Item"
        );
    }

    #[test]
    fn string_from_str_resource() {
        let res = StrResource::new("world");
        let s: String = res.into();
        assert_eq!(s, "world");
    }

    #[test]
    fn uuid_resource_as_str() {
        let uuid = UuidResource::from("some-uuid");
        assert_eq!(uuid.as_str(), Some("some-uuid"));
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod optional_resource_index_read_tests {
    use instant_xml::{FromXml, from_str};
    use pretty_assertions::assert_eq;

    use super::OptionalResourceIndex;

    #[derive(FromXml, Debug, PartialEq)]
    struct Holder {
        #[xml(attribute)]
        index: OptionalResourceIndex,
    }

    fn read(value: &str) -> Result<OptionalResourceIndex, String> {
        from_str::<Holder>(&format!(r#"<Holder index="{value}"/>"#))
            .map(|holder| holder.index)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn reads_indices_up_to_the_limit() {
        assert_eq!(read("0"), Ok(OptionalResourceIndex::new(0)));
        assert_eq!(read(" 5\t"), Ok(OptionalResourceIndex::new(5)));
        assert_eq!(
            read("2147483647"),
            Ok(OptionalResourceIndex::new(2_147_483_647))
        );
        assert_eq!(
            from_str::<Holder>("<Holder/>").unwrap().index,
            OptionalResourceIndex::none()
        );
    }

    #[test]
    fn rejects_indices_above_the_limit_instead_of_panicking() {
        for value in ["2147483648", "3000000000", "4294967295", "4294967296"] {
            assert_eq!(
                read(value),
                Err(format!(
                    "unexpected value: 'invalid value for Holder::index: \"{value}\"'"
                )),
                "{value}"
            );
        }
    }

    #[test]
    fn rejects_invalid_numbers() {
        for value in ["", "-1", "x", "1.5", "\u{a0}5"] {
            assert!(read(value).is_err(), "{value:?}");
        }
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod optional_resource_id_read_tests {
    use instant_xml::{FromXml, from_str};
    use pretty_assertions::assert_eq;

    use super::OptionalResourceId;

    #[derive(FromXml, Debug, PartialEq)]
    struct Holder {
        #[xml(attribute)]
        id: OptionalResourceId,
    }

    fn read(value: &str) -> Result<OptionalResourceId, String> {
        from_str::<Holder>(&format!(r#"<Holder id="{value}"/>"#))
            .map(|holder| holder.id)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn reads_ids_up_to_the_limit() {
        assert_eq!(read("1"), Ok(OptionalResourceId::new(1)));
        assert_eq!(read("\n7 "), Ok(OptionalResourceId::new(7)));
        assert_eq!(
            read("2147483647"),
            Ok(OptionalResourceId::new(2_147_483_647))
        );
        assert_eq!(
            from_str::<Holder>("<Holder/>").unwrap().id,
            OptionalResourceId::none()
        );
    }

    #[test]
    fn rejects_zero_ids_above_the_limit_and_invalid_numbers() {
        for value in ["0", "2147483648", "4294967296", "", "-1", "x", "\u{a0}5"] {
            assert_eq!(
                read(value),
                Err(format!(
                    "unexpected value: 'invalid value for Holder::id: {value:?}'"
                )),
                "{value:?}"
            );
        }
    }
}
