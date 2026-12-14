#[cfg(any(feature = "write", feature = "read"))]
use instant_xml::{Error, Id};

#[cfg(feature = "write")]
use instant_xml::{Serializer, ToXml};

#[cfg(feature = "read")]
use instant_xml::{Deserializer, FromXml, Kind};

use std::ops::Index;
use std::str::FromStr;

const MATRIX_SIZE: usize = 12;

// for a matrix in 3mf
//
// | m00 m01 m02 0.0 |
// | m10 m11 m12 0.0 |
// | m20 m21 m22 0.0 |
// | m30 m31 m32 1.0 |
//
// the first 3 columns are represented as [m00, m01, m02, m10, m11, m12, m20, m21, m22, m30, m31, m32]
/// 4x3 transformation matrix for positioning and orienting 3D objects.
///
/// Represents a 3D affine transformation as a 12-element array in row-major order.
/// The matrix transforms points from object space to world space.
#[derive(Debug, PartialEq, Clone)]
pub struct Transform(pub [f64; MATRIX_SIZE]);

impl Transform {
    /// Returns a 4x4 column-major matrix.
    ///
    /// Input layout (row-major 4x3):
    /// [ m00, m01, m02,
    ///   m10, m11, m12,
    ///   m20, m21, m22,
    ///   m30, m31, m32 ]
    ///
    /// Output layout (column-major 4x4):
    /// [ m00, m10, m20, m30,
    ///   m01, m11, m21, m31,
    ///   m02, m12, m22, m32,
    ///   0,   0,   0,   1 ]
    pub fn to_column_major_matrix(&self) -> [f64; 16] {
        let m = &self.0;
        [
            m[0], m[3], m[6], m[9], m[1], m[4], m[7], m[10], m[2], m[5], m[8], m[11], 0.0, 0.0,
            0.0, 1.0,
        ]
    }

    /// Creates a Transform from a 4x4 column-major matrix.
    ///
    /// Expected input layout (column-major 4x4):
    /// [ m00, m10, m20, m30,
    ///   m01, m11, m21, m31,
    ///   m02, m12, m22, m32,
    ///   m03, m13, m23, m33 ]
    ///
    /// We ignore the last row/column (m03, m13, m23, m33) and
    /// keep the affine 3x3 + translation in Transform's 4x3 layout.
    pub fn from_column_major_matrix(matrix: &[f64; 16]) -> Self {
        let m = matrix;
        Transform([
            m[0], m[4], m[8], // m00, m01, m02
            m[1], m[5], m[9], // m10, m11, m12
            m[2], m[6], m[10], // m20, m21, m22
            m[3], m[7], m[11], // m30, m31, m32 (translation)
        ])
    }
}

#[cfg(feature = "write")]
impl ToXml for Transform {
    fn serialize<W: std::fmt::Write + ?Sized>(
        &self,
        field: Option<Id<'_>>,
        serializer: &mut Serializer<W>,
    ) -> Result<(), Error> {
        let prefix = match field {
            Some(id) => {
                let prefix =
                    serializer.write_start(id.name, id.ns, None::<instant_xml::ser::Context<0>>)?;
                serializer.end_start()?;
                Some(prefix)
            }
            None => None,
        };

        let transform_str = self
            .0
            .iter()
            .map(|&m| format!("{:.6}", m))
            .collect::<Vec<String>>()
            .join(" ");
        serializer.write_str(&transform_str)?;

        if let Some(prefix) = prefix {
            serializer.write_close(prefix)?;
        }

        Ok(())
    }
}

#[cfg(feature = "read")]
impl<'xml> FromXml<'xml> for Transform {
    fn matches(id: Id<'_>, field: Option<Id<'_>>) -> bool {
        match field {
            Some(field) => id == field,
            None => false,
        }
    }

    fn deserialize<'cx>(
        into: &mut Self::Accumulator,
        field: &'static str,
        deserializer: &mut Deserializer<'cx, 'xml>,
    ) -> Result<(), Error> {
        if into.is_some() {
            return Err(Error::DuplicateValue(field));
        }

        let value = match deserializer.take_str()? {
            Some(value) => value,
            None => return Err(Error::MissingValue("No transform string found")),
        };

        let result = value
            .parse::<Transform>()
            .map_err(|error| Error::UnexpectedValue(format!("{error} for {field}")))?;
        *into = Some(result);
        Ok(())
    }

    type Accumulator = Option<Self>;

    const KIND: Kind = Kind::Scalar;
}

/// The error for a transform that is not 12 numbers separated by whitespace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid transform {0:?}, expected 12 numbers separated by whitespace")]
pub struct ParseTransformError(String);

impl FromStr for Transform {
    type Err = ParseTransformError;

    /// Parses the 12 numbers of a transform, separated by XML whitespace (space, tab, CR, LF).
    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let error = || ParseTransformError(input.to_owned());
        let mut values = [0.0f64; MATRIX_SIZE];
        let mut tokens = input
            .split([' ', '\t', '\r', '\n'])
            .filter(|token| !token.is_empty());

        for value in &mut values {
            let token = tokens.next().ok_or_else(error)?;
            *value = lexical_core::parse::<f64>(token.as_bytes()).map_err(|_| error())?;
        }
        if tokens.next().is_some() {
            return Err(error());
        }

        Ok(Self(values))
    }
}

impl Index<usize> for Transform {
    type Output = f64;

    fn index(&self, index: usize) -> &Self::Output {
        if index < MATRIX_SIZE {
            &self.0[index]
        } else {
            panic!("Unexpected index for Transform {:?}", index);
        }
    }
}

#[cfg(feature = "write")]
#[cfg(test)]
mod write_tests {
    use instant_xml::{ToXml, to_string};
    use pretty_assertions::assert_eq;

    use super::Transform;

    // Transform is a transparent tuple struct, it can only be properly write/read to/from XML when
    //placed in a separate struct
    #[derive(ToXml, PartialEq, Debug)]
    struct TestTransform {
        transform: Transform,
    }

    #[test]
    #[rustfmt::skip]
    fn toxml_test_transform() {
        let xml_string = "<TestTransform><transform>3.665893 -2718.281828 1618.033988 707.106781 -1414.213562 2236.067977 1442.249570 -866.025403 0.693556 1732.050807 -523.598775 577.215664</transform></TestTransform>";
       let test_transform = TestTransform{ transform: Transform([
            3.665893, -2718.281828, 1618.033988,
            707.106781, -1414.213562, 2236.067977,
            1442.249570, -866.025403, 0.693556,
            1732.050807, -523.598775, 577.215664,
        ])}; 
        let transform_string = to_string(&test_transform).unwrap();

        assert_eq!(transform_string, xml_string);
    }

    // Transform rename
    #[derive(ToXml, PartialEq, Debug)]
    #[xml(rename = "rename")]
    struct TestTransformRename {
        #[xml(rename = "transform-matrix")]
        transform: Transform,
    }

    #[test]
    #[rustfmt::skip]
    fn toxml_test_transform_rename() {
        let xml_string = "<rename><transform-matrix>4.141592 -2718.281828 1618.033988 707.106781 -1414.213562 2236.067977 1442.249570 -866.025403 0.793147 1732.050807 -523.598775 577.215664</transform-matrix></rename>";
        let test_transform = TestTransformRename {
            transform: Transform([
                4.141592, -2718.281828, 1618.033988,
                707.106781, -1414.213562, 2236.067977,
                1442.249570, -866.025403, 0.793147,
                1732.050807, -523.598775, 577.215664,
            ])
        };
        let transform_string = to_string(&test_transform).unwrap();

        assert_eq!(transform_string, xml_string);
    }
}

#[cfg(feature = "read")]
#[cfg(test)]
mod memory_optimized_read_tests {
    use instant_xml::{FromXml, from_str};
    use pretty_assertions::assert_eq;

    use super::Transform;

    // Transform is a transparent tuple struct, it can only be properly write/read to/from XML when
    //placed in a separate struct
    #[derive(FromXml, PartialEq, Debug)]
    struct TestTransform {
        transform: Transform,
    }

    #[test]
    #[rustfmt::skip]
    fn fromxml_test_transform() {
        let xml_string = "<TestTransform><transform>3.665893 -2718.281828 1618.033988 707.106781 -1414.213562 2236.067977 1442.249570 -866.025403 0.693556 1732.050807 -523.598775 577.215664</transform></TestTransform>";
        let test_transform = from_str::<TestTransform>(xml_string).unwrap();

        assert_eq!(
            test_transform.transform,
            Transform([
            3.665893, -2718.281828, 1618.033988,
            707.106781, -1414.213562, 2236.067977,
            1442.249570, -866.025403, 0.693556,
            1732.050807, -523.598775, 577.215664,
        ]));
    }

    // Transform rename
    #[derive(FromXml, PartialEq, Debug)]
    #[xml(rename = "rename")]
    struct TestTransformRename {
        #[xml(rename = "transform-matrix")]
        transform: Transform,
    }

    #[test]
    #[rustfmt::skip]
    fn fromxml_test_transform_rename() {
        let xml_string =
            "<rename><transform-matrix>4.141592 -2718.281828 1618.033988 707.106781 -1414.213562 2236.067977 1442.249570 -866.025403 0.793147 1732.050807 -523.598775 577.215664</transform-matrix></rename>";
        let test_transform = from_str::<TestTransformRename>(xml_string).unwrap();

        assert_eq!(
            test_transform.transform,
           Transform([
                4.141592, -2718.281828, 1618.033988,
                707.106781, -1414.213562, 2236.067977,
                1442.249570, -866.025403, 0.793147,
                1732.050807, -523.598775, 577.215664,
            ])
        );
    }

    #[test]
    fn fromxml_test_transform_xml_whitespace() {
        let xml_string = "<TestTransform><transform>\n 1 0 0\t0 1 0\r\n0 0 1  10 20 30 </transform></TestTransform>";
        let test_transform = from_str::<TestTransform>(xml_string).unwrap();

        assert_eq!(
            test_transform.transform,
            Transform([
                1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 10.0, 20.0, 30.0
            ])
        );
    }

    #[test]
    fn fromxml_test_transform_invalid() {
        for transform in [
            "1 0 0 0 1 0 0 0 1 10 20",
            "1 0 0 0 1 0 0 0 1 10 20 30 40",
            "1 0 0 0 1 0 0 0 1 10 20 abc",
            "1,0,0,0,1,0,0,0,1,10,20,30",
        ] {
            let xml_string =
                format!("<TestTransform><transform>{transform}</transform></TestTransform>");
            let error = from_str::<TestTransform>(&xml_string).unwrap_err();

            assert_eq!(
                error.to_string(),
                format!(
                    "unexpected value: 'invalid transform {transform:?}, expected 12 numbers separated by whitespace for TestTransform::transform'"
                ),
                "{transform:?}"
            );
        }
    }
}

#[cfg(test)]
mod transform_tests {
    use pretty_assertions::assert_eq;

    use super::{ParseTransformError, Transform};

    #[test]
    fn parse_twelve_numbers() {
        assert_eq!(
            "1 0 0 0 1 0 0 0 1 1e3 -2.5 +.5".parse::<Transform>(),
            Ok(Transform([
                1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1000.0, -2.5, 0.5
            ]))
        );
    }

    #[test]
    fn parse_rejects_other_counts_and_invalid_numbers() {
        for input in [
            "",
            "   ",
            "1 2 3 4 5 6 7 8 9 10 11",
            "1 2 3 4 5 6 7 8 9 10 11 12 13",
            "1 2 3 4 5 6 7 8 9 10 11 x",
        ] {
            assert_eq!(
                input.parse::<Transform>(),
                Err(ParseTransformError(input.to_owned()))
            );
        }
    }

    #[test]
    fn from_column_major_matrix() {
        let matrix = [
            1.0, 0.0, 0.0, 10.0, 0.0, 1.0, 0.0, 20.0, 0.0, 0.0, 1.0, 30.0, 0.0, 0.0, 0.0, 1.0,
        ];
        let t = Transform::from_column_major_matrix(&matrix);
        assert_eq!(t.0[0], 1.0);
        assert_eq!(t.0[9], 10.0);
        assert_eq!(t.0[10], 20.0);
        assert_eq!(t.0[11], 30.0);
    }

    #[test]
    fn index_impl() {
        let t = Transform([
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0,
        ]);
        assert_eq!(t[0], 1.0);
        assert_eq!(t[5], 6.0);
        assert_eq!(t[11], 12.0);
    }
}
