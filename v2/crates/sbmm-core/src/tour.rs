//! A tour: one continuous movement of the camera through a set of views.
//!
//! A view is a camera — the place looked at, a bearing, an angle, a distance —
//! or a place stood on with a look (`walk.rs`). The path is one curve through
//! all of them in those same terms, so a plan view, a tilted one and one at eye
//! level are points of one space and the eye goes smoothly from any to any.
//!
//! Where the tour DWELLS on a view it does not freeze: it drifts across it, a
//! degree or so a second (closer, in a plan view), and the middle of the dwell
//! is the view exactly. From the end of one dwell to the start of the next the
//! movement is a fifth-degree curve that takes up the speed the drift had and
//! gives it to the next, with no acceleration at either end; a view with no
//! dwell is passed through at the speed of the way past it. So the speed is
//! continuous everywhere, and so is its change.
//!
//! A long way between two close views rises in the middle, as an aeroplane
//! does, and the whole of it is held clear of the ground: where the curve would
//! come too near a hill it is lifted, by a smooth curve that is over every
//! place it has to be (`clear`).

use crate::camera::Camera;
use crate::rig::{Surface, MAX_RANGE, MIN_ELEVATION, MIN_RANGE};
use crate::walk::{EYE_FT, REACH};
use glam::DVec3;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The drift across a dwell: degrees a second about a tilted view, and how much nearer a plan view comes, a second.
const DRIFT: f64 = 1.1 * PI / 180.0;
const NEARER: f64 = 0.012;
/// The eye keeps this far over the ground on the way, feet, unless the views themselves are nearer it.
const CLEAR_FT: f64 = 30.0;
/// The lift is worked out this many times a second, and spreads over this many of them either side.
const PER_S: f64 = 20.0;
const SPREAD: usize = 24;

/// One view of a tour.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub cam: Camera,
    /// Stood at, this far over the ground (else the target is on the ground).
    pub stand: Option<f64>,
    pub dwell: f64,
    /// The camera exactly as it is, on the ground or not (where a flight begins).
    pub hold: bool,
}

/// What a camera is, as the curve has it: where it looks (x, y, z), bearing, elevation, the log of its distance.
type P = [f64; 6];

#[derive(Clone, Debug)]
struct Knot {
    from: f64,
    to: f64,
    p: P,
    v: P,
    stand: Option<f64>,
    hold: bool,
    /// How far over the ground its own eye is, feet, up to `CLEAR_FT`.
    room: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Manner {
    /// Longer legs and drifting dwells, for a tour; else a flight from one view to another.
    pub tour: bool,
    /// No movement at all: each view, and then the next.
    pub cuts: bool,
}

#[derive(Clone, Debug)]
pub struct Path {
    knots: Vec<Knot>,
    /// What each leg rises by in its middle: the log of the distance, and the elevation.
    rise: Vec<[f64; 2]>,
    lift: Vec<f64>,
    like: Camera,
    /// Once about the last knot, this many seconds, in place of a way between knots.
    turn: f64,
    cuts: bool,
    pub seconds: f64,
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
/// Nothing at both ends, one in the middle, and no speed or acceleration at the ends.
fn hump(s: f64) -> f64 {
    let k = s * (1.0 - s);
    64.0 * k * k * k
}
/// The fifth-degree curve from `a` to `b` in `t` seconds with these speeds at its ends and no acceleration there.
fn quintic(a: f64, va: f64, b: f64, vb: f64, t: f64, s: f64) -> f64 {
    let (s2, s3) = (s * s, s * s * s);
    let up = s3 * (10.0 - 15.0 * s + 6.0 * s2);
    a + (b - a) * up + va * t * (s - s3 * (6.0 - 8.0 * s + 3.0 * s2)) + vb * t * s3 * (-4.0 + 7.0 * s - 3.0 * s2)
}

/// How long the way from one view to the next takes, seconds.
fn leg_s(a: &P, b: &P, tour: bool) -> f64 {
    let far = (b[0] - a[0]).hypot(b[1] - a[1]);
    let wide = a[5].max(b[5]).exp();
    let travel = (1.0 + far / wide).ln() + (b[5] - a[5]).abs() * 0.5;
    let swing = (b[3] - a[3]).abs() * 0.5 + (b[4] - a[4]).abs() * 0.6;
    if tour { (2.4 + 2.4 * travel + 1.4 * swing).clamp(3.0, 11.0) } else { (0.8 + 0.55 * travel + 0.35 * swing).clamp(0.6, 3.4) }
}

impl Path {
    /// The way through `stops`, in order. `None` for none. The ground is asked for the height of each now;
    /// `seat` asks again.
    pub fn new(stops: &[Stop], how: Manner, s: &dyn Surface) -> Option<Path> {
        let like = stops.first()?.cam;
        let mut knots: Vec<Knot> = Vec::new();
        for q in stops {
            let c = &q.cam;
            let range = if q.hold { c.range } else if q.stand.is_some() { REACH } else { c.range.clamp(MIN_RANGE, MAX_RANGE) };
            let el = if q.hold || q.stand.is_some() { c.elevation } else { c.elevation.clamp(MIN_ELEVATION, FRAC_PI_2) };
            // bearings follow on from one another the short way round
            let az = knots.last().map_or(c.azimuth, |k| k.p[3] + wrap(c.azimuth - k.p[3]));
            let p = [c.target.x, c.target.y, c.target.z, az, el, range.ln()];
            knots.push(Knot { from: 0.0, to: 0.0, p, v: [0.0; 6], stand: q.stand, hold: q.hold, room: 0.0 });
        }
        let mut t = 0.0;
        let mut rise = Vec::new();
        for i in 0..knots.len() {
            if i > 0 {
                let (a, b) = (&knots[i - 1].p, &knots[i].p);
                let far = (b[0] - a[0]).hypot(b[1] - a[1]);
                let up = ((0.55 * far.max(1.0)).ln() - (a[5] + b[5]) * 0.5).clamp(0.0, 3.0);
                let tip = (up / 0.7).min(1.0) * (0.5 - (a[4] + b[4]) * 0.5).max(0.0);
                rise.push([up, tip]);
                t += if how.cuts { 0.0 } else { leg_s(a, b, how.tour) };
            }
            let dwell = stops[i].dwell.max(0.0);
            let k = &mut knots[i];
            (k.from, k.to) = (t, t + dwell);
            t += dwell;
        }
        let mut path = Path { knots, rise, lift: Vec::new(), like, turn: 0.0, cuts: how.cuts, seconds: t };
        path.seat(1.0, s);
        path.speeds(how.tour && !how.cuts);
        path.clear(s);
        Some(path)
    }

    /// Once round, at one speed: about the target of a view, or — stood somewhere — about oneself.
    pub fn round(of: Stop, seconds: f64, s: &dyn Surface) -> Option<Path> {
        let mut p = Path::new(&[of], Manner { tour: false, cuts: false }, s)?;
        (p.turn, p.seconds) = (seconds.max(1.0), seconds.max(1.0));
        Some(p)
    }

    pub fn stops(&self) -> usize {
        self.knots.len()
    }

    /// When each view is reached and when it is left, seconds.
    pub fn times(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        self.knots.iter().map(|k| [k.from, k.to])
    }

    /// The view the tour is at, or on its way to, at `t`.
    pub fn stop_at(&self, t: f64) -> usize {
        if t >= self.seconds {
            return self.knots.len() - 1;
        }
        self.knots.iter().position(|k| t < k.to || (k.from == k.to && t <= k.to)).unwrap_or(self.knots.len() - 1)
    }

    /// Bring the height of every view towards the ground's as it is known now, by a part `k` of the way. How far
    /// the farthest of them had to go, feet.
    pub fn seat(&mut self, k: f64, s: &dyn Surface) -> f64 {
        let mut most = 0.0f64;
        for q in self.knots.iter_mut().filter(|q| !q.hold) {
            let c = Camera { target: DVec3::ZERO, azimuth: q.p[3], elevation: q.p[4], range: q.p[5].exp(), ..self.like };
            let want = match q.stand {
                Some(up) => {
                    let ahead = c.basis()[2] * c.distance();
                    s.height(q.p[0] - ahead.x, q.p[1] - ahead.y).map(|h| h + up + ahead.z)
                }
                None => s.height(q.p[0], q.p[1]),
            };
            if let Some(z) = want {
                let d = z - q.p[2];
                most = most.max(d.abs());
                q.p[2] = if d.abs() < 0.01 { z } else { q.p[2] + d * k };
            }
        }
        most
    }

    /// The speed at each view: its drift, or the way past it.
    fn speeds(&mut self, drifting: bool) {
        for i in 0..self.knots.len() {
            let k = &self.knots[i];
            let mut v = [0.0; 6];
            if k.to > k.from {
                if drifting {
                    if k.stand.is_some() {
                        // about one's own eye: what is looked at goes round it
                        let r = REACH * k.p[4].cos();
                        (v[0], v[1], v[3]) = (DRIFT * r * k.p[3].cos(), -DRIFT * r * k.p[3].sin(), DRIFT);
                    } else if k.p[4] > 1.3 {
                        v[5] = -NEARER;
                    } else {
                        v[3] = DRIFT;
                    }
                }
            } else if i > 0 && i + 1 < self.knots.len() {
                let (a, b) = (&self.knots[i - 1], &self.knots[i + 1]);
                let (ta, tb) = ((k.from - a.to).max(1e-3), (b.from - k.to).max(1e-3));
                for (n, v) in v.iter_mut().enumerate() {
                    let (da, db) = ((k.p[n] - a.p[n]) / ta, (b.p[n] - k.p[n]) / tb);
                    // (what turns back here stops here; and nothing is passed so fast that the curve overshoots)
                    *v = if da * db <= 0.0 { 0.0 } else { let m = (da * tb + db * ta) / (ta + tb); m.signum() * m.abs().min(2.0 * da.abs()).min(2.0 * db.abs()) };
                }
            }
            self.knots[i].v = v;
        }
    }

    fn bare(&self, t: f64) -> P {
        let t = t.clamp(0.0, self.seconds);
        let i = self.stop_at(t);
        let k = &self.knots[i];
        if self.turn > 0.0 {
            let mut p = k.p;
            let by = TAU * t / self.turn;
            if k.stand.is_some() {
                let r = REACH * p[4].cos();
                let (a, b) = (p[3], p[3] + by);
                p[0] += r * (b.sin() - a.sin());
                p[1] += r * (b.cos() - a.cos());
            }
            p[3] += by;
            return p;
        }
        let half = |k: &Knot| (k.to - k.from) * 0.5;
        if t >= k.from || i == 0 {
            let d = t - k.from - half(k);
            return std::array::from_fn(|n| k.p[n] + k.v[n] * d);
        }
        let a = &self.knots[i - 1];
        let long = k.from - a.to;
        if long <= 0.0 {
            return k.p;
        }
        let s = ((t - a.to) / long).clamp(0.0, 1.0);
        let mut p: P = std::array::from_fn(|n| quintic(a.p[n] + a.v[n] * half(a), a.v[n], k.p[n] - k.v[n] * half(k), k.v[n], long, s));
        let h = hump(s);
        p[5] += self.rise[i - 1][0] * h;
        p[4] = (p[4] + self.rise[i - 1][1] * h).min(FRAC_PI_2);
        p
    }

    fn camera(&self, p: &P) -> Camera {
        Camera { target: DVec3::new(p[0], p[1], p[2]), azimuth: p[3], elevation: p[4], range: p[5].exp(), ..self.like }
    }

    /// How far over the ground the eye is to be at `t`: as far as the views either side are, up to `CLEAR_FT`.
    fn room(&self, t: f64) -> f64 {
        let i = self.stop_at(t);
        let k = &self.knots[i];
        if i == 0 || t >= k.from {
            return k.room;
        }
        let a = &self.knots[i - 1];
        let s = ((t - a.to) / (k.from - a.to).max(1e-6)).clamp(0.0, 1.0);
        a.room + (k.room - a.room) * s
    }

    /// Work out the lift that keeps the whole way clear of the ground.
    fn clear(&mut self, s: &dyn Surface) {
        for i in 0..self.knots.len() {
            let e = self.camera(&self.knots[i].p).eye();
            // (a view kept from other ground may have its own eye in a hill: it is seen from over it)
            let least = if self.knots[i].stand.is_some() || self.knots[i].hold { 0.0 } else { 6.0 };
            self.knots[i].room = s.height(e.x, e.y).map_or(CLEAR_FT, |h| (e.z - h - 0.05).clamp(least, CLEAR_FT));
        }
        self.lift.clear();
        if self.cuts || self.turn > 0.0 && self.knots[0].stand.is_some() {
            return;
        }
        let n = (self.seconds * PER_S).ceil() as usize + 1;
        let need: Vec<f64> = (0..n)
            .map(|k| {
                let t = k as f64 / PER_S;
                let e = self.camera(&self.bare(t)).eye();
                s.height(e.x, e.y).map_or(0.0, |h| (h + self.room(t) - e.z).max(0.0))
            })
            .collect();
        if need.iter().all(|v| *v <= 0.0) {
            return;
        }
        // the highest within reach of each moment, and then their mean over the same reach: never under what is needed, and smooth
        let around = |k: usize| k.saturating_sub(SPREAD)..=(k + SPREAD).min(n - 1);
        let high: Vec<f64> = (0..n).map(|k| around(k).map(|j| need[j]).fold(0.0, f64::max)).collect();
        let w = |d: f64| { let c = (d / (SPREAD as f64 + 1.0) * FRAC_PI_2).cos(); c * c };
        self.lift = (0..n)
            .map(|k| {
                let (mut sum, mut all) = (0.0, 0.0);
                for j in around(k) {
                    let q = w(j as f64 - k as f64);
                    sum += high[j] * q;
                    all += q;
                }
                sum / all
            })
            .collect();
    }

    fn lifted(&self, t: f64) -> f64 {
        if self.lift.is_empty() {
            return 0.0;
        }
        let at = |i: isize| self.lift[i.clamp(0, self.lift.len() as isize - 1) as usize];
        let u = t.clamp(0.0, self.seconds) * PER_S;
        let i = u.floor() as isize;
        let f = u - i as f64;
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        // a place stood on, and where a flight begins, are left as they are: the lift is over before them
        let ramp = self.knots.iter().filter(|k| k.stand.is_some() || k.hold).map(|k| (k.from - t).max(t - k.to).clamp(0.0, 0.7) / 0.7).fold(1.0, f64::min);
        ramp * ramp * (3.0 - 2.0 * ramp) * (b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a))))
    }

    /// The camera at `t` seconds; `like` gives the viewport. The ground it is held over is the ground as it is now.
    pub fn at(&self, t: f64, like: &Camera, s: &dyn Surface) -> Camera {
        let mut c = self.camera(&self.bare(t));
        (c.aspect, c.viewport_h) = (like.aspect, like.viewport_h);
        c.target.z += self.lifted(t);
        let e = c.eye();
        if let Some(h) = s.height(e.x, e.y) {
            // (finer ground than the way was worked out on may stand a little higher)
            c.target.z += (h + self.room(t).min(EYE_FT * 0.75) - e.z).max(0.0);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Hills;
    impl Surface for Hills {
        fn height(&self, x: f64, y: f64) -> Option<f64> {
            Some(1400.0 + 120.0 * (x * 0.004).sin() + 90.0 * (y * 0.003).cos() + 160.0 * (-((x - 3000.0).powi(2) + (y - 2500.0).powi(2)) / 90_000.0).exp())
        }
    }

    const LIKE: Camera = Camera { target: DVec3::ZERO, azimuth: 0.0, elevation: 1.0, range: 1.0, aspect: 1.6, viewport_h: 900.0 };
    fn view(x: f64, y: f64, az: f64, el: f64, range: f64, dwell: f64) -> Stop {
        Stop { cam: Camera { target: DVec3::new(x, y, 0.0), azimuth: az, elevation: el, range, ..LIKE }, stand: None, dwell, hold: false }
    }
    fn stood(x: f64, y: f64, az: f64, el: f64, dwell: f64) -> Stop {
        let mut c = Camera { target: DVec3::ZERO, azimuth: az, elevation: el, range: REACH, ..LIKE };
        c.target = DVec3::new(x, y, 0.0) + c.basis()[2] * c.distance();
        Stop { cam: c, stand: Some(EYE_FT), dwell, hold: false }
    }
    const TOUR: Manner = Manner { tour: true, cuts: false };

    fn stops() -> Vec<Stop> {
        vec![
            view(3000.0, 2500.0, 0.0, FRAC_PI_2, 8000.0, 4.0),
            view(1000.0, 900.0, 0.6, 0.5, 900.0, 5.0),
            view(2200.0, 1800.0, 1.4, 0.35, 700.0, 0.0),
            view(5200.0, 4100.0, 2.9, 0.12, 400.0, 5.0),
            stood(4300.0, 3300.0, -2.9, 0.02, 4.0),
            stood(1200.0, 3300.0, 1.0, -0.2, 4.0),
            view(1500.0, 3600.0, -1.0, 0.7, 2500.0, 3.0),
        ]
    }

    #[test]
    fn it_passes_every_view_in_the_middle_of_its_dwell() {
        let all = stops();
        let p = Path::new(&all, TOUR, &Hills).unwrap();
        assert_eq!(p.stops(), all.len());
        for (i, ([a, b], q)) in p.times().zip(&all).enumerate() {
            let c = p.at((a + b) * 0.5, &LIKE, &Hills);
            assert_eq!(p.stop_at((a + b) * 0.5), i);
            assert!((c.target - q.cam.target).truncate().length() < 1e-6, "view {i}: looks at {}", c.target);
            assert!(wrap(c.azimuth - q.cam.azimuth).abs() < 1e-9 && (c.elevation - q.cam.elevation).abs() < 1e-9 && (c.range / q.cam.range - 1.0).abs() < 1e-9, "view {i}");
            if let Some(up) = q.stand {
                let e = c.eye();
                assert!((e.z - Hills.height(e.x, e.y).unwrap() - up).abs() < 0.6, "stood at {} ft", e.z - Hills.height(e.x, e.y).unwrap());
            } else {
                // on the ground, but for what lifts the way over a hill beside it
                let dz = c.target.z - Hills.height(c.target.x, c.target.y).unwrap();
                assert!((-1e-6..q.cam.range * 0.02 + 1.0).contains(&dz), "view {i} is lifted {dz} ft");
            }
        }
        // the last moment is the last view's, and beyond it nothing more
        assert_eq!(p.at(p.seconds, &LIKE, &Hills), p.at(p.seconds + 50.0, &LIKE, &Hills));
    }

    #[test]
    fn the_eye_is_never_under_the_ground() {
        for (how, stops) in [(TOUR, stops()), (Manner { tour: false, cuts: false }, vec![view(3000.0, 2500.0, 0.0, FRAC_PI_2, 8000.0, 0.0), stood(2700.0, 2100.0, 0.5, 0.05, 0.0)]), (TOUR, vec![view(1000.0, 2500.0, 1.57, 0.06, 300.0, 3.0), view(4500.0, 2500.0, 1.57, 0.06, 300.0, 3.0)])] {
            let p = Path::new(&stops, how, &Hills).unwrap();
            let mut least = f64::MAX;
            let mut t = 0.0;
            while t <= p.seconds {
                let e = p.at(t, &LIKE, &Hills).eye();
                least = least.min(e.z - Hills.height(e.x, e.y).unwrap());
                t += 1.0 / 60.0;
            }
            assert!(least > 3.5, "the eye came within {least} ft of the ground");
        }
    }

    #[test]
    fn the_speed_is_continuous_and_so_is_its_change() {
        let p = Path::new(&stops(), TOUR, &Hills).unwrap();
        // what an eye sees move: the look, and the place looked at and the distance as shares of the distance
        let f = 1.0 / 60.0;
        let seen = |t: f64| {
            let c = p.at(t, &LIKE, &Hills);
            (c.target, [c.azimuth, c.elevation, c.range.ln()], c.range)
        };
        let speed = |t: f64| {
            let (a, b) = (seen(t), seen(t + f));
            let look = (0..3).map(|n| (b.1[n] - a.1[n]).abs()).sum::<f64>();
            (look + (b.0 - a.0).length() / a.2) / f
        };
        let (mut t, mut was, mut most, mut jump) = (0.0, speed(0.0), 0.0f64, 0.0f64);
        while t < p.seconds - 2.0 * f {
            t += f;
            let now = speed(t);
            most = most.max(now);
            jump = jump.max((now - was).abs());
            was = now;
        }
        assert!(most < 2.2, "at its quickest {most} a second");
        assert!(jump < most * 0.06, "the speed jumped by {jump} between two frames (at most {most})");
        // and it is never at a stand: a dwell drifts
        for [a, b] in p.times().filter(|[a, b]| b > a) {
            assert!(speed((a + b) * 0.5) > 0.005);
        }
    }

    #[test]
    fn a_far_view_is_reached_by_rising_and_a_turn_goes_the_short_way() {
        let p = Path::new(&[view(0.0, 0.0, 3.0, 0.5, 400.0, 2.0), view(9000.0, 0.0, -3.0, 0.5, 400.0, 2.0)], TOUR, &Hills).unwrap();
        let [_, b] = p.times().next().unwrap();
        let [c, _] = p.times().nth(1).unwrap();
        let mid = p.at((b + c) * 0.5, &LIKE, &Hills);
        assert!(mid.range > 3000.0, "{}", mid.range);
        let mut turned = 0.0;
        let mut was = p.at(b, &LIKE, &Hills).azimuth;
        for k in 1..=200 {
            let a = p.at(b + (c - b) * k as f64 / 200.0, &LIKE, &Hills).azimuth;
            turned += (a - was).abs();
            was = a;
        }
        assert!(turned < 0.5, "{turned}");
    }

    #[test]
    fn without_movement_it_is_each_view_and_then_the_next() {
        let all = stops();
        let p = Path::new(&all, Manner { tour: true, cuts: true }, &Hills).unwrap();
        assert!((p.seconds - all.iter().map(|s| s.dwell).sum::<f64>()).abs() < 1e-9);
        let mut seen: Vec<Camera> = Vec::new();
        for k in 0..=(p.seconds * 60.0) as usize {
            let c = p.at(k as f64 / 60.0, &LIKE, &Hills);
            if seen.last() != Some(&c) {
                seen.push(c);
            }
        }
        assert!(seen.len() <= all.len(), "{} pictures of {} views", seen.len(), all.len());
    }

    #[test]
    fn once_round_ends_where_it_began_at_one_speed() {
        for q in [view(3000.0, 2500.0, 0.4, 0.5, 900.0, 0.0), stood(3000.0, 2500.0, 0.4, 0.05, 0.0)] {
            let p = Path::round(q, 20.0, &Hills).unwrap();
            let (a, b) = (p.at(0.0, &LIKE, &Hills), p.at(20.0, &LIKE, &Hills));
            assert!((a.eye() - b.eye()).length() < 1e-3 && (b.azimuth - a.azimuth - TAU).abs() < 1e-9);
            let quarter = p.at(5.0, &LIKE, &Hills);
            assert!((quarter.azimuth - a.azimuth - TAU / 4.0).abs() < 1e-9);
            if q.stand.is_some() {
                assert!((quarter.eye() - a.eye()).length() < 1e-3, "stood, it turns about itself");
            } else {
                assert!((quarter.target - a.target).length() < 1e-6, "else about what it looks at");
            }
        }
    }
}
