//! The camera rig: what the hand does to the camera.
//!
//! ONE RULE carries every gesture: **the ground point under the pointer stays
//! under the pointer.** A drag pans so the grabbed point follows the cursor; a
//! wheel step zooms about the point the cursor is on; an orbit turns and tilts
//! about the point it was started on. All three change the camera and then
//! call `hold`, which slides the target until the anchor is back under its
//! pixel. Because the lens follows the tilt (`camera.rs`), the same gestures
//! are a map's in a plan view and a model's in a tilted one, with no modes.
//!
//! Movement carries on after the hand lets go and dies away (pan and orbit
//! inertia, eased zoom, flights), and it always SETTLES: `update` says whether
//! anything is still moving, and an idle view asks for no frame.
//!
//! Two other things may have the camera in the orbit's place, and the hand is
//! theirs while they do: a WALKER, standing on the ground (`walk.rs`), and a
//! PATH the camera is on (`tour.rs`) — a tour being played, or the way down to
//! where one stands and back up to where one was. There is one `cam` whoever
//! has it, so everything that asks what the view shows asks as it always did.
//!
//! The rig is plain arithmetic over a `Surface` (the ground's height at a
//! point), so everything here is tested natively.

use crate::camera::Camera;
use crate::tour::{Manner, Path, Stop};
use crate::walk::{Bar, Walker, EYE_FT};
use glam::{DVec2, DVec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// What the rig stands on.
pub trait Surface {
    /// Ground elevation at a point, or `None` where there is no ground.
    fn height(&self, x: f64, y: f64) -> Option<f64>;

    /// Whether the ground there is the survey's own; `false` where it is the
    /// public terrain of the country around it.
    fn surveyed(&self, _x: f64, _y: f64) -> bool {
        true
    }

    /// What would stop a foot being put there, if anything would.
    fn bar(&self, x: f64, y: f64) -> Option<Bar> {
        (!self.surveyed(x, y)).then_some(Bar::Edge)
    }

    /// The lowest and highest ground in a box, if the surface can say without
    /// being sampled point by point (`None`: sample it).
    fn range(&self, _x0: f64, _y0: f64, _x1: f64, _y1: f64) -> Option<(f64, f64)> {
        None
    }

    /// Where a ray first meets the ground FROM ABOVE. A ray that comes in over
    /// ground that is not there and passes under the edge of ground that is has
    /// met a wall the survey does not have: that is no hit.
    fn raycast(&self, o: DVec3, d: DVec3) -> Option<DVec3> {
        let (mut t, mut clear) = (0.0f64, 0.0f64);
        let mut over_ground = false;
        for _ in 0..700 {
            let p = o + d * t;
            match self.height(p.x, p.y) {
                Some(h) if p.z <= h => {
                    if !over_ground {
                        return None; // under the ground from the start, or in through its side
                    }
                    let (mut a, mut b) = (clear, t);
                    for _ in 0..28 {
                        let m = 0.5 * (a + b);
                        let q = o + d * m;
                        match self.height(q.x, q.y) {
                            Some(h) if q.z <= h => b = m,
                            _ => a = m,
                        }
                    }
                    return Some(o + d * b);
                }
                Some(h) => {
                    over_ground = true;
                    clear = t;
                    t += ((p.z - h) * 0.4).max(0.5).max(t * 0.002);
                }
                None => {
                    over_ground = false;
                    clear = t;
                    t += (t * 0.02).max(32.0);
                }
            }
            if t > 3.0e7 {
                break;
            }
        }
        None
    }
}

pub const MIN_ELEVATION: f64 = 0.05;
pub const MIN_RANGE: f64 = 20.0;
pub const MAX_RANGE: f64 = 400_000.0;
/// Radians of turn or tilt per pixel of an orbit drag.
const ORBIT_PER_PX: f64 = 0.0045;
/// Seconds for the eased zoom to cover 63 % of what is left.
const ZOOM_TAU: f64 = 0.085;
const PAN_TAU: f64 = 0.26;
const SPIN_TAU: f64 = 0.20;
/// Seconds for the target to settle onto the ground under it.
const SEAT_TAU: f64 = 0.16;
/// The eye is never closer to the ground than this, feet.
const CLEARANCE: f64 = 6.0;

#[derive(Clone, Copy, Debug)]
struct Anchor {
    world: DVec3,
    px: DVec2,
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    from: Camera,
    to: Camera,
    t: f64,
    dur: f64,
    /// Extra range at the middle of a long flight.
    hop: f64,
}

/// How much of the view's width a panel spans before it is a sheet across it.
pub const SHEET_SPAN: f64 = 0.7;

/// The band of the view that is not under a sheet: `[top, bottom]`, pixels
/// from the top. A sheet is a panel across the view (`SHEET_SPAN` of its
/// width or more; `blocked` holds `[x0, y0, x1, y1]`): one whose middle is in
/// the lower half takes the view from its top down, one in the upper half the
/// view down to its bottom. Panels at the sides leave the middle of the view
/// in sight and do not count. Where under a quarter of the height is left the
/// whole view stands: it is covered, and nothing is gained by framing into a
/// sliver.
pub fn free_band(size: DVec2, blocked: &[[f32; 4]]) -> [f64; 2] {
    let (mut top, mut bottom) = (0.0f64, size.y);
    for b in blocked {
        let (x0, y0, x1, y1) = (b[0] as f64, b[1] as f64, b[2] as f64, b[3] as f64);
        if x1.min(size.x) - x0.max(0.0) < size.x * SHEET_SPAN {
            continue;
        }
        if (y0 + y1) * 0.5 >= size.y * 0.5 {
            bottom = bottom.min(y0.max(0.0));
        } else {
            top = top.max(y1.min(size.y));
        }
    }
    if bottom - top < size.y * 0.25 { [0.0, size.y] } else { [top, bottom] }
}

/// The same across: `[left, right]` of the view that is not under a panel the
/// height of it standing at one side (the page's own panel of layers, `SIDE_SPAN`
/// of the height or more, from one edge). Where under a third of the width is
/// left the whole view stands.
pub fn free_span(size: DVec2, blocked: &[[f32; 4]]) -> [f64; 2] {
    let (mut left, mut right) = (0.0f64, size.x);
    for b in blocked {
        let (x0, y0, x1, y1) = (b[0] as f64, b[1] as f64, b[2] as f64, b[3] as f64);
        if y1.min(size.y) - y0.max(0.0) < size.y * SIDE_SPAN || x1.min(size.x) - x0.max(0.0) >= size.x * SHEET_SPAN {
            continue;
        }
        if x0 <= 1.0 {
            left = left.max(x1);
        } else if x1 >= size.x - 1.0 {
            right = right.min(x0);
        }
    }
    if right - left < size.x / 3.0 { [0.0, size.x] } else { [left, right] }
}
/// How much of the view's height a panel at its side spans before it takes that side.
pub const SIDE_SPAN: f64 = 0.7;

/// Where the camera looks so that the point of ground `at` is seen `down`
/// pixels below the middle of the view (above it for a negative number), at
/// `ft_per_px` feet a pixel there, looking along `azimuth` from `elevation`
/// above the horizon. Up the screen is along the bearing; a tilted view sees
/// the ground foreshortened that way, by the sine of the elevation.
pub fn look_for(at: DVec2, down: f64, ft_per_px: f64, azimuth: f64, elevation: f64) -> DVec2 {
    let along = DVec2::new(azimuth.sin(), azimuth.cos());
    at + along * (down * ft_per_px / elevation.sin().max(0.2))
}

/// A destination: any part left `None` stays as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub target: Option<DVec3>,
    pub azimuth: Option<f64>,
    pub elevation: Option<f64>,
    pub range: Option<f64>,
}

/// A tour in hand.
struct Playing {
    path: Path,
    t: f64,
    running: bool,
    /// The hand has taken the view away from it: it goes on from where it was when it is played.
    away: bool,
    /// Shown picture by picture, for a film: its views settle by the film's time, and it asks for no frame of its own.
    film: bool,
}

/// A way being flown, and what has the camera at the end of it.
struct Passage {
    path: Path,
    t: f64,
    then: Then,
}
enum Then {
    Orbit(Camera),
    Walk(Walker),
    Tour,
}

pub struct Rig {
    pub cam: Camera,
    /// The viewport in the pixels the pointer is reported in.
    size: DVec2,
    /// The target may not leave this box (x0, y0, x1, y1).
    pub bounds: [f64; 4],
    grab: Option<Anchor>,
    orbit: Option<Anchor>,
    orbit_last: DVec2,
    pinch: Option<(Anchor, f64, f64)>,
    zoom_left: f64,
    zoom_anchor: Option<Anchor>,
    pan_vel: DVec2,
    spin: DVec2,
    spin_anchor: Option<Anchor>,
    flight: Option<Flight>,
    /// Recent (time, value) pairs, to measure the speed the hand let go at.
    trail: Vec<(f64, DVec2)>,
    seated: bool,
    walker: Option<Walker>,
    /// Where the view was when one stood down from it.
    back: Option<Camera>,
    passage: Option<Passage>,
    /// A flight asked for from eye level: begun at the next frame, which knows the ground.
    asked: Option<(Camera, Option<f64>)>,
    tour: Option<Playing>,
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

impl Rig {
    pub fn new(cam: Camera, size: DVec2) -> Rig {
        Rig {
            cam,
            size,
            bounds: [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY],
            grab: None,
            orbit: None,
            orbit_last: DVec2::ZERO,
            pinch: None,
            zoom_left: 0.0,
            zoom_anchor: None,
            pan_vel: DVec2::ZERO,
            spin: DVec2::ZERO,
            spin_anchor: None,
            flight: None,
            trail: Vec::new(),
            seated: false,
            walker: None,
            back: None,
            passage: None,
            asked: None,
            tour: None,
        }
    }

    /// The viewport changed: `size` in pointer pixels, `scale` drawing-buffer pixels per pointer pixel.
    pub fn resize(&mut self, size: DVec2, scale: f64) {
        self.size = size;
        self.cam.aspect = size.x / size.y.max(1.0);
        self.cam.viewport_h = size.y * scale;
    }

    pub fn size(&self) -> DVec2 {
        self.size
    }

    /// The ground point under a pixel: the terrain where the ray meets it,
    /// else the level plane through the target, else nothing (the sky).
    pub fn pick(&self, px: DVec2, s: &dyn Surface) -> Option<DVec3> {
        let (o, d) = self.cam.ray(px, self.size);
        s.raycast(o, d).or_else(|| {
            let t = (self.cam.target.z - o.z) / d.z;
            (d.z < -1e-6 && t > 0.0).then(|| o + d * t)
        })
    }

    fn anchor(&self, px: DVec2, s: &dyn Surface) -> Anchor {
        match self.pick(px, s) {
            Some(world) => Anchor { world, px },
            None => Anchor { world: self.cam.target, px: self.size * 0.5 },
        }
    }

    /// Slide the target, level, until the anchor is under its pixel again.
    fn hold(&mut self, a: Anchor) -> bool {
        let (o, d) = self.cam.ray(a.px, self.size);
        if d.z > -1e-4 {
            return false; // that pixel is on the sky now
        }
        let t = (a.world.z - o.z) / d.z;
        if t <= 0.0 {
            return false;
        }
        let mut delta = (a.world - (o + d * t)).truncate();
        let most = self.cam.range * 6.0;
        if delta.length() > most {
            delta = delta.normalize() * most; // a pixel at the horizon is a long way off
        }
        self.cam.target.x += delta.x;
        self.cam.target.y += delta.y;
        true
    }

    fn stop(&mut self) {
        self.flight = None;
        self.pan_vel = DVec2::ZERO;
        self.spin = DVec2::ZERO;
        self.spin_anchor = None;
        self.trail.clear();
    }

    // ---- pan ------------------------------------------------------------

    pub fn grab(&mut self, px: DVec2, t: f64, s: &dyn Surface) {
        if self.taken(px, t, s) {
            return;
        }
        self.stop();
        self.zoom_left = 0.0;
        self.orbit = None;
        self.grab = self.pick(px, s).map(|world| Anchor { world, px });
        self.trail.push((t, self.cam.target.truncate()));
    }

    pub fn drag(&mut self, px: DVec2, t: f64) {
        if let Some(w) = self.walker.as_mut() {
            w.drag(px, t, self.size);
            return;
        }
        if let Some(mut a) = self.grab {
            a.px = px;
            self.grab = Some(a);
            self.hold(a);
            self.note(t, self.cam.target.truncate());
        }
    }

    pub fn release(&mut self, t: f64) {
        if let Some(w) = self.walker.as_mut() {
            w.release(t);
        }
        if self.grab.take().is_some() {
            self.pan_vel = self.let_go(t);
        }
        if self.orbit.take().is_some() {
            self.spin = self.let_go(t);
        }
        self.pinch = None;
        self.trail.clear();
    }

    fn note(&mut self, t: f64, v: DVec2) {
        self.trail.push((t, v));
        let keep = self.trail.iter().position(|s| t - s.0 <= 0.12).unwrap_or(self.trail.len() - 1);
        self.trail.drain(..keep);
    }

    /// The speed over the last tenth of a second — nothing if the hand had stopped.
    fn let_go(&self, t: f64) -> DVec2 {
        let (Some(first), Some(last)) = (self.trail.first(), self.trail.last()) else { return DVec2::ZERO };
        if t - last.0 > 0.09 || last.0 - first.0 < 0.012 {
            return DVec2::ZERO;
        }
        (last.1 - first.1) / (last.0 - first.0)
    }

    // ---- orbit ----------------------------------------------------------

    pub fn orbit_begin(&mut self, px: DVec2, t: f64, s: &dyn Surface) {
        if self.taken(px, t, s) {
            return;
        }
        self.stop();
        self.zoom_left = 0.0;
        self.grab = None;
        self.orbit = Some(self.anchor(px, s));
        self.orbit_last = px;
        self.trail.push((t, DVec2::new(self.cam.azimuth, self.cam.elevation)));
    }

    /// The scene follows the hand: right turns it clockwise seen from above,
    /// down tips it towards a plan view.
    pub fn orbit_drag(&mut self, px: DVec2, t: f64) {
        if self.walker.is_some() {
            self.drag(px, t);
            return;
        }
        let Some(a) = self.orbit else { return };
        let d = (px - self.orbit_last) * ORBIT_PER_PX;
        self.orbit_last = px;
        self.turn(d.x, d.y, a);
        self.note(t, DVec2::new(self.cam.azimuth, self.cam.elevation));
    }

    fn turn(&mut self, d_az: f64, d_el: f64, about: Anchor) {
        self.cam.azimuth += d_az; // left unwrapped while turning, so a speed can be measured across north
        self.cam.elevation = (self.cam.elevation + d_el).clamp(MIN_ELEVATION, FRAC_PI_2);
        self.hold(about);
    }

    // ---- zoom -----------------------------------------------------------

    /// Zoom about a pixel by `exp(amount)` in range: negative comes closer. Eased.
    pub fn zoom(&mut self, px: DVec2, amount: f64, s: &dyn Surface) {
        // on foot there is nothing to come closer to: the wheel is how fast one goes
        if let Some(w) = self.walker.as_mut() {
            w.quicken(-amount * 0.6);
            return;
        }
        if self.passage.is_some() {
            return;
        }
        self.leave_tour(s);
        self.flight = None;
        let fresh = match self.zoom_anchor {
            Some(a) => (a.px - px).length() > 3.0,
            None => true,
        };
        if fresh {
            self.zoom_anchor = Some(self.anchor(px, s));
        }
        let room_in = (MIN_RANGE / self.cam.range).ln();
        let room_out = (MAX_RANGE / self.cam.range).ln();
        self.zoom_left = (self.zoom_left + amount).clamp(room_in, room_out);
    }

    // ---- two fingers ----------------------------------------------------

    /// Two fingers down: their midpoint, how far apart they are and the angle of the line between them.
    pub fn pinch_begin(&mut self, mid: DVec2, spread: f64, angle: f64, s: &dyn Surface) {
        if self.passage.is_some() || self.walker.is_some() {
            return;
        }
        self.leave_tour(s);
        if self.walker.is_some() {
            return;
        }
        self.stop();
        self.zoom_left = 0.0;
        self.grab = None;
        self.orbit = None;
        self.pinch = Some((self.anchor(mid, s), spread.max(1.0), angle));
    }

    pub fn pinch_move(&mut self, mid: DVec2, spread: f64, angle: f64) {
        let Some((mut a, s0, a0)) = self.pinch else { return };
        let spread = spread.max(1.0);
        self.cam.range = (self.cam.range * s0 / spread).clamp(MIN_RANGE, MAX_RANGE);
        self.cam.azimuth += wrap(angle - a0);
        a.px = mid;
        self.pinch = Some((a, spread, angle));
        self.hold(a);
    }

    // ---- flights --------------------------------------------------------

    pub fn fly_to(&mut self, p: Pose, seconds: Option<f64>) {
        self.stop();
        self.grab = None;
        self.orbit = None;
        self.zoom_left = 0.0;
        let from = self.cam;
        let mut to = self.cam;
        // from eye level the view that is flown to is one of the ground: over where one stands, if it does not say
        let low = self.passage.is_some() || self.asked.is_some() || self.walker.is_some() || self.tour.as_ref().is_some_and(|t| !t.away);
        if low {
            if let Some(w) = self.walker.as_mut() {
                if p.elevation.is_none() && p.range.is_none() {
                    // a bearing alone turns the look; a place alone is a nudge of a view that is not this one
                    if let (Some(a), None) = (p.azimuth, p.target) {
                        w.face(a);
                    }
                    return;
                }
                to.target = w.at.extend(w.feet);
            }
            if self.on_foot() || self.cam.elevation < MIN_ELEVATION {
                to.elevation = to.elevation.max(0.5);
                to.range = self.back.map_or(600.0, |b| b.range.min(1500.0)).max(200.0);
            }
            if let Some(t) = self.tour.as_mut() {
                (t.running, t.away) = (false, true);
            }
        }
        if let Some(t) = p.target {
            to.target = t;
        }
        if let Some(a) = p.azimuth {
            to.azimuth = from.azimuth + wrap(a - from.azimuth);
        }
        if let Some(e) = p.elevation {
            to.elevation = e.clamp(MIN_ELEVATION, FRAC_PI_2);
        }
        if let Some(r) = p.range {
            to.range = r.clamp(MIN_RANGE, MAX_RANGE);
        }
        let far = (to.target - from.target).truncate().length();
        let wide = from.range.max(to.range);
        let hop = (far * 0.55 - wide).max(0.0);
        let dur = seconds.unwrap_or_else(|| {
            let travel = (1.0 + far / wide).ln() + (to.range / from.range).ln().abs() * 0.5;
            let swing = wrap(to.azimuth - from.azimuth).abs() * 0.25 + (to.elevation - from.elevation).abs() * 0.5;
            (0.3 + 0.28 * travel + swing).clamp(0.3, 1.8)
        });
        if low && dur > 0.0 {
            (self.walker, self.passage) = (None, None);
            self.asked = Some((to, seconds));
            return;
        }
        if dur <= 0.0 {
            if low {
                (self.walker, self.passage) = (None, None);
            }
            // put there and not flown: its ground is found at once. Settling onto it from the height of the place that was
            // left, the eye would be under this one's hills for a moment, and be tipped up over them for good
            self.seated = false;
            self.cam = to;
            self.cam.azimuth = wrap(self.cam.azimuth);
            return;
        }
        self.flight = Some(Flight { from, to, t: 0.0, dur, hop });
    }

    /// Straight down with north up, or back to a tilted view.
    pub fn set_plan(&mut self, plan: bool) {
        let p = if plan { Pose { azimuth: Some(0.0), elevation: Some(FRAC_PI_2), ..Default::default() } } else { Pose { elevation: Some(0.66), ..Default::default() } };
        self.fly_to(p, None);
    }

    pub fn is_plan(&self) -> bool {
        self.cam.elevation > FRAC_PI_2 - 1e-3
    }

    // ---- on foot, and on a tour -------------------------------------------

    /// The hand comes down on a view the orbit does not have: true if it is somebody else's.
    fn taken(&mut self, px: DVec2, t: f64, s: &dyn Surface) -> bool {
        if self.passage.is_some() {
            return true;
        }
        self.leave_tour(s);
        if let Some(w) = self.walker.as_mut() {
            w.grab(px, t);
            return true;
        }
        false
    }

    /// The view is taken from a tour, where the tour has got to: it is stood on if it was at eye level.
    fn leave_tour(&mut self, s: &dyn Surface) {
        let Some(p) = self.tour.as_mut().filter(|p| !p.away) else { return };
        (p.running, p.away) = (false, true);
        let e = self.cam.eye();
        let up = s.height(e.x, e.y).map_or(f64::INFINITY, |h| e.z - h);
        if self.cam.elevation < MIN_ELEVATION || up < CLEARANCE + 6.0 {
            if let Some(mut w) = Walker::new(e.truncate(), self.cam.azimuth, -self.cam.elevation, s) {
                w.lift = (up - EYE_FT).max(0.0);
                if w.lift < 1.0 {
                    w.lift = 0.0;
                }
                self.walker = Some(w);
            }
        }
        self.cam.elevation = if self.walker.is_some() { self.cam.elevation } else { self.cam.elevation.max(MIN_ELEVATION) };
        self.stop();
    }

    /// Fly from where the camera is to a view; `seconds` as `fly_to` has them.
    fn pass(&mut self, to: Stop, then: Then, seconds: Option<f64>, s: &dyn Surface) {
        self.stop();
        (self.grab, self.orbit, self.pinch, self.zoom_left) = (None, None, None, 0.0);
        // (the start is this very camera, wherever it is)
        let from = Stop { cam: self.cam, stand: None, dwell: 0.0, hold: true };
        match Path::new(&[from, to], Manner { tour: false, cuts: seconds == Some(0.0) }, s) {
            Some(path) => self.passage = Some(Passage { path, t: 0.0, then }),
            None => self.passage = None,
        }
        self.seated = true;
    }

    /// Stand at a place and look along a bearing, `pitch` up from level. False where there is no ground.
    pub fn stand(&mut self, at: DVec2, yaw: f64, pitch: f64, seconds: Option<f64>, s: &dyn Surface) -> bool {
        let Some(mut w) = Walker::new(at, yaw, pitch, s) else { return false };
        if let Some(t) = self.tour.as_mut() {
            (t.running, t.away) = (false, true);
        }
        match self.walker.take() {
            Some(was) => w.pace = was.pace,
            None if self.passage.is_none() => self.back = Some(if self.cam.elevation < 0.2 { Camera { elevation: 0.4, ..self.cam } } else { self.cam }),
            None => {}
        }
        let to = Stop { cam: w.camera(&self.cam), stand: Some(EYE_FT), dwell: 0.0, hold: false };
        self.pass(to, Then::Walk(w), seconds, s);
        true
    }

    /// Stop walking: back to where the view was before.
    pub fn rise(&mut self, seconds: Option<f64>, s: &dyn Surface) -> bool {
        if self.walker.is_none() && !matches!(self.passage, Some(Passage { then: Then::Walk(_), .. })) {
            return false;
        }
        let like = self.cam;
        let to = self.back.take().map_or_else(|| Camera { target: self.cam.eye(), elevation: 0.6, range: 600.0, ..like }, |b| Camera { aspect: like.aspect, viewport_h: like.viewport_h, ..b });
        self.walker = None;
        self.pass(Stop { cam: to, stand: None, dwell: 0.0, hold: false }, Then::Orbit(to), seconds, s);
        true
    }

    pub fn walker(&self) -> Option<&Walker> {
        self.walker.as_ref()
    }
    pub fn walker_mut(&mut self) -> Option<&mut Walker> {
        self.walker.as_mut()
    }
    /// On foot, or on the way down to it.
    pub fn on_foot(&self) -> bool {
        self.walker.is_some() || matches!(self.passage, Some(Passage { then: Then::Walk(_), .. }))
    }
    /// Whether something other than the hand has the camera now: a tour that is playing, or a way being flown.
    pub fn is_carried(&self) -> bool {
        self.passage.is_some() || self.tour.as_ref().is_some_and(|t| !t.away)
    }

    /// Take up a tour: it is at its beginning, and not yet running. The view is where it was until it is shown.
    pub fn tour_begin(&mut self, path: Path) {
        self.tour = Some(Playing { path, t: 0.0, running: false, away: true, film: false });
    }
    pub fn tour_end(&mut self, s: &dyn Surface) {
        self.leave_tour(s);
        self.tour = None;
        if let Some(Passage { then: Then::Tour, .. }) = self.passage {
            self.passage = None;
        }
    }
    /// Run it on from where it is, or hold it there.
    pub fn tour_run(&mut self, on: bool, cut: bool, s: &dyn Surface) {
        let Some(p) = self.tour.as_mut() else { return };
        (p.running, p.film) = (on, false);
        if on && p.t >= p.path.seconds {
            p.t = 0.0;
            p.away = true;
        }
        if on && p.away {
            // the hand had it: the view goes back to the tour first
            let t = p.t;
            self.tour_go(t, true, cut, s);
        }
    }
    /// Fly to the tour as it is at `t`, and run on from there or stay.
    pub fn tour_go(&mut self, t: f64, on: bool, cut: bool, s: &dyn Surface) {
        if let Some(p) = self.tour.as_mut() {
            (p.t, p.running, p.away, p.film) = (t.clamp(0.0, p.path.seconds), on, false, false);
            let to = p.path.at(p.t, &self.cam, s);
            if self.walker.is_none() {
                self.back = None;
            }
            self.walker = None;
            self.pass(Stop { cam: to, stand: None, dwell: 0.0, hold: true }, Then::Tour, cut.then_some(0.0), s);
        }
    }
    /// Show the tour as it is at `t`, at once; as the next picture of a film, or for the eye.
    pub fn tour_seek(&mut self, t: f64, film: bool, s: &dyn Surface) {
        let Some(p) = self.tour.as_mut() else { return };
        let t = t.clamp(0.0, p.path.seconds);
        if film {
            // (its first picture stands on the ground as it is; from there on what comes in is settled onto by degrees)
            let k = if p.film && t > 0.0 { 1.0 - (-(t - p.t).max(0.0) / 0.6).exp() } else { 1.0 };
            p.path.seat(k, s);
        }
        (p.t, p.film) = (t, film);
        p.away = false;
        self.cam = p.path.at(p.t, &self.cam, s);
        self.walker = None;
        self.passage = None;
        self.stop();
        (self.grab, self.orbit, self.pinch, self.zoom_left) = (None, None, None, 0.0);
    }
    /// `(seconds in, seconds in all, running, the view it is at or on its way to, taken away by the hand)`.
    pub fn tour(&self) -> Option<(f64, &Path, bool, bool)> {
        self.tour.as_ref().map(|p| (p.t, &p.path, p.running, p.away))
    }

    /// The frame, while the orbit does not have the camera: whether anything moves. `None` when the orbit has it.
    fn carried(&mut self, dt: f64, s: &dyn Surface) -> Option<bool> {
        if let Some((to, seconds)) = self.asked.take() {
            self.pass(Stop { cam: to, stand: None, dwell: 0.0, hold: false }, Then::Orbit(to), seconds, s);
        }
        if let Some(mut p) = self.passage.take() {
            p.t += dt;
            p.path.seat(1.0 - (-dt / 0.3).exp(), s);
            self.cam = p.path.at(p.t, &self.cam, s);
            if p.t < p.path.seconds {
                self.passage = Some(p);
                return Some(true);
            }
            match p.then {
                Then::Walk(mut w) => {
                    // (the ground under it is finer than when it was sent)
                    w.feet = self.cam.eye().z - EYE_FT;
                    self.walker = Some(w);
                }
                Then::Orbit(to) => {
                    let z = self.cam.target.z;
                    self.cam = Camera { aspect: self.cam.aspect, viewport_h: self.cam.viewport_h, ..to };
                    self.cam.target.z = z;
                    self.cam.azimuth = wrap(self.cam.azimuth);
                }
                Then::Tour => {}
            }
            return Some(true);
        }
        if let Some(p) = self.tour.as_mut().filter(|p| !p.away) {
            // (its last frame is one of a movement: whoever shows how far it has got hears that it has ended)
            let (was, ran) = (self.cam, p.running);
            // (finer ground comes in as a view is neared: the views settle onto it whether the tour runs or not)
            let off = if p.film { 0.0 } else { p.path.seat(if p.running { 1.0 - (-dt / 0.6).exp() } else { 0.3 }, s) };
            if p.running {
                p.t += dt;
                if p.t >= p.path.seconds {
                    p.t = p.path.seconds;
                    p.running = false;
                }
            }
            self.cam = p.path.at(p.t, &was, s);
            return Some(ran || self.cam != was || off > 0.01);
        }
        let w = self.walker.as_mut()?;
        let was = self.cam;
        let busy = w.update(dt, s);
        self.cam = w.camera(&was);
        Some(busy || self.cam != was)
    }

    // ---- time -----------------------------------------------------------

    /// Advance by `dt` seconds. True while anything is still moving.
    pub fn update(&mut self, dt: f64, s: &dyn Surface) -> bool {
        // (a way that is laid out already is kept to by the clock, however few frames a machine makes of it)
        if let Some(moving) = self.carried(dt.clamp(0.0, 0.5), s) {
            return moving;
        }
        let dt = dt.clamp(0.0, 0.1);
        let before = self.cam;
        let mut busy = self.grab.is_some() || self.orbit.is_some() || self.pinch.is_some();

        if let Some(mut f) = self.flight {
            f.t = (f.t + dt).min(f.dur);
            let u = f.t / f.dur;
            let k = u * u * u * (u * (u * 6.0 - 15.0) + 10.0);
            // level only: the height of the target is the ground's, below
            let xy = f.from.target.truncate().lerp(f.to.target.truncate(), k);
            self.cam.target.x = xy.x;
            self.cam.target.y = xy.y;
            self.cam.azimuth = f.from.azimuth + (f.to.azimuth - f.from.azimuth) * k;
            self.cam.elevation = f.from.elevation + (f.to.elevation - f.from.elevation) * k;
            self.cam.range = (f.from.range.ln() + (f.to.range.ln() - f.from.range.ln()) * k).exp() + f.hop * (PI * k).sin();
            self.flight = (f.t < f.dur).then_some(f);
            busy = true;
        } else {
            if self.zoom_left.abs() > 2e-4 {
                let step = self.zoom_left * (1.0 - (-dt / ZOOM_TAU).exp());
                self.zoom_left -= step;
                self.cam.range = (self.cam.range * step.exp()).clamp(MIN_RANGE, MAX_RANGE);
                if let Some(a) = self.zoom_anchor {
                    self.hold(a);
                }
                busy = true;
            } else {
                self.zoom_left = 0.0;
                self.zoom_anchor = None;
            }
            if self.grab.is_none() {
                // slower than eight pixels a second is stopped
                if self.pan_vel.length() > self.cam.ft_per_px() * self.cam.viewport_h / self.size.y * 8.0 {
                    self.cam.target.x += self.pan_vel.x * dt;
                    self.cam.target.y += self.pan_vel.y * dt;
                    self.pan_vel *= (-dt / PAN_TAU).exp();
                    busy = true;
                } else {
                    self.pan_vel = DVec2::ZERO;
                }
            }
            if self.orbit.is_none() {
                if self.spin.length() > 0.03 {
                    let about = *self.spin_anchor.get_or_insert(Anchor { world: self.cam.target, px: self.size * 0.5 });
                    self.turn(self.spin.x * dt, self.spin.y * dt, about);
                    self.spin *= (-dt / SPIN_TAU).exp();
                    busy = true;
                } else {
                    self.spin = DVec2::ZERO;
                    self.spin_anchor = None;
                }
            }
        }
        if self.flight.is_none() && self.orbit.is_none() && self.spin == DVec2::ZERO {
            self.cam.azimuth = wrap(self.cam.azimuth);
        }

        // the target sits on the ground under it
        if let Some(h) = s.height(self.cam.target.x, self.cam.target.y) {
            let dz = h - self.cam.target.z;
            // closer than a tenth of a pixel is there
            if !self.seated || dz.abs() < self.cam.ft_per_px() * 0.1 {
                self.cam.target.z = h;
                self.seated = true;
            } else {
                self.cam.target.z += dz * (1.0 - (-dt / SEAT_TAU).exp());
                busy = true;
            }
        }
        self.cam.target.x = self.cam.target.x.clamp(self.bounds[0], self.bounds[2]);
        self.cam.target.y = self.cam.target.y.clamp(self.bounds[1], self.bounds[3]);
        if let Some(a) = self.grab.or(self.orbit).or(self.pinch.map(|p| p.0)) {
            self.hold(a);
        }

        // the eye stays above the ground: tip up until it clears
        for _ in 0..64 {
            let e = self.cam.eye();
            match s.height(e.x, e.y) {
                Some(h) if e.z < h + CLEARANCE && self.cam.elevation < FRAC_PI_2 => {
                    self.cam.elevation = (self.cam.elevation + 0.012).min(FRAC_PI_2);
                }
                _ => break,
            }
        }

        // still moving if the picture changed by more than a fraction of a pixel
        let px = self.cam.ft_per_px();
        let moved = (self.cam.target - before.target).length() > px * 0.02
            || (self.cam.range / before.range).ln().abs() > 2e-5
            || (self.cam.azimuth - before.azimuth).abs() > 2e-6
            || (self.cam.elevation - before.elevation).abs() > 2e-6;
        busy || moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Flat(f64);
    impl Surface for Flat {
        fn height(&self, _: f64, _: f64) -> Option<f64> {
            Some(self.0)
        }
    }
    /// Rolling ground with a hole in it (no data east of x = 9000).
    struct Hills;
    impl Surface for Hills {
        fn height(&self, x: f64, y: f64) -> Option<f64> {
            (x < 9000.0).then(|| 1400.0 + 120.0 * (x * 0.004).sin() + 90.0 * (y * 0.003).cos())
        }
    }

    const SIZE: DVec2 = DVec2::new(1440.0, 900.0);

    fn rig(el: f64, s: &dyn Surface) -> Rig {
        let cam = Camera { target: DVec3::new(4000.0, 5000.0, 0.0), azimuth: 0.4, elevation: el, range: 1800.0, aspect: 1.6, viewport_h: 900.0 };
        let mut r = Rig::new(cam, SIZE);
        r.update(0.016, s);
        r
    }

    fn settle(r: &mut Rig, s: &dyn Surface) -> u32 {
        let mut n = 0;
        while r.update(1.0 / 60.0, s) {
            n += 1;
            assert!(n < 60 * 20, "the rig never settled");
        }
        n
    }

    #[test]
    fn a_ray_finds_the_hillside_it_points_at() {
        let r = rig(0.5, &Hills);
        for px in [DVec2::new(720.0, 450.0), DVec2::new(200.0, 700.0), DVec2::new(1200.0, 300.0)] {
            let p = r.pick(px, &Hills).unwrap();
            assert!((p.z - Hills.height(p.x, p.y).unwrap()).abs() < 0.01, "the hit is on the ground: {p}");
            let (q, front) = r.cam.project(p, SIZE);
            assert!(front && (q - px).length() < 0.01, "and under the pixel: {q} vs {px}");
        }
    }

    #[test]
    fn a_ray_over_missing_ground_does_not_hit_the_side_of_what_is_there() {
        // straight down just east of where the ground ends, leaning a hair to the west:
        // far below, the ray is under the hills, which is not a place on them
        let o = DVec3::new(9000.5, 5000.0, 250_000.0);
        let d = DVec3::new(-2e-6, 0.0, -1.0).normalize(); // crosses x = 9000 at sea level, under the hills
        assert_eq!(Hills.raycast(o, d), None);
        // the same ray a few feet west comes down on the ground
        let hit = Hills.raycast(o - DVec3::X * 10.0, d).unwrap();
        assert!((hit.z - Hills.height(hit.x, hit.y).unwrap()).abs() < 0.01);
    }

    #[test]
    fn the_grabbed_point_follows_the_cursor_at_every_tilt() {
        for el in [0.25, 0.7, 1.3, FRAC_PI_2] {
            let mut r = rig(el, &Hills);
            let from = DVec2::new(600.0, 520.0);
            r.grab(from, 0.0, &Hills);
            let world = r.pick(from, &Hills).unwrap();
            for (i, to) in [DVec2::new(640.0, 540.0), DVec2::new(900.0, 610.0), DVec2::new(300.0, 480.0)].into_iter().enumerate() {
                r.drag(to, 0.02 * (i + 1) as f64);
                let (q, _) = r.cam.project(world, SIZE);
                assert!((q - to).length() < 0.01, "el {el}: the point is at {q}, the cursor at {to}");
            }
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor_and_lands_on_the_amount() {
        for el in [0.3, 0.9, FRAC_PI_2] {
            let mut r = rig(el, &Flat(1400.0));
            let px = DVec2::new(1000.0, 600.0);
            let world = r.pick(px, &Flat(1400.0)).unwrap();
            let range = r.cam.range;
            r.zoom(px, -0.7, &Flat(1400.0));
            let frames = settle(&mut r, &Flat(1400.0));
            assert!(frames > 5 && frames < 120, "eased, and it ends ({frames} frames)");
            assert!((r.cam.range / range - (-0.7f64).exp()).abs() < 1e-3, "el {el}: range {} from {range}", r.cam.range);
            let (q, _) = r.cam.project(world, SIZE);
            assert!((q - px).length() < 0.05, "el {el}: the point drifted to {q}");
        }
    }

    #[test]
    fn an_orbit_turns_about_the_point_it_began_on() {
        let mut r = rig(0.6, &Hills);
        let px = DVec2::new(500.0, 560.0);
        let world = r.pick(px, &Hills).unwrap();
        r.orbit_begin(px, 0.0, &Hills);
        let (az, el) = (r.cam.azimuth, r.cam.elevation);
        r.orbit_drag(px + DVec2::new(120.0, -40.0), 0.05);
        assert!(r.cam.azimuth > az && r.cam.elevation < el, "right turns clockwise, up tips towards the horizon");
        let (q, _) = r.cam.project(world, SIZE);
        assert!((q - px).length() < 0.01, "the pivot stayed at {px}: {q}");
    }

    #[test]
    fn a_flick_coasts_and_stops_and_a_pause_before_release_does_not_coast() {
        let s = Flat(1400.0);
        let mut r = rig(FRAC_PI_2, &s);
        r.grab(DVec2::new(700.0, 450.0), 0.0, &s);
        for i in 1..=6 {
            r.drag(DVec2::new(700.0 + 30.0 * i as f64, 450.0), 0.016 * i as f64);
        }
        let at = r.cam.target;
        r.release(0.016 * 6.0 + 0.005);
        let frames = settle(&mut r, &s);
        let coast = (r.cam.target - at).length();
        assert!(coast > 50.0 && frames > 10, "it coasted {coast} ft over {frames} frames");
        assert!(r.cam.target.x < at.x, "and in the direction the ground was being pulled");

        let mut r = rig(FRAC_PI_2, &s);
        r.grab(DVec2::new(700.0, 450.0), 0.0, &s);
        r.drag(DVec2::new(900.0, 450.0), 0.05);
        let at = r.cam.target;
        r.release(0.5);
        settle(&mut r, &s);
        assert!((r.cam.target - at).length() < 0.01, "held still, then released: no coast");
    }

    #[test]
    fn a_flight_arrives_exactly_and_takes_the_short_way_round() {
        let s = Flat(1400.0);
        let mut r = rig(0.6, &s);
        r.cam.azimuth = 3.0;
        let to = DVec3::new(9000.0, 2000.0, 1400.0);
        r.fly_to(Pose { target: Some(to), azimuth: Some(-3.0), elevation: Some(FRAC_PI_2), range: Some(600.0) }, None);
        let mut swept = 0.0;
        let mut last = r.cam.azimuth;
        let mut widest: f64 = 0.0;
        while r.update(1.0 / 60.0, &s) {
            swept += wrap(r.cam.azimuth - last).abs();
            last = r.cam.azimuth;
            widest = widest.max(r.cam.range);
        }
        assert!((r.cam.target - to).length() < 1e-6 && (r.cam.range - 600.0).abs() < 1e-6 && r.is_plan());
        assert!((wrap(r.cam.azimuth) - -3.0).abs() < 1e-9 && swept < 0.3, "it turned {swept} rad, not the long way");
        assert!(widest > 1800.0, "a long flight pulls back on the way ({widest})");
    }

    #[test]
    fn the_target_rides_the_ground_and_the_eye_stays_above_it() {
        let mut r = rig(0.08, &Hills);
        assert!((r.cam.target.z - Hills.height(4000.0, 5000.0).unwrap()).abs() < 1e-9, "seated at once on the first frame");
        r.fly_to(Pose { target: Some(DVec3::new(6000.0, 3000.0, 0.0)), ..Default::default() }, Some(0.5));
        while r.update(1.0 / 60.0, &Hills) {
            let e = r.cam.eye();
            if let Some(h) = Hills.height(e.x, e.y) {
                assert!(e.z >= h + CLEARANCE - 1e-6, "the eye went under the ground");
            }
        }
        assert!((r.cam.target.z - Hills.height(6000.0, 3000.0).unwrap()).abs() < 1e-9, "and the target ends on the ground");
    }

    #[test]
    fn a_view_put_somewhere_higher_looks_from_where_it_was_asked_to() {
        // a plain with a table land 400 ft over it
        struct Step;
        impl Surface for Step {
            fn height(&self, x: f64, _: f64) -> Option<f64> {
                Some(if x > 5000.0 { 1800.0 } else { 1400.0 })
            }
        }
        let mut r = rig(0.6, &Step);
        r.fly_to(Pose { target: Some(DVec3::new(3000.0, 3000.0, 0.0)), elevation: Some(FRAC_PI_2), ..Default::default() }, Some(0.0));
        settle(&mut r, &Step);
        r.fly_to(Pose { target: Some(DVec3::new(8000.0, 3000.0, 0.0)), azimuth: Some(1.0), elevation: Some(0.25), range: Some(240.0) }, Some(0.0));
        settle(&mut r, &Step);
        assert!((r.cam.elevation - 0.25).abs() < 1e-9, "tipped up to {} rad", r.cam.elevation);
        assert!((r.cam.target.z - 1800.0).abs() < 1e-6);
    }

    #[test]
    fn two_fingers_zoom_turn_and_carry_the_ground_between_them() {
        let s = Flat(1400.0);
        let mut r = rig(FRAC_PI_2, &s);
        let mid = DVec2::new(700.0, 400.0);
        let world = r.pick(mid, &s).unwrap();
        let (range, az) = (r.cam.range, r.cam.azimuth);
        r.pinch_begin(mid, 200.0, 0.0, &s);
        r.pinch_move(mid + DVec2::new(40.0, 10.0), 400.0, 0.3);
        assert!((r.cam.range - range * 0.5).abs() < 1e-9 && (r.cam.azimuth - az - 0.3).abs() < 1e-9);
        let (q, _) = r.cam.project(world, SIZE);
        assert!((q - (mid + DVec2::new(40.0, 10.0))).length() < 0.01);
    }

    #[test]
    fn a_sheet_across_the_view_narrows_where_a_place_is_framed_and_side_panels_do_not() {
        let phone = DVec2::new(393.0, 660.0);
        // a card across the bottom of a phone, the tools under it, the view's own buttons at the side
        let card = [14.0, 235.0, 379.0, 552.0];
        let tools = [76.0, 562.0, 317.0, 602.0];
        let nav = [329.0, 221.0, 379.0, 440.0];
        assert_eq!(free_band(phone, &[card, tools, nav]), [0.0, 235.0]);
        // nothing across it: the whole view
        assert_eq!(free_band(phone, &[tools, nav]), [0.0, 660.0]);
        // a desk: a panel down each side leaves the middle in sight
        let desk = DVec2::new(1440.0, 900.0);
        assert_eq!(free_band(desk, &[[14.0, 100.0, 290.0, 840.0], [1072.0, 14.0, 1372.0, 800.0]]), [0.0, 900.0]);
        // a panel over nearly everything: framing into the sliver left would help nobody
        assert_eq!(free_band(phone, &[[14.0, 14.0, 379.0, 552.0]]), [0.0, 660.0]);
        // a bar across the top takes the view above its bottom
        assert_eq!(free_band(phone, &[[0.0, 0.0, 393.0, 60.0], card]), [60.0, 235.0]);
        // the page's panel down the left side takes that side; a card beside the right edge, or half as tall, takes none
        let (bar, panel) = ([0.0, 0.0, 1440.0, 52.0], [0.0, 52.0, 344.0, 900.0]);
        assert_eq!(free_span(desk, &[bar, panel]), [344.0, desk.x]);
        assert_eq!(free_span(desk, &[bar, [1034.0, 66.0, desk.x as f32 - 66.0, 880.0], [0.0, 60.0, 340.0, 420.0]]), [0.0, desk.x]);
        assert_eq!(free_span(phone, &[bar, [0.0, 100.0, 393.0, 640.0]]), [0.0, phone.x]);

        // to see a place 100 px above the middle the camera looks 100 px further down the screen: against the bearing
        let at = DVec2::new(1000.0, 2000.0);
        let north = look_for(at, -100.0, 2.0, 0.0, FRAC_PI_2);
        assert!((north - DVec2::new(1000.0, 1800.0)).length() < 1e-9);
        // looking east, down the screen is west; and a view tilted to 30 degrees sees the ground at half scale that way
        let east = look_for(at, -100.0, 2.0, FRAC_PI_2, FRAC_PI_2);
        assert!((east - DVec2::new(800.0, 2000.0)).length() < 1e-9);
        let tilted = look_for(at, -100.0, 2.0, 0.0, 30f64.to_radians());
        assert!((tilted - DVec2::new(1000.0, 1600.0)).length() < 1e-6);
        // in the middle: at the place itself
        assert_eq!(look_for(at, 0.0, 2.0, 1.0, 1.0), at);
    }

    #[test]
    fn nothing_moves_by_itself() {
        let mut r = rig(0.6, &Hills);
        assert!(!r.update(1.0 / 60.0, &Hills), "an untouched rig is idle");
    }

    fn walk_to(r: &mut Rig, x: f64, y: f64) {
        assert!(r.stand(DVec2::new(x, y), 1.0, -0.05, None, &Hills));
        assert!(r.on_foot() && r.walker().is_none(), "on the way down");
        settle(r, &Hills);
        assert!(r.walker().is_some());
    }

    #[test]
    fn standing_somewhere_is_a_smooth_way_down_and_leaving_goes_back_to_where_the_view_was() {
        let mut r = rig(0.7, &Hills);
        let was = r.cam;
        assert!(r.stand(DVec2::new(5200.0, 4100.0), 1.0, -0.05, None, &Hills));
        let mut eyes = vec![r.cam.eye()];
        while r.update(1.0 / 60.0, &Hills) {
            let e = r.cam.eye();
            assert!(e.z > Hills.height(e.x, e.y).unwrap() + 3.0, "never through the ground");
            eyes.push(e);
        }
        let (w, e) = (r.walker().unwrap(), *eyes.last().unwrap());
        assert!((w.at - DVec2::new(5200.0, 4100.0)).length() < 1e-6 && (e.z - Hills.height(e.x, e.y).unwrap() - EYE_FT).abs() < 0.1, "eye at {e}");
        assert!((r.cam.azimuth - 1.0).abs() < 1e-9 && (r.cam.elevation - 0.05).abs() < 1e-9);
        let steps: Vec<f64> = eyes.windows(2).map(|w| (w[1] - w[0]).length()).collect();
        let most = steps.iter().fold(0.0f64, |a, b| a.max(*b));
        assert!(steps.windows(2).all(|s| (s[1] - s[0]).abs() < most * 0.12), "no jump on the way: {steps:?}");
        assert!(r.rise(None, &Hills));
        settle(&mut r, &Hills);
        assert!(!r.on_foot() && (r.cam.target - was.target).length() < 0.2 && (r.cam.range - was.range).abs() < 1e-6 && (r.cam.elevation - was.elevation).abs() < 1e-6 && (r.cam.azimuth - was.azimuth).abs() < 1e-6, "back where it was: {:?}", r.cam);
        // and the ground is under the hand again
        r.grab(DVec2::new(600.0, 520.0), 0.0, &Hills);
        assert!(r.grab.is_some());
    }

    #[test]
    fn on_foot_the_hand_looks_the_wheel_is_the_pace_and_a_view_asked_for_is_flown_to_from_there() {
        let mut r = rig(0.7, &Hills);
        walk_to(&mut r, 5200.0, 4100.0);
        let (eye, az, pace) = (r.cam.eye(), r.cam.azimuth, r.walker().unwrap().pace);
        r.grab(DVec2::new(700.0, 400.0), 0.0, &Hills);
        r.drag(DVec2::new(600.0, 500.0), 0.3);
        r.release(0.9);
        settle(&mut r, &Hills);
        assert!((r.cam.eye() - eye).length() < 1e-6 && r.cam.azimuth > az && r.cam.elevation < 0.0, "it looked right and up, from where it stood");
        r.zoom(DVec2::new(700.0, 400.0), -0.7, &Hills);
        assert!(r.walker().unwrap().pace > pace * 1.3 && !r.update(1.0 / 60.0, &Hills));
        // a bearing alone turns the look; a nudge of the map is nothing to somebody standing
        r.fly_to(Pose { azimuth: Some(0.0), ..Default::default() }, None);
        r.fly_to(Pose { target: Some(DVec3::ZERO), ..Default::default() }, Some(0.3));
        settle(&mut r, &Hills);
        assert!(r.walker().is_some() && r.cam.azimuth.abs() < 1e-6 && (r.cam.eye() - eye).length() < 1e-6);
        // the plan is the plan of where one stands
        r.set_plan(true);
        settle(&mut r, &Hills);
        assert!(!r.on_foot() && r.is_plan() && (r.cam.target.truncate() - DVec2::new(5200.0, 4100.0)).length() < 1e-6 && r.cam.range >= 200.0);
        // at once, for whoever asks for no movement
        assert!(r.stand(DVec2::new(5200.0, 4100.0), 1.0, 0.0, Some(0.0), &Hills));
        r.update(1.0 / 60.0, &Hills);
        assert!(r.walker().is_some() && ((r.cam.eye() - eye).truncate().length()) < 1e-6);
        assert!(r.rise(Some(0.0), &Hills));
        r.update(1.0 / 60.0, &Hills);
        assert!(r.walker().is_none() && r.is_plan());
    }

    #[test]
    fn a_tour_is_flown_to_played_taken_by_the_hand_and_taken_up_again() {
        let mut r = rig(0.7, &Hills);
        let to = |x: f64, y: f64, el: f64| Stop { cam: Camera { target: DVec3::new(x, y, 0.0), elevation: el, range: 900.0, ..r.cam }, stand: None, dwell: 2.0, hold: false };
        let stops = [to(4600.0, 5200.0, 0.5), to(6000.0, 3000.0, 0.8)];
        let was = r.cam;
        r.tour_begin(Path::new(&stops, Manner { tour: true, cuts: false }, &Hills).unwrap());
        assert!(!r.update(1.0 / 60.0, &Hills) && r.cam == was, "taken up, it moves nothing");
        r.tour_run(true, false, &Hills);
        for _ in 0..400 {
            assert!(r.update(1.0 / 60.0, &Hills));
        }
        let (t, _, running, away) = r.tour().unwrap();
        assert!(t > 2.0 && running && !away);
        // a hand on the view has it at once, and the tour waits where it was
        r.grab(DVec2::new(600.0, 520.0), 0.0, &Hills);
        r.drag(DVec2::new(700.0, 560.0), 0.05);
        r.release(0.5);
        settle(&mut r, &Hills);
        let (held, _, running, away) = r.tour().unwrap();
        assert!((held - t).abs() < 1e-9 && !running && away);
        r.tour_run(true, false, &Hills);
        settle(&mut r, &Hills);
        let (t, p, running, _) = r.tour().unwrap();
        assert!(t == p.seconds && !running, "it ran to its end and stopped");
        assert!((r.cam.target.truncate() - DVec2::new(6000.0, 3000.0)).length() < 60.0);
        // scrubbed: that moment, at once, and still
        r.tour_seek(1.0, false, &Hills);
        assert!((r.cam.target.truncate() - DVec2::new(4600.0, 5200.0)).length() < 1e-6 && !r.update(1.0 / 60.0, &Hills));
        r.tour_end(&Hills);
        assert!(r.tour().is_none());
        settle(&mut r, &Hills);
    }
}
