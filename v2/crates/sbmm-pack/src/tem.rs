//! The 2026 TEM geophysics, as it goes into the pack (js/geophys.js).
//!
//! The contractor delivered 1,032 soundings, each an inverted model of the
//! ground's resistivity in 20 layers down to 394 ft (`data/tem2026.json`,
//! built from their own viewer by `tools/build_tem2026.py`). They travel two
//! ways:
//!
//! * `invest/tem_soundings` — a point a sounding, where it was taken, with a
//!   few attributes read off its model;
//! * `g/tem` — the models themselves, as measured: every sounding's place,
//!   ground and resistivity by layer, and the layers' depths. It is what a
//!   sounding's card draws, and what the interpolation of a slice starts
//!   from. The layer names it (`model`): its features are the table's rows,
//!   in order.
//!
//! Nothing here is interpolated: these are the MEASURED models. Every slice,
//! section and derived map is worked out from them when it is asked for.

use crate::layers::{class, col, num, obj, st, sym, Layer, RefF, J};
use crate::R;
use sbmm_core::catalog::Catalog;
use sbmm_core::vector::Kind;
use sbmm_kernels::js_to_fixed;
use serde_json::{json, Value};
use std::path::Path;

pub const SOUNDINGS: &str = "invest/tem_soundings";
/// The measured models in the pack.
pub const MODEL: &str = "g/tem";
/// A slice through the model gridded from the soundings: worked out on the page.
pub const SLICE: &str = "invest/tem_slice";
/// The analysis that works it out (the worker's job of this name).
pub const JOB: &str = "tem";
/// A map derived from the same gridded model, and its job.
pub const DERIVED: &str = "invest/tem_map";
pub const DERIVED_JOB: &str = "temmap";
/// js/geophys.js `SUB`.
pub const SUB: &str = "Geophysics — TEM 2026";
/// js/geophys.js `PTS_COL`'s place: a dot that reads over the photograph.
const DOT: &str = "#E7EEF2";
const SOURCE: &str = "data/tem2026.json";

/// What the TEM interpretations read beside the model (js/teminterp.js): the
/// borings' logged native contacts, EA's water bodies, and the impoundment's
/// surveyed water level. One small chunk, for the worker.
pub const REF: &str = "g/tem_ref";
const LOGS: &str = "data/borings_logs.json";
const GIS: &str = "data/design_gis.json";
const SURVEY: &str = "data/datasets/ds_survey_2026.json";

fn source(repo: &Path, rel: &str) -> R<Option<Value>> {
    let p = repo.join(rel);
    if !p.exists() {
        return Ok(None);
    }
    serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| format!("{rel}: {e}"))?).map(Some).map_err(|e| format!("{rel}: {e}"))
}

/// The reference as it travels, from the repository's own files; `None` when
/// the borings' logs or EA's water bodies are not there to read.
///
/// * `holes`: every hole of the 2025 investigation with a logged native
///   contact and a place (`holesNear` takes those near the grid);
/// * `water`: the outer ring of each of EA's water polygons, by name
///   (`dryMask` takes every one; `masksFor` the impoundment and the lake);
/// * `water_level_ft`: the impoundment's water as surveyed in August 2026,
///   where the survey's dataset has it.
pub fn reference(repo: &Path) -> R<Option<Value>> {
    let (Some(logs), Some(gis)) = (source(repo, LOGS)?, source(repo, GIS)?) else { return Ok(None) };
    let holes: Vec<Value> = logs["holes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|h| {
                    let (x, y, d) = (h["x"].as_f64()?, h["y"].as_f64()?, h["contacts"]["native_contact"].as_f64()?);
                    (x.is_finite() && y.is_finite() && d.is_finite()).then(|| json!({ "id": h["id"].as_str().unwrap_or(""), "x": x, "y": y, "d": d }))
                })
                .collect()
        })
        .unwrap_or_default();
    let water: Vec<Value> = gis["features"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|f| f["properties"]["layer"] == "water" && f["geometry"]["type"] == "Polygon")
                .map(|f| json!({ "name": f["properties"]["name"].as_str().unwrap_or(""), "ring": f["geometry"]["coordinates"][0] }))
                .collect()
        })
        .unwrap_or_default();
    let level = source(repo, SURVEY)?.and_then(|s| s["points"].as_array()?.iter().find(|p| p["id"] == "Water Level")?["a"]["elevation"].as_f64());
    Ok(Some(json!({ "holes": holes, "water": water, "water_level_ft": level, "from": format!("{LOGS}; {GIS} (layer water); {SURVEY} (Water Level)") })))
}

/// The soundings as the source has them.
pub struct Tem {
    pub n: usize,
    pub nl: usize,
    pub id: Vec<String>,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    pub top_ft: Vec<f64>,
    pub bot_ft: Vec<f64>,
    /// `n * nl`, a sounding at a time, the shallowest layer first.
    pub r: Vec<f64>,
    pub unit: String,
    pub survey: String,
    pub source: String,
    pub placement: String,
}

impl Tem {
    pub fn read(repo: &Path) -> R<Option<Tem>> {
        let Some(d) = crate::layers::read(repo, SOURCE)? else { return Ok(None) };
        let nums = |k: &str| -> Vec<f64> { d.get(k).arr().iter().map(|v| v.f().unwrap_or(f64::NAN)).collect() };
        let text = |k: &str| d.get(k).s().unwrap_or("").to_string();
        let t = Tem {
            n: d.get("n").f().unwrap_or(0.0) as usize,
            nl: d.get("nl").f().unwrap_or(0.0) as usize,
            id: d.get("id").arr().iter().map(|v| v.s().unwrap_or("").to_string()).collect(),
            x: nums("x"),
            y: nums("y"),
            z: nums("z"),
            top_ft: nums("top_ft"),
            bot_ft: nums("bot_ft"),
            r: nums("r"),
            unit: text("unit"),
            survey: text("survey"),
            source: text("source"),
            placement: text("placement"),
        };
        let whole = t.n > 0 && t.nl > 0 && [t.id.len(), t.x.len(), t.y.len(), t.z.len()].iter().all(|k| *k == t.n) && t.top_ft.len() == t.nl && t.bot_ft.len() == t.nl && t.r.len() == t.n * t.nl;
        let sane = t.r.iter().all(|v| *v > 0.0 && v.is_finite()) && t.top_ft.windows(2).all(|w| w[1] > w[0]) && t.top_ft.iter().zip(&t.bot_ft).all(|(a, b)| b > a);
        if !whole || !sane {
            return Err(format!("{SOURCE}: its soundings, layers and resistivities do not match, or a resistivity is not above zero"));
        }
        Ok(Some(t))
    }

    /// The models as they travel: the source's own numbers, with nothing worked out.
    pub fn chunk(&self) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "n": self.n, "nl": self.nl, "id": self.id, "x": self.x, "y": self.y, "z": self.z,
            "top_ft": self.top_ft, "bot_ft": self.bot_ft, "r": self.r,
            "unit": self.unit, "survey": self.survey, "source": self.source, "placement": self.placement,
        }))
        .expect("the soundings serialise")
    }

    /// A sounding's row: where its model is least resistive, and most.
    fn row(&self, k: usize) -> J {
        let r = &self.r[k * self.nl..(k + 1) * self.nl];
        let (mut lo, mut hi) = (0usize, 0usize);
        for (i, v) in r.iter().enumerate() {
            if *v < r[lo] {
                lo = i;
            }
            if *v > r[hi] {
                hi = i;
            }
        }
        let mid = |i: usize| (self.top_ft[i] + self.bot_ft[i]) * 0.5;
        obj(vec![
            ("name", st(&self.id[k])),
            ("ground_ft", num(js_to_fixed(self.z[k], 2))),
            ("least_ohm_m", num(r[lo])),
            ("least_at_ft", num(js_to_fixed(mid(lo), 1))),
            ("most_ohm_m", num(r[hi])),
            ("most_at_ft", num(js_to_fixed(mid(hi), 1))),
            ("at_surface_ohm_m", num(r[0])),
        ])
    }
}

/// The soundings' layer, carrying the models' chunk.
pub fn layer(t: &Tem) -> Layer {
    let deepest = t.bot_ft.last().copied().unwrap_or(0.0);
    let mut l = Layer::new(
        SOUNDINGS,
        Some(SUB),
        &format!("TEM soundings ({})", crate::layers::js_num(t.n as f64)),
        false,
        vec![class("", None, None, sym("circle", 5.0, col(DOT, 1.0), Some("#0D1215".into())))],
        Some(format!("{}: {} soundings, each an inverted model of the ground's resistivity in {} layers to {} ft. {}. From {}. These are the measured models; every slice and map is interpolated from them.", t.survey, t.n, t.nl, crate::layers::js_num(deepest), t.placement, t.source)),
    );
    for k in 0..t.n {
        l.point(0, &t.id[k], [t.x[k], t.y[k]], t.row(k));
    }
    l.decl.model = Some(MODEL.into());
    l.more.push((MODEL.into(), t.chunk()));
    l
}

/// The slice's layer: a name in the layer tree and nothing in the pack. What
/// it shows is gridded from the models when it is switched on.
pub fn slice_layer(t: &Tem) -> Layer {
    let deepest = t.bot_ft.last().copied().unwrap_or(0.0);
    let mut l = Layer::new(
        SLICE,
        Some(SUB),
        "Resistivity — a slice at a depth",
        false,
        vec![class("", None, Some(col("#27A0E3", 0.85)), None)],
        Some(format!("The ground's resistivity at one depth below ground, or at one elevation, anywhere from the surface to {} ft: read off a model gridded from the {} soundings (kriging on a 20-ft grid, drawn within 60 ft of a sounding, as the contractor's own viewer grids them). Worked out when the layer is switched on, not stored. Interpolated and interpreted: the measured models are the soundings' own.", crate::layers::js_num(deepest), crate::layers::js_num(t.n as f64))),
    );
    l.decl.chunk = String::new();
    l.decl.props = None;
    l.decl.worked = Some(JOB.into());
    l
}

/// The derived map's layer: what a slice cannot say, worked out the same way.
pub fn derived_layer(t: &Tem) -> Layer {
    let mut l = Layer::new(
        DERIVED,
        Some(SUB),
        "Resistivity — an interval, or the top of the conductor",
        false,
        vec![class("", None, Some(col("#F08A4B", 0.85)), None)],
        Some(format!("Two maps read off the same model gridded from the {} soundings. An INTERVAL: the layers between two depths below ground, or two elevations, as one value at each node — their geometric mean, the resistivity along the layers (thickness over conductance) and across them, the conductance in siemens, the anisotropy. THE TOP OF THE CONDUCTOR: how far down the model first goes below a resistivity (or above one), its elevation there, and how thick it is to the next crossing back. Worked out when the layer is switched on, not stored. Interpolated and interpreted.", crate::layers::js_num(t.n as f64))),
    );
    l.decl.chunk = String::new();
    l.decl.props = None;
    l.decl.worked = Some(DERIVED_JOB.into());
    l
}

/// The two interpretations' layers: worked out like the slice, and read against
/// the borings and the water bodies as well.
pub fn interpretation_layers() -> Vec<Layer> {
    let mut waste = Layer::new(
        "invest/tem_waste",
        Some(SUB),
        "Base of waste — the borings, and the TEM where it helps",
        false,
        vec![class("", None, Some(col("#EB7F2E", 0.85)), None)],
        Some("How thick the waste is, between the holes: the native contact the 2025 borings logged, kriged over the survey footprint (open water left out), with the depth of the TEM's steepest drop in resistivity as a drift only where that cuts the leave-one-out error by a tenth. The error of each way is said beside it, and so is the error of the holes' plain average. Worked out when the layer is switched on. Interpreted, planning-level.".into()),
    );
    let mut seep = Layer::new(
        "invest/tem_seep",
        Some(SUB),
        "Conductive zones — the impoundment to the lake",
        false,
        vec![class("", None, Some(col("#1F5FC9", 0.85)), None)],
        Some("The resistivity of a band of elevations below the Herman Impoundment's surveyed water, as current running along it meets it (the harmonic mean); what of it is conductive; and the least-resistive way through it from the impoundment to Clear Lake, with the resistivity at that way's worst point: under that, no continuous conductive zone joins the two waters. Worked out when the layer is switched on. Interpreted, planning-level: a conductive zone is not a flow path.".into()),
    );
    for (l, job) in [(&mut waste, "temwaste"), (&mut seep, "temseep")] {
        l.decl.chunk = String::new();
        l.decl.props = None;
        l.decl.worked = Some(job.into());
    }
    vec![waste, seep]
}

pub fn layers(repo: &Path) -> R<Vec<Layer>> {
    let Some(t) = Tem::read(repo)? else {
        println!("layers: no {SOURCE}: the TEM soundings are not packed");
        return Ok(Vec::new());
    };
    let l = layer(&t);
    println!("layers: tem_soundings: {} soundings of {} layers to {} ft; the models travel as {} bytes", t.n, t.nl, t.bot_ft.last().copied().unwrap_or(0.0), l.more[0].1.len());
    let mut l = l;
    let mut read = Vec::new();
    match reference(repo)? {
        Some(r) => {
            read = interpretation_layers();
            println!("layers: tem_ref: {} logged contacts, {} water bodies, water level {}", r["holes"].as_array().map_or(0, Vec::len), r["water"].as_array().map_or(0, Vec::len), r["water_level_ft"]);
            l.more.push((REF.into(), serde_json::to_vec(&r).expect("the reference serialises")));
        }
        None => println!("layers: no {LOGS} or {GIS}: the TEM interpretations have nothing to read beside the model"),
    }
    let (slice, derived) = (slice_layer(&t), derived_layer(&t));
    let mut out = vec![l, slice, derived];
    out.append(&mut read);
    Ok(out)
}

/// The layer table's reference: a point a sounding, from the source.
pub fn refs(repo: &Path) -> Option<(String, Vec<RefF>)> {
    let t = Tem::read(repo).ok()??;
    Some((SOUNDINGS.into(), (0..t.n).filter_map(|k| RefF::new(Kind::Point, 0, t.id[k].clone(), vec![(vec![[t.x[k], t.y[k]]], false)])).collect()))
}

/// Read the models back from the pack: the source's own numbers, every one.
pub fn check(repo: &Path, file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<Option<String>> {
    let Some(d) = cat.layers.iter().find(|l| l.id == SOUNDINGS) else { return Ok(None) };
    let t = Tem::read(repo)?.ok_or(format!("the pack has {SOUNDINGS} and the source has no {SOURCE}"))?;
    if d.model.as_deref() != Some(MODEL) || d.on || d.sub.as_deref() != Some(SUB) {
        return Err(format!("{SOUNDINGS}: on at first open, not under {SUB:?}, or it does not name its models"));
    }
    let v: Value = serde_json::from_slice(&file(MODEL)?).map_err(|e| format!("{MODEL}: {e}"))?;
    let nums = |k: &str| -> Vec<f64> { v[k].as_array().map_or(Vec::new(), |a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()) };
    let same = v["n"] == t.n && v["nl"] == t.nl && nums("x") == t.x && nums("y") == t.y && nums("z") == t.z && nums("top_ft") == t.top_ft && nums("bot_ft") == t.bot_ft && nums("r") == t.r && v["id"].as_array().is_some_and(|a| a.iter().map(|x| x.as_str().unwrap_or("")).eq(t.id.iter().map(String::as_str)));
    if !same {
        return Err(format!("{MODEL}: not the soundings of {SOURCE}, number for number"));
    }
    let rows: Vec<Value> = serde_json::from_slice(&file(d.props.as_deref().unwrap_or(""))?).map_err(|e| format!("{SOUNDINGS}: {e}"))?;
    // each row against its own model, restated: the least and the most of the layers' resistivities
    let bad = rows.iter().enumerate().filter(|(k, row)| {
        let r = &t.r[k * t.nl..(k + 1) * t.nl];
        let (lo, hi) = (r.iter().cloned().fold(f64::MAX, f64::min), r.iter().cloned().fold(f64::MIN, f64::max));
        row["name"] != t.id[*k].as_str() || row["least_ohm_m"].as_f64() != Some(lo) || row["most_ohm_m"].as_f64() != Some(hi) || row["at_surface_ohm_m"].as_f64() != Some(r[0])
    }).count();
    if bad > 0 || rows.len() != t.n {
        return Err(format!("{SOUNDINGS}: {bad} of {} rows are not their sounding's own model", rows.len()));
    }
    // what the interpretations read beside the model: the sources' own, read back whole
    let mut also = String::new();
    if let Some(want) = reference(repo)? {
        let got: Value = serde_json::from_slice(&file(REF)?).map_err(|e| format!("{REF}: {e}"))?;
        if got != want {
            return Err(format!("{REF}: not the logged contacts, water bodies and water level of the sources"));
        }
        let (holes, water) = (got["holes"].as_array().map_or(0, Vec::len), got["water"].as_array().map_or(0, Vec::len));
        let named = |n: &str| got["water"].as_array().is_some_and(|a| a.iter().any(|w| w["name"] == n && w["ring"].as_array().is_some_and(|r| r.len() >= 4)));
        if holes == 0 || !named("Herman Impoundment") || !named("Clear Lake") {
            return Err(format!("{REF}: no logged contact, or no ring for the impoundment or for the lake"));
        }
        also = format!("; beside them {holes} logged native contacts, {water} water bodies and the impoundment's water at {} ft", got["water_level_ft"]);
    }
    let all: Vec<f64> = t.r.clone();
    let (lo, hi) = (all.iter().cloned().fold(f64::MAX, f64::min), all.iter().cloned().fold(f64::MIN, f64::max));
    Ok(Some(format!("TEM soundings: {} models of {} layers read back number for number ({} resistivities, {lo} to {hi} {}), every row its own model's{also}", t.n, t.nl, t.r.len(), t.unit)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layers_that_are_worked_out_have_nothing_in_the_pack_and_name_their_jobs() {
        let t = two();
        for (l, job) in [(slice_layer(&t), "tem"), (derived_layer(&t), "temmap")] {
            assert_eq!(l.decl.worked.as_deref(), Some(job));
            assert!(l.decl.chunk.is_empty() && l.decl.props.is_none() && l.picture.is_none() && l.geom.features.is_empty() && !l.decl.on);
            assert_eq!(l.decl.sub.as_deref(), Some(SUB));
        }
    }

    fn two() -> Tem {
        Tem {
            n: 2, nl: 3, id: vec!["ID1".into(), "ID2".into()], x: vec![100.0, 200.0], y: vec![50.0, 60.0], z: vec![1332.284, 1340.0],
            top_ft: vec![0.0, 3.28, 7.09], bot_ft: vec![3.28, 7.09, 11.52], r: vec![20.0, 5.5, 31.0, 9.0, 9.0, 2.0],
            unit: "ohm-m".into(), survey: "TEM".into(), source: "a file".into(), placement: "placed".into(),
        }
    }

    #[test]
    fn a_sounding_is_a_point_with_its_models_least_and_most_and_the_models_travel_whole() {
        let t = two();
        let l = layer(&t);
        assert_eq!((l.geom.features.len(), l.props.len()), (2, 2));
        assert_eq!(l.decl.model.as_deref(), Some(MODEL));
        let row: Value = serde_json::to_value(&l.props[0]).unwrap();
        assert_eq!((row["name"].as_str(), row["ground_ft"].as_f64(), row["least_ohm_m"].as_f64(), row["least_at_ft"].as_f64(), row["most_ohm_m"].as_f64(), row["most_at_ft"].as_f64()), (Some("ID1"), Some(1332.28), Some(5.5), Some(5.2), Some(31.0), Some(9.3)));
        // two layers tie for the most: the shallower is named
        let tie: Value = serde_json::to_value(&l.props[1]).unwrap();
        assert_eq!((tie["most_at_ft"].as_f64(), tie["least_at_ft"].as_f64()), (Some(1.6), Some(9.3)));
        // the chunk is the source's numbers
        let v: Value = serde_json::from_slice(&l.more[0].1).unwrap();
        assert_eq!(l.more[0].0, MODEL);
        assert_eq!((v["n"].as_u64(), v["nl"].as_u64(), v["r"].as_array().unwrap().len(), v["r"][1].as_f64(), v["top_ft"][2].as_f64()), (Some(2), Some(3), 6, Some(5.5), Some(7.09)));
    }
}
