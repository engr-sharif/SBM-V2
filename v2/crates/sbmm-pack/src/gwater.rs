//! The water under the site, as it goes into the pack.
//!
//! Its source is `data/v2/` (made by `tools/build_gwater.py` from the EA
//! databases and the PDI report's tables, which are not in the repository):
//!
//! * `g/gwater` — the wells, in the wells layer's own order, and every level
//!   read in them, by round. The source's text as it stands, with four things
//!   put before it that the surface through a round is worked out with: the
//!   lattice, the outlines of open water, and what two surveys of the
//!   impoundment found its level to be (its gauge is in the source);
//! * `g/gwground` — the ground at the lattice's nodes: what the depth to the
//!   water is taken from, and what the water does not stand over;
//! * `g/gwchem` — the water results, whole. Read when a well is asked about;
//! * `g/lake` — Clear Lake's level every day since 1913, from USGS
//!   (`data/v2/clear_lake.json`, made by `tools/build_lake.py`), as it stands.
//!   Read when the lake is;
//! * `g/hi` — the impoundment's level since 2000 and its logger's days
//!   (`data/v2/impoundment.json`, made by `tools/build_impoundment.py`), as it
//!   stands. Read when the impoundment is.
//!
//! And a layer, `invest/water_table`, which has nothing in the pack: the
//! surface of a round is worked out when it is looked at (the worker's job
//! `gwater`, `sbmm_kernels::watertable`), never stored.

use crate::layers::{class, col, Layer};
use crate::{Grid, R};
use sbmm_core::catalog::Catalog;
use sbmm_core::surface::Surface;
use sbmm_kernels::watertable::MARGIN_FT;
use serde_json::{json, Value};
use std::path::Path;

pub const WATER: &str = "g/gwater";
pub const GROUND: &str = "g/gwground";
pub const CHEM: &str = "g/gwchem";
pub const LAKE: &str = "g/lake";
pub const HIGH: &str = "g/hi";
/// The layer, and the analysis that works it out.
pub const TABLE: &str = "invest/water_table";
pub const JOB: &str = "gwater";
const SRC: &str = "data/v2/gwater.json";
const CHEM_SRC: &str = "data/v2/gwchem.json";
const LAKE_SRC: &str = "data/v2/clear_lake.json";
const HIGH_SRC: &str = "data/v2/impoundment.json";
/// Feet between the lattice's nodes.
const CELL: f64 = 20.0;
/// The wells' layer, as its row is named.
const WELLS: &str = "invest/monitoring_wells";

fn text(repo: &Path, rel: &str) -> R<Option<String>> {
    let p = repo.join(rel);
    if !p.exists() {
        return Ok(None);
    }
    std::fs::read_to_string(&p).map(Some).map_err(|e| format!("{rel}: {e}"))
}

/// The lattice: the wells' box and the margin round it, out to whole cells.
fn lattice(wells: &Value) -> Option<(f64, f64, usize, usize)> {
    let w: Vec<[f64; 2]> = wells.as_array()?.iter().filter_map(|w| Some([w["x"].as_f64()?, w["y"].as_f64()?])).collect();
    let b = w.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let (x0, y0) = (((b[0] - MARGIN_FT) / CELL).floor() * CELL, ((b[1] - MARGIN_FT) / CELL).floor() * CELL);
    let n = |a: f64, z: f64| ((z + MARGIN_FT - a) / CELL).ceil() as usize + 1;
    Some((x0, y0, n(x0, b[2]), n(y0, b[3])))
}

/// Days since 1970-01-01 of a date written YYYY-MM-DD.
fn civil(s: &str) -> Option<i64> {
    let mut p = s.split('-').map(|v| v.parse::<i64>().ok());
    Some(day(p.next()??, p.next()??, p.next()??))
}

fn day(y: i64, m: i64, d: i64) -> i64 {
    let (y, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * m2 + 2) / 5 + d - 1;
    era * 146_097 + doe - 719_468
}

/// EA's outlines of open water, each once (the geodatabase and the drawings both carry most of them).
fn open_water(repo: &Path) -> Vec<Value> {
    let Some(gis) = crate::pools::source(repo) else { return Vec::new() };
    let mut out: Vec<(Value, [f64; 2])> = Vec::new();
    for f in gis["features"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        if f["properties"]["layer"] != "water" || f["geometry"]["type"] != "Polygon" {
            continue;
        }
        let ring: Vec<[f64; 2]> = f["geometry"]["coordinates"][0].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(|p| Some([(p[0].as_f64()? * 10.0).round() / 10.0, (p[1].as_f64()? * 10.0).round() / 10.0])).collect();
        if ring.len() < 4 {
            continue;
        }
        let n = ring.len() as f64;
        let mid = [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n];
        if out.iter().any(|o| (o.1[0] - mid[0]).hypot(o.1[1] - mid[1]) < 6.0) {
            continue;
        }
        out.push((json!({ "name": f["properties"]["name"].as_str().unwrap_or(""), "ring": ring }), mid));
    }
    out.into_iter().map(|o| o.0).collect()
}

/// The impoundment's level where no gauge says it: the lidar's flat return, and the survey of August 2026. A round
/// between two that agree is held to them.
fn known_level(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> Option<Value> {
    let gis = crate::pools::source(repo)?;
    let pool = crate::pools::build(&gis, stack, origin).into_iter().find(|p| p.name.contains("Herman"))?;
    let s: Value = serde_json::from_str(&std::fs::read_to_string(repo.join("data/datasets/ds_survey_2026.json")).ok()?).ok()?;
    let z = s["points"].as_array()?.iter().find(|p| p["id"] == "Water Level")?["a"]["elevation"].as_f64()?;
    // (and what lets it out first: the lower of the two pipes at the sandbag wall)
    let pipe = s["points"].as_array()?.iter().filter(|p| p["id"].as_str().is_some_and(|i| i.starts_with("SD PIPE"))).filter_map(|p| p["a"]["elevation"].as_f64()).fold(f64::INFINITY, f64::min);
    Some(json!({ "name": pool.name, "out": pipe.is_finite().then_some(pipe), "levels": [
        { "day": day(2024, 1, 30), "z": (pool.level * 100.0).round() / 100.0, "by": "the lidar, Jan 2024" },
        { "day": day(2026, 8, 17), "z": z, "by": "the survey, Aug 2026" },
    ] }))
}

/// The layer, and the pack's three chunks; nothing where the repository has not the source.
pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<(Layer, Vec<(String, Vec<u8>)>)>> {
    let Some(src) = text(repo, SRC)? else {
        println!("layers: no {SRC}: the wells' levels and the water table are not packed");
        return Ok(None);
    };
    let v: Value = serde_json::from_str(&src).map_err(|e| format!("{SRC}: {e}"))?;
    let (x0, y0, nx, ny) = lattice(&v["wells"]).ok_or(format!("{SRC}: no wells"))?;
    // the ground at the nodes, as the grids give it, to a hundredth of a foot; none where there is none
    let (zmin, step) = (1000.0, 0.02);
    let mut h = vec![0u16; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            if let Some(z) = crate::trees::ground(stack, origin, x0 + i as f64 * CELL, y0 + j as f64 * CELL) {
                h[(ny - 1 - j) * nx + i] = (((z - zmin) / step).round() + 1.0) as u16;
            }
        }
    }
    let ground = Surface { x0, y0, cell: CELL, w: nx, h: ny, zmin, zstep: step, v: h }.encode();
    let more = json!({ "lattice": { "x0": x0, "y0": y0, "cell": CELL, "nx": nx, "ny": ny }, "open": open_water(repo), "known": known_level(repo, stack, origin) });
    // the source's own text after them: no number of it is read and written again
    let more = more.to_string();
    let body = src.trim_start().strip_prefix('{').ok_or(format!("{SRC}: not an object"))?;
    let water = format!("{},{body}", &more[..more.len() - 1]);
    let mut out = vec![(WATER.to_string(), water.into_bytes()), (GROUND.to_string(), ground)];
    if let Some(c) = text(repo, CHEM_SRC)? {
        out.push((CHEM.to_string(), c.into_bytes()));
    }
    if let Some(c) = text(repo, LAKE_SRC)? {
        out.push((LAKE.to_string(), c.into_bytes()));
    }
    if let Some(c) = text(repo, HIGH_SRC)? {
        out.push((HIGH.to_string(), c.into_bytes()));
    }
    let n = v["wells"].as_array().map_or(0, Vec::len);
    println!("layers: groundwater: {n} wells, {} readings, a lattice of {nx} x {ny} at {CELL} ft; {}", v["wells"].as_array().map_or(0, |w| w.iter().map(|w| w["levels"].as_array().map_or(0, Vec::len)).sum::<usize>()), out.iter().map(|c| format!("{} {} bytes", c.0, c.1.len())).collect::<Vec<_>>().join(", "));
    let mut l = Layer::new(
        TABLE,
        Some("Groundwater"),
        "Water table through time",
        false,
        vec![class("", None, Some(col("#3FA7D6", 0.8)), None)],
        Some(format!("The water standing in the shallow wells on a round of readings, and a surface through it (kriging on a {CELL}-ft lattice, drawn within the wells' hull and {MARGIN_FT} ft of it). The shallow wells are those whose screen begins no more than 25 ft below the water in them; of a nest, the shallowest with water in its screen. Levels: EA's databases, 1999 to 2024, and the PDI's gauging, 2025 and 2026; the impoundment's by hand and by its loggers; the surface is held at the shores to Clear Lake (USGS 11450000) and the impoundment on the round's days. Elevations NAVD88. Worked out when the layer is switched on, not stored. Interpolated, planning-level.")),
    );
    l.decl.chunk = String::new();
    l.decl.props = None;
    l.decl.worked = Some(JOB.into());
    l.decl.opacity = Some(0.8);
    Ok(Some((l, out)))
}

/// The pack's groundwater read back: the source's text whole, number for number and row for row; its wells the
/// features of the wells' layer, in order; the ground at each node of the lattice the grids' own. Answers what to
/// print, or what is wrong.
pub fn check(repo: &Path, stack: &[Grid], origin: [f64; 2], file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<Option<String>> {
    let Some(d) = cat.layers.iter().find(|l| l.id == TABLE) else { return Ok(None) };
    let src: Value = serde_json::from_str(&text(repo, SRC)?.ok_or(format!("the pack has {TABLE} and the source has no {SRC}"))?).map_err(|e| format!("{SRC}: {e}"))?;
    let got: Value = serde_json::from_slice(&file(WATER)?).map_err(|e| format!("{WATER}: {e}"))?;
    for (k, v) in src.as_object().ok_or("the source is not an object")? {
        if got[k] != *v {
            return Err(format!("{WATER}: its {k:?} is not the source's"));
        }
    }
    if d.on || d.worked.as_deref() != Some(JOB) || !d.chunk.is_empty() {
        return Err(format!("{TABLE}: on at first open, or not worked out"));
    }
    // the wells are the features of their layer, one for one, where that has them and at the elevations it says
    let decl = cat.layers.iter().find(|l| l.id.starts_with(WELLS)).ok_or("no layer of wells")?;
    let rows: Vec<Value> = serde_json::from_slice(&file(decl.props.as_deref().unwrap_or(""))?).map_err(|e| format!("{}: {e}", decl.id))?;
    let wells = got["wells"].as_array().ok_or("no wells")?;
    if rows.len() != wells.len() {
        return Err(format!("{WATER}: {} wells, {} in {}", wells.len(), rows.len(), decl.id));
    }
    let (mut n, mut dry, mut screens) = (0usize, 0usize, 0usize);
    for (w, r) in wells.iter().zip(&rows) {
        let same = |a: &str, b: &str| w[a].as_f64() == r[b].as_f64();
        if w["id"] != r["id"] || !same("toc", "TOC elev (ft NAVD88)") || !same("ground", "Ground elev (ft NAVD88)") || !same("top", "Screen top (ft bgs)") || !same("bot", "Screen bottom (ft bgs)") {
            return Err(format!("{WATER}: {} is not the well {} of {}", w["id"], r["id"], decl.id));
        }
        screens += w["top"].is_number() as usize;
        let mut before = i64::MIN;
        for l in w["levels"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let (day, dtw, z) = (l[0].as_i64().ok_or("a reading with no day")?, l[1].as_f64(), l[2].as_f64());
            if day < before {
                return Err(format!("{WATER}: {}'s readings are not in order", w["id"]));
            }
            before = day;
            // an elevation is the point it was measured from less the depth
            if let (Some(dtw), Some(z), Some(mp)) = (dtw, z, l[5].as_f64().or(w["toc"].as_f64())) {
                if (mp - dtw - z).abs() > 0.022 {
                    return Err(format!("{WATER}: {} on day {day}: {z} is not {mp} less {dtw}", w["id"]));
                }
            }
            n += 1;
            dry += (l[3] == 1) as usize;
        }
    }
    let g = Surface::decode(&file(GROUND)?).map_err(|e| format!("{GROUND}: {e}"))?;
    let at = &got["lattice"];
    if (Some(g.x0), Some(g.y0), Some(g.cell), Some(g.w as u64), Some(g.h as u64)) != (at["x0"].as_f64(), at["y0"].as_f64(), at["cell"].as_f64(), at["nx"].as_u64(), at["ny"].as_u64()) {
        return Err(format!("{GROUND}: not on the lattice"));
    }
    let mut known = 0usize;
    for j in 0..g.h {
        for i in 0..g.w {
            let want = crate::trees::ground(stack, origin, g.x0 + i as f64 * g.cell, g.y0 + j as f64 * g.cell);
            let is = g.z(i, j) as f64;
            match want {
                Some(z) if (z - is).abs() <= 0.011 => known += 1,
                None if is.is_nan() => {}
                _ => return Err(format!("{GROUND}: node {i}, {j} is {is}, the grids say {want:?}")),
            }
        }
    }
    let mut also = String::new();
    if let Some(c) = text(repo, CHEM_SRC)? {
        let want: Value = serde_json::from_str(&c).map_err(|e| format!("{CHEM_SRC}: {e}"))?;
        let got: Value = serde_json::from_slice(&file(CHEM)?).map_err(|e| format!("{CHEM}: {e}"))?;
        if got != want {
            return Err(format!("{CHEM}: not the source's"));
        }
        let (a, s) = (got["analytes"].as_array().map_or(0, Vec::len) as u64, got["samples"].as_array().map_or(0, Vec::len) as u64);
        let r = got["results"].as_array().ok_or("no results")?;
        if r.iter().any(|r| r[0].as_u64().is_none_or(|i| i >= s) || r[1].as_u64().is_none_or(|i| i >= a) || !r[3].is_number()) {
            return Err(format!("{CHEM}: a result of no sample, of no analyte, or with no number"));
        }
        also = format!("; {} water results of {s} samples", r.len());
    }
    if let Some(c) = text(repo, LAKE_SRC)? {
        if file(LAKE)? != c.as_bytes() {
            return Err(format!("{LAKE}: not the source's"));
        }
        let q: Value = serde_json::from_str(&c).map_err(|e| format!("{LAKE_SRC}: {e}"))?;
        let zero = q["zero"].as_f64().ok_or("the lake's gauge has no zero")?;
        // the lake with the wells is the same record: each of its days is the gauge's reading over the gauge's zero
        let day0 = civil(q["first"].as_str().ok_or("the lake's record has no first day")?).ok_or("the lake's first day is not one")?;
        let h = q["h"].as_array().ok_or("the lake has no levels")?;
        let w = got["waters"].as_array().and_then(|w| w.iter().find(|w| w["name"] == "Clear Lake")).ok_or(format!("{WATER}: no lake"))?;
        let mut n = 0;
        for l in w["levels"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let (d, z) = (l[0].as_i64().unwrap_or(-1), l[1].as_f64().unwrap_or(f64::NAN));
            let r = h.get((d - day0) as usize).and_then(Value::as_f64).ok_or(format!("{WATER}: the lake on day {d} is not in its record"))?;
            if ((zero + r / 100.0) - z).abs() > 0.0051 {
                return Err(format!("{WATER}: the lake on day {d} is {z}, its gauge says {}", zero + r / 100.0));
            }
            n += 1;
        }
        also += &format!("; the lake's {} days, {n} of them with the wells", h.iter().filter(|v| v.is_number()).count());
    }
    if let Some(c) = text(repo, HIGH_SRC)? {
        if file(HIGH)? != c.as_bytes() {
            return Err(format!("{HIGH}: not the source's"));
        }
        let q: Value = serde_json::from_str(&c).map_err(|e| format!("{HIGH_SRC}: {e}"))?;
        // the impoundment with the wells is the same record, level for level
        let w = got["waters"].as_array().and_then(|w| w.iter().find(|w| w["name"] == q["name"])).ok_or(format!("{WATER}: no impoundment"))?;
        if w["levels"] != q["levels"] || q["levels"].as_array().is_none_or(Vec::is_empty) {
            return Err(format!("{WATER}: the impoundment's levels are not its own record's"));
        }
        also += &format!("; the impoundment's {} levels", q["levels"].as_array().map_or(0, Vec::len));
    }
    Ok(Some(format!("groundwater: {} wells ({screens} with a screen), {n} readings ({dry} dry) read back number for number; the ground at {known} of {} nodes{also}", wells.len(), g.w * g.h)))
}
