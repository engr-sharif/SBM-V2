//! The wires between the power poles, where the lidar saw them.
//!
//! EA drew poles and no conductors. The site's lidar of January 2024 saw the
//! conductors: in its canopy height model (`data/chm.png`, 1 ft) the way from
//! one pole to the next is a ridge a few feet wide and two or three hundred
//! long, forty feet over open ground, sagging a few feet in the middle. A
//! crown is as long as it is wide; a wire is not, and hangs in one curve.
//!
//! So a span is looked for between every two of EA's poles, and is one only
//! where the model's tops lie on ONE sag from pole to pole (`seen`). The same
//! is looked for along the same ways moved 15, 20 and 25 ft to either side,
//! where there is nothing to find: `--verify` runs that and wants none.
//!
//! What is a wire was taken for trees where the trees were found in these same
//! tops. Those entries are not in this pack's table of trees (`taken`), and
//! neither are the poles.

use crate::trees::ground;
use crate::Grid;
use rayon::prelude::*;
use sbmm_core::standing::{Poles, Wire, ARM_HALF_FT};
use sbmm_core::surface::Surface;
use sbmm_core::trees::Tree;

/// No span is looked for between poles further apart than this, or nearer.
const APART_FT: [f64; 2] = [30.0, 680.0];
/// The first and last feet of a span are the poles' own.
const CLEAR_FT: f64 = 6.0;
/// A wire is at least this high over the ground.
const LEAST_FT: f64 = 16.0;
/// How near one sag the tops have to lie, over how much of the span, with no longer a gap, and how closely.
const NEAR_FT: f64 = 1.5;
const SEEN: f64 = 0.75;
const GAP_FT: usize = 40;
const RMS_FT: f64 = 0.5;
/// How far to the sides the ways are moved to see that nothing is found there.
pub const ASIDE_FT: [f64; 6] = [-25.0, -20.0, -15.0, 15.0, 20.0, 25.0];

/// The lidar's tops: the canopy model over the survey's ground.
pub struct Tops<'a> {
    pub canopy: Surface,
    pub stack: &'a [Grid],
    pub origin: [f64; 2],
}

impl Tops<'_> {
    /// At the model's node nearest a place: how high the top is over the ground there, and its elevation.
    fn at(&self, x: f64, y: f64) -> Option<[f64; 2]> {
        let c = &self.canopy;
        let (i, j) = (((x - c.x0) / c.cell).round(), ((y - c.y0) / c.cell).round());
        if i < 0.0 || j < 0.0 || i >= c.w as f64 || j >= c.h as f64 {
            return None;
        }
        let h = c.z(i as usize, j as usize) as f64;
        let g = h.is_finite().then(|| ground(self.stack, self.origin, c.x0 + i * c.cell, c.y0 + j * c.cell))??;
        Some([h, g + h])
    }
}

/// The way from one pole to another, on the plan.
#[derive(Clone, Copy, Debug)]
struct Way {
    a: [f64; 2],
    /// Along it, and to its right.
    u: [f64; 2],
    v: [f64; 2],
    l: f64,
}

impl Way {
    fn new(a: [f64; 2], b: [f64; 2]) -> Way {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        Way { a, u, v: [u[1], -u[0]], l }
    }
    fn at(&self, t: f64, s: f64) -> [f64; 2] {
        [self.a[0] + self.u[0] * t + self.v[0] * s, self.a[1] + self.u[1] * t + self.v[1] * s]
    }
    /// How far along it a place is, and how far to its right.
    fn of(&self, p: [f64; 2]) -> [f64; 2] {
        let d = [p[0] - self.a[0], p[1] - self.a[1]];
        [d[0] * self.u[0] + d[1] * self.u[1], d[0] * self.v[0] + d[1] * self.v[1]]
    }
}

/// One curve from pole to pole: its elevation at each, and how far it hangs under the straight way in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sag {
    a: f64,
    b: f64,
    down: f64,
}

impl Sag {
    fn at(&self, w: f64) -> f64 {
        self.a + (self.b - self.a) * w - 4.0 * self.down * w * (1.0 - w)
    }
    /// The nearest to these places in the least-squares sense; none where they do not settle it.
    fn through(p: &[[f64; 2]]) -> Option<Sag> {
        let mut m = [[0.0f64; 4]; 3];
        for [w, z] in p {
            let r = [1.0, *w, -4.0 * w * (1.0 - w)];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += r[i] * r[j];
                }
                m[i][3] += r[i] * z;
            }
        }
        for i in 0..3 {
            let k = (i..3).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
            m.swap(i, k);
            if m[i][i].abs() < 1e-9 {
                return None;
            }
            for r in 0..3 {
                if r != i {
                    let f = m[r][i] / m[i][i];
                    for c in i..4 {
                        m[r][c] -= f * m[i][c];
                    }
                }
            }
        }
        let c = [m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]];
        Some(Sag { a: c[0], b: c[0] + c[1], down: c[2] })
    }
}

/// The curve that most of the places `[w, elevation]` lie within `near` of, over poles whose ground is at `g`: tried a
/// foot at a time from poles 22 to 49 ft high and half a foot of sag at a time up to `most`. How many do, and it.
fn commonest(p: &[[f64; 2]], g: [f64; 2], most: f64, near: f64) -> (usize, Sag) {
    let mut best = (0, Sag { a: 0.0, b: 0.0, down: 0.0 });
    for a in 22..50 {
        for b in 22..50 {
            for k in 0..=(most * 2.0) as usize {
                let s = Sag { a: g[0] + a as f64, b: g[1] + b as f64, down: k as f64 * 0.5 };
                let n = p.iter().filter(|[w, z]| (s.at(*w) - z).abs() < near).count();
                if n > best.0 {
                    best = (n, s);
                }
            }
        }
    }
    best
}

/// A span the lidar saw.
#[derive(Clone, Debug)]
pub struct Span {
    /// The two poles, by their places in the list.
    pub poles: [usize; 2],
    way: Way,
    sag: Sag,
    /// How much of the way the tops lie on it, and how near, feet (rms).
    pub seen: f64,
    pub rms: f64,
    /// How wide the band of them is, feet, and how far to the right of the way its middle is, at each pole.
    pub band: f64,
    mid: [f64; 2],
}

impl Span {
    /// The elevation it comes to one of its poles at.
    pub fn end(&self, k: usize) -> f64 {
        [self.sag.a, self.sag.b][k]
    }

    /// Is this one of these spans, or two of them end to end, come upon from beside them? (The strip looked down is
    /// eleven feet wide: two that bend by less than that at the pole between them are in it from end to end.)
    pub fn among(&self, spans: &[Span]) -> bool {
        let on = |w: f64| spans.iter().any(|o| o.has(self.way.at(self.way.l * w, self.mid[0] + (self.mid[1] - self.mid[0]) * w), self.sag.at(w), 6.0));
        (1..10).filter(|k| on(*k as f64 / 10.0)).count() >= 8
    }

    /// Is this place, `z` up, on the wires, or within so many feet beside them?
    fn has(&self, p: [f64; 2], z: f64, beside: f64) -> bool {
        self.holds(p, z, beside, 0.0)
    }

    /// The same wires hung `aside` feet to the right of where they are.
    fn holds(&self, p: [f64; 2], z: f64, beside: f64, aside: f64) -> bool {
        let [t, s] = self.way.of(p);
        let (w, s) = (t / self.way.l, s - aside);
        (0.0..=1.0).contains(&w) && (s - self.mid[0] - (self.mid[1] - self.mid[0]) * w).abs() <= self.band * 0.5 + beside && (z - self.sag.at(w)).abs() <= 2.0
    }
}

/// Is there a span along this way, `aside` feet to its right, over poles whose ground is at `g`?
fn seen(tops: &Tops, poles: [usize; 2], way: Way, g: [f64; 2], aside: f64) -> Option<Span> {
    // the model along it: at every foot, the tops nine feet to either side
    const HALF: i64 = 9;
    let n = (way.l - 2.0 * CLEAR_FT).floor() as usize + 1;
    let rows: Vec<Vec<Option<[f64; 2]>>> = (0..n).map(|i| (-HALF..=HALF).map(|s| { let p = way.at(CLEAR_FT + i as f64, aside + s as f64); tops.at(p[0], p[1]) }).collect()).collect();
    let top: Vec<Option<[f64; 2]>> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| r[4..=14].iter().flatten().filter(|t| t[0] > LEAST_FT).map(|t| t[1]).reduce(f64::max).map(|z| [(CLEAR_FT + i as f64) / way.l, z]))
        .collect();
    let there: Vec<[f64; 2]> = top.iter().flatten().copied().collect();
    if (there.len() as f64) < SEEN * n as f64 {
        return None;
    }
    let (_, mut sag) = commonest(&there, g, 14.0, NEAR_FT);
    for _ in 0..4 {
        let on: Vec<[f64; 2]> = there.iter().filter(|[w, z]| (sag.at(*w) - z).abs() < NEAR_FT).copied().collect();
        sag = Sag::through(&on)?;
    }
    let on = |t: &Option<[f64; 2]>| t.is_some_and(|[w, z]| (sag.at(w) - z).abs() < NEAR_FT);
    let count = top.iter().filter(|t| on(t)).count();
    let share = count as f64 / n as f64;
    let (mut gap, mut run) = (0, 0);
    for t in &top {
        run = if on(t) { 0 } else { run + 1 };
        gap = gap.max(run);
    }
    let rms = (top.iter().filter(|t| on(t)).flatten().map(|[w, z]| (sag.at(*w) - z).powi(2)).sum::<f64>() / count.max(1) as f64).sqrt();
    // a wire does not rise in its middle (a little, short and tight, is the model's own foot of blur)
    if share < SEEN || gap > GAP_FT || rms > RMS_FT || sag.down < -0.7 {
        return None;
    }
    let sag = Sag { down: sag.down.max(0.0), ..sag };
    let on = |t: &Option<[f64; 2]>| t.is_some_and(|[w, z]| (sag.at(w) - z).abs() < NEAR_FT);
    // the band: how far to either side the tops stay on the curve
    let mut edges = [Vec::new(), Vec::new()];
    for (r, t) in rows.iter().zip(&top).filter(|(_, t)| on(t)) {
        let w = t.unwrap()[0];
        let at: Vec<f64> = r.iter().enumerate().filter(|(_, q)| q.is_some_and(|q| (q[1] - sag.at(w)).abs() < 2.0)).map(|(k, _)| k as f64 - HALF as f64).collect();
        if let (Some(lo), Some(hi)) = (at.first(), at.last()) {
            edges[0].push([w, *lo]);
            edges[1].push([w, *hi]);
        }
    }
    let (lo, hi) = (straight(&edges[0])?, straight(&edges[1])?);
    // and it goes to the poles: to within half a crossarm of each
    if (0..2).any(|k| lo[k] > ARM_HALF_FT || hi[k] < -ARM_HALF_FT) {
        return None;
    }
    let mut wide: Vec<f64> = edges[0].iter().zip(&edges[1]).map(|(a, b)| b[1] - a[1]).collect();
    wide.sort_by(f64::total_cmp);
    // (where its middle is, from the way itself: that is `aside` of it further over)
    Some(Span { poles, way, sag, seen: share, rms, band: wide[wide.len() / 2] + 1.0, mid: [aside + (lo[0] + hi[0]) * 0.5, aside + (lo[1] + hi[1]) * 0.5] })
}

/// The straight line through most of these `[w, s]`, at its two ends.
fn straight(p: &[[f64; 2]]) -> Option<[f64; 2]> {
    let mut keep: Vec<[f64; 2]> = p.to_vec();
    let mut line = [0.0; 2];
    for _ in 0..5 {
        let n = keep.len() as f64;
        let (mw, ms) = (keep.iter().map(|q| q[0]).sum::<f64>() / n, keep.iter().map(|q| q[1]).sum::<f64>() / n);
        let (ww, ws) = keep.iter().fold((0.0, 0.0), |a, q| (a.0 + (q[0] - mw).powi(2), a.1 + (q[0] - mw) * (q[1] - ms)));
        if !(ww > 1e-9) {
            return None;
        }
        line = [ms - ws / ww * mw, ms + ws / ww * (1.0 - mw)];
        let off = |q: &[f64; 2]| (line[0] + (line[1] - line[0]) * q[0] - q[1]).abs();
        let mut all: Vec<f64> = p.iter().map(off).collect();
        all.sort_by(f64::total_cmp);
        let most = (all[all.len() / 2] * 1.5).max(1.0);
        keep = p.iter().filter(|q| off(q) <= most).copied().collect();
    }
    Some(line)
}

/// The poles within twelve feet of the way from one to another, between them.
fn between(poles: &Poles, a: usize, b: usize) -> Vec<usize> {
    let way = Way::new(xy(poles, a), xy(poles, b));
    (0..poles.list.len()).filter(|k| *k != a && *k != b && { let [t, s] = way.of(xy(poles, *k)); t > 5.0 && t < way.l - 5.0 && s.abs() < 12.0 }).collect()
}

fn xy(poles: &Poles, k: usize) -> [f64; 2] {
    [poles.list[k].p[0], poles.list[k].p[1]]
}

/// Every two poles a span could join, the nearest first.
fn ways(poles: &Poles) -> Vec<(usize, usize, Way)> {
    let n = poles.list.len();
    let mut all: Vec<_> = (0..n).flat_map(|a| (a + 1..n).map(move |b| (a, b))).map(|(a, b)| (a, b, Way::new(xy(poles, a), xy(poles, b)))).filter(|w| w.2.l > APART_FT[0] && w.2.l < APART_FT[1]).collect();
    all.sort_by(|a, b| a.2.l.total_cmp(&b.2.l).then((a.0, a.1).cmp(&(b.0, b.1))));
    all
}

/// Every span the lidar saw, `aside` feet to the right of where one could be (0 for the spans themselves).
pub fn spans(tops: &Tops, poles: &Poles, aside: f64) -> Vec<Span> {
    let found: Vec<Span> = ways(poles).into_par_iter().filter_map(|(a, b, w)| seen(tops, [a, b], w, [poles.list[a].p[2], poles.list[b].p[2]], aside)).collect();
    // (the way over a pole that already has a span along it is that span, and the next one)
    let mut out: Vec<Span> = Vec::new();
    for s in found {
        let [a, b] = s.poles;
        let part = |k: usize| out.iter().any(|o| [[a, k], [k, a], [b, k], [k, b]].contains(&o.poles));
        if !between(poles, a, b).into_iter().any(part) {
            out.push(s);
        }
    }
    out
}

// ------------------------------------------------------------------ the trees that are none

/// Slender trees in a row between two poles, on one sag: three or more, one for every sixty feet of the way or
/// nearer, crowns no wider than nine feet, each top within two feet of the curve. This is where the model itself does
/// not show the wire well enough to draw it (a single thin one), and where only the table is there to be asked.
fn row(trees: &[Tree], way: Way, g: [f64; 2], aside: f64, not: &[u32]) -> Vec<u32> {
    let on: Vec<(u32, [f64; 2])> = trees
        .iter()
        .filter(|t| t.r <= 9.0 && t.h > 18.0 && t.h < 50.0 && !not.contains(&t.id))
        .filter_map(|t| {
            let [at, s] = way.of([t.x, t.y]);
            (at > CLEAR_FT && at < way.l - CLEAR_FT && (s - aside).abs() <= 4.5).then_some((t.id, [at / way.l, (t.z + t.h) as f64]))
        })
        .collect();
    let enough = |n: usize| n >= 3 && n as f64 * 60.0 >= way.l;
    if !enough(on.len()) {
        return Vec::new();
    }
    let places: Vec<[f64; 2]> = on.iter().map(|o| o.1).collect();
    let (n, sag) = commonest(&places, g, way.l * 0.03, 2.0);
    if !enough(n) {
        return Vec::new();
    }
    on.into_iter().filter(|(_, [w, z])| (sag.at(*w) - z).abs() < 2.0).map(|o| o.0).collect()
}

/// The trees whose top IS a wire the lidar saw: within two feet of the band and of its sag. However wide the crown: it
/// was measured round that top, and what grows under a wire is in it. `aside` moves the wires that far to the right.
pub fn tops_on(trees: &[Tree], spans: &[Span], aside: f64) -> Vec<u32> {
    trees.iter().filter(|t| spans.iter().any(|s| s.holds([t.x, t.y], (t.z + t.h) as f64, 2.0, aside))).map(|t| t.id).collect()
}

/// The table's trees that are wires: those whose top is one the lidar saw, and those in a row on one sag. By their
/// numbers. `trees` stand on their ground.
pub fn taken(trees: &[Tree], poles: &Poles, spans: &[Span]) -> [Vec<u32>; 2] {
    let on = tops_on(trees, spans, 0.0);
    let rows = rows(trees, poles, 0.0, &on);
    [on, rows]
}

/// [`row`] along every way that has no pole between, moved `aside`.
pub fn rows(trees: &[Tree], poles: &Poles, aside: f64, not: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = ways(poles)
        .into_par_iter()
        .filter(|(a, b, _)| between(poles, *a, *b).is_empty())
        .flat_map_iter(|(a, b, w)| row(trees, w, [poles.list[a].p[2], poles.list[b].p[2]], aside, not))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

// ------------------------------------------------------------------ what is drawn

/// The wires as the view draws them. A band four feet wide or more is given its two outer wires; a narrower one, one
/// down its middle. (How many hang between, the model — which is a foot across and closed over small holes — does not
/// say.) Each is at the heights measured, and ends on the poles: on the crossarm where that is where it came to, and
/// on the pole itself where it came in lower.
pub fn hang(poles: &mut Poles, spans: &[Span]) {
    use sbmm_core::standing::{FROM_SITE_LIDAR, HELD_FT};
    for s in spans {
        for (k, z) in [(s.poles[0], s.sag.a), (s.poles[1], s.sag.b)] {
            // the wires are what the lidar's tops at a pole are: the pole is as high as holds the highest of them
            let p = &mut poles.list[k];
            let h = (z - p.p[2] + HELD_FT) as f32;
            if p.from != FROM_SITE_LIDAR || h > p.h {
                (p.h, p.from) = (h, FROM_SITE_LIDAR);
            }
        }
    }
    // a crossarm is square to the wires it carries: to the middle way of them, or to the first where they cancel
    for k in 0..poles.list.len() {
        let of: Vec<&Span> = spans.iter().filter(|s| s.poles.contains(&k)).collect();
        let Some(first) = of.first() else { continue };
        let twice = of.iter().fold([0.0f64; 2], |a, s| { let t = 2.0 * s.way.u[1].atan2(s.way.u[0]); [a[0] + t.cos(), a[1] + t.sin()] });
        let along = if twice[0].hypot(twice[1]) > 0.6 { twice[1].atan2(twice[0]) / 2.0 } else { first.way.u[1].atan2(first.way.u[0]) };
        poles.list[k].turn = along + std::f64::consts::FRAC_PI_2;
    }
    for s in spans {
        let spread = if s.band >= 4.0 { (s.band - 2.0) * 0.5 } else { 0.0 };
        for side in if spread > 0.0 { vec![-1.0, 1.0] } else { vec![0.0] } {
            let end = |k: usize, z: f64, mid: f64| -> [f64; 3] {
                let p = &poles.list[k];
                let arm = [p.turn.cos(), p.turn.sin()];
                let square = arm[0] * s.way.v[0] + arm[1] * s.way.v[1];
                let top = p.p[2] + (p.h as f64) - HELD_FT;
                if (top - z).abs() <= 1.6 && square.abs() > 0.4 {
                    // on the arm, as near to where it was seen as the arm reaches
                    let room = (3.7 - spread).max(0.0);
                    let x = (mid.clamp(-room, room) + side * spread) * square.signum();
                    let out = sbmm_core::standing::ARM_OUT;
                    [p.p[0] + arm[0] * x - arm[1] * out, p.p[1] + arm[1] * x + arm[0] * out, top]
                } else {
                    [p.p[0] + s.way.v[0] * side * 0.5, p.p[1] + s.way.v[1] * side * 0.5, z.min(top)]
                }
            };
            let (a, b) = (end(s.poles[0], s.sag.a, s.mid[0]), end(s.poles[1], s.sag.b, s.mid[1]));
            poles.wires.push(Wire { a, b, down: s.sag.down as f32, poles: [s.poles[0] as u16, s.poles[1] as u16], seen: s.seen as f32, rms: s.rms as f32, band: s.band as f32 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two poles 200 ft apart over level ground, and what a lidar has between them: a wire that sags, or a row of trees.
    fn site(top: impl Fn(f64, f64) -> f64) -> (Surface, Vec<Grid>, Poles) {
        let (w, h) = (260usize, 80usize);
        let canopy = Surface { x0: 0.0, y0: 0.0, cell: 1.0, w, h, zmin: 0.0, zstep: 0.05, v: (0..w * h).map(|k| { let (i, j) = (k % w, h - 1 - k / w); (top(i as f64, j as f64) / 0.05).round() as u16 + 1 }).collect() };
        let grid = Grid { name: "g".into(), ox: 0, oy: 0, cell: 10, w: 30, h: 10, zmin: 100.0, step: 1.0, v: vec![1; 300] };
        (canopy, vec![grid], Poles::stand(&[[30.0, 40.0], [230.0, 40.0]], |_, _| Some(100.0)))
    }
    fn wire(x: f64) -> f64 {
        let w = (x - 30.0) / 200.0;
        40.0 - 4.0 * 4.0 * w * (1.0 - w)
    }

    #[test]
    fn a_wire_is_found_at_the_heights_it_hangs_at_and_nothing_beside_it() {
        let (canopy, stack, mut poles) = site(|x, y| if (38.0..=43.0).contains(&y) && (30.0..=230.0).contains(&x) { wire(x) } else { 0.0 });
        let tops = Tops { canopy, stack: &stack, origin: [0.0, 0.0] };
        let s = spans(&tops, &poles, 0.0);
        assert_eq!(s.len(), 1);
        assert!((s[0].sag.a - 140.0).abs() < 0.05 && (s[0].sag.down - 4.0).abs() < 0.05 && s[0].rms < 0.05 && s[0].seen == 1.0, "{:?}", s[0]);
        assert!(s[0].band == 6.0 && (s[0].mid[0] + 0.5).abs() < 0.1, "{:?}", s[0]);
        assert!(ASIDE_FT.iter().all(|a| spans(&tops, &poles, *a).is_empty()));
        // two wires, four feet apart, on poles as high as holds them, the arms square to them
        hang(&mut poles, &s);
        assert_eq!(poles.wires.len(), 2);
        assert!(poles.list.iter().all(|p| (p.h as f64 - 40.0 - sbmm_core::standing::HELD_FT).abs() < 0.06 && p.turn.cos().abs() < 1e-9));
        assert!((poles.wires[0].a[1] - poles.wires[1].a[1]).abs() - 4.0 < 1e-9);
        // what was taken for a tree in it is a wire; an oak it passes is not
        let t = |id, x: f64, y: f64, h, r| Tree { x, y, z: 100.0, h, r, form: 1, tint: [0; 3], src: 0, id };
        let trees = [t(1, 100.0, 41.0, wire(100.0) as f32, 7.0), t(2, 130.0, 40.0, 55.0, 8.0), t(3, 130.0, 50.0, wire(130.0) as f32, 7.0), t(4, 130.0, 40.0, 30.0, 8.0)];
        assert_eq!(taken(&trees, &poles, &s), [vec![1], vec![]]);
        assert!(ASIDE_FT.iter().all(|a| tops_on(&trees[..2], &s, *a).is_empty()));
    }

    #[test]
    fn a_row_of_trees_is_not_a_wire() {
        // crowns of one height, sixteen feet apart, open ground between
        let (canopy, stack, poles) = site(|x, y| { let d = ((x + 2.0).rem_euclid(16.0) - 8.0).hypot(y - 40.0); if d < 6.0 { 38.0 - d * d * 0.35 } else { 0.0 } });
        assert!(spans(&Tops { canopy, stack: &stack, origin: [0.0, 0.0] }, &poles, 0.0).is_empty());
        // a wire that stops half way is not a span either
        let (canopy, stack, poles) = site(|x, y| if (38.0..=43.0).contains(&y) && (30.0..=150.0).contains(&x) { wire(x) } else { 0.0 });
        assert!(spans(&Tops { canopy, stack: &stack, origin: [0.0, 0.0] }, &poles, 0.0).is_empty());
    }

    #[test]
    fn slender_trees_on_one_sag_are_a_wire_and_two_are_not_enough() {
        let poles = Poles::stand(&[[30.0, 40.0], [230.0, 40.0]], |_, _| Some(100.0));
        let t = |id, x: f64, y: f64, h: f64| Tree { x, y, z: 100.0, h: h as f32, r: 3.0, form: 1, tint: [0; 3], src: 1, id };
        let mut trees = vec![t(1, 60.0, 41.0, wire(60.0)), t(2, 100.0, 39.0, wire(100.0) + 1.0), t(3, 140.0, 42.0, wire(140.0)), t(4, 190.0, 40.0, wire(190.0) - 0.5), t(5, 120.0, 40.0, 22.0)];
        assert_eq!(rows(&trees, &poles, 0.0, &[]), [1, 2, 3, 4]);
        assert!(ASIDE_FT.iter().all(|a| rows(&trees, &poles, *a, &[]).is_empty()));
        trees.remove(0);
        assert_eq!(rows(&trees, &poles, 0.0, &[]), Vec::<u32>::new());
    }
}
