//! The camera: one orbit rig for every view.
//!
//! The eye is placed from a TARGET on the ground, a compass azimuth, an
//! elevation above the horizon and a range. A plan view is the same camera
//! looking straight down; there is no second "2D camera".
//!
//! Everything a GPU sees is relative to `origin` (see the crate note): the
//! matrices here are built from `f64` world positions and only then narrowed.

use glam::{DMat4, DVec3, Mat4, Vec3, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// What the camera orbits, world feet.
    pub target: DVec3,
    /// Compass bearing the camera LOOKS along, radians (0 = north, east positive).
    pub azimuth: f64,
    /// Angle of the eye above the horizon, radians (pi/2 = straight down).
    pub elevation: f64,
    /// Eye to target, feet.
    pub range: f64,
    /// Vertical field of view, radians.
    pub fov_y: f64,
    /// Width / height of the viewport.
    pub aspect: f64,
    /// Drawing-buffer height in pixels (for screen-space error).
    pub viewport_h: f64,
}

/// The camera resolved for one frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: DVec3,
    /// World position every GPU coordinate is relative to this frame.
    pub origin: DVec3,
    /// Eye relative to `origin`.
    pub eye_rel: Vec3,
    /// Clip from origin-relative world. Reverse-Z, infinite far plane.
    pub view_proj: Mat4,
    /// Left, right, bottom, top, near — in origin-relative world, normals inward.
    pub planes: [Vec4; 5],
    /// Pixels per radian at the centre of the view: `h / (2 tan(fov/2))`.
    pub px_per_rad: f64,
}

impl Camera {
    pub fn eye(&self) -> DVec3 {
        let (sa, ca) = self.azimuth.sin_cos();
        let (se, ce) = self.elevation.sin_cos();
        // looking along the bearing means standing behind the target
        self.target + DVec3::new(-sa * ce, -ca * ce, se) * self.range
    }

    /// Resolve for a frame. `origin` is any point near the scene; the site's
    /// south-west corner is used so buffers built once stay valid.
    pub fn view(&self, origin: DVec3) -> View {
        let eye = self.eye();
        // straight down has no "up": use the bearing instead
        let (sa, ca) = self.azimuth.sin_cos();
        let up = if self.elevation > 1.5533 { DVec3::new(sa, ca, 0.0) } else { DVec3::Z };
        let view = DMat4::look_at_rh(eye - origin, self.target - origin, up);
        let near = (self.range * 0.002).clamp(0.5, 50.0);
        let proj = Mat4::perspective_infinite_reverse_rh(self.fov_y as f32, self.aspect as f32, near as f32);
        let view_proj = proj * view.as_mat4();
        View {
            eye,
            origin,
            eye_rel: (eye - origin).as_vec3(),
            view_proj,
            planes: frustum_planes(view_proj),
            px_per_rad: self.viewport_h / (2.0 * (self.fov_y * 0.5).tan()),
        }
    }
}

/// The five useful planes of a reverse-Z, infinite-far projection.
fn frustum_planes(m: Mat4) -> [Vec4; 5] {
    let r0 = m.row(0);
    let r1 = m.row(1);
    let r2 = m.row(2);
    let r3 = m.row(3);
    let n = |p: Vec4| p / p.truncate().length();
    // reverse-Z: the near plane is z_clip <= w, i.e. w - z >= 0
    [n(r3 + r0), n(r3 - r0), n(r3 + r1), n(r3 - r1), n(r3 - r2)]
}

impl View {
    /// True when the box (origin-relative) is wholly outside one plane.
    #[inline]
    pub fn culls_aabb(&self, lo: Vec3, hi: Vec3) -> bool {
        for p in &self.planes {
            // the corner furthest along the plane's normal
            let v = Vec3::new(
                if p.x >= 0.0 { hi.x } else { lo.x },
                if p.y >= 0.0 { hi.y } else { lo.y },
                if p.z >= 0.0 { hi.z } else { lo.z },
            );
            if p.truncate().dot(v) + p.w < 0.0 {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> Camera {
        Camera {
            target: DVec3::new(6_371_000.0, 2_129_000.0, 1400.0),
            azimuth: 0.0,
            elevation: 0.6,
            range: 2000.0,
            fov_y: 0.9,
            aspect: 1.6,
            viewport_h: 900.0,
        }
    }

    #[test]
    fn looking_north_stands_south_of_the_target() {
        let c = cam();
        let e = c.eye();
        assert!(e.y < c.target.y && (e.x - c.target.x).abs() < 1e-6 && e.z > c.target.z);
        assert!(((e - c.target).length() - c.range).abs() < 1e-6);
    }

    #[test]
    fn the_target_is_in_view_and_the_ground_behind_the_eye_is_not() {
        let c = cam();
        let v = c.view(DVec3::new(6_369_000.0, 2_126_000.0, 0.0));
        let t = (c.target - v.origin).as_vec3();
        assert!(!v.culls_aabb(t - 5.0, t + 5.0));
        let behind = (c.eye() + (c.eye() - c.target) - v.origin).as_vec3();
        assert!(v.culls_aabb(behind - 5.0, behind + 5.0));
        // the target projects to the centre of the screen
        let p = v.view_proj * t.extend(1.0);
        assert!((p.x / p.w).abs() < 1e-3 && (p.y / p.w).abs() < 1e-3);
    }

    #[test]
    fn straight_down_is_a_valid_view_with_north_up() {
        let mut c = cam();
        c.elevation = std::f64::consts::FRAC_PI_2;
        let v = c.view(c.target);
        let north = v.view_proj * Vec3::new(0.0, 100.0, 0.0).extend(1.0);
        let east = v.view_proj * Vec3::new(100.0, 0.0, 0.0).extend(1.0);
        assert!(north.y / north.w > 0.01 && (north.x / north.w).abs() < 1e-3);
        assert!(east.x / east.w > 0.01 && (east.y / east.w).abs() < 1e-3);
    }
}
