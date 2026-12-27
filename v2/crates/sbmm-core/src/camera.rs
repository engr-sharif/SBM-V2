//! The camera: one orbit rig for every view.
//!
//! The eye is placed from a TARGET on the ground, a compass azimuth, an
//! elevation above the horizon and a range. A plan view is the same camera
//! looking straight down; there is no second "2D camera".
//!
//! THE LENS FOLLOWS THE TILT. Looking straight down the field of view is two
//! degrees, which is a map: relief does not lean, and a distance measured on
//! the screen is the same anywhere on it. Tilting towards the horizon opens
//! the lens to an ordinary perspective over the first thirty degrees. `range`
//! is NOMINAL — the distance the eye would stand at with the open lens — and
//! the eye backs away as the lens narrows, so the ground at the target stays
//! the same size on screen whatever the tilt.
//!
//! Everything a GPU sees is relative to `origin` (see the crate note): the
//! matrices here are built from `f64` world positions and only then narrowed.

use glam::{DMat4, DVec2, DVec3, DVec4, Mat4, Vec3, Vec4};
use std::f64::consts::FRAC_PI_2;

/// The open lens: vertical field of view of a tilted view, radians.
pub const FOV_OPEN: f64 = 0.96;
/// The plan lens: field of view looking straight down.
pub const FOV_PLAN: f64 = 0.035;
/// How far from straight down the lens is fully open.
pub const LENS_BLEND: f64 = 0.5236;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// What the camera orbits, world feet.
    pub target: DVec3,
    /// Compass bearing the camera LOOKS along, radians (0 = north, east positive).
    pub azimuth: f64,
    /// Angle of the eye above the horizon, radians (pi/2 = straight down).
    pub elevation: f64,
    /// Nominal eye-to-target distance, feet (see the module note).
    pub range: f64,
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
    /// Right, up and forward, unit vectors.
    pub basis: [DVec3; 3],
    /// `tan(fov_y / 2)`.
    pub tan_half: f64,
    /// Eye to target.
    pub distance: f64,
    /// The near plane's distance.
    pub near: f64,
}

impl Camera {
    pub fn fov_y(&self) -> f64 {
        let t = ((FRAC_PI_2 - self.elevation) / LENS_BLEND).clamp(0.0, 1.0);
        FOV_PLAN + (FOV_OPEN - FOV_PLAN) * t * t * (3.0 - 2.0 * t)
    }

    /// Eye to target, feet.
    pub fn distance(&self) -> f64 {
        self.range * (FOV_OPEN * 0.5).tan() / (self.fov_y() * 0.5).tan()
    }

    /// Right, up, forward. Right is always level, so the horizon is.
    pub fn basis(&self) -> [DVec3; 3] {
        let (sa, ca) = self.azimuth.sin_cos();
        let (se, ce) = self.elevation.sin_cos();
        let f = DVec3::new(sa * ce, ca * ce, -se);
        let r = DVec3::new(ca, -sa, 0.0);
        [r, r.cross(f), f]
    }

    pub fn eye(&self) -> DVec3 {
        self.target - self.basis()[2] * self.distance()
    }

    /// Feet of ground per pixel at the target, across the view.
    pub fn ft_per_px(&self) -> f64 {
        2.0 * self.range * (FOV_OPEN * 0.5).tan() / self.viewport_h
    }

    /// Where a camera that was this one a moment ago and is `now` one will be, going on `by` times as far again: `None`
    /// where it is hardly moving, or was put somewhere else and did not go there.
    pub fn ahead(&self, now: &Camera, by: f64) -> Option<Camera> {
        let step = now.target - self.target;
        let closer = (now.range / self.range).ln();
        let turn = (now.azimuth - self.azimuth + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        if step.length() > now.range || closer.abs() > 0.5 || turn.abs() > 0.5 || (step.length() < now.range * 5e-4 && closer.abs() < 1e-3 && turn.abs() < 1e-3) {
            return None;
        }
        Some(Camera {
            target: now.target + step * by,
            azimuth: now.azimuth + (turn * by).clamp(-0.8, 0.8),
            elevation: (now.elevation + (now.elevation - self.elevation) * by).clamp(0.05, FRAC_PI_2),
            range: now.range * (closer * by).clamp(-1.0, 1.0).exp(),
            ..*now
        })
    }

    /// Resolve for a frame. `origin` is any point near the scene; the site's
    /// south-west corner is used so buffers built once stay valid.
    pub fn view(&self, origin: DVec3) -> View {
        let [r, u, f] = self.basis();
        let fov = self.fov_y();
        let distance = self.distance();
        let eye = self.target - f * distance;
        let e = eye - origin;
        // world -> eye space (x right, y up, looking down -z)
        let view = DMat4::from_cols(
            DVec4::new(r.x, u.x, -f.x, 0.0),
            DVec4::new(r.y, u.y, -f.y, 0.0),
            DVec4::new(r.z, u.z, -f.z, 0.0),
            DVec4::new(-r.dot(e), -u.dot(e), f.dot(e), 1.0),
        );
        let near = (distance * 0.002).clamp(0.5, 2000.0);
        let proj = Mat4::perspective_infinite_reverse_rh(fov as f32, self.aspect as f32, near as f32);
        let view_proj = (proj.as_dmat4() * view).as_mat4();
        View {
            eye,
            origin,
            eye_rel: e.as_vec3(),
            view_proj,
            planes: frustum_planes(view_proj),
            px_per_rad: self.viewport_h / (2.0 * (fov * 0.5).tan()),
            basis: [r, u, f],
            tan_half: (fov * 0.5).tan(),
            distance,
            near,
        }
    }

    /// The ray through a point of the viewport: `p` in pixels of a viewport
    /// `size` (any units, as long as both use the same), y down.
    pub fn ray(&self, p: DVec2, size: DVec2) -> (DVec3, DVec3) {
        let [r, u, f] = self.basis();
        let th = (self.fov_y() * 0.5).tan();
        let nx = (2.0 * p.x / size.x - 1.0) * th * self.aspect;
        let ny = (1.0 - 2.0 * p.y / size.y) * th;
        (self.eye(), (f + r * nx + u * ny).normalize())
    }

    /// Where a world point falls in the viewport, and whether it is in front.
    pub fn project(&self, w: DVec3, size: DVec2) -> (DVec2, bool) {
        let [r, u, f] = self.basis();
        let d = w - self.eye();
        let z = d.dot(f);
        let th = (self.fov_y() * 0.5).tan();
        let nx = d.dot(r) / (z * th * self.aspect);
        let ny = d.dot(u) / (z * th);
        (DVec2::new((nx + 1.0) * 0.5 * size.x, (1.0 - ny) * 0.5 * size.y), z > 0.0)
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
        Camera { target: DVec3::new(6_371_000.0, 2_129_000.0, 1400.0), azimuth: 0.0, elevation: 0.6, range: 2000.0, aspect: 1.6, viewport_h: 900.0 }
    }
    const SIZE: DVec2 = DVec2::new(1440.0, 900.0);

    #[test]
    fn looking_north_stands_south_of_the_target() {
        let c = cam();
        let e = c.eye();
        assert!(e.y < c.target.y && (e.x - c.target.x).abs() < 1e-6 && e.z > c.target.z);
        assert!(((e - c.target).length() - c.range).abs() < 1e-6, "the open lens stands at the nominal range");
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
        c.elevation = FRAC_PI_2;
        let v = c.view(c.target);
        let north = v.view_proj * Vec3::new(0.0, 100.0, 0.0).extend(1.0);
        let east = v.view_proj * Vec3::new(100.0, 0.0, 0.0).extend(1.0);
        assert!(north.y / north.w > 0.01 && (north.x / north.w).abs() < 1e-3);
        assert!(east.x / east.w > 0.01 && (east.y / east.w).abs() < 1e-3);
    }

    #[test]
    fn ray_and_project_are_inverses_and_agree_with_the_matrix() {
        for el in [0.2, 0.6, 1.2, FRAC_PI_2] {
            let mut c = cam();
            c.elevation = el;
            c.azimuth = 0.7;
            for p in [DVec2::new(100.0, 80.0), DVec2::new(720.0, 450.0), DVec2::new(1300.0, 700.0)] {
                let (o, d) = c.ray(p, SIZE);
                let w = o + d * 1500.0;
                let (q, front) = c.project(w, SIZE);
                assert!(front && (q - p).length() < 1e-6, "el {el}: {p} -> {q}");
                let v = c.view(c.target);
                let clip = v.view_proj.as_dmat4() * (w - v.origin).extend(1.0);
                let m = DVec2::new((clip.x / clip.w + 1.0) * 0.5 * SIZE.x, (1.0 - clip.y / clip.w) * 0.5 * SIZE.y);
                assert!((m - p).length() < 0.05, "el {el}: matrix says {m}, ray says {p}");
            }
        }
    }

    #[test]
    fn the_ground_at_the_target_is_the_same_size_at_every_tilt() {
        let mut sizes = Vec::new();
        for el in [0.3, 0.9, 1.2, 1.45, FRAC_PI_2] {
            let mut c = cam();
            c.elevation = el;
            let [r, ..] = c.basis();
            let a = c.project(c.target - r * 50.0, SIZE).0;
            let b = c.project(c.target + r * 50.0, SIZE).0;
            sizes.push((b - a).length());
            assert!(((b - a).length() * c.ft_per_px() - 100.0).abs() < 1e-6, "ft_per_px is that scale");
        }
        for s in &sizes {
            assert!((s - sizes[0]).abs() < 1e-6, "{sizes:?}");
        }
    }

    #[test]
    fn a_plan_view_does_not_lean_the_relief() {
        // a 200-ft tower at the edge of the screen: where its top and its foot fall
        let mut c = cam();
        c.elevation = FRAC_PI_2;
        let foot = c.ray(DVec2::new(1400.0, 450.0), SIZE);
        let t = (c.target.z - foot.0.z) / foot.1.z;
        let ground = foot.0 + foot.1 * t;
        let lean = (c.project(ground + DVec3::Z * 200.0, SIZE).0 - c.project(ground, SIZE).0).length();
        assert!(lean < 3.0, "a 200-ft rise moved {lean} px in plan");
    }

    #[test]
    fn a_camera_going_somewhere_is_seen_ahead_and_one_that_is_put_somewhere_is_not() {
        let a = Camera { target: DVec3::new(100.0, 200.0, 10.0), azimuth: 6.2, elevation: 0.6, range: 1000.0, aspect: 1.6, viewport_h: 900.0 };
        let b = Camera { target: DVec3::new(110.0, 200.0, 10.0), azimuth: 0.0168, range: 990.0, ..a };
        let c = a.ahead(&b, 20.0).unwrap();
        assert!((c.target.x - 310.0).abs() < 1e-9 && c.target.y == 200.0);
        assert!((c.azimuth - 0.8168).abs() < 1e-3, "past north the short way round, and no further than is worth it: {}", c.azimuth);
        assert!((c.range - 990.0 * 0.99f64.powi(20)).abs() < 1e-6);
        assert!(a.ahead(&a, 20.0).is_none(), "at rest");
        assert!(a.ahead(&Camera { target: DVec3::new(9000.0, 0.0, 0.0), ..a }, 20.0).is_none(), "put somewhere else");
    }
}
