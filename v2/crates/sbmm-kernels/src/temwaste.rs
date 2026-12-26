//! `temwaste` — v38, the base of the waste (`temWasteJob` and its helpers in
//! `js/compute.js`).
//!
//! The logged native contact of the 2025 borings kriged over the survey:
//! exponential covariance with a nugget, either ordinary kriging from the
//! borings alone or kriging with an external drift `d = a + b·s`, where `s`
//! is the TEM's own reading of a base — the depth of the steepest drop in
//! log10 resistivity within the top `breakFt`. Range and nugget share are
//! chosen by leave-one-out over the holes inside the survey, for both models;
//! the plain average of the other holes is reported beside them as the floor
//! any map must beat, and "auto" keeps the simpler map unless the TEM cuts
//! the error by `gain`. Then the standard error, and new borings where it is
//! largest, `spacing` apart.
//!
//! The JavaScript is the reference, corners included: the Gauss–Jordan
//! inverse with its 1e-10 pivot, the `1e-12` tie on the leave-one-out error,
//! every `Float32Array` store and V8's own `Math.exp` and `Math.hypot`.

// The JavaScript's `!(a > b)` tests are true for NaN, and that is part of
// what they mean, so they stay as written.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geom::{hypot, js_exp, js_pow};
use crate::js_round;
use crate::tem::{at, err, js_max, js_min, TemError, TemModel};

/// One logged contact (`job.holes[i]`); `d` NaN is a hole with no contact.
#[derive(Clone, Debug, PartialEq)]
pub struct WasteHole { pub id: String, pub x: f64, pub y: f64, pub d: f64 }

/// Which map is asked for (`job.method`; anything else is `"auto"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WasteMethod { #[default] Auto, Borings, Tem }

impl WasteMethod {
    /// The name the JavaScript uses.
    pub fn as_str(self) -> &'static str {
        match self { WasteMethod::Auto => "auto", WasteMethod::Borings => "borings", WasteMethod::Tem => "tem" }
    }
}

/// The `temwaste` job. A number outside its range means "the default", as
/// the JavaScript's tests do; [`TemWasteJob::new`] fills the defaults.
#[derive(Clone, Debug)]
pub struct TemWasteJob<'a> {
    /// The model: `nx, ny, dx, x0, y0, nl, mask, log, top_ft, bot_ft` (the
    /// ground is not read).
    pub model: TemModel<'a>,
    pub holes: Vec<WasteHole>,
    pub method: WasteMethod,
    /// The break's search depth (`breakFt`, 60 unless above zero).
    pub break_ft: f64,
    /// The proposed borings (`targets`, `None` is 5) and their spacing (200
    /// unless above zero).
    pub targets: Option<usize>,
    pub spacing: f64,
    /// The variogram ranges and nugget shares searched (empty: the defaults).
    pub ranges: Vec<f64>,
    pub nugs: Vec<f64>,
    /// The share of the error the TEM must cut (0.1 unless in 0..1).
    pub gain: f64,
}

impl<'a> TemWasteJob<'a> {
    /// A job with every option at the JavaScript's default.
    pub fn new(model: TemModel<'a>, holes: Vec<WasteHole>) -> TemWasteJob<'a> {
        TemWasteJob { model, holes, method: WasteMethod::Auto, break_ft: 60.0, targets: None, spacing: 200.0,
                      ranges: Vec::new(), nugs: Vec::new(), gain: 0.1 }
    }
}

/// A model's cross-validation (`cv.borings` / `cv.tem`, the JavaScript's
/// `strip(m)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WasteCv {
    pub rmse: f64,
    pub n: usize,
    pub range: f64,
    /// `nugRatio`.
    pub nug_ratio: f64,
    pub sill: f64,
    /// How many holes the model was fitted to.
    pub holes: usize,
    /// The drift `d = a + b·s` and Pearson's r (the TEM model only).
    pub r: Option<f64>,
    pub a: Option<f64>,
    pub b: Option<f64>,
}

/// The plain-average baseline (`cv.mean`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WasteMean { pub rmse: f64, pub n: usize }

/// `cv`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WasteCvAll { pub borings: Option<WasteCv>, pub tem: Option<WasteCv>, pub mean: WasteMean }

/// A hole as the result reports it: its break (`s`, inside the survey only)
/// and its leave-one-out prediction under the chosen model (`loo`).
#[derive(Clone, Debug, PartialEq)]
pub struct WasteHoleOut {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub d: f64,
    pub s: Option<f64>,
    /// `inSurvey`.
    pub in_survey: bool,
    pub loo: Option<f64>,
}

/// A proposed boring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WasteTarget { pub x: f64, pub y: f64, pub depth: f64, pub se: f64, pub s: f64 }

/// The `temwaste` result.
#[derive(Clone, Debug, PartialEq)]
pub struct TemWasteResult {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    /// The base of waste, ft, its standard error, and the TEM break (`cov`).
    pub depth: Vec<f32>,
    pub se: Vec<f32>,
    pub cov: Vec<f32>,
    /// The model the map is from, and the one asked for (`asked`).
    pub method: WasteMethod,
    pub asked: WasteMethod,
    /// `breakFt`.
    pub break_ft: f64,
    pub gain: f64,
    pub cv: WasteCvAll,
    pub holes: Vec<WasteHoleOut>,
    pub cells: usize,
    pub volume_yd3: f64,
    pub area_ft2: f64,
    pub mean_ft: f64,
    pub max_ft: f64,
    pub targets: Vec<WasteTarget>,
    pub spacing: f64,
}

// ------------------------------------------------------------ the helpers --

/// `tiColVal`: a node column's value at a depth, linear between layer
/// mid-depths (the model viewer's blend). `val(l)` is the layer's value.
fn col_val(val: &dyn Fn(usize) -> f64, mids: &[f64], nl: usize, d: f64) -> f64 {
    if d <= mids[0] { return val(0); }
    if d >= mids[nl - 1] { return val(nl - 1); }
    let mut l = 0usize;
    while l + 2 < nl && d >= mids[l + 1] { l += 1; }
    let f = (d - mids[l]) / (mids[l + 1] - mids[l]);
    val(l) * (1.0 - f) + val(l + 1) * f
}

/// `tiBreak`: the depth (within `max_ft`, every half foot from 1 ft) of the
/// steepest drop in log10 resistivity, measured over ±1 ft; 0 when the
/// column never drops.
fn brk(val: &dyn Fn(usize) -> f64, mids: &[f64], nl: usize, max_ft: f64) -> f64 {
    let (mut best, mut bd) = (0.0, 0.0);
    let mut d = 1.0;
    while d <= max_ft {
        let g = col_val(val, mids, nl, d - 1.0) - col_val(val, mids, nl, d + 1.0);
        if g > best { best = g; bd = d; }
        d += 0.5;
    }
    bd
}

/// `tiBreakAt`: the break at an arbitrary point — the column bilinear between
/// the four nodes around it, NaN-aware; NaN off the grid or when the nearest
/// node is blanked.
fn break_at(g: &TemModel, x: f64, y: f64, mids: &[f64], max_ft: f64) -> f64 {
    let (nx, ny, nl) = (g.nx as i64, g.ny as i64, g.nl);
    let n = (nx * ny) as usize;
    let mm = |i: i64| -> bool { i >= 0 && (i as usize) < g.mask.len() && g.mask[i as usize] != 0 };
    let gx = (x - g.x0) / g.dx;
    let gy = (y - g.y0) / g.dx;
    if gx < 0.0 || gy < 0.0 || gx > (nx - 1) as f64 || gy > (ny - 1) as f64 { return f64::NAN; }
    if !mm(js_round(gy) as i64 * nx + js_round(gx) as i64) { return f64::NAN; }
    let ix = js_min((nx - 2) as f64, gx.floor());
    let iy = js_min((ny - 2) as f64, gy.floor());
    let fx = gx - ix;
    let fy = gy - iy;
    let (ix, iy) = (ix as i64, iy as i64);
    let ids = [iy * nx + ix, iy * nx + ix + 1, (iy + 1) * nx + ix, (iy + 1) * nx + ix + 1];
    let ws = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    let mut col = vec![0f64; nl];
    for (l, c) in col.iter_mut().enumerate() {
        let (mut s, mut sw) = (0.0, 0.0);
        for k in 0..4 {
            if mm(ids[k]) && ws[k] > 0.0 {
                let v = g.log[l * n + ids[k] as usize] as f64;
                if !v.is_nan() { s += v * ws[k]; sw += ws[k]; }
            }
        }
        *c = if sw > 0.0 { s / sw } else { f64::NAN };
    }
    brk(&|l| col[l], mids, nl, max_ft)
}

/// `tiInvert`: a dense Gauss–Jordan inverse with partial pivoting; `None`
/// when a pivot is not above 1e-10.
pub(crate) fn invert(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let w = 2 * n;
    let mut m = vec![0f64; n * w];
    for r in 0..n {
        for c in 0..n { m[r * w + c] = a[r * n + c]; }
        m[r * w + n + r] = 1.0;
    }
    for c in 0..n {
        let mut p = c;
        let mut mx = m[c * w + c].abs();
        for r in c + 1..n {
            let v = m[r * w + c].abs();
            if v > mx { mx = v; p = r; }
        }
        if !(mx > 1e-10) { return None; }
        if p != c { for k in 0..w { m.swap(c * w + k, p * w + k); } }
        let d = m[c * w + c];
        for k in 0..w { m[c * w + k] /= d; }
        for r in 0..n {
            if r == c { continue; }
            let f = m[r * w + c];
            if f == 0.0 { continue; }
            for k in 0..w { m[r * w + k] -= f * m[c * w + k]; }
        }
    }
    let mut out = vec![0f64; n * n];
    for r in 0..n { for c in 0..n { out[r * n + c] = m[r * w + n + c]; } }
    Some(out)
}

/// A hole as the kriging reads it: where it is, its depth, and the drift there.
/// (This, `setup`, `predict` and `loo` are also what the pack's bottom of the
/// waste is mapped with, whose drift is the ground's own shape.)
#[derive(Clone, Copy, Debug)]
pub struct Rec { pub x: f64, pub y: f64, pub d: f64, pub s: f64 }

/// `tiCov`: exponential with a nugget, `C(0) = sill`.
#[inline]
fn cov_fn(h: f64, sill: f64, nug: f64, range: f64) -> f64 {
    if h < 1e-9 { sill } else { (sill - nug) * js_exp(-3.0 * h / range) }
}

/// `tiSetup`'s answer: the inverted system and what predicting needs.
pub struct Setup { ai: Vec<f64>, k: usize, n: usize, nd: usize, p: Vec<Rec>, sill: f64, nug: f64, range: f64,
               rhs: Vec<f64>, w: Vec<f64> }

/// `tiSetup`: kriging with a linear drift — ordinary kriging when the drift is
/// the constant alone (`nd` 1), an external drift when it is `(1, s)` (2).
pub fn setup(p: Vec<Rec>, nd: usize, sill: f64, nug: f64, range: f64) -> Option<Setup> {
    let n = p.len();
    let k = n + nd;
    let mut a = vec![0f64; k * k];
    for i in 0..n {
        for j in 0..n { a[i * k + j] = cov_fn(hypot(p[i].x - p[j].x, p[i].y - p[j].y), sill, nug, range); }
        for t in 0..nd {
            let f = if t == 0 { 1.0 } else { p[i].s };
            a[i * k + n + t] = f;
            a[(n + t) * k + i] = f;
        }
    }
    let ai = invert(&a, k)?;
    Some(Setup { ai, k, n, nd, p, sill, nug, range, rhs: vec![0f64; k], w: vec![0f64; k] })
}

impl Setup {
    /// Every hole predicted from all the others, by the inverse this system
    /// already has: what `loo` finds by solving a system a hole (a test holds
    /// the two together), at the cost of one. Not floored at 0.
    pub fn without_each(&self) -> Vec<f64> {
        let (k, n) = (self.k, self.n);
        (0..n).map(|i| {
            let row = &self.ai[i * k..i * k + k];
            let a: f64 = (0..n).map(|j| row[j] * self.p[j].d).sum();
            self.p[i].d - a / row[i]
        }).collect()
    }
}

/// `tiPredict`: the estimate and its standard error at a point.
pub fn predict(s: &mut Setup, x: f64, y: f64, sv: f64) -> (f64, f64) {
    let (k, n) = (s.k, s.n);
    for r in 0..n { s.rhs[r] = cov_fn(hypot(s.p[r].x - x, s.p[r].y - y), s.sill, s.nug, s.range); }
    s.rhs[n] = 1.0;
    if s.nd > 1 { s.rhs[n + 1] = sv; }
    let mut z = 0.0;
    let mut v = s.sill;
    for r in 0..k {
        let mut a = 0.0;
        for c in 0..k { a += s.ai[r * k + c] * s.rhs[c]; }
        s.w[r] = a;
    }
    for r in 0..n { z += s.w[r] * s.p[r].d; }
    for r in 0..k { v -= s.w[r] * s.rhs[r]; }
    (z, js_max(0.0, v).sqrt())
}

/// `tiVar`: the population variance.
fn var(a: &[f64]) -> f64 {
    let n = a.len() as f64;
    let mut m = 0.0;
    for &v in a { m += v; }
    m /= n;
    let mut s = 0.0;
    for &v in a { s += (v - m) * (v - m); }
    s / n
}

/// `tiOls`: ordinary least squares `d = a + b·s`, and Pearson's r.
fn ols(p: &[Rec]) -> (f64, f64, f64) {
    let n = p.len() as f64;
    let (mut mx, mut my, mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p { mx += q.s; my += q.d; }
    mx /= n;
    my /= n;
    for q in p {
        sxy += (q.s - mx) * (q.d - my);
        sxx += (q.s - mx) * (q.s - mx);
        syy += (q.d - my) * (q.d - my);
    }
    let b = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    (my - b * mx, b, if sxx > 0.0 && syy > 0.0 { sxy / (sxx * syy).sqrt() } else { 0.0 })
}

/// `tiLoo`'s answer.
pub struct Loo { pub rmse: f64, pub n: usize, pub pred: Vec<f64> }

/// `tiLoo`: each test hole in turn taken out of the data (by identity — the
/// holes are indices into one list) and predicted from the rest, floored at 0.
pub fn loo(all: &[Rec], data: &[usize], test: &[usize], nd: usize, sill: f64, nug: f64, range: f64) -> Option<Loo> {
    let (mut se, mut n, mut out) = (0.0, 0usize, Vec::new());
    for &t in test {
        let rest: Vec<Rec> = data.iter().filter(|&&i| i != t).map(|&i| all[i]).collect();
        if rest.len() < nd + 2 { return None; }
        let mut s = setup(rest, nd, sill, nug, range)?;
        let z = js_max(0.0, predict(&mut s, all[t].x, all[t].y, all[t].s).0);
        out.push(z);
        se += (z - all[t].d) * (z - all[t].d);
        n += 1;
    }
    if n > 0 { Some(Loo { rmse: (se / n as f64).sqrt(), n, pred: out }) } else { None }
}

/// A fitted model (`best` in the JavaScript's `fit`).
struct Model { rmse: f64, n: usize, range: f64, nug_ratio: f64, sill: f64, pred: Vec<f64>, nd: usize,
               data: Vec<usize>, drift: Option<(f64, f64, f64)> }

// ----------------------------------------------------------------- the job --

/// `temWasteJob`.
///
/// # Errors
/// The JavaScript's own words: a model grid that does not match, fewer than
/// four logged borings inside the survey, a model that could not be solved,
/// a singular kriging system.
pub fn temwaste(job: &TemWasteJob) -> Result<TemWasteResult, TemError> {
    let g = &job.model;
    let (nx, ny) = (g.nx, g.ny);
    let n = nx * ny;
    let nl = g.nl;
    let dx = g.dx;
    let m = g.mask;
    let lg = g.log;
    if n == 0 || nl <= 1 || lg.len() != n * nl || m.len() != n {
        return err("temwaste: the model grid does not match");
    }
    let mids: Vec<f64> = (0..nl).map(|l| (at(g.top_ft, l) + at(g.bot_ft, l)) / 2.0).collect();
    let max_ft = if job.break_ft > 0.0 { job.break_ft } else { 60.0 };
    let ranges: Vec<f64> = if job.ranges.is_empty() { vec![150.0, 300.0, 600.0, 1200.0, 2400.0] } else { job.ranges.clone() };
    let nugs: Vec<f64> = if job.nugs.is_empty() { vec![0.0, 0.25, 0.5, 0.75] } else { job.nugs.clone() };
    // the covariate at every node
    let mut cov = vec![f32::NAN; n];
    for id in 0..n {
        if m[id] != 0 { cov[id] = brk(&|l| lg[l * n + id] as f64, &mids, nl, max_ft) as f32; }
    }
    // the holes: every logged contact is data for the borings-only model; the
    // ones the TEM reaches are data for both, and they are the test set
    let mut all: Vec<Rec> = Vec::new();
    let mut ids: Vec<&WasteHole> = Vec::new();
    let mut in_survey: Vec<bool> = Vec::new();
    let mut ins: Vec<usize> = Vec::new();
    for h in &job.holes {
        if !(h.d >= 0.0) || !h.x.is_finite() || !h.y.is_finite() { continue; }
        let s = break_at(g, h.x, h.y, &mids, max_ft);
        let inside = s.is_finite();
        all.push(Rec { x: h.x, y: h.y, d: h.d, s: if inside { s } else { f64::NAN } });
        ids.push(h);
        in_survey.push(inside);
        if inside { ins.push(all.len() - 1); }
    }
    if ins.len() < 4 {
        return err(format!("temwaste: {} logged borings inside the survey — four are needed", ins.len()));
    }
    let fit = |data: Vec<usize>, nd: usize| -> Option<Model> {
        let recs: Vec<Rec> = data.iter().map(|&i| all[i]).collect();
        let drift = if nd > 1 { Some(ols(&recs)) } else { None };
        let sill = match drift {
            Some((a, b, _)) => {
                let res: Vec<f64> = recs.iter().map(|q| q.d - a - b * q.s).collect();
                js_max(1.0, var(&res))
            }
            None => {
                let dd: Vec<f64> = recs.iter().map(|q| q.d).collect();
                js_max(1.0, var(&dd))
            }
        };
        let mut best: Option<Model> = None;
        for &rg in &ranges {
            for &nr in &nugs {
                let cv = loo(&all, &data, &ins, nd, sill, nr * sill, rg);
                if let Some(cv) = cv {
                    if best.as_ref().is_none_or(|b| cv.rmse < b.rmse - 1e-12) {
                        best = Some(Model { rmse: cv.rmse, n: cv.n, range: rg, nug_ratio: nr, sill, pred: cv.pred,
                                            nd, data: Vec::new(), drift: None });
                    }
                }
            }
        }
        if let Some(b) = best.as_mut() { b.data = data; b.drift = drift; }
        best
    };
    let m_bor = fit((0..all.len()).collect(), 1);
    let m_tem = fit(ins.clone(), 2);
    // the plain average of the other holes — the floor any map must beat
    let mut se0 = 0.0;
    for &i in &ins {
        let (mut sm, mut sn) = (0.0, 0.0);
        for (j, r) in all.iter().enumerate() { if j != i { sm += r.d; sn += 1.0; } }
        se0 += js_pow(sm / sn - all[i].d, 2.0);
    }
    let mean_rmse = (se0 / ins.len() as f64).sqrt();
    let want = job.method;
    // "auto" keeps the simpler map unless the TEM earns its place: it must cut
    // the cross-validated error by `gain`, not merely match it
    let gain = if job.gain >= 0.0 && job.gain < 1.0 { job.gain } else { 0.1 };
    let chosen = match want {
        WasteMethod::Auto => match (&m_tem, &m_bor) {
            (Some(t), Some(b)) if t.rmse <= b.rmse * (1.0 - gain) => WasteMethod::Tem,
            (Some(_), None) => WasteMethod::Tem,
            _ => WasteMethod::Borings,
        },
        w => w,
    };
    let bm = match chosen { WasteMethod::Tem => m_tem.as_ref(), _ => m_bor.as_ref() };
    let bm = match bm { Some(b) => b, None => return err(format!("temwaste: the {} model could not be solved", chosen.as_str())) };
    let recs: Vec<Rec> = bm.data.iter().map(|&i| all[i]).collect();
    let mut s = match setup(recs, bm.nd, bm.sill, bm.nug_ratio * bm.sill, bm.range) {
        Some(s) => s,
        None => return err("temwaste: the kriging system is singular"),
    };
    let mut depth = vec![f32::NAN; n];
    let mut se = vec![f32::NAN; n];
    let (mut vol, mut area, mut sum, mut mx, mut cells) = (0.0, 0.0, 0.0, 0.0, 0usize);
    for iy in 0..ny {
        for ix in 0..nx {
            let id = iy * nx + ix;
            if m[id] == 0 { continue; }
            let r = predict(&mut s, g.x0 + ix as f64 * dx, g.y0 + iy as f64 * dx, cov[id] as f64);
            let z = js_max(0.0, r.0);
            depth[id] = z as f32;
            se[id] = r.1 as f32;
            cells += 1;
            sum += z;
            if z > mx { mx = z; }
            vol += z * dx * dx;
            if z >= 1.0 { area += dx * dx; }
        }
    }
    // new borings where the map knows least: the largest standard error, then
    // the next largest no closer than `spacing` to any already chosen
    let n_t = job.targets.unwrap_or(5);
    let sp = if job.spacing > 0.0 { job.spacing } else { 200.0 };
    let mut targets = Vec::new();
    let mut taken = vec![0u8; n];
    for _t in 0..n_t {
        let (mut bi, mut bv): (i64, f64) = (-1, -1.0);
        for id in 0..n {
            if m[id] != 0 && taken[id] == 0 && (se[id] as f64) > bv { bv = se[id] as f64; bi = id as i64; }
        }
        if bi < 0 { break; }
        let bi = bi as usize;
        let (bx, by) = ((bi % nx) as i64, (bi / nx) as i64);
        targets.push(WasteTarget { x: g.x0 + bx as f64 * dx, y: g.y0 + by as f64 * dx,
                                   depth: depth[bi] as f64, se: se[bi] as f64, s: cov[bi] as f64 });
        let rr = (sp / dx).ceil() as i64;
        let jy1 = js_min((ny - 1) as f64, (by + rr) as f64) as i64;
        let jx1 = js_min((nx - 1) as f64, (bx + rr) as f64) as i64;
        let mut jy = 0.max(by - rr);
        while jy <= jy1 {
            let mut jx = 0.max(bx - rr);
            while jx <= jx1 {
                if hypot((jx - bx) as f64 * dx, (jy - by) as f64 * dx) < sp { taken[(jy * nx as i64 + jx) as usize] = 1; }
                jx += 1;
            }
            jy += 1;
        }
    }
    let strip = |mo: &Option<Model>| -> Option<WasteCv> {
        mo.as_ref().map(|mo| WasteCv {
            rmse: mo.rmse, n: mo.n, range: mo.range, nug_ratio: mo.nug_ratio, sill: mo.sill, holes: mo.data.len(),
            r: mo.drift.map(|d| d.2), a: mo.drift.map(|d| d.0), b: mo.drift.map(|d| d.1),
        })
    };
    let holes: Vec<WasteHoleOut> = (0..all.len()).map(|i| {
        let k = ins.iter().position(|&q| q == i);
        WasteHoleOut { id: ids[i].id.clone(), x: all[i].x, y: all[i].y, d: all[i].d,
                       s: if in_survey[i] { Some(all[i].s) } else { None }, in_survey: in_survey[i],
                       loo: k.map(|k| bm.pred[k]) }
    }).collect();
    Ok(TemWasteResult {
        nx, ny, dx, x0: g.x0, y0: g.y0, depth, se, cov, method: chosen, asked: want, break_ft: max_ft, gain,
        cv: WasteCvAll { borings: strip(&m_bor), tem: strip(&m_tem), mean: WasteMean { rmse: mean_rmse, n: ins.len() } },
        holes, cells, volume_yd3: vol / 27.0, area_ft2: area,
        mean_ft: if cells > 0 { sum / cells as f64 } else { 0.0 }, max_ft: mx, targets, spacing: sp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_left_out_is_the_same_by_the_inverse_as_by_solving_without_it() {
        let all: Vec<Rec> = (0..24).map(|i| { let t = i as f64; Rec { x: (t * 137.0) % 900.0, y: (t * 211.0) % 700.0, d: 12.0 + 9.0 * (t * 1.7).sin(), s: 5.0 * (t * 0.9).cos() } }).collect();
        let ids: Vec<usize> = (0..all.len()).collect();
        for (nd, nug, range) in [(1, 0.0, 300.0), (2, 8.0, 900.0), (2, 0.0, 1200.0)] {
            let by_one = loo(&all, &ids, &ids, nd, 40.0, nug, range).unwrap();
            let at_once = setup(all.clone(), nd, 40.0, nug, range).unwrap().without_each();
            for (a, b) in by_one.pred.iter().zip(&at_once) {
                assert!((a - b.max(0.0)).abs() < 1e-7, "{a} {b}");
            }
        }
    }
}
