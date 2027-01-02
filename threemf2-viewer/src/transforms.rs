//! Transforms and units of a file as numbers to calculate with.

use glam::{DMat4, DVec3};
use threemf2::model::domain::model::Unit;
use threemf2::model::domain::transform::Transform;

/// Returns true if slices stay flat with a transform, and in the same order.
pub(crate) fn is_upright(transform: &DMat4) -> bool {
    let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis];
    let tilt = [x.z, y.z, z.x, z.y];
    let size = z.truncate().length();
    z.z > 0.0 && tilt.iter().all(|value| value.abs() <= 1e-5 * size)
}

pub(crate) fn to_dmat4(transform: Option<&Transform>) -> DMat4 {
    let Some(Transform(t)) = transform else {
        return DMat4::IDENTITY;
    };
    let column = |i: usize, w: f64| [t[i], t[i + 1], t[i + 2], w];
    DMat4::from_cols_array_2d(&[
        column(0, 0.0),
        column(3, 0.0),
        column(6, 0.0),
        column(9, 1.0),
    ])
}

pub(crate) fn from_dmat4(transform: &DMat4) -> Transform {
    let axes = [
        transform.x_axis,
        transform.y_axis,
        transform.z_axis,
        transform.w_axis,
    ];
    Transform(std::array::from_fn(|i| axes[i / 3][i % 3]))
}

pub(crate) fn millimeters(unit: Option<&Unit>) -> f64 {
    match unit.unwrap_or(&Unit::Millimeter) {
        Unit::Micron => 0.001,
        Unit::Millimeter => 1.0,
        Unit::Centimeter => 10.0,
        Unit::Inch => 25.4,
        Unit::Foot => 304.8,
        Unit::Meter => 1000.0,
    }
}

pub(crate) fn matrix(values: &[f64; 12]) -> DMat4 {
    let [x, y, z, position] = std::array::from_fn(|i| DVec3::from_slice(&values[3 * i..3 * i + 3]));
    DMat4::from_cols(
        x.extend(0.0),
        y.extend(0.0),
        z.extend(0.0),
        position.extend(1.0),
    )
}

pub(crate) fn numbers(matrix: &DMat4) -> [f64; 12] {
    std::array::from_fn(|i| matrix.col(i / 3)[i % 3])
}
