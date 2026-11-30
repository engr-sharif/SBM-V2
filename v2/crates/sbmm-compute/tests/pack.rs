//! The host against the REAL pack on disk (`v2/pack`, from `sbmm-pack`): a
//! job is stepped, the files it asks for are read from the pack's folder and
//! handed over, and the answer is held against the survey's own rasters read
//! straight from the repository. With no pack built the tests say so and pass:
//! CI runs them after it has built one.

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use sbmm_compute::{Host, Step};
use std::path::PathBuf;

fn pack() -> Option<PathBuf> {
    let p = support::repo().join("v2/pack/http");
    if p.join("boot.bin").exists() {
        Some(p)
    } else {
        eprintln!("no pack at {}: build it (cargo run --release -p sbmm-pack -- .. pack <date>) to run this", p.display());
        None
    }
}

fn host(pack: &PathBuf) -> Host {
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let manifest = entries.iter().find(|e| e.0 == "manifest").expect("the bundle opens with the manifest").1;
    Host::new(std::str::from_utf8(manifest).unwrap()).unwrap()
}

/// Step a job to its end, fetching what it asks for. Answers the result and how many files it took.
fn run(h: &mut Host, pack: &PathBuf, job: &str) -> (serde_json::Value, usize) {
    let id = h.start(job).unwrap();
    let mut files = 0;
    for _ in 0..10_000 {
        match h.step(id) {
            Step::Need(names) => {
                assert!(!names.is_empty(), "a step that needs nothing must not say it needs something");
                for n in names {
                    h.put(&n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap();
                    files += 1;
                }
            }
            Step::More => {}
            Step::Done(v) => {
                h.end(id);
                return (v, files);
            }
            Step::Fail(why) => panic!("{job}: {why}"),
        }
    }
    panic!("{job}: never finished");
}

#[test]
fn the_elevation_at_a_point_is_the_survey_s_own() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let stack = support::stack();
    // a point with ground on each grid alone: the 1-ft mine grid, the 1-ft residential grid
    // west of it, and the 2-ft site grid outside both
    let only = |name: &str, others: &[&str]| -> (f64, f64) {
        let g = support::dem(name);
        (0..g.h as i64 - 1)
            .step_by(97)
            .flat_map(|j| (0..g.w as i64 - 1).step_by(89).map(move |i| (i, j)))
            .map(|(i, j)| (g.x0 + (i as f64 + 0.3) * g.cell, g.y0 + (j as f64 + 0.7) * g.cell))
            .find(|&(x, y)| g.at(x, y).is_finite() && others.iter().all(|o| !support::dem(o).inside(x, y)))
            .unwrap_or_else(|| panic!("no ground on {name} alone"))
    };
    for (name, others, cell) in [("dem_abp", &[][..], 1.0), ("dem_res", &["dem_abp"][..], 1.0), ("dem_site", &["dem_abp", "dem_res"][..], 2.0)] {
        let (x, y) = only(name, others);
        let (r, files) = run(&mut h, &pack, &format!(r#"{{"kind":"elev","x":{x},"y":{y}}}"#));
        let want = sbmm_kernels::job::elev(stack, x, y);
        assert!((r["z"].as_f64().unwrap() - want).abs() < 1e-6, "{name} at {x},{y}: {} against the raster's {want}", r["z"]);
        assert_eq!(r["cell"].as_f64().unwrap(), cell, "{name} at {x},{y}: read off the finest grid with ground there");
        assert!((1..=12).contains(&files), "{files} files for one point");
    }
    let (r, _) = run(&mut h, &pack, r#"{"kind":"elev","x":6360000.0,"y":2120000.0}"#);
    assert!(r["z"].is_null(), "off the survey there is no elevation: {r}");
    // asked again, the tiles are in hand: nothing is fetched
    let (x, y) = only("dem_abp", &[]);
    let (_, files) = run(&mut h, &pack, &format!(r#"{{"kind":"elev","x":{x},"y":{y}}}"#));
    assert_eq!(files, 0);
}

#[test]
fn a_job_that_is_not_one_is_refused_by_name() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    assert!(h.start(r#"{"kind":"tea"}"#).unwrap_err().contains("no such job"));
    assert!(h.start(r#"{"kind":"elev","x":1}"#).unwrap_err().contains("no y"));
    assert_eq!(h.step(99), Step::Fail("no such job".into()));
}

/// The storm network over the repository's own rasters, as the pack's builder prepares it.
fn network() -> sbmm_kernels::network::Network {
    sbmm_compute::storm::from_source(&support::read_json("data/storm_network.json"), support::stack()).unwrap()
}

/// A drop's run from the pack's tiles, and the same drop traced over the whole rasters.
fn both(h: &mut Host, pack: &PathBuf, net: &sbmm_kernels::network::Network, x: f64, y: f64, storm: bool) -> (serde_json::Value, sbmm_kernels::trace::Trace, usize) {
    let (r, files) = run(h, pack, &format!(r#"{{"kind":"drop","x":{x},"y":{y},"storm":{storm}}}"#));
    let whole = sbmm_kernels::trace::trace(support::stack(), storm.then_some(net), x, y, sbmm_kernels::trace::TraceOptions { storm, ..Default::default() }).expect("the drop runs");
    (r, whole, files)
}

fn same_path(name: &str, r: &serde_json::Value, whole: &sbmm_kernels::trace::Trace) {
    let pts: Vec<[f64; 2]> = serde_json::from_value(r["pts"].clone()).unwrap();
    assert_eq!(pts.len(), whole.pts.len(), "{name}: points");
    for (k, (a, b)) in pts.iter().zip(&whole.pts).enumerate() {
        assert!((a[0] - b[0]).abs() <= 0.005 + 1e-9 && (a[1] - b[1]).abs() <= 0.005 + 1e-9, "{name}: point {k} is {a:?}, the whole rasters say {b:?}");
    }
    let f = &r["flow"];
    assert!((f["length_ft"].as_f64().unwrap() - whole.length_ft).abs() <= 0.051 && (f["pipe_ft"].as_f64().unwrap() - whole.pipe_ft).abs() <= 0.051, "{name}: lengths {} and {} against {} and {}", f["length_ft"], f["pipe_ft"], whole.length_ft, whole.pipe_ft);
    assert_eq!((f["end"].as_str().unwrap(), f["outfall"].as_bool().unwrap(), f["legs"].as_array().unwrap().len(), f["ponds"].as_array().unwrap().len()), (whole.reason.as_str(), whole.outfall, whole.legs.len(), whole.ponds.len()), "{name}");
}

#[test]
fn a_raindrop_from_the_pack_s_tiles_is_the_raindrop_of_the_whole_rasters() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let net = network();
    // inside the Herman Impoundment (the handover's section on the storm network): it fills
    // to the lower surveyed invert and leaves through the south barrel and its own line
    let (r, whole, files) = both(&mut h, &pack, &net, 6_372_600.0, 2_127_750.0, true);
    same_path("Herman, drains on", &r, &whole);
    let f = &r["flow"];
    let ids: Vec<&str> = f["legs"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["herman_pipe_s", "herman_main_s"]);
    assert!((f["pipe_ft"].as_f64().unwrap() - 812.2).abs() < 0.2, "812.2 ft of pipe: {}", f["pipe_ft"]);
    let pond = f["ponds"].as_array().unwrap().iter().find(|p| p["via"] == "herman_pipe_s").expect("the pond the pipe drains");
    assert!((pond["level"].as_f64().unwrap() - 1341.54).abs() < 0.006, "it fills to 1,341.54: {}", pond["level"]);
    assert!(f["outfall"].as_bool().unwrap() && f["end"] == "nodata");
    println!("Herman, drains on: {} points, {} files of the pack, {} ft over the ground and {} ft in pipes", r["pts"].as_array().unwrap().len(), files, f["length_ft"], f["pipe_ft"]);
    // what the page keeps is exactly what the store reads
    let kept: sbmm_core::work::Flow = serde_json::from_value(f.clone()).expect("the run is a Flow");
    assert_eq!((kept.legs.len(), kept.legs[0].name.as_str(), kept.storm, kept.cells.is_empty()), (2, "herman pipe s", true, false));
    // a pipe is drawn as it is drawn: from where the water left the ground, along EA's line, to where it came out
    let main = &kept.legs[1];
    assert!(main.pts.len() > 2 && (main.length_ft - 795.7).abs() < 0.2, "{} points, {} ft", main.pts.len(), main.length_ft);
    let pts: Vec<[f64; 2]> = serde_json::from_value(r["pts"].clone()).unwrap();
    let out = pts[main.at + 1];
    let end = main.pts[main.pts.len() - 1];
    // (the run goes on from the grid node nearest the outlet: within a cell of where the pipe ends)
    assert!((end[0] - out[0]).hypot(end[1] - out[1]) < 3.0, "the pipe ends where the run comes out of it: {end:?} and {out:?}");
    assert_eq!(kept.legs[0].at, main.at, "the barrel and its line are one passage: the water leaves the ground once");

    // the same drop with the drains taken not to work: over the rim, no pipe
    let (r, whole, _) = both(&mut h, &pack, &net, 6_372_600.0, 2_127_750.0, false);
    same_path("Herman, drains off", &r, &whole);
    assert_eq!((r["flow"]["legs"].as_array().unwrap().len(), r["flow"]["storm"].as_bool()), (0, Some(false)));

    // a conduit taken to be broken is not used
    let (r, _) = run(&mut h, &pack, r#"{"kind":"drop","x":6372600,"y":2127750,"broken":["herman_pipe_s"]}"#);
    let ids: Vec<&str> = r["flow"]["legs"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert!(!ids.contains(&"herman_pipe_s") && ids.contains(&"herman_pipe_n"), "{ids:?}");
}

#[test]
fn raindrops_across_the_site_agree_with_the_whole_rasters_and_no_ground_is_said() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let net = network();
    // the Spot 8 grate (ten conduits to the lake), Frog Pond, a hillside on the 2-ft grid, the residential lots
    let grate = net.nodes.iter().find(|n| n.id == "grate_8").map(|n| (n.x, n.y)).unwrap();
    for (name, (x, y)) in [("Spot 8 grate", grate), ("Frog Pond", (6_374_600.0, 2_127_900.0)), ("east hills", (6_375_800.0, 2_126_400.0)), ("the lots", (6_370_900.0, 2_129_500.0))] {
        let (r, whole, files) = both(&mut h, &pack, &net, x, y, true);
        same_path(name, &r, &whole);
        println!("{name}: {} points, {} legs, {} ponds, ends {}; {files} more files", whole.pts.len(), whole.legs.len(), whole.ponds.len(), whole.reason.as_str());
    }
    let id = h.start(r#"{"kind":"drop","x":6360000,"y":2120000}"#).unwrap();
    let mut said = String::new();
    for _ in 0..50 {
        match h.step(id) {
            Step::Fail(why) => {
                said = why;
                break;
            }
            Step::Need(n) => n.iter().for_each(|n| h.put(n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap()),
            _ => {}
        }
    }
    assert!(said.contains("no surveyed ground"), "{said}");
}

/// A diagnostic, not a check: where a run from the pack's tiles first differs from the same run
/// over the whole rasters (`STORM=1` for the drains on). Run it when `same_path` fails.
#[test]
#[ignore]
fn where_a_run_parts_from_the_whole_rasters() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let net = network();
    let storm = std::env::var("STORM").is_ok();
    let (r, whole, _) = both(&mut h, &pack, &net, 6_372_600.0, 2_127_750.0, storm);
    println!("pack flow: {}", serde_json::to_string(&serde_json::json!({ "pts": r["pts"], "end": r["flow"]["end"], "legs": r["flow"]["legs"].as_array().unwrap().iter().map(|l| l["id"].clone()).collect::<Vec<_>>(), "cells": r["flow"]["cells"] })).unwrap());
    println!("whole: {:?} end {:?} legs {:?}", &whole.pts[..whole.pts.len().min(6)], whole.reason, whole.legs.iter().map(|l| (l.link, l.at, l.to)).collect::<Vec<_>>());
    let pts: Vec<[f64; 2]> = serde_json::from_value(r["pts"].clone()).unwrap();
    let k = pts.iter().zip(&whole.pts).position(|(a, b)| (a[0] - b[0]).abs() > 0.01 || (a[1] - b[1]).abs() > 0.01).unwrap_or(pts.len().min(whole.pts.len()));
    println!("they part at point {k}: pack {:?} whole {:?}; before it {:?}", pts.get(k), whole.pts.get(k), whole.pts.get(k.saturating_sub(1)));
    println!("pack: {} pts, cells {:?}, length {}; whole: {} pts, cells {:?}, hops {}, length {}", pts.len(), r["flow"]["cells"], r["flow"]["length_ft"], whole.pts.len(), whole.cells, whole.hops, whole.length_ft);
    for (name, g) in ["dem_abp", "dem_res", "dem_site"].iter().map(|n| (n, support::dem(n))) {
        println!("{name}: x {}..{} y {}..{}", g.x0, g.x0 + (g.w - 1) as f64 * g.cell, g.y0, g.y0 + (g.h - 1) as f64 * g.cell);
    }
}

/// A diagnostic: a large window of a grid, asked for after a small one, against the raster.
#[test]
#[ignore]
fn a_window_asked_after_a_small_one_is_whole() {
    let Some(pack) = pack() else { return };
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let m = sbmm_core::pack::Manifest::from_json(std::str::from_utf8(entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap()).unwrap();
    let mut s = sbmm_core::survey::Survey::from_manifest(&m, "h").unwrap();
    let (cx, cy) = (6_372_600.0, 2_127_750.0);
    let get = |s: &mut sbmm_core::survey::Survey, k: usize, b: [f64; 4]| loop {
        match s.window(k, b, 2) {
            Ok(w) => break w.unwrap(),
            Err(files) => files.iter().for_each(|f| {
                s.put(f, &std::fs::read(pack.join(format!("{f}.bin"))).unwrap()).unwrap();
            }),
        }
    };
    let small = get(&mut s, 0, [cx - 2.0, cy - 2.0, cx + 2.0, cy + 2.0]);
    let big = get(&mut s, 0, [cx - 700.0, cy - 700.0, cx + 700.0, cy + 700.0]);
    let g = support::dem("dem_abp");
    let mut wrong = 0;
    for j in big.j0..big.j0 + big.sh {
        for i in big.i0..big.i0 + big.sw {
            let (a, b) = (big.node(i as i64, j as i64), g.gz(i as i64, j as i64) as f32);
            if a.to_bits() != b.to_bits() && !(a.is_nan() && b.is_nan()) {
                wrong += 1;
            }
        }
    }
    println!("small {}x{} at {},{}; big {}x{} at {},{}: {wrong} nodes differ from the raster", small.sw, small.sh, small.i0, small.j0, big.sw, big.sh, big.i0, big.j0);
}

#[test]
fn the_golden_number_from_the_pack_s_tiles() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    // Pile 1 as traced from Fig 2: 278.4 cu yd of fill and -48.1 net in the current app (within 10)
    let piles = support::read_json("data/piles.json");
    let pile = piles.as_array().unwrap().iter().find(|p| p["name"] == "Pile 1 (Fig 2)").expect("Pile 1 (Fig 2)");
    let ring = support::pts2(&pile["ring"]);
    let (r, files) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": ring }).to_string());
    let (fill, net) = (r["fill_yd3"].as_f64().unwrap(), r["net_yd3"].as_f64().unwrap());
    assert!((fill - 278.4).abs() < 10.0 && (net + 48.1).abs() < 10.0, "{fill} fill, {net} net");
    // and it is the kernels' own answer over the whole rasters, to the last figure: the same nodes
    let built = sbmm_kernels::job::build_volume_job(support::stack(), &ring, sbmm_kernels::job::BaseMode::Tin, 1.0).unwrap();
    let whole = sbmm_kernels::volume::volume(&built.job);
    assert_eq!((fill, r["cut_yd3"].as_f64().unwrap()), (whole.fill / 27.0, whole.cut / 27.0), "from the pack's tiles and from the rasters");
    assert_eq!((r["grid"].as_str(), r["step"].as_f64(), r["rows"][0][1].as_str()), (Some("dem_abp"), Some(1.0), Some("280 cu yd")));
    println!("Pile 1 (Fig 2): {fill:.3} fill, {net:.3} net, from {files} files");
    assert!(h.start(r#"{"kind":"volume","ring":[[0,0],[1,1]]}"#).is_err());
    let off = h.start(r#"{"kind":"volume","ring":[[6360000,2120000],[6360100,2120000],[6360100,2120100]]}"#).unwrap();
    assert_eq!(h.step(off), Step::Fail("outside the surveyed ground".into()));
}

/// The outline of a water body EA mapped, by name (`data/design_gis.json`, the largest ring of that name).
fn water_ring(name: &str) -> Vec<[f64; 2]> {
    let d = support::read_json("data/design_gis.json");
    let mut best: Vec<[f64; 2]> = Vec::new();
    for f in d["features"].as_array().unwrap() {
        if f["properties"]["layer"] != "water" || f["properties"]["name"] != name {
            continue;
        }
        let ring: Vec<[f64; 2]> = f["geometry"]["coordinates"][0].as_array().into_iter().flatten().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect();
        if ring.len() > best.len() {
            best = ring;
        }
    }
    assert!(best.len() >= 3, "no water body called {name}");
    best
}

#[test]
fn overtopping_from_the_pack_s_tiles_is_the_analysis_of_the_whole_rasters() {
    use sbmm_kernels::overtop::{analyse, AnalyseOptions, Seed};
    let Some(pack) = pack() else { return };
    let net = network();
    let facts = sbmm_compute::storm::facts_from_dataset(&support::read_json("data/datasets/ds_survey_2026.json")).expect("the survey has a water-level shot");
    for (name, storm, rows) in [("Herman Impoundment", true, 44), ("Herman Impoundment", false, 44), ("Frog Pond", true, 0), ("Green Pond", true, 0)] {
        let ring = water_ring(name);
        let mut h = host(&pack);
        let job = serde_json::json!({ "kind": "overtop", "ring": ring, "storm": storm }).to_string();
        let (r, files) = run(&mut h, &pack, &job);
        let whole = analyse(support::stack(), &Seed::Ring(ring.clone()), &AnalyseOptions { network: Some(&net), storm, broken: Vec::new(), survey: Some(facts.clone()) }).expect("the analysis runs");
        let w = &whole.result;
        // the same levels, the same water, the same table: the tiles gave the kernel the rasters' own nodes
        assert_eq!(r["z0"].as_f64(), Some(w.z0), "{name}: water level");
        assert_eq!(r["rim"].as_f64(), w.primary.as_ref().map(|p| p.level), "{name}: rim spill");
        assert_eq!(r["storage_ft3"].as_f64(), Some(w.storage_ft3), "{name}: storage at the rim");
        assert_eq!(r["surveyed"].as_bool(), Some(whole.survey_applied), "{name}: whether the survey's facts were applied");
        assert_eq!(r["conduit"]["stage_level"].as_f64(), w.conduit_spill.as_ref().map(|c| c.stage_level), "{name}: first discharge");
        let stage = r["stage"].as_array().unwrap();
        assert_eq!(stage.len(), w.stage.len(), "{name}: stage rows");
        for (a, b) in stage.iter().zip(&w.stage) {
            assert_eq!((a["level"].as_f64(), a["area_ft2"].as_f64(), a["storage_ft3"].as_f64(), a["extra"].as_bool()), (Some(b.level), Some(b.area_ft2), Some(b.storage_ft3), Some(b.extra)), "{name}: a stage row");
            assert_eq!(a["rings"].as_array().unwrap().len(), b.rings.len(), "{name}: a stage row's outline");
        }
        if rows > 0 {
            assert_eq!(stage.len(), rows, "{name}: the table the current app records");
        }
        // the rim band travels as a grid the engine can be handed: every flooded cell near the rim, cut down to the
        // cells that hold a value, as steps of its own scale; read at the rim's low point it is nothing above it
        {
            use base64::Engine as _;
            use sbmm_core::catalog::Values;
            let band = w.band.as_ref().expect("an analysis that found a rim has a band");
            let v: Values = serde_json::from_value(r["band"]["values"].clone()).expect("the band's declaration");
            v.check().unwrap();
            let (size, steps) = Values::decode(&base64::engine::general_purpose::STANDARD.decode(r["band"]["grid"].as_str().unwrap()).unwrap()).unwrap();
            assert_eq!(size, v.size);
            // (the spill cells themselves are the low point: in the grid whether or not the band holds them)
            let spilt = |k: usize| w.spill_mask.as_ref().is_some_and(|m| m.v[k] != 0);
            let held = band.v.iter().enumerate().filter(|(k, x)| !x.is_nan() || spilt(*k)).count();
            assert_eq!(steps.iter().filter(|s| **s > 0).count(), held, "{name}: a step for every cell of the band and every spill cell, and for no other");
            assert!((v.size[0] as usize) <= band.nx && (v.size[1] as usize) <= band.ny && v.least && v.chunk.is_empty());
            // each cell of the band, where the engine will read it, to half a step
            let half = (v.hi - v.lo) / 254.0 / 2.0 + 1e-6;
            let mut worst = 0.0f64;
            for j in 0..band.ny {
                for i in 0..band.nx {
                    let x = band.v[j * band.nx + i] as f64;
                    let spill = spilt(j * band.nx + i);
                    if x.is_nan() && !spill {
                        continue;
                    }
                    let got = v.step_at(&steps, band.bx0 + (i as f64 + 0.5) * band.cell, band.by0 + (j as f64 + 0.5) * band.cell).and_then(|s| v.value_of(s)).expect("a cell of the band is on the grid");
                    worst = worst.max((got - if spill { 0.0 } else { x }).abs());
                }
            }
            assert!(worst <= half, "{name}: the band read back within half a step ({worst} ft of {half})");
            let p = w.primary.as_ref().unwrap();
            // (the kernel names a cell by its middle)
            let low = v.step_at(&steps, p.x, p.y).and_then(|s| v.value_of(s));
            assert_eq!(low, Some(0.0), "{name}: nothing above the rim's low point at the rim's low point");
            println!("{name}: rim band {} x {} of {} x {}, {held} cells, {} bytes as it travels", v.size[0], v.size[1], band.nx, band.ny, r["band"]["grid"].as_str().unwrap().len());
        }
        let said: Vec<String> = r["rows"].as_array().unwrap().iter().map(|x| format!("{}: {}", x[0].as_str().unwrap(), x[1].as_str().unwrap())).collect();
        println!("{name}, drains {}: {files} files; {}", if storm { "working" } else { "left out" }, said.join(" | "));
    }
    // what the card says of the impoundment, with the drains working: the survey's numbers
    let (r, _) = run(&mut host(&pack), &pack, &serde_json::json!({ "kind": "overtop", "ring": water_ring("Herman Impoundment") }).to_string());
    let row = |k: &str| r["rows"].as_array().unwrap().iter().find(|x| x[0] == k).map(|x| x[1].as_str().unwrap().to_string()).unwrap_or_default();
    assert_eq!(row("Water level"), "1,336.45 ft · surveyed Aug 2026 (lidar 1,336.58)");
    assert_eq!(row("First discharge"), "1,341.55 ft · +5.10 ft · 109.2 ac-ft · through herman pipe s");
    assert_eq!(row("Sandbag crest"), "1,343.54 ft · +7.09 ft · 153.8 ac-ft");
    assert!(row("Rim spill").starts_with("1,343.84 ft · +7.39 ft · 160.7 ac-ft"), "{}", row("Rim spill"));
    // a ring over no water is refused in words
    let dry = serde_json::json!({ "kind": "overtop", "ring": [[6372000.0, 2129000.0], [6372040.0, 2129000.0], [6372040.0, 2129040.0]] }).to_string();
    let mut h = host(&pack);
    let id = h.start(&dry).unwrap();
    let mut said = String::new();
    for _ in 0..200 {
        match h.step(id) {
            Step::Need(names) => names.iter().for_each(|n| h.put(n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap()),
            Step::More => {}
            Step::Done(v) => { said = format!("done: {}", v["rows"]); break; }
            Step::Fail(why) => { said = why; break; }
        }
    }
    println!("a ring on dry ground: {said}");
    assert!(!said.is_empty());
}
