//! The host against the REAL pack on disk (`v2/pack`, from `sbmm-pack`): a
//! job is stepped, the files it asks for are read from the pack's folder and
//! handed over, and the answer is held against the survey's own rasters read
//! straight from the repository. With no pack built the tests say so and pass:
//! CI runs them after it has built one.

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use sbmm_compute::{Host, Step};
use sbmm_kernels::job::BaseMode;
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
fn an_area_on_the_excavation_says_the_cut_to_its_bottom() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    // Lot 13's limit of excavation as an area someone drew
    let gis = support::read_json("data/design_gis.json");
    let lot = gis["features"].as_array().unwrap().iter().find(|f| f["properties"]["layer"] == "exc" && f["properties"]["area"] == "Lot 13").expect("Lot 13's limit");
    let ring = support::pts2(&lot["geometry"]["coordinates"][0]);
    let (r, files) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": ring }).to_string());
    let d = &r["design"][0];
    // the kernel's own answer over the whole rasters and the source's surface, to the last figure
    let s = support::surface("res_excbottom");
    let b = ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let (x0, y0, nx, ny, z) = s.window(b);
    let whole = sbmm_kernels::isopach(&sbmm_kernels::IsopachJob { poly: Some(&ring), ..sbmm_kernels::IsopachJob::new(sbmm_kernels::DesignRaster { x0, y0, cell: s.cell, nx, ny, z: &z }, support::stack(), s.zstep, 0.02) });
    assert_eq!((d["cut_yd3"].as_f64(), d["fill_yd3"].as_f64(), d["changed_ft2"].as_f64(), d["compared_ft2"].as_f64()), (Some(whole.cut_ft3 / 27.0), Some(whole.fill_ft3 / 27.0), Some(whole.n_changed as f64), Some(whole.n as f64)), "from the pack and from the rasters");
    // which is the pack's own row for that limit: 846.4 cu yd over 22,848 sq ft
    assert!((whole.cut_ft3 / 27.0 - 846.4).abs() < 0.05 && whole.n_changed == 22_848, "{} cu yd over {}", whole.cut_ft3 / 27.0, whole.n_changed);
    assert_eq!(d["id"], "res_excbottom");
    let rows: Vec<(String, String)> = r["rows"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string())).collect();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[3], ("Cut to the residential excavation bottom".to_string(), "850 cu yd over 22,848 sq ft".to_string()));
    assert!(r["note"].as_str().unwrap().contains("not an EA TIN"), "{}", r["note"]);
    println!("Lot 13's limit as a drawn area: {} | {} ({files} files)", rows[3].0, rows[3].1);
    // half of it is half of it, more or less: the kernel is asked inside the ring that is drawn
    let mid = (b[0] + b[2]) / 2.0;
    let west: Vec<[f64; 2]> = vec![[b[0], b[1]], [mid, b[1]], [mid, b[3]], [b[0], b[3]]];
    let (w, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": west }).to_string());
    let (cw, aw) = (w["design"][0]["cut_yd3"].as_f64().unwrap(), w["design"][0]["changed_ft2"].as_f64().unwrap());
    assert!(cw > 100.0 && cw < whole.cut_ft3 / 27.0 - 100.0 && (cw * 27.0 / aw - 1.0).abs() < 0.02, "{cw} cu yd over {aw} sq ft: a foot deep");
    // an area away from every surface is answered as it always was
    let piles = support::read_json("data/piles.json");
    let pile = piles.as_array().unwrap().iter().find(|p| p["name"] == "Pile 1 (Fig 2)").expect("Pile 1 (Fig 2)");
    let (p, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": support::pts2(&pile["ring"]) }).to_string());
    assert_eq!((p["design"].as_array().map(Vec::len), p["rows"].as_array().map(Vec::len)), (Some(0), Some(3)));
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
    let built = sbmm_kernels::job::build_volume_job_whole(support::stack(), &ring, sbmm_kernels::job::BaseMode::Tin, 1.0).unwrap();
    let whole = sbmm_kernels::volume::volume(&built.job);
    assert_eq!((fill, r["cut_yd3"].as_f64().unwrap()), (whole.fill / 27.0, whole.cut / 27.0), "from the pack's tiles and from the rasters");
    assert_eq!((r["grid"].as_str(), r["step"].as_f64(), r["rows"][0][1].as_str()), (Some("dem_abp"), Some(0.5), Some("280 cu yd")));
    println!("Pile 1 (Fig 2): {fill:.3} fill, {net:.3} net, from {files} files");
    assert!(h.start(r#"{"kind":"volume","ring":[[0,0],[1,1]]}"#).is_err());
    let off = h.start(r#"{"kind":"volume","ring":[[6360000,2120000],[6360100,2120000],[6360100,2120100]]}"#).unwrap();
    assert_eq!(h.step(off), Step::Fail("outside the surveyed ground".into()));
}

/// Pile 1 as traced from Fig 2, and Lot 13's limit of excavation: the two areas the volume's bases are held to.
fn volume_areas() -> [(&'static str, Vec<[f64; 2]>); 2] {
    let piles = support::read_json("data/piles.json");
    let pile = piles.as_array().unwrap().iter().find(|p| p["name"] == "Pile 1 (Fig 2)").expect("Pile 1 (Fig 2)");
    let gis = support::read_json("data/design_gis.json");
    let lot = gis["features"].as_array().unwrap().iter().find(|f| f["properties"]["layer"] == "exc" && f["properties"]["area"] == "Lot 13").expect("Lot 13's limit");
    [("Pile 1 (Fig 2)", support::pts2(&pile["ring"])), ("Lot 13 limit of excavation", support::pts2(&lot["geometry"]["coordinates"][0]))]
}

/// A volume job against one base: `"tin"`, `"plane"`, `"lowest"`, or a fixed elevation.
fn volume_job(ring: &[[f64; 2]], base: &str, z: Option<f64>, more: serde_json::Value) -> String {
    let mut j = serde_json::json!({ "kind": "volume", "ring": ring, "base": base });
    if let Some(z) = z {
        j["z"] = z.into();
    }
    if let serde_json::Value::Object(m) = more {
        j.as_object_mut().unwrap().extend(m);
    }
    j.to_string()
}

/// The three volume rows' numbers, as printed ("280" of "280 cu yd").
fn printed(r: &serde_json::Value) -> Vec<String> {
    (0..3).map(|k| r["rows"][k][1].as_str().unwrap().trim_end_matches(" cu yd").to_string()).collect()
}

/// The numbers the current app gives for each base, recorded from
/// `the_volume_by_each_base_is_the_current_app_s` (tests/support/volume_ref.mjs
/// over js/tools.js and js/compute.js) on this commit: Pile 1 and Lot 13, cut
/// and fill in cu yd, held to the tenth V1 keeps on the feature (`fill_yd3`,
/// `cut_yd3`), and the numbers the card prints.
#[test]
fn the_volume_by_each_base_holds_the_recorded_numbers() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let [(_, pile), (_, lot)] = volume_areas();
    // (base, fixed elevation, fill, cut, printed, the base as the card names it)
    let want: [(&[[f64; 2]], &str, Option<f64>, f64, f64, [&str; 3], &str); 10] = [
        (&pile, "tin", None, 278.470, 326.879, ["280", "330", "-48"], "perimeter TIN (memo method)"),
        (&pile, "plane", None, 326.622, 304.225, ["330", "300", "22"], "best-fit plane"),
        (&pile, "lowest", None, 1139.896, 61.863, ["1,100", "62", "1,100"], "lowest rim (1,386.6 ft)"),
        (&pile, "fixed", Some(1390.0), 473.031, 303.241, ["470", "300", "170"], "fixed 1,390.0 ft"),
        (&pile, "fixed", Some(1444.0), 0.0, 14436.210, ["0", "14,000", "-14,000"], "fixed 1,444.0 ft"),
        (&lot, "tin", None, 100.886, 104.867, ["100", "100", "-4"], "perimeter TIN (memo method)"),
        (&lot, "plane", None, 138.915, 238.627, ["140", "240", "-100"], "best-fit plane"),
        (&lot, "lowest", None, 4060.855, 0.0, ["4,100", "0", "4,100"], "lowest rim (1,343.6 ft)"),
        (&lot, "fixed", Some(1350.0), 391.434, 1766.158, ["390", "1,800", "-1,400"], "fixed 1,350.0 ft"),
        (&lot, "fixed", Some(1406.0), 0.0, 48765.242, ["0", "49,000", "-49,000"], "fixed 1,406.0 ft"),
    ];
    for (ring, base, z, fill, cut, print, label) in want {
        let (r, _) = run(&mut h, &pack, &volume_job(ring, base, z, serde_json::json!({})));
        let (f, c) = (r["fill_yd3"].as_f64().unwrap(), r["cut_yd3"].as_f64().unwrap());
        // the kernel, over the job the current app builds, is the current app's to the last figure it was recorded at
        let mode = match base { "tin" => BaseMode::Tin, "plane" => BaseMode::Plane, "lowest" => BaseMode::Lowest, _ => BaseMode::Fixed(z.unwrap()) };
        let v1 = sbmm_kernels::volume(&sbmm_kernels::job::build_volume_job(support::stack(), ring, mode, 1.0).unwrap().job);
        assert!((v1.fill / 27.0 - fill).abs() < 0.0015 && (v1.cut / 27.0 - cut).abs() < 0.0015, "{base} {z:?}: {} fill, {} cut against {fill}, {cut}", v1.fill / 27.0, v1.cut / 27.0);
        // what the card says counts the whole of the area, and finer: within half a per cent of that on areas this size
        let near = |a: f64, b: f64| (a - b).abs() <= 0.005 * b.abs().max(fill.max(cut) * 0.5);
        println!("{base} {z:?}: {f:.3} fill, {c:.3} cut at {} ft ({fill}, {cut} in the current app)", r["step"]);
        assert!(near(f, fill) && near(c, cut), "{base} {z:?}: {f} fill, {c} cut against {fill}, {cut}");
        assert_eq!(printed(&r), print, "{base} {z:?}");
        assert_eq!((r["base"]["mode"].as_str(), r["base"]["label"].as_str()), (Some(base), Some(label)));
        // the memo method keeps the card it had: three rows, its own words; another base is named on its card
        let n = r["rows"].as_array().unwrap().iter().filter(|p| !p[0].as_str().unwrap().starts_with("Cut to") && !p[0].as_str().unwrap().starts_with("Fill to")).count();
        assert_eq!(n, if base == "tin" { 3 } else { 4 }, "{}", r["rows"]);
        if base != "tin" {
            assert_eq!(r["rows"][3][1].as_str(), Some(label));
        }
    }
    // the default is the memo method, as it always was
    let (d, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": pile }).to_string());
    let (t, _) = run(&mut h, &pack, &volume_job(&pile, "tin", None, serde_json::json!({})));
    assert_eq!((d["rows"].clone(), d["fill_yd3"].clone(), d["note"].clone()), (t["rows"].clone(), t["fill_yd3"].clone(), t["note"].clone()));
    assert!(d["range"].is_null() && d["map"].is_null());
    // the range: what moves the answer — the edge in and out, and the lidar's tenth of a foot over it
    let (r, _) = run(&mut h, &pack, &volume_job(&pile, "tin", None, serde_json::json!({ "range": true })));
    let g = &r["range"];
    println!("Pile 1's range: {} | {}", g["row"][1], g["rows"]);
    let (lo, best, hi, lidar) = (g["low_yd3"].as_f64().unwrap(), g["best_yd3"].as_f64().unwrap(), g["high_yd3"].as_f64().unwrap(), g["lidar_yd3"].as_f64().unwrap());
    assert_eq!((g["row"][0].as_str(), g["rows"][0][0].as_str(), best), (Some("Range, above"), Some("Range, below"), r["fill_yd3"].as_f64().unwrap()));
    assert!((lidar - r["area_ft2"].as_f64().unwrap() * 0.1 / 27.0).abs() < 1e-9);
    let edge: Vec<(f64, f64)> = g["edge"].as_array().unwrap().iter().map(|e| (e["ft"].as_f64().unwrap(), e["fill_yd3"].as_f64().unwrap())).collect();
    assert_eq!(edge.iter().map(|e| e.0).collect::<Vec<_>>(), [-3.0, -1.0, 1.0, 3.0]);
    let (a, b) = edge.iter().fold((best, best), |(a, b), e| (a.min(e.1), b.max(e.1)));
    assert!((lo - (a - lidar)).abs() < 1e-9 && (hi - (b + lidar)).abs() < 1e-9 && lo < best && best < hi);
    // and beside it the five bases js/tools.js runs, fill only, the memo's TIN best
    let g = &r["range"]["bases"];
    let fills: Vec<f64> = g["methods"].as_array().unwrap().iter().map(|m| m["fill_yd3"].as_f64().unwrap()).collect();
    for (a, b) in fills.iter().zip([278.470, 278.470, 278.365, 326.622, 1139.896]) {
        assert!((a - b).abs() < 0.005 * b, "{fills:?}");
    }
    assert_eq!((g["said"].as_str(), g["row"][1].as_str()), (Some("5 base surfaces"), Some("280 – 1,100 cu yd · best 280")));
    assert!(g["low_yd3"].as_f64().unwrap() <= r["fill_yd3"].as_f64().unwrap() && g["high_yd3"].as_f64().unwrap() >= r["fill_yd3"].as_f64().unwrap());
    // the cut/fill map: a cell a step of the integration, the ground less the base, on a scale both ways to the larger end
    let (r, _) = run(&mut h, &pack, &volume_job(&pile, "tin", None, serde_json::json!({ "map": true })));
    let m = &r["map"];
    let v: sbmm_core::catalog::Values = serde_json::from_value(m["values"].clone()).unwrap();
    // Pile 1's deepest is 8.07 ft below its TIN at half-foot cells (8.02 at the current app's one-foot ones): the scale runs that far both ways
    assert_eq!((v.size, v.lo, v.unit.as_str()), ([216, 163], -v.hi, "ft above the base"));
    assert!((v.hi - 8.069).abs() < 0.001 && v.check().is_ok(), "{v:?}");
    use base64::Engine as _;
    let cells = base64::engine::general_purpose::STANDARD.decode(m["cells"].as_str().unwrap()).unwrap();
    let hs: Vec<f32> = cells.chunks(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert_eq!(hs.iter().filter(|h| !h.is_nan()).count() as f64 * 0.25, r["area_ft2"].as_f64().unwrap());
    // and the refusals, in words
    let id = h.start(&volume_job(&pile, "fixed", None, serde_json::json!({}))).unwrap();
    assert_eq!(h.step(id), Step::Fail("a fixed base needs its elevation".into()));
    assert!(h.start(&volume_job(&pile, "design", None, serde_json::json!({}))).is_err());
}

/// The volume against each base, the range and the cut/fill map are the current
/// app's: js/tools.js's own job building and js/compute.js's kernel, run by
/// tests/support/volume_ref.mjs.
///
///   node v2/crates/sbmm-compute/tests/support/volume_ref.mjs /tmp/volume_ref.json
///   SBMM_JS_REF_VOLUME=/tmp/volume_ref.json cargo test --release -p sbmm-compute --test pack -- --ignored volume --nocapture
#[test]
#[ignore = "needs SBMM_JS_REF_VOLUME: the output of tests/support/volume_ref.mjs"]
fn the_volume_by_each_base_is_the_current_app_s() {
    let Some(pack) = pack() else { return };
    let p = std::env::var("SBMM_JS_REF_VOLUME").expect("set SBMM_JS_REF_VOLUME");
    let refs: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut h = host(&pack);
    let mut worst: f64 = 0.0;
    for a in refs["areas"].as_array().unwrap() {
        let name = a["name"].as_str().unwrap();
        let ring = support::pts2(&a["ring"]);
        for (key, b) in a["bases"].as_object().unwrap() {
            let base = b["opts"]["baseMode"].as_str().unwrap();
            let z = b["opts"]["fixedZ"].as_f64();
            let (r, _) = run(&mut h, &pack, &volume_job(&ring, base, z, serde_json::json!({ "map": true })));
            // the port, over the current app's own job (its cells across the box rounded down, none finer than the grid); the card counts the area whole, and is held to that above
            let mode = match base { "tin" => BaseMode::Tin, "plane" => BaseMode::Plane, "lowest" => BaseMode::Lowest, _ => BaseMode::Fixed(z.unwrap()) };
            let v1 = sbmm_kernels::volume(&sbmm_kernels::job::build_volume_job(support::stack(), &ring, mode, 1.0).unwrap().job);
            let (df, dc) = ((v1.fill / 27.0 - b["fill_yd3"].as_f64().unwrap()).abs(), (v1.cut / 27.0 - b["cut_yd3"].as_f64().unwrap()).abs());
            worst = worst.max(df).max(dc);
            assert!(df < 0.05 && dc < 0.05, "{name} {key}: {} fill, {} cut against the app's {}, {}", v1.fill / 27.0, v1.cut / 27.0, b["fill_yd3"], b["cut_yd3"]);
            let theirs: Vec<String> = b["printed"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
            assert_eq!(printed(&r), theirs, "{name} {key}: as printed");
            assert_eq!(r["base"]["label"].as_str(), b["label"].as_str(), "{name} {key}: the base named");
            // the map: the same cells, the same heights above the base
            let hs = &v1.h_grid;
            let (n, sum) = hs.iter().filter(|h| !h.is_nan()).fold((0u64, 0f64), |(n, s), h| (n + 1, s + *h as f64));
            assert_eq!(n, b["cells"].as_u64().unwrap(), "{name} {key}: cells on the map");
            assert!((sum - b["h_sum"].as_f64().unwrap()).abs() < 1e-6 * b["h_sum"].as_f64().unwrap().abs().max(1.0), "{name} {key}: {sum} against {}", b["h_sum"]);
            println!("{name} · {key}: {} fill, {} cut · printed {:?} · {} · {n} cells", r["fill_yd3"], r["cut_yd3"], printed(&r), r["base"]["label"]);
        }
        let (r, _) = run(&mut h, &pack, &volume_job(&ring, "tin", None, serde_json::json!({ "range": true })));
        let (ours, theirs) = (r["range"]["bases"]["methods"].as_array().unwrap(), a["range"]["methods"].as_array().unwrap());
        assert_eq!(ours.len(), theirs.len(), "{name}: the range's methods");
        for (o, t) in ours.iter().zip(theirs) {
            assert_eq!(o["label"], t["label"]);
            let d = (o["fill_yd3"].as_f64().unwrap() - t["fill_yd3"].as_f64().unwrap()).abs();
            assert!(d < 0.005 * t["fill_yd3"].as_f64().unwrap(), "{name} {}: {} against {}", t["label"], o["fill_yd3"], t["fill_yd3"]);
        }
        let pr = a["range"]["printed"].as_array().unwrap();
        assert_eq!(r["range"]["bases"]["row"][1].as_str().unwrap(), format!("{} – {} cu yd · best {}", pr[0].as_str().unwrap(), pr[2].as_str().unwrap(), pr[1].as_str().unwrap()), "{name}: the range as printed");
        println!("{name} · range: {} · bases: {}", r["range"]["row"][1], r["range"]["bases"]["row"][1]);
    }
    println!("worst difference from the current app: {worst:e} cu yd");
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
    assert_eq!(row("First discharge"), "1,341.55 ft · +5.10 ft · 109.2 ac-ft · through the two 24-in pipes");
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

/// The TEM slice through the real pack: the soundings come from their chunk,
/// are gridded once, and every slice after that is read off the kept grid.
#[test]
fn a_tem_slice_is_read_off_a_model_gridded_once() {
    use base64::Engine;
    use sbmm_compute::tem::{self, At, How, Soundings};
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let cells = |r: &serde_json::Value| -> Vec<f32> {
        let b = base64::engine::general_purpose::STANDARD.decode(r["cells"].as_str().unwrap()).unwrap();
        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    };
    let (r, files) = run(&mut h, &pack, r#"{"kind":"tem","at":{"depth":30}}"#);
    assert_eq!((files, h.gridded()), (1, 1), "the soundings' chunk, and one gridding");
    let v: sbmm_core::catalog::Values = serde_json::from_value(r["values"].clone()).unwrap();
    v.check().unwrap();
    let c = cells(&r);
    assert_eq!(c.len(), (v.size[0] * v.size[1]) as usize);
    // the model the current app grids (test/kernels.mjs §16: kriging at 20 ft reaches 3,305 nodes)
    assert_eq!((r["model"]["nodes"].as_u64(), r["model"]["method"].as_str(), r["model"]["cell"].as_f64(), r["soundings"].as_u64()), (Some(3305), Some("krig"), Some(20.0), Some(1032)));
    assert_eq!(r["have"].as_u64(), Some(3305), "a slice by depth holds every node the model reaches");
    assert_eq!(c.iter().filter(|x| !x.is_nan()).count(), 3305);
    // against the kernel run here on the repository's own soundings, by the current app's own rule
    let s = Soundings::from_json(&std::fs::read_to_string(support::repo().join("data/tem2026.json")).unwrap()).unwrap();
    let m = sbmm_kernels::tem(&How::default().job(&s)).unwrap();
    let n = m.nx * m.ny;
    assert_eq!(v.size, [m.nx as u32, m.ny as u32]);
    assert_eq!(v.rect, [m.x0 - 10.0, m.y0 - 10.0, m.x0 + (m.nx - 1) as f64 * 20.0 + 10.0, m.y0 + (m.ny - 1) as f64 * 20.0 + 10.0]);
    // 30 ft is between two layers' middles: the value is the blend of the two, in the logarithm
    let (l0, l1, f) = s.blend_of(30.0, true);
    assert!(l1 == l0 + 1 && f > 0.0 && f < 1.0, "30 ft lies between the middles of layers {l0} and {l1}");
    assert_eq!((r["layers"]["from"].as_u64(), r["layers"]["to"].as_u64()), (Some(l0 as u64), Some(l1 as u64)));
    let mut worst = 0.0f64;
    for row in 0..m.ny {
        for i in 0..m.nx {
            let (id, got) = (row * m.nx + i, c[(m.ny - 1 - row) * m.nx + i]);
            if m.mask[id] == 0 {
                assert!(got.is_nan());
                continue;
            }
            let want = m.log[l0 * n + id] as f64 * (1.0 - f) + m.log[l1 * n + id] as f64 * f;
            worst = worst.max(((got as f64).log10() - want).abs());
        }
    }
    assert!(worst < 2e-6, "the slice is the model's own values ({worst} in the logarithm)");
    // and where a sounding stands, the slice says about what the sounding measured
    let mut off: Vec<f64> = (0..s.n)
        .filter_map(|k| {
            let own = s.r[k * s.nl + l0].log10() * (1.0 - f) + s.r[k * s.nl + l1].log10() * f;
            Some((v.read(&c, s.x[k], s.y[k])?.log10() - own).abs())
        })
        .collect();
    off.sort_by(|a, b| a.total_cmp(b));
    assert_eq!(off.len(), s.n, "every sounding is on the slice");
    assert!(off[off.len() / 2] < 0.05, "median |slice − sounding| {} in the logarithm", off[off.len() / 2]);
    // the colours' two ends: the 2nd and 98th percentile of every measured value, as the current app rounds them
    let range = s.range();
    assert_eq!([v.lo, v.hi], range);
    assert!(v.log && v.unit == "Ω·m" && v.stops.len() == tem::HYDRO.len());
    println!("TEM slice at 30 ft: {} x {} nodes, {} hold a value, median {:.2} Ω·m, colours {} to {} Ω·m; median |slice − sounding| {:.4} log10; {}", v.size[0], v.size[1], r["have"], r["median"].as_f64().unwrap(), v.lo, v.hi, off[off.len() / 2], r["rows"][2][1].as_str().unwrap());

    // down one point: the model there is what the slice says there, beside what the sounding it stands on measured
    let (p, files) = run(&mut h, &pack, &serde_json::json!({ "kind": "temprobe", "x": s.x[500], "y": s.y[500], "at": { "depth": 30 } }).to_string());
    assert_eq!((files, h.gridded()), (1, 1), "the reference beside the model; no gridding");
    let (here, on_slice) = (p["value"].as_f64().unwrap(), v.read(&c, s.x[500], s.y[500]).unwrap());
    assert!((here / on_slice - 1.0).abs() < 0.03, "the probe reads {here}, the slice {on_slice}");
    assert_eq!((p["near"]["id"].as_str(), p["near"]["feature"].as_u64(), p["layer"].as_u64()), (Some("ID501"), Some(500), Some(6)));
    assert!(p["near"]["dist_ft"].as_f64().unwrap() < 1e-6 && (p["near"]["value"].as_f64().unwrap() - 10f64.powf(s.r[500 * s.nl + l0].log10() * (1.0 - f) + s.r[500 * s.nl + l1].log10() * f)).abs() < 1e-9);
    assert_eq!(p["profile"]["sounding"].as_array().unwrap().len(), s.nl);
    println!("TEM probe on ID501: {} | {}", p["rows"][0][1].as_str().unwrap(), p["rows"][2][1].as_str().unwrap());

    // another depth, and a level slice: no file, no gridding
    let (deep, files) = run(&mut h, &pack, r#"{"kind":"tem","at":{"depth":200},"blend":false}"#);
    assert_eq!((files, h.gridded()), (0, 1));
    let l = s.layer_at(200.0);
    let dc = cells(&deep);
    let id = (0..n).find(|i| m.mask[*i] == 1).unwrap();
    let got = dc[(m.ny - 1 - id / m.nx) * m.nx + id % m.nx] as f64;
    assert!((got.log10() - m.log[l * n + id] as f64).abs() < 2e-6, "without the blend a depth is its own layer's value");
    let [e0, e1] = s.elev_range();
    let level = ((e0 + e1) / 2.0).round();
    let (lev, files) = run(&mut h, &pack, &serde_json::json!({ "kind": "tem", "at": { "elev": level } }).to_string());
    assert_eq!((files, h.gridded()), (0, 1));
    let lc = cells(&lev);
    let want = tem::cells(&m, &tem::slice(&s, &m, At::Elev(level), true));
    assert!(lc.iter().zip(&want).all(|(a, b)| (a.is_nan() && b.is_nan()) || a == b), "a level slice is the model at (ground − elevation), node for node");
    for (id, w) in m.surf.iter().enumerate() {
        let d = *w as f64 - level;
        let held = !lc[(m.ny - 1 - id / m.nx) * m.nx + id % m.nx].is_nan();
        assert_eq!(held, m.mask[id] == 1 && d >= 0.0 && d <= s.deepest(), "node {id}: {d} ft under the ground");
    }
    println!("TEM level slice at {level} ft: {} of {} nodes; the elevations a slice can sit at: {e0} to {e1} ft", lev["have"], m.nodes);
    // another way of gridding is another model
    let (idw, _) = run(&mut h, &pack, r#"{"kind":"tem","method":"idw","at":{"depth":30}}"#);
    assert_eq!((h.gridded(), idw["model"]["method"].as_str()), (2, Some("idw")));
    // and a job that says nowhere to slice is refused
    assert!(h.start(r#"{"kind":"tem"}"#).is_err() && h.start(r#"{"kind":"tem","at":{"depth":-3}}"#).is_err());
}

/// The maps derived from the same grid, with the numbers the current app
/// records for them (its handover file, v54: kriging at 20 ft).
#[test]
fn a_tem_map_is_derived_from_the_same_grid_with_the_recorded_numbers() {
    use base64::Engine;
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let cells = |r: &serde_json::Value| -> Vec<f32> {
        let b = base64::engine::general_purpose::STANDARD.decode(r["cells"].as_str().unwrap()).unwrap();
        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    };
    let row = |r: &serde_json::Value, k: &str| r["rows"].as_array().unwrap().iter().find(|x| x[0] == k).map(|x| x[1].as_str().unwrap().to_string()).unwrap_or_default();
    // the top 30 ft as one value a node: 14.93 ohm-m at the median, 0.643 S, anisotropy 1.037
    let (i, files) = run(&mut h, &pack, r#"{"kind":"temmap"}"#);
    assert_eq!((files, h.gridded()), (1, 1));
    assert!(row(&i, "Geometric mean, median").starts_with("14.9 Ω·m"), "{}", row(&i, "Geometric mean, median"));
    assert!(row(&i, "Conductance, median").starts_with("0.64 S"), "{}", row(&i, "Conductance, median"));
    assert!(row(&i, "Anisotropy, median · 98 %").starts_with("1.04 "), "{}", row(&i, "Anisotropy, median · 98 %"));
    assert_eq!(row(&i, "Interval"), "0–30 ft below ground");
    assert_eq!(i["rows"][0][0], "Geometric mean, median", "the quantity on the map leads");
    let v: sbmm_core::catalog::Values = serde_json::from_value(i["values"].clone()).unwrap();
    v.check().unwrap();
    // a resistivity is on the slice's own colours
    let (slice, _) = run(&mut h, &pack, r#"{"kind":"tem","at":{"depth":30}}"#);
    assert_eq!(i["values"], slice["values"]);
    assert_eq!(h.gridded(), 1, "the slice and the map read one grid");
    let c = cells(&i);
    assert_eq!((c.len(), c.iter().filter(|x| !x.is_nan()).count() as u64), ((v.size[0] * v.size[1]) as usize, i["have"].as_u64().unwrap()));
    // along the layers ≤ the geometric mean ≤ across them, at every node
    let (along, _) = run(&mut h, &pack, r#"{"kind":"temmap","show":"rhoL"}"#);
    let (across, _) = run(&mut h, &pack, r#"{"kind":"temmap","show":"rhoT"}"#);
    let (l, t) = (cells(&along), cells(&across));
    assert!(c.iter().zip(&l).zip(&t).all(|((g, l), t)| g.is_nan() || (*l <= g * 1.00001 && *g <= t * 1.00001)), "along ≤ geometric ≤ across");
    assert_eq!(along["rows"][0][0], "Along the layers, median");
    // conductance: siemens, on a scale of its own, the conductive end the slice's conductive end
    let (cond, _) = run(&mut h, &pack, r#"{"kind":"temmap","show":"cond"}"#);
    let cv: sbmm_core::catalog::Values = serde_json::from_value(cond["values"].clone()).unwrap();
    assert!(cv.log && cv.unit == "S" && cv.stops[0].color == slice["values"]["stops"][10]["color"].as_str().unwrap());
    // the top of what is below 10 ohm-m: found at 3,186 of 3,305 nodes, 23.7 ft down and 26.8 ft thick at the median, 947 from the surface
    let (top, _) = run(&mut h, &pack, r#"{"kind":"temmap","what":"top"}"#);
    assert!(row(&top, "Found").starts_with("3,186 of 3,305 nodes"), "{}", row(&top, "Found"));
    assert!(row(&top, "Depth, median").starts_with("23.7 ft"), "{}", row(&top, "Depth, median"));
    assert!(row(&top, "Thickness, median").starts_with("26.8 ft"), "{}", row(&top, "Thickness, median"));
    assert!(row(&top, "At the surface").starts_with("947 nodes"), "{}", row(&top, "At the surface"));
    assert_eq!(top["have"].as_u64(), Some(3186));
    let tv: sbmm_core::catalog::Values = serde_json::from_value(top["values"].clone()).unwrap();
    assert!(!tv.log && tv.lo == 0.0 && tv.unit == "ft below ground");
    println!("TEM interval: {}", i["said"].as_str().unwrap());
    println!("TEM top: {} · scale 0 to {} ft", top["said"].as_str().unwrap(), tv.hi);
    // refusals, in words
    assert!(h.start(r#"{"kind":"temmap","a":40,"b":10}"#).is_err() && h.start(r#"{"kind":"temmap","what":"top","thr":0}"#).is_err() && h.start(r#"{"kind":"temmap","what":"bottom"}"#).is_err());
    let id = h.start(r#"{"kind":"temmap","what":"top","thr":0.01}"#).unwrap();
    assert!(matches!(h.step(id), Step::Fail(why) if why.contains("nothing below")));
}

/// The two interpretations of the TEM, with the numbers the current app
/// records for them (its handover file, v38): the base of waste, where the
/// TEM does not earn its place, and the conductive zones between the
/// impoundment and the lake.
#[test]
fn the_tem_interpretations_answer_the_recorded_numbers() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let row = |r: &serde_json::Value, k: &str| r["rows"].as_array().unwrap().iter().find(|x| x[0] == k).map(|x| x[1].as_str().unwrap().to_string()).unwrap_or_default();
    // the base of waste: r = 0.45 over 13 holes; ±12.4 ft borings only, ±12.2 with the TEM, ±12.8 for the average
    let (w, files) = run(&mut h, &pack, r#"{"kind":"temwaste"}"#);
    assert_eq!((files, h.gridded()), (2, 1), "the reference, the soundings, one gridding");
    assert_eq!(row(&w, "Error, borings only"), "±12.4 ft · used");
    assert_eq!(row(&w, "Error, borings + TEM"), "±12.2 ft");
    assert_eq!(row(&w, "Error, average of holes"), "±12.8 ft");
    assert_eq!(row(&w, "TEM break vs contact"), "r = 0.45 · 13 holes");
    assert_eq!((w["finding"].as_str(), w["method"].as_str()), (Some("flat"), Some("borings")));
    assert_eq!(w["targets"].as_array().unwrap().len(), 5);
    let v: sbmm_core::catalog::Values = serde_json::from_value(w["values"].clone()).unwrap();
    v.check().unwrap();
    assert!(!v.log && v.unit == "ft of waste" && v.stops.len() == 7);
    // open water is out of it: fewer nodes than the model reaches
    assert!(w["have"].as_u64().unwrap() < 3305 && w["have"].as_u64().unwrap() > 2500, "{}", w["have"]);
    // the standard error is another picture of the same map; it is nothing at a hole
    let (se, _) = run(&mut h, &pack, r#"{"kind":"temwaste","show":"se"}"#);
    let sv: sbmm_core::catalog::Values = serde_json::from_value(se["values"].clone()).unwrap();
    assert!(sv.lo == 0.0 && sv.unit == "ft, standard error" && se["rows"] == w["rows"]);
    println!("TEM base of waste: {} | {} | {}", w["said"].as_str().unwrap(), row(&w, "Waste volume"), row(&w, "Thickness, mean · max"));

    // the conductive zones, 0–100 ft under the water: threshold 6.32 ohm-m, bottleneck 10.04, band median 10.5, route 951 ft, none joining
    let (z, files) = run(&mut h, &pack, r#"{"kind":"temseep"}"#);
    assert_eq!((files, h.gridded()), (0, 1));
    assert!(row(&z, "Conductive below").starts_with("6.32 Ω·m · the band's most conductive tenth"), "{}", row(&z, "Conductive below"));
    assert_eq!(row(&z, "Lowest connecting ρ"), "10.0 Ω·m");
    assert_eq!(row(&z, "Route length"), "951 ft");
    assert!(row(&z, "Band median ρ").starts_with("10.5 Ω·m"), "{}", row(&z, "Band median ρ"));
    assert_eq!(row(&z, "Zones joining both"), "none");
    assert!((z["route"]["bottleneck"].as_f64().unwrap() - 10.04).abs() < 0.005);
    assert!(row(&z, "Band").contains("1,236–1,336 ft elevation") && row(&z, "Band").contains("1,336.45 ft"), "{}", row(&z, "Band"));
    let pts = z["route"]["pts"].as_array().unwrap();
    assert!(pts.len() > 10);
    println!("TEM conductive zones: {} | {} points on the route", z["said"].as_str().unwrap(), pts.len());
    // a threshold set by hand above the bottleneck joins the two waters
    let (j, _) = run(&mut h, &pack, r#"{"kind":"temseep","thr":10.1}"#);
    assert_eq!((j["finding"].as_str(), row(&j, "Conductive below").as_str()), (Some("joined"), "10.1 Ω·m · set by hand"));
    assert!(h.start(r#"{"kind":"temseep","top":50,"bot":20}"#).is_err() && h.start(r#"{"kind":"temwaste","map":"guess"}"#).is_err());
}

/// The smart boundaries through the worker answer the current harness's numbers (`secSmart`): the
/// same kernels, the same settings, the pack's tiles for the whole rasters.
#[test]
fn shapes_read_off_the_ground_are_the_current_apps() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let area = |v: &serde_json::Value| {
        let p: Vec<[f64; 2]> = serde_json::from_value(v["pts"].clone()).unwrap();
        (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f64>().abs() / 2.0 / 43_560.0
    };
    let (pile, _) = run(&mut h, &pack, r#"{"kind":"boundary","how":"pile","x":6371744,"y":2128677}"#);
    assert!((area(&pile) - 0.2248).abs() < 0.2248 * 0.02, "pile {}", area(&pile));
    assert!((pile["pts"].as_array().unwrap().len() as f64 - 51.0).abs() <= 5.0 && pile["closed"] == true && pile["name"] == "Pile boundary");
    assert!(pile["said"].as_str().unwrap().contains("sq ft · stands"), "{}", pile["said"]);
    let (pond, _) = run(&mut h, &pack, r#"{"kind":"boundary","how":"contour","x":6372743,"y":2127834}"#);
    assert!((area(&pond) - 20.363).abs() < 0.4, "contour {}", area(&pond));
    assert!(pond["said"].as_str().unwrap().contains("1,336.8 ft contour") && pond["warn"].is_null(), "{}", pond["said"]);
    let (toe, _) = run(&mut h, &pack, r#"{"kind":"boundary","how":"toe","x":6371744,"y":2128677}"#);
    let p: Vec<[f64; 2]> = serde_json::from_value(toe["pts"].clone()).unwrap();
    let len: f64 = p.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    assert!((len - 154.1).abs() < 154.1 * 0.03 && toe["closed"] == false, "toe {len}");
    // a refusal is the kernel's own, as a sentence; and a job that names no way is refused at once
    let id = h.start(r#"{"kind":"boundary","how":"pile","x":6368000,"y":2126000}"#).unwrap();
    let mut said = None;
    for _ in 0..200 {
        match h.step(id) {
            Step::Need(names) => for n in names { h.put(&n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap(); },
            Step::Fail(why) => { said = Some(why); break; }
            Step::Done(v) => panic!("a pile in the lake: {v}"),
            Step::More => {}
        }
    }
    let said = said.expect("refused");
    assert!(said.chars().next().unwrap().is_uppercase(), "{said}");
    assert!(h.start(r#"{"kind":"boundary","how":"fence","x":1,"y":2}"#).is_err());

    // the swale of the water reference: what drains through its drop, to the cell
    let dref = support::read_json("test/fixtures/drop_ref.json")["swale"].clone();
    let d = [dref["drop"][0].as_f64().unwrap(), dref["drop"][1].as_f64().unwrap()];
    let (c, _) = run(&mut h, &pack, &format!(r#"{{"kind":"catchment","x":{},"y":{}}}"#, d[0] - 0.5, d[1] - 0.5));
    assert_eq!(c["area_ft2"].as_f64(), Some(3046.0), "the catchment of the swale's drop");
    assert!(c["warn"].is_null() && c["pts"].as_array().unwrap().len() > 20 && c["name"] == "Catchment");
}

/// A pad and its balance through the worker are the current harness's (`secDesign`): the 200-ft pad
/// on the bench north-west of the pit, at the mean of its rim and at the elevation that balances.
#[test]
fn a_pad_and_its_balance_are_the_current_apps() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (cx, cy, half) = (6371400.0, 2129100.0, 100.0);
    let ring = format!("[[{},{}],[{},{}],[{},{}],[{},{}]]", cx - half, cy - half, cx + half, cy - half, cx + half, cy + half, cx - half, cy + half);
    let (p, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"contours":1}}"#));
    let f = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
    assert!((f(&p, "z") - 1382.71).abs() <= 0.01, "pad at {}", p["z"]);
    assert!((f(&p, "cut_yd3") - 2055.8).abs() < 20.6 && (f(&p, "fill_yd3") - 2341.6).abs() < 23.5, "cut {} fill {}", p["cut_yd3"], p["fill_yd3"]);
    assert!(!p["daylight"].as_array().unwrap().is_empty() && !p["contours"].as_array().unwrap().is_empty() && p["balanced"] == false);
    assert_eq!(p["rows"][1][1], "2,100 cu yd");
    assert_eq!(p["rows"][3][1], "290 cu yd to bring in");
    // the slopes have met the ground inside the raster: these are the current app's numbers because here its guess was far enough
    assert_eq!((p["cut_short"].as_u64(), p["off_survey"].as_u64()), (Some(0), Some(0)));
    // more ground is disturbed than the pad covers; the current app counts the inside of its longest daylight line, which where the pad is half in cut and half in fill is half of it
    let ring_ac = |l: &serde_json::Value| { let q: Vec<[f64; 2]> = serde_json::from_value(l.clone()).unwrap(); sbmm_core::draft::signed_area(&q.iter().map(|a| [a[0] - cx, a[1] - cy]).collect::<Vec<_>>()).abs() };
    println!("pad: {} sq ft disturbed; {} daylight lines, the longest round {:.0} sq ft", p["disturbed_ft2"], p["daylight"].as_array().unwrap().len(), ring_ac(&p["daylight"][0]));
    assert!(f(&p, "disturbed_ft2") > 40_000.0);
    let (b, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"balance":true}}"#));
    assert!((f(&b, "z") - 1382.55).abs() <= 0.05 && b["balanced"] == true, "balanced at {}", b["z"]);
    assert!(f(&b, "net_yd3").abs() <= 0.01 * f(&b, "cut_yd3").max(f(&b, "fill_yd3")), "net {}", b["net_yd3"]);
    assert!(b["note"].as_str().unwrap().starts_with("cut and fill balanced in "));
    // a pad given its elevation is that pad; one that falls is a plane
    let (hi, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"z":1390}}"#));
    assert!(f(&hi, "fill_yd3") > f(&p, "fill_yd3") * 2.0 && f(&hi, "cut_yd3") < f(&p, "cut_yd3"));
    let (tilt, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"grade_pct":2,"grade_dir":90}}"#));
    assert_eq!((tilt["rows"][1][0].as_str(), tilt["rows"][1][1].as_str()), (Some("Falls"), Some("2 % towards 90°")), "{}", tilt["rows"]);
    // and the ground agrees with the words: on the pad, the graded surface's lower contours lie further east (the
    // current app's plane RISES towards its direction, and that counted from east: handed the bearing as it stood, this pad fell the other way about)
    let level_x = |v: &serde_json::Value, axis: usize| -> f64 {
        // the slope of level against easting (or northing) over the contour points on the pad itself
        let q: Vec<(f64, f64)> = v["contours"].as_array().unwrap().iter().flat_map(|c| { let lv = c["level"].as_f64().unwrap(); let p: Vec<[f64; 2]> = serde_json::from_value(c["pts"].clone()).unwrap(); p.windows(2).flat_map(|w| (0..=40).map(|k| k as f64 / 40.0).map(|t| [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]).collect::<Vec<_>>()).collect::<Vec<_>>().into_iter().filter(|a| (a[0] - cx).abs() < half - 3.0 && (a[1] - cy).abs() < half - 3.0).map(move |a| (a[axis], lv)) }).collect();
        assert!(q.len() > 4, "contours cross the pad");
        let n = q.len() as f64;
        let (mx, my) = (q.iter().map(|a| a.0).sum::<f64>() / n, q.iter().map(|a| a.1).sum::<f64>() / n);
        q.iter().map(|a| (a.0 - mx) * (a.1 - my)).sum::<f64>() / q.iter().map(|a| (a.0 - mx).powi(2)).sum::<f64>()
    };
    let (e, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"grade_pct":3,"grade_dir":90,"contours":1}}"#));
    assert!((level_x(&e, 0) + 0.03).abs() < 0.001, "3 % down to the east: {}", level_x(&e, 0));
    let (s, _) = run(&mut h, &pack, &format!(r#"{{"kind":"pad","ring":{ring},"grade_pct":3,"grade_dir":180,"contours":1}}"#));
    assert!((level_x(&s, 1) - 0.03).abs() < 0.001, "3 % down to the south: {}", level_x(&s, 1));
    assert!(h.start(&format!(r#"{{"kind":"pad","ring":{ring},"ratio":0.1}}"#)).is_err());
}

/// Cross-sections through the worker are the current harness's (`secSections`): seven stations of
/// 101 offsets along 300 ft of bare ground; and over the Southern Residence the end areas against
/// the excavation bottom, all cut, with their average-end-area volume.
#[test]
fn sections_along_a_line_are_the_current_apps() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (x1, y1) = (6371300.0 + 300.0 * 0.6f64.cos(), 2128700.0 + 300.0 * 0.6f64.sin());
    let (a, _) = run(&mut h, &pack, &format!(r#"{{"kind":"sections","align":[[6371300,2128700],[{x1},{y1}]]}}"#));
    assert_eq!((a["stations"].as_array().unwrap().len(), a["offsets"].as_u64(), a["against"].is_null()), (7, Some(101), true));
    assert!((a["total"].as_f64().unwrap() - 300.0).abs() < 0.01);
    assert!(a["stations"][3]["ground"].as_array().unwrap().iter().all(|z| z.as_f64().is_some_and(|z| z > 1300.0 && z < 1500.0)));
    assert!(a["stations"][0].get("design").is_none() && a["cut_yd3"].is_null());
    let (b, _) = run(&mut h, &pack, r#"{"kind":"sections","align":[[6370000,2126140],[6370300,2126140]]}"#);
    assert_eq!(b["against"], "Residential excavation bottom");
    let (cut, fill) = (b["cut_yd3"].as_f64().unwrap(), b["fill_yd3"].as_f64().unwrap());
    assert!(cut > 50.0 && fill < cut * 0.0005, "cut {cut} fill {fill}");
    let st = &b["stations"][2];
    assert!(st["cut_ft2"].as_f64().unwrap() > 0.0 && st["design"].as_array().unwrap().iter().any(|z| !z.is_null()));
    assert!(b["rows"][2][0].as_str().unwrap().starts_with("Cut to the residential excavation bottom"), "{}", b["rows"][2][0]);
    assert!(h.start(r#"{"kind":"sections","align":[[0,0],[100000,0]],"interval":5}"#).is_err());
}

/// What the storm conduits can carry is the current app's (`secHydraulics`, the site network):
/// two of the 27 have a size, a material and a slope of one kind — the impoundment's two mains,
/// lidar ground to lidar ground, so provisional — and every other says what is not yet surveyed.
#[test]
fn what_the_storm_pipes_can_carry_is_the_current_apps() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (p, _) = run(&mut h, &pack, r#"{"kind":"pipes"}"#);
    let c = p["conduits"].as_array().unwrap();
    assert_eq!((c.len(), p["known"].as_u64(), p["total"].as_u64()), (27, Some(2), Some(27)));
    let of = |id: &str| c.iter().find(|x| x["id"] == id).unwrap_or_else(|| panic!("no conduit {id}"));
    let (n, s) = (of("herman_main_n"), of("herman_main_s"));
    assert!((n["capacity_cfs"].as_f64().unwrap() - 29.16).abs() < 0.01 && (s["capacity_cfs"].as_f64().unwrap() - 29.25).abs() < 0.01, "{} {}", n["capacity_cfs"], s["capacity_cfs"]);
    assert!(n["provisional"] == true && n["rows"][0][1] == "24 in HDPE" && n["rows"][2][1].as_str().unwrap().ends_with("provisional"), "{}", n["rows"]);
    // a surveyed invert against lidar ground is no slope; a size with no material has no roughness
    assert_eq!(of("herman_pipe_s")["unknown"], "slope");
    assert!(of("herman_pipe_s")["rows"][1][1].as_str().unwrap().starts_with("none: a surveyed invert at one end"));
    assert_eq!(of("storm_main_upper")["unknown"], "roughness");
    assert_eq!(of("storm_main_upper")["rows"][0][1], "30 in · material not recorded");
    assert!(of("green_outlet")["rows"][2][1].as_str().unwrap().starts_with("unknown — survey pending: diameter, roughness"));
    assert_eq!(p["inlets"].as_array().unwrap().len(), 11);
    assert!(p["inlets"].as_array().unwrap().iter().all(|i| i["said"] == "unknown — grate size not surveyed"));
    assert_eq!(p["said"], "2 of 27 conduits have a full-flow capacity, provisional; the rest await survey");
}

/// The whole gridded model leaves the worker as it stands: the grid of the slice job, a value a
/// node and layer.
#[test]
fn the_whole_tem_model_is_handed_over_for_a_file() {
    use base64::Engine as _;
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (g, _) = run(&mut h, &pack, r#"{"kind":"temgrid"}"#);
    let (nx, ny, nl) = (g["nx"].as_u64().unwrap() as usize, g["ny"].as_u64().unwrap() as usize, g["nl"].as_u64().unwrap() as usize);
    assert_eq!((nx, ny, nl, g["method"].as_str()), (69, 79, 20, Some("krig")));
    let bytes = |k: &str| base64::engine::general_purpose::STANDARD.decode(g[k].as_str().unwrap()).unwrap();
    assert_eq!((bytes("mask").len(), bytes("surf").len(), bytes("log").len()), (nx * ny, nx * ny * 4, nx * ny * nl * 4));
    assert_eq!(bytes("mask").iter().filter(|m| **m != 0).count(), 3305);
    assert_eq!((g["top_ft"].as_array().unwrap().len(), g["bot_ft"].as_array().unwrap().len()), (nl, nl));
    // a slice asked after it is read off the same grid: the soundings are gridded once
    let before = h.gridded();
    let _ = run(&mut h, &pack, r#"{"kind":"tem","at":{"depth":20}}"#);
    assert_eq!(h.gridded(), before);
}

/// Any pond, and any ring: Frog Pond and Green Pond land on the levels the current app records
/// (the conduits first, then the rim), and a ring of the user's own drawn as EA's polygon — the other
/// way round, without its closing point — is the same analysis. The survey's facts go only where the
/// surveyed water-level shot is inside the ring.
#[test]
fn any_pond_and_any_ring_of_one_s_own_is_the_same_analysis() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let r2 = |v: &serde_json::Value| (v.as_f64().unwrap() * 100.0).round() / 100.0;
    for (name, conduit, level, rim) in [("Frog Pond", "pond_culvert", 1415.74, 1416.04), ("Green Pond", "green_outlet", 1394.50, 1399.14)] {
        let ring = water_ring(name);
        let (a, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "overtop", "ring": ring }).to_string());
        assert_eq!(a["conduit"]["id"], conduit, "{name}: the first way out");
        assert_eq!(r2(&a["conduit"]["level"]), level, "{name}: where it leaves through {conduit}");
        assert_eq!(r2(&a["rim"]), rim, "{name}: the rim spill");
        assert_eq!(a["surveyed"], false, "{name}: the survey's water-level shot is not in it");
        assert!(a["levels"].as_array().unwrap().is_empty(), "{name}: no surveyed levels to mark");
        let first = a["rows"].as_array().unwrap().iter().find(|x| x[0] == "First discharge").unwrap()[1].as_str().unwrap().to_string();
        assert!(!first.contains("through the "), "{name}: one conduit, by name: {first}");
        // a ring of one's own: the same outline the other way round, and open
        let mut own: Vec<[f64; 2]> = ring.clone();
        if own.first() == own.last() {
            own.pop();
        }
        own.reverse();
        let (b, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "overtop", "ring": own }).to_string());
        for k in ["z0", "rim", "storage_ft3", "area_ft2", "surveyed"] {
            assert_eq!(a[k], b[k], "{name}: {k} from a ring of one's own");
        }
        assert_eq!(a["conduit"], b["conduit"], "{name}: the first way out from a ring of one's own");
        let (sa, sb) = (a["stage"].as_array().unwrap(), b["stage"].as_array().unwrap());
        assert_eq!(sa.len(), sb.len(), "{name}: stage rows");
        for (x, y) in sa.iter().zip(sb) {
            assert_eq!((&x["level"], &x["storage_ft3"], &x["area_ft2"]), (&y["level"], &y["storage_ft3"], &y["area_ft2"]), "{name}: a stage row");
        }
        println!("{name}: {} at {level}, rim {rim}, {} stage rows, the same from a ring of one's own", conduit, sa.len());
    }
}

/// The impoundment leaves through its two 24-in barrels: the card says two, the route is the conduit
/// chain with both barrels in their own drawn lines, and the pipe length is the spine's alone.
#[test]
fn the_impoundment_s_discharge_is_both_barrels_and_the_spine_s_length() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (o, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "overtop", "ring": water_ring("Herman Impoundment") }).to_string());
    let mark = o["marks"].as_array().unwrap().iter().find(|m| m["kind"] == "conduit").expect("a conduit spill");
    assert_eq!((mark["id"].as_str(), mark["barrels"].as_u64(), mark["through"].as_str()), (Some("herman_pipe_s"), Some(2), Some("the two 24-in pipes")));
    assert_eq!(mark["parallel"], serde_json::json!(["herman_pipe_n"]));
    let row = |k: &str| o["rows"].as_array().unwrap().iter().find(|x| x[0] == k).map(|x| x[1].as_str().unwrap().to_string()).unwrap_or_default();
    assert!(row("Rim spill").ends_with("2.29 ft above the two 24-in pipes"), "{}", row("Rim spill"));
    assert!(o["stage"].as_array().unwrap().iter().any(|s| s["via"] == "the two 24-in pipes"), "the slider says the water leaves through both");
    let levels: Vec<(f64, String)> = o["levels"].as_array().unwrap().iter().map(|l| ((l["level"].as_f64().unwrap() * 100.0).round() / 100.0, l["name"].as_str().unwrap().to_string())).collect();
    assert_eq!(levels, vec![(1341.55, "pipe inverts".to_string()), (1343.54, "sandbag crest".to_string())]);
    let (d, _) = run(&mut h, &pack, r#"{"kind":"discharge","id":"herman_pipe_s"}"#);
    let legs = d["flow"]["legs"].as_array().unwrap();
    let ids: Vec<&str> = legs.iter().map(|l| l["id"].as_str().unwrap()).collect();
    assert_eq!(&ids[..4], &["herman_pipe_s", "herman_pipe_n", "herman_main_s", "herman_main_n"], "the spine with each barrel beside it");
    assert!(legs[..4].iter().all(|l| l["name"] == "two 24-in pipes"), "the barrels said once, as two");
    assert_eq!((legs[0]["at"].as_u64(), legs[1]["at"].as_u64(), legs[2]["at"].as_u64(), legs[3]["at"].as_u64()), (Some(0), Some(0), Some(1), Some(1)));
    assert_eq!(d["flow"]["pipe_ft"].as_f64(), Some(812.2), "the spine's length: the water goes down it once");
    assert_eq!(d["chain"]["words"], "through the two 24-in pipes");
    assert_eq!(d["chain"]["spine"], serde_json::json!(["herman_pipe_s", "herman_main_s"]));
    assert_eq!(d["chain"]["parallel"], serde_json::json!([["herman_pipe_n", "herman_main_n"]]));
    assert_eq!(d["flow"]["outfall"], true);
    // each barrel follows its own drawn line, the two 2.35 ft apart, not a straight line from end to end
    let net = network();
    let line = |id: &str| net.links.iter().find(|l| l.id == id).unwrap().pts.clone();
    for (l, id) in legs[2..4].iter().zip(["herman_main_s", "herman_main_n"]) {
        let pts: Vec<[f64; 2]> = serde_json::from_value(l["pts"].clone()).unwrap();
        let drawn = line(id);
        assert!(pts.len() >= drawn.len(), "{id}: its drawn line ({} of {} points)", pts.len(), drawn.len());
        let far = drawn.iter().map(|q| pts.iter().map(|p| (p[0] - q[0]).hypot(p[1] - q[1])).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max);
        assert!(far < 0.01, "{id}: every drawn vertex is on the leg ({far} ft)");
    }
    // nothing over the ground before the outfall: the chain's own points are its two outlets
    let pts: Vec<[f64; 2]> = serde_json::from_value(d["pts"].clone()).unwrap();
    assert!(pts.len() >= 3);
    println!("discharge: {} legs, {} ft in pipes, {} ft over the ground after, ends {}", legs.len(), d["flow"]["pipe_ft"], d["flow"]["length_ft"], d["flow"]["end"]);
    // one conduit is one conduit, by name, and its chain runs on through what follows it
    let (f, _) = run(&mut h, &pack, r#"{"kind":"discharge","id":"pond_culvert"}"#);
    assert_eq!(f["chain"]["parallel"], serde_json::json!([]));
    assert_eq!(f["flow"]["legs"][0]["id"], "pond_culvert");
    assert!(f["chain"]["words"].as_str().unwrap().starts_with("through "));
    // a conduit that is not there, or is taken not to work, is refused in words
    let id = h.start(r#"{"kind":"discharge","id":"herman_pipe_s","broken":["herman_pipe_s"]}"#).unwrap();
    let mut said = String::new();
    for _ in 0..100 {
        match h.step(id) {
            Step::Need(names) => names.iter().for_each(|n| h.put(n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap()),
            Step::More => {}
            Step::Done(_) => break,
            Step::Fail(why) => { said = why; break; }
        }
    }
    assert!(said.contains("taken not to work"), "{said}");
}

/// A what-if from the rim: a drop set down on the impoundment's rim spill, with the impoundment
/// itself blocked, does not fall back into the water it left — it runs on down the far side.
#[test]
fn a_drop_from_the_rim_does_not_fall_back_into_its_water() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let ring = water_ring("Herman Impoundment");
    let ring_json = serde_json::to_string(&ring).unwrap();
    let (o, _) = run(&mut h, &pack, &format!(r#"{{"kind":"overtop","ring":{ring_json}}}"#));
    let rim = o["marks"].as_array().unwrap().iter().find(|m| m["kind"] == "rim").expect("a rim spill");
    let (x, y) = (rim["x"].as_f64().unwrap(), rim["y"].as_f64().unwrap());
    let (free, _) = run(&mut h, &pack, &format!(r#"{{"kind":"drop","x":{x},"y":{y},"storm":false}}"#));
    let (held, _) = run(&mut h, &pack, &format!(r#"{{"kind":"drop","x":{x},"y":{y},"storm":false,"block":{ring_json}}}"#));
    let inside = |v: &serde_json::Value| {
        let p: Vec<[f64; 2]> = serde_json::from_value(v["pts"].clone()).unwrap();
        let last = *p.last().unwrap();
        (p.len(), sbmm_kernels::point_in_poly(last[0], last[1], &ring))
    };
    let (nh, held_in) = inside(&held);
    assert!(nh > 10 && !held_in, "the blocked run ends outside the impoundment ({nh} points)");
    assert!(held["flow"]["length_ft"].as_f64().unwrap() > 200.0, "{}", held["flow"]["length_ft"]);
    // (here the spill cell already faces away from the water: the unblocked drop takes the same way)
    assert!(!inside(&free).1);
}

// ---------------------------------------------------------------- the drainage map

/// The four layers of a drainage job, each as `(id, decl, geometry bytes, attribute text)`.
fn drain_layers(r: &serde_json::Value) -> Vec<(String, serde_json::Value, Vec<u8>, String)> {
    use base64::Engine as _;
    r["layers"]
        .as_array()
        .expect("the job hands back its layers")
        .iter()
        .map(|l| {
            let geom = base64::engine::general_purpose::STANDARD.decode(l["geom"].as_str().unwrap()).unwrap();
            (l["decl"]["id"].as_str().unwrap().to_string(), l["decl"].clone(), geom, l["props"].as_str().unwrap().to_string())
        })
        .collect()
}

/// One layer's attribute rows.
fn rows_of(layers: &[(String, serde_json::Value, Vec<u8>, String)], id: &str) -> Vec<serde_json::Value> {
    let l = layers.iter().find(|l| l.0 == id).unwrap_or_else(|| panic!("no layer {id}"));
    serde_json::from_str(&l.3).unwrap()
}

/// The site's area read the way the pack's own check reads it: each class of
/// "where the water goes" once (its rows all carry the class's whole acres),
/// summed — every surveyed cell has exactly one class. And the outlets' rows
/// summed, which leave out only an outlet too small to have an outline.
fn site_acres(layers: &[(String, serde_json::Value, Vec<u8>, String)]) -> (f64, f64) {
    let mut seen: Vec<String> = Vec::new();
    let mut classes = 0.0;
    for r in rows_of(layers, "framework/water_goes") {
        let c = r["class"].as_str().unwrap().to_string();
        if !seen.contains(&c) {
            classes += r["acres"].as_f64().unwrap();
            seen.push(c);
        }
    }
    let outlets: f64 = rows_of(layers, "framework/drainage_outlets").iter().map(|r| r["acres"].as_f64().unwrap()).sum();
    (classes, outlets)
}

/// An outlet's acres by its id.
fn outlet_ac(layers: &[(String, serde_json::Value, Vec<u8>, String)], id: &str) -> Option<f64> {
    rows_of(layers, "framework/drainage_outlets").iter().find(|r| r["id"] == id).and_then(|r| r["acres"].as_f64())
}

const DRAIN_IDS: [&str; 4] = ["framework/drainage_outlets", "framework/drainage_capture", "framework/drainage_paths", "framework/water_goes"];

/// THE IDENTITY THAT PROVES THE MOVE: with every drain working, the worker's
/// map is the pack's, chunk for chunk — the same kernel over the same grid read
/// from the tiles, the same network read from its chunk, and the same code
/// building the layers.
#[test]
fn the_drainage_map_with_every_drain_working_is_the_pack_s_own() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let man = sbmm_core::pack::Manifest::from_json(std::str::from_utf8(&entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap()).unwrap();
    let chunk = |key: &str| std::fs::read(pack.join(format!("{}.bin", man.chunks.get(key).unwrap_or_else(|| panic!("no chunk {key}")).1))).unwrap();
    let catalog: serde_json::Value = serde_json::from_slice(&chunk("catalog")).unwrap();
    let t = std::time::Instant::now();
    let (r, files) = run(&mut h, &pack, r#"{"kind":"drainage","storm":true,"broken":[]}"#);
    println!("the drainage map, every drain working, 2 ft: {:.1} s, {files} files of the pack", t.elapsed().as_secs_f64());
    assert_eq!((r["cell_ft"].as_f64(), r["storm"].as_bool(), r["broken"].as_array().map(|a| a.len())), (Some(2.0), Some(true), Some(0)));
    let layers = drain_layers(&r);
    assert_eq!(layers.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), DRAIN_IDS);
    for (id, decl, geom, props) in &layers {
        let packed = catalog["layers"].as_array().unwrap().iter().find(|l| l["id"] == *id).unwrap_or_else(|| panic!("{id} is not in the catalog"));
        assert_eq!(decl, packed, "{id}: the declaration is the catalog's");
        let v = chunk(decl["chunk"].as_str().unwrap());
        assert!(geom == &v, "{id}: the geometry is the pack's v/ chunk byte for byte ({} bytes against {})", geom.len(), v.len());
        let p = chunk(decl["props"].as_str().unwrap());
        assert!(props.as_bytes() == &p[..], "{id}: the attributes are the pack's p/ chunk byte for byte ({} bytes against {})", props.len(), p.len());
    }
    let (classes, outlets) = site_acres(&layers);
    println!("site {classes:.3} ac by class, {outlets:.3} ac by drawn outlet");
    assert!((classes - 978.49).abs() < 0.005, "{classes}");
}

/// The same map for the drains in another state: switched off, two conduits
/// broken, and on every other node of the grid as a phone asks for it.
#[test]
fn the_drainage_map_for_the_drains_in_another_state() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let timed = |h: &mut Host, job: &str| {
        let t = std::time::Instant::now();
        let (r, _) = run(h, &pack, job);
        println!("{job}: {:.1} s", t.elapsed().as_secs_f64());
        r
    };
    let working = drain_layers(&timed(&mut h, r#"{"kind":"drainage"}"#));
    let geoms = |l: &[(String, serde_json::Value, Vec<u8>, String)]| l.iter().map(|x| x.2.clone()).collect::<Vec<_>>();

    // ---- the drains switched off: no conduit is handed over, so no outlet is a storm outfall
    let r = timed(&mut h, r#"{"kind":"drainage","storm":false}"#);
    assert_eq!(r["storm"].as_bool(), Some(false));
    let off = drain_layers(&r);
    assert_eq!(off.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), DRAIN_IDS);
    let kinds: Vec<String> = rows_of(&off, "framework/drainage_outlets").iter().map(|r| r["kind"].as_str().unwrap().to_string()).collect();
    assert!(!kinds.iter().any(|k| k == "outfall"), "no outlet at a storm outfall: {kinds:?}");
    assert!(rows_of(&off, "framework/drainage_capture").iter().all(|r| r["kind"] == "pond" && r["via"].is_null()), "nothing is captured by an inlet, and no pond leaves through a conduit");
    let (classes, outlets) = site_acres(&off);
    println!("drains off: {} outlets drawn, site {classes:.3} ac by class, {outlets:.3} by drawn outlet", kinds.len());
    assert!((classes - 978.49).abs() < 0.005 && (outlets - 978.49).abs() < 0.01, "the same site: {classes} by class, {outlets} by outlet");
    assert_ne!(geoms(&off), geoms(&working));

    // ---- the two barrels out of the Herman impoundment broken
    let r = timed(&mut h, r#"{"kind":"drainage","broken":["herman_pipe_s","herman_pipe_n"]}"#);
    let mut marked: Vec<&str> = r["broken"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    marked.sort();
    assert_eq!((r["storm"].as_bool(), marked), (Some(true), vec!["herman_pipe_n", "herman_pipe_s"]));
    let broken = drain_layers(&r);
    assert_ne!(geoms(&broken), geoms(&working), "the map moves with the barrels broken");
    let cap = rows_of(&broken, "framework/drainage_capture");
    assert!(!cap.iter().any(|r| r["via"] == "herman_pipe_s" || r["via"] == "herman_pipe_n"), "no pond leaves through a broken barrel");
    let (classes, outlets) = site_acres(&broken);
    println!("barrels broken: site {classes:.3} ac by class, {outlets:.3} by drawn outlet; outfall {:?} ac (working {:?})", outlet_ac(&broken, "outfall:storm_main_lower"), outlet_ac(&working, "outfall:storm_main_lower"));
    assert!((classes - 978.49).abs() < 0.005 && (outlets - 978.49).abs() < 0.01, "the same site: {classes} by class, {outlets} by outlet");

    // ---- every other node: the big outlets within 2 % of the 2-ft map's
    let r = timed(&mut h, r#"{"kind":"drainage","cell":4}"#);
    assert_eq!(r["cell_ft"].as_f64(), Some(4.0));
    let coarse = drain_layers(&r);
    for id in ["lake", "off", "outfall:storm_main_lower"] {
        let (a, b) = (outlet_ac(&working, id).unwrap(), outlet_ac(&coarse, id).unwrap_or(f64::NAN));
        println!("{id}: {a:.2} ac at 2 ft, {b:.2} at 4 ft ({:+.2} %)", 100.0 * (b - a) / a);
        assert!((b - a).abs() <= 0.02 * a, "{id}: {b} at 4 ft against {a} at 2 ft");
    }
    assert!(h.start(r#"{"kind":"drainage","cell":3}"#).is_err(), "a cell of 3 ft is refused");
}


// ---------------------------------------------------------------- the design storm, any storm

/// A keyed chunk of the pack, read straight off the disk.
fn chunk(pack: &PathBuf, key: &str) -> Vec<u8> {
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let manifest = entries.iter().find(|e| e.0 == "manifest").unwrap().1;
    let m = sbmm_core::pack::Manifest::from_json(std::str::from_utf8(manifest).unwrap()).unwrap();
    let (_, file) = m.chunks.get(key).unwrap_or_else(|| panic!("the pack has no {key}"));
    std::fs::read(pack.join(format!("{file}.bin"))).unwrap()
}

/// Step a job to its end and answer how it ended (a refusal included).
fn ends(h: &mut Host, pack: &PathBuf, job: &str) -> Step {
    let id = h.start(job).unwrap();
    for _ in 0..1000 {
        match h.step(id) {
            Step::Need(names) => {
                for n in names {
                    h.put(&n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap();
                }
            }
            Step::More => {}
            other => {
                h.end(id);
                return other;
            }
        }
    }
    panic!("{job}: never finished");
}

fn site_volume(s: &serde_json::Value) -> f64 {
    s["site"]["volume_acft"].as_f64().unwrap()
}

/// The identity that proves the move: each storm the pack bakes, asked of the
/// worker, comes back as the pack's own entry in `a/runoff`, to the byte.
#[test]
fn every_storm_the_pack_bakes_is_the_storm_job_s_answer() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let doc: serde_json::Value = serde_json::from_slice(&chunk(&pack, "a/runoff")).unwrap();
    let storms = doc["storms"].as_array().unwrap();
    assert_eq!(storms.len(), 5);
    let mut files = 0;
    for (k, s) in storms.iter().enumerate() {
        let job = serde_json::json!({ "kind": "storm", "depth_in": s["p_in"], "duration_h": s["hours"], "ari": s["ari"], "id": s["id"], "label": s["name"] });
        let t = std::time::Instant::now();
        let (r, f) = run(&mut h, &pack, &job.to_string());
        eprintln!("{}: {:.2} s, {f} files", s["name"], t.elapsed().as_secs_f64());
        files += f;
        assert_eq!(&r, s, "{}", s["name"]);
        assert_eq!(serde_json::to_string(&r).unwrap(), serde_json::to_string(s).unwrap(), "{}", s["name"]);
        // the setup is fetched for the first storm and kept
        assert_eq!(f, (k == 0) as usize);
    }
    assert_eq!(files, 1);
}

/// A storm the pack does not offer runs, and lands where it should among those it does.
#[test]
fn a_storm_the_pack_does_not_offer_runs_and_its_ponds_balance() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let doc: serde_json::Value = serde_json::from_slice(&chunk(&pack, "a/runoff")).unwrap();
    let baked = |id: &str| doc["storms"].as_array().unwrap().iter().find(|s| s["id"] == id).unwrap().clone();
    let (s, _) = run(&mut h, &pack, r#"{"kind":"storm","depth_in":3.0,"duration_h":6}"#);
    assert_eq!((s["id"].as_str(), s["ari"].is_null(), s["p_in"].as_f64(), s["hours"].as_f64()), (Some("custom"), true, Some(3.0), Some(6.0)));
    assert_eq!(s["name"], "custom 3.00 in in 6.00 h");
    // the curve number's runoff turns on the depth alone: 3.0 in lies between the 1-hour 1.05 in and the 2-year 3.3 in
    let (lo, v, hi) = (site_volume(&baked("25:1")), site_volume(&s), site_volume(&baked("2:24")));
    assert!(lo < v && v < hi, "{lo} < {v} < {hi} ac-ft");
    // and six hours is a sharper storm than twenty-four: a higher peak off less rain than the 2-year's
    assert!(s["site"]["peak_cfs"].as_f64().unwrap() > baked("2:24")["site"]["peak_cfs"].as_f64().unwrap());
    let cats: f64 = s["catchments"].as_array().unwrap().iter().map(site_volume_of).sum();
    assert!((cats - v).abs() <= 0.05, "the catchments' {cats} against the site's {v}");
    // the same rain falling otherwise in time is compared: as asked first, a sharper storm peaks higher
    let peaks: Vec<(&str, f64)> = s["peaks"].as_array().unwrap().iter().map(|p| (p["dist"].as_str().unwrap(), p["peak_cfs"].as_f64().unwrap())).collect();
    assert_eq!(peaks.iter().map(|p| p.0).collect::<Vec<_>>(), ["IA", "I", "nested"]);
    assert_eq!(peaks[0].1, s["site"]["peak_cfs"].as_f64().unwrap());
    let (nest, _) = run(&mut h, &pack, r#"{"kind":"storm","depth_in":3.0,"duration_h":6,"dist":"nested"}"#);
    assert_eq!(nest["site"]["peak_cfs"].as_f64().unwrap(), peaks[2].1, "the peak compared is the peak run");
    assert!((site_volume(&nest) - v).abs() < 0.011, "the same volume: {} and {v}", site_volume(&nest));
    let ponds = s["ponds"].as_array().unwrap();
    assert_eq!(ponds.len(), baked("2:24")["ponds"].as_array().unwrap().len(), "the same ponds are routed whatever the storm");
    for p in ponds.iter().chain(baked("25:24")["ponds"].as_array().unwrap()) {
        // (a pond whose conduit is reached loses or gains part of the one time step it is reached in: the kernel's conduit is shut below its level and passes everything at it)
        let within = if p["through_conduit"] == true { 0.7 } else { 0.001 };
        assert!(p["balance_pct"].as_f64().unwrap().abs() <= within, "{}: balance {} %", p["name"], p["balance_pct"]);
    }
    // the dialog's assumptions move it: D everywhere is more runoff than the ruling; a longer sheet flow a longer Tc
    let (d, _) = run(&mut h, &pack, r#"{"kind":"storm","depth_in":3.0,"duration_h":6,"soil":"D"}"#);
    assert!(site_volume(&d) > v && d["site"]["cn"].as_f64() > s["site"]["cn"].as_f64());
    let (i, _) = run(&mut h, &pack, r#"{"kind":"storm","depth_in":3.0,"duration_h":6,"dist":"uniform","sheet_max_ft":300,"channel_start_ac":50}"#);
    assert!((site_volume(&i) - v).abs() < 1e-9, "the distribution and the Tc rules do not change the volume");
    assert!(i["site"]["peak_cfs"].as_f64().unwrap() < s["site"]["peak_cfs"].as_f64().unwrap(), "a uniform storm peaks lower than Type IA");
    let tc = |x: &serde_json::Value| x["catchments"][0]["tc_min"].as_f64().unwrap();
    assert!(tc(&i) > tc(&s), "{} against {}", tc(&i), tc(&s));
}

fn site_volume_of(c: &serde_json::Value) -> f64 {
    c["volume_acft"].as_f64().unwrap()
}

/// What makes no storm is refused in words.
#[test]
fn a_storm_that_is_not_one_is_refused_in_words() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    for (job, said) in [
        (r#"{"kind":"storm","depth_in":0}"#, "more than nothing"),
        (r#"{"kind":"storm"}"#, "needs a depth"),
        (r#"{"kind":"storm","depth_in":-2}"#, "more than nothing"),
        (r#"{"kind":"storm","depth_in":3,"duration_h":0}"#, "a tenth of an hour to three days"),
        (r#"{"kind":"storm","depth_in":3,"duration_h":1000}"#, "a tenth of an hour to three days"),
        (r#"{"kind":"storm","depth_in":3,"duration_h":"long"}"#, "not a number"),
        (r#"{"kind":"storm","depth_in":3,"dist":"II"}"#, "no rainfall distribution"),
        (r#"{"kind":"storm","depth_in":3,"soil":"B"}"#, "soil group"),
        (r#"{"kind":"storm","depth_in":3,"ari":7}"#, "no 7-year storm"),
        (r#"{"kind":"storm","depth_in":3,"sheet_max_ft":0}"#, "sheet flow"),
    ] {
        match ends(&mut h, &pack, job) {
            Step::Fail(why) => assert!(why.contains(said), "{job}: {why}"),
            other => panic!("{job}: {other:?}"),
        }
    }
}

// ---------------------------------------------------------------- canopy stands

/// The first area of `support/stands_ref.mjs`: a few hundred feet across, over trees.
const STAND_RING: &str = "[[6371200,2129000],[6371700,2129000],[6371760,2129300],[6371450,2129520],[6371180,2129380]]";

/// The stands inside an area, as the job answers them.
fn stands_of(r: &serde_json::Value) -> &Vec<serde_json::Value> {
    r["stands"].as_array().expect("the job answers its stands")
}

#[test]
fn canopy_stands_answer_the_recorded_numbers() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (r, files) = run(&mut h, &pack, &format!(r#"{{"kind":"stands","ring":{STAND_RING}}}"#));
    // recorded from the reference run of js/smartbound.js runStands over data/chm.png
    // (tests/support/stands_ref.mjs, the identity test below): 7 stands, 4.0553 ac of
    // canopy, the largest 136,260 sq ft (3.1281 ac) standing 72.3 ft at its tallest
    let s = stands_of(&r);
    assert_eq!(s.len(), 7, "{r}");
    assert!((r["total_ac"].as_f64().unwrap() - 4.055257116620753).abs() < 1e-12, "{}", r["total_ac"]);
    assert_eq!((s[0]["area_ft2"].as_f64().unwrap(), s[0]["area_ac"].as_f64().unwrap(), s[0]["canopy_max_ft"].as_f64().unwrap()), (136260.0, 3.1281, 72.3));
    assert_eq!(files, 1, "the canopy model is one chunk, fetched when the job asks");
    assert!(r["said"].as_str().unwrap().starts_with("7 stands — 4.06 ac"), "{}", r["said"]);
    assert!(r["note"].as_str().unwrap().contains("planning-level"));
    // every stand is an area of three points or more, largest first, none under the minimum
    for w in s.windows(2) {
        assert!(w[0]["area_ft2"].as_f64() >= w[1]["area_ft2"].as_f64());
    }
    assert!(s.iter().all(|x| x["pts"].as_array().unwrap().len() >= 3 && x["area_ft2"].as_f64().unwrap() >= 500.0));
    // asked again, the model is in hand: nothing is fetched
    let (_, files) = run(&mut h, &pack, &format!(r#"{{"kind":"stands","ring":{STAND_RING}}}"#));
    assert_eq!(files, 0);
    // and it is not in the boot bundle: it travels only when asked for
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    assert!(entries.iter().all(|e| e.0 != sbmm_compute::stands::CANOPY), "the canopy model must not be in the boot bundle");
}

#[test]
fn canopy_stands_are_refused_in_words() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    for (job, said) in [
        // off the model: the canopy model covers the mine-area window only
        (r#"{"kind":"stands","ring":[[6368000,2125000],[6368300,2125000],[6368300,2125300]]}"#, "outside the canopy height model (mine-area window only)"),
        // open ground: nothing stands 6 ft tall over 500 sq ft (a 10-ft square cannot hold 500 sq ft)
        (r#"{"kind":"stands","ring":[[6371300,2129100],[6371310,2129100],[6371310,2129110],[6371300,2129110]]}"#, "No canopy stand at or above 6 ft larger than 500 sq ft"),
        (r#"{"kind":"stands","ring":[[6371300,2129100],[6371310,2129100]]}"#, "at least three points"),
        (r#"{"kind":"stands"}"#, "at least three points"),
    ] {
        match ends(&mut h, &pack, job) {
            Step::Fail(why) => assert!(why.contains(said), "{job}: {why}"),
            other => panic!("{job}: {other:?}"),
        }
    }
}

#[test]
#[ignore = "needs SBMM_JS_REF_STANDS: the output of tests/support/stands_ref.mjs"]
fn canopy_stands_are_the_javascript_s() {
    let p = std::env::var("SBMM_JS_REF_STANDS").expect("set SBMM_JS_REF_STANDS");
    let refv: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let pack = pack().expect("this test needs the pack");
    let mut h = host(&pack);
    // the defaults the reference read out of js/smartbound.js are the job's
    let d = &refv["defaults"];
    assert_eq!((d["thresh"].as_f64(), d["minArea"].as_f64(), d["closeR"].as_f64()), (Some(sbmm_compute::stands::THRESH), Some(sbmm_compute::stands::MIN_AREA), Some(sbmm_compute::stands::CLOSE_R)));
    // the canopy chunk, decoded, is the model the reference decoded: its window is the same nodes
    let chm = sbmm_core::surface::Surface::decode(&chunk(&pack, sbmm_compute::stands::CANOPY)).unwrap();
    let (mut rings, mut stands, mut values, mut worst) = (0, 0, 0usize, 0.0f64);
    for c in refv["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let job = serde_json::json!({ "kind": "stands", "ring": c["ring"] }).to_string();
        let ring: Vec<[f64; 2]> = serde_json::from_value(c["ring"].clone()).unwrap();
        match (ends(&mut h, &pack, &job), c["error"].as_str()) {
            (Step::Fail(why), Some("outside")) => assert!(why.contains("outside the canopy height model"), "{name}: {why}"),
            (Step::Fail(why), Some("none")) => assert!(why.contains("No canopy stand"), "{name}: {why}"),
            (Step::Done(r), None) => {
                let g = sbmm_compute::stands::window(&chm, &ring).unwrap();
                let w = &c["window"];
                assert_eq!([g.i0, g.j0, g.sw, g.sh].map(|v| v as u64), ["i0", "j0", "sw", "sh"].map(|k| w[k].as_u64().unwrap()), "{name}: the window");
                let (mine, theirs) = (stands_of(&r), c["stands"].as_array().unwrap());
                assert_eq!(mine.len(), theirs.len(), "{name}: stands");
                for (k, (a, b)) in mine.iter().zip(theirs).enumerate() {
                    for key in ["area_ft2", "area_ac", "ring_area_ft2", "canopy_mean_ft", "canopy_max_ft"] {
                        let (x, y) = (a[key].as_f64().unwrap(), b[key].as_f64().unwrap());
                        worst = worst.max((x - y).abs());
                        values += 1;
                        assert_eq!(x, y, "{name}: stand {k} {key}");
                    }
                    let (pa, pb): (Vec<[f64; 2]>, Vec<[f64; 2]>) = (serde_json::from_value(a["pts"].clone()).unwrap(), serde_json::from_value(b["pts"].clone()).unwrap());
                    assert_eq!(pa.len(), pb.len(), "{name}: stand {k} points");
                    for (q, s) in pa.iter().zip(&pb) {
                        worst = worst.max((q[0] - s[0]).abs()).max((q[1] - s[1]).abs());
                        values += 2;
                    }
                    assert_eq!(pa, pb, "{name}: stand {k} ring");
                    stands += 1;
                }
                let (x, y) = (r["total_ac"].as_f64().unwrap(), c["total_ac"].as_f64().unwrap());
                worst = worst.max((x - y).abs());
                assert_eq!(x, y, "{name}: total acres");
                assert_eq!(r["dropped"].as_u64(), c["dropped"].as_u64(), "{name}: dropped");
                values += 2;
                println!("  PASS  {name:<44} {} stands", mine.len());
                rings += 1;
            }
            (got, want) => panic!("{name}: {got:?}, the JavaScript said {want:?}"),
        }
    }
    println!("{rings} areas with stands, {stands} stands, {values} values compared, worst difference {worst:e}");
    assert!(rings >= 3);
}

// ------------------------------------------------------- the TEM against the borings

/// The TEM model against the 2025 borings, with the numbers the current app
/// records (its handover file, v36 phase 5): kriging at 20 ft, 13 holes;
/// waste 16.6 Ω·m (IQR 9.9–22.4), native 9.6 (6.7–13.1), bedrock 17.2
/// (11.0–29.4); waste ABOVE 13.8 Ω·m at 70 % balanced accuracy.
#[test]
fn the_tem_against_the_borings_answers_the_recorded_numbers() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let (c, files) = run(&mut h, &pack, r#"{"kind":"temcal"}"#);
    assert_eq!((files, h.gridded()), (45, 1), "every boring's log, the soundings, and one gridding");
    let holes = c["holes"].as_array().unwrap();
    let k = |cls: &str, what: &str| c["classes"][cls][what].as_f64().unwrap();
    let r1 = |v: f64| sbmm_kernels::js_to_fixed(v, 1);
    println!(
        "TEM against the borings: {} holes; waste {:.4} ({:.4}–{:.4}), native {:.4} ({:.4}–{:.4}), bedrock {:.4} ({:.4}–{:.4}); waste {} {:.4} at {:.4}",
        holes.len(), k("waste", "median"), k("waste", "p25"), k("waste", "p75"), k("native", "median"), k("native", "p25"), k("native", "p75"),
        k("bedrock", "median"), k("bedrock", "p25"), k("bedrock", "p75"), c["threshold"]["dir"], c["threshold"]["rho"].as_f64().unwrap(), c["threshold"]["acc"].as_f64().unwrap()
    );
    assert_eq!(holes.len(), 13);
    assert_eq!([r1(k("waste", "median")), r1(k("waste", "p25")), r1(k("waste", "p75"))], [16.6, 9.9, 22.4]);
    assert_eq!([r1(k("native", "median")), r1(k("native", "p25")), r1(k("native", "p75"))], [9.6, 6.7, 13.1]);
    assert_eq!([r1(k("bedrock", "median")), r1(k("bedrock", "p25")), r1(k("bedrock", "p75"))], [17.2, 11.0, 29.4]);
    assert_eq!((c["threshold"]["dir"].as_str(), r1(c["threshold"]["rho"].as_f64().unwrap()), sbmm_kernels::js_round(c["threshold"]["acc"].as_f64().unwrap() * 100.0)), (Some("above"), 13.8, 70.0));
    assert_eq!(c["said"].as_str().unwrap(), "13 borings inside the survey: waste reads above 13.8 Ω·m, native below it — 70 % balanced accuracy · 79 % by depth alone, waste above 21 ft: the resistivity tells waste from native no better than depth does");
    // what the current app leaves out: the same feet parted by depth alone, with no model in it, score higher
    println!("by depth alone: waste {} {} ft at {:.4}", c["by_depth"]["dir"], c["by_depth"]["ft"], c["by_depth"]["acc"].as_f64().unwrap());
    assert!((c["by_depth"]["acc"].as_f64().unwrap() - 0.7902).abs() < 0.0001 && c["by_depth"]["dir"] == "above", "{}", c["by_depth"]);
    assert!(c["note"].as_str().unwrap().contains("interpreted, planning-level"));
    // the holes in the order the source lists them, each read beside its nearest sounding
    let ids: Vec<&str> = holes.iter().map(|x| x["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort_by(|a, b| sbmm_compute::tem::hole_order(a, b));
    assert_eq!(ids, sorted);
    assert!(holes.iter().all(|x| x["sounding"].as_str().is_some_and(|s| !s.is_empty()) && x["sounding_ft"].as_f64().unwrap() < 60.0));
    // asked again, nothing is fetched and nothing gridded again
    let (_, files) = run(&mut h, &pack, r#"{"kind":"temcal"}"#);
    assert_eq!((files, h.gridded()), (0, 1));
}

/// A host over the real pack less some of its chunks.
fn host_without(pack: &PathBuf, gone: impl Fn(&str) -> bool) -> Host {
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap();
    m["chunks"].as_object_mut().expect("the manifest lists its chunks").retain(|k, _| !gone(k));
    Host::new(&m.to_string()).unwrap()
}

/// What the calibration says when it has nothing to read: no model, no logs.
#[test]
fn the_tem_against_the_borings_says_why_it_cannot_be() {
    let Some(pack) = pack() else { return };
    let mut h = host_without(&pack, |k| k == "g/tem");
    assert_eq!(ends(&mut h, &pack, r#"{"kind":"temcal"}"#), Step::Fail("this pack has no TEM soundings".into()));
    let mut h = host_without(&pack, |k| k.starts_with("l/"));
    assert_eq!(ends(&mut h, &pack, r#"{"kind":"temcal"}"#), Step::Fail("this pack has no boring logs to read the model against".into()));
    let mut h = host(&pack);
    assert!(h.start(r#"{"kind":"temcal","method":"spline"}"#).unwrap_err().contains("no such way of gridding"));
}

/// The calibration against the current app's own code (`calibrate()` cut out
/// of js/geophys.js, over js/compute.js's `tem`), value by value: ignored
/// unless `SBMM_JS_REF_TEMCAL` names the output of tests/support/temcal_ref.mjs.
///
/// ```text
/// node v2/crates/sbmm-compute/tests/support/temcal_ref.mjs /tmp/temcal/temcal_ref.json
/// SBMM_JS_REF_TEMCAL=/tmp/temcal/temcal_ref.json cargo test -p sbmm-compute --release --test pack -- --ignored temcal --nocapture
/// ```
#[test]
#[ignore = "needs SBMM_JS_REF_TEMCAL: the output of tests/support/temcal_ref.mjs"]
fn temcal_against_the_current_app() {
    let Some(pack) = pack() else { return };
    let p = std::env::var("SBMM_JS_REF_TEMCAL").expect("set SBMM_JS_REF_TEMCAL");
    let refv: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut h = host(&pack);
    let same = |what: &str, a: &serde_json::Value, b: &serde_json::Value| {
        // a number the same to the bit, or both absent
        match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => assert_eq!(x.to_bits(), y.to_bits(), "{what}: {x} against the current app's {y}"),
            _ => assert!(a.is_null() && b.is_null(), "{what}: {a} against the current app's {b}"),
        }
    };
    for run_ in refv["runs"].as_array().unwrap() {
        let (method, blend) = (run_["method"].as_str().unwrap(), run_["blend"].as_bool().unwrap());
        let (c, _) = run(&mut h, &pack, &format!(r#"{{"kind":"temcal","method":"{method}","blend":{blend}}}"#));
        let (ours, theirs) = (c["holes"].as_array().unwrap(), run_["holes"].as_array().unwrap());
        assert_eq!(ours.len(), theirs.len(), "{method}: holes");
        for (a, b) in ours.iter().zip(theirs) {
            assert_eq!((a["id"].as_str(), a["sounding"].as_str()), (b["id"].as_str(), b["sounding"].as_str()));
            for k in ["native_ft", "rock_ft", "depth_ft", "sounding_ft"] {
                same(&format!("{method} {} {k}", b["id"]), &a[k], &b[k]);
            }
            for cls in sbmm_compute::tem::CLASSES {
                same(&format!("{method} {} {cls}", b["id"]), &a["med"][cls], &b["med"][cls]);
                assert_eq!(a["n"][cls].as_u64().unwrap_or(0), b["n"][cls].as_u64().unwrap_or(0), "{method} {} {cls} feet", b["id"]);
            }
        }
        for cls in sbmm_compute::tem::CLASSES {
            for k in ["median", "p25", "p75", "samples", "holes"] {
                same(&format!("{method} {cls} {k}"), &c["classes"][cls][k], &run_["classes"][cls][k]);
            }
        }
        for k in ["rho", "acc"] {
            same(&format!("{method} threshold {k}"), &c["threshold"][k], &run_["threshold"][k]);
        }
        assert_eq!(c["threshold"]["dir"], run_["threshold"]["dir"]);
        println!("  PASS  temcal {method}{}: {} holes, every number the current app's to the bit", if blend { "" } else { " (no blend)" }, ours.len());
    }
}

/// Contours at an interval through the worker are the current app's kernel over the same ground: the
/// job's window of the survey grid, cut from the whole raster and handed to the kernel as a grid of
/// its own, gives the same lines to the last bit; and a job too large is refused in words.
#[test]
fn contours_at_any_interval_are_the_kernel_s_over_the_same_ground() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    for (b, interval) in [([6371400.0, 2128400.0, 6372000.0, 2128800.0], 10.0), ([6371400.0, 2128400.0, 6371700.0, 2128600.0], 2.0), ([6374500.0, 2129000.0, 6375500.0, 2129600.0], 5.0), ([6370200.0, 2126300.0, 6370600.0, 2126700.0], 2.0)] {
        let (r, files) = run(&mut h, &pack, &serde_json::json!({ "kind": "contours", "interval": interval, "box": b, "over": "a test box" }).to_string());
        let _ = files;
        let name = r["grid_name"].as_str().unwrap();
        let g = support::dem(name);
        let w: Vec<usize> = serde_json::from_value(r["window"].clone()).unwrap();
        let (i0, j0, sw, sh) = (w[0], w[1], w[2], w[3]);
        let z: Vec<f32> = (0..sh).flat_map(|j| (0..sw).map(move |i| (i, j))).map(|(i, j)| g.z[(j0 + j) * g.w + i0 + i]).collect();
        let alone = sbmm_kernels::Grid::whole(g.x0 + i0 as f64 * g.cell, g.y0 + j0 as f64 * g.cell, g.cell, sw, sh, z);
        let k = sbmm_compute::contour::contour_grid(&alone, interval, 0.0, r["stride"].as_u64().unwrap() as usize);
        let lines = r["lines"].as_array().unwrap();
        assert!(!lines.is_empty(), "{b:?}");
        assert_eq!(lines.len(), k.len(), "{name} {b:?} at {interval} ft");
        for (q, l) in lines.iter().enumerate() {
            assert_eq!(l["z"].as_f64().unwrap(), k.levels[q]);
            let pts: Vec<[f64; 2]> = serde_json::from_value(l["pts"].clone()).unwrap();
            assert_eq!(pts, k.line(q), "{name} line {q}");
        }
        assert_eq!(r["stride"].as_u64().unwrap() as usize, sbmm_compute::contour::stride_for(interval, g.cell));
        println!("{name} {b:?} at {interval} ft: {} lines, {} points — {}", lines.len(), r["points"], r["said"]);
    }
    // the whole site at a quarter foot: refused before a tile is fetched, in words
    let id = h.start(r#"{"kind":"contours","interval":0.25,"box":[6366700,2123600,6376400,2132500]}"#).unwrap();
    match h.step(id) {
        Step::Fail(why) => assert!(why.contains("million cells") && why.contains("at most"), "{why}"),
        other => panic!("not refused: {other:?}"),
    }
    assert!(h.start(r#"{"kind":"contours","interval":0.1,"box":[0,0,1,1]}"#).is_err());
}

// ---------------------------------------------------------------- what an answer says of the area itself

/// An area partly off the survey, partly over water, or whose outline crosses itself: each is said, in
/// one form of words, by every job over an area. (The current app gives the volume of what it could
/// read and says nothing; round a bow-tie its card says 0 sq ft and its volume counts both loops.)
#[test]
fn an_area_says_what_part_of_it_was_read_and_what_part_is_water() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let site = support::dem("dem_site");
    let rows = |r: &serde_json::Value| -> Vec<(String, String)> { r["rows"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string())).collect() };
    let has = |r: &serde_json::Value, k: &str| rows(r).into_iter().find(|p| p.0 == k).map(|p| p.1);
    let sq = |x: f64, y: f64, a: f64| vec![[x - a, y - a], [x + a, y - a], [x + a, y + a], [x - a, y + a]];
    // a square across the survey's edge: a place on the 2-ft grid with ground to its east and none for 60 ft to its west
    let (x, y) = (400..site.h as i64 - 400)
        .step_by(37)
        .flat_map(|j| (200..site.w as i64 - 200).map(move |i| (i, j)))
        .find(|&(i, j)| (0..60).all(|k| !site.gz(i + k, j - 30).is_nan() && !site.gz(i + k, j + 30).is_nan() && !site.gz(i + k, j).is_nan()) && (15..45).all(|k| site.gz(i - k, j).is_nan() && site.gz(i - k, j - 30).is_nan() && site.gz(i - k, j + 30).is_nan()))
        .map(|(i, j)| (site.x0 + i as f64 * site.cell, site.y0 + j as f64 * site.cell))
        .expect("an edge of the survey");
    let ring = sq(x, y, 60.0);
    // counted here node by node, off the raster
    let (mut all, mut got) = (0, 0);
    for j in 0..120 {
        for i in 0..120 {
            all += 1;
            got += !site.at(x - 59.5 + i as f64, y - 59.5 + j as f64).is_nan() as usize;
        }
    }
    let share = (got as f64 / all as f64 * 100.0).round();
    let (v, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": ring }).to_string());
    let (p, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "pad", "ring": ring }).to_string());
    for r in [&v, &p] {
        let said = has(r, "Counted over").unwrap_or_else(|| panic!("{:?}", rows(r)));
        let pc: f64 = said.split(' ').next().unwrap().parse().unwrap();
        assert!((pc - share).abs() <= 1.0 && said.ends_with(" % of the area: no surveyed ground on the rest"), "{said} against {share} %");
    }
    assert!(has(&p, "Slopes").is_some_and(|s| s.starts_with("run off the surveyed ground")), "{:?}", rows(&p));
    println!("across the survey's edge: {} | {}", has(&v, "Counted over").unwrap(), has(&p, "Slopes").unwrap());
    // over the impoundment: water, and all of it read
    let (w, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": sq(6_372_600.0, 2_127_750.0, 40.0) }).to_string());
    assert_eq!((has(&w, "Water").as_deref(), has(&w, "Counted over")), (Some("100 % of the area: the lidar has its surface, not its bed"), None), "{:?}", rows(&w));
    // a whole dry area says neither
    let (d, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "volume", "ring": sq(6_371_400.0, 2_129_100.0, 50.0) }).to_string());
    assert!(has(&d, "Water").is_none() && has(&d, "Counted over").is_none(), "{:?}", rows(&d));
    // the canopy model stops at the mine area: an area half out of it is answered for the half in it
    let chm = support::dem("dem_abp");
    let (cy, cx) = (chm.y0 + chm.h as f64 * 0.5, chm.x0);
    if let Step::Done(s) = ends(&mut h, &pack, &serde_json::json!({ "kind": "stands", "ring": sq(cx, cy, 400.0) }).to_string()) {
        let said = s["said"].as_str().unwrap();
        assert!(said.contains("counted over") && said.contains("no canopy model on the rest"), "{said}");
        println!("stands across the model's edge: {said}");
    } else {
        panic!("no stands beside the model's west edge");
    }
    // a bow-tie is refused by every one of them, with where it crosses
    let tie = [[6_371_300.0, 2_129_000.0], [6_371_500.0, 2_129_200.0], [6_371_500.0, 2_129_000.0], [6_371_300.0, 2_129_200.0]];
    for kind in ["volume", "pad", "stands"] {
        assert_eq!(ends(&mut h, &pack, &serde_json::json!({ "kind": kind, "ring": tie }).to_string()), Step::Fail("Its outline crosses itself at E 6,371,400, N 2,129,100: what it encloses is not one area.".into()), "{kind}");
    }
}

/// A pad whose slopes run on past where the current app guesses they reach: the raster grows until they
/// have met the ground, and the cut and fill are all of it.
#[test]
fn a_pad_s_raster_grows_until_its_slopes_have_met_the_ground() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    // a narrow pad across the hillside above the pit, well over its lower edge: the ground falls away beyond it
    let mut worst: Option<(f64, String)> = None;
    for (cx, cy) in [(6_371_400.0, 2_129_100.0), (6_371_900.0, 2_129_700.0), (6_372_300.0, 2_129_500.0), (6_370_900.0, 2_128_300.0), (6_371_744.0, 2_128_677.0)] {
        for z in [20.0, -20.0] {
            let half = 60.0;
            let ring = [[cx - half, cy - half], [cx + half, cy - half], [cx + half, cy + half], [cx - half, cy + half]];
            let (m, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "pad", "ring": ring }).to_string());
            let at = m["rim"]["mean"].as_f64().unwrap() + z;
            let (p, _) = run(&mut h, &pack, &serde_json::json!({ "kind": "pad", "ring": ring, "z": at }).to_string());
            assert!(p["cut_short"].as_u64() == Some(0) || p["rows"].as_array().unwrap().iter().any(|r| r[1].as_str().unwrap().contains("not followed further")), "{}", p["rows"]);
            // the current app's own job for it, over the same ground
            let v1 = v1_pad(&ring, at, m["rim"].clone());
            let ours = p["cut_yd3"].as_f64().unwrap() + p["fill_yd3"].as_f64().unwrap();
            let theirs = (v1.cut + v1.fill) / 27.0;
            println!("pad at {cx},{cy} {z:+} ft: {ours:.0} cu yd moved, {theirs:.0} in the current app, {} of its edge nodes off the ground; {} sq ft disturbed in {} daylight lines", v1.cut_short, p["disturbed_ft2"], p["daylight"].as_array().unwrap().len());
            if v1.cut_short == 0 {
                assert!((ours - theirs).abs() < 0.02 * theirs, "where its guess was far enough the two agree: {ours} and {theirs}");
            } else if worst.as_ref().is_none_or(|w| ours / theirs > w.0) {
                worst = Some((ours / theirs, format!("{ours:.0} against {theirs:.0} at {cx},{cy}")));
            }
        }
    }
    let (ratio, what) = worst.expect("one of these is cut off in the current app");
    println!("worst: {what}");
    assert!(ratio > 1.0, "{what}");
}

/// `js/design.js` `apronFor` and `jobFor` as they are: the raster the current app works a level pad on.
fn v1_pad(ring: &[[f64; 2]], z: f64, rim: serde_json::Value) -> sbmm_kernels::design::DesignResult {
    use sbmm_kernels::design::{design, DesignJob, PadKind, PadSide};
    let b = ring.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let (lo, hi) = (rim["lo"].as_f64().unwrap(), rim["hi"].as_f64().unwrap());
    let ap = (((hi - z).abs().max((lo - z).abs()).max(5.0) + 10.0) * 3.0 * 1.35).clamp(40.0, 2500.0);
    let (x0, y0, x1, y1) = (b[0] - ap, b[1] - ap, b[2] + ap, b[3] + ap);
    let mut c = 1.0;
    while ((x1 - x0) / c + 1.0) * ((y1 - y0) / c + 1.0) > 260000.0 {
        c *= 2.0;
    }
    design(&DesignJob {
        poly: ring.to_vec(), kind: PadKind::Pad, pad_z: z, grade_pct: 0.0, grade_dir_deg: 0.0, anchor_x: 0.0, anchor_y: 0.0, ratio: 3.0, side: PadSide::Out,
        x0, y0, cell: c, nx: ((x1 - x0) / c).floor() as usize + 1, ny: ((y1 - y0) / c).floor() as usize + 1, grids: support::stack(), contour_interval: 0.0,
    })
}

/// Sections close at the line's end. The current app's stations stop at the last whole interval, and what
/// lies past it has no volume: on a 140-ft line cut every 100 ft, 40 ft of it.
#[test]
fn sections_close_at_the_line_s_end_and_stand_beside_the_whole_corridor() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let job = |len: f64, every: f64| serde_json::json!({ "kind": "sections", "align": [[6_370_000.0, 2_126_140.0], [6_370_000.0 + len, 2_126_140.0]], "interval": every }).to_string();
    let f = |v: &serde_json::Value, k: &str| v[k].as_f64().unwrap();
    let (a, _) = run(&mut h, &pack, &job(140.0, 100.0));
    let st = a["stations"].as_array().unwrap();
    assert_eq!(st.iter().map(|s| f(s, "sta")).collect::<Vec<_>>(), [0.0, 100.0, 140.0]);
    assert!((f(&st[2], "x") - 6_370_140.0).abs() < 1e-6 && st[2]["ground"].as_array().unwrap().len() == 101 && a["rows"][0][1].as_str().unwrap().ends_with("every 100.0 ft and at its end"), "{}", a["rows"][0][1]);
    // by hand, off the stations' own end areas
    let by_hand = |upto: usize| (1..upto).map(|k| (f(&st[k - 1], "cut_ft2") + f(&st[k], "cut_ft2")) / 2.0 * (f(&st[k], "sta") - f(&st[k - 1], "sta"))).sum::<f64>() / 27.0;
    assert!((f(&a, "cut_yd3") - by_hand(3)).abs() < 0.05, "{} against {}", a["cut_yd3"], by_hand(3));
    assert!(by_hand(3) > by_hand(2) * 1.05, "what lies past the last whole interval counts");
    println!("sections over 140 ft every 100: {:.1} cu yd cut, {:.1} without the closing station (the current app's), {:.1} over the corridor", f(&a, "cut_yd3"), by_hand(2), f(&a, "corridor_cut_yd3"));
    // cut close together the end areas come to the corridor's own number
    let (b, _) = run(&mut h, &pack, &job(140.0, 5.0));
    assert!((f(&b, "corridor_cut_yd3") - f(&a, "corridor_cut_yd3")).abs() < 1e-9, "the corridor does not turn on the stations");
    println!("  every 5 ft: {:.1} against the corridor's {:.1}", f(&b, "cut_yd3"), f(&b, "corridor_cut_yd3"));
    assert!((f(&b, "cut_yd3") / f(&b, "corridor_cut_yd3") - 1.0).abs() < 0.03);
    assert!(b["rows"].as_array().unwrap().iter().any(|r| r[0] == "The whole corridor, cell by cell"));
    // a line whose last station is its end gets no second one
    let (c, _) = run(&mut h, &pack, &job(300.0, 100.0));
    assert_eq!(c["stations"].as_array().unwrap().len(), 4);
}
