//! The units of 3MF by name.

use threemf2::model::domain::model::Unit;

const UNITS: [Unit; 6] = [
    Unit::Micron,
    Unit::Millimeter,
    Unit::Centimeter,
    Unit::Inch,
    Unit::Foot,
    Unit::Meter,
];

/// Returns the name that the unit has in 3MF files.
pub(crate) fn unit_name(unit: &Unit) -> &'static str {
    match unit {
        Unit::Micron => "micron",
        Unit::Millimeter => "millimeter",
        Unit::Centimeter => "centimeter",
        Unit::Inch => "inch",
        Unit::Foot => "foot",
        Unit::Meter => "meter",
    }
}

/// Returns the unit with this name in 3MF files.
pub(crate) fn unit_with_name(name: &str) -> Option<Unit> {
    UNITS.into_iter().find(|unit| unit_name(unit) == name)
}
