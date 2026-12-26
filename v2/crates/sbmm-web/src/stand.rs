//! Standing on the site, and tours of it, in the engine: what the walker's
//! ground is (the survey's, with its still water and its buildings on it), and
//! what the page asks for. The movement itself is `sbmm_core::walk` and
//! `sbmm_core::tour`.

use super::*;
use sbmm_core::tour::{Manner, Path, Stop};
use sbmm_core::walk::{self, Bar, EYE_FT};

/// Water is what lies no higher than this over the level it was seen at, feet; and an outline drawn for it may be
/// this far off the shore the lidar found.
const FLAT_FT: f64 = 0.35;
const SHORE_FT: f64 = 20.0;
/// How far a place to stand is looked for from the one that was asked for.
const FAR_FT: f64 = 2500.0;

/// The ground as a foot finds it.
pub struct Treads<'a>(pub &'a World, pub f32, pub &'a solids::Built);

impl Surface for Treads<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        Lands(&self.0.sources, self.1).height(x, y)
    }
    fn surveyed(&self, x: f64, y: f64) -> bool {
        self.0.sources[0].ground.height_at(x, y).is_some()
    }
    fn bar(&self, x: f64, y: f64) -> Option<Bar> {
        let Some(h) = self.0.sources[0].ground.height_at(x, y) else { return Some(Bar::Edge) };
        if self.0.still.bodies().any(|(p, _)| (h as f64) <= p.level + FLAT_FT && in_or_by(&p.ring, x, y)) {
            return Some(Bar::Water);
        }
        let zs = self.1 as f64;
        (self.2.shown && self.2.pick([x, y, h as f64 * zs + 300.0], [0.0, 0.0, -1.0], zs, 300.0).is_some()).then_some(Bar::Wall)
    }
}

/// Inside an outline, or within `SHORE_FT` of it.
fn in_or_by(ring: &[[f64; 2]], x: f64, y: f64) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        if (a[0].min(b[0]) - SHORE_FT..=a[0].max(b[0]) + SHORE_FT).contains(&x) && (a[1].min(b[1]) - SHORE_FT..=a[1].max(b[1]) + SHORE_FT).contains(&y) {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            if (x - a[0] - t * dx).hypot(y - a[1] - t * dy) < SHORE_FT {
                return true;
            }
        }
    }
    inside
}

fn bar_code(b: Option<Bar>) -> f64 {
    match b {
        None => 0.0,
        Some(Bar::Water) => 1.0,
        Some(Bar::Edge) => 2.0,
        Some(Bar::Wall) => 3.0,
        Some(Bar::Steep) => 4.0,
    }
}

impl Engine {
    /// The nearest place to `p` to stand, or why there is none. With the trees shown it is not in a bush nor against
    /// a trunk; and where the choice is the engine's and not the asker's (`facing`: the bearing to be looked along)
    /// it is out from under the crowns, with nothing standing close in front.
    fn footing(&self, p: DVec2, facing: Option<f64>) -> Result<DVec2, String> {
        let Some(w) = self.world.as_ref() else { return Err("The ground is not here yet.".into()) };
        let s = Treads(w, self.cfg.z_scale, &self.built);
        let shown = self.layers.trees().is_some_and(|t| t.2);
        let near: Vec<(f64, f64, f64, bool)> = self.forest.list().filter(|_| shown).unwrap_or(&[]).iter().filter(|t| (t.x - p.x).abs() < 400.0 && (t.y - p.y).abs() < 400.0).map(|t| (t.x, t.y, t.r as f64, t.form == 2)).collect();
        let open = |q: DVec2| {
            !near.iter().any(|&(x, y, r, brush)| {
                let (dx, dy) = (x - q.x, y - q.y);
                let d = dx.hypot(dy);
                match facing {
                    None => d < if brush { r + 1.0 } else { 2.5 },
                    Some(a) => d < r + 4.0 || d < r + 26.0 && (dx * a.sin() + dy * a.cos()) > d * 0.8,
                }
            })
        };
        walk::footing(&s, p, FAR_FT, &open).ok_or_else(|| "There is no surveyed ground to stand on near there.".to_string())
    }

    fn stand_at(&mut self, at: DVec2, yaw: f64, pitch: f64, seconds: f64) -> String {
        (self.framed, self.sighted) = (None, None);
        let secs = (!seconds.is_nan()).then_some(seconds);
        if self.with_ground(|rig, s| rig.stand(at, yaw, pitch, secs, s)) { String::new() } else { "There is no ground there.".into() }
    }

    fn stops_of(&self, flat: &[f64]) -> Vec<Stop> {
        flat.chunks_exact(7)
            .map(|v| {
                let mut cam = Camera { target: DVec3::new(v[0], v[1], 0.0), azimuth: v[2].to_radians(), elevation: v[3].to_radians(), range: v[4], ..self.rig.cam };
                let stand = (v[5] > 0.0).then_some(EYE_FT * self.cfg.z_scale as f64);
                if stand.is_some() {
                    // kept as the place stood on: what is looked at is along the look from it
                    cam.elevation = cam.elevation.clamp(-walk::LOOK_UP, walk::LOOK_DOWN);
                    cam.range = walk::REACH;
                    cam.target += cam.basis()[2] * cam.distance();
                }
                Stop { cam, stand, dwell: v[6], hold: false }
            })
            .collect()
    }
}

#[wasm_bindgen]
impl Engine {
    // ---- on foot ------------------------------------------------------------

    /// Stand at a place (world feet; NaN: under the middle of the view, or the nearest to it that can be stood
    /// on), looking along `azimuth` and `down` from level, degrees. `seconds` NaN flies there, 0 is at once.
    /// Answers "" or why not.
    pub fn walk_start(&mut self, x: f64, y: f64, azimuth: f64, down: f64, seconds: f64) -> String {
        let c = self.rig.cam;
        let yaw = if azimuth.is_nan() { c.azimuth } else { azimuth.to_radians() };
        // (a place in the water, off the survey or in a bush: the nearest that is not)
        let found = if x.is_nan() || y.is_nan() { self.footing(c.target.truncate(), Some(yaw)) } else { self.footing(DVec2::new(x, y), None) };
        let at = match found {
            Ok(p) => p,
            Err(why) => return why,
        };
        self.stand_at(at, yaw, -(if down.is_nan() { 3.0 } else { down }).to_radians(), seconds)
    }

    /// Stand beside a feature and look at it, from the side the view looks from.
    pub fn walk_by(&mut self, id: &str, feature: i32, seconds: f64) -> String {
        let Some(b) = self.layers.find(id).and_then(|i| self.layers.extent(i, (feature >= 0).then_some(feature as u32))).or_else(|| self.cap_extent(id)) else { return "It is not on the ground.".into() };
        let mid = DVec2::new((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        let half = (b[2] - b[0]).hypot(b[3] - b[1]) * 0.5;
        // a thing as large as a field is stood in, not looked at from its edge
        let off = if half > 300.0 { 0.0 } else { half + 22.0 };
        self.walk_beside(mid.x, mid.y, off, seconds)
    }

    /// Stand `off` feet from a place and look at it.
    pub fn walk_beside(&mut self, x: f64, y: f64, off: f64, seconds: f64) -> String {
        let (mid, az) = (DVec2::new(x, y), self.rig.cam.azimuth);
        let from = mid - DVec2::new(az.sin(), az.cos()) * off;
        let at = match self.footing(from, None) {
            Ok(p) => p,
            Err(why) => return why,
        };
        let d = mid - at;
        let (Some(w), true) = (self.world.as_ref(), d.length() > 3.0) else { return self.stand_at(at, az, -0.05, seconds) };
        let s = Lands(&w.sources, self.cfg.z_scale);
        let dz = s.height(mid.x, mid.y).unwrap_or(0.0) + 3.0 - s.height(at.x, at.y).unwrap_or(0.0) - EYE_FT;
        self.stand_at(at, d.x.atan2(d.y), (dz / d.length()).atan().clamp(-0.6, 0.6), seconds)
    }

    /// Go to the place under a pixel, on foot, looking the way one is. False over the sky.
    pub fn walk_there(&mut self, x: f64, y: f64, seconds: f64) -> bool {
        let Some((yaw, pitch)) = self.rig.walker().map(|w| (w.yaw, w.pitch)) else { return false };
        let p = self.pick(x, y);
        if p.is_empty() {
            return false;
        }
        match self.footing(DVec2::new(p[0], p[1]), None) {
            Ok(at) => self.stand_at(at, yaw, pitch.clamp(-0.2, 0.2), seconds).is_empty(),
            Err(_) => false,
        }
    }

    /// Back to where the view was. False if one is not on foot.
    pub fn walk_stop(&mut self, seconds: f64) -> bool {
        let secs = (!seconds.is_nan()).then_some(seconds);
        self.with_ground(|rig, s| rig.rise(secs, s))
    }

    /// What the keys or the stick ask for: right, forward and up, each -1 to 1; running.
    pub fn walk_move(&mut self, right: f64, forward: f64, up: f64, run: bool) {
        if let Some(w) = self.rig.walker_mut() {
            w.wish(right, forward, up, run);
            self.dirty = true;
        }
    }

    /// Turn and tip the look by a mouse the view holds, pointer pixels.
    pub fn walk_look(&mut self, dx: f64, dy: f64) {
        if let Some(w) = self.rig.walker_mut() {
            w.look(dx * 0.0022, -dy * 0.0022);
            self.dirty = true;
        }
    }

    /// On foot: `[1 on the way down or 2 standing, ground elevation, bearing deg, looking down deg, feet a second,
    /// pace, feet up in the air, what is in the way (0 nothing, 1 water, 2 the end of the survey, 3 a building, 4 a
    /// bank), x, y]`; else empty.
    pub fn walk(&self) -> Vec<f64> {
        if !self.rig.on_foot() {
            return Vec::new();
        }
        let Some(w) = self.rig.walker() else { return vec![1.0] };
        let h = self.world.as_ref().and_then(|e| Lands(&e.sources, 1.0).height(w.at.x, w.at.y)).unwrap_or(f64::NAN);
        vec![2.0, h, w.yaw.to_degrees().rem_euclid(360.0), -w.pitch.to_degrees(), w.speed(), w.pace, w.lift, bar_code(w.bar), w.at.x, w.at.y]
    }

    // ---- tours --------------------------------------------------------------

    /// Take up a tour of these views, seven numbers each: x, y, bearing and angle down (degrees), distance,
    /// 1 for a place stood on, and how long it is dwelt on, seconds. `cuts`: no movement between them. Answers
    /// how long it is, seconds (0: nothing in it). The view stays where it is until the tour is run or shown.
    pub fn tour_begin(&mut self, views: &[f64], cuts: bool) -> f64 {
        let stops = self.stops_of(views);
        let Some(w) = self.world.as_ref() else { return 0.0 };
        let Some(p) = Path::new(&stops, Manner { tour: true, cuts }, &Lands(&w.sources, self.cfg.z_scale)) else { return 0.0 };
        let seconds = p.seconds;
        self.rig.tour_begin(p);
        seconds
    }

    /// How long a tour of these views would be, seconds: nothing is taken up.
    pub fn tour_length(&self, views: &[f64], cuts: bool) -> f64 {
        self.world.as_ref().and_then(|w| Path::new(&self.stops_of(views), Manner { tour: true, cuts }, &Lands(&w.sources, self.cfg.z_scale))).map_or(0.0, |p| p.seconds)
    }

    /// The same, of the view as it is turning once: about what it looks at, or about oneself on foot.
    pub fn tour_round(&mut self, seconds: f64, least_down: f64) -> f64 {
        let Some(w) = self.world.as_ref() else { return 0.0 };
        let mut cam = self.rig.cam;
        let stand = self.rig.walker().map(|w| EYE_FT + w.lift);
        if stand.is_none() && self.rig.is_plan() {
            cam.elevation = least_down.to_radians();
        }
        let Some(p) = Path::round(Stop { cam, stand, dwell: 0.0, hold: false }, seconds, &Lands(&w.sources, self.cfg.z_scale)) else { return 0.0 };
        self.rig.tour_begin(p);
        seconds
    }

    /// Run the tour on from where it is, or hold it. `cut`: no flight back to it.
    pub fn tour_run(&mut self, on: bool, cut: bool) {
        (self.framed, self.sighted) = (None, None);
        self.with_ground(|rig, s| rig.tour_run(on, cut, s));
    }

    /// Fly to the tour as it is at `t` seconds, and run on from there (`on`) or stay.
    pub fn tour_go(&mut self, t: f64, on: bool, cut: bool) {
        (self.framed, self.sighted) = (None, None);
        self.with_ground(|rig, s| rig.tour_go(t, on, cut, s));
    }

    /// Show the tour as it is at `t` seconds, at once. `film`: as the next picture of a film.
    pub fn tour_seek(&mut self, t: f64, film: bool) {
        (self.framed, self.sighted) = (None, None);
        self.with_ground(|rig, s| rig.tour_seek(t, film, s));
    }

    /// Put the tour down; the view stays where it has got to.
    pub fn tour_end(&mut self) {
        self.with_ground(|rig, s| rig.tour_end(s));
    }

    /// `[seconds in, seconds in all, 1 if running, 1 if the hand has the view, the view it is at or going to]`, then
    /// when each view is reached and left; empty when no tour is in hand.
    pub fn tour(&self) -> Vec<f64> {
        let Some((t, p, running, away)) = self.rig.tour() else { return Vec::new() };
        let mut out = vec![t, p.seconds, running as u32 as f64, away as u32 as f64, p.stop_at(t) as f64];
        out.extend(p.times().flatten());
        out
    }
}
