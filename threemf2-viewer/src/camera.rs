use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec2, Vec3, Vec4};

use crate::scene_data::{SceneBounds, SceneData};

/// How far to the right the light is, as in the thumbnails.
const LIGHT_OFFSET: f32 = 0.025;

/// Half of the vertical angle of view with perspective, as a tangent.
const TAN_HALF_FOV: f32 = 0.3;

/// Space on each side of the model as a fraction of its size, as in the thumbnails.
const PADDING: f32 = 0.05;

/// A camera that turns around a point.
///
/// The angles mean the same as in a [`ThumbnailConfig`](threemf2_thumbnail::ThumbnailConfig).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Point in the middle of the image, relative to the center of the scene.
    target: Vec3,
    yaw: f32,
    pitch: f32,
    /// Height of what is visible at the target.
    height: f32,
    perspective: bool,
    bounds: SceneBounds,
    /// How far from the center of the scene there is something to look at.
    reach: f32,
    /// How far outside of the scene something is drawn, see [`Self::with_room`].
    room: f32,
}

/// The camera as the shaders see it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct CameraUniform {
    clip_from_world: Mat4,
    /// Where the rays start, and 1 in `w` with perspective.
    eye: Vec4,
    /// Direction of the ray in the middle. A step of 1 along any ray is a step of 1 in depth. The
    /// near plane is in `w`.
    forward: Vec4,
    /// How the start (or, with perspective, the direction) of the rays changes to the right edge of
    /// the image. The far plane is in `w`.
    right: Vec4,
    /// The same to the top edge. The size of a pixel (with perspective, at a depth of 1) is in `w`.
    up: Vec4,
    light: Vec4,
}

impl CameraUniform {
    /// Moves the image so that its pixels show what is at an offset from their center, in pixels. The
    /// shaders move the rays on their own.
    pub(crate) fn at_sample(self, offset: [f32; 2], size: [u32; 2]) -> Self {
        let [x, y] = std::array::from_fn(|i| 2.0 * offset[i] / size[i] as f32);
        Self {
            clip_from_world: Mat4::from_translation(Vec3::new(-x, y, 0.0)) * self.clip_from_world,
            ..self
        }
    }

    /// Returns the camera that shows everything as if it was moved, which must not stretch it.
    pub(crate) fn with_moved_scene(self, moved: &DMat4) -> Self {
        let back = moved.inverse();
        let point = |p: Vec4| {
            back.transform_point3(p.truncate().as_dvec3())
                .as_vec3()
                .extend(p.w)
        };
        let vector = |v: Vec4| {
            back.transform_vector3(v.truncate().as_dvec3())
                .as_vec3()
                .extend(v.w)
        };
        Self {
            clip_from_world: (self.clip_from_world.as_dmat4() * *moved).as_mat4(),
            eye: point(self.eye),
            forward: vector(self.forward),
            right: vector(self.right),
            up: vector(self.up),
            light: vector(self.light),
        }
    }
}

impl Camera {
    pub const DEFAULT_YAW: f32 = 120.0;
    pub const DEFAULT_PITCH: f32 = 30.0;

    /// Creates a camera for a scene, with the view that thumbnails have by default. Call
    /// [`Self::fit`] to show all of the scene.
    pub fn new(scene: &SceneData) -> Self {
        Self::around(scene.bounds())
    }

    /// Creates a camera like [`Self::new`] for something of the given size, such as
    /// [`LayerData::bounds`](crate::LayerData::bounds).
    pub fn around(bounds: &SceneBounds) -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: Self::DEFAULT_YAW,
            pitch: Self::DEFAULT_PITCH,
            height: 1.0,
            perspective: false,
            bounds: *bounds,
            reach: bounds.radius(),
            room: 0.0,
        }
    }

    /// Returns a camera that also shows what is up to a distance outside of the scene.
    pub(crate) fn with_room(self, room: f32) -> Self {
        Self { room, ..self }
    }

    /// Sets the angles in degrees: the yaw around the Z axis, where 90 is the front view, and the
    /// pitch, which looks down if positive.
    pub fn set_angles(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw.rem_euclid(360.0);
        self.pitch = pitch.clamp(-90.0, 90.0);
    }

    pub fn angles(&self) -> [f32; 2] {
        [self.yaw, self.pitch]
    }

    /// Returns the direction from the scene to the camera.
    pub fn toward(&self) -> Vec3 {
        axes(self.yaw, self.pitch)[2]
    }

    /// Returns the angles from which the camera looks at the scene against a direction, so that the direction points
    /// to the camera, or `None` if it has no length. The yaw is the one with the shortest way from the current one,
    /// so it can be outside of a full turn.
    pub fn angles_toward(&self, direction: Vec3) -> Option<[f32; 2]> {
        let direction = direction.as_dvec3().try_normalize()?;
        let across = direction.truncate().length();
        let pitch = direction.z.atan2(across).to_degrees() as f32;
        // Every yaw looks straight up or down
        if across < 1e-6 {
            return Some([self.yaw, pitch]);
        }
        let yaw = (-direction.y).atan2(-direction.x).to_degrees() as f32;
        let turns = ((self.yaw - yaw) / 360.0).round();
        Some([yaw + 360.0 * turns, pitch])
    }

    /// Moves the point that the camera turns around to the depth of a point in the coordinates of the file, without
    /// changing the image. The point then stays in the image when the camera turns.
    pub fn turn_around(&mut self, point: Vec3) {
        let toward = self.toward();
        let moved = (point - self.bounds.center() - self.target).dot(toward);
        if self.perspective {
            let distance = 0.5 * self.height / TAN_HALF_FOV;
            if moved >= distance {
                return;
            }
            self.height *= 1.0 - moved / distance;
        }
        self.target += toward * moved;
    }

    /// Turns the camera around its target, by angles in degrees.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        self.set_angles(self.yaw + yaw, self.pitch + pitch);
    }

    /// Turns the camera around a point in the coordinates of the file, by angles in degrees. The point stays where it
    /// is in the image.
    pub fn orbit_around(&mut self, point: Vec3, yaw: f32, pitch: f32) {
        // What comes next, such as moving the view, then also works at the depth of the point
        self.turn_around(point);
        let pivot = point - self.bounds.center();
        let before = axes(self.yaw, self.pitch);
        let offset = self.target - pivot;
        self.orbit(yaw, pitch);
        let after = axes(self.yaw, self.pitch);
        self.target = pivot + turned(offset, before, after);
    }

    /// Turns the camera to the given angles and brings it closer to the view of [`Self::fit`] from there. With a
    /// `part` of 1, it is that view. With 0, the scene is as far from it as before.
    pub fn turn_to_fit(&mut self, yaw: f32, pitch: f32, part: f32, aspect_ratio: f32) {
        let mut fitted = *self;
        fitted.fit(aspect_ratio);
        let before = axes(self.yaw, self.pitch);
        let offset = (self.target - fitted.target) * (1.0 - part);
        let larger = (self.height / fitted.height).powf(1.0 - part);

        self.set_angles(yaw, pitch);
        self.fit(aspect_ratio);
        self.target += turned(offset, before, axes(self.yaw, self.pitch));
        self.height *= larger;
    }

    /// Switches between perspective and parallel projection. What is at the target keeps its size.
    pub fn set_perspective(&mut self, perspective: bool) {
        self.perspective = perspective;
    }

    /// Moves the scene in the image, by fractions of the height of the image.
    pub fn pan(&mut self, right: f32, up: f32) {
        let [x, y, _] = axes(self.yaw, self.pitch);
        let limit = Vec3::splat(4.0 * self.reach);
        self.target = (self.target - (x * right + y * up) * self.height).clamp(-limit, limit);
    }

    /// Makes everything larger by a factor. The given point of the image stays where it is: (0, 0) is
    /// the middle, and 1 is the height of the image.
    pub fn zoom(&mut self, factor: f32, around: Vec2) {
        let height = (self.height / factor).clamp(self.bounds.radius() * 1e-4, self.reach * 40.0);
        let moved = around * (1.0 - self.height / height);
        self.height = height;
        self.pan(moved.x, moved.y);
    }

    /// Shows the whole scene from the current angles, with some space around it.
    pub fn fit(&mut self, aspect_ratio: f32) {
        let axes = axes(self.yaw, self.pitch);
        let (min, max) = self.bounds.along(self.yaw, self.pitch, axes);
        let center = 0.5 * (min + max);
        self.target = axes[0] * center.x + axes[1] * center.y + axes[2] * center.z;

        let size = (max - min) * (1.0 + 2.0 * PADDING);
        self.height = size.y.max(size.x / aspect_ratio);
        if self.perspective {
            // The front of the scene is nearer than the target, which makes it larger
            self.height += (max.z - min.z) * TAN_HALF_FOV;
        }
        if self.height <= 0.0 {
            self.height = size.z.max(1.0);
        }
    }

    /// Keeps looking at the same place after the scene has changed to other bounds.
    pub fn keep_view(&mut self, bounds: &SceneBounds) {
        self.target += self.bounds.center() - bounds.center();
        self.bounds = *bounds;
        self.reach = bounds.radius().max(self.target.length());
    }

    /// Shows a box from the current angles, given by its corners relative to the center of the scene. It can be
    /// larger than the scene.
    pub fn fit_box(&mut self, min: Vec3, max: Vec3, aspect_ratio: f32) {
        let axes = axes(self.yaw, self.pitch);
        let size = axes.map(|axis| axis.abs().dot(max - min));
        self.target = 0.5 * (min + max);
        self.reach = self.reach.max(min.abs().max(max.abs()).length());
        self.height = size[1].max(size[0] / aspect_ratio) * (1.0 + 2.0 * PADDING);
        if self.perspective {
            self.height += size[2] * TAN_HALF_FOV;
        }
        // Things without a size can only be shown from some distance
        self.height = self.height.max(self.bounds.radius() * 1e-3);
    }

    /// Returns how much of the scene fits in the height of the image. With perspective, this is at the depth of
    /// the point that the camera turns around. Closer things look larger.
    pub fn visible_height(&self) -> f32 {
        self.height
    }

    /// Returns where a point in the coordinates of the file is in an image, as fractions of its size from the top
    /// left corner. Points behind the camera are not in the image.
    pub fn project(&self, point: Vec3, aspect_ratio: f32) -> Option<Vec2> {
        let [right, up, back] = axes(self.yaw, self.pitch);
        let offset = point - self.bounds.center() - self.target;
        let mut place = Vec2::new(offset.dot(right), offset.dot(up)) / self.height;
        if self.perspective {
            // Relative to the distance between the camera and its target
            let distance = 1.0 - offset.dot(back) * 2.0 * TAN_HALF_FOV / self.height;
            if distance <= 0.0 {
                return None;
            }
            place /= distance;
        }
        Some(Vec2::new(0.5 + place.x / aspect_ratio, 0.5 - place.y))
    }

    /// Returns where the ray through a point of an image starts and where it goes, in the coordinates of the file. The
    /// point is one of [`Self::project`].
    pub(crate) fn ray(&self, place: Vec2, aspect_ratio: f32) -> (DVec3, DVec3) {
        let [right, up, back] = axes(self.yaw, self.pitch).map(Vec3::as_dvec3);
        let height = f64::from(self.height);
        let x = (f64::from(place.x) - 0.5) * f64::from(aspect_ratio) * height;
        let y = (0.5 - f64::from(place.y)) * height;
        let offset = right * x + up * y;
        let target = self.looks_at();
        if self.perspective {
            let eye = target + back * self.distance();
            return (eye, target + offset - eye);
        }
        (target + offset, -back)
    }

    /// Returns the point in the middle of the image, in the coordinates of the file.
    fn looks_at(&self) -> DVec3 {
        self.bounds.center().as_dvec3() + self.target.as_dvec3()
    }

    /// Returns how far the camera is from its target with perspective.
    fn distance(&self) -> f64 {
        0.5 * f64::from(self.height) / f64::from(TAN_HALF_FOV)
    }

    /// Returns the direction from the camera to a point in the coordinates of the file, with a length of 1.
    pub(crate) fn view_toward(&self, point: DVec3) -> DVec3 {
        let back = self.toward().as_dvec3();
        if self.perspective {
            return (point - self.looks_at() - back * self.distance()).normalize();
        }
        -back
    }

    /// Returns how much fits in the height of the image at the depth of a point in the coordinates of the file. This is
    /// not positive behind the camera.
    pub(crate) fn height_at(&self, point: DVec3) -> f64 {
        let height = f64::from(self.height);
        if !self.perspective {
            return height;
        }
        let nearer = (point - self.looks_at()).dot(self.toward().as_dvec3());
        height * (1.0 - nearer / self.distance())
    }

    /// Returns the point at a depth behind the middle of a pixel, in the coordinates of the file.
    pub(crate) fn point_at(&self, size: [u32; 2], pixel: [u32; 2], depth: f32) -> Vec3 {
        let camera = self.uniform(size);
        let [x, y] = [0, 1].map(|i| 2.0 * (pixel[i] as f32 + 0.5) / size[i] as f32 - 1.0);
        let offset = camera.right.truncate() * x - camera.up.truncate() * y;
        let [eye, forward] = [camera.eye, camera.forward].map(Vec4::truncate);
        let point = if self.perspective {
            eye + (forward + offset) * depth
        } else {
            eye + offset + forward * depth
        };
        self.bounds.center() + point
    }

    /// Returns where the origin of the file is, relative to the center of the scene.
    pub(crate) fn origin(&self) -> Vec3 {
        -self.bounds.center()
    }

    /// Returns how far apart things in the scene have to be to be told apart.
    pub(crate) fn precision(&self) -> f32 {
        self.bounds.radius() * 1e-5
    }

    pub(crate) fn uniform(&self, [width, height]: [u32; 2]) -> CameraUniform {
        let [right, up, back] = axes(self.yaw, self.pitch);
        let forward = -back;
        let half = Vec2::new(width as f32 / height as f32, 1.0) * 0.5 * self.height;
        let reach = (self.bounds.radius() + self.room + self.target.length()) * 1.01;

        let distance = if self.perspective {
            0.5 * self.height / TAN_HALF_FOV
        } else {
            reach
        };
        let eye = self.target - forward * distance;
        let (near, far) = if self.perspective {
            ((distance - reach).max(distance * 0.05), distance + reach)
        } else {
            (0.0, 2.0 * reach)
        };

        let view = Mat4::from_cols(
            right.extend(0.0),
            up.extend(0.0),
            forward.extend(0.0),
            Vec4::W,
        )
        .transpose()
            * Mat4::from_translation(-eye);
        // Without perspective, the rays differ in their start instead of their direction
        let half = if self.perspective {
            half / distance
        } else {
            half
        };
        let mut projection =
            Mat4::from_diagonal(Vec4::new(half.x.recip(), half.y.recip(), far.recip(), 1.0));
        if self.perspective {
            projection.z_axis = Vec4::new(0.0, 0.0, far / (far - near), 1.0);
            projection.w_axis = Vec4::new(0.0, 0.0, -far * near / (far - near), 0.0);
        }

        let light = (forward - right * LIGHT_OFFSET).normalize();
        CameraUniform {
            clip_from_world: projection * view,
            eye: eye.extend(self.perspective as u32 as f32),
            forward: forward.extend(near),
            right: (right * half.x).extend(far),
            up: (up * half.y).extend(2.0 * half.y / height as f32),
            light: light.extend(0.0),
        }
    }
}

/// Turns a vector with the camera, from its axes before to those after.
fn turned(vector: Vec3, before: [Vec3; 3], after: [Vec3; 3]) -> Vec3 {
    (0..3).map(|i| after[i] * vector.dot(before[i])).sum()
}

/// Returns the directions to the right of the image, to its top and to the camera.
pub(crate) fn axes(yaw: f32, pitch: f32) -> [Vec3; 3] {
    let (yaw_sin, yaw_cos) = yaw.to_radians().sin_cos();
    let (pitch_sin, pitch_cos) = pitch.to_radians().sin_cos();
    let right = Vec3::new(yaw_sin, -yaw_cos, 0.0);
    let back = Vec3::new(-yaw_cos * pitch_cos, -yaw_sin * pitch_cos, pitch_sin);
    [right, back.cross(right), back]
}
