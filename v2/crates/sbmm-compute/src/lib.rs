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

use sbmm_core::pack::Manifest;
use sbmm_core::survey::{Survey, Window};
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
}

pub struct Host {
    survey: Survey,
    /// The pack's keyed chunks: key -> file.
    chunks: BTreeMap<String, String>,
    /// Keyed chunks asked for: file -> key; and those that have arrived, by key.
    asked: HashMap<String, String>,
    #[allow(dead_code)]
    got: HashMap<String, Vec<u8>>,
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
        Ok(Host { survey, chunks: m.chunks.iter().map(|(k, v)| (k.clone(), v.1.clone())).collect(), asked: HashMap::new(), got: HashMap::new(), jobs: HashMap::new(), next: 1 })
    }

    /// Take a job on: `{"kind": "...", ...}`. Answers its handle.
    pub fn start(&mut self, job: &str) -> Result<u32, String> {
        let j: Value = serde_json::from_str(job).map_err(|e| e.to_string())?;
        let num = |k: &str| j[k].as_f64().filter(|v| v.is_finite()).ok_or(format!("the job has no {k}"));
        let job = match j["kind"].as_str() {
            Some("elev") => Job::Elev { x: num("x")?, y: num("y")? },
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
            None => self.survey.put(bytes).map(|_| ()).map_err(|e| format!("{file}: {e}")),
        }
    }

    /// Forget a job (done with, or given up).
    pub fn end(&mut self, h: u32) {
        self.jobs.remove(&h);
    }

    /// The file of a keyed chunk, noted as asked for.
    #[allow(dead_code)]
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

    /// Go as far as the tiles in hand allow.
    pub fn step(&mut self, h: u32) -> Step {
        let Some(job) = self.jobs.get(&h) else { return Step::Fail("no such job".into()) };
        match *job {
            Job::Elev { x, y } => {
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
