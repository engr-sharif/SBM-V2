//! The drainage map, worked out once when the pack is built (js/drainage.js,
//! js/wherewater.js).
//!
//! In the current app the map is a five-to-ten second job run in the browser
//! over the whole 2-ft site grid the first time its row is ticked. The builder
//! has the same raster and the same kernel, so the pack ships the answer as
//! four ordinary vector layers under one sub-heading:
//!
//! * `framework/drainage_outlets` — a polygon per outlet the map draws;
//! * `framework/drainage_capture` — the through-ponds and the storm inlets,
//!   each with the ground it first captures;
//! * `framework/drainage_paths` — the longest flow path of each outlet;
//! * `framework/water_goes` — "where the water goes", the four classes.
//!
//! The job is the app's own, ported here line for line: the whole site grid,
//! `minPondDepth` 0.25 ft, outlines on the label raster decimated to about a
//! million and a half cells, EA's Clear Lake polygon and its 10-ft buffer, and
//! the conduit list of `js/storm.js` (`conduitsFor` over the site, `outfall`
//! where a conduit ends at an outfall node, and the trunk rule: where several
//! conduits discharge at one node the others point at the trunk). The fourth
//! layer is the same job with the outfalls left un-merged, so each discharge
//! pipe is its own outlet.
//!
//! Areas are the kernel's full-resolution cell counts; outlines are traced on
//! the decimated raster, as the app traces them. Terrain only: where the water
//! goes, never how much.

// The pure part — the conduit list, a run, the names, the four classes and the
// four layers — lives in sbmm-compute (`drainmap`), so the worker's `drainage`
// job builds the same layers with the same code. What stays here reads the
// repository and checks the pack.
pub use sbmm_compute::drainmap::*;

use crate::layers::{read, Layer, RefF, J};
use crate::{Grid, R};
use sbmm_core::catalog::Catalog;
use sbmm_core::vector::VectorLayer;
use sbmm_kernels::drainage::SinkKind;
use sbmm_kernels::geom::ring_area;
use sbmm_kernels::js_to_fixed;
use sbmm_kernels::network::Network;
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

/// The whole-site DEM as the kernels take it, and the network prepared over
/// the stack (or none, when the build has no network).
///
/// Returns every grid of the stack as the kernels read it (finest first, as
/// the stack is), which of them is the whole site's, and the network.
fn inputs(repo: &Path, stack: &[Grid], origin: [f64; 2], packed_net: Option<Network>) -> R<Option<(Vec<sbmm_kernels::Grid>, usize, Option<Network>)>> {
    let Some(k) = stack.iter().position(|g| g.name == "dem_site") else { return Ok(None) };
    let kstack = crate::kernel_stack(stack, origin);
    let net = match packed_net {
        Some(n) => Some(n),
        None => match std::fs::read_to_string(repo.join("data/storm_network.json")) {
            Ok(text) => {
                let d: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("data/storm_network.json: {e}"))?;
                Some(sbmm_compute::storm::from_source(&d, &kstack)?)
            }
            Err(_) => None,
        },
    };
    Ok(Some((kstack, k, net)))
}


/// The storm network as its builder wrote it.
fn read_network(repo: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(repo.join("data/storm_network.json")).ok()?).ok()
}

/// Build the four layers (called from `layers::build`, after the storm network's).
pub fn layers(repo: &Path, stack: &[Grid], origin: [f64; 2], gis: Option<&J>) -> R<Vec<Layer>> {
    let t0 = Instant::now();
    let Some((kstack, k, net)) = inputs(repo, stack, origin, None)? else {
        println!("layers: no data/dem_site: the drainage map is not built");
        return Ok(Vec::new());
    };
    let site = &kstack[k];
    let lake = lake_ring(gis);
    let m = Run::new(site, net.as_ref(), lake.as_ref(), true, true);
    let s = Run::new(site, net.as_ref(), lake.as_ref(), false, false);
    // the area through every cell: the same ground and the same conduit list, asked a second question
    let (flow, accumulation) = crate::accum::layers(site, net.as_ref(), &m)?;
    let names = Names::new(net.as_ref(), gis);
    // and how much water, in a design storm, over the same catchments
    let materials = read_network(repo).map_or(Vec::new(), |d| sbmm_compute::storm::materials_of(&d));
    let storm = crate::rain::build(repo, &crate::rain::Site { stack: &kstack, net: net.as_ref(), materials: &materials, facts: crate::rain::facts(repo), gis, m: &m, s: &s, names: &names, flow: &accumulation })?;
    let mut out = build_layers(&m, &s, &names);
    let verts = |l: &Layer| l.geom.coords.len();
    let bytes = |l: &Layer| serde_json::to_string(&l.props).map_or(0, |p| p.len());
    let acres: Vec<String> = m.r.sinks.iter().filter(|x| !x.rings.is_empty()).map(|x| format!("{} {:.2}", sink_id(&m, net.as_ref(), x), m.acres(x.cells as i64))).collect();
    println!("layers: drainage_outlets: {} outlets drawn of {}, {} ac surveyed ({}), {} vertices, {} bytes of attributes; kernel {:.1} s over {}x{} at {} ft, {} depressions, {} loops, {} flats, outlines at {} ft",
        out[0].geom.features.len(), m.r.sinks.len(), fmt(m.surveyed_ac(), 2), acres.join(", "), verts(&out[0]), bytes(&out[0]), m.secs, m.w, m.h, m.cell, m.r.ponds_total, m.r.loops, m.r.flats, m.d_cell());
    println!("layers: drainage_capture: {} through-ponds and {} inlets drawn (of {} ponds and {} inlets reported), {} vertices, {} bytes of attributes",
        out[1].props.iter().filter(|p| p.get("kind").s() == Some("pond")).count(), out[1].props.iter().filter(|p| p.get("kind").s() == Some("inlet")).count(), m.r.ponds.len(), m.r.inlets.len(), verts(&out[1]), bytes(&out[1]));
    println!("layers: drainage_paths: {} longest flow paths, {} vertices", out[2].geom.features.len(), verts(&out[2]));
    let classes: Vec<String> = out[3].props.iter().fold(Vec::<String>::new(), |mut v, p| {
        let w = format!("{} {}", p.get("class").s().unwrap_or(""), p.get("acres").f().map_or("?".into(), |a| format!("{a:.2}")));
        if !v.contains(&w) {
            v.push(w);
        }
        v
    });
    println!("layers: water_goes: {} outlets in 4 classes ({}), {} vertices; kernel {:.1} s, outfalls un-merged, {} loops, {} flats; the drainage map built in {:.1} s",
        out[3].geom.features.len(), classes.join(", "), verts(&out[3]), s.secs, s.r.loops, s.r.flats, t0.elapsed().as_secs_f64());
    out.extend(flow);
    match storm {
        Some(b) => {
            println!("layers: design storm: {}", b.said());
            out.push(b.layer);
        }
        None => println!("layers: no data/cover.json with its picture, or no data/rainfall.json: the design storm is not built"),
    }
    Ok(out)
}

// ------------------------------------------------------------ verify

/// What the verify holds the four layers against: the job run again (the
/// network read back from the pack's own `storm` chunk, not from the source),
/// the four layers built again from that run, and the recorded numbers.
pub struct Check {
    m: Run,
    s: Run,
    net: Option<Network>,
    /// The un-merged run's class per outlet label, and each class's cells.
    of: HashMap<i32, usize>,
    class_cells: Vec<i64>,
    built: Vec<Layer>,
    /// The flow accumulation over the same run (`accum::Check`), when the pack has its layers.
    pub flow: Option<crate::accum::Check>,
    /// The design storm over the same catchments, run again, when the pack has it.
    pub rain: Option<crate::rain::Built>,
}

/// The numbers the current app's harness records (test/kernels.mjs, the
/// drainage section and §11.9), with the tolerance it gives each.
const OUTLET_REC: [(&str, f64); 3] = [("lake", 403.03), ("off", 293.45), ("outfall:storm_main_lower", 282.01)];
const CLASS_REC: [f64; 4] = [403.03, 84.14, 197.87, 293.45];
const SITE_REC: f64 = 978.49;
const POND_REC: [(&str, &str, f64); 3] = [("Herman", "herman_pipe_s", 1341.53), ("Frog", "pond_culvert", 1415.74), ("Green", "green_outlet", 1394.50)];
const THROUGH_REC: (&str, f64) = ("herman_pipe_s", 37.90);

impl Check {
    pub fn new(repo: &Path, stack: &[Grid], origin: [f64; 2], file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<Option<Check>> {
        if !cat.layers.iter().any(|l| l.id == OUTLETS) {
            return Ok(None);
        }
        let packed = match file(sbmm_compute::storm::CHUNK) {
            Ok(b) => Some(sbmm_compute::storm::from_json(std::str::from_utf8(&b).map_err(|e| e.to_string())?)?),
            Err(_) => None,
        };
        // (the survey's facts, and what each conduit is made of, travel in the network's chunk)
        let materials = file(sbmm_compute::storm::CHUNK).ok().and_then(|b| Some(sbmm_compute::storm::materials_in(std::str::from_utf8(&b).ok()?))).unwrap_or_default();
        let facts = file(sbmm_compute::storm::CHUNK).ok().and_then(|b| sbmm_compute::storm::facts_in(std::str::from_utf8(&b).ok()?));
        let Some((kstack, k, net)) = inputs(repo, stack, origin, packed)? else { return Ok(None) };
        let site = &kstack[k];
        let gis = read(repo, "data/design_gis.json")?;
        let lake = lake_ring(gis.as_ref());
        let m = Run::new(site, net.as_ref(), lake.as_ref(), true, true);
        let s = Run::new(site, net.as_ref(), lake.as_ref(), false, false);
        let flow = crate::accum::Check::new(site, net.as_ref(), lake.as_ref(), &m, cat)?;
        let names = Names::new(net.as_ref(), gis.as_ref());
        let rain = match flow.as_ref().filter(|_| cat.layers.iter().any(|l| l.id == crate::rain::COVER)) {
            Some(f) => crate::rain::build(repo, &crate::rain::Site { stack: &kstack, net: net.as_ref(), materials: &materials, facts, gis: gis.as_ref(), m: &m, s: &s, names: &names, flow: f.flow() })?,
            None => None,
        };
        let built = build_layers(&m, &s, &names);
        let (wcs, of) = ww_classes(&s, &names);
        let class_cells = wcs.iter().map(|c| c.cells).collect();
        drop(names);
        drop(kstack);
        Ok(Some(Check { m, s, net, of, class_cells, built, flow, rain }))
    }

    /// The layer table's reference for the four layers: the features of the
    /// second run, built again. This is a SECOND RUN, not a second source —
    /// the layers are computed, and there is nothing else to read them from;
    /// `check` says what the honest checks are.
    pub fn refs(&self) -> HashMap<String, Vec<RefF>> {
        let mut out = HashMap::new();
        for l in &self.built {
            let v = &l.geom;
            let rf = v.features.iter().filter_map(|f| RefF::new(f.kind, f.class, f.label.clone(), v.parts_of(f).iter().map(|p| (v.part(p).to_vec(), p.hole)).collect())).collect();
            out.insert(l.decl.id.clone(), rf);
        }
        if let Some(f) = &self.flow {
            out.extend(f.refs());
        }
        // (the cover is a grid and has no features: its reference is none)
        if let Some(r) = &self.rain {
            out.insert(r.layer.decl.id.clone(), Vec::new());
        }
        out
    }

    /// The merged run (the accumulation's check reads its conduit list and its outlets).
    pub fn merged(&self) -> &Run {
        &self.m
    }

    /// Read the four layers back from the pack and check them: the recorded
    /// numbers; the identities between the two runs; every attribute row
    /// against the second run's tables, restated here from the cell counts;
    /// every polygon's ring area against the decimated cell count it was
    /// traced from.
    pub fn check(&self, file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog, origin: [f64; 2]) -> R<bool> {
        let mut ok = true;
        println!("\ndrainage map: the four layers read back from the pack, against the job run again ({:.1} s + {:.1} s) and the recorded numbers", self.m.secs, self.s.secs);
        let mut rows: HashMap<&str, Vec<serde_json::Value>> = HashMap::new();
        let mut geoms: HashMap<&str, VectorLayer> = HashMap::new();
        for id in [OUTLETS, CAPTURE, PATHS, WATER_GOES] {
            let Some(d) = cat.layers.iter().find(|l| l.id == id) else {
                println!("  {id}: not in the catalog");
                ok = false;
                continue;
            };
            geoms.insert(id, VectorLayer::from_bytes(&file(&d.chunk)?, origin).map_err(|e| format!("{id}: {e}"))?);
            rows.insert(id, serde_json::from_slice(&file(d.props.as_deref().unwrap_or(""))?).map_err(|e| format!("{id}: {e}"))?);
            if d.on || d.sub.as_deref() != Some(SUB) || d.classes.len() > crate::layers::MAX_CLASSES {
                println!("  {id}: on at first open, not under {SUB:?}, or more than {} classes", crate::layers::MAX_CLASSES);
                ok = false;
            }
        }
        if !ok {
            return Ok(false);
        }
        let net = self.net.as_ref();
        let mut line = |what: String, pass: bool| {
            println!("  {:<92} {}", what, if pass { "ok" } else { "FAIL" });
            ok &= pass;
        };
        let row_by = |id: &str, key: &str, val: &str| -> Option<&serde_json::Value> { rows[id].iter().find(|r| r[key].as_str() == Some(val)) };
        let f = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap_or(f64::NAN);
        let a = |r: &Run, cells: i64| js_to_fixed(r.acres(cells), 3);
        let sink_m = |id: &str| self.m.r.sinks.iter().find(|x| sink_id(&self.m, net, x) == id);
        let sink_s = |id: &str| self.s.r.sinks.iter().find(|x| sink_id(&self.s, net, x) == id);
        let inlet_m = |id: &str| self.m.r.inlets.iter().find(|q| self.m.link(q.conduit).zip(net).is_some_and(|(l, n)| n.links[l].id == id));
        let pond_m = |id: &str| self.m.r.ponds.iter().find(|p| format!("pond:{}", p.pond) == id);

        // ---- the recorded numbers, read off the packed rows
        for (id, rec) in OUTLET_REC {
            let got = row_by(OUTLETS, "id", id).map_or(f64::NAN, |r| f(r, "acres"));
            line(format!("outlet {id}: {got:.2} ac (recorded {rec:.2} +/- 0.5)"), (got - rec).abs() <= 0.5);
        }
        let nout = rows[OUTLETS].iter().filter(|r| r["kind"] == "outfall").count();
        line(format!("exactly one outlet at the storm outfall: {nout}"), nout == 1);
        let mut csum = 0.0;
        for (k, rec) in CLASS_REC.iter().enumerate() {
            let got = row_by(WATER_GOES, "class", CLASSES[k].0).map_or(f64::NAN, |r| f(r, "acres"));
            csum += got;
            line(format!("where the water goes, {}: {got:.2} ac (recorded {rec:.2} +/- 0.5)", CLASSES[k].0), (got - rec).abs() <= 0.5);
        }
        let site = self.m.surveyed_ac();
        line(format!("the four classes sum to {csum:.3} ac; the surveyed site is {site:.3} (recorded {SITE_REC} +/- 0.05)"), (csum - site).abs() <= 0.005 && (site - SITE_REC).abs() <= 0.05);
        let (tid, trec) = THROUGH_REC;
        let got = rows[CAPTURE].iter().find(|r| r["via"].as_str() == Some(tid)).map_or(f64::NAN, |r| f(r, "via_through_ac"));
        let again = inlet_m(tid).map_or(f64::NAN, |q| a(&self.m, (q.cells + q.via_cells) as i64));
        line(format!("{tid}'s through area, on the row of the pond that leaves through it: {got:.2} ac (recorded {trec:.2} +/- 0.3; run again {again:.2})"), (got - trec).abs() <= 0.3 && got == again);
        // §11.9: what reaches the impoundment directly IS that through area
        let direct: f64 = rows[CAPTURE].iter().filter(|r| r["kind"] == "pond" && r["via"].as_str().is_some_and(|v| BARREL_IDS.contains(&v))).map(|r| f(r, "acres")).sum();
        line(format!("the ponds that leave through the barrels capture {direct:.3} ac first, the barrels' through area is {got:.3} (+/- 0.01)"), (direct - got).abs() <= 0.01);
        for (name, via, rec) in POND_REC {
            let lv = rows[CAPTURE].iter().find(|r| r["kind"] == "pond" && r["via"].as_str() == Some(via)).map_or(f64::NAN, |r| f(r, "level_ft"));
            line(format!("{name}: level {lv:.2} ft via {via} (recorded {rec:.2} +/- 0.02)"), (lv - rec).abs() <= 0.02);
        }
        // the harness finds the impoundment by either barrel and requires the south one
        let north = rows[CAPTURE].iter().any(|r| r["via"].as_str() == Some("herman_pipe_n"));
        line(format!("no pond leaves through the north barrel: {}", !north), !north);
        for (what, r) in [("merged", &self.m), ("un-merged", &self.s)] {
            line(format!("the {what} run: {} loops, {} flats", r.r.loops, r.r.flats), r.r.loops == 0 && r.r.flats == 0);
        }

        // ---- the identities between the two runs
        let cells = |r: &Run, k: SinkKind| r.r.sinks.iter().filter(|x| x.kind == k).map(|x| x.cells as i64).sum::<i64>();
        let row_cells = |k: usize| row_by(WATER_GOES, "class", CLASSES[k].0).map_or(0.0, |r| f(r, "cells"));
        line(format!("the two piped classes ({} cells) are the merged run's one outfall ({} cells)", row_cells(1) + row_cells(2), cells(&self.m, SinkKind::Outfall)), row_cells(1) + row_cells(2) == cells(&self.m, SinkKind::Outfall) as f64);
        line(format!("Clear Lake is the merged run's lake catchment, cell for cell ({} / {})", row_cells(0), cells(&self.m, SinkKind::Lake)), row_cells(0) == cells(&self.m, SinkKind::Lake) as f64);
        line(format!("both runs cover the same surveyed ground ({} / {} cells)", self.m.r.surveyed, self.s.r.surveyed), self.m.r.surveyed == self.s.r.surveyed);
        let all: i64 = self.m.r.sinks.iter().map(|x| x.cells as i64).sum();
        line(format!("every surveyed cell has exactly one outlet ({all} / {})", self.m.r.surveyed), all == self.m.r.surveyed);
        let wall: i64 = self.class_cells.iter().sum();
        line(format!("every surveyed cell has exactly one class ({wall} / {})", self.s.r.surveyed), wall == self.s.r.surveyed);

        // ---- every attribute row against the second run's tables
        let mut bad: Vec<String> = Vec::new();
        for r in &rows[OUTLETS] {
            let id = r["id"].as_str().unwrap_or("");
            let good = sink_m(id).is_some_and(|x| f(r, "acres") == a(&self.m, x.cells as i64) && f(r, "cells") == x.cells as f64 && f(r, "longest_ft") == js_to_fixed(x.longest_ft, 1));
            if !good {
                bad.push(format!("outlet {id}"));
            }
        }
        for r in &rows[PATHS] {
            let id = r["id"].as_str().unwrap_or("");
            if !sink_m(id).is_some_and(|x| f(r, "length_ft") == js_to_fixed(x.longest_ft, 1) && x.path.len() >= 2) {
                bad.push(format!("path {id}"));
            }
        }
        for r in &rows[CAPTURE] {
            let id = r["id"].as_str().unwrap_or("");
            let good = if r["kind"] == "pond" {
                pond_m(id).is_some_and(|p| {
                    let through = p.via.and_then(|v| self.m.r.inlets.iter().find(|q| q.conduit == v)).map(|q| a(&self.m, (q.cells + q.via_cells) as i64));
                    f(r, "acres") == a(&self.m, p.contributing_cells as i64) && f(r, "level_ft") == js_to_fixed(p.level, 2) && f(r, "depth_ft") == js_to_fixed(p.level - p.zmin, 2) && f(r, "water_ac") == a(&self.m, p.cells as i64) && r["via_through_ac"].as_f64() == through
                })
            } else {
                inlet_m(id).is_some_and(|q| f(r, "acres") == a(&self.m, q.cells as i64) && f(r, "through_ac") == a(&self.m, (q.cells + q.via_cells) as i64))
            };
            if !good {
                bad.push(format!("capture {id}"));
            }
        }
        for r in &rows[WATER_GOES] {
            let id = r["outlet"].as_str().unwrap_or("");
            let k = CLASSES.iter().position(|c| r["class"].as_str() == Some(c.0));
            let good = sink_s(id).zip(k).is_some_and(|(x, k)| self.of.get(&x.label) == Some(&k) && f(r, "outlet_ac") == a(&self.s, x.cells as i64) && f(r, "cells") == self.class_cells[k] as f64 && f(r, "acres") == a(&self.s, self.class_cells[k]));
            if !good {
                bad.push(format!("water_goes {id}"));
            }
        }
        let n = rows.values().map(|v| v.len()).sum::<usize>();
        line(format!("{n} attribute rows against the second run's tables: {}", if bad.is_empty() { "all agree".to_string() } else { bad.join(", ") }), bad.is_empty());

        // ---- every polygon's ring area against the decimated cell count it was traced from
        let count = |raster: &[i32]| -> HashMap<i32, i64> {
            let mut c = HashMap::new();
            for &v in raster {
                *c.entry(v).or_insert(0i64) += 1;
            }
            c
        };
        let (lab_m, first_m, lab_s) = (count(&self.m.r.labels), count(&self.m.r.first), count(&self.s.r.labels));
        let traced = |layer: &str, r: &serde_json::Value| -> Option<(f64, i64)> {
            let id = r[if layer == WATER_GOES { "outlet" } else { "id" }].as_str()?;
            match layer {
                OUTLETS => Some((self.m.d_cell(), *lab_m.get(&sink_m(id)?.label)?)),
                CAPTURE if r["kind"] == "pond" => Some((self.m.d_cell(), *first_m.get(&pond_m(id)?.label)?)),
                CAPTURE => Some((self.m.d_cell(), *first_m.get(&inlet_m(id)?.label)?)),
                _ => Some((self.s.d_cell(), *lab_s.get(&sink_s(id)?.label)?)),
            }
        };
        println!("  {:<28} {:>5} {:>14} {:>14} {:>8}", "ring area check", "polys", "rings (ac)", "cells (ac)", "worst");
        for id in [OUTLETS, CAPTURE, WATER_GOES] {
            let v = &geoms[id];
            let (mut sr, mut sc, mut worst, mut fails) = (0.0, 0.0, 0.0f64, 0usize);
            for (fi, feat) in v.features.iter().enumerate() {
                let (mut area, mut perim) = (0.0, 0.0);
                for p in v.parts_of(feat) {
                    let r = v.part(p);
                    area += if p.hole { -ring_area(r) } else { ring_area(r) };
                    perim += (0..r.len()).map(|k| (r[(k + 1) % r.len()][0] - r[k][0]).hypot(r[(k + 1) % r.len()][1] - r[k][1])).sum::<f64>();
                }
                let Some((dc, n)) = traced(id, &rows[id][fi]) else {
                    fails += 1;
                    continue;
                };
                let counted = n as f64 * dc * dc;
                // the outline is the half-way line between a cell of the label and one that
                // is not, simplified at one cell: it can differ from the count only along
                // its own length, and by less than half a cell on average
                let ratio = (area - counted).abs() / (0.5 * perim * dc).max(1e-9);
                worst = worst.max(ratio);
                fails += (ratio > 1.0) as usize;
                sr += area;
                sc += counted;
            }
            println!("  {:<28} {:>5} {:>14.3} {:>14.3} {:>8.3}", id, v.features.len(), sr / SQFT_PER_AC, sc / SQFT_PER_AC, worst);
            line(format!("{id}: every ring area within half a cell along its outline of the count it was traced from"), fails == 0);
        }
        Ok(ok)
    }
}
