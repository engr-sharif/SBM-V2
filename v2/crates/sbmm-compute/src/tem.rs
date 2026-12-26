//! The TEM model, worked out here and kept (js/geophys.js).
//!
//! The pack carries the soundings as they were measured (`g/tem`: 1,032
//! inverted models of the ground's resistivity, 20 layers each). A map of
//! them at a depth is interpolated: the `tem` kernel grids every layer —
//! kriging by default, as the contractor's own viewer does — and a SLICE is
//! read off that grid.
//!
//! The gridding is the long part (a second or so) and depends only on how it
//! is done: the method, the variogram's model, the cell, the blanking
//! distance. So the grid is kept by the host under those, and a slice at
//! another depth costs a pass over one layer or two: the slider on the page
//! is answered at once.
//!
//! Everything a slice says is the current app's own arithmetic, moved:
//! `jobFor` (the job), `layerAt` / `baseAt` (a depth's value: its layer's, or
//! a blend between the layers' middles), `fieldNow` (by elevation, a node's
//! depth is the model's own ground there less the elevation), `autoRange`
//! (the colours' two ends: the 2nd and 98th percentile of every measured
//! value).

use base64::Engine;
use sbmm_core::catalog::{Stop, Values};
use sbmm_kernels::geom::js_pow;
use sbmm_kernels::tem::{TemJob, TemMethod, TemResult, VgType};
use sbmm_kernels::temmap::{temmap, TemDatum, TemDir, TemMapJob, TemMapResult, TemMapWhat, TemStats};
use sbmm_kernels::temseep::{temseep, TemSeepJob};
use sbmm_kernels::temwaste::{temwaste, TemWasteJob, WasteHole, WasteMethod};
use sbmm_kernels::point_in_poly;
use sbmm_kernels::{js_round, js_to_fixed};
use serde_json::{json, Value};

/// The pack's key for the measured models.
pub const CHUNK: &str = "g/tem";
/// A metre in US survey feet (js/geophys.js `FT`): the contractor's lengths, in the app's unit.
pub const FT: f64 = 3937.0 / 1200.0;
/// js/geophys.js `CMAPS.hydro`: the colours of a resistivity, least to most.
pub const HYDRO: [&str; 11] = ["#1b2a8f", "#1f5fc9", "#27a0e3", "#3ec8b4", "#7fd857", "#d9e23a", "#f6b42c", "#ec6a1f", "#c8232a", "#9e1068", "#6f2a8c"];
/// How strongly a slice is laid over the ground: the photograph still reads through it.
const SLICE_ALPHA: &str = "D9";

/// The soundings as the pack has them.
pub struct Soundings {
    pub n: usize,
    pub nl: usize,
    /// What each is called (empty where the pack does not say).
    pub id: Vec<String>,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    pub top_ft: Vec<f64>,
    pub bot_ft: Vec<f64>,
    /// `n * nl`, a sounding at a time, the shallowest layer first.
    pub r: Vec<f64>,
}

impl Soundings {
    pub fn from_json(text: &str) -> Result<Soundings, String> {
        let d: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let nums = |k: &str| -> Vec<f64> { d[k].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default() };
        let n = d["n"].as_u64().unwrap_or(0) as usize;
        let id = (0..n).map(|k| d["id"][k].as_str().unwrap_or("").to_string()).collect();
        let s = Soundings { n, nl: d["nl"].as_u64().unwrap_or(0) as usize, id, x: nums("x"), y: nums("y"), z: nums("z"), top_ft: nums("top_ft"), bot_ft: nums("bot_ft"), r: nums("r") };
        let whole = s.n > 0 && s.nl > 0 && [s.x.len(), s.y.len(), s.z.len()].iter().all(|k| *k == s.n) && s.top_ft.len() == s.nl && s.bot_ft.len() == s.nl && s.r.len() == s.n * s.nl;
        if !whole || s.r.iter().chain(&s.x).chain(&s.y).chain(&s.z).any(|v| !v.is_finite()) {
            return Err("its soundings, layers and resistivities do not match".into());
        }
        Ok(s)
    }
    /// The middle of a layer, feet below ground (`midFt`).
    pub fn mid(&self, l: usize) -> f64 {
        (self.top_ft[l] + self.bot_ft[l]) / 2.0
    }
    /// The bottom of the deepest layer (`dmax`).
    pub fn deepest(&self) -> f64 {
        self.bot_ft[self.nl - 1]
    }
    /// The elevations a slice can sit at: the highest ground down to the deepest layer under the lowest (`elevRange`).
    pub fn elev_range(&self) -> [f64; 2] {
        let (lo, hi) = self.z.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(*z), hi.max(*z)));
        [(lo - self.deepest()).floor(), hi.ceil()]
    }
    /// The layer a depth is in (`layerAt`).
    pub fn layer_at(&self, d: f64) -> usize {
        let mut l = 0;
        while l < self.nl - 1 && d >= self.bot_ft[l] {
            l += 1;
        }
        l
    }
    /// Which two layers a depth is read from, and how far from the first to
    /// the second (`blendOf`): its own layer alone, or between the middles of
    /// the two it lies between.
    pub fn blend_of(&self, depth: f64, blend: bool) -> (usize, usize, f64) {
        let nl = self.nl;
        if !blend {
            let l = self.layer_at(depth);
            return (l, l, 0.0);
        }
        if depth <= self.mid(0) {
            return (0, 0, 0.0);
        }
        if depth >= self.mid(nl - 1) {
            return (nl - 1, nl - 1, 0.0);
        }
        let mut l = 0;
        while l < nl - 2 && depth >= self.mid(l + 1) {
            l += 1;
        }
        (l, l + 1, (depth - self.mid(l)) / (self.mid(l + 1) - self.mid(l)))
    }
    /// The two ends of the colours (`autoRange`, for resistivity): the 2nd and
    /// 98th percentile of every measured value, each rounded to a number a
    /// legend can carry (`nice`).
    pub fn range(&self) -> [f64; 2] {
        let mut v: Vec<f64> = self.r.iter().map(|r| js_pow(10.0, sbmm_kernels::geom::js_log10(r.max(1e-3)))).filter(|v| v.is_finite()).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| -> f64 {
            if v.is_empty() {
                return f64::NAN;
            }
            let i = js_round(p * (v.len() - 1) as f64).max(0.0) as usize;
            v[i.min(v.len() - 1)]
        };
        let (lo, hi) = (pct(0.02), pct(0.98));
        if !(hi > lo) {
            return [0.0, 1.0];
        }
        [nice(lo), nice(hi)]
    }
}

/// A number to `figures` significant figures (`Number.prototype.toPrecision`, read back).
fn to_precision(v: f64, figures: usize) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    format!("{:.*e}", figures - 1, v).parse().unwrap_or(v)
}

/// js/geophys.js `nice`: a range's end to the nearest tenth of its own power of ten.
pub fn nice(v: f64) -> f64 {
    if !(v > 0.0) {
        return to_precision(v, 2);
    }
    let e = js_pow(10.0, sbmm_kernels::geom::js_log10(v).floor());
    to_precision(js_round(v / e * 10.0) / 10.0 * e, 3)
}

/// How the model is gridded: what a kept grid is kept under.
#[derive(Clone, Debug, PartialEq)]
pub struct How {
    pub method: TemMethod,
    pub vg: VgType,
    /// A variogram fitted to each layer, not one shared by all.
    pub per: bool,
    /// The grid's cell, and how far from a sounding the model is drawn, feet.
    pub cell: f64,
    pub blank: f64,
}

impl Default for How {
    /// js/geophys.js `DEF`.
    fn default() -> How {
        How { method: TemMethod::Krig, vg: VgType::Sph, per: false, cell: 20.0, blank: 60.0 }
    }
}

impl How {
    /// From a job's own words; anything it leaves out is the default.
    pub fn from_json(j: &Value) -> Result<How, String> {
        let d = How::default();
        let method = match j["method"].as_str() {
            None | Some("krig") => TemMethod::Krig,
            Some("mc") => TemMethod::Mc,
            Some("idw") => TemMethod::Idw,
            Some("nn") => TemMethod::Nn,
            Some(other) => return Err(format!("no such way of gridding: {other}")),
        };
        let vg = match j["vg"].as_str() {
            None | Some("sph") => VgType::Sph,
            Some("exp") => VgType::Exp,
            Some("gau") => VgType::Gau,
            Some(other) => return Err(format!("no such variogram: {other}")),
        };
        let num = |k: &str, d: f64, lo: f64, hi: f64| -> Result<f64, String> {
            match j[k].as_f64() {
                None => Ok(d),
                Some(v) if (lo..=hi).contains(&v) => Ok(v),
                Some(v) => Err(format!("{k} {v}: between {lo} and {hi} ft")),
            }
        };
        // the card's own limits: a cell of 10 to 50 ft, drawn 20 to 200 ft from a sounding
        Ok(How { method, vg, per: j["per"].as_bool().unwrap_or(d.per), cell: num("cell", d.cell, 10.0, 50.0)?, blank: num("blank", d.blank, 20.0, 200.0)? })
    }
    /// js/geophys.js `jobFor`: the contractor's own settings, their lengths in feet.
    pub fn job<'a>(&self, s: &'a Soundings) -> TemJob<'a> {
        let mut j = TemJob::new(&s.x, &s.y, &s.z, &s.r, s.nl);
        j.method = self.method;
        j.cell = self.cell;
        j.blank = self.blank;
        j.vg.kind = self.vg;
        j.vg.fit = true;
        j.vg.k = 16;
        j.vg.per = self.per;
        j.vg.lag = 8.0 * FT;
        j.vg.nb = 20;
        j.vg.rmin = 10.0 * FT;
        j.vg.rmax = 400.0 * FT;
        j.vg.rstep = 5.0 * FT;
        j.mc.t = Some(0.35);
        j.mc.it = 300;
        j.idw.p = 2.0;
        j.idw.k = 12;
        j
    }
    fn method_said(&self) -> &'static str {
        match self.method {
            TemMethod::Krig => "kriging",
            TemMethod::Mc => "minimum curvature",
            TemMethod::Idw => "inverse distance",
            TemMethod::Nn => "nearest sounding",
        }
    }
}

/// Where a slice is cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// So many feet below the ground, everywhere.
    Depth(f64),
    /// Level, at an elevation.
    Elev(f64),
}

/// A depth's value at a node (`baseAt`): log10 of the resistivity.
pub fn base_at(s: &Soundings, log: &[f32], id: usize, n: usize, depth: f64, blend: bool) -> f64 {
    let (l0, l1, f) = s.blend_of(depth, blend);
    if l0 == l1 {
        return log[l0 * n + id] as f64;
    }
    log[l0 * n + id] as f64 * (1.0 - f) + log[l1 * n + id] as f64 * f
}

/// A slice through a gridded model (`field` / `fieldNow`): log10 of the
/// resistivity at every node, in the grid's own order (the south row first);
/// NaN where the model does not reach — beyond the blanking distance, and,
/// for a level slice, above the ground or below the deepest layer.
pub fn slice(s: &Soundings, r: &TemResult, at: At, blend: bool) -> Vec<f32> {
    let n = r.nx * r.ny;
    let dm = s.deepest();
    (0..n)
        .map(|i| {
            if r.mask[i] == 0 {
                return f32::NAN;
            }
            match at {
                At::Depth(d) => base_at(s, &r.log, i, n, d, blend) as f32,
                At::Elev(e) => {
                    let d = r.surf[i] as f64 - e;
                    if d >= 0.0 && d <= dm {
                        base_at(s, &r.log, i, n, d, blend) as f32
                    } else {
                        f32::NAN
                    }
                }
            }
        })
        .collect()
}

/// The grid a slice is drawn on, as the engine takes one: a cell round every
/// node, the colours of a resistivity along the logarithm between the range's
/// two ends.
pub fn values(r: &TemResult, range: [f64; 2]) -> Values {
    scaled(r, range[0], range[1], true, "Ω·m", HYDRO.iter().copied())
}

/// A grid over the model's nodes on any scale: `ramp`'s colours evenly along
/// it (along its logarithm, on a log scale), least value first.
pub fn scaled<'a>(r: &TemResult, lo: f64, hi: f64, log: bool, unit: &str, ramp: impl ExactSizeIterator<Item = &'a str>) -> Values {
    let h = r.dx / 2.0;
    let n = ramp.len();
    let stops = ramp
        .enumerate()
        .map(|(k, c)| {
            let t = k as f64 / (n - 1) as f64;
            Stop { at: if log { lo * js_pow(hi / lo, t) } else { lo + (hi - lo) * t }, color: format!("{}{SLICE_ALPHA}", c.to_uppercase()) }
        })
        .collect();
    Values { chunk: String::new(), rect: [r.x0 - h, r.y0 - h, r.x0 + (r.nx - 1) as f64 * r.dx + h, r.y0 + (r.ny - 1) as f64 * r.dx + h], size: [r.nx as u32, r.ny as u32], lo, hi, log, unit: unit.into(), stops, names: Vec::new(), least: false }
}

/// A slice as resistivity, the north row first: what the engine draws and the pointer reads.
pub fn cells(r: &TemResult, log: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(log.len());
    for row in (0..r.ny).rev() {
        out.extend(log[row * r.nx..(row + 1) * r.nx].iter().map(|b| if b.is_nan() { f32::NAN } else { js_pow(10.0, *b as f64) as f32 }));
    }
    out
}

/// Slices a block of the model is made of when none is asked for: one every 3 ft of the record.
pub const BLOCK_LAYERS: usize = 128;

/// The model as a BLOCK, for the engine to show where the ground is cut open:
/// `layers` slices by depth, evenly from the ground down to the deepest layer
/// (each at the middle of its share of the record), every cell a step of the
/// slice's own scale — so a cell of the block is the colour the slice has
/// there — the north row first, 0 where the model does not reach.
/// The whole gridded model, for a file that carries all of it: the grid, the
/// layers' depths, and — as base64 of little-endian bytes — the model's
/// ground (`surf`, f32), where it reaches (`mask`, u8) and log10 of the
/// resistivity layer by layer (`log`, f32; NaN where there is none).
pub fn grid_json(s: &Soundings, r: &TemResult) -> Value {
    let b64 = |b: Vec<u8>| base64::engine::general_purpose::STANDARD.encode(b);
    let f32s = |v: &[f32]| b64(v.iter().flat_map(|x| x.to_le_bytes()).collect());
    json!({
        "nx": r.nx, "ny": r.ny, "x0": r.x0, "y0": r.y0, "dx": r.dx, "nl": r.nl, "top_ft": s.top_ft, "bot_ft": s.bot_ft,
        "method": match r.method { TemMethod::Krig => "krig", TemMethod::Mc => "mc", TemMethod::Idw => "idw", TemMethod::Nn => "nn" },
        "surf": f32s(&r.surf), "mask": b64(r.mask.clone()), "log": f32s(&r.log),
    })
}

pub fn volume_json(s: &Soundings, r: &TemResult, blend: bool, layers: usize) -> Value {
    let v = values(r, s.range());
    let deep = s.deepest();
    let mut steps: Vec<u8> = Vec::with_capacity(r.nx * r.ny * layers);
    for k in 0..layers {
        let log = slice(s, r, At::Depth((k as f64 + 0.5) / layers as f64 * deep), blend);
        steps.extend(cells(r, &log).iter().map(|c| v.step_of(*c as f64)));
    }
    json!({ "values": v, "layers": layers, "deep_ft": deep, "steps": base64::engine::general_purpose::STANDARD.encode(steps) })
}

fn thousands(v: f64, places: usize) -> String {
    let s = format!("{:.*}", places, v.abs());
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut w = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            w.push(',');
        }
        w.push(c);
    }
    format!("{}{w}{}{frac}", if v < 0.0 { "-" } else { "" }, if places > 0 { "." } else { "" })
}

/// A resistivity as it is said: three figures, no more decimals than that.
pub fn ohm(v: f64) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let places = if v >= 100.0 { 0 } else if v >= 10.0 { 1 } else { 2 };
    thousands(v, places)
}

/// A slice as the page takes it: the grid for the engine, and what to say of it.
pub fn slice_json(s: &Soundings, how: &How, r: &TemResult, at: At, blend: bool) -> Value {
    let log = slice(s, r, at, blend);
    let range = s.range();
    let cells = cells(r, &log);
    let mut have: Vec<f64> = cells.iter().filter(|c| !c.is_nan()).map(|c| *c as f64).collect();
    have.sort_by(|a, b| a.total_cmp(b));
    let pct = |p: f64| if have.is_empty() { f64::NAN } else { have[((have.len() - 1) as f64 * p).round() as usize] };
    let bytes: Vec<u8> = cells.iter().flat_map(|c| c.to_le_bytes()).collect();
    // what the slice is, in words
    let (said, layers) = match at {
        At::Depth(d) => {
            let (l0, l1, f) = s.blend_of(d, blend);
            let l = s.layer_at(d);
            (
                format!("{} ft below ground · layer {} of {} ({}–{} ft)", thousands(d, if d.fract() == 0.0 { 0 } else { 1 }), l + 1, s.nl, thousands(s.top_ft[l], 1), thousands(s.bot_ft[l], 1)),
                json!({ "in": l, "from": l0, "to": l1, "share": js_to_fixed(f, 3) }),
            )
        }
        At::Elev(e) => {
            // how far under the ground a level slice runs, over the nodes it holds
            let under = (0..r.nx * r.ny).filter(|i| !log[*i].is_nan()).map(|i| r.surf[i] as f64 - e).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
            let depth = if under.0 <= under.1 { format!(" · {} to {} ft below ground", thousands(under.0, 0), thousands(under.1, 0)) } else { String::new() };
            (format!("elevation {} ft{depth}", thousands(e, if e.fract() == 0.0 { 0 } else { 1 })), Value::Null)
        }
    };
    let vg = match how.method {
        TemMethod::Krig if how.per => format!(" · a {} variogram fitted to each layer", vg_said(r.vg.kind)),
        TemMethod::Krig => format!(" · {} variogram, range {} ft, nugget {} %", vg_said(r.vg.kind), thousands(r.vg.range, 0), thousands(r.vg.nug * 100.0, 0)),
        _ => String::new(),
    };
    let rows = vec![
        ["Slice".to_string(), said.clone()],
        ["Resistivity".to_string(), if have.is_empty() { "the model does not reach this slice".to_string() } else { format!("{} Ω·m at the middle · {} to {} for most of it", ohm(pct(0.5)), ohm(pct(0.1)), ohm(pct(0.9))) }],
        ["Model".to_string(), format!("{}{vg} · {}-ft grid · {} nodes within {} ft of a sounding", how.method_said(), thousands(how.cell, 0), thousands(r.nodes as f64, 0), thousands(how.blank, 0))],
    ];
    json!({
        "values": values(r, range),
        "cells": base64::engine::general_purpose::STANDARD.encode(bytes),
        "at": match at { At::Depth(d) => json!({ "depth": d }), At::Elev(e) => json!({ "elev": e }) },
        "blend": blend,
        "said": said,
        "layers": layers,
        "have": have.len(),
        "median": if have.is_empty() { Value::Null } else { json!(pct(0.5)) },
        "rows": rows,
        "note": format!("interpolated from {} soundings · the deepest layers are the least constrained · interpreted, planning-level", thousands(s.n as f64, 0)),
        "model": {
            "method": how.method.as_str(), "vg": how.vg.as_str(), "per": how.per, "cell": how.cell, "blank": how.blank,
            "nx": r.nx, "ny": r.ny, "nodes": r.nodes, "fitted": r.fitted,
            "variogram": { "kind": r.vg.kind.as_str(), "range_ft": r.vg.range, "nugget": r.vg.nug, "sill": r.vg.sill },
        },
        "depths": { "top_ft": s.top_ft, "bot_ft": s.bot_ft, "deepest_ft": s.deepest() },
        "elev": s.elev_range(),
        "range": range,
        "soundings": s.n,
    })
}

// ------------------------------------------------------------ derived maps --

/// js/temmaps.js: a depth map is bright where it is shallow; a thickness; an anisotropy.
pub const RAMP_D: [&str; 7] = ["#FFF3B0", "#F9C74F", "#F08A4B", "#C8553D", "#8A3F66", "#4A3470", "#1E2550"];
pub const RAMP_K: [&str; 7] = ["#E8F6F3", "#B5E2DB", "#7CC8C0", "#45A9A6", "#1F8587", "#0F5F68", "#083F4A"];
pub const RAMP_A: [&str; 7] = ["#F4F1EA", "#E3D3B8", "#D1AE7F", "#BF8750", "#A45F33", "#7F3F22", "#562715"];

/// What an interval is reduced to on the map (js/temmaps.js `SHOW_I`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IShow {
    /// The thickness-weighted mean of the logarithm: the middle of the three means.
    RhoG,
    /// Thickness over conductance: what current running along the layers meets.
    RhoL,
    /// What current crossing the layers meets.
    RhoT,
    /// Thickness over resistivity, summed: siemens.
    Cond,
    /// The square root of across over along: 1 is one material.
    Aniso,
}

/// What a top map shows (`SHOW_T`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TShow {
    Depth,
    Elev,
    Thick,
}

/// A map derived from the gridded model (js/temmaps.js): what a slice cannot say.
#[derive(Clone, Debug, PartialEq)]
pub enum Map {
    /// The layers between two depths below ground (`a < b`), or two elevations (`a > b`), as one value a node.
    Interval { datum: TemDatum, a: f64, b: f64, show: IShow },
    /// Where the model first crosses a resistivity going down from `from`: the top of the conductor (or of the resistor).
    Top { thr: f64, dir: TemDir, from: f64, show: TShow },
}

impl Map {
    /// From a job's own words; what it leaves out is the current app's own (`DEF`:
    /// the top 30 ft as its geometric mean; the top of what is below 10 ohm-m).
    pub fn from_json(j: &Value) -> Result<Map, String> {
        let num = |k: &str, d: f64| -> Result<f64, String> {
            match &j[k] {
                Value::Null => Ok(d),
                v => v.as_f64().filter(|v| v.is_finite()).ok_or(format!("{k} is not a number")),
            }
        };
        match j["what"].as_str() {
            None | Some("interval") => {
                let datum = match j["datum"].as_str() {
                    None | Some("depth") => TemDatum::Depth,
                    Some("elev") => TemDatum::Elev,
                    Some(other) => return Err(format!("an interval is between depths or elevations, not {other}")),
                };
                let (a, b) = if datum == TemDatum::Depth { (num("a", 0.0)?, num("b", 30.0)?) } else { (num("a", 1330.0)?, num("b", 1300.0)?) };
                let ok = if datum == TemDatum::Depth { a >= 0.0 && b > a } else { a > b };
                if !ok {
                    return Err("an interval runs down: from a depth to a greater one, or from an elevation to a lower one".into());
                }
                let show = match j["show"].as_str() {
                    None | Some("rhoG") => IShow::RhoG,
                    Some("rhoL") => IShow::RhoL,
                    Some("rhoT") => IShow::RhoT,
                    Some("cond") => IShow::Cond,
                    Some("aniso") => IShow::Aniso,
                    Some(other) => return Err(format!("an interval is not shown as {other}")),
                };
                Ok(Map::Interval { datum, a, b, show })
            }
            Some("top") => {
                let thr = num("thr", 10.0)?;
                let from = num("from", 0.0)?;
                if !(thr > 0.0) || from < 0.0 {
                    return Err("the top of a conductor is looked for under a resistivity above zero, from a depth of zero or more".into());
                }
                let dir = match j["dir"].as_str() {
                    None | Some("below") => TemDir::Below,
                    Some("above") => TemDir::Above,
                    Some(other) => return Err(format!("a resistivity is crossed going below or above, not {other}")),
                };
                let show = match j["show"].as_str() {
                    None | Some("depth") => TShow::Depth,
                    Some("elev") => TShow::Elev,
                    Some("thick") => TShow::Thick,
                    Some(other) => return Err(format!("a top is not shown as {other}")),
                };
                Ok(Map::Top { thr, dir, from, show })
            }
            Some(other) => Err(format!("no such map: {other}")),
        }
    }
}

/// `up5`: up to a whole step, and at least one.
fn up5(v: f64, s: f64) -> f64 {
    s.max((v / s).ceil() * s)
}
fn pct_of(n: usize, d: usize) -> f64 {
    if d > 0 {
        js_round(100.0 * n as f64 / d as f64)
    } else {
        0.0
    }
}
fn acres(ft2: f64) -> String {
    thousands(ft2 / 43560.0, 1)
}
fn north_first(r: &TemResult, a: &[f32]) -> Vec<f32> {
    (0..r.ny).rev().flat_map(|row| a[row * r.nx..(row + 1) * r.nx].iter().copied()).collect()
}

/// A derived map as the page takes it: the grid for the engine on its own
/// scale (js/temmaps.js `scaleNow`), the rows of its card (`rowsNow`), and the
/// one sentence that says what it found (`finding`).
pub fn map_json(s: &Soundings, how: &How, r: &TemResult, map: &Map, blend: bool) -> Result<Value, String> {
    let model = r.model(&s.top_ft, &s.bot_ft);
    let (values, cells, rows, said, title, kind): (Values, Vec<f32>, Vec<[String; 2]>, String, String, &str) = match map {
        Map::Interval { datum, a, b, show } => {
            let mut job = TemMapJob::new(model, TemMapWhat::Interval);
            (job.datum, job.a, job.b, job.min_cover) = (*datum, *a, *b, 0.5);
            let TemMapResult::Interval(m) = temmap(&job).map_err(|e| e.0)? else { return Err("the kernel answered another map".into()) };
            let words = if *datum == TemDatum::Elev { format!("{}–{} ft elevation", thousands(*b, 0), thousands(*a, 0)) } else { format!("{}–{} ft below ground", thousands(*a, 0), thousands(*b, 0)) };
            let st = &m.stats;
            if st.rho_g.n == 0 {
                return Err(format!("the model holds none of {words}"));
            }
            let (arr, stat, long): (&[f32], &TemStats, &str) = match show {
                IShow::RhoG => (&m.rho_g, &st.rho_g, "geometric-mean resistivity"),
                IShow::RhoL => (&m.rho_l, &st.rho_l, "resistivity along the layers"),
                IShow::RhoT => (&m.rho_t, &st.rho_t, "resistivity across the layers"),
                IShow::Cond => (&m.cond, &st.cond, "conductance"),
                IShow::Aniso => (&m.aniso, &st.aniso, "anisotropy"),
            };
            let values = match show {
                IShow::Aniso => scaled(r, 1.0, 1.1f64.max(up5(stat.p98, 0.05)), false, "anisotropy", RAMP_A.iter().copied()),
                IShow::Cond => {
                    let (mut lo, mut hi) = (nice(stat.p02), nice(stat.p98));
                    if !(hi > lo) {
                        (lo, hi) = (stat.min * 0.9, stat.max * 1.1);
                    }
                    // conductive is the same end of the colours as on the slice
                    scaled(r, lo, hi, true, "S", HYDRO.iter().rev().copied())
                }
                // a resistivity is on the slice's own colours, value for value
                _ => values(r, s.range()),
            };
            let q = |k: IShow| -> [String; 2] {
                match k {
                    IShow::RhoG => ["Geometric mean, median".into(), format!("{} Ω·m · {}–{}", ohm(st.rho_g.p50), ohm(st.rho_g.p10), ohm(st.rho_g.p90))],
                    IShow::RhoL => ["Along the layers, median".into(), format!("{} Ω·m · {}–{}", ohm(st.rho_l.p50), ohm(st.rho_l.p10), ohm(st.rho_l.p90))],
                    IShow::RhoT => ["Across the layers, median".into(), format!("{} Ω·m · {}–{}", ohm(st.rho_t.p50), ohm(st.rho_t.p10), ohm(st.rho_t.p90))],
                    IShow::Cond => ["Conductance, median".into(), format!("{} S · {}–{}", ohm(st.cond.p50), ohm(st.cond.p10), ohm(st.cond.p90))],
                    IShow::Aniso => ["Anisotropy, median · 98 %".into(), format!("{:.2} · {:.2}", st.aniso.p50, st.aniso.p98)],
                }
            };
            // the quantity on the map leads
            let mut rows = vec![q(*show), ["Interval".into(), words.clone()]];
            rows.extend([IShow::RhoG, IShow::RhoL, IShow::RhoT, IShow::Cond, IShow::Aniso].into_iter().filter(|k| k != show).map(q));
            rows.push(["Mapped".into(), format!("{} nodes · {} ac{}", thousands(m.n as f64, 0), acres(m.area_ft2), if m.partial > 0 { format!(" · {} left out, holding less than half of it", thousands(m.partial as f64, 0)) } else { String::new() })]);
            let an = st.aniso.p50;
            let lay = if an < 1.05 { "close to one material" } else if an < 1.2 { "mildly layered" } else { "strongly layered" };
            let said = format!("{words}: {} Ω·m at the median ({}–{} across the middle 80 %), {} S of conductance. Anisotropy {an:.2} — {lay}.", ohm(st.rho_g.p50), ohm(st.rho_g.p10), ohm(st.rho_g.p90), ohm(st.cond.p50));
            (values, north_first(r, arr), rows, said, format!("{words}, {long}"), "interval")
        }
        Map::Top { thr, dir, from, show } => {
            let mut job = TemMapJob::new(model, TemMapWhat::Top);
            (job.thr, job.dir, job.from, job.blend) = (*thr, *dir, *from, blend);
            let TemMapResult::Top(m) = temmap(&job).map_err(|e| e.0)? else { return Err("the kernel answered another map".into()) };
            let above = *dir == TemDir::Above;
            let what = if above { "resistor" } else { "conductor" };
            let words = format!("{} {} Ω·m{}", if above { "above" } else { "below" }, ohm(*thr), if *from > 0.0 { format!(", from {} ft down", thousands(*from, 0)) } else { String::new() });
            if m.found == 0 {
                return Err(format!("nothing {words} anywhere in the model"));
            }
            let all = m.found + m.never;
            let (arr, values): (&[f32], Values) = match show {
                TShow::Elev => {
                    let (lo, hi) = m.elev.iter().filter(|v| !v.is_nan()).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v as f64), hi.max(*v as f64)));
                    if !(lo <= hi) {
                        return Err("the model has no ground to give the top an elevation".into());
                    }
                    let lo = (lo / 10.0).floor() * 10.0;
                    (&m.elev, scaled(r, lo, (lo + 10.0).max((hi / 10.0).ceil() * 10.0), false, "ft elevation", RAMP_D.iter().rev().copied()))
                }
                TShow::Depth => (&m.depth, scaled(r, 0.0, up5(m.stats.depth.p98.max(5.0), 5.0), false, "ft below ground", RAMP_D.iter().copied())),
                TShow::Thick => (&m.thick, scaled(r, 0.0, up5(m.stats.thick.p98.max(5.0), 5.0), false, "ft thick", RAMP_K.iter().copied())),
            };
            let st = &m.stats;
            let d_row = ["Depth, median".to_string(), format!("{} ft · {}–{}", thousands(st.depth.p50, 1), thousands(st.depth.p10, 0), thousands(st.depth.p90, 0))];
            let k_row = ["Thickness, median".to_string(), format!("{} ft · {}–{}", thousands(st.thick.p50, 1), thousands(st.thick.p10, 0), thousands(st.thick.p90, 0))];
            let thick = *show == TShow::Thick;
            let start = if *from > 0.0 { "already so at the start depth" } else { "at the surface" };
            let rows = vec![
                if thick { k_row.clone() } else { d_row.clone() },
                ["Looking for".into(), words.clone()],
                ["Found".into(), format!("{} of {} nodes · {} ac ({} %)", thousands(m.found as f64, 0), thousands(all as f64, 0), acres(m.area_ft2), pct_of(m.found, all))],
                if thick { d_row } else { k_row },
                [if *from > 0.0 { "Already so at the start".into() } else { "At the surface".into() }, format!("{} nodes ({} %)", thousands(m.at_start_n as f64, 0), pct_of(m.at_start_n, m.found))],
                ["To the end of the record".into(), format!("{} nodes ({} %)", thousands(m.open_n as f64, 0), pct_of(m.open_n, m.found))],
            ];
            let said = format!("Ground {words} under {} % of the survey ({} ac): the top of the {what} at {} ft at the median, {} ft thick; {} % of it {start}.", pct_of(m.found, all), acres(m.area_ft2), thousands(st.depth.p50, 0), thousands(st.thick.p50, 0), pct_of(m.at_start_n, m.found));
            (values, north_first(r, arr), rows, said, format!("top of the {what}"), "top")
        }
    };
    let have = cells.iter().filter(|c| !c.is_nan()).count();
    let bytes: Vec<u8> = cells.iter().flat_map(|c| c.to_le_bytes()).collect();
    Ok(json!({
        "values": values,
        "cells": base64::engine::general_purpose::STANDARD.encode(bytes),
        "what": kind,
        "title": title,
        "said": said,
        "have": have,
        "rows": rows,
        "note": format!("thickness-weighted over the model's layers · {} · interpolated from {} soundings · interpreted, planning-level", how.method_said(), thousands(s.n as f64, 0)),
        "depths": { "top_ft": s.top_ft, "bot_ft": s.bot_ft, "deepest_ft": s.deepest() },
        "elev": s.elev_range(),
    }))
}

// -------------------------------------------------------------------- probe --

/// A value of a grid between its nodes (js/geophys.js `bilin`): none where
/// the nearest node has none; the others weighted as they are near.
pub fn bilin(f: &[f32], nx: usize, ny: usize, gx: f64, gy: f64) -> f64 {
    if f[(js_round(gy) as usize).min(ny - 1) * nx + (js_round(gx) as usize).min(nx - 1)].is_nan() {
        return f64::NAN;
    }
    let (ix, iy) = ((gx.floor() as isize).clamp(0, nx as isize - 2) as usize, (gy.floor() as isize).clamp(0, ny as isize - 2) as usize);
    let (fx, fy) = (gx - ix as f64, gy - iy as f64);
    let v = [f[iy * nx + ix], f[iy * nx + ix + 1], f[(iy + 1) * nx + ix], f[(iy + 1) * nx + ix + 1]];
    let w = [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy];
    let (mut sum, mut sw) = (0.0, 0.0);
    for k in 0..4 {
        if !v[k].is_nan() {
            sum += v[k] as f64 * w[k];
            sw += w[k];
        }
    }
    if sw > 0.0 { sum / sw } else { f64::NAN }
}

/// How far a boring may be from a point and still be read beside it (js/geophys.js `probe`).
const BORING_FT: f64 = 150.0;

/// What the model says down one point of the ground (js/geophys.js `probe`):
/// its value at the slice, the model layer by layer, the model's own ground,
/// the nearest sounding and what IT measured at that depth (measured, against
/// interpolated), and the nearest boring's logged contact where one is near.
pub fn probe_json(s: &Soundings, r: &TemResult, refd: Option<&Reference>, x: f64, y: f64, at: At, blend: bool) -> Result<Value, String> {
    let (gx, gy) = ((x - r.x0) / r.dx, (y - r.y0) / r.dx);
    // a node is the middle of its cell, so the slice is drawn half a cell past the outer nodes: a point
    // there is on the slice, and reads its edge
    let (mx, my) = ((r.nx - 1) as f64, (r.ny - 1) as f64);
    if !(gx >= -0.5 && gy >= -0.5 && gx <= mx + 0.5 && gy <= my + 0.5) {
        return Err("outside the survey".into());
    }
    let (gx, gy) = (gx.clamp(0.0, mx), gy.clamp(0.0, my));
    let n = r.nx * r.ny;
    let down: Vec<f64> = (0..r.nl).map(|l| bilin(&r.log[l * n..(l + 1) * n], r.nx, r.ny, gx, gy)).collect();
    if down[0].is_nan() {
        return Err("the model does not reach here: no sounding within its reach".into());
    }
    let ground = bilin(&r.surf, r.nx, r.ny, gx, gy);
    let depth = match at {
        At::Depth(d) => d,
        At::Elev(e) => ground - e,
    };
    let inside = depth >= 0.0 && depth <= s.deepest();
    let read = |of: &dyn Fn(usize) -> f64, d: f64| -> f64 {
        let (l0, l1, f) = s.blend_of(d, blend);
        if l0 == l1 { of(l0) } else { of(l0) * (1.0 - f) + of(l1) * f }
    };
    let value = inside.then(|| js_pow(10.0, read(&|l| down[l], depth)));
    // the nearest sounding: where the model is measured, not interpolated
    let k = (0..s.n).min_by(|a, b| ((s.x[*a] - x).hypot(s.y[*a] - y)).total_cmp(&(s.x[*b] - x).hypot(s.y[*b] - y))).expect("there are soundings");
    let far = (s.x[k] - x).hypot(s.y[k] - y);
    let own = |l: usize| sbmm_kernels::geom::js_log10(s.r[k * s.nl + l].max(1e-3));
    let measured = inside.then(|| js_pow(10.0, read(&own, depth)));
    let boring = refd.and_then(|f| f.holes.iter().map(|h| (h, (h.x - x).hypot(h.y - y))).filter(|(_, d)| *d <= BORING_FT).min_by(|a, b| a.1.total_cmp(&b.1)));
    let layer = s.layer_at(depth.max(0.0));
    let mut rows: Vec<[String; 2]> = Vec::new();
    match value {
        Some(v) => rows.push(["At the slice".into(), format!("{} Ω·m · {} ft down · layer {} of {}", ohm(v), thousands(depth, if (depth - depth.round()).abs() < 0.05 { 0 } else { 1 }), layer + 1, s.nl)]),
        None => rows.push(["At the slice".into(), if depth < 0.0 { format!("the slice is {} ft above the ground here", thousands(-depth, 0)) } else { format!("the slice is below the record here ({} ft down)", thousands(depth, 0)) }]),
    }
    rows.push(["Ground".into(), format!("{} ft · the model's own", thousands(ground, 1))]);
    rows.push(["Nearest sounding".into(), format!("{} · {} ft away{}", s.id[k], thousands(far, 0), measured.map_or(String::new(), |m| format!(" · measured {} Ω·m at that depth", ohm(m))))]);
    if let Some((h, d)) = boring {
        let class = if !inside { String::new() } else if depth < h.d { " · waste at this depth, by its log".into() } else { " · native at this depth, by its log".into() };
        rows.push(["Nearest boring".into(), format!("{} · {} ft away · native contact logged at {} ft{class}", h.id, thousands(d, 0), thousands(h.d, 1))]);
    }
    let (lo, hi) = down.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    rows.push(["Down the point".into(), format!("{} to {} Ω·m over {} ft", ohm(js_pow(10.0, lo)), ohm(js_pow(10.0, hi)), thousands(s.deepest(), 0))]);
    Ok(json!({
        "x": x, "y": y, "ground_ft": ground, "depth_ft": depth, "value": value, "layer": layer,
        "profile": { "top_ft": s.top_ft, "bot_ft": s.bot_ft, "model": down.iter().map(|b| js_pow(10.0, *b)).collect::<Vec<_>>(), "sounding": (0..s.nl).map(|l| s.r[k * s.nl + l]).collect::<Vec<_>>() },
        "near": { "id": s.id[k], "feature": k, "dist_ft": far, "value": measured },
        "boring": boring.map(|(h, d)| json!({ "id": h.id, "dist_ft": d, "contact_ft": h.d })),
        "rows": rows,
        "note": "the model is interpolated between soundings; the sounding's own line is what was measured · interpreted, planning-level",
    }))
}

// ---------------------------------------------------------- interpretations --

/// The pack's key for what the interpretations read beside the model.
pub const REF: &str = "g/tem_ref";
/// js/teminterp.js: a thickness of waste; a standard error.
pub const RAMP_T: [&str; 7] = ["#FFF1BF", "#FDD589", "#F9AE52", "#EB7F2E", "#C9561D", "#963813", "#5E230B"];
pub const RAMP_E: [&str; 6] = ["#E6F0F4", "#B8D2DF", "#88B3CA", "#5A93B4", "#33729A", "#1C5177"];
/// The band map's colours (the slice's, less its last).
const HYDRO_BAND: usize = 10;

/// What the interpretations read beside the model: the borings' logged native
/// contacts, EA's water bodies, and the impoundment's surveyed water level.
pub struct Reference {
    pub holes: Vec<WasteHole>,
    pub water: Vec<(String, Vec<[f64; 2]>)>,
    pub level: Option<f64>,
}

impl Reference {
    pub fn from_json(text: &str) -> Result<Reference, String> {
        let d: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let holes = d["holes"].as_array().map(|a| a.iter().filter_map(|h| Some(WasteHole { id: h["id"].as_str()?.to_string(), x: h["x"].as_f64()?, y: h["y"].as_f64()?, d: h["d"].as_f64()? })).collect()).unwrap_or_default();
        let water = d["water"]
            .as_array()
            .map(|a| a.iter().filter_map(|w| Some((w["name"].as_str()?.to_string(), w["ring"].as_array()?.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect::<Vec<_>>()))).filter(|(_, r)| r.len() >= 3).collect())
            .unwrap_or_default();
        Ok(Reference { holes, water, level: d["water_level_ft"].as_f64() })
    }
    /// `tiRing`: the first water body of that name.
    pub fn ring(&self, name: &str) -> Option<&[[f64; 2]]> {
        self.water.iter().find(|(n, _)| n == name).map(|(_, r)| r.as_slice())
    }
    /// `holesNear`: every logged native contact within 400 ft of the grid.
    pub fn holes_near(&self, r: &TemResult) -> Vec<WasteHole> {
        let pad = 400.0;
        let (x1, y1) = (r.x0 + (r.nx - 1) as f64 * r.dx, r.y0 + (r.ny - 1) as f64 * r.dx);
        self.holes.iter().filter(|h| h.x >= r.x0 - pad && h.x <= x1 + pad && h.y >= r.y0 - pad && h.y <= y1 + pad).cloned().collect()
    }
    /// `dryMask`: the model's nodes less those under open water — a thickness
    /// of waste under the impoundment or the lake is not a quantity anyone
    /// digs. Answers the mask and how many nodes it took out.
    pub fn dry_mask(&self, r: &TemResult) -> (Vec<u8>, usize) {
        let mut dry = r.mask.clone();
        let mut wet = 0;
        for id in 0..r.nx * r.ny {
            let (x, y) = (r.x0 + (id % r.nx) as f64 * r.dx, r.y0 + (id / r.nx) as f64 * r.dx);
            if dry[id] != 0 && self.water.iter().any(|(_, ring)| point_in_poly(x, y, ring)) {
                dry[id] = 0;
                wet += 1;
            }
        }
        (dry, wet)
    }
    /// `masksFor`: the model's nodes inside a water body.
    fn nodes_in(&self, r: &TemResult, ring: &[[f64; 2]]) -> Vec<u8> {
        (0..r.nx * r.ny).map(|id| (r.mask[id] != 0 && point_in_poly(r.x0 + (id % r.nx) as f64 * r.dx, r.y0 + (id / r.nx) as f64 * r.dx, ring)) as u8).collect()
    }
}

/// What the base-of-waste map shows: the thickness, or its standard error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WasteShow {
    Thick,
    Se,
}

fn grid_out(values: &Values, cells: &[f32]) -> (String, usize) {
    let bytes: Vec<u8> = cells.iter().flat_map(|c| c.to_le_bytes()).collect();
    (base64::engine::general_purpose::STANDARD.encode(bytes), cells.iter().filter(|c| !c.is_nan()).count() * (values.size[0] > 0) as usize)
}

/// The base of waste (js/teminterp.js `runWaste`, `wasteRows`, `wasteFinding`):
/// the borings' logged native contacts kriged over the dry survey footprint,
/// with the TEM's break depth as a drift only where it earns its place.
pub fn waste_json(s: &Soundings, r: &TemResult, refd: &Reference, method: WasteMethod, targets: usize, show: WasteShow) -> Result<Value, String> {
    let (dry, wet) = refd.dry_mask(r);
    let mut model = r.model(&s.top_ft, &s.bot_ft);
    model.mask = &dry;
    let mut job = TemWasteJob::new(model, refd.holes_near(r));
    (job.method, job.targets) = (method, Some(targets));
    let w = temwaste(&job).map_err(|e| e.0)?;
    let (Some(b), Some(t)) = (w.cv.borings, w.cv.tem) else { return Err("too few borings inside the survey to say how well a map of them holds".into()) };
    let m = if w.method == WasteMethod::Tem { t } else { b };
    let values = match show {
        WasteShow::Se => scaled(r, 0.0, up5(w.se.iter().filter(|v| !v.is_nan()).fold(0.0f64, |a, v| a.max(*v as f64)), 5.0), false, "ft, standard error", RAMP_E.iter().copied()),
        WasteShow::Thick => {
            let mn = w.depth.iter().filter(|v| !v.is_nan()).fold(f64::INFINITY, |a, v| a.min(*v as f64));
            let lo = if mn.is_finite() { ((mn / 5.0).floor() * 5.0).max(0.0) } else { 0.0 };
            scaled(r, lo, (lo + 5.0).max(up5(w.max_ft, 5.0)), false, "ft of waste", RAMP_T.iter().copied())
        }
    };
    let cells = north_first(r, if show == WasteShow::Se { &w.se } else { &w.depth });
    let (grid, have) = grid_out(&values, &cells);
    let inside = w.holes.iter().filter(|h| h.in_survey).count();
    let used = |k: WasteMethod| if w.method == k { " · used" } else { "" };
    let word = |k: WasteMethod| match k {
        WasteMethod::Tem => "borings + TEM",
        _ => "borings only",
    };
    let rows = vec![
        ["Waste volume".to_string(), format!("{} yd³ · over the {} dry acres of the survey footprint", crate::two_figures(w.volume_yd3), acres(w.cells as f64 * w.dx * w.dx))],
        ["Waste ≥ 1 ft thick".into(), format!("{} ac", acres(w.area_ft2))],
        ["Thickness, mean · max".into(), format!("{} · {} ft", thousands(w.mean_ft, 1), thousands(w.max_ft, 1))],
        ["Map from".into(), format!("{} · {} holes{}", word(w.method), m.holes, if w.asked == WasteMethod::Auto { " · chosen by cross-validation" } else { "" })],
        ["Error, borings only".into(), format!("±{} ft{}", thousands(b.rmse, 1), used(WasteMethod::Borings))],
        ["Error, borings + TEM".into(), format!("±{} ft{}", thousands(t.rmse, 1), used(WasteMethod::Tem))],
        ["Error, average of holes".into(), format!("±{} ft", thousands(w.cv.mean.rmse, 1))],
        ["TEM break vs contact".into(), format!("r = {} · {} holes", t.r.map_or("—".into(), |v| thousands(v, 2)), t.holes)],
        ["Variogram".into(), format!("exponential · {} ft · nugget {} %", thousands(m.range, 0), js_round(m.nug_ratio * 100.0))],
    ];
    let (said, kind) = if w.method == WasteMethod::Tem {
        (format!("TEM improves the map: ±{} ft against ±{} ft from the borings alone.", thousands(t.rmse, 1), thousands(b.rmse, 1)), "tem")
    } else if b.rmse.min(t.rmse) >= w.cv.mean.rmse * 0.95 {
        (format!("Between holes the logged base varies more than {} borings resolve: the map's error is ±{} ft against ±{} ft for their plain average, and the TEM does not close the gap (±{} ft).", w.cv.mean.n, thousands(b.rmse, 1), thousands(w.cv.mean.rmse, 1), thousands(t.rmse, 1)), "flat")
    } else {
        (format!("TEM does not improve on the borings here: ±{} ft against ±{} ft.", thousands(t.rmse, 1), thousands(b.rmse, 1)), "borings")
    };
    Ok(json!({
        "values": values, "cells": grid, "have": have, "rows": rows, "said": said, "finding": kind,
        "note": format!("logged native contacts, leave-one-out over the {inside} holes inside the survey · {wet} nodes under open water left out · planning-level, 2 significant figures · interpreted"),
        "method": w.method.as_str(),
        "holes": w.holes.iter().map(|h| json!({ "id": h.id, "x": h.x, "y": h.y, "d": h.d, "in_survey": h.in_survey, "loo": h.loo })).collect::<Vec<_>>(),
        "targets": w.targets.iter().map(|t| json!({ "x": t.x, "y": t.y, "depth_ft": t.depth, "se_ft": t.se })).collect::<Vec<_>>(),
    }))
}

/// The conductive zones (`runSeep`, `seepRows`, `seepFinding`): the harmonic-mean
/// resistivity of a band of elevations below the impoundment's surveyed water
/// (`top` to `bot` ft under it), what of it is conductive (under `thr` ohm-m,
/// or the band's most conductive tenth when that is not above zero), and the
/// least-resistive way from the impoundment to the lake.
pub fn seep_json(s: &Soundings, r: &TemResult, refd: &Reference, top: f64, bot: f64, thr: f64) -> Result<Value, String> {
    let level = refd.level.ok_or("the impoundment's surveyed water level is not in this pack")?;
    let (Some(herman), Some(lake)) = (refd.ring("Herman Impoundment"), refd.ring("Clear Lake")) else { return Err("the impoundment or the lake is not among this pack's water bodies".into()) };
    let (src, dst) = (refd.nodes_in(r, herman), refd.nodes_in(r, lake));
    let mut job = TemSeepJob::new(r.model(&s.top_ft, &s.bot_ft), level - top, level - bot);
    (job.thr, job.src, job.dst) = (thr.max(0.0), Some(src.as_slice()), Some(dst.as_slice()));
    let z = temseep(&job).map_err(|e| e.0)?;
    let mut v: Vec<f64> = z.rho.iter().filter(|x| x.is_finite()).map(|x| *x as f64).collect();
    if v.is_empty() {
        return Err("the model does not reach this band".into());
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f64| v[(js_round(f * (v.len() - 1) as f64) as usize).min(v.len() - 1)];
    let (mut lo, mut hi) = (to_precision(q(0.02), 2), to_precision(q(0.98), 2));
    if !(hi > lo) {
        (lo, hi) = (z.stats.min * 0.9, z.stats.max * 1.1);
    }
    let values = scaled(r, lo, hi, true, "Ω·m", HYDRO.iter().take(HYDRO_BAND).copied());
    let cells = north_first(r, &z.rho);
    let (grid, have) = grid_out(&values, &cells);
    let band = format!("{}–{} ft elevation", thousands(level - bot, 0), thousands(level - top, 0));
    let mut rows = vec![
        ["Band".to_string(), format!("{band} · {}–{} ft below the impoundment's water, {} ft", thousands(top, 0), thousands(bot, 0), thousands(level, 2))],
        ["Conductive below".into(), format!("{} Ω·m · {}", ohm(z.thr), if z.thr_auto { "the band's most conductive tenth" } else { "set by hand" })],
    ];
    match &z.route {
        Some(p) => rows.extend([
            ["Lowest connecting ρ".to_string(), format!("{} Ω·m", ohm(p.bottleneck))],
            ["Route length".into(), format!("{} ft", thousands(p.length_ft, 0))],
            ["Route median ρ".into(), format!("{} Ω·m", ohm(p.median))],
            ["Route below threshold".into(), format!("{} %", js_round(p.below_frac * 100.0))],
        ]),
        None => rows.push(["Route".into(), "none in this band".into()]),
    }
    rows.extend([
        ["Conductive area".to_string(), format!("{} ac", acres(z.area_ft2))],
        ["Zones joining both".into(), if z.linked_zones > 0 { z.linked_zones.to_string() } else { "none".into() }],
        ["Band median ρ".into(), format!("{} Ω·m · {} nodes", ohm(z.stats.p50), thousands(z.stats.n as f64, 0))],
        ["Band 10–90 %".into(), format!("{}–{} Ω·m", ohm(z.stats.p10), ohm(z.stats.p90))],
    ]);
    let (said, kind) = match &z.route {
        None => ("The model does not reach both waters in this band.".to_string(), "none"),
        Some(_) if z.linked_zones > 0 => (format!("A continuous zone below {} Ω·m joins the Herman impoundment to Clear Lake in this band.", ohm(z.thr)), "joined"),
        Some(p) => {
            let rel = p.bottleneck / z.stats.p50;
            if rel < 1.0 {
                (format!("The most conductive connection reaches {} Ω·m at its worst point — {} % below the band's median of {} Ω·m.", ohm(p.bottleneck), js_round((1.0 - rel) * 100.0), ohm(z.stats.p50)), "path")
            } else {
                (format!("The most conductive connection reaches {} Ω·m at its worst point — no lower than the band's median of {} Ω·m.", ohm(p.bottleneck), ohm(z.stats.p50)), "weak")
            }
        }
    };
    Ok(json!({
        "values": values, "cells": grid, "have": have, "rows": rows, "said": said, "finding": kind,
        "note": format!("harmonic mean over the band · the impoundment's water as surveyed, {} ft · interpreted, planning-level", thousands(level, 2)),
        "threshold": z.thr, "linked": z.linked_zones,
        "route": z.route.as_ref().map(|p| json!({ "pts": p.pts, "length_ft": p.length_ft, "bottleneck": p.bottleneck, "at": p.at, "median": p.median })),
    }))
}

// ------------------------------------------------------------- calibration --

/// The key prefix of the borings' logs in the pack: one chunk a hole, the source's own JSON.
pub const LOGS: &str = "l/";

/// What the calibration reads of a boring's log: where it is, how deep it
/// went, and its two logged contacts (feet below ground).
#[derive(Clone, Debug, PartialEq)]
pub struct CalHole {
    pub id: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub depth: Option<f64>,
    pub native: Option<f64>,
    pub rock: Option<f64>,
}

impl CalHole {
    /// From a hole's log as the pack carries it (data/borings_logs.json, one hole).
    pub fn from_log(text: &str) -> Result<CalHole, String> {
        let h: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let f = |v: &Value| v.as_f64().filter(|v| v.is_finite());
        Ok(CalHole { id: h["id"].as_str().ok_or("a log with no id")?.to_string(), x: f(&h["x"]), y: f(&h["y"]), depth: f(&h["depth"]), native: f(&h["contacts"]["native_contact"]), rock: f(&h["contacts"]["bedrock_top"]) })
    }
    /// js/geophys.js `bandsOfHole`: the hole's classes by its LOGGED CONTACTS —
    /// waste from the ground to the native contact, native from there to the
    /// top of bedrock (or the bottom of the hole), bedrock from there down.
    pub fn bands(&self) -> Vec<(usize, f64, f64)> {
        let dp = self.depth.unwrap_or(0.0);
        let mut out = Vec::new();
        if let Some(nat) = self.native {
            if nat > 0.0 {
                out.push((0, 0.0, nat.min(dp)));
            }
            let nb = self.rock.map_or(dp, |r| r.min(dp));
            if nb > nat {
                out.push((1, nat, nb));
            }
        }
        if let Some(rock) = self.rock {
            if dp > rock {
                out.push((2, rock, dp));
            }
        }
        out
    }
}

/// Holes in the order the source lists them: SB-1, SB-2 … SB-6A, SB-7 … (the
/// number, then what follows it), which a sort of the keys as text is not.
pub fn hole_order(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (String, u64, String) {
        let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        let j = s[i..].find(|c: char| !c.is_ascii_digit()).map_or(s.len(), |k| i + k);
        (s[..i].to_string(), s[i..j].parse().unwrap_or(0), s[j..].to_string())
    };
    split(a).cmp(&split(b))
}

/// The classes a boring logs, in the order they are said.
pub const CLASSES: [&str; 3] = ["waste", "native", "bedrock"];

/// The model at a point (grid units) and a depth (js/geophys.js `gridValue`):
/// log10 of the resistivity; NaN off the grid or where the model does not reach.
pub fn grid_value(s: &Soundings, r: &TemResult, gx: f64, gy: f64, depth: f64, blend: bool) -> f64 {
    if gx < 0.0 || gy < 0.0 || gx > (r.nx - 1) as f64 || gy > (r.ny - 1) as f64 {
        return f64::NAN;
    }
    let n = r.nx * r.ny;
    let (l0, l1, f) = s.blend_of(depth, blend);
    let a = bilin(&r.log[l0 * n..(l0 + 1) * n], r.nx, r.ny, gx, gy);
    // `!(f > 0)`: at a layer's own middle the next layer is not read at all (a NaN there must not reach)
    if l1 == l0 || !(f > 0.0) {
        return a;
    }
    let b = bilin(&r.log[l1 * n..(l1 + 1) * n], r.nx, r.ny, gx, gy);
    a * (1.0 - f) + b * f
}

/// `median`: the middle of the sorted values (the upper one of an even count).
fn median_of(a: &[f64]) -> f64 {
    let mut s = a.to_vec();
    s.sort_by(|x, y| x.total_cmp(y));
    s.get(s.len() >> 1).copied().unwrap_or(f64::NAN)
}
/// `quant`: the value at a share of the sorted values, rounded to the nearest one.
fn quant_of(a: &[f64], p: f64) -> f64 {
    let mut s = a.to_vec();
    s.sort_by(|x, y| x.total_cmp(y));
    if s.is_empty() {
        return f64::NAN;
    }
    s[(js_round(p * (s.len() - 1) as f64).max(0.0) as usize).min(s.len() - 1)]
}

/// One boring against the model: the median of the model down each class it logged, and how many feet it read.
pub struct CalRow {
    pub id: String,
    pub native: Option<f64>,
    pub rock: Option<f64>,
    pub depth: Option<f64>,
    pub sounding: String,
    pub sounding_ft: f64,
    pub med: [Option<f64>; 3],
    pub n: [usize; 3],
}
/// A class pooled over the holes: feet sampled, holes, median and quartiles (Ω·m).
pub struct CalClass {
    pub samples: usize,
    pub holes: usize,
    pub median: Option<f64>,
    pub p25: Option<f64>,
    pub p75: Option<f64>,
}
/// The one resistivity that best tells waste from native.
pub struct CalThreshold {
    pub rho: f64,
    pub above: bool,
    pub acc: f64,
}
pub struct Calibration {
    pub holes: Vec<CalRow>,
    pub classes: [CalClass; 3],
    pub threshold: Option<CalThreshold>,
    /// The same question asked of depth alone, over the same feet: the one depth
    /// that best tells waste from native, with no model in it. (`rho` is a depth
    /// here, feet; waste is above it or below it.) The current app does not ask
    /// it: waste lies on native everywhere, so depth tells them apart by itself,
    /// and a model that does no better than depth has not told them apart.
    pub by_depth: Option<CalThreshold>,
}

/// The one value that best parts `w` from `n` by balanced accuracy, either way
/// round: every distinct value tried, the first best kept. `above`: `w` is over it.
fn part(w: &[f64], n: &[f64], mut cand: Vec<f64>) -> Option<(f64, bool, f64)> {
    if w.len() < 5 || n.len() < 5 {
        return None;
    }
    cand.sort_by(|a, b| a.total_cmp(b));
    cand.dedup();
    let (wn, nn) = (w.len() as f64, n.len() as f64);
    let mut best: Option<(f64, bool, f64)> = None;
    for t in cand {
        let wl = w.iter().filter(|v| **v < t).count() as f64 / wn;
        let nl = n.iter().filter(|v| **v < t).count() as f64 / nn;
        let (below, above) = ((wl + (1.0 - nl)) / 2.0, ((1.0 - wl) + nl) / 2.0);
        let (acc, up) = if below >= above { (below, false) } else { (above, true) };
        if best.as_ref().is_none_or(|b| acc > b.2) {
            best = Some((t, up, acc));
        }
    }
    best
}

/// The model against the borings (js/geophys.js `calibrate`): every boring
/// inside the survey sampled every foot down each of its logged class bands,
/// a median per hole and class, the pooled median and quartiles per class,
/// and the one resistivity that best separates waste from native by balanced
/// accuracy, either way round. The current app's own arithmetic, moved: the
/// half-foot start, the strict `<` at a band's foot, the rounding of a
/// candidate threshold to three places, the first best kept.
pub fn calibrate(s: &Soundings, r: &TemResult, logs: &[CalHole], blend: bool) -> Calibration {
    let dm = s.deepest();
    let mut holes = Vec::new();
    let mut pool: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    // how deep each of those was read, in the same order
    let mut deep: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for h in logs {
        let (Some(x), Some(y)) = (h.x, h.y) else { continue };
        let (gx, gy) = ((x - r.x0) / r.dx, (y - r.y0) / r.dx);
        if !grid_value(s, r, gx, gy, 5.0, blend).is_finite() {
            continue;
        }
        // `nearestSounding`: the first of the nearest, by `Math.hypot` (not the platform's: they part in the last bit)
        let far = |i: usize| sbmm_kernels::geom::hypot(s.x[i] - x, s.y[i] - y);
        let k = (0..s.n).min_by(|a, b| far(*a).total_cmp(&far(*b))).expect("there are soundings");
        let mut row = CalRow { id: h.id.clone(), native: h.native, rock: h.rock, depth: h.depth, sounding: s.id[k].clone(), sounding_ft: far(k), med: [None; 3], n: [0; 3] };
        for (cls, a, b) in h.bands() {
            let mut vals = Vec::new();
            let mut d = a + 0.5;
            while d < b.min(dm) {
                let v = grid_value(s, r, gx, gy, d, blend);
                if v.is_finite() {
                    vals.push(v);
                    deep[cls].push(d);
                }
                d += 1.0;
            }
            if vals.is_empty() {
                continue;
            }
            row.med[cls] = Some(js_pow(10.0, median_of(&vals)));
            row.n[cls] = vals.len();
            pool[cls].extend_from_slice(&vals);
        }
        holes.push(row);
    }
    let class = |c: usize| {
        let a = &pool[c];
        let some = |v: f64| (!a.is_empty()).then(|| js_pow(10.0, v));
        CalClass { samples: a.len(), holes: holes.iter().filter(|h| h.med[c].is_some()).count(), median: some(median_of(a)), p25: some(quant_of(a, 0.25)), p75: some(quant_of(a, 0.75)) }
    };
    let classes = [class(0), class(1), class(2)];
    // every distinct pooled value (to three places) tried as a cut, both ways round; and every depth
    let threshold = part(&pool[0], &pool[1], pool[0].iter().chain(&pool[1]).map(|v| js_to_fixed(*v, 3)).collect()).map(|(t, above, acc)| CalThreshold { rho: js_pow(10.0, t), above, acc });
    let by_depth = part(&deep[0], &deep[1], deep[0].iter().chain(&deep[1]).copied().collect()).map(|(t, above, acc)| CalThreshold { rho: t, above, acc });
    Calibration { holes, classes, threshold, by_depth }
}

/// The calibration as the page takes it: the per-hole rows, the classes, the
/// threshold, and what to say of them. `Err` in words where there is nothing
/// to say: no boring inside the survey.
pub fn calibration_json(s: &Soundings, how: &How, r: &TemResult, logs: &[CalHole], blend: bool) -> Result<Value, String> {
    let c = calibrate(s, r, logs, blend);
    if c.holes.is_empty() {
        return Err("no 2025 boring lies inside the TEM survey".into());
    }
    let n = c.holes.len();
    let n = format!("{n} boring{}", if n == 1 { "" } else { "s" });
    let side = |t: &CalThreshold| if t.above { ("above", "below") } else { ("below", "above") };
    // the two scores in one line, and only what follows from both: a model worth no more than depth has not told waste from native
    let pc = |v: f64| js_round(v * 100.0);
    let scores = c.threshold.as_ref().map(|t| match &c.by_depth {
        Some(d) => format!("{} % balanced accuracy · {} % by depth alone, waste {} {} ft", pc(t.acc), pc(d.acc), if d.above { "below" } else { "above" }, thousands(d.rho, 0)),
        None => format!("{} % balanced accuracy", pc(t.acc)),
    });
    let verdict = match (&c.threshold, &c.by_depth) {
        (Some(t), Some(d)) if t.acc <= d.acc => Some("the resistivity tells waste from native no better than depth does"),
        (Some(_), Some(_)) => Some("the resistivity tells waste from native better than depth does"),
        _ => None,
    };
    let said = match &c.threshold {
        Some(t) => format!("{n} inside the survey: waste reads {} {} Ω·m, native {} it — {}{}", side(t).0, ohm(t.rho), side(t).1, scores.as_deref().unwrap_or(""), verdict.map_or(String::new(), |v| format!(": {v}"))),
        None => format!("{n} inside the survey: too few feet of waste or native read to set a threshold between them"),
    };
    let mut rows: Vec<[String; 2]> = CLASSES
        .iter()
        .zip(&c.classes)
        .map(|(name, k)| {
            let word = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
            match (k.median, k.p25, k.p75) {
                (Some(m), Some(a), Some(b)) => [word, format!("{} Ω·m · quartiles {}–{} · {} holes, {} ft", ohm(m), ohm(a), ohm(b), k.holes, thousands(k.samples as f64, 0))],
                _ => [word, "not logged inside the survey".into()],
            }
        })
        .collect();
    if let Some(t) = &c.threshold {
        rows.push(["Waste against native".into(), format!("waste {} {} Ω·m · {}", side(t).0, ohm(t.rho), scores.as_deref().unwrap_or(""))]);
    }
    if let Some(v) = verdict {
        rows.push(["So".into(), v.into()]);
    }
    rows.push(["Model".into(), format!("{} · {}-ft grid · {}", how.method_said(), thousands(how.cell, 0), if blend { "blended between layers" } else { "each layer alone" })]);
    let opt = |v: Option<f64>| v.map_or(Value::Null, |v| json!(v));
    Ok(json!({
        "holes": c.holes.iter().map(|h| json!({
            "id": h.id, "native_ft": opt(h.native), "rock_ft": opt(h.rock), "depth_ft": opt(h.depth),
            "sounding": h.sounding, "sounding_ft": h.sounding_ft,
            "med": { "waste": opt(h.med[0]), "native": opt(h.med[1]), "bedrock": opt(h.med[2]) },
            "n": { "waste": h.n[0], "native": h.n[1], "bedrock": h.n[2] },
        })).collect::<Vec<_>>(),
        "classes": CLASSES.iter().zip(&c.classes).map(|(name, k)| (name.to_string(), json!({ "samples": k.samples, "holes": k.holes, "median": opt(k.median), "p25": opt(k.p25), "p75": opt(k.p75) }))).collect::<serde_json::Map<_, _>>(),
        "threshold": c.threshold.as_ref().map(|t| json!({ "rho": t.rho, "dir": side(t).0, "acc": t.acc })),
        "by_depth": c.by_depth.as_ref().map(|t| json!({ "ft": t.rho, "dir": if t.above { "below" } else { "above" }, "acc": t.acc })),
        "verdict": verdict,
        "said": said,
        "rows": rows,
        "note": "the model read every foot down each hole's classes, set by its logged contacts · interpreted, planning-level",
        "model": { "method": how.method.as_str(), "cell": how.cell, "blank": how.blank, "blend": blend },
    }))
}

fn vg_said(k: VgType) -> &'static str {
    match k {
        VgType::Sph => "spherical",
        VgType::Exp => "exponential",
        VgType::Gau => "Gaussian",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four soundings on a square, three layers; the second layer ten times the first, the third a hundred.
    fn small() -> Soundings {
        let (x, y) = (vec![0.0, 100.0, 0.0, 100.0], vec![0.0, 0.0, 100.0, 100.0]);
        let r = (0..4).flat_map(|k| [10.0 + k as f64, 100.0, 1000.0]).collect();
        Soundings { n: 4, nl: 3, id: vec!["A".into(), "B".into(), "C".into(), "D".into()], x, y, z: vec![1300.0, 1310.0, 1320.0, 1330.0], top_ft: vec![0.0, 10.0, 30.0], bot_ft: vec![10.0, 30.0, 90.0], r }
    }

    #[test]
    fn a_depth_is_in_the_layer_whose_bottom_is_below_it() {
        let s = small();
        assert_eq!([s.layer_at(0.0), s.layer_at(9.99), s.layer_at(10.0), s.layer_at(29.0), s.layer_at(30.0), s.layer_at(500.0)], [0, 0, 1, 1, 2, 2]);
        assert_eq!(s.deepest(), 90.0);
        assert_eq!(s.elev_range(), [1210.0, 1330.0]);
    }

    #[test]
    fn between_two_layers_middles_a_depth_is_a_blend_of_them() {
        let s = small();
        // middles at 5, 20 and 60 ft
        assert_eq!(s.blend_of(3.0, true), (0, 0, 0.0));
        assert_eq!(s.blend_of(5.0, true), (0, 0, 0.0));
        assert_eq!(s.blend_of(12.5, true), (0, 1, 0.5));
        assert_eq!(s.blend_of(20.0, true), (1, 2, 0.0));
        assert_eq!(s.blend_of(50.0, true), (1, 2, 0.75));
        assert_eq!(s.blend_of(60.0, true), (2, 2, 0.0));
        assert_eq!(s.blend_of(80.0, true), (2, 2, 0.0));
        // and without the blend it is its own layer's
        assert_eq!(s.blend_of(12.5, false), (1, 1, 0.0));
    }

    #[test]
    fn a_slice_is_the_model_s_own_values_and_a_level_one_stops_at_the_ground() {
        let s = small();
        let how = How { method: TemMethod::Idw, cell: 50.0, blank: 200.0, ..How::default() };
        let r = sbmm_kernels::tem(&how.job(&s)).unwrap();
        let n = r.nx * r.ny;
        assert_eq!(r.nodes, n, "every node is within reach of a sounding");
        // by depth: a layer's own values, then half way (in the logarithm) to the next
        let a = slice(&s, &r, At::Depth(3.0), true);
        assert_eq!(a, r.log[..n]);
        let b = slice(&s, &r, At::Depth(12.5), true);
        for i in 0..n {
            assert!((b[i] as f64 - (r.log[i] as f64 + r.log[n + i] as f64) / 2.0).abs() < 1e-6);
        }
        assert_eq!(slice(&s, &r, At::Depth(12.5), false), r.log[n..2 * n]);
        // level at 1,305 ft: under ground at 1,300 there is none of it; under 1,330 it is 25 ft down
        let e = slice(&s, &r, At::Elev(1305.0), true);
        for i in 0..n {
            let d = r.surf[i] as f64 - 1305.0;
            if d < 0.0 {
                assert!(e[i].is_nan(), "node {i}: {d} ft ABOVE the ground");
            } else {
                assert_eq!(e[i] as f64, base_at(&s, &r.log, i, n, d, true) as f32 as f64);
            }
        }
        assert!(e.iter().any(|v| v.is_nan()) && e.iter().any(|v| !v.is_nan()));
        // a level far below every layer holds nothing
        assert!(slice(&s, &r, At::Elev(1000.0), true).iter().all(|v| v.is_nan()));
    }

    #[test]
    fn the_engine_s_grid_is_resistivity_north_row_first_a_cell_round_each_node() {
        let s = small();
        let how = How { method: TemMethod::Nn, cell: 50.0, blank: 200.0, ..How::default() };
        let r = sbmm_kernels::tem(&how.job(&s)).unwrap();
        let v = values(&r, [10.0, 1000.0]);
        v.check().unwrap();
        assert_eq!(v.size, [r.nx as u32, r.ny as u32]);
        assert_eq!([v.rect[0], v.rect[1]], [r.x0 - 25.0, r.y0 - 25.0]);
        assert_eq!(v.stops.len(), 11);
        assert!((v.stops[5].at - 100.0).abs() < 1e-9, "half way along the logarithm of 10 to 1,000 is 100");
        let c = cells(&r, &slice(&s, &r, At::Depth(3.0), false));
        // the nearest sounding to the grid's north-west node is the third (0, 100): 12 ohm-m
        let nw = v.read(&c, r.x0, r.y0 + (r.ny - 1) as f64 * r.dx).unwrap();
        assert!((nw - 12.0).abs() < 1e-5, "{nw}");
        let se = v.read(&c, r.x0 + (r.nx - 1) as f64 * r.dx, r.y0).unwrap();
        assert!((se - 11.0).abs() < 1e-5, "{se}");
    }

    #[test]
    fn a_block_of_the_model_is_its_slices_by_depth_as_steps_of_the_slice_s_scale() {
        let s = small();
        let how = How { method: TemMethod::Idw, cell: 50.0, blank: 200.0, ..How::default() };
        let r = sbmm_kernels::tem(&how.job(&s)).unwrap();
        let b = volume_json(&s, &r, true, 9);
        let steps = base64::engine::general_purpose::STANDARD.decode(b["steps"].as_str().unwrap()).unwrap();
        let n = r.nx * r.ny;
        assert_eq!((steps.len(), b["layers"].as_u64(), b["deep_ft"].as_f64()), (n * 9, Some(9), Some(90.0)));
        let v: Values = serde_json::from_value(b["values"].clone()).unwrap();
        assert_eq!(v, values(&r, s.range()));
        // slice k is the model at the middle of its share of the record: 5, 15, ... 85 ft
        for k in 0..9 {
            let want: Vec<u8> = cells(&r, &slice(&s, &r, At::Depth(5.0 + 10.0 * k as f64), true)).iter().map(|c| v.step_of(*c as f64)).collect();
            assert_eq!(steps[k * n..(k + 1) * n], want[..], "slice {k}");
        }
        // down the block the resistivity rises, as the layers were made to: 10, 100, 1,000 ohm-m
        assert!(steps[..n].iter().all(|x| *x >= 1 && *x < 40) && steps[8 * n..].iter().all(|x| *x == 255), "{:?} .. {:?}", &steps[..3], &steps[8 * n..8 * n + 3]);
    }

    #[test]
    fn a_probe_reads_the_model_down_a_point_beside_what_the_nearest_sounding_measured() {
        let s = small();
        let how = How { method: TemMethod::Nn, cell: 50.0, blank: 200.0, ..How::default() };
        let r = sbmm_kernels::tem(&how.job(&s)).unwrap();
        // on the second sounding (100, 0): its own model, layer by layer; 12.5 ft is half way from 11 to 100 ohm-m in the logarithm
        let p = probe_json(&s, &r, None, 100.0, 0.0, At::Depth(12.5), true).unwrap();
        let model: Vec<f64> = p["profile"]["model"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        assert!((model[0] - 11.0).abs() < 1e-4 && (model[1] - 100.0).abs() < 1e-3 && (model[2] - 1000.0).abs() < 1e-2, "{model:?}");
        assert_eq!(p["profile"]["sounding"], json!([11.0, 100.0, 1000.0]));
        assert_eq!((p["near"]["id"].as_str(), p["near"]["dist_ft"].as_f64(), p["layer"].as_u64()), (Some("B"), Some(0.0), Some(1)));
        let want = (11.0f64 * 100.0).sqrt();
        assert!((p["value"].as_f64().unwrap() - want).abs() < 1e-3 && (p["near"]["value"].as_f64().unwrap() - want).abs() < 1e-9);
        assert!((p["ground_ft"].as_f64().unwrap() - 1310.0).abs() < 0.01);
        assert!(p["rows"][0][1].as_str().unwrap().starts_with("33.2 Ω·m · 12.5 ft down · layer 2 of 3"), "{}", p["rows"][0][1]);
        // a level slice above the ground there holds nothing, and says so; a boring near by is read beside it
        let refd = Reference { holes: vec![WasteHole { id: "SB-1".into(), x: 130.0, y: 40.0, d: 20.0 }, WasteHole { id: "SB-2".into(), x: 900.0, y: 0.0, d: 5.0 }], water: Vec::new(), level: None };
        let up = probe_json(&s, &r, Some(&refd), 100.0, 0.0, At::Elev(1400.0), true).unwrap();
        assert!(up["value"].is_null() && up["rows"][0][1].as_str().unwrap().contains("above the ground"));
        assert_eq!((up["boring"]["id"].as_str(), up["boring"]["dist_ft"].as_f64()), (Some("SB-1"), Some(50.0)));
        let at = probe_json(&s, &r, Some(&refd), 100.0, 0.0, At::Depth(12.5), true).unwrap();
        assert!(at["rows"].as_array().unwrap().iter().any(|x| x[0] == "Nearest boring" && x[1].as_str().unwrap().contains("native contact logged at 20.0 ft · waste at this depth")));
        // off the grid there is nothing to read
        assert!(probe_json(&s, &r, None, -9999.0, 0.0, At::Depth(5.0), true).is_err());
        // the slice is drawn half a cell past its outer nodes: a point there reads the node it is the cell of,
        // and a point further out reads nothing
        let (ex, ey) = (r.x0 + (r.nx - 1) as f64 * r.dx, r.y0 + (r.ny - 1) as f64 * r.dx);
        let (edge, just) = (probe_json(&s, &r, None, ex, ey, At::Depth(5.0), true), probe_json(&s, &r, None, ex + 0.4 * r.dx, ey + 0.4 * r.dx, At::Depth(5.0), true));
        match (edge, just) {
            (Ok(a), Ok(b)) => assert_eq!(a["value"], b["value"]),
            (Err(a), Err(b)) => assert_eq!(a, b),
            (a, b) => panic!("the corner node and the cell round it differ: {a:?} against {b:?}"),
        }
        assert_eq!(probe_json(&s, &r, None, ex + 0.6 * r.dx, ey, At::Depth(5.0), true).unwrap_err(), "outside the survey");
    }

    #[test]
    fn a_boring_is_read_through_the_classes_its_logged_contacts_set() {
        let hole = |native: Option<f64>, rock: Option<f64>, depth: f64| CalHole { id: "SB-1".into(), x: Some(50.0), y: Some(50.0), depth: Some(depth), native, rock };
        // waste to the native contact, native to the top of bedrock, bedrock to the bottom
        assert_eq!(hole(Some(10.0), Some(25.0), 40.0).bands(), vec![(0, 0.0, 10.0), (1, 10.0, 25.0), (2, 25.0, 40.0)]);
        // no waste logged at the top; no bedrock reached; a contact below the bottom of the hole
        assert_eq!(hole(Some(0.0), Some(5.5), 45.4).bands(), vec![(1, 0.0, 5.5), (2, 5.5, 45.4)]);
        assert_eq!(hole(Some(12.0), None, 30.0).bands(), vec![(0, 0.0, 12.0), (1, 12.0, 30.0)]);
        assert_eq!(hole(Some(50.0), None, 30.0).bands(), vec![(0, 0.0, 30.0)]);
        assert_eq!(hole(None, Some(8.0), 20.0).bands(), vec![(2, 8.0, 20.0)]);
        // the source's order, not the keys' as text
        let mut ids = vec!["SB-10", "SB-6A", "SB-2", "SB-1", "SB-7", "SB-46"];
        ids.sort_by(|a, b| hole_order(a, b));
        assert_eq!(ids, ["SB-1", "SB-2", "SB-6A", "SB-7", "SB-10", "SB-46"]);
        let read = CalHole::from_log(r#"{"id":"SB-9","x":1.5,"y":2.5,"depth":45.4,"contacts":{"native_contact":7.5,"bedrock_top":null}}"#).unwrap();
        assert_eq!(read, CalHole { id: "SB-9".into(), x: Some(1.5), y: Some(2.5), depth: Some(45.4), native: Some(7.5), rock: None });
    }

    #[test]
    fn the_model_against_borings_reads_each_foot_down_each_class_and_refuses_with_none_inside() {
        let s = small();
        let how = How { method: TemMethod::Nn, cell: 50.0, blank: 200.0, ..How::default() };
        let r = sbmm_kernels::tem(&how.job(&s)).unwrap();
        // on the first sounding: 10 ohm-m to 10 ft, 100 to 30 ft, 1,000 below; each layer alone
        let on = CalHole { id: "SB-1".into(), x: Some(0.0), y: Some(0.0), depth: Some(40.0), native: Some(10.0), rock: Some(30.0) };
        let c = calibrate(&s, &r, std::slice::from_ref(&on), false);
        assert_eq!(c.holes.len(), 1);
        let h = &c.holes[0];
        assert_eq!((h.n, h.sounding.as_str(), h.sounding_ft), ([10, 20, 10], "A", 0.0), "a foot each: 0.5 … 9.5, 10.5 … 29.5, 30.5 … 39.5");
        let m = h.med.map(|v| v.unwrap());
        assert!((m[0] - 10.0).abs() < 1e-4 && (m[1] - 100.0).abs() < 1e-3 && (m[2] - 1000.0).abs() < 1e-2, "{m:?}");
        // waste reads below native, and a cut between them tells every foot apart
        let t = c.threshold.as_ref().unwrap();
        assert!(!t.above && t.acc == 1.0 && t.rho > 10.0 && t.rho <= 100.0, "{} {} {}", t.rho, t.above, t.acc);
        let j = calibration_json(&s, &how, &r, std::slice::from_ref(&on), false).unwrap();
        assert_eq!(j["said"].as_str().unwrap(), format!("1 boring inside the survey: waste reads below {} Ω·m, native above it — 100 % balanced accuracy · 100 % by depth alone, waste above 10 ft: the resistivity tells waste from native no better than depth does", ohm(t.rho)));
        // (one hole, waste over native: depth parts them as well as anything could, and a tie is no better than depth)
        assert_eq!((j["by_depth"]["ft"].as_f64(), j["by_depth"]["dir"].as_str()), (Some(10.5), Some("above")));
        assert_eq!((j["classes"]["native"]["samples"].as_u64(), j["threshold"]["dir"].as_str()), (Some(20), Some("below")));
        // a boring off the model, or with no place, is not read; with none inside, it says so
        let off = CalHole { id: "SB-2".into(), x: Some(5000.0), y: Some(5000.0), ..on.clone() };
        let nowhere = CalHole { id: "SB-3".into(), x: None, ..on.clone() };
        assert_eq!(calibration_json(&s, &how, &r, &[off, nowhere], true).unwrap_err(), "no 2025 boring lies inside the TEM survey");
        // too few feet of a class to set a threshold: the classes still, no threshold
        let shallow = CalHole { native: Some(3.0), rock: None, depth: Some(6.0), ..on };
        let j = calibration_json(&s, &how, &r, &[shallow], true).unwrap();
        assert!(j["threshold"].is_null() && j["said"].as_str().unwrap().contains("too few feet"), "{}", j["said"]);
    }

    #[test]
    fn a_grid_is_read_between_its_nodes_and_not_where_the_nearest_has_nothing() {
        let f = [1.0f32, 3.0, f32::NAN, 7.0];
        assert_eq!(bilin(&f, 2, 2, 0.0, 0.0), 1.0);
        assert_eq!(bilin(&f, 2, 2, 0.5, 0.0), 2.0);
        // the fourth corner has nothing: the three others, weighted as they are near
        assert!((bilin(&f, 2, 2, 0.4, 0.4) - (1.0 * 0.36 + 3.0 * 0.24 + 7.0 * 0.16) / 0.76).abs() < 1e-12);
        assert!(bilin(&f, 2, 2, 0.1, 0.9).is_nan(), "nearest the corner that has nothing");
    }

    #[test]
    fn a_range_s_end_is_rounded_as_the_current_app_rounds_it() {
        assert_eq!([nice(3.1415), nice(31.415), nice(0.0271), nice(187.4), nice(96.0)], [3.1, 31.0, 0.027, 190.0, 96.0]);
        let s = small();
        let [lo, hi] = s.range();
        assert_eq!([lo, hi], [10.0, 1000.0]);
    }

    #[test]
    fn a_job_names_how_the_model_is_gridded_and_refuses_what_it_cannot_be() {
        let h = How::from_json(&json!({})).unwrap();
        assert_eq!(h, How::default());
        let h = How::from_json(&json!({ "method": "idw", "cell": 40, "blank": 100, "vg": "exp", "per": true })).unwrap();
        assert_eq!(h, How { method: TemMethod::Idw, vg: VgType::Exp, per: true, cell: 40.0, blank: 100.0 });
        assert!(How::from_json(&json!({ "method": "spline" })).is_err());
        assert!(How::from_json(&json!({ "cell": 2 })).is_err());
        assert_eq!(ohm(1234.6), "1,235");
        assert_eq!(ohm(14.26), "14.3");
        assert_eq!(ohm(3.456), "3.46");
    }
}
