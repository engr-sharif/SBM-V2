//! The analyses, hosted.
//!
//! An analysis is a JOB: something asked of the survey's own nodes that may
//! take a second and must not hold a frame up. Jobs run here, in a worker.
//! The worker has no terrain of its own to begin with and nothing to fetch
//! with over `file://`, so a job is run in STEPS: each step goes as far as the
//! tiles in hand allow, and says either what files it still needs — the page
//! fetches them and hands them over — or that it is done. A step never waits;
//! everything that waits is the page's.
//!
//! [`Host`] is plain Rust and is tested natively against the real pack. The
//! wasm face at the bottom is a few lines over it.

pub mod storm;

use sbmm_core::pack::Manifest;
use sbmm_core::survey::{Survey, Window};
use sbmm_core::work::coord_text;
use sbmm_kernels::job::{build_volume_job, BaseMode};
use sbmm_kernels::network::Network;
use sbmm_kernels::trace::{Trace, TraceOptions, Tracer, HALF_COARSE, HALF_FINE};
use sbmm_kernels::Grid;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

/// The manifest's height layer that holds the survey.
const SURVEY: &str = "h";

/// What a step answers.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// These files of the pack are needed before the job can go on.
    Need(Vec<String>),
    /// There is more to do: step again (a long job gives way between its parts).
    More,
    Done(Value),
    Fail(String),
}

impl Step {
    pub fn to_json(&self) -> String {
        match self {
            Step::Need(files) => json!({ "state": "need", "files": files }),
            Step::More => json!({ "state": "more" }),
            Step::Done(result) => json!({ "state": "done", "result": result }),
            Step::Fail(why) => json!({ "state": "fail", "why": why }),
        }
        .to_string()
    }
}

/// A job in hand.
enum Job {
    /// The survey's elevation at a point.
    Elev { x: f64, y: f64 },
    /// Where a raindrop set down at a point goes: the kernel chained window by
    /// window, through the storm drains if they are taken to work. `broken`
    /// names conduits taken not to. The trace is begun once the network is here.
    Drop { x: f64, y: f64, storm: bool, broken: Vec<String>, tracer: Option<Box<Tracer>> },
    /// The ground standing above (fill) and lying below (cut) the surface
    /// stretched across an area's own edge: the memo method of the current app.
    Volume { ring: Vec<[f64; 2]> },
}

/// Feet of ground kept round a footprint, for the kernels' own reach.
const AROUND: f64 = 24.0;
/// A footprint of more nodes than this is not worked out here.
const MOST_NODES: f64 = 40.0e6;

/// Two significant figures, as a volume is reported: a planning-level number.
fn two_figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let mag = 10f64.powf(v.abs().log10().floor() - 1.0);
    let r = (v / mag).round() * mag;
    let s = coord_text(r.abs());
    if r < 0.0 {
        format!("-{s}")
    } else {
        s
    }
}

/// Feet a pipe's drawn line may end from where the water goes in or comes out
/// before the two are drawn as separate points (js/water.js `LEG_SNAP_FT`).
const LEG_SNAP_FT: f64 = 0.5;

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A pipe as it is drawn, in the direction this run went through it, from
/// where the water left the ground to where it came out (js/water.js
/// `legPolyline`): a sunken pipe mouth is some feet from its structure, and a
/// drawn line may end short of the node it discharges at.
fn pipe_line(drawn: &[[f64; 2]], from: [f64; 2], to: [f64; 2]) -> Vec<[f64; 2]> {
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut mid = if drawn.len() > 1 { drawn.to_vec() } else { Vec::new() };
    if mid.last().is_some_and(|l| far(*l, from) < far(mid[0], from)) {
        mid.reverse();
    }
    let mut out = vec![from];
    for q in mid.into_iter().chain([to]) {
        if far(q, *out.last().unwrap()) > LEG_SNAP_FT {
            out.push(q);
        }
    }
    if out.len() < 2 {
        out = vec![from, to];
    }
    out
}

/// A run as the page keeps it: `{"pts": […], "flow": {…}}`, the second being
/// `sbmm_core::work::Flow` field for field.
fn run_json(t: &Trace, net: Option<&Network>) -> Value {
    let xy = |p: &[f64; 2]| json!([r2(p[0]), r2(p[1])]);
    let link = |i: usize| net.and_then(|n| n.links.get(i));
    let legs: Vec<Value> = t
        .legs
        .iter()
        .map(|g| {
            let l = link(g.link);
            let line = pipe_line(l.map_or(&[][..], |l| &l.pts[..]), g.from, g.to);
            json!({ "at": g.at, "id": l.map_or("", |l| l.id.as_str()), "name": l.map_or("pipe", |l| l.label.as_str()), "length_ft": r2(g.length_ft), "pts": line.iter().map(xy).collect::<Vec<_>>() })
        })
        .collect();
    let ponds: Vec<Value> = t
        .ponds
        .iter()
        .map(|p| {
            let mut v = json!({ "level": r2(p.level), "depth_ft": r2(p.depth_ft), "area_ft2": p.area_ft2.round(), "volume_ft3": (p.volume_ft3 * 10.0).round() / 10.0, "rings": p.rings.iter().map(|r| r.iter().map(xy).collect::<Vec<_>>()).collect::<Vec<_>>() });
            if let Some(l) = p.via.and_then(link) {
                v["via"] = json!(l.id);
            }
            v
        })
        .collect();
    json!({
        "pts": t.pts.iter().map(xy).collect::<Vec<_>>(),
        "flow": {
            "legs": legs, "ponds": ponds,
            "length_ft": (t.length_ft * 10.0).round() / 10.0, "pipe_ft": (t.pipe_ft * 10.0).round() / 10.0,
            "fall_ft": t.fall_ft.map(r2), "end": t.reason.as_str(), "outfall": t.outfall, "storm": t.storm, "cells": t.cells,
        },
    })
}

pub struct Host {
    survey: Survey,
    /// The pack's keyed chunks: key -> file.
    chunks: BTreeMap<String, String>,
    /// Keyed chunks asked for: file -> key; and those that have arrived, by key.
    asked: HashMap<String, String>,
    got: HashMap<String, Vec<u8>>,
    /// The storm network, once a job has needed it; `Some(None)`: the pack has none.
    network: Option<Option<Network>>,
    jobs: HashMap<u32, Job>,
    next: u32,
}

/// A window of the survey as the kernels take a grid.
pub fn grid_of(w: Window) -> Grid {
    Grid { x0: w.x0, y0: w.y0, cell: w.cell, w: w.w, h: w.h, i0: w.i0, j0: w.j0, sw: w.sw, sh: w.sh, z: w.z }
}

impl Host {
    pub fn new(manifest: &str) -> Result<Host, String> {
        let m = Manifest::from_json(manifest).map_err(|e| e.to_string())?;
        let survey = Survey::from_manifest(&m, SURVEY).ok_or("the pack has no survey heights")?;
        if survey.grids.is_empty() {
            return Err("the pack names no survey grid".into());
        }
        Ok(Host { survey, chunks: m.chunks.iter().map(|(k, v)| (k.clone(), v.1.clone())).collect(), asked: HashMap::new(), got: HashMap::new(), network: None, jobs: HashMap::new(), next: 1 })
    }

    /// Take a job on: `{"kind": "...", ...}`. Answers its handle.
    pub fn start(&mut self, job: &str) -> Result<u32, String> {
        let j: Value = serde_json::from_str(job).map_err(|e| e.to_string())?;
        let num = |k: &str| j[k].as_f64().filter(|v| v.is_finite()).ok_or(format!("the job has no {k}"));
        let job = match j["kind"].as_str() {
            Some("elev") => Job::Elev { x: num("x")?, y: num("y")? },
            Some("drop") => Job::Drop {
                x: num("x")?,
                y: num("y")?,
                storm: j["storm"].as_bool().unwrap_or(true),
                broken: j["broken"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default(),
                tracer: None,
            },
            Some("volume") => {
                let ring: Vec<[f64; 2]> = j["ring"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
                if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("the job has no ring of three points or more".into());
                }
                Job::Volume { ring }
            }
            other => return Err(format!("no such job: {other:?}")),
        };
        let h = self.next;
        self.next += 1;
        self.jobs.insert(h, job);
        Ok(h)
    }

    /// A file asked for has arrived.
    pub fn put(&mut self, file: &str, bytes: &[u8]) -> Result<(), String> {
        match self.asked.remove(file) {
            Some(key) => {
                self.got.insert(key, bytes.to_vec());
                Ok(())
            }
            None => self.survey.put(file, bytes).map(|_| ()).map_err(|e| format!("{file}: {e}")),
        }
    }

    /// Forget a job (done with, or given up).
    pub fn end(&mut self, h: u32) {
        self.jobs.remove(&h);
    }

    /// The file of a keyed chunk, noted as asked for.
    fn ask(&mut self, key: &str) -> Option<String> {
        let f = self.chunks.get(key)?.clone();
        self.asked.insert(f.clone(), key.to_string());
        Some(f)
    }

    /// The survey's grids over a box, finest first, each only as far as the box
    /// (and `pad` nodes) reaches; a grid the box misses is left out.
    fn stack(&mut self, b: [f64; 4], pad: i64) -> Result<Vec<Grid>, Vec<String>> {
        Ok(self.survey.windows(b, pad)?.into_iter().flatten().map(grid_of).collect())
    }

    /// The storm network, from its chunk: `Err` with the file to fetch first.
    fn network(&mut self) -> Result<(), Step> {
        if self.network.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(storm::CHUNK) {
            self.network = Some(None);
            return Ok(());
        }
        match self.got.remove(storm::CHUNK) {
            Some(bytes) => {
                let net = std::str::from_utf8(&bytes).map_err(|e| e.to_string()).and_then(storm::from_json).map_err(|e| Step::Fail(format!("the storm network: {e}")))?;
                self.network = Some(Some(net));
                Ok(())
            }
            None => Err(Step::Need(self.ask(storm::CHUNK).into_iter().collect())),
        }
    }

    /// Go as far as the tiles in hand allow.
    pub fn step(&mut self, h: u32) -> Step {
        let Some(mut job) = self.jobs.remove(&h) else { return Step::Fail("no such job".into()) };
        let step = self.go(&mut job);
        self.jobs.insert(h, job);
        step
    }

    fn go(&mut self, job: &mut Job) -> Step {
        match job {
            Job::Elev { x, y } => {
                let (x, y) = (*x, *y);
                // the four nodes round the point, in every grid
                let c = self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
                let stack = match self.stack([x - c, y - c, x + c, y + c], 1) {
                    Ok(s) => s,
                    Err(files) => return Step::Need(files),
                };
                let found = stack.iter().find_map(|g| Some((g, g.at(x, y))).filter(|(g, z)| g.inside(x, y) && !z.is_nan()));
                Step::Done(match found {
                    Some((g, z)) => json!({ "z": z, "cell": g.cell }),
                    None => json!({ "z": null }),
                })
            }
            Job::Volume { ring } => {
                let (mut b0, mut b1) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for p in ring.iter() {
                    b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
                    b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
                }
                let foot = [b0[0], b0[1], b1[0], b1[1]];
                // ONE grid: the finest that covers the whole footprint; and the coarser ones under
                // it, for a place on the edge where the finer has no ground
                let Some(first) = self.survey.grids.iter().position(|g| g.covers(foot)) else { return Step::Fail("outside the surveyed ground".into()) };
                let g = self.survey.grids[first].clone();
                if (foot[2] - foot[0]) * (foot[3] - foot[1]) / (g.cell * g.cell) > MOST_NODES {
                    return Step::Fail("too large an area to work out here".into());
                }
                let around = [foot[0] - AROUND, foot[1] - AROUND, foot[2] + AROUND, foot[3] + AROUND];
                let (mut stack, mut lacking) = (Vec::new(), Vec::new());
                for k in first..self.survey.grids.len() {
                    match self.survey.window(k, around, 2) {
                        Ok(w) => stack.extend(w.map(grid_of)),
                        Err(mut files) => lacking.append(&mut files),
                    }
                }
                if !lacking.is_empty() {
                    return Step::Need(lacking);
                }
                let Some(built) = build_volume_job(&stack, ring, BaseMode::Tin, 1.0) else { return Step::Fail("too little surveyed ground on its edge".into()) };
                let r = sbmm_kernels::volume::volume(&built.job);
                let (fill, cut) = (r.fill / 27.0, r.cut / 27.0);
                let rows = vec![
                    ["Standing above its edge".to_string(), format!("{} cu yd", two_figures(fill))],
                    ["Lying below its edge".to_string(), format!("{} cu yd", two_figures(cut))],
                    ["Net".to_string(), format!("{} cu yd", two_figures(fill - cut))],
                ];
                let note = format!("against the surface across its own edge · {} lidar, {}-ft step · planning-level, 2 significant figures", g.name.replace("dem_", "").replace('_', " "), built.step);
                Step::Done(json!({
                    "rows": rows, "note": note,
                    "fill_yd3": fill, "cut_yd3": cut, "net_yd3": fill - cut,
                    "area_ft2": r.n as f64 * built.step * built.step, "step": built.step, "grid": g.name, "perimeter_samples": built.n_perim,
                }))
            }
            Job::Drop { x, y, storm, broken, tracer } => {
                if *storm {
                    if let Err(step) = self.network() {
                        return step;
                    }
                }
                let net = self.network.as_ref().and_then(|n| n.as_ref()).filter(|_| *storm);
                let t = tracer.get_or_insert_with(|| {
                    let broken = net.map(|n| n.links.iter().enumerate().filter(|(_, l)| broken.contains(&l.id)).map(|(i, _)| i).collect()).unwrap_or_default();
                    Box::new(Tracer::new(*x, *y, TraceOptions { storm: *storm, broken, ..Default::default() }))
                });
                // One window a step, and of the ground only what that window reads. The tracer
                // says a box big enough for any grid (`needs`); what it reads in it is the
                // nodes round the point it is at, in every grid, to see which grid has ground
                // there — and then a square of THAT grid. So: the nodes round the point first,
                // and the square of the one grid they pick. (A run across the site would
                // otherwise fetch every grid's tiles over half a mile each window.)
                let [cx, cy] = t.at();
                let c = self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
                let near = match self.survey.windows([cx - c, cy - c, cx + c, cy + c], 2) {
                    Ok(w) => w,
                    Err(files) => return Step::Need(files),
                };
                // which grid: the kernels' own question (`job::dem_at`), asked grid by grid, so the
                // answer here is the answer the tracer will give itself
                let near: Vec<Option<Grid>> = near.into_iter().map(|w| w.map(grid_of)).collect();
                let pick = near.iter().position(|g| g.as_ref().is_some_and(|g| sbmm_kernels::job::dem_at(std::slice::from_ref(g), cx, cy).is_some()));
                let mut stack: Vec<Grid> = Vec::new();
                for (k, g) in near.into_iter().enumerate() {
                    if pick != Some(k) {
                        stack.extend(g);
                        continue;
                    }
                    let half = if self.survey.grids[k].cell <= 1.0 { HALF_FINE } else { HALF_COARSE };
                    match self.survey.window(k, [cx - half, cy - half, cx + half, cy + half], 2) {
                        Ok(w) => stack.extend(w.map(grid_of)),
                        Err(files) => return Step::Need(files),
                    }
                }
                if !t.advance(&stack, net) {
                    return Step::More;
                }
                match tracer.take().and_then(|t| t.finish()) {
                    Some(run) => Step::Done(run_json(&run, net)),
                    None => Step::Fail("nowhere to run from there: no surveyed ground under the point, or it is already at the low point of a flat".into()),
                }
            }
        }
    }
}

// ---------------------------------------------------------------- the wasm face

#[cfg(target_arch = "wasm32")]
mod web {
    use super::Host;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct Compute(Host);

    #[wasm_bindgen]
    impl Compute {
        #[wasm_bindgen(constructor)]
        pub fn new(manifest: &str) -> Result<Compute, JsValue> {
            console_error_panic_hook::set_once();
            Host::new(manifest).map(Compute).map_err(|e| JsValue::from_str(&e))
        }
        pub fn start(&mut self, job: &str) -> Result<u32, JsValue> {
            self.0.start(job).map_err(|e| JsValue::from_str(&e))
        }
        /// JSON: `{"state":"need","files":[…]}`, `{"state":"more"}`,
        /// `{"state":"done","result":…}` or `{"state":"fail","why":"…"}`.
        pub fn step(&mut self, h: u32) -> String {
            self.0.step(h).to_json()
        }
        pub fn put(&mut self, file: &str, bytes: &[u8]) -> Result<(), JsValue> {
            self.0.put(file, bytes).map_err(|e| JsValue::from_str(&e))
        }
        pub fn end(&mut self, h: u32) {
            self.0.end(h);
        }
    }
}
