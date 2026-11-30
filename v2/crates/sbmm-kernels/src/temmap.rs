//! `temmap` — v54, maps derived from the TEM model (`temMapJob` and
//! `temStats` in `js/compute.js`). Three readings of the `tem` job's grid as
//! it stands; nothing is interpolated again:
//!
//! * an INTERVAL between two depths or two elevations, reduced to one value
//!   per node: the longitudinal conductance (siemens — the one quantity in
//!   metres), the resistivity along the layers (harmonic), across them
//!   (arithmetic), the geometric mean and the anisotropy;
//! * the TOP of the conductor (or the resistor): the depth at which the model
//!   first crosses a resistivity going down, its thickness and whether it runs
//!   on to the end of the record — between layer mid-depths either the layers
//!   as inverted or the app's own linear blend in log10;
//! * the SUPPORT: each node's distance to the nearest sounding, and the
//!   soundings' own median spacing.
//!
//! A layer with no value ends the record at that node. The JavaScript is the
//! reference, corners included, down to each typed array's width.

// The JavaScript's `!(a > b)` tests are true for NaN, and that is part of
// what they mean, so they stay as written.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geom::{js_log10, js_pow};
use crate::js_round;
use crate::tem::{err, js_max, js_min, TemError, TemModel};

/// Which map (`job.what`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemMapWhat { Interval, Top, Support }

/// Where an interval is measured from (`job.datum`; anything but `"elev"` is
/// depth below ground).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TemDatum { #[default] Depth, Elev }

/// Which side of the threshold is looked for (`job.dir`; anything but
/// `"above"` is the conductor).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TemDir { #[default] Below, Above }

/// The `temmap` job: the model grid and the fields of the map asked for.
#[derive(Clone, Debug)]
pub struct TemMapJob<'a> {
    pub model: TemModel<'a>,
    pub what: TemMapWhat,
    /// The interval: its datum, its two ends (depths `a < b`, or elevations
    /// `a > b`) and the share of it the model must hold (`minCover`, 0.5 when
    /// it is not within 0..1).
    pub datum: TemDatum,
    pub a: f64,
    pub b: f64,
    pub min_cover: f64,
    /// The top: the threshold resistivity (ohm-m), the side, the depth the
    /// search starts at (`from`, 0 unless above zero) and the blend switch.
    pub thr: f64,
    pub dir: TemDir,
    pub from: f64,
    pub blend: bool,
    /// The support: the soundings.
    pub x: &'a [f64],
    pub y: &'a [f64],
}

impl<'a> TemMapJob<'a> {
    /// A job for one map with the other fields at the JavaScript's defaults.
    pub fn new(model: TemModel<'a>, what: TemMapWhat) -> TemMapJob<'a> {
        TemMapJob { model, what, datum: TemDatum::Depth, a: f64::NAN, b: f64::NAN, min_cover: 0.5,
                    thr: f64::NAN, dir: TemDir::Below, from: 0.0, blend: false, x: &[], y: &[] }
    }
}

/// `temStats`: the order statistics of the finite values (each the value at
/// `round(p * (n-1))` of the sorted list) and their mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemStats {
    pub n: usize,
    pub min: f64,
    pub p02: f64,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
    pub p98: f64,
    pub max: f64,
    pub mean: f64,
}

/// `temStats` over a `Float32Array`.
pub fn tem_stats(a: &[f32]) -> TemStats {
    let mut v: Vec<f64> = Vec::new();
    let mut s = 0.0;
    for &x in a {
        let x = x as f64;
        if !x.is_nan() { v.push(x); s += x; }
    }
    sort_num(&mut v);
    let pc = |p: f64| -> f64 {
        if v.is_empty() { return f64::NAN; }
        let k = js_min((v.len() - 1) as f64, js_round(p * (v.len() - 1) as f64));
        v[k as usize]
    };
    TemStats { n: v.len(), min: pc(0.0), p02: pc(0.02), p10: pc(0.1), p25: pc(0.25), p50: pc(0.5),
               p75: pc(0.75), p90: pc(0.9), p98: pc(0.98), max: pc(1.0),
               mean: if v.is_empty() { f64::NAN } else { s / v.len() as f64 } }
}

/// `a.sort((p, q) => p - q)` over numbers with no NaN among them: a stable
/// sort in which -0 and +0 compare equal, as they do in the comparator.
pub(crate) fn sort_num(v: &mut [f64]) {
    v.sort_by(|p, q| p.partial_cmp(q).expect("no NaN in a sorted list"));
}

/// The interval map's per-node statistics (`stats`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntervalStats {
    pub rho_g: TemStats,
    pub rho_l: TemStats,
    pub rho_t: TemStats,
    pub cond: TemStats,
    pub aniso: TemStats,
    pub thick: TemStats,
}

/// `what: "interval"`.
#[derive(Clone, Debug, PartialEq)]
pub struct TemInterval {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    pub datum: TemDatum,
    pub a: f64,
    pub b: f64,
    pub want: f64,
    pub min_cover: f64,
    /// Thickness covered, ft; the geometric mean (`rhoG`), along (`rhoL`) and
    /// across (`rhoT`) the layers, ohm-m; the conductance, S; the anisotropy.
    pub thick: Vec<f32>,
    pub rho_g: Vec<f32>,
    pub rho_l: Vec<f32>,
    pub rho_t: Vec<f32>,
    pub cond: Vec<f32>,
    pub aniso: Vec<f32>,
    /// Nodes mapped; of them holding all of the interval; dropped for holding
    /// under `minCover` of it (`partial`) or none of it.
    pub n: usize,
    pub full: usize,
    pub partial: usize,
    pub none: usize,
    pub area_ft2: f64,
    pub stats: IntervalStats,
}

/// The top map's statistics (`stats`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopStats { pub depth: TemStats, pub thick: TemStats }

/// `what: "top"`.
#[derive(Clone, Debug, PartialEq)]
pub struct TemTop {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    pub thr: f64,
    pub dir: TemDir,
    pub from: f64,
    pub blend: bool,
    /// Depth to the top, its thickness, its elevation (where the model has
    /// ground); whether it runs to the end of the record (`open`) and whether
    /// it is already so at `from` (`atStart`).
    pub depth: Vec<f32>,
    pub thick: Vec<f32>,
    pub elev: Vec<f32>,
    pub open: Vec<u8>,
    pub at_start: Vec<u8>,
    pub found: usize,
    pub never: usize,
    /// `atStartN` and `openN`.
    pub at_start_n: usize,
    pub open_n: usize,
    pub area_ft2: f64,
    pub stats: TopStats,
}

/// `what: "support"`.
#[derive(Clone, Debug, PartialEq)]
pub struct TemSupport {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    /// Distance to the nearest sounding and which one (-1 outside the mask).
    pub dist: Vec<f32>,
    pub near: Vec<i32>,
    /// The soundings' median nearest-neighbour spacing.
    pub spacing: f64,
    pub soundings: usize,
    pub stats: TemStats,
}

/// The `temmap` result, one shape per map.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum TemMapResult { Interval(TemInterval), Top(TemTop), Support(TemSupport) }

/// `temMapJob`.
///
/// # Errors
/// The JavaScript's own words: a grid that does not match, no soundings, an
/// interval upside down or between elevations with no ground, a threshold
/// that is not a resistivity.
pub fn temmap(job: &TemMapJob) -> Result<TemMapResult, TemError> {
    let g = &job.model;
    let (nx, ny) = (g.nx, g.ny);
    let n = nx * ny;
    let m = g.mask;
    if n == 0 || m.len() != n { return err("temmap: the model grid does not match"); }
    let dx = g.dx;
    let nan_f = || vec![f32::NAN; n];
    let node_xy = |id: usize| (g.x0 + (id % nx) as f64 * dx, g.y0 + (id / nx) as f64 * dx);

    if job.what == TemMapWhat::Support {
        let (xs, ys) = (job.x, job.y);
        let ns = xs.len();
        if ns == 0 || ys.len() != ns { return err("temmap: no soundings"); }
        let mut dist = nan_f();
        let mut near = vec![-1i32; n];
        for id in 0..n {
            if m[id] == 0 { continue; }
            let (px, py) = node_xy(id);
            let mut best = f64::INFINITY;
            let mut bi: i32 = -1;
            for i in 0..ns {
                let ex = xs[i] - px;
                let ey = ys[i] - py;
                let d2 = ex * ex + ey * ey;
                if d2 < best { best = d2; bi = i as i32; } // a tie keeps the lower index
            }
            dist[id] = best.sqrt() as f32;
            near[id] = bi;
        }
        // the soundings' own spacing: each one's nearest neighbour, the median
        let mut nn: Vec<f64> = Vec::new();
        for i in 0..ns {
            let mut best = f64::INFINITY;
            for j in 0..ns {
                if j == i { continue; }
                let ex = xs[i] - xs[j];
                let ey = ys[i] - ys[j];
                let d2 = ex * ex + ey * ey;
                if d2 < best { best = d2; }
            }
            if best < f64::INFINITY { nn.push(best.sqrt()); }
        }
        sort_num(&mut nn);
        let stats = tem_stats(&dist);
        return Ok(TemMapResult::Support(TemSupport {
            nx, ny, dx, x0: g.x0, y0: g.y0, dist, near,
            spacing: if nn.is_empty() { f64::NAN } else { nn[nn.len() >> 1] }, soundings: ns, stats,
        }));
    }

    let nl = g.nl;
    let (lg, top, bot) = (g.log, g.top_ft, g.bot_ft);
    if nl == 0 || lg.len() != n * nl || top.len() < nl || bot.len() < nl {
        return err("temmap: the model grid does not match");
    }
    let gs = g.surf;
    if let Some(s) = gs { if s.len() != n { return err("temmap: the model's ground does not match its grid"); } }
    let lv = |l: usize, id: usize| lg[l * n + id] as f64;

    if job.what == TemMapWhat::Interval {
        let by_e = job.datum == TemDatum::Elev;
        let (a, b) = (job.a, job.b);
        let bad = if by_e { !(a > b) } else { !(b > a && a >= 0.0) };
        if bad { return err("temmap: the interval's top must be above its bottom"); }
        if by_e && gs.is_none() { return err("temmap: an interval between elevations needs the model's ground"); }
        let want = (a - b).abs();
        let min_cover = if job.min_cover >= 0.0 && job.min_cover <= 1.0 { job.min_cover } else { 0.5 };
        let ftm = 1200.0 / 3937.0;
        let (mut thick, mut rho_g, mut rho_l, mut rho_t, mut cond, mut aniso) = (nan_f(), nan_f(), nan_f(), nan_f(), nan_f(), nan_f());
        let (mut cnt, mut full, mut part, mut none) = (0usize, 0usize, 0usize, 0usize);
        for id in 0..n {
            if m[id] == 0 { continue; }
            let (mut d_t, mut d_b) = (a, b);
            if by_e {
                let gz = gs.expect("ground")[id] as f64;
                if gz.is_nan() { continue; }
                d_t = gz - a;
                d_b = gz - b;
            }
            let (mut t_sum, mut sv, mut sc, mut sr) = (0.0, 0.0, 0.0, 0.0);
            for l in 0..nl {
                let lo = js_max(d_t, top[l]);
                let hi = js_min(d_b, bot[l]);
                if !(hi > lo) { continue; }
                let v = lv(l, id);
                if v.is_nan() { break; } // the record ends here
                let t = hi - lo;
                let rho = js_pow(10.0, v);
                t_sum += t;
                sv += t * v;
                sc += t / rho;
                sr += t * rho;
            }
            if !(t_sum > 0.0) { none += 1; continue; }
            if t_sum < min_cover * want - 1e-9 { part += 1; continue; }
            if t_sum >= want - 1e-6 { full += 1; }
            cnt += 1;
            thick[id] = t_sum as f32;
            rho_g[id] = js_pow(10.0, sv / t_sum) as f32;
            rho_l[id] = (t_sum / sc) as f32;
            rho_t[id] = (sr / t_sum) as f32;
            cond[id] = (sc * ftm) as f32;
            aniso[id] = ((sr / t_sum) / (t_sum / sc)).sqrt() as f32;
        }
        let stats = IntervalStats { rho_g: tem_stats(&rho_g), rho_l: tem_stats(&rho_l), rho_t: tem_stats(&rho_t),
                                    cond: tem_stats(&cond), aniso: tem_stats(&aniso), thick: tem_stats(&thick) };
        return Ok(TemMapResult::Interval(TemInterval {
            nx, ny, dx, x0: g.x0, y0: g.y0, datum: if by_e { TemDatum::Elev } else { TemDatum::Depth },
            a, b, want, min_cover, thick, rho_g, rho_l, rho_t, cond, aniso,
            n: cnt, full, partial: part, none, area_ft2: cnt as f64 * dx * dx, stats,
        }));
    }

    // what: "top"
    let thr = job.thr;
    if !(thr > 0.0) { return err("temmap: the threshold must be a resistivity above zero"); }
    let lthr = js_log10(thr);
    let below = job.dir != TemDir::Above;
    let from = if job.from > 0.0 { job.from } else { 0.0 };
    let blend = job.blend;
    let sat = |q: f64| if below { q < lthr } else { q > lthr };
    let mid: Vec<f64> = (0..nl).map(|l| (top[l] + bot[l]) / 2.0).collect();
    let (mut depth, mut tk, mut elev) = (nan_f(), nan_f(), nan_f());
    let mut open = vec![0u8; n];
    let mut at_start = vec![0u8; n];
    let (mut found, mut never, mut n_start, mut n_open) = (0usize, 0usize, 0usize, 0usize);
    for id in 0..n {
        if m[id] == 0 { continue; }
        let mut nv = 0;
        while nv < nl && !lv(nv, id).is_nan() { nv += 1; }
        if nv == 0 { continue; }
        let end = bot[nv - 1];
        if !(from < end) { continue; } // the search starts below the record
        let (mut d, mut bs, mut st) = (f64::NAN, f64::NAN, 0u8);
        if !blend {
            for l in 0..nv {
                if bot[l] <= from { continue; }
                let s1 = sat(lv(l, id));
                if d.is_nan() {
                    if s1 { d = js_max(from, top[l]); st = if d <= from { 1 } else { 0 }; }
                } else if !s1 { bs = top[l]; break; }
            }
        } else {
            // the model at `from`: constant above the first mid-depth and
            // below the last, linear in log10 between two
            let mut k = 0usize;
            let mut dp = from;
            while k + 1 < nv && from >= mid[k + 1] { k += 1; }
            let mut vp = if nv == 1 || from <= mid[0] { lv(0, id) }
                         else if k >= nv - 1 { lv(nv - 1, id) }
                         else {
                             let f = (from - mid[k]) / (mid[k + 1] - mid[k]);
                             lv(k, id) * (1.0 - f) + lv(k + 1, id) * f
                         };
            let mut ins = sat(vp);
            if ins { d = from; st = 1; }
            for l in 0..nv {
                if !(mid[l] > from) { continue; }
                let vl = lv(l, id);
                if sat(vl) != ins {
                    let cross = dp + (lthr - vp) / (vl - vp) * (mid[l] - dp);
                    if !ins { d = cross; ins = true; } else { bs = cross; break; }
                }
                dp = mid[l];
                vp = vl;
            }
        }
        if d.is_nan() { never += 1; continue; }
        if bs.is_nan() { bs = end; open[id] = 1; n_open += 1; }
        depth[id] = d as f32;
        tk[id] = (bs - d) as f32;
        if let Some(s) = gs { if !(s[id] as f64).is_nan() { elev[id] = (s[id] as f64 - d) as f32; } }
        if st != 0 { at_start[id] = 1; n_start += 1; }
        found += 1;
    }
    let stats = TopStats { depth: tem_stats(&depth), thick: tem_stats(&tk) };
    Ok(TemMapResult::Top(TemTop {
        nx, ny, dx, x0: g.x0, y0: g.y0, thr, dir: if below { TemDir::Below } else { TemDir::Above }, from, blend,
        depth, thick: tk, elev, open, at_start, found, never, at_start_n: n_start, open_n: n_open,
        area_ft2: found as f64 * dx * dx, stats,
    }))
}
