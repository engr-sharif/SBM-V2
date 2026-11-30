//! Test support for the TEM kernels: the soundings, the viewer's own data,
//! the jobs the app builds and the harness's synthetic models, restated from
//! `test/kernels.mjs` (`temAppJob`, `tiSynth`, `tiRing`) and `js/teminterp.js`
//! (`holesNear`, `dryMask`, `masksFor`).

#![allow(dead_code)]

use sbmm_kernels::{point_in_poly, tem, TemJob, TemMethod, TemModel, TemResult, VgType, WasteHole};
use serde_json::Value;
use std::sync::OnceLock;

/// `TEM_FT`: US survey feet per metre.
pub const TEM_FT: f64 = 3937.0 / 1200.0;

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().expect("an array").iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// `data/tem2026.json`.
pub struct Soundings { pub x: Vec<f64>, pub y: Vec<f64>, pub z: Vec<f64>, pub r: Vec<f64>, pub nl: usize,
                       pub top_ft: Vec<f64>, pub bot_ft: Vec<f64> }

pub fn soundings() -> &'static Soundings {
    static S: OnceLock<Soundings> = OnceLock::new();
    S.get_or_init(|| {
        let v = crate::support::read_json("data/tem2026.json");
        Soundings { x: nums(&v["x"]), y: nums(&v["y"]), z: nums(&v["z"]), r: nums(&v["r"]),
                    nl: v["nl"].as_u64().unwrap() as usize, top_ft: nums(&v["top_ft"]), bot_ft: nums(&v["bot_ft"]) }
    })
}

/// The viewer's own data (`const D = {...}` in the delivered HTML): UTM
/// metres, its own layer depths.
pub struct Viewer { pub e: Vec<f64>, pub n: Vec<f64>, pub z: Vec<f64>, pub r: Vec<f64>, pub nl: usize }

pub fn viewer() -> &'static Viewer {
    static V: OnceLock<Viewer> = OnceLock::new();
    V.get_or_init(|| {
        let html = std::fs::read_to_string(crate::support::repo().join("data/source/geophysics_tem2go_2026/SBMM_TEM2Go-visualization_v1.html"))
            .expect("the delivered viewer");
        let a = html.find("const D = ").expect("the viewer's data") + "const D = ".len();
        let b = a + html[a..].find("};</script>").expect("the end of the viewer's data") + 1;
        let d: Value = serde_json::from_str(&html[a..b]).expect("the viewer's data as JSON");
        Viewer { e: nums(&d["e"]), n: nums(&d["n"]), z: nums(&d["z"]), r: nums(&d["r"]),
                 nl: d["top"].as_array().unwrap().len() }
    })
}

/// The viewer's own job (`job0` of §16.1): metres, a 6-m cell, 18-m
/// blanking, its fixed variogram defaults.
pub fn viewer_job(method: TemMethod) -> TemJob<'static> {
    let v = viewer();
    let mut j = TemJob::new(&v.e, &v.n, &v.z, &v.r, v.nl);
    j.method = method;
    j.cell = 6.0;
    j.blank = 18.0;
    j.vg.kind = VgType::Sph;
    j.vg.range = 80.0;
    j.vg.nug = Some(0.1);
    j.vg.sill = 1.0;
    j.vg.k = 16;
    j.mc.t = Some(0.35);
    j.mc.it = 300;
    j.idw.p = 2.0;
    j.idw.k = 12;
    j
}

/// `temAppJob` (js/geophys.js `jobFor`): State Plane feet, the viewer's
/// metric defaults converted to feet exactly, the shared variogram fitted to
/// the pooled experimental first.
pub fn app_job(method: TemMethod, cell: f64) -> TemJob<'static> {
    let s = soundings();
    let mut j = TemJob::new(&s.x, &s.y, &s.z, &s.r, s.nl);
    j.method = method;
    j.cell = cell;
    j.blank = 60.0;
    j.vg.kind = VgType::Sph;
    j.vg.fit = true;
    j.vg.k = 16;
    j.vg.per = false;
    j.vg.lag = 8.0 * TEM_FT;
    j.vg.nb = 20;
    j.vg.rmin = 10.0 * TEM_FT;
    j.vg.rmax = 400.0 * TEM_FT;
    j.vg.rstep = 5.0 * TEM_FT;
    j.mc.t = Some(0.35);
    j.mc.it = 300;
    j.idw.p = 2.0;
    j.idw.k = 12;
    j
}

/// The app's own model: kriging at a 20-ft cell, run once per test binary.
pub fn app_model() -> &'static TemResult {
    static M: OnceLock<TemResult> = OnceLock::new();
    M.get_or_init(|| tem(&app_job(TemMethod::Krig, 20.0)).expect("the app's tem job"))
}

/// The app's model as the downstream kernels read it.
pub fn app_grid() -> TemModel<'static> {
    let s = soundings();
    app_model().model(&s.top_ft, &s.bot_ft)
}

/// `tiSynth`: `nl` layers of 5 ft over an `nx` x `ny` grid at (1000, 2000),
/// every node unmasked; resistive (log10 2) above `drop(ix, iy)` ft and
/// conductive (log10 1) below it, or `val(ix, iy, l)` when given.
pub struct Synth { pub nx: usize, pub ny: usize, pub dx: f64, pub x0: f64, pub y0: f64, pub nl: usize,
                   pub mask: Vec<u8>, pub log: Vec<f32>, pub top_ft: Vec<f64>, pub bot_ft: Vec<f64>,
                   pub surf: Option<Vec<f32>> }

impl Synth {
    pub fn model(&self) -> TemModel<'_> {
        TemModel { nx: self.nx, ny: self.ny, dx: self.dx, x0: self.x0, y0: self.y0, nl: self.nl,
                   mask: &self.mask, log: &self.log, surf: self.surf.as_deref(), top_ft: &self.top_ft, bot_ft: &self.bot_ft }
    }
}

pub fn ti_synth(nx: usize, ny: usize, dx: f64, nl: usize, drop: Option<&dyn Fn(usize, usize) -> f64>,
                val: Option<&mut dyn FnMut(usize, usize, usize) -> f64>) -> Synth {
    let n = nx * ny;
    let mut log = vec![0f32; n * nl];
    let top: Vec<f64> = (0..nl).map(|l| (l * 5) as f64).collect();
    let bot: Vec<f64> = (0..nl).map(|l| (l * 5 + 5) as f64).collect();
    let mut val = val;
    for iy in 0..ny {
        for ix in 0..nx {
            let id = iy * nx + ix;
            for l in 0..nl {
                log[l * n + id] = match val.as_mut() {
                    Some(f) => f(ix, iy, l),
                    None => if (top[l] + bot[l]) / 2.0 < drop.expect("a drop")(ix, iy) { 2.0 } else { 1.0 },
                } as f32;
            }
        }
    }
    Synth { nx, ny, dx, x0: 1000.0, y0: 2000.0, nl, mask: vec![1u8; n], log, top_ft: top, bot_ft: bot, surf: None }
}

/// `test/kernels.mjs`'s seeded generator for the synthetic models (§18):
/// `(seed * 1664525 + 1013904223) >>> 0`, over 2^32.
pub struct Lcg(pub u64);

impl Lcg {
    pub fn next(&mut self) -> f64 {
        self.0 = (self.0 * 1664525 + 1013904223) % 4294967296;
        self.0 as f64 / 4294967296.0
    }
}

/// EA's water polygons (`layer: water`, outer rings), by name.
pub fn water_rings() -> &'static Vec<(String, Vec<[f64; 2]>)> {
    static W: OnceLock<Vec<(String, Vec<[f64; 2]>)>> = OnceLock::new();
    W.get_or_init(|| {
        let gis = crate::support::read_json("data/design_gis.json");
        let mut out = Vec::new();
        for f in gis["features"].as_array().unwrap() {
            let p = &f["properties"];
            if p["layer"].as_str() != Some("water") || f["geometry"]["type"].as_str() != Some("Polygon") { continue; }
            let name = p["name"].as_str().unwrap_or("").to_string();
            out.push((name, crate::support::pts2(&f["geometry"]["coordinates"][0])));
        }
        out
    })
}

/// `tiRing`: the first water polygon of that name.
pub fn water_ring(name: &str) -> &'static [[f64; 2]] {
    &water_rings().iter().find(|(n, _)| n == name).expect("a water ring").1
}

/// The impoundment's surveyed water level, off the survey dataset.
pub fn water_level() -> f64 {
    let s = crate::support::read_json("data/datasets/ds_survey_2026.json");
    s["points"].as_array().unwrap().iter().find(|p| p["id"].as_str() == Some("Water Level")).unwrap()["a"]["elevation"]
        .as_f64().unwrap()
}

/// `dryMask` (§17.4's restatement): the model's mask less every node inside
/// an EA water polygon.
pub fn dry_mask(r: &TemResult) -> Vec<u8> {
    let mut dry = r.mask.clone();
    let rings = water_rings();
    for iy in 0..r.ny {
        for ix in 0..r.nx {
            let id = iy * r.nx + ix;
            let (x, y) = (r.x0 + ix as f64 * r.dx, r.y0 + iy as f64 * r.dx);
            if dry[id] != 0 && rings.iter().any(|(_, ring)| point_in_poly(x, y, ring)) { dry[id] = 0; }
        }
    }
    dry
}

/// `holesNear`: every logged native contact within 400 ft of the grid.
pub fn holes_near(r: &TemResult) -> Vec<WasteHole> {
    let logs = crate::support::read_json("data/borings_logs.json");
    let pad = 400.0;
    let x1 = r.x0 + (r.nx - 1) as f64 * r.dx;
    let y1 = r.y0 + (r.ny - 1) as f64 * r.dx;
    let mut out = Vec::new();
    for h in logs["holes"].as_array().unwrap() {
        let c = &h["contacts"]["native_contact"];
        let (x, y) = (h["x"].as_f64().unwrap_or(f64::NAN), h["y"].as_f64().unwrap_or(f64::NAN));
        let Some(d) = c.as_f64() else { continue };
        if !x.is_finite() || !(x >= r.x0 - pad && x <= x1 + pad && y >= r.y0 - pad && y <= y1 + pad) { continue; }
        out.push(WasteHole { id: h["id"].as_str().unwrap().to_string(), x, y, d });
    }
    out
}

/// `masksFor`: the source nodes inside the Herman Impoundment and the sink
/// nodes inside Clear Lake, both inside the model's mask.
pub fn seep_masks(r: &TemResult) -> (Vec<u8>, Vec<u8>) {
    let n = r.nx * r.ny;
    let (h, lk) = (water_ring("Herman Impoundment"), water_ring("Clear Lake"));
    let (mut src, mut dst) = (vec![0u8; n], vec![0u8; n]);
    for iy in 0..r.ny {
        for ix in 0..r.nx {
            let id = iy * r.nx + ix;
            if r.mask[id] == 0 { continue; }
            let (x, y) = (r.x0 + ix as f64 * r.dx, r.y0 + iy as f64 * r.dx);
            if point_in_poly(x, y, h) { src[id] = 1; }
            if point_in_poly(x, y, lk) { dst[id] = 1; }
        }
    }
    (src, dst)
}
