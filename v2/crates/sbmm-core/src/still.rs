//! What a frame is drawn with, moving and at rest: how many of its pixels, where in each of them, and what the
//! sun's own view of the ground covers. Pure arithmetic; the engine draws by it.

use glam::{Mat4, Vec3, Vec4};

/// Where in the pixel sample `n` of a view at rest is taken (1 = its middle), as an offset in pixels:
/// the Halton sequence in 2 and 3, which fills the pixel evenly however many are taken of it.
pub fn offset(n: u32) -> [f32; 2] {
    if n <= 1 {
        return [0.0, 0.0];
    }
    let h = |mut i: u32, b: u32| {
        let (mut f, mut r) = (1.0f32, 0.0f32);
        while i > 0 {
            f /= b as f32;
            r += f * (i % b) as f32;
            i /= b;
        }
        r - 0.5
    };
    [h(n - 1, 2), h(n - 1, 3)]
}

/// How a machine that cannot keep up is helped: while the view moves, frames that come too slowly are drawn with
/// fewer pixels, a step at a time, until they come in time. A view at rest always has all of them. What was
/// found is kept from one movement to the next, and once in a while a step is tried back.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    /// A moving frame's time, evened out over the last few, ms.
    pub ms: f64,
    /// Frames of this movement so far, and of it at this step.
    run: u32,
    held: u32,
    step: usize,
    /// Movements in a row that needed no help.
    easy: u32,
}

/// The parts of the view's pixels a moving frame may be drawn with, each way.
pub const PARTS: [f32; 4] = [1.0, 0.8, 0.64, 0.5];

impl Pace {
    /// A frame has come, `dt_ms` after the one before it.
    pub fn frame(&mut self, moving: bool, dt_ms: f64) {
        if !moving {
            if self.run > 20 {
                self.easy = if self.ms < 20.0 { self.easy + 1 } else { 0 };
                if self.easy >= 3 && self.step > 0 {
                    self.step -= 1;
                    self.easy = 0;
                }
            }
            self.run = 0;
            self.held = 0;
            return;
        }
        self.run += 1;
        self.held += 1;
        // (the first frames of a movement bring in what it newly shows: they say nothing about the machine)
        if self.run < 4 || dt_ms > 1000.0 {
            return;
        }
        // (one very late frame is a hitch and not a pace: it counts as a slow one, no more)
        let dt_ms = dt_ms.min(50.0);
        self.ms = if self.run == 4 { dt_ms } else { self.ms + (dt_ms - self.ms) * 0.15 };
        if self.ms > 26.0 && self.held > 9 && self.step + 1 < PARTS.len() {
            self.step += 1;
            self.held = 0;
            self.easy = 0;
        }
    }

    /// The part a moving frame is drawn with now.
    pub fn part(&self) -> f32 {
        PARTS[self.step]
    }
}

/// The piece of ground the depth map covers: a square about a middle, seen from a sun. Kept in
/// steps, so that a view moving a little goes on using the map it has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Feet from the pack's origin.
    pub mid: [f32; 3],
    pub half: f32,
    pub sun: [f32; 3],
    /// How many things stood there when it was drawn: one more arriving draws it again.
    pub count: usize,
}

impl Fit {
    /// The square for a view about `target` (feet from the pack's origin) that shows `across` feet or so.
    pub fn of(target: Vec3, across: f32, sun: Vec3, count: usize) -> Fit {
        // half its side in steps of a half more, so that zooming draws it again now and then and not on every step
        let half = 200.0 * 1.5f32.powf((across.clamp(200.0, 4000.0) / 200.0).log(1.5).ceil());
        let step = half * 0.25;
        let snap = |v: f32| (v / step).round() * step;
        Fit { mid: [snap(target.x), snap(target.y), (target.z / 100.0).round() * 100.0], half, sun: sun.to_array(), count }
    }

    /// The ground as the sun sees it, for the depth map: x and y across the map, z 1 nearest the sun.
    pub fn proj(&self) -> Mat4 {
        let s = Vec3::from(self.sun).normalize();
        let side = if s.z > 0.999 { Vec3::X } else { Vec3::Z.cross(s).normalize() };
        let up = s.cross(side);
        let m = Vec3::from(self.mid);
        // everything that can cast into the square: the site's relief above and below its middle
        let deep = self.half * 1.6 + 900.0;
        let row = |a: Vec3, by: f32| Vec4::new(a.x * by, a.y * by, a.z * by, -a.dot(m) * by);
        let (x, y, z) = (row(side, 1.0 / self.half), row(up, 1.0 / self.half), row(s, 0.5 / deep));
        Mat4::from_cols(x, y, z + Vec4::new(0.0, 0.0, 0.0, 0.5), Vec4::W).transpose()
    }

    /// The depth of a foot towards the sun, as the map has it.
    pub fn foot(&self) -> f32 {
        0.5 / (self.half * 1.6 + 900.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_of_a_view_at_rest_fill_the_pixel_evenly_and_start_in_its_middle() {
        assert_eq!(offset(0), [0.0, 0.0]);
        assert_eq!(offset(1), [0.0, 0.0]);
        let s: Vec<[f32; 2]> = (1..=16).map(offset).collect();
        assert!(s.iter().all(|p| p.iter().all(|v| v.abs() <= 0.5)));
        // each quarter of the pixel has its share, and their middle is the pixel's
        for q in 0..4 {
            let n = s[1..].iter().filter(|p| (p[0] >= 0.0) as u32 + 2 * (p[1] >= 0.0) as u32 == q).count();
            assert!((2..=6).contains(&n), "quarter {q}: {n} of 15");
        }
        let mid = s.iter().fold([0.0; 2], |m, p| [m[0] + p[0] / 16.0, m[1] + p[1] / 16.0]);
        assert!(mid[0].abs() < 0.06 && mid[1].abs() < 0.06, "{mid:?}");
    }

    #[test]
    fn a_slow_machine_is_given_fewer_pixels_while_it_moves_and_a_quick_one_all_of_them() {
        let mut p = Pace::default();
        for _ in 0..200 {
            p.frame(true, 16.7);
        }
        assert_eq!(p.part(), 1.0);
        for _ in 0..200 {
            p.frame(true, 60.0);
        }
        assert_eq!(p.part(), 0.5, "as few as there are");
        // one late frame among good ones changes nothing
        let mut q = Pace::default();
        for k in 0..100 {
            q.frame(true, if k == 50 { 90.0 } else { 16.7 });
        }
        assert_eq!(q.part(), 1.0);
        // three easy movements give a step back
        for _ in 0..3 {
            p.frame(false, 0.0);
            for _ in 0..60 {
                p.frame(true, 10.0);
            }
        }
        p.frame(false, 0.0);
        assert_eq!(p.part(), 0.64);
        // a movement too short to tell says nothing
        let was = p.part();
        for _ in 0..10 {
            p.frame(false, 0.0);
            p.frame(true, 500.0);
        }
        assert_eq!(p.part(), was);
    }

    #[test]
    fn the_suns_view_holds_its_square_of_ground_with_what_stands_nearer_the_sun_nearer_it() {
        let sun = Vec3::new(-0.6, 0.3, 0.5).normalize();
        let f = Fit::of(Vec3::new(1234.0, -567.0, 1350.0), 900.0, sun, 3);
        assert!(f.half >= 900.0 && f.half < 900.0 * 1.51);
        let m = f.proj();
        let at = |p: Vec3| m * p.extend(1.0);
        let mid = Vec3::from(f.mid);
        let c = at(mid);
        assert!(c.x.abs() < 1e-3 && c.y.abs() < 1e-3 && (c.z - 0.5).abs() < 1e-3 && c.w == 1.0, "{c:?}");
        for (dx, dy) in [(-0.7, -0.7), (0.7, -0.7), (0.7, 0.7), (-0.7, 0.7)] {
            let c = at(mid + Vec3::new(dx * f.half, dy * f.half, 0.0));
            assert!(c.x.abs() < 1.0 && c.y.abs() < 1.0 && c.z > 0.0 && c.z < 1.0, "{c:?}");
        }
        // a step towards the sun is nearer it and at the same place of the map
        let up = at(mid + sun * 100.0);
        assert!((up.z - 0.5 - 100.0 * f.foot()).abs() < 1e-3 && up.x.abs() < 1e-3 && up.y.abs() < 1e-3);
        // a small move of the view goes on using the map it has; a large one, or another sun, does not
        assert_eq!(Fit::of(Vec3::new(1240.0, -560.0, 1352.0), 905.0, sun, 3), f);
        assert_ne!(Fit::of(Vec3::new(2400.0, -560.0, 1352.0), 905.0, sun, 3), f);
        assert_ne!(Fit::of(Vec3::new(1234.0, -567.0, 1350.0), 900.0, Vec3::new(0.0, -0.8, 0.6), 3), f);
        // straight overhead there is still a map
        assert!(Fit::of(Vec3::ZERO, 900.0, Vec3::Z, 0).proj().is_finite());
    }
}
