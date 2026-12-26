//! The water table: a surface through the water standing in the site's shallow
//! wells on one round of readings.
//!
//! Not a port: the current app has no such surface. Three parts, each its own
//! function, all plain arithmetic:
//!
//! * [`unit`] and [`choose`] — WHICH wells belong to one surface. A well
//!   measures the water table where its screen is at it; a screen far below
//!   the water in its casing measures the pressure down there, which is
//!   another thing. So: the shallow unit is the wells whose screen begins no
//!   more than [`DEEP_FT`] below the water usually standing in them (on this
//!   site nothing lies between 23 and 37 ft: the wells fall into two groups).
//!   On a round, a reading is used unless the water is at the foot of the
//!   screen or under it (what stands in a sump is not the water table), unless
//!   a shallower screen of the same nest is read too, or unless a deeper
//!   screen of the nest stands far lower (the shallow water is then perched).
//! * [`surface`] — ordinary kriging of the levels: exponential covariance, one
//!   range and one nugget for every round ([`RANGE_FT`], [`NUGGET`]: near the
//!   least pooled leave-one-out error over all the rounds, which is flat about
//!   there). It is worked out everywhere on the grid and says how far each
//!   node is from a well and whether it is inside the wells' hull and a margin
//!   round it: what lies outside is not to be drawn.
//! * [`leave_one_out`] — each well in turn left out and read from the rest: the
//!   error of the surface where there is no well, said in feet.

use crate::geom::hypot;
use crate::temwaste::invert;

/// A screen that begins further than this below the water in the casing measures a depth, not the water table, feet.
pub const DEEP_FT: f64 = 25.0;
/// Wells this near one another are one nest, feet.
pub const NEST_FT: f64 = 25.0;
/// Water within this of the foot of the screen is what stands in the sump, feet.
pub const SUMP_FT: f64 = 1.0;
/// Water that stands this much over a deeper screen of its own nest is perched, feet.
pub const PERCHED_FT: f64 = 20.0;
/// The covariance: its range, feet, and the share of the variance that is each well's own.
pub const RANGE_FT: f64 = 9600.0;
pub const NUGGET: f64 = 0.01;
/// How far past the wells' hull the surface is drawn, feet.
pub const MARGIN_FT: f64 = 200.0;
/// A round is drawn with at least this many wells.
pub const LEAST: usize = 25;

/// A well: where it is, and its screen as elevations (none where it is not recorded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Well {
    pub x: f64,
    pub y: f64,
    pub top: Option<f64>,
    pub foot: Option<f64>,
}

/// Why a well's reading is not one the surface is held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    /// Its screen is not recorded.
    NoScreen,
    /// Its screen begins this far below the water usually in it, feet.
    Deep(f64),
    /// The water is at the foot of its screen, or under it.
    Sump,
    /// A shallower screen of its nest is read: that well.
    Nested(usize),
    /// A deeper screen of its nest stands this far lower, feet: that well.
    Perched(usize, f64),
}

/// Which wells are the shallow unit: for each, `None` when it is, or why not. `usual` is the median of the levels
/// read in each well over the years (none: never read).
pub fn unit(wells: &[Well], usual: &[Option<f64>]) -> Vec<Option<Out>> {
    wells
        .iter()
        .zip(usual)
        .map(|(w, u)| match (w.top, w.foot, u) {
            (Some(top), Some(_), Some(z)) if z - top > DEEP_FT => Some(Out::Deep(z - top)),
            (Some(_), Some(_), Some(_)) => None,
            _ => Some(Out::NoScreen),
        })
        .collect()
}

/// The readings of a round the surface is held to: `level` is what was read in each well (none: not read, or dry).
/// Answers, for each well that was read, `None` when it is used or why it is not; `None` outside for one not read.
pub fn choose(wells: &[Well], unit: &[Option<Out>], level: &[Option<f64>]) -> Vec<Option<Option<Out>>> {
    let n = wells.len();
    let mut out: Vec<Option<Option<Out>>> = (0..n)
        .map(|i| {
            let z = level[i]?;
            Some(unit[i].or_else(|| (z < wells[i].foot.unwrap_or(f64::NEG_INFINITY) + SUMP_FT).then_some(Out::Sump)))
        })
        .collect();
    let used = |out: &[Option<Option<Out>>], i: usize| out[i] == Some(None);
    let nest = |i: usize, j: usize| i != j && hypot(wells[i].x - wells[j].x, wells[i].y - wells[j].y) <= NEST_FT;
    let over = |i: usize, j: usize| wells[i].top > wells[j].top;   // i's screen begins above j's
    // perched first: then the deeper screen is the nest's shallowest that is read
    let standing = out.clone();
    for i in (0..n).filter(|&i| used(&standing, i)) {
        let low = (0..n).filter(|&j| used(&standing, j) && nest(i, j) && over(i, j)).map(|j| (j, level[i].unwrap() - level[j].unwrap())).filter(|t| t.1 > PERCHED_FT).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((j, d)) = low {
            out[i] = Some(Some(Out::Perched(j, d)));
        }
    }
    let standing = out.clone();
    for i in (0..n).filter(|&i| used(&standing, i)) {
        if let Some(j) = (0..n).filter(|&j| used(&standing, j) && nest(i, j) && over(j, i)).max_by(|a, b| wells[*a].top.unwrap().total_cmp(&wells[*b].top.unwrap())) {
            out[i] = Some(Some(Out::Nested(j)));
        }
    }
    out
}

/// A level the surface is held to: a well's, or a body of open water's where that was surveyed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// The lattice it is worked out on: its south-west node, its spacing, its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
}

/// The surface: the south row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// The water's elevation at each node, feet: everywhere on the lattice.
    pub z: Vec<f32>,
    /// How far each node is from the nearest well, feet.
    pub near: Vec<f32>,
    /// Whether it is inside the wells' hull or within the margin of it.
    pub inside: Vec<bool>,
}

fn cov(h: f64) -> f64 {
    if h < 1e-6 { 1.0 } else { (1.0 - NUGGET) * (-3.0 * h / RANGE_FT).exp() }
}

/// The kriging system of the held points, inverted: the covariances bordered by ones (the mean is not known).
fn system(p: &[Held]) -> Option<Vec<f64>> {
    let (n, k) = (p.len(), p.len() + 1);
    let mut a = vec![0.0; k * k];
    for i in 0..n {
        for j in 0..n {
            a[i * k + j] = if i == j { 1.0 } else { cov(hypot(p[i].x - p[j].x, p[i].y - p[j].y).max(1e-3)) };
        }
        a[i * k + n] = 1.0;
        a[n * k + i] = 1.0;
    }
    invert(&a, k)
}

/// The convex hull of points, anticlockwise (Andrew's two chains).
pub fn hull(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut s = p.to_vec();
    s.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    s.dedup();
    if s.len() < 3 {
        return s;
    }
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let chain = |it: &mut dyn Iterator<Item = [f64; 2]>| {
        let mut h: Vec<[f64; 2]> = Vec::new();
        for q in it {
            while h.len() >= 2 && turn(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut low = chain(&mut s.iter().copied());
    low.extend(chain(&mut s.iter().rev().copied()));
    low
}

/// How far a point is outside a convex ring (anticlockwise), feet; 0 inside it.
fn outside(h: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let m = h.len();
    if m == 0 {
        return f64::INFINITY;
    }
    let mut inside = m >= 3;
    let mut near = f64::INFINITY;
    for k in 0..m {
        let (a, b) = (h[k], h[(k + 1) % m]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        inside &= dx * (y - a[1]) - dy * (x - a[0]) >= 0.0;
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        near = near.min(hypot(x - a[0] - t * dx, y - a[1] - t * dy));
    }
    if inside { 0.0 } else { near }
}

/// The surface through the held levels. `wells` is how many of `held`, from the first, are wells: the hull and the
/// distances are theirs alone (open water says how high it stands, not how well the ground about it is known).
/// `None` for fewer than four levels, or a system with no answer.
pub fn surface(held: &[Held], wells: usize, at: Lattice, margin: f64) -> Option<Table> {
    if held.len() < 4 || wells < 3 || wells > held.len() {
        return None;
    }
    let ai = system(held)?;
    let (n, k) = (held.len(), held.len() + 1);
    // the same weights for every node: the levels taken through the inverse once
    let mean = held.iter().map(|h| h.z).sum::<f64>() / n as f64;
    let w: Vec<f64> = (0..k).map(|r| (0..n).map(|c| ai[r * k + c] * (held[c].z - mean)).sum()).collect();
    let ring = hull(&held[..wells].iter().map(|h| [h.x, h.y]).collect::<Vec<_>>());
    let nn = at.nx * at.ny;
    let mut t = Table { z: Vec::with_capacity(nn), near: Vec::with_capacity(nn), inside: Vec::with_capacity(nn) };
    for j in 0..at.ny {
        let y = at.y0 + j as f64 * at.cell;
        for i in 0..at.nx {
            let x = at.x0 + i as f64 * at.cell;
            let (mut z, mut near) = (mean + w[n], f64::INFINITY);
            for (c, h) in held.iter().enumerate() {
                let d = hypot(h.x - x, h.y - y);
                // (a node that falls on a well is read as the ones beside it are: the nugget is the well's own, not the ground's)
                z += w[c] * cov(d.max(1e-3));
                if c < wells {
                    near = near.min(d);
                }
            }
            t.z.push(z as f32);
            t.near.push(near as f32);
            t.inside.push(outside(&ring, x, y) <= margin);
        }
    }
    Some(t)
}

/// Each well read from the others: what the surface would say there less what the well says, feet, in the wells' order.
/// (Taken from the one inverse: leaving a point out of a kriging system is a ratio of its terms.)
pub fn leave_one_out(held: &[Held], wells: usize) -> Option<Vec<f64>> {
    let ai = system(held)?;
    let (n, k) = (held.len(), held.len() + 1);
    let mean = held.iter().map(|h| h.z).sum::<f64>() / n as f64;
    Some((0..wells.min(n)).map(|i| -(0..n).map(|c| ai[i * k + c] * (held[c].z - mean)).sum::<f64>() / ai[i * k + i]).collect())
}

/// The error of a surface in three numbers: half the wells are read from the others within the first, nine in ten
/// within the second; the third is the root of the mean square.
pub fn error(loo: &[f64]) -> Option<[f64; 3]> {
    if loo.is_empty() {
        return None;
    }
    let mut a: Vec<f64> = loo.iter().map(|e| e.abs()).collect();
    a.sort_by(f64::total_cmp);
    let at = |q: f64| {
        let t = q * (a.len() - 1) as f64;
        let i = t.floor() as usize;
        a[i] + (a[(i + 1).min(a.len() - 1)] - a[i]) * (t - i as f64)
    };
    Some([at(0.5), at(0.9), (loo.iter().map(|e| e * e).sum::<f64>() / loo.len() as f64).sqrt()])
}

/// The median of numbers; none of none.
pub fn median(v: &[f64]) -> Option<f64> {
    let mut a = v.to_vec();
    a.sort_by(f64::total_cmp);
    match a.len() {
        0 => None,
        n if n % 2 == 1 => Some(a[n / 2]),
        n => Some((a[n / 2 - 1] + a[n / 2]) / 2.0),
    }
}
