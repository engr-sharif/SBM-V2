//! `temseep` — v38, the conductive ground in an elevation band (`temSeepJob`
//! in `js/compute.js`).
//!
//! Per node the band's harmonic-mean resistivity — thickness over
//! conductance, the one resistivity that passes the same current — and its
//! conductance in siemens; the conductive nodes (under a threshold, by
//! default the band's own lowest tenth) and the 8-connected zones of them
//! that touch both a source and a sink node; then the route from the source
//! nodes (the impoundment) to the sink nodes (the lake) whose most resistive
//! point is least resistive, by a Dijkstra on (max resistivity met, ∫ρ dl).
//! That point's resistivity is the lowest threshold at which one conductive
//! zone joins the two waters.
//!
//! The JavaScript is the reference, corners included: the flood fill's stack
//! order, the binary heap with its own sift order (it decides which of two
//! equal keys is settled first, and so the route), every `Float32Array`
//! store, `Math.round` and V8's own `Math.pow` and `Math.hypot`.

// The JavaScript's `!(a > b)` tests are true for NaN, and that is part of
// what they mean, so they stay as written.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::geom::{hypot, js_pow};
use crate::js_round;
use crate::tem::{at, err, js_max, js_min, TemError, TemModel};
use crate::temmap::sort_num;

/// The `temseep` job.
#[derive(Clone, Debug)]
pub struct TemSeepJob<'a> {
    /// The model: `nx, ny, dx, x0, y0, nl, mask, log, surf, top_ft, bot_ft`.
    pub model: TemModel<'a>,
    /// The band's top and bottom elevations (`zTop`, `zBot`).
    pub z_top: f64,
    pub z_bot: f64,
    /// The threshold, ohm-m (used when above zero), else the band's own
    /// percentile `thrPct` (0.1 unless strictly between 0 and 1).
    pub thr: f64,
    pub thr_pct: f64,
    /// Source and sink nodes (`src`, `dst`); no route without both.
    pub src: Option<&'a [u8]>,
    pub dst: Option<&'a [u8]>,
}

impl<'a> TemSeepJob<'a> {
    /// A job with the threshold and the masks at the JavaScript's defaults.
    pub fn new(model: TemModel<'a>, z_top: f64, z_bot: f64) -> TemSeepJob<'a> {
        TemSeepJob { model, z_top, z_bot, thr: 0.0, thr_pct: 0.1, src: None, dst: None }
    }
}

/// The band's resistivity percentiles (`stats`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeepStats { pub n: usize, pub p10: f64, pub p50: f64, pub p90: f64, pub min: f64, pub max: f64 }

/// The least-resistive route.
#[derive(Clone, Debug, PartialEq)]
pub struct SeepRoute {
    pub nodes: Vec<usize>,
    pub pts: Vec<[f64; 2]>,
    /// The band resistivity at each node (`rho`).
    pub rho: Vec<f64>,
    pub length_ft: f64,
    /// The most resistive node's value and where it is (`at`).
    pub bottleneck: f64,
    pub at: [f64; 2],
    pub median: f64,
    /// The share of the length between two conductive nodes (`belowFrac`).
    pub below_frac: f64,
    /// ∫ρ dl along it.
    pub resistance: f64,
    pub start: [f64; 2],
    pub end: [f64; 2],
}

/// The `temseep` result.
#[derive(Clone, Debug, PartialEq)]
pub struct TemSeepResult {
    pub nx: usize,
    pub ny: usize,
    pub dx: f64,
    pub x0: f64,
    pub y0: f64,
    pub z_top: f64,
    pub z_bot: f64,
    pub thr: f64,
    /// The threshold came from the percentile (`thrAuto`), and which.
    pub thr_auto: bool,
    pub thr_pct: f64,
    /// The band's harmonic-mean resistivity, ohm-m, and conductance, S.
    pub rho: Vec<f32>,
    pub cond: Vec<f32>,
    /// Conductive nodes, and those in a zone touching a source and a sink.
    pub below: Vec<u8>,
    pub linked: Vec<u8>,
    /// `linkedZones`.
    pub linked_zones: usize,
    pub area_ft2: f64,
    pub stats: SeepStats,
    pub route: Option<SeepRoute>,
    /// `srcN`, `dstN`: source and sink nodes with a band value.
    pub src_n: usize,
    pub dst_n: usize,
}

/// The route's priority queue, as the JavaScript writes it: three parallel
/// arrays, a binary heap keyed on (k1, k2), sifted with its own `less`.
struct Heap { k1: Vec<f64>, k2: Vec<f64>, id: Vec<usize> }

impl Heap {
    fn less(&self, a: usize, b: usize) -> bool {
        self.k1[a] < self.k1[b] || (self.k1[a] == self.k1[b] && self.k2[a] < self.k2[b])
    }
    fn swap(&mut self, a: usize, b: usize) { self.k1.swap(a, b); self.k2.swap(a, b); self.id.swap(a, b); }
    fn push(&mut self, k1: f64, k2: f64, n: usize) {
        self.k1.push(k1);
        self.k2.push(k2);
        self.id.push(n);
        let mut i = self.id.len() - 1;
        while i > 0 {
            let p = (i - 1) >> 1;
            if !self.less(i, p) { break; }
            self.swap(i, p);
            i = p;
        }
    }
    fn pop(&mut self) -> (f64, f64, usize) {
        let out = (self.k1[0], self.k2[0], self.id[0]);
        let last = self.id.len() - 1;
        self.swap(0, last);
        self.k1.pop();
        self.k2.pop();
        self.id.pop();
        let mut i = 0;
        loop {
            let a = 2 * i + 1;
            let b = a + 1;
            let mut m = i;
            if a < self.id.len() && self.less(a, m) { m = a; }
            if b < self.id.len() && self.less(b, m) { m = b; }
            if m == i { break; }
            self.swap(i, m);
            i = m;
        }
        out
    }
}

/// `temSeepJob`.
///
/// # Errors
/// The JavaScript's own words: a model grid that does not match, a band
/// whose top is not above its bottom.
pub fn temseep(job: &TemSeepJob) -> Result<TemSeepResult, TemError> {
    let g = &job.model;
    let (nx, ny) = (g.nx, g.ny);
    let n = nx * ny;
    let nl = g.nl;
    let dx = g.dx;
    let lg = g.log;
    let gs = match g.surf { Some(s) if s.len() == n => s, _ => return err("temseep: the model grid does not match") };
    if n == 0 || lg.len() != n * nl { return err("temseep: the model grid does not match"); }
    let mk = |id: usize| g.mask.get(id).is_some_and(|&v| v != 0);
    let (z_t, z_b) = (job.z_top, job.z_bot);
    if !(z_t > z_b) { return err("temseep: the band's top must be above its bottom"); }
    let ftm = 1200.0 / 3937.0;
    let mut rho = vec![f32::NAN; n];
    let mut cond = vec![f32::NAN; n];
    let mut vals: Vec<f64> = Vec::new();
    for id in 0..n {
        let gz = gs[id] as f64;
        if !mk(id) || gz.is_nan() { continue; }
        let (mut s, mut t) = (0.0, 0.0);
        for l in 0..nl {
            let e_t = gz - at(g.top_ft, l);
            let e_b = gz - at(g.bot_ft, l);
            let a = js_min(z_t, e_t);
            let b = js_max(z_b, e_b);
            if !(a > b) { continue; }
            let v = lg[l * n + id] as f64;
            if v.is_nan() { continue; }
            let th = (a - b) * ftm;
            s += th / js_pow(10.0, v);
            t += th;
        }
        if t > 0.0 {
            rho[id] = (t / s) as f32;
            cond[id] = s as f32;
            vals.push(t / s);
        }
    }
    sort_num(&mut vals);
    let pc = |p: f64| -> f64 {
        if vals.is_empty() { return f64::NAN; }
        vals[js_min((vals.len() - 1) as f64, js_round(p * (vals.len() - 1) as f64)) as usize]
    };
    // the threshold: as given, or the band's own lowest tenth (`thrPct`)
    let thr_pct = if job.thr_pct > 0.0 && job.thr_pct < 1.0 { job.thr_pct } else { 0.1 };
    let thr_auto = !(job.thr > 0.0);
    let thr = if job.thr > 0.0 { job.thr } else { pc(thr_pct) };
    // the conductive nodes, and those of them in one 8-connected zone with
    // both a source and a sink node
    let (src, dst) = (job.src, job.dst);
    let on = |m: Option<&[u8]>, i: usize| m.is_some_and(|m| m.get(i).is_some_and(|&v| v != 0));
    let mut below = vec![0u8; n];
    let mut comp = vec![-1i32; n];
    let mut linked = vec![0u8; n];
    let mut a_c = 0.0;
    for id in 0..n {
        if (rho[id] as f64) < thr { below[id] = 1; a_c += dx * dx; }
    }
    let mut stack = vec![0usize; n];
    let (mut nc, mut linked_comps) = (0i32, 0usize);
    for id in 0..n {
        if below[id] == 0 || comp[id] >= 0 { continue; }
        let mut top = 0usize;
        let (mut has_s, mut has_d) = (false, false);
        let mut members: Vec<usize> = Vec::new();
        stack[top] = id;
        top += 1;
        comp[id] = nc;
        while top > 0 {
            top -= 1;
            let c = stack[top];
            members.push(c);
            if on(src, c) { has_s = true; }
            if on(dst, c) { has_d = true; }
            let (cx, cy) = ((c % nx) as i64, (c / nx) as i64);
            for oy in -1i64..=1 {
                for ox in -1i64..=1 {
                    if ox == 0 && oy == 0 { continue; }
                    let (qx, qy) = (cx + ox, cy + oy);
                    if qx < 0 || qy < 0 || qx >= nx as i64 || qy >= ny as i64 { continue; }
                    let q = qy as usize * nx + qx as usize;
                    if below[q] != 0 && comp[q] < 0 { comp[q] = nc; stack[top] = q; top += 1; }
                }
            }
        }
        if has_s && has_d {
            linked_comps += 1;
            for &mbr in &members { linked[mbr] = 1; }
        }
        nc += 1;
    }
    // the bottleneck route: Dijkstra on (max resistivity met, ∫ρ dl)
    let mut route = None;
    let (mut src_n, mut dst_n) = (0usize, 0usize);
    if let (Some(_), Some(_)) = (src, dst) {
        let rv = |i: usize| rho[i] as f64;
        let mut km = vec![f64::INFINITY; n];
        let mut ks = vec![f64::INFINITY; n];
        let mut prev = vec![-1i64; n];
        let mut done = vec![0u8; n];
        let mut heap = Heap { k1: Vec::new(), k2: Vec::new(), id: Vec::new() };
        for id in 0..n {
            if rv(id).is_nan() { continue; }
            if on(dst, id) { dst_n += 1; }
            if on(src, id) { src_n += 1; km[id] = rv(id); ks[id] = 0.0; heap.push(rv(id), 0.0, id); }
        }
        let mut end: i64 = -1;
        while !heap.id.is_empty() {
            let (t1, t2, cu) = heap.pop();
            if done[cu] != 0 { continue; }
            done[cu] = 1;
            if on(dst, cu) { end = cu as i64; break; }
            let (ux, uy) = ((cu % nx) as i64, (cu / nx) as i64);
            for py in -1i64..=1 {
                for px in -1i64..=1 {
                    if px == 0 && py == 0 { continue; }
                    let (vx, vy) = (ux + px, uy + py);
                    if vx < 0 || vy < 0 || vx >= nx as i64 || vy >= ny as i64 { continue; }
                    let nv = vy as usize * nx + vx as usize;
                    if done[nv] != 0 || rv(nv).is_nan() { continue; }
                    let k1 = js_max(t1, rv(nv));
                    let k2 = t2 + hypot(px as f64, py as f64) * dx * (rv(cu) + rv(nv)) / 2.0;
                    if k1 < km[nv] || (k1 == km[nv] && k2 < ks[nv]) {
                        km[nv] = k1;
                        ks[nv] = k2;
                        prev[nv] = cu as i64;
                        heap.push(k1, k2, nv);
                    }
                }
            }
        }
        if end >= 0 {
            let mut nodes: Vec<usize> = Vec::new();
            let mut cc = end;
            while cc >= 0 { nodes.push(cc as usize); cc = prev[cc as usize]; }
            nodes.reverse();
            let mut pts: Vec<[f64; 2]> = Vec::new();
            let mut rs: Vec<f64> = Vec::new();
            let (mut len, mut len_below) = (0.0, 0.0);
            for (u, &nn) in nodes.iter().enumerate() {
                pts.push([g.x0 + (nn % nx) as f64 * dx, g.y0 + (nn / nx) as f64 * dx]);
                rs.push(rv(nn));
                if u > 0 {
                    let seg = hypot(pts[u][0] - pts[u - 1][0], pts[u][1] - pts[u - 1][1]);
                    len += seg;
                    if rv(nn) < thr && rv(nodes[u - 1]) < thr { len_below += seg; }
                }
            }
            let mut bi = 0;
            for u in 1..rs.len() { if rs[u] > rs[bi] { bi = u; } }
            let mut sr = rs.clone();
            sort_num(&mut sr);
            route = Some(SeepRoute {
                median: sr[sr.len() >> 1], bottleneck: rs[bi], at: pts[bi],
                below_frac: if len > 0.0 { len_below / len } else { 0.0 },
                resistance: ks[end as usize], start: pts[0], end: pts[pts.len() - 1],
                nodes, pts, rho: rs, length_ft: len,
            });
        }
    }
    Ok(TemSeepResult {
        nx, ny, dx, x0: g.x0, y0: g.y0, z_top: z_t, z_bot: z_b, thr, thr_auto, thr_pct,
        rho, cond, below, linked, linked_zones: linked_comps, area_ft2: a_c,
        stats: SeepStats { n: vals.len(), p10: pc(0.1), p50: pc(0.5), p90: pc(0.9), min: pc(0.0), max: pc(1.0) },
        route, src_n, dst_n,
    })
}
