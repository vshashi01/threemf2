//! Rotations of transforms, as angles in degrees around the X, Y and Z axis, one after the other.

/// The rows are where the X, Y and Z axis point to.
type Matrix = [[f64; 3]; 3];

const DEGREES_DIGITS: f64 = 1e4;

/// Returns the angles of the first nine numbers of a transform, or nothing if it flattens objects.
pub(crate) fn angles(linear: &[f64; 9]) -> Option<[f64; 3]> {
    let (_, [x_axis, y_axis, z_axis]) = split(linear)?;
    let across = x_axis[0].hypot(x_axis[1]);
    let y = (-x_axis[2]).atan2(across);
    // If the X axis points up or down, only the sum or difference of the other two matters
    let (x, z) = if across < 1e-6 {
        ((-z_axis[1]).atan2(y_axis[1]), 0.0)
    } else {
        (y_axis[2].atan2(z_axis[2]), x_axis[1].atan2(x_axis[0]))
    };
    Some([x, y, z].map(|angle| {
        let degrees = (angle.to_degrees() * DEGREES_DIGITS).round() / DEGREES_DIGITS;
        // Adding 0 leaves no -0
        if degrees == -180.0 {
            180.0
        } else {
            degrees + 0.0
        }
    }))
}

/// Replaces the rotation in the first nine numbers of a transform. Scale, shear and mirroring stay as they are.
pub(crate) fn rotate(linear: &[f64; 9], angles: [f64; 3]) -> Option<[f64; 9]> {
    let (rest, _) = split(linear)?;
    let [(sin_x, cos_x), (sin_y, cos_y), (sin_z, cos_z)] = angles.map(sin_cos);
    let rotation = [
        [cos_z * cos_y, sin_z * cos_y, -sin_y],
        [
            cos_z * sin_y * sin_x - sin_z * cos_x,
            sin_z * sin_y * sin_x + cos_z * cos_x,
            cos_y * sin_x,
        ],
        [
            cos_z * sin_y * cos_x + sin_z * sin_x,
            sin_z * sin_y * cos_x - cos_z * sin_x,
            cos_y * cos_x,
        ],
    ];
    let mut result = [0.0; 9];
    for (i, value) in result.iter_mut().enumerate() {
        let sum: f64 = (0..3).map(|k| rest[i / 3][k] * rotation[k][i % 3]).sum();
        *value = sum + 0.0;
    }
    Some(result)
}

/// Splits a matrix into everything that is applied before the rotation, and the rotation.
fn split(linear: &[f64; 9]) -> Option<(Matrix, Matrix)> {
    let mut rest = Matrix::default();
    let mut rotation = Matrix::default();
    for i in 0..3 {
        let row = [linear[3 * i], linear[3 * i + 1], linear[3 * i + 2]];
        let size = dot(row, row).sqrt();
        let mut left = row;
        for k in 0..i {
            rest[i][k] = dot(row, rotation[k]);
            for (value, axis) in left.iter_mut().zip(rotation[k]) {
                *value -= rest[i][k] * axis;
            }
        }
        let length = dot(left, left).sqrt();
        // Also false for numbers that are not finite
        let has_direction = length.is_finite() && length > 1e-9 * size;
        if !has_direction {
            return None;
        }
        rest[i][i] = length;
        rotation[i] = left.map(|value| value / length);
    }
    let [[a, b, c], [d, e, f], z_axis] = rotation;
    if dot([b * f - c * e, c * d - a * f, a * e - b * d], z_axis) < 0.0 {
        // It mirrors, which no rotation does
        rotation[2] = z_axis.map(|value| -value);
        rest[2][2] = -rest[2][2];
    }
    Some((rest, rotation))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Exact for quarter turns, unlike the functions for radians.
pub(crate) fn sin_cos(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        degrees => degrees.to_radians().sin_cos(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

    fn assert_near(actual: &[f64], expected: &[f64]) {
        let is_near = actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(is_near, "{actual:?} is not {expected:?}");
    }

    #[test]
    fn test_quarter_turns_are_exact() {
        // Where the axes point to
        let around_x = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0];
        let around_y = [0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0];
        let around_z = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(rotate(&IDENTITY, [90.0, 0.0, 0.0]), Some(around_x));
        assert_eq!(rotate(&IDENTITY, [0.0, 90.0, 0.0]), Some(around_y));
        assert_eq!(rotate(&IDENTITY, [0.0, 0.0, -270.0]), Some(around_z));
        // X comes first: Y goes to Z, which stays there
        let both = rotate(&IDENTITY, [90.0, 0.0, 90.0]).unwrap();
        assert_eq!(both[3..6], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn test_angles_are_read_back() {
        let steps = [-170.0, -90.0, -33.3, 0.0, 12.3456, 90.0, 180.0];
        for x in steps {
            for y in [-90.0, -45.0, 0.0, 30.0, 90.0] {
                for z in steps {
                    let turned = rotate(&IDENTITY, [x, y, z]).unwrap();
                    let read = angles(&turned).unwrap();
                    if y.abs() < 90.0 {
                        assert_near(&read, &[x, y, z]);
                    }
                    assert_near(&rotate(&IDENTITY, read).unwrap(), &turned);
                }
            }
        }
    }

    #[test]
    fn test_scale_shear_and_mirroring_stay() {
        for linear in [
            [2.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 4.0],
            [2.0, 0.0, 0.0, 0.5, 3.0, 0.0, 0.1, 0.2, -4.0],
        ] {
            assert_eq!(angles(&linear), Some([0.0; 3]));
            let turned = rotate(&linear, [10.0, 20.0, 30.0]).unwrap();
            assert_near(&angles(&turned).unwrap(), &[10.0, 20.0, 30.0]);
            assert_near(&rotate(&turned, [0.0; 3]).unwrap(), &linear);
        }
        // Mirrored along X
        let mirrored = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let read = angles(&mirrored).unwrap();
        assert_near(&rotate(&mirrored, read).unwrap(), &mirrored);
    }

    #[test]
    fn test_flat_transforms_have_no_angles() {
        for linear in [
            [0.0; 9],
            [1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            [f64::NAN; 9],
        ] {
            assert_eq!(angles(&linear), None);
            assert_eq!(rotate(&linear, [0.0; 3]), None);
        }
    }
}
