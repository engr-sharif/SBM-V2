//! Two engineers on the bench over the Herman Impoundment, brick toys both:
//! Mo, and John, who is a little shorter and has been at it a little longer.
//!
//! They are for the fun of it and say nothing of the site. They look at a
//! drawing together, point at it and out at what it is of, roll it up and walk
//! on, never far from one another. Everything here is worked out from ONE
//! number, the time: where each stands, how every joint is turned, and what is
//! in whose hand. So nothing has to be kept, and a still view of them is any
//! moment of it.
//!
//! LENGTHS. A figure is made in the toy's own millimetres (42 of them from its
//! boots to the top of its hat) and is as tall on the ground as a person is.
//! In its own frame x is to its right, y the way it faces, z up.

use glam::{DMat4, DVec2, DVec3};
use std::f64::consts::{PI, TAU};

/// The place they keep to: State Plane feet.
pub const AT: [f64; 2] = [6_373_353.0, 2_127_755.0];
/// What the ground is taken to be there until it has come, feet.
pub const GROUND_FT: f64 = 1349.6;
/// Feet to a toy's millimetre: Mo stands 6.2 ft to the top of the hat, and John 5.7.
const MM: [f64; 2] = [0.1365, 0.1255];
/// The top of the hat, millimetres.
const TOP: f64 = 45.5;
/// Where a figure at rest is found: a drawing open between them and John pointing out over the water.
pub const STILL: f64 = 8.0;

/// How tall one of them is, feet.
pub fn tall(who: usize) -> f64 {
    MM[who] * TOP
}

// ------------------------------------------------------------------ what they do

/// Where they stop, feet from `AT`: at the point, on the way back, by the slope, and at the south end of the bench.
const POINT: [f64; 2] = [0.5, -3.0];
const MIDDLE: [f64; 2] = [16.0, -9.5];
const SLOPE: [f64; 2] = [29.0, -20.0];
const SOUTH: [f64; 2] = [8.0, -26.0];
/// How far each of them is from the middle of the two, feet.
const APART: f64 = 1.62;
/// How fast they stroll, feet a second, and how long they take to turn round.
const STROLL: f64 = 2.7;
const TURN_S: f64 = 1.3;
/// How long one thing done takes to become the next.
const EASE_S: f64 = 0.55;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// The drawing is open, the one who has it holding it; the other points at it, then out at the site this way.
    Study { out: f64 },
    /// The same, but it is the wrong way up.
    Flipped { out: f64 },
    Walk,
    Coffee,
    /// The wind has the drawing. One runs after it; the other puts out a hand.
    Gust,
    /// It is approved.
    Hooray,
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    act: Act,
    from: [f64; 2],
    to: [f64; 2],
    /// The way they face in it, as a compass bearing in radians.
    face: f64,
    s: f64,
    /// Who has the drawing, at its beginning.
    has: usize,
}

const MO: usize = 0;
const JOHN: usize = 1;

fn script() -> [Seg; 11] {
    let deg = |d: f64| d.to_radians();
    let stop = |act, at, face, s, has| Seg { act, from: at, to: at, face: deg(face), s, has };
    let walk = |from: [f64; 2], to: [f64; 2], has| {
        let d = [to[0] - from[0], to[1] - from[1]];
        Seg { act: Act::Walk, from, to, face: d[0].atan2(d[1]), s: TURN_S * 0.6 + d[0].hypot(d[1]) / STROLL + 0.8, has }
    };
    [
        stop(Act::Study { out: deg(285.0) }, POINT, 300.0, 17.0, MO),
        walk(POINT, MIDDLE, MO),
        stop(Act::Coffee, MIDDLE, 250.0, 11.0, MO),
        walk(MIDDLE, SLOPE, MO),
        stop(Act::Flipped { out: deg(150.0) }, SLOPE, 200.0, 15.0, MO),
        walk(SLOPE, SOUTH, MO),
        stop(Act::Gust, SOUTH, 290.0, 11.5, MO),
        walk(SOUTH, MIDDLE, JOHN),
        stop(Act::Study { out: deg(5.0) }, MIDDLE, 335.0, 14.0, JOHN),
        stop(Act::Hooray, MIDDLE, 335.0, 8.0, JOHN),
        walk(MIDDLE, POINT, MO),
    ]
}

/// How long it is before they begin again, seconds.
pub fn round_s() -> f64 {
    script().iter().map(|s| s.s).sum()
}

/// How a body is held. Angles in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Joints {
    /// The way it is turned from the way the two of them face, to the right.
    turn: f64,
    /// Each arm (left, right): how far up in front from hanging, and how far out to its own right.
    arms: [[f64; 2]; 2],
    /// The head: to the right, and down.
    head: [f64; 2],
    /// Bent forward, and turned at the waist to the right.
    lean: f64,
    twist: f64,
    /// Off the ground, feet.
    hop: f64,
    /// Legs, when they are not walking.
    legs: [f64; 2],
    /// Away from its own place among the two: to the right and on, feet.
    off: [f64; 2],
}

impl Joints {
    fn mix(self, o: Joints, t: f64) -> Joints {
        let m = |a: f64, b: f64| a + (b - a) * t;
        let m2 = |a: [f64; 2], b: [f64; 2]| [m(a[0], b[0]), m(a[1], b[1])];
        Joints { turn: m(self.turn, self.turn + wrap(o.turn - self.turn)), arms: [m2(self.arms[0], o.arms[0]), m2(self.arms[1], o.arms[1])], head: m2(self.head, o.head), lean: m(self.lean, o.lean), twist: m(self.twist, o.twist), hop: m(self.hop, o.hop), legs: m2(self.legs, o.legs), off: m2(self.off, o.off) }
    }
}

fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}
fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 1 between two times, coming and going over `r` seconds.
fn during(t: f64, a: f64, b: f64, r: f64) -> f64 {
    ease((t - a) / r) * ease((b - t) / r)
}
/// The head, turned to a bearing as far as a neck goes: `face` is the way the body looks.
fn look(to: f64, face: f64) -> f64 {
    wrap(to - face).clamp(-1.25, 1.25)
}

/// What is in their hands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    /// How far the drawing is open, 0 a roll and 1 flat out, and who has it.
    open: f64,
    by: usize,
    /// How far round it is turned in the hands that hold it.
    spun: f64,
    /// Where it flies, 0 to 1 of its way, while the wind has it.
    flies: Option<f64>,
    /// Mugs.
    mugs: f64,
}

/// What one of them does `t` seconds into a part of it, and what the two have in hand.
fn acting(g: &Seg, who: usize, t: f64) -> (Joints, Held) {
    let mut j = Joints::default();
    let mut h = Held { by: g.has, ..Default::default() };
    // to the other one: Mo is on the right of the two
    let inward = if who == MO { -1.0 } else { 1.0 };
    // (the arm that is nearer the other one, and the one that is not)
    let (near, outer) = if who == MO { (0, 1) } else { (1, 0) };
    let breath = (t * 1.9 + who as f64 * 1.7).sin();
    j.arms = [[0.10 + 0.02 * breath, -0.04], [0.10 - 0.02 * breath, 0.04]];
    match g.act {
        Act::Study { out } | Act::Flipped { out } => {
            let flipped = matches!(g.act, Act::Flipped { .. });
            h.open = ease((t - 0.5) / 1.0) * ease((g.s - 0.2 - t) / 0.9);
            if flipped {
                h.spun = PI * (1.0 - ease((t - 6.6) / 0.9));
            }
            j.turn = inward * 0.30;
            if who == g.has {
                j.turn = inward * 0.16;
                let o = h.open;
                j.arms = [[0.25 + 0.30 * o, -0.16 * o], [0.25 + 0.30 * o, 0.16 * o]];
                j.twist = inward * 0.20 * o;
                // down at it; out where the other points; and back
                let away = if flipped { during(t, 10.0, 12.6, 0.5) } else { during(t, 7.0, 10.6, 0.5) };
                j.head = [away * look(out, g.face + j.turn) + (1.0 - away) * j.twist * 0.4, 0.42 * (1.0 - away) - 0.02 * away];
                // (a nod or two at what is said)
                j.head[1] += 0.10 * during(t, 10.8, 12.4, 0.3) * (t * 8.0).sin();
                if flipped {
                    // it comes slowly
                    j.head[0] += 0.30 * during(t, 2.0, 5.2, 0.4) * (t * 1.6).sin();
                }
            } else {
                // a finger on it, tapping; then out at the site
                let on = during(t, 2.4, 5.8, 0.45);
                let to = if flipped { during(t, 9.6, 12.4, 0.5) } else { during(t, 6.6, 10.8, 0.5) };
                j.arms[near][0] += on * (0.82 + 0.07 * (t * 9.0).sin().max(0.0));
                j.arms[near][1] += on * inward * 0.42;
                j.lean = 0.10 * on;
                let bearing = look(out, g.face + j.turn);
                j.arms[outer][0] += to * (1.28 + 0.03 * (t * 5.0).sin());
                j.arms[outer][1] += to * (bearing - j.arms[outer][1]);
                j.twist = to * bearing * 0.35;
                let at_it = (-inward * -0.42, 0.40);
                j.head = [(1.0 - to) * at_it.0 + to * bearing * 0.65, (1.0 - to) * at_it.1 - 0.04 * to];
                if flipped {
                    // a shake of the head, and a hand turned over: other way up
                    let no = during(t, 4.6, 6.6, 0.3);
                    j.head[0] += no * 0.35 * (t * 9.0).sin();
                    j.arms[outer][0] += no * 0.75;
                    j.arms[outer][1] += no * -inward * 0.55;
                } else {
                    // and a shrug
                    let shrug = during(t, 12.2, 14.2, 0.35);
                    for k in 0..2 {
                        j.arms[k][0] += shrug * 0.72;
                        j.arms[k][1] += shrug * if k == 0 { -0.75 } else { 0.75 };
                    }
                    j.head[1] -= shrug * 0.35;
                }
            }
            // when it is the right way up they both see the funny side of it
            if flipped {
                let laugh = during(t, 7.6, 9.4, 0.25);
                j.hop = laugh * 0.10 * (t * 13.0 + who as f64).sin().abs();
                j.lean -= laugh * 0.10;
                j.head[1] -= laugh * 0.35;
            }
        }
        Act::Walk => {
            // the one with the drawing has it over the shoulder; the other talks with a hand
            let talks = during(t, 1.6, g.s - 1.2, 0.6);
            if who == g.has {
                j.arms[outer] = [0.95, -inward * -0.10];
                j.head = [inward * 0.35 * during(t, 2.2, g.s - 1.4, 0.7), -0.02];
            } else {
                j.arms[near][0] += talks * (0.75 + 0.22 * (t * 4.2).sin());
                j.arms[near][1] += talks * inward * (0.10 + 0.25 * (t * 2.7).sin());
                j.head = [talks * inward * (0.45 + 0.15 * (t * 1.3).sin()), 0.0];
            }
        }
        Act::Coffee => {
            h.mugs = ease((t - 0.2) / 0.5) * ease((g.s - 0.2 - t) / 0.5);
            j.turn = inward * 0.95;
            // to the mouth and down again, not both at once; and cheers first
            let at = [[3.6, 8.0], [4.9, 8.8]][who];
            let sip = during(t, at[0], at[0] + 1.3, 0.35).max(during(t, at[1], at[1] + 1.2, 0.35));
            let cheers = during(t, 1.6, 2.8, 0.35);
            j.arms[1] = [0.55 + 0.02 * breath + 0.72 * sip + 0.45 * cheers, -0.12 - 0.30 * sip - 0.25 * cheers];
            j.head = [0.0, -0.22 * sip + 0.05 * (t * 2.3 + who as f64 * 2.0).sin()];
            // (and a word between)
            let says = if who == MO { during(t, 6.0, 7.8, 0.4) } else { during(t, 6.4, 7.4, 0.3) };
            if who == MO {
                j.arms[0][0] += says * (0.80 + 0.18 * (t * 5.0).sin());
            } else {
                j.head[1] += says * 0.12 * (t * 9.0).sin();
            }
        }
        Act::Gust => {
            h.open = ease((t - 0.5) / 0.9) * ease((g.s - 0.9 - t) / 0.9);
            let went = 3.0;
            let (away, caught) = (went, went + 3.9);
            if t >= away && t < caught {
                h.flies = Some((t - away) / (caught - away));
            }
            if t >= caught {
                h.by = JOHN;
            }
            let held = 1.0 - ease((t - away) / 0.35);
            if who == MO {
                j.turn = inward * 0.16;
                j.arms = [[0.25 + 0.30 * h.open * held, -0.16 * held], [0.25 + 0.30 * h.open * held, 0.16 * held]];
                j.head[1] = 0.42 * held;
                // after it with both arms up: out round, a jump, and back
                let run = ((t - away - 0.35) / 3.6).clamp(0.0, 1.0);
                let a = run * TAU;
                j.off = [1.8 * a.sin() + 1.7 * (1.0 - a.cos()), 2.6 * (1.0 - a.cos())];
                let runs = during(t, away + 0.2, caught + 0.5, 0.5);
                for k in 0..2 {
                    j.arms[k][0] += runs * (2.0 + 0.35 * (t * 11.0 + k as f64 * PI).sin());
                }
                j.head[1] -= runs * 0.55;
                // (looking where it runs: to the right first, and round against the clock)
                j.turn += runs * wrap(PI / 2.0 - a - j.turn);
                j.hop = 0.85 * during(t, away + 1.7, away + 2.3, 0.28) + 0.65 * during(t, away + 2.75, away + 3.3, 0.26);
                // hands on knees; then: how
                let puffs = during(t, caught + 0.5, caught + 2.6, 0.4);
                j.lean += puffs * (0.42 + 0.04 * (t * 7.0).sin());
                j.arms[0][0] += puffs * 0.35;
                j.arms[1][0] += puffs * 0.35;
                j.head[0] += puffs * inward * 0.7;
            } else {
                j.turn = inward * 0.30;
                j.head = [-0.10, 0.38 * held];
                // John watches it go round, and puts out a hand
                let f = h.flies.unwrap_or(if t < away { 0.0 } else { 1.0 });
                let watches = during(t, away, caught + 0.4, 0.3);
                j.head[0] += watches * 1.0 * (f * TAU).sin();
                j.head[1] -= watches * 0.45;
                let hand = ease((t - (caught - 0.75)) / 0.5) * ease((g.s - 1.4 - t) / 0.7);
                j.arms[1][0] += hand * 1.55;
                j.arms[1][1] += hand * 0.15;
                j.head[0] = j.head[0] * (1.0 - hand) + hand * 0.65 * ease((t - caught - 0.4) / 0.5);
                j.arms[0][0] += 0.55 * during(t, caught + 0.6, caught + 2.4, 0.3);
            }
        }
        Act::Hooray => {
            // hands meet in the middle, high up, and the drawing changes hands; then they dance
            let up = during(t, 0.7, 1.9, 0.35);
            let slap = 1.25;
            h.by = if t < slap { JOHN } else { MO };
            let dance = during(t, 2.4, 7.4, 0.35);
            j.turn = inward * (0.75 * during(t, 0.3, 2.3, 0.4));
            j.arms[near][0] += up * 1.95;
            j.arms[near][1] += up * inward * 0.35;
            j.hop = 0.28 * during(t, 1.0, 1.55, 0.22);
            let b = t * TAU * 1.05;
            let side = if who == MO { 1.0 } else { -1.0 };
            j.hop += dance * 0.13 * b.sin().abs();
            j.twist = dance * 0.42 * (b * 0.5).sin() * side;
            j.legs = [dance * 0.34 * b.sin(), -dance * 0.34 * b.sin()];
            j.arms[0][0] += dance * (1.35 + 0.95 * b.sin());
            j.arms[1][0] += dance * (1.35 - 0.95 * b.sin());
            j.head = [dance * 0.30 * (b * 0.5).sin() * side, dance * 0.12 * b.cos()];
            // (all the way round, once)
            j.turn += TAU * ease((t - 4.6) / 1.1);
        }
    }
    // (what is rolled up is carried in the hand away from the other one)
    if h.by == who && h.open < 0.05 && h.flies.is_none() && !matches!(g.act, Act::Walk) {
        j.arms[outer][0] = j.arms[outer][0].max(0.18);
    }
    (j, h)
}

/// Where the two of them are and how they are held.
#[derive(Clone, Copy, Debug)]
struct Now {
    /// The middle of the two, feet from `AT`, and the way they face.
    mid: [f64; 2],
    face: f64,
    j: [Joints; 2],
    held: Held,
    /// How far each has walked (feet, from any beginning), and how fast it is going.
    trod: [f64; 2],
    pace: [f64; 2],
}

fn place(segs: &[Seg], k: usize, t: f64) -> ([f64; 2], f64, f64) {
    let (g, was) = (&segs[k], &segs[(k + segs.len() - 1) % segs.len()]);
    let turned = wrap(g.face - was.face);
    let r = ease(t / TURN_S);
    // (they set off before they have quite turned)
    let long = (g.to[0] - g.from[0]).hypot(g.to[1] - g.from[1]);
    let (begin, end) = (TURN_S * 0.6, g.s - 0.1);
    let u = if long > 0.0 { ((t - begin) / (end - begin)).clamp(0.0, 1.0) } else { 0.0 };
    // an even stroll with a soft start and a soft stop
    let soft = 0.16;
    let v = 1.0 / (1.0 - soft);
    let s = if u < soft { v * u * u / (2.0 * soft) } else if u > 1.0 - soft { 1.0 - v * (1.0 - u) * (1.0 - u) / (2.0 * soft) } else { v * (u - soft * 0.5) };
    ([g.from[0] + (g.to[0] - g.from[0]) * s, g.from[1] + (g.to[1] - g.from[1]) * s], was.face + turned * r, long * s + turned.abs() * r * APART)
}

fn at_time(t: f64) -> Now {
    let segs = script();
    let mut t = t.rem_euclid(round_s());
    let mut k = 0;
    while t >= segs[k].s {
        t -= segs[k].s;
        k += 1;
    }
    let before = (k + segs.len() - 1) % segs.len();
    let (mid, face, went) = place(&segs, k, t);
    let mut held = Held::default();
    let mut j = [Joints::default(); 2];
    let (mut trod, mut pace) = ([0.0; 2], [0.0; 2]);
    for who in 0..2 {
        let (a, h) = acting(&segs[k], who, t);
        held = h;
        let blend = ease(t / EASE_S);
        j[who] = if blend < 1.0 { acting(&segs[before], who, segs[before].s + t).0.mix(a, blend) } else { a };
        // how far, by where its feet have been
        let off = |t: f64| { let o = acting(&segs[k], who, t.max(0.0)).0.off; [o[0], o[1]] };
        let d = 1.0 / 30.0;
        let (p, q) = (off(t - d), off(t + d));
        let own = (q[0] - p[0]).hypot(q[1] - p[1]) / (2.0 * d);
        let walked = (place(&segs, k, t + d).2 - place(&segs, k, (t - d).max(0.0)).2) / if t < d { d + t } else { 2.0 * d };
        trod[who] = went + if own > 0.1 { t * 7.0 } else { 0.0 };
        pace[who] = walked + own;
    }
    Now { mid, face, j, held, trod, pace }
}

// ------------------------------------------------------------------ what is drawn

/// A corner of the mesh: where it is on its part (millimetres), the way it faces, its colour, what it is of, and which part it is on.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Corner {
    pub p: [f32; 3],
    pub n: [f32; 3],
    pub rgb: [f32; 3],
    /// See `crew.wgsl`: 0 plain, 1 a vest, 2 and 3 their faces, 4 a lamp, 5 a roll of paper.
    pub what: f32,
    pub part: u32,
}

/// The parts each of the two has, in order; and after both of theirs, what they have about them.
const PARTS: usize = 7;
const HIPS: usize = 0;
const LEGS: usize = 1;
const TORSO: usize = 3;
const ARMS: usize = 4;
const HEAD: usize = 6;
const MUGS: usize = 2 * PARTS;
const ROLL: usize = MUGS + 2;
const BROLLY: usize = ROLL + 1;
const TRIPOD: usize = BROLLY + 1;
const STATION: usize = TRIPOD + 1;
const CONES: usize = STATION + 1;
/// How many there are.
pub const ALL_PARTS: usize = CONES + 2;

/// Joints, millimetres from between the boots.
const HIP_Z: f64 = 14.0;
const WAIST_Z: f64 = 18.0;
const NECK_Z: f64 = 31.0;
const SHOULDER: [f64; 3] = [6.7, 0.0, 28.4];
/// The middle of a hand's grip, from its shoulder: the arm is bent as it hangs.
const GRIP: [f64; 3] = [1.5, 6.3, -11.6];

const TRIPOD_AT: [f64; 2] = [-3.8, -14.5];
const CONES_AT: [[f64; 2]; 2] = [[-6.0, -19.5], [23.5, -4.5]];
/// The drawing: 36 by 24 inches.
const SHEET: [f64; 2] = [3.0, 2.0];
/// Strips across it.
const STRIPS: usize = 14;
/// Its corners: two rows of them, and where each is on the paper.
pub const SHEET_CORNERS: usize = STRIPS * 6;

/// A corner of the drawing: where it is, the way the paper faces there, and where on the paper it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Paper {
    pub p: [f32; 3],
    pub n: [f32; 3],
    pub uv: [f32; 2],
}

/// One moment of them.
pub struct Moment {
    /// Where each part is: from its own millimetres to feet from the origin asked for.
    pub parts: Vec<DMat4>,
    pub sheet: Vec<Paper>,
    /// Where each stands, feet from that origin, and the top of the hat.
    pub feet: [DVec3; 2],
    pub tops: [DVec3; 2],
    /// Eyes: 1 open, 0 shut.
    pub eyes: [f64; 2],
    /// `AT` from the origin these are from (`Scene::from`).
    pub from: [f64; 2],
}

/// How they are looked at, and what is about them.
pub struct Scene<'a> {
    /// The ground, feet as it is drawn, at a place in feet from `AT`.
    pub ground: &'a dyn Fn(f64, f64) -> f64,
    /// `AT` less the origin the answer is from, feet.
    pub from: DVec2,
    /// How many times their size they are drawn: they are small, and from a way off they are helped a little.
    pub times: f64,
    pub rains: bool,
    /// Turned to whoever says hello, and waving: how far (0 to 1), how long since (seconds), and where that is, from `AT`.
    pub hail: Option<(f64, f64, [f64; 2])>,
}

fn rz(a: f64) -> DMat4 {
    // (to the right: with the clock, seen from over it)
    DMat4::from_rotation_z(-a)
}
fn rx(a: f64) -> DMat4 {
    DMat4::from_rotation_x(a)
}
fn mv(x: f64, y: f64, z: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(x, y, z))
}
/// A frame at a point with its z along one way and its y as near another as it can be.
fn frame(at: DVec3, z: DVec3, y: DVec3, size: f64) -> DMat4 {
    let z = z.normalize_or(DVec3::Z);
    let x = y.cross(z).normalize_or(DVec3::X);
    let y = z.cross(x);
    DMat4::from_cols((x * size).extend(0.0), (y * size).extend(0.0), (z * size).extend(0.0), at.extend(1.0))
}

pub fn moment(t: f64, s: &Scene) -> Moment {
    let mut now = at_time(t);
    let k = s.times;
    let away = DMat4::from_scale(DVec3::ZERO);
    let mut parts = vec![away; ALL_PARTS];
    let (mut feet, mut tops) = ([DVec3::ZERO; 2], [DVec3::ZERO; 2]);
    let mut hands = [[DVec3::ZERO; 2]; 2];
    let mut chest = [DMat4::IDENTITY; 2];
    if s.rains {
        // it is rolled up in the wet, and the taller of the two has the umbrella
        now.held.open = 0.0;
        if now.held.flies.is_some() {
            now.held.flies = None;
        }
    }
    let hail = s.hail.map_or(0.0, |h| h.0);
    now.held.open *= 1.0 - ease(hail * 1.6);
    let (right, on) = (DVec2::new(now.face.cos(), -now.face.sin()), DVec2::new(now.face.sin(), now.face.cos()));
    for who in 0..2 {
        let mut j = now.j[who];
        if s.rains && who == MO {
            j.arms[0] = [1.55 + 0.03 * (t * 1.7).sin(), 0.12];
            j.off = [j.off[0] * 0.2, j.off[1] * 0.2];
        }
        let side = if who == MO { APART } else { -APART };
        let d = right * ((side + j.off[0]) * k) + on * (j.off[1] * k);
        let at = [now.mid[0] + d.x, now.mid[1] + d.y];
        let mut face = now.face + j.turn;
        if let Some((w, since, eye)) = s.hail {
            let to = (eye[0] - at[0]).atan2(eye[1] - at[1]);
            let mut wave = Joints { turn: 0.0, hop: 0.16 * (since * 7.0 + who as f64).sin().abs() * ease((1.4 - since) / 0.4), ..j };
            wave.arms[1] = [2.75 + 0.05 * (since * 3.0).sin(), 0.10 + 0.55 * (since * 9.5 + who as f64 * 1.1).sin()];
            wave.arms[0] = if s.rains && who == MO { j.arms[0] } else { [0.15, -0.05] };
            wave.head = [0.0, -0.08];
            (wave.lean, wave.twist, wave.legs) = (0.0, 0.0, [0.0; 2]);
            let turned = wrap(to - face);
            j = Joints { turn: j.turn, ..j.mix(wave, w) };
            face += turned * w;
        }
        // legs: a step is as long as they are far apart, so a boot stays where it is put
        let step = 2.0 * HIP_Z * MM[who] * 0.535;
        let swing = 0.56 * (now.pace[who] / STROLL).clamp(0.0, 1.25) * (1.0 - hail);
        let phase = now.trod[who] / step * PI + who as f64 * 0.8;
        // (evenly, but for the ends of it: the ground goes by evenly)
        let even = (0.94 * phase.sin()).asin() / 0.94f64.asin();
        let legs = [j.legs[0] + swing * even, j.legs[1] - swing * even];
        // (stiff legs apart are not so tall as legs together: the body comes down by that, and the boots stay on the ground)
        let bob = -HIP_Z * MM[who] * (1.0 - legs[0].cos().max(legs[1].cos()));
        let mm = MM[who] * k;
        let foot = DVec3::new(s.from.x + at[0], s.from.y + at[1], (s.ground)(at[0], at[1]));
        feet[who] = foot;
        let body = mv(foot.x, foot.y, foot.z + (j.hop + bob) * k) * rz(face) * DMat4::from_scale(DVec3::splat(mm));
        let of = who * PARTS;
        parts[of + HIPS] = body;
        for (i, x) in [-1.0, 1.0].into_iter().enumerate() {
            parts[of + LEGS + i] = body * mv(x * 3.9, 0.0, HIP_Z) * rx(legs[i]);
        }
        // (a stroll sways, and the arms go against the legs)
        let sway = 0.05 * swing * phase.sin();
        let torso = body * mv(0.0, 0.0, WAIST_Z) * rz(j.twist + sway * 1.4) * rx(-j.lean) * DMat4::from_rotation_y(sway);
        parts[of + TORSO] = torso;
        chest[who] = torso;
        for (i, x) in [-1.0, 1.0].into_iter().enumerate() {
            let free = 1.0 - ((j.arms[i][0] - 0.1).abs() * 2.0).min(1.0);
            let arm = torso * mv(x * SHOULDER[0], SHOULDER[1], SHOULDER[2] - WAIST_Z) * rz(j.arms[i][1]) * rx(j.arms[i][0] - legs[i] * 0.75 * free);
            parts[of + ARMS + i] = arm;
            hands[who][i] = arm.transform_point3(DVec3::new(x * GRIP[0], GRIP[1], GRIP[2]));
        }
        parts[of + HEAD] = torso * mv(0.0, 0.0, NECK_Z - WAIST_Z) * rz(j.head[0]) * rx(-j.head[1]);
        tops[who] = parts[of + HEAD].transform_point3(DVec3::new(0.0, 0.0, TOP - NECK_Z));
        // a mug in the right hand, upright but for the drinking of it
        if now.held.mugs > 0.01 && hail < 0.5 {
            let tip = (j.arms[1][0] - 0.95).clamp(0.0, 0.5);
            let up = body.transform_vector3(DVec3::new(0.0, -tip, 1.0));
            parts[MUGS + who] = frame(hands[who][1], up, body.transform_vector3(DVec3::Y), mm * now.held.mugs);
        }
    }
    // the drawing: open, in the air, or rolled up
    let by = now.held.by;
    let mut sheet = Vec::new();
    let dir = |who: usize, v: [f64; 3]| chest[who].transform_vector3(DVec3::from_array(v)).normalize_or(DVec3::Z);
    let held_at = |who: usize| {
        let (l, r) = (hands[who][0], hands[who][1]);
        let up = dir(who, [0.0, 0.86, 0.51]);
        ((l + r) * 0.5 + up * (0.42 * k), (r - l).normalize_or(DVec3::X), up)
    };
    let one = |who: usize| {
        // by its corner, in the one hand that caught it
        let up = dir(who, [0.12, 0.30, 0.95]);
        (hands[who][1] + up * (0.7 * k) - dir(who, [1.0, 0.0, 0.0]) * (0.9 * k), dir(who, [1.0, 0.1, 0.0]), up)
    };
    let mut flutter = 0.05;
    let shown = match now.held.flies {
        Some(f) => {
            // up and round over their heads, tumbling, from the one's hands to the other's
            let (a, b) = (held_at(MO), one(JOHN));
            let u = ease(f);
            let c = a.0.lerp(b.0, u);
            let lift = (f * PI).sin();
            let round = f * TAU * 1.0;
            let c = c + DVec3::new((round.sin() * right.x + (1.0 - round.cos()) * on.x) * 2.3 * k, (round.sin() * right.y + (1.0 - round.cos()) * on.y) * 2.3 * k, (2.9 * lift + 0.5 * (f * 17.0).sin() * lift) * k);
            let x = a.1.lerp(b.1, u).normalize_or(DVec3::X);
            let up = a.2.lerp(b.2, u).normalize_or(DVec3::Z);
            let spin = DMat4::from_axis_angle(DVec3::new(0.4, 0.3, 0.86).normalize(), f * TAU * 2.0) * DMat4::from_axis_angle(x, (f * 19.0).sin() * 0.9 * lift);
            flutter = 0.05 + 0.24 * lift;
            Some((c, spin.transform_vector3(x), spin.transform_vector3(up)))
        }
        None if now.held.open > 0.05 => Some(if by == JOHN && now.pace[JOHN] < 0.1 && is_gust(t) { one(JOHN) } else { held_at(by) }),
        None => None,
    };
    if let Some((c, x, up)) = shown {
        let (sin, cos) = now.held.spun.sin_cos();
        let (x, up) = (x * cos + up * sin, up * cos - x * sin);
        let n = x.cross(up).normalize_or(DVec3::Z);
        let up = n.cross(x);
        let open = if now.held.flies.is_some() { 1.0 } else { now.held.open };
        let half = SHEET[0] * 0.5 * open * k;
        let tall = SHEET[1] * 0.5 * k;
        // it hangs between the hands a little, and the air moves it
        let bend = |u: f64| { let q = 2.0 * u - 1.0; (-0.16 * (1.0 - q * q) - flutter * (q * 3.4 + t * 6.0).sin() * (0.35 + 0.65 * q.abs())) * k };
        let point = |i: usize, top: bool| {
            let u = i as f64 / STRIPS as f64;
            let e = 0.5 / STRIPS as f64;
            let slope = (bend(u + e) - bend(u - e)) / (2.0 * e * (2.0 * half).max(1e-6));
            let p = c + x * ((2.0 * u - 1.0) * half) + up * if top { tall } else { -tall } + n * bend(u);
            let m = (n - x * slope).normalize_or(n);
            Paper { p: p.as_vec3().to_array(), n: m.as_vec3().to_array(), uv: [u as f32, if top { 1.0 } else { 0.0 }] }
        };
        for i in 0..STRIPS {
            let (a, b, c, d) = (point(i, false), point(i + 1, false), point(i + 1, true), point(i, true));
            sheet.extend([a, b, c, a, c, d]);
        }
    } else {
        let outer = if by == MO { 1 } else { 0 };
        let walks = now.pace[by] > 0.6 && !is_gust(t);
        // over the shoulder while they walk; else in the hand, like a baton
        let along = if walks { dir(by, [0.0, -0.80, 0.60]) } else { dir(by, [0.0, 0.88, 0.48]) };
        let at = hands[by][outer] + along * if walks { 0.95 * k } else { 0.25 * k };
        parts[ROLL] = frame(at, along, DVec3::Z, MM[MO] * k);
    }
    if s.rains {
        let up = DVec3::new(0.05 * (t * 1.3).sin(), 0.05 * (t * 1.1).cos(), 1.0);
        parts[BROLLY] = frame(hands[MO][0], up, DVec3::Y, MM[MO] * k);
    }
    // the instrument looks at whoever has the drawing, as they do
    let stand = |at: [f64; 2]| DVec3::new(s.from.x + at[0], s.from.y + at[1], (s.ground)(at[0], at[1]));
    let p = stand(TRIPOD_AT);
    let mm = MM[MO] * k;
    parts[TRIPOD] = mv(p.x, p.y, p.z) * DMat4::from_scale(DVec3::splat(mm));
    let to = feet[MO] - p;
    parts[STATION] = mv(p.x, p.y, p.z) * rz(to.x.atan2(to.y)) * DMat4::from_scale(DVec3::splat(mm));
    for (i, at) in CONES_AT.into_iter().enumerate() {
        let p = stand(at);
        parts[CONES + i] = mv(p.x, p.y, p.z) * DMat4::from_scale(DVec3::splat(mm));
    }
    let blink = |who: f64, every: f64| { let f = (t / every + who * 0.37).fract() * every; if f < 0.16 { (f / 0.08 - 1.0).abs() } else { 1.0 } };
    Moment { parts, sheet, feet, tops, eyes: [blink(0.0, 3.7), blink(1.0, 4.9)], from: s.from.to_array() }
}

fn is_gust(t: f64) -> bool {
    let mut t = t.rem_euclid(round_s());
    for g in script() {
        if t < g.s {
            return g.act == Act::Gust;
        }
        t -= g.s;
    }
    false
}

/// Whether a ray meets one of them within `far` feet, `reach` feet beside it counted as on it: which, and how far along.
/// `o` and the feet from one origin; `d` a unit vector.
pub fn met(m: &Moment, times: f64, o: DVec3, d: DVec3, far: f64, reach: f64) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for who in 0..2 {
        let (a, b) = (m.feet[who] + DVec3::Z * 0.8 * times, m.tops[who] - DVec3::Z * 0.9 * times);
        // the nearest the ray comes to the line up the middle of it
        let (u, w) = (b - a, a - o);
        let (uu, ud, wu, wd) = (u.dot(u), u.dot(d), w.dot(u), w.dot(d));
        let den = uu - ud * ud;
        let s = if den.abs() < 1e-9 { 0.0 } else { ((ud * wd - wu) / den).clamp(0.0, 1.0) };
        let p = a + u * s;
        let along = (p - o).dot(d);
        if along > 0.0 && along < far + 3.0 * times && (o + d * along - p).length() < 1.05 * times + reach && best.is_none_or(|q| along < q.1) {
            best = Some((who, along));
        }
    }
    best
}

// ------------------------------------------------------------------ how they are made

struct Maker {
    out: Vec<Corner>,
    ix: Vec<u32>,
    part: u32,
    what: f32,
    rgb: [f32; 3],
}

fn hex(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (((c >> s) & 255) as f32 / 255.0).powf(2.2))
}

impl Maker {
    fn on(&mut self, part: usize, rgb: u32, what: u32) -> &mut Maker {
        (self.part, self.rgb, self.what) = (part as u32, hex(rgb), what as f32);
        self
    }
    fn corner(&mut self, p: DVec3, n: DVec3) -> u32 {
        self.out.push(Corner { p: p.as_vec3().to_array(), n: n.normalize_or(DVec3::Z).as_vec3().to_array(), rgb: self.rgb, what: self.what, part: self.part });
        self.out.len() as u32 - 1
    }
    /// Three corners, turned so that they are seen from the side they face.
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        let v = |i: u32| DVec3::from_array(self.out[i as usize].p.map(f64::from));
        let n = |i: u32| DVec3::from_array(self.out[i as usize].n.map(f64::from));
        let g = (v(b) - v(a)).cross(v(c) - v(a));
        if g.length_squared() < 1e-12 {
            return;
        }
        if g.dot(n(a) + n(b) + n(c)) >= 0.0 { self.ix.extend([a, b, c]) } else { self.ix.extend([a, c, b]) }
    }
    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
    /// A shape turned on a wheel: `pts` its outline (how far out, how far up), about `z` of `m`, round from one angle to
    /// another. Where the outline turns by less than about fifty degrees it is smooth.
    fn turned(&mut self, m: DMat4, pts: &[[f64; 2]], n: usize, round: [f64; 2]) {
        let way = |i: usize| { let d = [pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1]]; let l = d[0].hypot(d[1]).max(1e-9); [d[1] / l, -d[0] / l] };
        for i in 0..pts.len() - 1 {
            let own = way(i);
            let met = |o: [f64; 2]| if own[0] * o[0] + own[1] * o[1] > 0.62 { [own[0] + o[0], own[1] + o[1]] } else { own };
            let ends = [if i > 0 { met(way(i - 1)) } else { own }, if i + 2 < pts.len() { met(way(i + 1)) } else { own }];
            let mut was: Option<[u32; 2]> = None;
            for k in 0..=n {
                let a = round[0] + (round[1] - round[0]) * k as f64 / n as f64;
                let (s, c) = a.sin_cos();
                let pair = [0, 1].map(|e| {
                    let (p, q) = (pts[i + e], ends[e]);
                    self.corner(m.transform_point3(DVec3::new(p[0] * s, p[0] * c, p[1])), m.transform_vector3(DVec3::new(q[0] * s, q[0] * c, q[1])))
                });
                if let Some(w) = was {
                    self.quad(w[0], pair[0], pair[1], w[1]);
                }
                was = Some(pair);
            }
        }
    }
    fn wheel(&mut self, m: DMat4, pts: &[[f64; 2]], n: usize) {
        self.turned(m, pts, n, [0.0, TAU]);
    }
    /// A box from one corner to the other, its edges taken off by `r`; `lean` draws its top in from both sides.
    fn block(&mut self, m: DMat4, lo: [f64; 3], hi: [f64; 3], r: f64, lean: f64) {
        let c = DVec3::new((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5);
        let h = DVec3::new((hi[0] - lo[0]) * 0.5, (hi[1] - lo[1]) * 0.5, (hi[2] - lo[2]) * 0.5);
        // a face's own corner of a corner of the box: out to its face, and in from the other two
        let mut at = [[0u32; 3]; 8];
        for (k, a) in at.iter_mut().enumerate() {
            let s = DVec3::new(if k & 1 > 0 { 1.0 } else { -1.0 }, if k & 2 > 0 { 1.0 } else { -1.0 }, if k & 4 > 0 { 1.0 } else { -1.0 });
            for (f, v) in a.iter_mut().enumerate() {
                let mut p = h - DVec3::splat(r);
                p[f] = h[f];
                p *= s;
                let up = (p.z + h.z) / (2.0 * h.z);
                p.x -= s.x * lean * up;
                let mut n = DVec3::ZERO;
                n[f] = s[f];
                if f == 0 {
                    n.z = lean / (2.0 * h.z);
                }
                *v = self.corner(m.transform_point3(c + p), m.transform_vector3(n));
            }
        }
        for f in 0..3 {
            let (a, b) = (1 << ((f + 1) % 3), 1 << ((f + 2) % 3));
            for s in [0, 1 << f] {
                self.quad(at[s][f], at[s | a][f], at[s | a | b][f], at[s | b][f]);
            }
            // the edges along this axis, between its two neighbours' faces
            for e in 0..4usize {
                let k = (if e & 1 > 0 { a } else { 0 }) | (if e & 2 > 0 { b } else { 0 });
                let (p, q) = ((f + 1) % 3, (f + 2) % 3);
                self.quad(at[k][p], at[k | 1 << f][p], at[k | 1 << f][q], at[k][q]);
            }
        }
        for a in at {
            self.tri(a[0], a[1], a[2]);
        }
    }
    /// A round thing along a line of points, as thick at each as is said, with round ends.
    fn tube(&mut self, m: DMat4, pts: &[[f64; 4]], n: usize) {
        let p = |i: usize| DVec3::new(pts[i][0], pts[i][1], pts[i][2]);
        let last = pts.len() - 1;
        let way = |i: usize| if i == 0 { p(1) - p(0) } else if i == last { p(last) - p(last - 1) } else { (p(i) - p(i - 1)).normalize_or(DVec3::Z) + (p(i + 1) - p(i)).normalize_or(DVec3::Z) }.normalize_or(DVec3::Z);
        // the rings: round the line, and a round end's two before and after it
        let mut rings: Vec<(DVec3, DVec3, f64, f64)> = Vec::new();
        for (a, _) in [(80.0f64, 0), (40.0, 0)] {
            let a = a.to_radians();
            rings.push((p(0) - way(0) * pts[0][3] * a.sin(), way(0), pts[0][3] * a.cos(), -a.sin()));
        }
        for i in 0..=last {
            rings.push((p(i), way(i), pts[i][3], 0.0));
        }
        for a in [40.0f64, 80.0] {
            let a = a.to_radians();
            rings.push((p(last) + way(last) * pts[last][3] * a.sin(), way(last), pts[last][3] * a.cos(), a.sin()));
        }
        let mut was: Vec<u32> = Vec::new();
        for (c, w, r, end) in rings {
            let x = w.cross(if w.x.abs() < 0.9 { DVec3::X } else { DVec3::Y }).normalize();
            let y = w.cross(x);
            let ring: Vec<u32> = (0..n)
                .map(|k| {
                    let (s, co) = (TAU * k as f64 / n as f64).sin_cos();
                    let o = x * co + y * s;
                    self.corner(m.transform_point3(c + o * r), m.transform_vector3(o * (1.0 - end * end).sqrt() + w * end))
                })
                .collect();
            if !was.is_empty() {
                for k in 0..n {
                    self.quad(was[k], ring[k], ring[(k + 1) % n], was[(k + 1) % n]);
                }
            }
            was = ring;
        }
    }
    /// A flat shape in (y, z) made `x0` to `x1` thick, its outline smooth where it bends gently.
    fn slab(&mut self, m: DMat4, pts: &[[f64; 2]], x0: f64, x1: f64) {
        let n = pts.len();
        let mid = pts.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n as f64, a[1] + p[1] / n as f64]);
        for (x, s) in [(x0, -1.0), (x1, 1.0)] {
            let c = self.corner(m.transform_point3(DVec3::new(x, mid[0], mid[1])), m.transform_vector3(DVec3::X * s));
            let v: Vec<u32> = pts.iter().map(|p| self.corner(m.transform_point3(DVec3::new(x, p[0], p[1])), m.transform_vector3(DVec3::X * s))).collect();
            for i in 0..n {
                self.tri(c, v[i], v[(i + 1) % n]);
            }
        }
        let way = |i: usize| { let (a, b) = (pts[i % n], pts[(i + 1) % n]); let d = [b[0] - a[0], b[1] - a[1]]; let l = d[0].hypot(d[1]).max(1e-9); let o = [d[1] / l, -d[0] / l]; let out = (a[0] + b[0]) * 0.5 - mid[0]; let up = (a[1] + b[1]) * 0.5 - mid[1]; if o[0] * out + o[1] * up < 0.0 { [-o[0], -o[1]] } else { o } };
        for i in 0..n {
            let own = way(i);
            let met = |o: [f64; 2]| if own[0] * o[0] + own[1] * o[1] > 0.7 { [own[0] + o[0], own[1] + o[1]] } else { own };
            let (a, b) = (met(way(i + n - 1)), met(way(i + 1)));
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let v = [(x0, p, a), (x1, p, a), (x1, q, b), (x0, q, b)].map(|(x, p, o)| self.corner(m.transform_point3(DVec3::new(x, p[0], p[1])), m.transform_vector3(DVec3::new(0.0, o[0], o[1]))));
            self.quad(v[0], v[1], v[2], v[3]);
        }
    }
}

/// What each of them has on, as `0xRRGGBB`.
struct Wears {
    hat: u32,
    vest: u32,
    shirt: u32,
    legs: u32,
    boots: u32,
    hair: u32,
    mug: u32,
}
const SKIN: u32 = 0xF6C21C;
const WEARS: [Wears; 2] = [
    Wears { hat: 0x1F6FD0, vest: 0xC6F000, shirt: 0x2B4C7E, legs: 0x3A4657, boots: 0x6B4326, hair: 0x2A1D16, mug: 0xE8E8E4 },
    Wears { hat: 0xF4F4F0, vest: 0xFF6A13, shirt: 0x7C8B95, legs: 0x8B7B5E, boots: 0x3B2C22, hair: 0xB9BCC0, mug: 0x2E6B4F },
];

/// The two of them and what they have about them: corners, and the triangles between them.
pub fn mesh() -> (Vec<Corner>, Vec<u32>) {
    let mut m = Maker { out: Vec::new(), ix: Vec::new(), part: 0, what: 0.0, rgb: [0.0; 3] };
    let id = DMat4::IDENTITY;
    for (who, w) in WEARS.iter().enumerate() {
        let of = who * PARTS;
        // hips
        m.on(of + HIPS, w.legs, 0).block(id, [-7.8, -3.7, 14.6], [7.8, 3.7, 18.0], 0.4, 0.0);
        m.on(of + HIPS, w.legs, 0).block(id, [-0.5, -3.0, 9.0], [0.5, 3.0, 15.0], 0.1, 0.0);
        // a leg, from its hip: round at the top, a boot at the foot of it
        for i in 0..2 {
            let mut leg: Vec<[f64; 2]> = vec![[-3.7, -10.6], [3.7, -10.6]];
            for k in 0..=8 {
                let a = PI * k as f64 / 8.0;
                leg.push([3.7 * a.cos(), 3.7 * a.sin() * 0.9]);
            }
            m.on(of + LEGS + i, w.legs, 0).slab(id, &leg, -3.6, 3.6);
            m.on(of + LEGS + i, w.boots, 0).block(id, [-3.7, -3.9, -14.0], [3.7, 5.6, -10.5], 0.5, 0.0);
        }
        // the vest, over a shirt: what is painted on it is the shader's
        m.on(of + TORSO, w.vest, 1).block(id, [-7.8, -3.9, 0.0], [7.8, 3.9, 12.6], 0.55, 1.9);
        m.on(of + TORSO, w.shirt, 0).wheel(id, &[[3.4, 12.3], [3.2, 13.6]], 20);
        // sleeves, bent as they hang, and hands made to hold a thing
        for (i, x) in [-1.0, 1.0].into_iter().enumerate() {
            m.on(of + ARMS + i, w.shirt, 0).tube(id, &[[0.0, 0.0, 0.2, 2.35], [x * 0.9, 0.0, -2.4, 2.45], [x * 1.4, 0.5, -5.2, 2.25], [x * 1.5, 2.0, -7.6, 2.05], [x * 1.5, 3.7, -9.2, 1.95]], 14);
            m.on(of + ARMS + i, SKIN, 0).tube(id, &[[x * 1.5, 3.6, -9.1, 1.25], [x * 1.5, 4.7, -10.1, 1.25]], 10);
            // the grip: most of a ring, open away from the arm
            let grip = frame(DVec3::new(x * GRIP[0], GRIP[1], GRIP[2]), DVec3::new(0.0, 0.72, 0.69), DVec3::new(0.0, 0.69, -0.72), 1.0);
            let ring = [[1.55, -1.7], [2.55, -1.7], [2.75, -1.3], [2.75, 1.3], [2.55, 1.7], [1.55, 1.7], [1.55, -1.7]];
            m.on(of + ARMS + i, SKIN, 0).turned(grip, &ring, 16, [0.75, TAU - 0.75]);
        }
        // a head, hair at the back of it, and a hard hat
        let z = |p: &[[f64; 2]]| -> Vec<[f64; 2]> { p.iter().map(|q| [q[0], q[1] - NECK_Z]).collect() };
        m.on(of + HEAD, SKIN, 2 + who as u32).wheel(id, &z(&[[0.0, 31.5], [4.0, 31.5], [4.8, 31.9], [5.15, 32.8], [5.15, 39.0], [4.8, 40.0], [0.0, 40.3]]), 32);
        m.on(of + HEAD, w.hair, 0).turned(id, &z(&[[5.1, 34.4], [5.55, 34.7], [5.6, 39.4], [5.1, 39.6]]), 22, [PI - 1.75, PI + 1.75]);
        let first = m.out.len();
        m.on(of + HEAD, w.hat, 0).wheel(id, &z(&[[5.0, 38.7], [6.9, 38.5], [7.2, 38.75], [6.9, 39.05], [6.15, 39.5], [6.05, 41.0], [5.6, 42.7], [4.5, 44.1], [2.6, 45.0], [0.0, 45.3]]), 32);
        for c in &mut m.out[first..] {
            // (its brim is longer over the eyes)
            if c.p[1] > 0.0 && (c.p[2] as f64) < 39.2 - NECK_Z {
                c.p[1] *= 1.24;
            }
        }
        let over = |a: f64| { let a = a.to_radians(); [0.0, 6.0 * a.sin(), 39.9 + 5.3 * a.cos() - NECK_Z, 0.62] };
        m.on(of + HEAD, w.hat, 0).tube(id, &[over(-68.0), over(-40.0), over(-12.0), over(12.0), over(40.0), over(62.0)], 8);
        let lamp = frame(DVec3::new(0.0, 5.7, 41.2 - NECK_Z), DVec3::Y, DVec3::Z, 1.0);
        m.on(of + HEAD, 0x23272B, 0).wheel(lamp, &[[1.35, -0.4], [1.35, 0.9], [1.0, 0.95]], 14);
        m.on(of + HEAD, 0xFFF3C8, 4).wheel(lamp, &[[1.02, 0.93], [0.0, 1.0]], 14);
        // a mug, about where it is held
        m.on(MUGS + who, w.mug, 0).wheel(id, &[[0.0, -2.2], [1.9, -2.2], [1.95, 2.3], [1.6, 2.3], [1.6, 1.6]], 18);
        m.on(MUGS + who, 0x3A2114, 0).wheel(id, &[[1.62, 1.55], [0.0, 1.6]], 18);
    }
    // the drawing rolled up, and a band round it
    m.on(ROLL, 0xF7F6F0, 5).wheel(id, &[[0.35, -10.5], [1.15, -10.5], [1.15, 10.5], [0.35, 10.5]], 16);
    m.on(ROLL, 0xC23A2B, 0).wheel(id, &[[1.15, -0.5], [1.24, -0.45], [1.24, 0.45], [1.15, 0.5]], 16);
    // an umbrella: eight panels, two colours
    m.on(BROLLY, 0x2C3136, 0).tube(id, &[[0.0, 0.0, -3.0, 0.35], [0.0, 0.0, 19.0, 0.35]], 8);
    for k in 0..8 {
        let a = TAU * k as f64 / 8.0;
        let rgb = if k % 2 == 0 { 0xFF6A13 } else { 0xF4F4F0 };
        // (seen from under it as well as over)
        for s in [1.0, -1.0] {
            let first = m.out.len();
            m.on(BROLLY, rgb, 0).turned(id, &[[21.0, 12.0], [18.5, 15.2], [13.0, 17.6], [6.5, 18.9], [0.0, 19.4]], 4, [a, a + TAU / 8.0]);
            if s < 0.0 {
                for c in &mut m.out[first..] {
                    c.n = c.n.map(|v| -v);
                    c.p[2] -= 0.15;
                }
                let n = m.ix.len();
                let from = (0..n / 3).rev().take_while(|t| m.ix[t * 3] as usize >= first).count();
                for t in m.ix[n - from * 3..].chunks_exact_mut(3) {
                    t.swap(1, 2);
                }
            }
        }
    }
    // an instrument on three legs
    for k in 0..3 {
        let a = TAU * k as f64 / 3.0 + 0.4;
        let (s, c) = a.sin_cos();
        m.on(TRIPOD, 0xE0A021, 0).tube(id, &[[11.0 * s, 11.0 * c, 0.3, 0.6], [2.2 * s, 2.2 * c, 27.0, 0.9]], 8);
    }
    m.on(TRIPOD, 0x2C3136, 0).wheel(id, &[[0.0, 26.6], [3.6, 26.6], [3.6, 28.0], [0.0, 28.0]], 18);
    m.on(STATION, 0xF0EEE6, 0).block(id, [-3.0, -2.2, 28.4], [3.0, 2.2, 30.2], 0.3, 0.0);
    for x in [-3.0, 2.0] {
        m.on(STATION, 0xE8C11C, 0).block(id, [x, -1.6, 30.0], [x + 1.0, 1.6, 36.0], 0.3, 0.0);
    }
    m.on(STATION, 0x2C3136, 0).block(id, [-2.6, -1.8, 36.0], [2.6, 1.8, 37.0], 0.3, 0.0);
    let eye = frame(DVec3::new(0.0, 0.0, 33.2), DVec3::Y, DVec3::Z, 1.0);
    m.on(STATION, 0xF0EEE6, 0).wheel(eye, &[[0.0, -3.0], [1.5, -3.0], [1.9, 0.0], [1.9, 3.4], [1.4, 3.4]], 16);
    m.on(STATION, 0x16324F, 0).wheel(eye, &[[1.45, 3.1], [0.0, 3.2]], 16);
    // and two cones
    for i in 0..2 {
        m.on(CONES + i, 0xF2541B, 0).block(id, [-4.6, -4.6, 0.0], [4.6, 4.6, 0.8], 0.3, 0.0);
        m.on(CONES + i, 0xF2541B, 0).wheel(id, &[[3.5, 0.8], [2.5, 6.0]], 20);
        m.on(CONES + i, 0xF4F4F0, 0).wheel(id, &[[2.52, 6.0], [1.75, 10.0]], 20);
        m.on(CONES + i, 0xF2541B, 0).wheel(id, &[[1.75, 10.0], [0.75, 15.0], [0.0, 15.2]], 20);
    }
    (m.out, m.ix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene<'a>(ground: &'a dyn Fn(f64, f64) -> f64) -> Scene<'a> {
        Scene { ground, from: DVec2::ZERO, times: 1.0, rains: false, hail: None }
    }

    #[test]
    fn they_keep_to_the_bench_and_to_one_another() {
        let flat = |_: f64, _: f64| 0.0;
        let s = scene(&flat);
        let (mut near, mut far) = (f64::MAX, 0.0f64);
        for k in 0..(round_s() * 20.0) as usize {
            let t = k as f64 / 20.0;
            let m = moment(t, &s);
            let d = (m.feet[0] - m.feet[1]).truncate().length();
            (near, far) = (near.min(d), far.max(d));
            for f in m.feet {
                // the level part of it: ten feet in from the water's side, and clear of the slope behind
                assert!(f.x > -7.0 && f.x < 36.0 && f.y > -34.0 && f.y < 4.0, "{t}: {f}");
            }
            assert!(m.parts.iter().all(|p| p.is_finite()));
        }
        assert!(near > 2.1 && far < 9.0, "{near} to {far} ft apart");
        assert!((90.0..150.0).contains(&round_s()), "{} s", round_s());
    }

    #[test]
    fn mo_is_the_taller_and_john_not_by_much() {
        assert!(tall(MO) > tall(JOHN) + 0.3 && tall(MO) < tall(JOHN) + 0.8);
        assert!(tall(MO) > 5.8 && tall(MO) < 6.6);
    }

    #[test]
    fn nothing_jumps_from_one_moment_to_the_next() {
        let flat = |_: f64, _: f64| 0.0;
        let s = scene(&flat);
        let dt = 1.0 / 60.0;
        let mut was = moment(-dt, &s);
        let mut worst = (0.0, 0.0, 0);
        for k in 0..(round_s() / dt) as usize + 60 {
            let t = k as f64 * dt;
            let m = moment(t, &s);
            for i in 0..2 * PARTS {
                // the far end of the part, which goes the furthest
                let p = DVec3::new(0.0, 3.0, if i % PARTS == HEAD { 14.0 } else { -12.0 });
                let d = (m.parts[i].transform_point3(p) - was.parts[i].transform_point3(p)).length();
                if d > worst.0 {
                    worst = (d, t, i);
                }
            }
            was = m;
        }
        assert!(worst.0 < 0.45, "part {} goes {:.2} ft in a sixtieth of a second at {:.2} s", worst.2, worst.0, worst.1);
    }

    #[test]
    fn a_drawing_is_open_in_the_hands_that_hold_it() {
        let flat = |_: f64, _: f64| 0.0;
        let m = moment(STILL, &scene(&flat));
        assert_eq!(m.sheet.len(), SHEET_CORNERS);
        // each of Mo's hands is at an edge of it, and John's right arm is up and out over the water, to the west
        for i in 0..2 {
            let x = if i == 0 { -GRIP[0] } else { GRIP[0] };
            let hand = m.parts[ARMS + i].transform_point3(DVec3::new(x, GRIP[1], GRIP[2]));
            let near = m.sheet.iter().map(|c| (DVec3::from_array(c.p.map(f64::from)) - hand).length()).fold(f64::MAX, f64::min);
            assert!(near < 0.75, "hand {i} is {near:.2} ft from it");
        }
        let arm = m.parts[PARTS + ARMS];
        let to = arm.transform_point3(DVec3::new(-GRIP[0], GRIP[1], GRIP[2])) - arm.transform_point3(DVec3::ZERO);
        assert!(to.x < -0.8 && to.z > -0.4, "John points {to}");
        // and rolled up while they walk
        let w = moment(20.0, &scene(&flat));
        assert!(w.sheet.is_empty() && w.parts[ROLL].determinant() > 0.0);
    }

    #[test]
    fn a_boot_stays_where_it_is_put() {
        // while they stroll, one of the two boots hardly moves over the ground
        let flat = |_: f64, _: f64| 0.0;
        let s = scene(&flat);
        let boot = |m: &Moment, i: usize| m.parts[LEGS + i].transform_point3(DVec3::new(0.0, 0.0, -14.0));
        let mut slid = Vec::new();
        for k in 0..60 {
            let t = 19.6 + k as f64 / 30.0;
            let (a, b) = (moment(t, &s), moment(t + 1.0 / 30.0, &s));
            // (the one that bears the weight is the one that goes back under it)
            slid.push((0..2).map(|i| (boot(&b, i) - boot(&a, i)).truncate().length() * 30.0).fold(f64::MAX, f64::min));
        }
        let mean = slid.iter().sum::<f64>() / slid.len() as f64;
        assert!(mean < STROLL * 0.5, "{mean:.2} ft/s");
    }

    #[test]
    fn a_pointer_on_one_of_them_finds_them() {
        let flat = |_: f64, _: f64| 0.0;
        let m = moment(STILL, &scene(&flat));
        for who in 0..2 {
            let mid = (m.feet[who] + m.tops[who]) * 0.5;
            // from well to one side of the two, so that neither is behind the other
            let o = mid + DVec3::new(20.0, -45.0, 12.0);
            assert_eq!(met(&m, 1.0, o, (mid - o).normalize(), 100.0, 0.0).map(|f| f.0), Some(who));
        }
        let o = DVec3::new(0.0, -60.0, 4.0);
        assert!(met(&m, 1.0, o, DVec3::new(0.5, 1.0, 0.0).normalize(), 200.0, 0.0).is_none());
    }

    #[test]
    fn they_wave_at_whoever_says_hello_and_stay_dry() {
        let flat = |_: f64, _: f64| 0.0;
        let m = moment(STILL, &Scene { hail: Some((1.0, 1.0, [60.0, -3.0])), ..scene(&flat) });
        for who in 0..2 {
            let face = m.parts[who * PARTS + HEAD].transform_vector3(DVec3::Y).normalize();
            assert!(face.x > 0.95, "{who} looks {face}");
            let arm = m.parts[who * PARTS + ARMS + 1];
            assert!(arm.transform_point3(DVec3::new(GRIP[0], GRIP[1], GRIP[2])).z > arm.transform_point3(DVec3::ZERO).z + 0.8);
        }
        assert!(m.sheet.is_empty());
        let wet = moment(STILL, &Scene { rains: true, ..scene(&flat) });
        assert!(wet.sheet.is_empty() && wet.parts[BROLLY].determinant() > 0.0);
        assert_eq!(m.parts[BROLLY].determinant(), 0.0);
    }

    #[test]
    fn the_mesh_is_whole() {
        let (v, ix) = mesh();
        assert!(ix.len() % 3 == 0 && ix.iter().all(|i| (*i as usize) < v.len()));
        assert!(v.len() < 20_000, "{} corners", v.len());
        for p in 0..ALL_PARTS {
            assert!(v.iter().any(|c| c.part as usize == p), "nothing is on part {p}");
        }
        for c in &v {
            let n = (c.n[0] * c.n[0] + c.n[1] * c.n[1] + c.n[2] * c.n[2]).sqrt();
            assert!((n - 1.0).abs() < 1e-3 && c.p.iter().all(|p| p.is_finite()));
        }
        eprintln!("{} corners, {} triangles", v.len(), ix.len() / 3);
    }
}
