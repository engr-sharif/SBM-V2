//! Standing on the site and walking it.
//!
//! A walker is a place on the ground, the height its feet are at, and where it
//! looks. It is posed as the same `Camera` everything else uses — the target is
//! a point `REACH` feet along the look, so the eye is where the walker's eye is
//! — with an elevation that may be BELOW nothing: looking up is a negative one.
//! The lens stays open because a walker never looks down past `LOOK_DOWN`, which
//! is where the orbit's lens would begin to close (`camera.rs`).
//!
//! The ground is a grid of nodes a foot apart and the finest of it arrives as
//! it is needed, so the eye does not ride on the height under it: it follows a
//! smoothed height, sampled a moment AHEAD of the walker by as long as the
//! smoothing lags, so that on a steady slope it neither sinks nor floats.
//!
//! Where a foot will not go is the surface's to say (`Surface::bar`): off the
//! surveyed ground, into still water, through a wall. A walker that meets one
//! slides along it, and says what it met.

use crate::camera::{Camera, FOV_OPEN};
use crate::rig::Surface;
use glam::{DVec2, DVec3};
use std::f64::consts::{PI, TAU};

/// The eye over the ground, feet.
pub const EYE_FT: f64 = 5.6;
/// The point looked at is this far along the look, feet: what "the scale of the
/// view" means to everything that asks the camera for one (names, line
/// weights, contour steps), and nothing the walker can see.
pub const REACH: f64 = 250.0;
/// How far down and up a walker looks, radians from level.
pub const LOOK_DOWN: f64 = 1.04;
pub const LOOK_UP: f64 = 1.40;
/// Feet a second: as it starts, and the range the wheel has it over.
pub const PACE: f64 = 9.0;
pub const PACES: [f64; 2] = [3.0, 60.0];
/// Running is this many times the pace.
pub const RUN: f64 = 3.0;
/// The highest it rises over the ground, feet.
pub const CEILING: f64 = 400.0;
/// Over water it hovers this far up.
const HOVER: f64 = 4.0;
/// And over a building, clear of its roof.
const ROOF: f64 = 32.0;
const GO_TAU: f64 = 0.16;
const STOP_TAU: f64 = 0.10;
const FEET_TAU: f64 = 0.11;
const SPIN_TAU: f64 = 0.16;
/// A bank steeper than this (rise over run) is climbed by nobody, and walked down by nobody past this again.
const TOO_STEEP: f64 = 1.7;
const DROP: f64 = 2.4;

/// What stops a foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    /// Still water deeper than a step.
    Water,
    /// The end of the surveyed ground.
    Edge,
    /// A building.
    Wall,
    /// A bank too steep to climb.
    Steep,
}

#[derive(Clone, Debug)]
pub struct Walker {
    pub at: DVec2,
    /// The smoothed height the eye stands on.
    pub feet: f64,
    /// How far up it has risen, and how fast it is rising.
    pub lift: f64,
    climb: f64,
    vel: DVec2,
    /// The bearing looked along (0 north, east positive) and the angle looked UP at, radians.
    pub yaw: f64,
    pub pitch: f64,
    spin: DVec2,
    /// A bearing it is turning to by itself.
    face: Option<f64>,
    pub pace: f64,
    /// What the keys or the stick ask for: right and forward, each -1 to 1; up; running.
    wish: DVec2,
    rise: f64,
    run: bool,
    /// The hand is on the look: where it was last, and its recent path for the speed it lets go at.
    hand: Option<DVec2>,
    trail: Vec<(f64, DVec2)>,
    /// What it is up against now, while it is being asked to go there.
    pub bar: Option<Bar>,
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

/// The ground's height about a place: the mean over a couple of feet, so that a node is not a step.
fn about(s: &dyn Surface, p: DVec2) -> Option<f64> {
    let h = s.height(p.x, p.y)?;
    let (mut sum, mut n) = (h * 2.0, 2.0);
    for (dx, dy) in [(1.4, 0.0), (-1.4, 0.0), (0.0, 1.4), (0.0, -1.4), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        if let Some(v) = s.height(p.x + dx, p.y + dy) {
            sum += v;
            n += 1.0;
        }
    }
    Some(sum / n)
}

/// Whether a foot may be put here: `None`, or what is in the way. A step past
/// the edge of a thing is allowed, or nobody could stand at the water's edge.
pub fn bar_at(s: &dyn Surface, p: DVec2) -> Option<Bar> {
    let b = s.bar(p.x, p.y)?;
    let step = match b {
        Bar::Water => 2.0,
        Bar::Wall => return Some(b),
        _ => 0.0,
    };
    let clear = step > 0.0 && (0..8).any(|k| { let a = k as f64 * TAU / 8.0; s.bar(p.x + a.sin() * step, p.y + a.cos() * step).is_none() });
    (!clear).then_some(b)
}

/// The nearest place to `p` that can be stood on, within `far` feet of it.
/// `open` refuses a place for a reason that is not the ground's (under a tree).
pub fn footing(s: &dyn Surface, p: DVec2, far: f64, open: &dyn Fn(DVec2) -> bool) -> Option<DVec2> {
    let good = |q: DVec2| s.height(q.x, q.y).is_some() && s.bar(q.x, q.y).is_none() && open(q);
    // (the very place asked for may be a step into the water, as a walker may; one that is looked for is dry)
    if good(p) || (s.height(p.x, p.y).is_some() && bar_at(s, p).is_none() && open(p)) {
        return Some(p);
    }
    let mut r = 5.0;
    while r <= far {
        let n = ((r * TAU / 12.0) as usize).clamp(12, 48);
        for k in 0..n {
            let a = k as f64 * TAU / n as f64;
            let q = p + DVec2::new(a.sin(), a.cos()) * r;
            if good(q) {
                return Some(q);
            }
        }
        r *= 1.25;
    }
    None
}

impl Walker {
    /// Standing at a place, looking along a bearing. `None` where there is no ground.
    pub fn new(at: DVec2, yaw: f64, pitch: f64, s: &dyn Surface) -> Option<Walker> {
        Some(Walker {
            at,
            feet: about(s, at)?,
            lift: 0.0,
            climb: 0.0,
            vel: DVec2::ZERO,
            yaw: wrap(yaw),
            pitch: pitch.clamp(-LOOK_DOWN, LOOK_UP),
            spin: DVec2::ZERO,
            face: None,
            pace: PACE,
            wish: DVec2::ZERO,
            rise: 0.0,
            run: false,
            hand: None,
            trail: Vec::new(),
            bar: None,
        })
    }

    pub fn eye(&self) -> DVec3 {
        self.at.extend(self.feet + EYE_FT + self.lift)
    }

    /// Feet a second, along the ground.
    pub fn speed(&self) -> f64 {
        self.vel.length()
    }

    /// The camera at the walker's eye; `like` gives the viewport.
    pub fn camera(&self, like: &Camera) -> Camera {
        let mut c = Camera { target: DVec3::ZERO, azimuth: self.yaw, elevation: -self.pitch, range: REACH, ..*like };
        c.target = self.eye() + c.basis()[2] * c.distance();
        c
    }

    // ---- the hand ---------------------------------------------------------

    pub fn wish(&mut self, right: f64, forward: f64, up: f64, run: bool) {
        let w = DVec2::new(if right.is_finite() { right } else { 0.0 }, if forward.is_finite() { forward } else { 0.0 });
        self.wish = w / w.length().max(1.0);
        self.rise = if up.is_finite() { up.clamp(-1.0, 1.0) } else { 0.0 };
        self.run = run;
    }

    /// Faster (above nothing) or slower, by a factor of `exp(by)`.
    pub fn quicken(&mut self, by: f64) {
        self.pace = (self.pace * by.exp()).clamp(PACES[0], PACES[1]);
    }

    /// Turn and tip the look at once: a mouse that is held by the view.
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        self.spin = DVec2::ZERO;
        self.turn(d_yaw, d_pitch);
    }

    /// Turn to a bearing, the short way round.
    pub fn face(&mut self, yaw: f64) {
        self.spin = DVec2::ZERO;
        self.face = Some(yaw);
    }

    fn turn(&mut self, d_yaw: f64, d_pitch: f64) {
        self.yaw += d_yaw;
        self.pitch = (self.pitch + d_pitch).clamp(-LOOK_DOWN, LOOK_UP);
    }

    pub fn grab(&mut self, px: DVec2, t: f64) {
        (self.spin, self.face) = (DVec2::ZERO, None);
        self.hand = Some(px);
        self.trail.clear();
        self.trail.push((t, DVec2::new(self.yaw, self.pitch)));
    }

    /// The scene goes with the hand, as it does everywhere else: what was
    /// under the pointer stays near it. `size` is the view, pointer pixels.
    pub fn drag(&mut self, px: DVec2, t: f64, size: DVec2) {
        let Some(was) = self.hand else { return };
        self.hand = Some(px);
        // (a narrow screen would take five strokes to turn about: there the hand counts for more)
        let gain = if size.x < 700.0 { 2.0 } else { 1.3 };
        let k = 2.0 * (FOV_OPEN * 0.5).tan() / size.y.max(1.0) * gain;
        let d = px - was;
        self.turn(-d.x * k, d.y * k);
        self.trail.push((t, DVec2::new(self.yaw, self.pitch)));
        let keep = self.trail.iter().position(|s| t - s.0 <= 0.12).unwrap_or(self.trail.len() - 1);
        self.trail.drain(..keep);
    }

    pub fn release(&mut self, t: f64) {
        if self.hand.take().is_some() {
            if let (Some(a), Some(b)) = (self.trail.first(), self.trail.last()) {
                if t - b.0 < 0.09 && b.0 - a.0 > 0.012 {
                    self.spin = (b.1 - a.1) / (b.0 - a.0);
                }
            }
        }
        self.trail.clear();
    }

    // ---- time -------------------------------------------------------------

    /// How fast the ground lets it go along `dir` (a unit vector), as a share of its pace; what is too steep.
    fn footed(&self, dir: DVec2, s: &dyn Surface) -> (f64, Option<Bar>) {
        let (Some(a), Some(b)) = (about(s, self.at), about(s, self.at + dir * 4.0)) else { return (1.0, None) };
        let grade = (b - a) / 4.0;
        if !(-DROP..=TOO_STEEP).contains(&grade) {
            return (0.0, Some(Bar::Steep));
        }
        (if grade > 0.0 { (-2.0 * (grade - 0.08).max(0.0)).exp() } else { (-1.1 * (-grade - 0.2).max(0.0)).exp() }, None)
    }

    /// Advance by `dt` seconds. True while anything is still moving.
    pub fn update(&mut self, dt: f64, s: &dyn Surface) -> bool {
        let dt = dt.clamp(0.0, 0.25);
        let mut busy = self.hand.is_some();

        // the look goes on after the hand lets go, and dies away
        if self.hand.is_none() && self.spin.length() > 0.02 {
            let d = self.spin * dt;
            self.turn(d.x, d.y);
            self.spin *= (-dt / SPIN_TAU).exp();
            busy = true;
        } else if self.hand.is_none() {
            self.spin = DVec2::ZERO;
            self.yaw = wrap(self.yaw);
        }

        if let Some(to) = self.face {
            let d = wrap(to - self.yaw);
            self.yaw += d * (1.0 - (-dt / 0.14).exp());
            if d.abs() < 1e-3 {
                (self.yaw, self.face) = (wrap(to), None);
            }
            busy = true;
        }

        // up and down
        let aloft = self.lift > 2.0;
        let want = self.rise * (if self.run { RUN } else { 1.0 }) * (self.pace.max(8.0) + self.lift * 0.5);
        self.climb += (want - self.climb) * (1.0 - (-dt / 0.2).exp());
        if self.rise == 0.0 && self.climb.abs() < 0.05 {
            self.climb = 0.0;
        }
        let least = match bar_at(s, self.at) {
            Some(Bar::Water) => HOVER,
            Some(Bar::Wall) if self.lift >= ROOF * 0.9 => ROOF,
            _ => 0.0,
        };
        if self.climb != 0.0 || self.lift < least {
            let to = self.lift + self.climb * dt;
            self.lift = if to < least { self.lift.min(least) + (least - self.lift.min(least)) * (1.0 - (-dt / 0.15).exp()) } else { to.min(CEILING) };
            if to < least && (self.lift - least).abs() < 0.02 {
                self.lift = least;
            }
            if self.lift <= least && self.climb < 0.0 || self.lift >= CEILING && self.climb > 0.0 {
                self.climb = 0.0;
            }
            busy = true;
        }

        // along the ground
        let (fwd, right) = (DVec2::new(self.yaw.sin(), self.yaw.cos()), DVec2::new(self.yaw.cos(), -self.yaw.sin()));
        let mut go = (right * self.wish.x + fwd * self.wish.y) * self.pace * if self.run { RUN } else { 1.0 };
        let asked = go.length() > 1e-9;
        let mut bar = None;
        if aloft {
            // from higher up the same pace covers the ground too slowly to feel like moving
            go *= 1.0 + (self.lift - 2.0) * 0.03;
        } else if asked {
            let (k, steep) = self.footed(go.normalize(), s);
            go *= k;
            bar = steep;
        }
        let tau = if asked { GO_TAU } else { STOP_TAU };
        self.vel += (go - self.vel) * (1.0 - (-dt / tau).exp());
        if !asked && self.vel.length() < 0.08 {
            self.vel = DVec2::ZERO;
        }
        if self.vel != DVec2::ZERO {
            let pieces = (self.vel.length() * dt / 1.5).ceil().max(1.0);
            for _ in 0..pieces as usize {
                let step = self.vel * (dt / pieces);
                match self.barred(self.at + step, aloft, s) {
                    None => self.at += step,
                    Some(b) => {
                        bar = Some(b);
                        // along it: the turn nearest the way it was going that is clear (met head on, it stops)
                        let slid = [0.35f64, -0.35, 0.8, -0.8].into_iter().find_map(|a| {
                            let q = DVec2::from_angle(a).rotate(step) * a.cos();
                            self.barred(self.at + q, aloft, s).is_none().then_some(q)
                        });
                        match slid {
                            Some(q) => {
                                self.at += q;
                                self.vel = q / (dt / pieces);
                            }
                            None => {
                                self.vel = DVec2::ZERO;
                                break;
                            }
                        }
                    }
                }
            }
            busy = true;
        }
        self.bar = bar.filter(|_| asked);

        // the eye follows the ground: a moment ahead, by as long as it lags
        if let Some(to) = about(s, self.at + self.vel * FEET_TAU).or_else(|| about(s, self.at)) {
            let d = to - self.feet;
            if self.vel == DVec2::ZERO && d.abs() < 0.004 {
                self.feet = to;
            } else {
                self.feet += d * (1.0 - (-dt / FEET_TAU).exp());
                busy = true;
            }
        }
        if let Some(h) = s.height(self.at.x, self.at.y) {
            // whatever the smoothing says, the eye is not in the bank
            self.feet = self.feet.max(h - 1.6);
        }
        busy
    }

    fn barred(&self, p: DVec2, aloft: bool, s: &dyn Surface) -> Option<Bar> {
        if s.height(p.x, p.y).is_none() {
            return Some(Bar::Edge);
        }
        match bar_at(s, p) {
            Some(Bar::Water | Bar::Steep) if aloft => None,
            Some(Bar::Wall) if self.lift >= ROOF => None,
            // (one that is already where it may not be is let out of it)
            Some(b) if bar_at(s, self.at) != Some(b) => Some(b),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    /// Rolling ground surveyed east of x = 0, with the lidar's own roughness on it, a round pond
    /// and a wall of a bank.
    struct Site;
    const POND: DVec2 = DVec2::new(600.0, 0.0);
    impl Surface for Site {
        fn height(&self, x: f64, y: f64) -> Option<f64> {
            // (the pond lies in a bowl that comes down to it over a hundred and fifty feet)
            let shore = (((DVec2::new(x, y) - POND).length() - 100.0) / 150.0).clamp(0.0, 1.0);
            let node = |i: f64, j: f64| 1400.0 + 30.0 * (i * 0.012).sin() + 24.0 * (j * 0.015).cos() + 0.12 * ((i * 12.9898 + j * 78.233).sin() * 43758.5453).fract();
            let (i, j) = (x.floor(), y.floor());
            let (u, v) = (x - i, y - j);
            let bank = if x > 1500.0 { ((x - 1500.0) * 3.0).min(60.0) } else { 0.0 };
            let land = (node(i, j) * (1.0 - u) + node(i + 1.0, j) * u) * (1.0 - v) + (node(i, j + 1.0) * (1.0 - u) + node(i + 1.0, j + 1.0) * u) * v + bank;
            Some(1380.0 + (land - 1380.0) * shore)
        }
        fn surveyed(&self, x: f64, _: f64) -> bool {
            x > 0.0
        }
        fn bar(&self, x: f64, y: f64) -> Option<Bar> {
            if !self.surveyed(x, y) {
                Some(Bar::Edge)
            } else if (1000.0..1040.0).contains(&x) && (780.0..820.0).contains(&y) {
                Some(Bar::Wall)
            } else {
                ((DVec2::new(x, y) - POND).length() < 100.0).then_some(Bar::Water)
            }
        }
    }

    const DT: f64 = 1.0 / 60.0;
    fn at(x: f64, y: f64, yaw: f64) -> Walker {
        Walker::new(DVec2::new(x, y), yaw, 0.0, &Site).unwrap()
    }
    fn settle(w: &mut Walker) -> u32 {
        let mut n = 0;
        while w.update(DT, &Site) {
            n += 1;
            assert!(n < 600, "the walker never settled");
        }
        n
    }

    #[test]
    fn it_stands_still_and_is_idle_until_asked_and_settles_when_let_go() {
        let mut w = at(200.0, 300.0, 0.0);
        assert!(!w.update(DT, &Site), "standing is idle");
        w.wish(0.0, 1.0, 0.0, false);
        let mut speeds = vec![0.0];
        for _ in 0..90 {
            assert!(w.update(DT, &Site));
            speeds.push(w.speed());
        }
        // it gathers speed and does not start at it; and no frame changes it by much
        assert!(speeds[1] < PACE * 0.2 && speeds[60] > PACE * 0.4, "{:?}", &speeds[..8]);
        assert!(speeds.windows(2).all(|s| (s[1] - s[0]).abs() < PACE * 0.12));
        let from = w.at;
        w.wish(0.0, 0.0, 0.0, false);
        let n = settle(&mut w);
        assert!(n > 5 && n < 90 && (w.at - from).length() < 2.0, "it stopped in {n} frames and {} ft", (w.at - from).length());
        assert!(!w.update(DT, &Site), "and then nothing moves");
    }

    #[test]
    fn the_eye_keeps_its_height_over_rolling_ground_and_does_not_shake_on_the_nodes() {
        for run in [false, true] {
            let mut w = at(200.0, 300.0, 1.1);
            w.wish(0.0, 1.0, 0.0, run);
            let mut z = Vec::new();
            for k in 0..900 {
                w.update(DT, &Site);
                if !(w.at.x > 20.0 && w.at.x < 1400.0) || (w.at - POND).length() < 130.0 {
                    break;
                }
                let h = Site.height(w.at.x, w.at.y).unwrap();
                if k > 30 {
                    assert!((w.eye().z - h - EYE_FT).abs() < 0.45, "run {run}: the eye is {} ft up", w.eye().z - h);
                }
                z.push(w.eye().z);
            }
            assert!(z.len() > 300);
            // the second difference is the shake: a hundredth of a foot between frames is under a tenth of a pixel at arm's length
            let shake = z[40..].windows(3).map(|v| (v[2] - 2.0 * v[1] + v[0]).abs()).fold(0.0, f64::max);
            assert!(shake < 0.03, "run {run}: the eye shook by {shake} ft");
        }
    }

    #[test]
    fn it_walks_where_it_looks_and_sideways_and_running_is_faster() {
        let mut w = at(1000.0, 500.0, FRAC_PI_2);
        w.wish(0.0, 1.0, 0.0, false);
        for _ in 0..60 {
            w.update(DT, &Site);
        }
        let d = w.at - DVec2::new(1000.0, 500.0);
        assert!(d.x > 4.0 && d.y.abs() < 0.01, "east: {d}");
        let mut r = at(1000.0, 500.0, FRAC_PI_2);
        r.wish(1.0, 0.0, 0.0, true);
        for _ in 0..60 {
            r.update(DT, &Site);
        }
        let e = r.at - DVec2::new(1000.0, 500.0);
        assert!(e.y < -10.0 && e.x.abs() < 0.01, "right of east is south, and running: {e}");
        // both at once is no faster than either
        let mut b = at(1000.0, 500.0, FRAC_PI_2);
        b.wish(1.0, 1.0, 0.0, false);
        for _ in 0..90 {
            b.update(DT, &Site);
        }
        assert!(b.speed() <= PACE + 1e-6);
    }

    #[test]
    fn it_stops_at_the_waters_edge_and_slides_along_it() {
        // straight at the middle of the pond: it stops a step into it at the most
        let mut w = at(420.0, 0.0, FRAC_PI_2);
        w.wish(0.0, 1.0, 0.0, true);
        let mut met = 0;
        for _ in 0..300 {
            w.update(DT, &Site);
            assert!((w.at - POND).length() > 97.5, "it is in the water: {}", (w.at - POND).length());
            met += (w.bar == Some(Bar::Water)) as u32;
        }
        assert!(met > 60, "and it says so ({met} frames)");
        // at a slant it goes round
        let mut w = at(420.0, -80.0, FRAC_PI_2);
        w.wish(0.0, 1.0, 0.0, false);
        for _ in 0..3600 {
            w.update(DT, &Site);
            assert!((w.at - POND).length() > 97.5);
        }
        assert!(w.at.x > 640.0, "it slid round and went on: {}", w.at);
    }

    #[test]
    fn it_does_not_leave_the_surveyed_ground_not_even_in_the_air() {
        for up in [0.0, 1.0] {
            let mut w = at(80.0, 300.0, -FRAC_PI_2);
            w.wish(0.0, 1.0, up, true);
            for _ in 0..600 {
                w.update(DT, &Site);
                assert!(w.at.x > 0.0);
            }
            assert_eq!(w.bar, Some(Bar::Edge));
        }
    }

    #[test]
    fn a_bank_slows_it_and_a_wall_of_one_stops_it() {
        let time_to = |up: bool| {
            // the steepest of the rolling ground, uphill and down
            let mut w = at(261.0, 0.0, if up { -FRAC_PI_2 } else { FRAC_PI_2 });
            w.wish(0.0, 1.0, 0.0, false);
            for _ in 0..120 {
                w.update(DT, &Site);
            }
            w.speed()
        };
        assert!(time_to(true) < time_to(false) * 0.8, "{} up, {} down", time_to(true), time_to(false));
        let mut w = at(1460.0, 200.0, FRAC_PI_2);
        w.wish(0.0, 1.0, 0.0, false);
        for _ in 0..1200 {
            w.update(DT, &Site);
        }
        assert!(w.at.x < 1503.0 && w.bar == Some(Bar::Steep), "{} {:?}", w.at, w.bar);
    }

    #[test]
    fn it_looks_up_at_the_sky_and_down_at_its_feet_and_no_further() {
        let mut w = at(200.0, 300.0, 0.0);
        let like = Camera { target: DVec3::ZERO, azimuth: 0.0, elevation: 1.0, range: 1.0, aspect: 1.6, viewport_h: 900.0 };
        for (by, pitch) in [(9.0, LOOK_UP), (-9.0, -LOOK_DOWN)] {
            w.look(0.0, by);
            assert_eq!(w.pitch, pitch);
            let c = w.camera(&like);
            // the eye is the walker's, the look is the pitch, and the lens is open at both ends of it
            assert!((c.eye() - w.eye()).length() < 1e-6 && (c.basis()[2].z - pitch.sin()).abs() < 1e-9);
            assert!((c.fov_y() - FOV_OPEN).abs() < 1e-3, "the lens is {} at {pitch}", c.fov_y());
            let v = c.view(DVec3::new(0.0, 0.0, 0.0));
            assert!(v.view_proj.is_finite() && v.near <= 0.5);
        }
        // a drag to the right brings what is on the left into view, as the ground follows the hand everywhere
        let was = w.yaw;
        w.grab(DVec2::new(700.0, 400.0), 0.0);
        w.drag(DVec2::new(800.0, 400.0), 0.05, DVec2::new(1440.0, 900.0));
        assert!(w.yaw < was);
        w.release(0.06);
        let n = settle(&mut w);
        assert!(n > 3, "a flick carries on");
    }

    #[test]
    fn it_rises_over_the_water_and_comes_down_to_its_own_height() {
        let mut w = at(420.0, 0.0, FRAC_PI_2);
        w.wish(0.0, 0.0, 1.0, false);
        for _ in 0..180 {
            w.update(DT, &Site);
        }
        assert!(w.lift > 15.0 && w.lift < CEILING);
        w.wish(0.0, 1.0, 0.0, false);
        for _ in 0..3600 {
            w.update(DT, &Site);
            if w.at.x > 600.0 {
                break;
            }
        }
        assert!((w.at - POND).length() < 5.0, "it is over the middle of the pond");
        w.wish(0.0, 0.0, -1.0, false);
        for _ in 0..1200 {
            w.update(DT, &Site);
        }
        assert!((w.lift - HOVER).abs() < 0.1, "over water it hovers, {} ft up", w.lift);
        // and on dry ground it comes all the way down
        let mut w = at(200.0, 300.0, 0.0);
        w.wish(0.0, 0.0, 1.0, false);
        for _ in 0..60 {
            w.update(DT, &Site);
        }
        w.wish(0.0, 0.0, -1.0, false);
        for _ in 0..600 {
            w.update(DT, &Site);
        }
        w.wish(0.0, 0.0, 0.0, false);
        settle(&mut w);
        assert_eq!(w.lift, 0.0);
    }

    #[test]
    fn a_building_is_walked_round_and_only_flown_over_clear_of_its_roof() {
        let house = |w: &Walker| (1000.0..1040.0).contains(&w.at.x) && (780.0..820.0).contains(&w.at.y);
        for up in [0.0, 6.0] {
            let mut w = at(1020.0, 740.0, 0.0);
            w.lift = up;
            w.wish(0.0, 1.0, 0.0, false);
            for _ in 0..600 {
                w.update(DT, &Site);
                assert!(!house(&w), "through the wall at {} ft up", w.lift);
            }
            assert_eq!(w.bar, Some(Bar::Wall));
        }
        let mut w = at(1020.0, 740.0, 0.0);
        w.lift = 60.0;
        w.wish(0.0, 1.0, 0.0, false);
        while !(w.at.y > 800.0) {
            w.update(DT, &Site);
        }
        w.wish(0.0, 0.0, -1.0, false);
        for _ in 0..900 {
            w.update(DT, &Site);
        }
        assert!(house(&w) && (w.lift - ROOF).abs() < 0.5, "over the roof it stays over it: {}", w.lift);
    }

    #[test]
    fn the_nearest_footing_to_a_place_in_the_water_is_on_its_shore() {
        let p = footing(&Site, POND, 900.0, &|_| true).unwrap();
        let r = (p - POND).length();
        assert!((100.0..130.0).contains(&r), "{r}");
        assert_eq!(footing(&Site, DVec2::new(200.0, 300.0), 900.0, &|_| true), Some(DVec2::new(200.0, 300.0)));
        assert_eq!(footing(&Site, DVec2::new(-9000.0, 0.0), 900.0, &|_| true), None);
        let clear = footing(&Site, DVec2::new(200.0, 300.0), 900.0, &|q| q.x > 260.0).unwrap();
        assert!(clear.x > 260.0);
    }
}
