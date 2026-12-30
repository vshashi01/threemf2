//! Turns what a [`Content`](crate::Content) consists of into bytes and back, so that it can be prepared in a web worker.
//!
//! The bytes are only meant for the same version of this crate.

use glam::{DVec3, Vec3};
use threemf2::model::domain::boolean::BooleanOperation;
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::object::ObjectType;
use threemf2::model::domain::types::PathResource;
use threemf2_thumbnail::parts::NodeRole;

pub(crate) trait Transfer: Sized {
    fn write(&self, output: &mut Vec<u8>);

    /// Takes the value from the start of the input. Returns `None` if it does not make sense.
    fn read(input: &mut &[u8]) -> Option<Self>;
}

/// Implements [`Transfer`] for a struct. The fields after `+` are left out, and get their default.
macro_rules! transfer_struct {
    ($type:ident { $($field:ident),* $(,)? } $(+ { $($default:ident),* $(,)? })?) => {
        impl $crate::transfer::Transfer for $type {
            fn write(&self, output: &mut Vec<u8>) {
                $($crate::transfer::Transfer::write(&self.$field, output);)*
            }

            fn read(input: &mut &[u8]) -> Option<Self> {
                Some(Self {
                    $($field: $crate::transfer::Transfer::read(input)?,)*
                    $($($default: Default::default(),)*)?
                })
            }
        }
    };
}
pub(crate) use transfer_struct;

/// Implements [`Transfer`] for an enum without values.
macro_rules! transfer_enum {
    ($type:ident { $($variant:ident),* $(,)? }) => {
        impl $crate::transfer::Transfer for $type {
            fn write(&self, output: &mut Vec<u8>) {
                let name = match self {
                    $($type::$variant => stringify!($variant),)*
                };
                $crate::transfer::Transfer::write(&name.to_string(), output);
            }

            fn read(input: &mut &[u8]) -> Option<Self> {
                let name: String = $crate::transfer::Transfer::read(input)?;
                match name.as_str() {
                    $(stringify!($variant) => Some($type::$variant),)*
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use transfer_enum;

transfer_enum!(NodeRole {
    Item,
    Component,
    Base,
    Operand
});
transfer_enum!(BooleanOperation {
    Union,
    Difference,
    Intersection
});
transfer_enum!(ObjectType {
    Model,
    Support,
    SolidSupport,
    Surface,
    Other
});
transfer_enum!(Unit {
    Micron,
    Millimeter,
    Centimeter,
    Inch,
    Foot,
    Meter
});

macro_rules! transfer_numbers {
    ($($type:ty),*) => {$(
        impl Transfer for $type {
            fn write(&self, output: &mut Vec<u8>) {
                output.extend(self.to_le_bytes());
            }

            fn read(input: &mut &[u8]) -> Option<Self> {
                let (bytes, rest) = input.split_first_chunk()?;
                *input = rest;
                Some(Self::from_le_bytes(*bytes))
            }
        }
    )*};
}
transfer_numbers!(u8, u32, u64, f32, f64);

impl Transfer for usize {
    fn write(&self, output: &mut Vec<u8>) {
        // It has another size on other targets
        (*self as u64).write(output);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        u64::read(input)?.try_into().ok()
    }
}

impl Transfer for bool {
    fn write(&self, output: &mut Vec<u8>) {
        output.push(*self as u8);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(u8::read(input)? != 0)
    }
}

impl Transfer for String {
    fn write(&self, output: &mut Vec<u8>) {
        self.len().write(output);
        output.extend(self.as_bytes());
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let length = usize::read(input)?;
        let (bytes, rest) = input.split_at_checked(length)?;
        *input = rest;
        String::from_utf8(bytes.to_vec()).ok()
    }
}

impl Transfer for PathResource {
    fn write(&self, output: &mut Vec<u8>) {
        self.to_string().write(output);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        PathResource::try_from(String::read(input)?).ok()
    }
}

impl<T: Transfer> Transfer for Option<T> {
    fn write(&self, output: &mut Vec<u8>) {
        self.is_some().write(output);
        if let Some(value) = self {
            value.write(output);
        }
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        match bool::read(input)? {
            true => Some(Some(T::read(input)?)),
            false => Some(None),
        }
    }
}

impl<T: Transfer> Transfer for Vec<T> {
    fn write(&self, output: &mut Vec<u8>) {
        self.len().write(output);
        self.iter().for_each(|value| value.write(output));
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let length = usize::read(input)?;
        (0..length).map(|_| T::read(input)).collect()
    }
}

impl<T: Transfer, const N: usize> Transfer for [T; N] {
    fn write(&self, output: &mut Vec<u8>) {
        self.iter().for_each(|value| value.write(output));
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        let values: Option<Vec<T>> = (0..N).map(|_| T::read(input)).collect();
        values?.try_into().ok()
    }
}

impl<A: Transfer, B: Transfer> Transfer for (A, B) {
    fn write(&self, output: &mut Vec<u8>) {
        self.0.write(output);
        self.1.write(output);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some((A::read(input)?, B::read(input)?))
    }
}

impl Transfer for Vec3 {
    fn write(&self, output: &mut Vec<u8>) {
        self.to_array().write(output);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(Self::from_array(Transfer::read(input)?))
    }
}

impl Transfer for DVec3 {
    fn write(&self, output: &mut Vec<u8>) {
        self.to_array().write(output);
    }

    fn read(input: &mut &[u8]) -> Option<Self> {
        Some(Self::from_array(Transfer::read(input)?))
    }
}
