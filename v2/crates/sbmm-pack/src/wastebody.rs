//! The bottom of the waste between the holes: a surface under the ground, how
//! thick the waste over it is, and how far wrong it may be.
//!
//! The POINTS are data/pdi/waste_bottom.json (tools/build_pdi.py): the 79 the
//! waste-bottom memo of June 2026 selected, with its known errors of place put
//! right, and every other hole that logged a native contact. They are DEPTHS:
//! the ground they hang from is the lidar's own, as the view draws it, so a
//! wrong ground elevation in a table is no error here.
//!
//! The MAP is kriging of those depths by the kernel the TEM's base of waste is
//! mapped with (`sbmm_kernels::temwaste`: exponential covariance, a nugget, one
//! drift, its range and nugget chosen by leaving each point out in turn). The
//! drift here is the GROUND'S OWN SHAPE — how far a place stands over the
//! ground around it — because a waste pile is a pile: of the drifts tried
//! (none, elevation, height over an opening of the ground, height over its
//! mean) it left the least error, though not by much.
//!
//! HOW GOOD IT IS is said wherever it is shown: the error of a point left out,
//! beside the error of simply taking the average of the others. It is better
//! than that average and no more than planning-level: the memo's own points
//! disagree by ten and twenty feet within a few steps of each other. So it is
//! mapped only within `REACH` feet of a point, on dry ground of the mine's own
//! (not over the Colony's lots or OU-4 land beside it), and a pit that
//! ended in waste (it says "at least") is not used but is held against it.

use crate::layers::{class, col, num, obj, st, sym, Layer, RefF, J};
use crate::{Grid, R};
use rayon::prelude::*;
use sbmm_core::catalog::{Catalog, Stop, Values};
use sbmm_core::surface::{Listed, Surface};
use sbmm_core::vector::Kind;
use sbmm_kernels::temwaste::{predict, setup, Rec};
use std::path::Path;

pub const SRC: &str = "data/pdi/waste_bottom.json";
pub const LAYER: &str = "invest/waste_bottom";
pub const ERROR: &str = "invest/waste_bottom_error";
const GRID: &str = "r/waste_ft";
const ERROR_GRID: &str = "r/waste_error_ft";
/// The surface as an analysis asks for it by name (`g/surfaces`).
pub const SURFACE: &str = "waste_bottom";
const SUB: &str = "Bottom of the waste (interpolated)";

/// The map's grid, and the grid of the surface under it, feet.
const CELL: f64 = 10.0;
const FINE: f64 = 5.0;
/// How far from a point the map goes.
const REACH: f64 = 300.0;
/// The ground round a place its own height is taken against: the spread of the mean, feet, and how far out it is read.
const ROUND: f64 = 400.0;
const ROUND_FAR: f64 = 1000.0;
/// Two points nearer than this are one (a deep well beside a shallow one says the same thing twice, and each would vouch for the other).
const SAME: f64 = 10.0;
/// The steps the surface's heights are kept in: it is no better than this, and a volume counts no less a difference.
const ZSTEP: f64 = 0.2;
const RANGES: [f64; 6] = [150.0, 300.0, 600.0, 1200.0, 2400.0, 4000.0];
const NUGGETS: [f64; 6] = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9];
const YD3: f64 = 27.0;

/// A point of the source.
#[derive(Clone, Debug)]
pub struct Point {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub ft: f64,
    /// 0 the memo's, 1 a log's or a pit's own, 2 at least this deep.
    pub class: u16,
    pub source: J,
}

/// The map.
pub struct Body {
    pub points: Vec<Point>,
    /// How many places the map is made from (points at one place are one).
    pub n: usize,
    /// The south-west node, and the nodes each way.
    pub x0: f64,
    pub y0: f64,
    pub nx: usize,
    pub ny: usize,
    /// Feet of waste and its standard error, the south row first; NaN off the map.
    pub ft: Vec<f32>,
    pub error: Vec<f32>,
    /// The surface itself.
    pub under: Surface,
    /// Leaving each place out: the error, the bias, the correlation, and the error of the plain average.
    pub rmse: f64,
    pub bias: f64,
    pub r: f64,
    pub plain: f64,
    pub range: f64,
    pub nugget: f64,
    /// What each point would have been from the others.
    pub without: Vec<f64>,
    /// How many of the pits that ended in waste the map puts deeper than they went, of how many on it.
    pub at_least: [usize; 2],
    pub volume_ft3: f64,
    pub area_ft2: f64,
    /// The ground with a foot of waste or more.
    pub waste_ft2: f64,
    pub mean: f64,
    pub max: f64,
}

pub fn points(repo: &Path) -> R<Option<Vec<Point>>> {
    let Some(d) = crate::layers::read(repo, SRC)? else { return Ok(None) };
    let mut out = Vec::new();
    for (list, least) in [("points", false), ("not_reached", true)] {
        for p in d.get(list).arr() {
            let (Some(x), Some(y), Some(ft), Some(id)) = (p.get("x").f(), p.get("y").f(), p.get("ft").f(), p.get("id").s()) else { return Err(format!("{SRC}: a point that is not one")) };
            let class = if least { 2 } else if p.get("from").s() == Some("memo") { 0 } else { 1 };
            out.push(Point { id: id.into(), x, y, ft, class, source: p.clone() });
        }
    }
    Ok(Some(out))
}

/// How high each node stands over the mean of the ground round it: a Gaussian of `ROUND` ft over the nodes that have ground.
fn relief(z: &[f64], nx: usize, ny: usize) -> Vec<f64> {
    let far = (ROUND_FAR / CELL) as i64;
    let w: Vec<f64> = (-far..=far).map(|k| (-0.5 * (k as f64 * CELL / ROUND).powi(2)).exp()).collect();
    let pass = |a: &[f64], w_: &[f64], step: usize, len: usize, at: &(dyn Fn(usize) -> usize + Sync)| -> Vec<f64> {
        (0..nx * ny).into_par_iter().map(|id| {
            let k = at(id) as i64;
            let mut s = 0.0;
            for (q, g) in w_.iter().enumerate() {
                let o = q as i64 - far;
                if k + o >= 0 && k + o < len as i64 {
                    s += g * a[(id as i64 + o * step as i64) as usize];
                }
            }
            s
        }).collect()
    };
    let have: Vec<f64> = z.iter().map(|v| if v.is_nan() { 0.0 } else { 1.0 }).collect();
    let sum: Vec<f64> = z.iter().map(|v| if v.is_nan() { 0.0 } else { *v }).collect();
    let both = |a: &[f64]| { let b = pass(a, &w, 1, nx, &|id| id % nx); pass(&b, &w, nx, ny, &|id| id / nx) };
    let (s, n) = (both(&sum), both(&have));
    (0..nx * ny).map(|i| z[i] - s[i] / n[i]).collect()
}

/// Between four nodes; NaN where any of them is.
fn between(a: &[f64], nx: usize, ny: usize, gx: f64, gy: f64) -> f64 {
    if !(gx >= 0.0 && gy >= 0.0 && gx <= (nx - 1) as f64 && gy <= (ny - 1) as f64) {
        return f64::NAN;
    }
    let (i, j) = ((gx as usize).min(nx - 2), (gy as usize).min(ny - 2));
    let (u, v) = (gx - i as f64, gy - j as f64);
    let k = j * nx + i;
    (a[k] * (1.0 - u) + a[k + 1] * u) * (1.0 - v) + (a[k + nx] * (1.0 - u) + a[k + nx + 1] * u) * v
}

/// EA's water bodies: their outlines.
fn water(repo: &Path) -> R<Vec<Vec<[f64; 2]>>> {
    let Some(d) = crate::layers::read(repo, "data/design_gis.json")? else { return Ok(Vec::new()) };
    Ok(d.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some("water") && f.get("geometry").get("type").s() == Some("Polygon")).filter_map(|f| Some(crate::layers::path(f.get("geometry").get("coordinates").arr().first()?))).collect())
}

pub fn run(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Body>> {
    let Some(points) = points(repo)? else { return Ok(None) };
    let ground = |x: f64, y: f64| crate::trees::ground(stack, origin, x, y);
    // the nodes: those of the map, and as many beyond as the ground round it is read over
    let b = points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)]);
    let snap = |v: f64, up: bool| (if up { (v / CELL).ceil() } else { (v / CELL).floor() }) * CELL;
    let margin = REACH + ROUND_FAR;
    let (wx0, wy0) = (snap(b[0] - margin, false), snap(b[1] - margin, false));
    let (wnx, wny) = (((snap(b[2] + margin, true) - wx0) / CELL) as usize + 1, ((snap(b[3] + margin, true) - wy0) / CELL) as usize + 1);
    let z: Vec<f64> = (0..wnx * wny).into_par_iter().map(|k| ground(wx0 + (k % wnx) as f64 * CELL, wy0 + (k / wnx) as f64 * CELL).unwrap_or(f64::NAN)).collect();
    let rise = relief(&z, wnx, wny);
    let rise_at = |x: f64, y: f64| between(&rise, wnx, wny, (x - wx0) / CELL, (y - wy0) / CELL);
    // the places: points within a few steps of each other are one, at their mean
    let mut places: Vec<(Rec, Vec<usize>)> = Vec::new();
    for (i, p) in points.iter().enumerate().filter(|(_, p)| p.class < 2) {
        match places.iter_mut().find(|q| (q.0.x - p.x).hypot(q.0.y - p.y) < SAME) {
            Some(q) => {
                q.1.push(i);
                let mean = |f: &dyn Fn(&Point) -> f64| q.1.iter().map(|k| f(&points[*k])).sum::<f64>() / q.1.len() as f64;
                (q.0.d, q.0.x, q.0.y) = (mean(&|p| p.ft), mean(&|p| p.x), mean(&|p| p.y));
            }
            None => places.push((Rec { x: p.x, y: p.y, d: p.ft, s: 0.0 }, vec![i])),
        }
    }
    for q in &mut places {
        q.0.s = rise_at(q.0.x, q.0.y);
        if q.0.s.is_nan() {
            return Err(format!("{SRC}: {} has no ground under it", points[q.1[0]].id));
        }
    }
    let recs: Vec<Rec> = places.iter().map(|p| p.0).collect();
    let n = recs.len() as f64;
    let mean = |f: &dyn Fn(&Rec) -> f64| recs.iter().map(f).sum::<f64>() / n;
    // the spread about the straight line on the drift: the sill
    let (ms, md) = (mean(&|r| r.s), mean(&|r| r.d));
    let slope = mean(&|r| (r.s - ms) * (r.d - md)) / mean(&|r| (r.s - ms).powi(2));
    let sill = mean(&|r| (r.d - md - slope * (r.s - ms)).powi(2));
    let score = |pred: &[f64]| (pred.iter().zip(&recs).map(|(p, r)| (p.max(0.0) - r.d).powi(2)).sum::<f64>() / n).sqrt();
    let mut best: Option<(f64, f64, f64, Vec<f64>)> = None;
    for range in RANGES {
        for nugget in NUGGETS {
            let Some(s) = setup(recs.clone(), 2, sill, nugget * sill, range) else { continue };
            let pred = s.without_each();
            let e = score(&pred);
            if best.as_ref().is_none_or(|b| e < b.0 - 1e-9) {
                best = Some((e, range, nugget, pred));
            }
        }
    }
    let (rmse, range, nugget, pred) = best.ok_or(format!("{SRC}: no map of these points could be solved"))?;
    let pred: Vec<f64> = pred.iter().map(|p| p.max(0.0)).collect();
    let plain = (recs.iter().map(|r| ((md * n - r.d) / (n - 1.0) - r.d).powi(2)).sum::<f64>() / n).sqrt();
    let mp = pred.iter().sum::<f64>() / n;
    let r = pred.iter().zip(&recs).map(|(p, q)| (p - mp) * (q.d - md)).sum::<f64>() / (pred.iter().map(|p| (p - mp).powi(2)).sum::<f64>() * recs.iter().map(|q| (q.d - md).powi(2)).sum::<f64>()).sqrt();
    let mut without = vec![f64::NAN; points.len()];
    for (q, p) in places.iter().zip(&pred) {
        q.1.iter().for_each(|k| without[*k] = *p);
    }
    // the map: within reach of a point, where there is ground and no open water, and on the mine's own ground: every
    // point is, and what is said of the waste is not carried onto the Colony's lots or OU-4 land beside it
    let wet = water(repo)?;
    let theirs = crate::layers::lots_of(repo);
    let edge = (ROUND_FAR / CELL) as usize;
    let (nx, ny) = (wnx - 2 * edge, wny - 2 * edge);
    let (x0, y0) = (wx0 + edge as f64 * CELL, wy0 + edge as f64 * CELL);
    let cells: Vec<(f32, f32)> = (0..ny).into_par_iter().flat_map_iter(|j| {
        let mut s = setup(recs.clone(), 2, sill, nugget * sill, range).expect("solved above");
        let (recs, wet, z, rise, theirs) = (&recs, &wet, &z, &rise, &theirs);
        (0..nx).map(move |i| {
            let (x, y, k) = (x0 + i as f64 * CELL, y0 + j as f64 * CELL, (j + edge) * wnx + i + edge);
            if z[k].is_nan() || !recs.iter().any(|r| (r.x - x).hypot(r.y - y) <= REACH) || wet.iter().any(|w| crate::layers::in_ring(w, x, y)) || theirs(x, y).is_some() {
                return (f32::NAN, f32::NAN);
            }
            let (d, e) = predict(&mut s, x, y, rise[k]);
            (d.max(0.0) as f32, e as f32)
        }).collect::<Vec<_>>()
    }).collect();
    let (ft, error): (Vec<f32>, Vec<f32>) = cells.into_iter().unzip();
    let on: Vec<f64> = ft.iter().filter(|v| !v.is_nan()).map(|v| *v as f64).collect();
    if on.is_empty() {
        return Err(format!("{SRC}: the map is empty"));
    }
    let wide: Vec<f64> = ft.iter().map(|v| *v as f64).collect();
    let ft_at = |x: f64, y: f64| between(&wide, nx, ny, (x - x0) / CELL, (y - y0) / CELL);
    let least: Vec<bool> = points.iter().filter(|p| p.class == 2).map(|p| (ft_at(p.x, p.y), p.ft)).filter(|v| !v.0.is_nan()).map(|v| v.0 >= v.1).collect();
    // the surface: the ground of a finer grid, less the waste between the map's own nodes
    let half = (CELL / FINE) as usize;
    let (fx, fy) = ((nx - 1) * half + 1, (ny - 1) * half + 1);
    let heights: Vec<f64> = (0..fx * fy).into_par_iter().map(|k| {
        let (x, y) = (x0 + (k % fx) as f64 * FINE, y0 + (k / fx) as f64 * FINE);
        ground(x, y).map_or(f64::NAN, |g| g - ft_at(x, y))
    }).collect();
    let zmin = (heights.iter().copied().filter(|v| !v.is_nan()).fold(f64::MAX, f64::min) - 1.0).floor();
    let mut v = vec![0u16; fx * fy];
    for j in 0..fy {
        for i in 0..fx {
            let h = heights[j * fx + i];
            if !h.is_nan() {
                v[(fy - 1 - j) * fx + i] = 1 + ((h - zmin) / ZSTEP).round() as u16;
            }
        }
    }
    let a = CELL * CELL;
    Ok(Some(Body {
        n: recs.len(), x0, y0, nx, ny,
        under: Surface { x0, y0, cell: FINE, w: fx, h: fy, zmin, zstep: ZSTEP, v },
        rmse, bias: mp - md, r, plain, range, nugget, without,
        at_least: [least.iter().filter(|b| **b).count(), least.len()],
        volume_ft3: on.iter().sum::<f64>() * a,
        area_ft2: on.len() as f64 * a,
        waste_ft2: on.iter().filter(|v| **v >= 1.0).count() as f64 * a,
        mean: on.iter().sum::<f64>() / on.len() as f64,
        max: on.iter().copied().fold(0.0, f64::max),
        points, ft, error,
    }))
}

impl Body {
    fn values(&self, key: &str, hi: f64, unit: &str, ramp: &[&str], faint: bool) -> Values {
        let h = CELL * 0.5;
        let stops = ramp.iter().enumerate().map(|(i, c)| Stop { at: hi * i as f64 / (ramp.len() - 1) as f64, color: if i == 0 && faint { format!("{c}66") } else { (*c).into() } }).collect();
        Values {
            chunk: key.into(), rect: [self.x0 - h, self.y0 - h, self.x0 + (self.nx - 1) as f64 * CELL + h, self.y0 + (self.ny - 1) as f64 * CELL + h], size: [self.nx as u32, self.ny as u32],
            lo: 0.0, hi, log: false, unit: unit.into(), stops, names: Vec::new(), least: false,
        }
    }
    pub fn thickness(&self) -> Values {
        self.values(GRID, (self.max / 5.0).ceil() * 5.0, "ft of waste over it", &sbmm_compute::tem::RAMP_T, true)
    }
    pub fn doubt(&self) -> Values {
        let most = self.error.iter().filter(|v| !v.is_nan()).fold(0.0f32, |a, v| a.max(*v)) as f64;
        self.values(ERROR_GRID, (most / 5.0).ceil() * 5.0, "ft, standard error of the waste's thickness", &sbmm_compute::tem::RAMP_E, false)
    }
    /// The grid's steps, the north row first.
    fn steps(&self, v: &Values, a: &[f32]) -> Vec<u8> {
        (0..self.ny).rev().flat_map(|j| a[j * self.nx..(j + 1) * self.nx].iter().map(|c| v.step_of(*c as f64))).collect()
    }
    pub fn listed(&self) -> Listed {
        let s = &self.under;
        Listed {
            id: SURFACE.into(), label: "Bottom of waste (interpolated)".into(), chunk: format!("g/surf_{SURFACE}"),
            bbox: [s.x0, s.y0, s.x0 + (s.w - 1) as f64 * s.cell, s.y0 + (s.h - 1) as f64 * s.cell],
            note: format!("interpolated from {} points, ±{:.0} ft at a point left out", self.n, self.rmse),
            short: "bottom of waste (interpolated)".into(), asked: true, check: false, ours: true,
        }
    }
    /// What the layer says of itself.
    pub fn said(&self) -> String {
        let memo = self.points.iter().filter(|p| p.class == 0).count();
        let own = self.points.iter().filter(|p| p.class == 1).count();
        format!(
            "Interpolated, planning-level: ±{:.1} ft at a point left out, against ±{:.1} ft for the plain average of the others (r = {:.2}, bias {:+.1} ft). From {} places: {memo} points of the June 2026 waste-bottom memo, its known errors of position put right, and {own} logged native contacts of 2025. {} yd³ of waste under the {:.0} ac mapped ({:.0} ac of it a foot thick or more), {:.0} ft on the mean and {:.0} ft at the deepest. Mapped within {REACH} ft of a point, open water, the Colony and OU-4 left out; kriged with the height of the ground over its surroundings as the drift (range {:.0} ft, nugget {:.0} %). Of {} pits on it that ended in waste, {} are where the map is at least as deep.",
            self.rmse, self.plain, self.r, self.bias, self.n, sbmm_compute::two_figures(self.volume_ft3 / YD3), self.area_ft2 / 43560.0, self.waste_ft2 / 43560.0, self.mean, self.max, self.range, self.nugget * 100.0, self.at_least[1], self.at_least[0],
        )
    }
}

fn row(b: &Body, i: usize, ground: Option<f64>) -> J {
    let p = &b.points[i];
    let s = &p.source;
    let one = |v: f64| num((v * 10.0).round() / 10.0);
    let mut r: Vec<(&str, J)> = Vec::new();
    match p.class {
        2 => r.push(("waste", st(&format!("at least {} ft: the pit ended in it", sbmm_core::layer::js_num(p.ft))))),
        _ => r.push(("bottom_of_waste_ft", num(p.ft))),
    }
    r.push(("by", st(match (p.class, s.get("from").s()) {
        (0, _) => "selected by the waste-bottom memo of June 2026",
        (2, _) => "Table 3-1: native soil not reached",
        (_, Some("pit")) => "Table 3-1's native contact",
        _ => "the logger's native contact",
    })));
    r.push(("hole", s.get("hole").clone()));
    if p.class == 0 {
        // what each line of evidence said, as the memo has it
        for (k, name) in [("lithology_ft", "by_lithology_ft"), ("ph_ft", "by_paste_pH_ft"), ("mercury_ft", "by_mercury_ft"), ("arsenic_ft", "by_arsenic_ft")] {
            if s.get(k).f().is_some() {
                r.push((name, s.get(k).clone()));
            }
        }
    }
    if let (Some(g), true) = (ground, p.class < 2) {
        r.push(("elevation_ft", one(g - p.ft)));
    }
    if !b.without[i].is_nan() {
        r.push(("mapped_without_it_ft", one(b.without[i])));
    }
    if s.get("note").s().is_some() {
        r.push(("position", s.get("note").clone()));
    }
    obj(r)
}

/// The two layers: the thickness, with the points it is from; and its standard error.
pub fn build(b: &Body, ground: &dyn Fn(f64, f64) -> Option<f64>) -> Vec<Layer> {
    let dot = |c: &str, shape: &str| sym(shape, 8.0, col(c, 1.0), Some("#0D1215".into()));
    let classes = vec![class("the June 2026 memo's", None, None, dot("#F3C06B", "circle")), class("a 2025 hole's own contact", None, None, dot("#7FC77A", "circle")), class("at least this deep", None, None, dot("#E0733F", "triangle"))];
    let mut l = Layer::new(LAYER, Some(SUB), "Bottom of waste (interpolated)", false, classes, Some(b.said()));
    for (i, p) in b.points.iter().enumerate() {
        l.point(p.class, &p.id, [p.x, p.y], row(b, i, ground(p.x, p.y)));
    }
    let v = b.thickness();
    l.picture = Some(v.encode(&b.steps(&v, &b.ft)));
    l.decl.values = Some(v);
    l.decl.opacity = Some(0.8);
    l.decl.under = Some(format!("g/surf_{SURFACE}"));
    l.more.push((format!("g/surf_{SURFACE}"), b.under.encode()));
    let v = b.doubt();
    let mut e = Layer::new(ERROR, Some(SUB), "Its standard error", false, vec![class("", None, Some(col(&v.stops[3].color, 1.0)), None)], Some(format!("How far wrong the thickness of the waste may be, one standard error, by the kriging itself: least beside a point, most far from one. {}", b.said())));
    e.picture = Some(v.encode(&b.steps(&v, &b.error)));
    e.decl.values = Some(v);
    e.decl.opacity = Some(0.8);
    vec![l, e]
}

/// Both layers for the pack, and the surface to be listed with the rest.
pub fn layers(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<(Vec<Layer>, Option<Listed>)> {
    let t = std::time::Instant::now();
    let Some(b) = run(repo, stack, origin)? else {
        println!("layers: no {SRC}: no bottom of the waste");
        return Ok((Vec::new(), None));
    };
    let l = build(&b, &|x, y| crate::trees::ground(stack, origin, x, y));
    println!("layers: bottom of waste: {} [{} x {} at {CELL} ft, {} bytes; the surface {} x {} at {FINE} ft, {} bytes; {:.1} s]", b.said(), b.nx, b.ny, l[0].picture.as_ref().map_or(0, Vec::len), b.under.w, b.under.h, l[0].more[0].1.len(), t.elapsed().as_secs_f64());
    Ok((l, Some(b.listed())))
}

/// The points as the verifier reads them, by its own code.
pub fn refs(repo: &Path) -> Vec<(String, Vec<RefF>)> {
    let Some(d) = std::fs::read_to_string(repo.join(SRC)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return Vec::new() };
    let of = |list: &str| d[list].as_array().cloned().unwrap_or_default();
    let point = |p: &serde_json::Value, class: u16| RefF::new(Kind::Point, class, p["id"].as_str().unwrap_or("").into(), vec![(vec![[p["x"].as_f64()?, p["y"].as_f64()?]], false)]);
    let mut out: Vec<RefF> = of("points").iter().filter_map(|p| point(p, (p["from"] != "memo") as u16)).collect();
    out.extend(of("not_reached").iter().filter_map(|p| point(p, 2)));
    vec![(LAYER.into(), out), (ERROR.into(), Vec::new())]
}

/// The map made again, and what it must be.
pub struct Check {
    b: Body,
    built: Vec<Layer>,
}

/// The map of the points as they are, recorded here: a change of the points is a change of these, on purpose.
const REC: (usize, f64, f64, f64) = (111, 8.80, 11.53, 3_471_061.0);

impl Check {
    pub fn new(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Check>> {
        let Some(b) = run(repo, stack, origin)? else { return Ok(None) };
        let built = build(&b, &|x, y| crate::trees::ground(stack, origin, x, y));
        Ok(Some(Check { b, built }))
    }
    pub fn valued(&self, id: &str, v: &Values, bytes: &[u8]) -> Option<bool> {
        let l = self.built.iter().find(|l| l.decl.id == id)?;
        Some(l.decl.values.as_ref() == Some(v) && l.picture.as_deref() == Some(bytes))
    }
    pub fn check(&self, stack: &[Grid], origin: [f64; 2], file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<bool> {
        let b = &self.b;
        println!("\nthe bottom of the waste, mapped again");
        let mut ok = true;
        let mut line = |said: String, good: bool| {
            println!("  {}  {said}", if good { "ok  " } else { "FAIL" });
            ok &= good;
        };
        let (n, rmse, plain, vol) = REC;
        line(format!("{} places; a point left out is {:.2} ft wrong, the plain average {:.2} (recorded {n}, {rmse}, {plain}); bias {:+.2} ft", b.n, b.rmse, b.plain, b.bias), b.n == n && (b.rmse - rmse).abs() < 0.02 && (b.plain - plain).abs() < 0.02);
        line(format!("it is better than the average: {:.0} % less error", 100.0 * (1.0 - b.rmse / b.plain)), b.rmse < 0.85 * b.plain);
        line(format!("{:.0} yd3 over {:.1} ac (recorded {vol:.0})", b.volume_ft3 / YD3, b.area_ft2 / 43560.0), (b.volume_ft3 / YD3 / vol - 1.0).abs() < 0.005);
        // the surface in the pack is the ground less the thickness, and its volume by the kernel the page asks is the map's own
        let under = Surface::decode(&file(&format!("g/surf_{SURFACE}"))?).map_err(|e| format!("{SURFACE}: {e}"))?;
        let mut worst = 0.0f64;
        for j in 0..b.ny {
            for i in 0..b.nx {
                let (x, y, f) = (b.x0 + i as f64 * CELL, b.y0 + j as f64 * CELL, b.ft[j * b.nx + i] as f64);
                let h = under.z(i * (CELL / FINE) as usize, j * (CELL / FINE) as usize) as f64;
                if let (Some(g), false, false) = (crate::trees::ground(stack, origin, x, y), f.is_nan(), h.is_nan()) {
                    worst = worst.max((g - f - h).abs());
                }
            }
        }
        line(format!("the surface is the ground less the thickness, to {worst:.3} ft"), under == b.under && worst <= ZSTEP * 0.5 + 0.01);
        let grids = crate::kernel_stack(stack, origin);
        let bb = b.listed().bbox;
        let (x0, y0, nx, ny, z) = under.window(bb).ok_or("the surface has no window")?;
        let zstep = stack.iter().map(|g| g.step).fold(0.0, f64::max);
        let r = sbmm_kernels::isopach(&sbmm_kernels::IsopachJob::new(sbmm_kernels::DesignRaster { x0, y0, cell: FINE, nx, ny, z: &z }, &grids, ZSTEP, zstep));
        let (cut, fill) = (r.cut_ft3 / YD3, r.fill_ft3 / YD3);
        line(format!("an area's volume against it, over all of it: {cut:.0} yd3 of waste and {fill:.0} below, the map {:.0}", b.volume_ft3 / YD3), (cut / (b.volume_ft3 / YD3) - 1.0).abs() < 0.03 && fill < 0.01 * cut);
        for l in &self.built {
            let d = cat.layers.iter().find(|d| d.id == l.decl.id);
            line(format!("{}: off at first open, and says how good it is", l.decl.id), d.is_some_and(|d| !d.on && d.provenance == l.decl.provenance && d.under == l.decl.under && d.provenance.as_deref().is_some_and(|p| p.contains("Interpolated, planning-level"))));
        }
        Ok(ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mound_stands_over_the_ground_round_it_and_a_gap_in_the_ground_is_not_a_hole() {
        let (nx, ny) = (260, 240);
        let mut z: Vec<f64> = (0..nx * ny).map(|k| { let (i, j) = ((k % nx) as f64 - 130.0, (k / nx) as f64 - 120.0); 1300.0 + 30.0 * (-(i * i + j * j) / 200.0).exp() }).collect();
        let r = relief(&z, nx, ny);
        let mid = 120 * nx + 130;
        assert!(r[mid] > 25.0 && r[mid] < 30.0, "{}", r[mid]);
        assert!(r[60 * nx + 60].abs() < 1.0);
        // nodes with no ground are not read as ground at zero
        for k in 0..nx * 40 {
            z[k] = f64::NAN;
        }
        let g = relief(&z, nx, ny);
        assert!((g[mid] - r[mid]).abs() < 0.5 && g[0].is_nan());
    }

    #[test]
    fn between_nodes_is_bilinear_and_nothing_off_them() {
        let a = [0.0, 10.0, 20.0, 30.0];
        assert_eq!(between(&a, 2, 2, 0.5, 0.5), 15.0);
        assert_eq!(between(&a, 2, 2, 1.0, 1.0), 30.0);
        assert!(between(&a, 2, 2, 1.01, 0.0).is_nan() && between(&a, 2, 2, -0.01, 0.0).is_nan());
        assert!(between(&[0.0, f64::NAN, 1.0, 1.0], 2, 2, 0.5, 0.5).is_nan());
    }
}
