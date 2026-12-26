//! Pads that fall, volumes and sections against a design asked for by name,
//! and EA's other surfaces, through the host and off the REAL pack on disk
//! (see `pack.rs`; with no pack built these say so and pass) — and, ignored
//! unless `SBMM_JS_REF_EARTHWORKS` names the output of
//! `tests/support/earthworks_ref.mjs`, against the current app's own code:
//!
//! ```text
//! node v2/crates/sbmm-compute/tests/support/earthworks_ref.mjs /tmp/earthworks_ref.json
//! SBMM_JS_REF_EARTHWORKS=/tmp/earthworks_ref.json cargo test --release -p sbmm-compute --test earthworks -- --ignored --nocapture
//! ```

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use base64::Engine as _;
use sbmm_compute::{Host, Step};
use sbmm_core::surface::{Listed, Surface, INDEX};
use sbmm_kernels::{elev_of, point_in_poly};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn pack() -> Option<PathBuf> {
    let p = support::repo().join("v2/pack/http");
    if p.join("boot.bin").exists() {
        Some(p)
    } else {
        eprintln!("no pack at {}: build it (cargo run --release -p sbmm-pack -- .. pack <date>) to run this", p.display());
        None
    }
}

fn manifest(pack: &Path) -> String {
    let boot = std::fs::read(pack.join("boot.bin")).unwrap();
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    String::from_utf8(entries.iter().find(|e| e.0 == "manifest").expect("the bundle opens with the manifest").1.to_vec()).unwrap()
}

fn host(pack: &Path) -> Host {
    Host::new(&manifest(pack)).unwrap()
}

fn chunk(pack: &Path, key: &str) -> Vec<u8> {
    let m = sbmm_core::pack::Manifest::from_json(&manifest(pack)).unwrap();
    std::fs::read(pack.join(format!("{}.bin", m.chunks[key].1))).unwrap()
}

/// A job stepped to its end, whatever that is: the files it asks for are read off the disk, and the names of them kept.
fn ends(h: &mut Host, pack: &Path, job: &Value) -> (Step, Vec<String>) {
    let id = h.start(&job.to_string()).unwrap_or_else(|why| panic!("{job}: {why}"));
    let mut files = Vec::new();
    for _ in 0..10_000 {
        match h.step(id) {
            Step::Need(names) => {
                for n in names {
                    h.put(&n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap();
                    files.push(n);
                }
            }
            Step::More => {}
            end => {
                h.end(id);
                return (end, files);
            }
        }
    }
    panic!("{job}: never finished");
}

fn run(h: &mut Host, pack: &Path, job: &Value) -> Value {
    match ends(h, pack, job).0 {
        Step::Done(v) => v,
        other => panic!("{job}: {other:?}"),
    }
}

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_else(|| panic!("no {k} in {v}"))
}
fn row<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v["rows"].as_array().unwrap().iter().find(|r| r[0] == k).map(|r| r[1].as_str().unwrap())
}
fn sq(x: f64, y: f64, a: f64) -> Vec<[f64; 2]> {
    vec![[x - a, y - a], [x + a, y - a], [x + a, y + a], [x - a, y + a]]
}
/// The bench north-west of the pit, where the pad's own tests are.
fn bench() -> Vec<[f64; 2]> {
    sq(6_371_400.0, 2_129_100.0, 100.0)
}
fn lot13() -> Vec<[f64; 2]> {
    let gis = support::read_json("data/design_gis.json");
    let lot = gis["features"].as_array().unwrap().iter().find(|f| f["properties"]["layer"] == "exc" && f["properties"]["area"] == "Lot 13").expect("Lot 13's limit");
    support::pts2(&lot["geometry"]["coordinates"][0])
}

/// The pack carries every surface the manifest has, node for node, and says which of them is a design to dig to.
#[test]
fn every_surface_of_the_manifest_is_in_the_pack_node_for_node() {
    let Some(pack) = pack() else { return };
    // (the last of them is no design's: the bottom of the waste, which the pack works out and `sbmm-pack --verify` holds to its points)
    let (ours, listed): (Vec<Listed>, Vec<Listed>) = serde_json::from_slice::<Vec<Listed>>(&chunk(&pack, INDEX)).unwrap().into_iter().partition(|l| l.ours);
    assert_eq!(ours.iter().map(|l| (l.id.as_str(), l.asked, l.check)).collect::<Vec<_>>(), [("waste_bottom", true, false)]);
    let m = support::read_json("data/design/surfaces.json");
    let ids: Vec<&str> = m["surfaces"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(listed.len(), 4);
    assert!(ids.iter().all(|id| listed.iter().any(|l| l.id == *id)), "{ids:?}");
    for l in &listed {
        let bytes = chunk(&pack, &l.chunk);
        let (s, src) = (Surface::decode(&bytes).unwrap(), support::surface(&l.id));
        assert_eq!((s.x0, s.y0, s.cell, s.w, s.h, s.zstep), (src.x0, src.y0, src.cell, src.w, src.h, src.zstep), "{}", l.id);
        let mut have = 0usize;
        for j in 0..s.h {
            for i in 0..s.w {
                let (a, b) = (s.z(i, j), src.z[j * s.w + i]);
                assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()), "{} at {i},{j}: {a} against {b}", l.id);
                have += !a.is_nan() as usize;
            }
        }
        println!("{}: {} x {}, {have} heights in {} bytes · asked {} check {} · {}", l.id, s.w, s.h, bytes.len(), l.asked, l.check, l.said());
    }
    // only the excavation is compared with whatever lies on it; only the two surveys are checks
    assert_eq!(listed.iter().filter(|l| !l.asked).map(|l| l.id.as_str()).collect::<Vec<_>>(), ["res_excbottom"]);
    assert_eq!(listed.iter().filter(|l| l.check).map(|l| l.id.as_str()).collect::<Vec<_>>(), ["eg_ea", "borrow_eg"]);
}

/// Against the bottom of the waste an area's volume is what lies over it: all of it to be dug, none of it EA's, and as
/// much as the surface's own nodes under the ground say.
#[test]
fn an_area_against_the_bottom_of_the_waste_is_the_waste_inside_it() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let ring = sq(6_371_500.0, 2_127_450.0, 150.0);
    let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": ring, "base": "design", "against": { "surface": "waste_bottom" } }));
    let s = Surface::decode(&chunk(&pack, "g/surf_waste_bottom")).unwrap();
    let (mut over, mut n) = (0.0, 0);
    for j in 0..s.h {
        for i in 0..s.w {
            let (x, y, z) = (s.x0 + i as f64 * s.cell, s.y0 + j as f64 * s.cell, s.z(i, j) as f64);
            if !z.is_nan() && point_in_poly(x, y, &ring) {
                over += elev_of(support::stack(), x, y) - z;
                n += 1;
            }
        }
    }
    let yd = over / n as f64 * f(&v, "area_ft2") / 27.0;
    println!("over it {:.0} yd3, under it {:.1}; by {n} nodes {yd:.0}; {} {}", f(&v, "fill_yd3"), f(&v, "cut_yd3"), v["rows"], v["note"]);
    assert!((f(&v, "fill_yd3") / yd - 1.0).abs() < 0.01 && f(&v, "cut_yd3") < 1.0 && yd > 5000.0);
    let thick = |k: &str| row(&v, k).and_then(|t| t.strip_suffix(" ft")?.parse::<f64>().ok()).unwrap_or(0.0);
    assert!(row(&v, "Waste").is_some_and(|t| t.contains("cu yd")) && thick("Thickest") > thick("Mean thickness") && (thick("Mean thickness") - over / n as f64).abs() < 0.11 && !v["rows"].to_string().contains("ut to"), "{}", v["rows"]);
    let base = row(&v, "Base").unwrap_or("");
    assert!(base.contains("bottom of waste") && !base.contains("EA"), "{base}");
    assert!(v["note"].as_str().unwrap().contains("interpolated"), "{}", v["note"]);
}

/// An area that asks for nothing by name fetches the excavation's heights where it lies on it and no other surface's:
/// the existing ground's are five megabytes.
#[test]
fn a_surface_nobody_asked_for_is_not_fetched() {
    let Some(pack) = pack() else { return };
    let m = sbmm_core::pack::Manifest::from_json(&manifest(&pack)).unwrap();
    let file = |k: &str| m.chunks[k].1.clone();
    let mut h = host(&pack);
    let (_, files) = ends(&mut h, &pack, &json!({ "kind": "volume", "ring": lot13() }));
    assert!(files.contains(&file("g/surf_res_excbottom")));
    for k in ["g/surf_eg_ea", "g/surf_borrow_eg", "g/surf_res_finish", "g/surf_waste_bottom"] {
        assert!(!files.contains(&file(k)), "{k}");
    }
    let (_, files) = ends(&mut h, &pack, &json!({ "kind": "sections", "align": [[6_371_300.0, 2_129_100.0], [6_371_500.0, 2_129_100.0]] }));
    assert!(!files.contains(&file("g/surf_eg_ea")), "a section over the TIN's box draws the ground alone unless it is asked");
}

/// A pad that falls: its plane is where its words say, its slopes start from the plane's own edge, and Balance moves it
/// bodily — the fall stays, the cut comes to the fill.
#[test]
fn a_pad_that_falls_is_where_it_says_and_balances() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let p = run(&mut h, &pack, &json!({ "kind": "pad", "ring": bench(), "z": 1383, "grade_pct": 3, "grade_dir": 135, "ratio": 2 }));
    // 3 % over the diagonal, 141.42 ft either side of the middle
    let half = 100.0 * std::f64::consts::SQRT_2 * 0.03;
    assert_eq!((row(&p, "Pad at"), row(&p, "Falls")), (Some("1,383.0 ft at its middle"), Some("3 % towards 135°")));
    assert_eq!(row(&p, "Its edge").unwrap(), format!("{} down to {}", sbmm_core::work::elev_text(1383.0 + half), sbmm_core::work::elev_text(1383.0 - half)));
    assert!(row(&run(&mut h, &pack, &json!({ "kind": "pad", "ring": bench() })), "Its edge").is_none(), "a level pad has one elevation");
    // its contours are those of what was graded: every point of them is on the pad, on its slopes, or the next one past the line where they meet the ground
    let c = run(&mut h, &pack, &json!({ "kind": "pad", "ring": bench(), "z": 1383, "grade_pct": 3, "grade_dir": 135, "ratio": 2, "contours": 1 }));
    let daylight: Vec<Vec<[f64; 2]>> = c["daylight"].as_array().unwrap().iter().map(|l| support::pts2(l)).collect();
    let near = |p: &[f64; 2]| daylight.iter().any(|l| l.iter().any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 12.0));
    let (mut on, mut off) = (0, 0);
    for p in c["contours"].as_array().unwrap().iter().flat_map(|l| support::pts2(&l["pts"])) {
        if point_in_poly(p[0], p[1], &bench()) || daylight.iter().any(|l| point_in_poly(p[0], p[1], l)) || near(&p) { on += 1 } else { off += 1 }
    }
    println!("  its contours: {on} points on it, {off} off it");
    assert!(on > 200 && off * 50 < on);
    let b = run(&mut h, &pack, &json!({ "kind": "pad", "ring": bench(), "grade_pct": 3, "grade_dir": 135, "ratio": 2, "balance": true }));
    assert!(b["balanced"] == true && f(&b, "net_yd3").abs() <= 0.01 * f(&b, "cut_yd3"), "{} cut, {} fill at {}", b["cut_yd3"], b["fill_yd3"], b["z"]);
    assert!(row(&b, "Falls") == Some("3 % towards 135°"));
    // the plane itself, by a volume against it over a small place far from its edge: the ground's mean less the plane's there
    let (x, y) = (6_371_440.0, 2_129_070.0);
    let small = sq(x, y, 5.0);
    let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": small, "base": "design", "against": { "name": "Bench", "pad": { "ring": bench(), "z": 1383, "grade_pct": 3, "grade_dir": 135, "ratio": 2 } } }));
    let d = std::f64::consts::FRAC_1_SQRT_2;
    let plane = 1383.0 - ((x - 6_371_400.0) * d - (y - 2_129_100.0) * d) * 0.03;
    let (mut sum, mut n) = (0.0, 0);
    for j in 0..100 {
        for i in 0..100 {
            sum += elev_of(support::stack(), x - 4.95 + i as f64 * 0.1, y - 4.95 + j as f64 * 0.1);
            n += 1;
        }
    }
    let want = (sum / n as f64 - plane) * 100.0 / 27.0;
    assert!((f(&v, "net_yd3") - want).abs() < 0.02 * want.abs().max(1.0), "{} against {want}", v["net_yd3"]);
    println!("a pad falling 3 % to 135°: {} | {} | balanced {}", row(&p, "Pad at").unwrap(), row(&p, "Its edge").unwrap(), row(&b, "Pad at").unwrap());
}

/// A volume against a pad IS the pad's own cut and fill: over an area that holds all of what it disturbs the two jobs
/// come to the same, each on places of its own; and over the pad's own footprint, what the pad's raster says inside it.
#[test]
fn a_volume_against_a_pad_is_the_pad_s_own_cut_and_fill() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    for (name, pad, wide) in [
        ("level", json!({ "ring": bench(), "z": 1382.71, "ratio": 3 }), 260.0),
        ("falling", json!({ "ring": bench(), "z": 1382.71, "ratio": 3, "grade_pct": 4.5, "grade_dir": 55 }), 330.0),
        ("high and steep", json!({ "ring": bench(), "z": 1392, "ratio": 1.5, "grade_pct": 2, "grade_dir": 300 }), 330.0),
        ("on the 2-ft ground", json!({ "ring": sq(6_373_500.0, 2_129_300.0, 80.0), "z": 1412.61, "ratio": 3, "grade_pct": 1.5, "grade_dir": 120 }), 700.0),
    ] {
        let ring = support::pts2(&pad["ring"]);
        let (cx, cy) = (ring.iter().map(|p| p[0]).sum::<f64>() / 4.0, ring.iter().map(|p| p[1]).sum::<f64>() / 4.0);
        let mut job = pad.clone();
        job["kind"] = "pad".into();
        let own = run(&mut h, &pack, &job);
        // (everything the pad disturbs is inside the area)
        let far = own["daylight"].as_array().unwrap().iter().flat_map(|l| l.as_array().unwrap()).map(|p| (p[0].as_f64().unwrap() - cx).abs().max((p[1].as_f64().unwrap() - cy).abs())).fold(0.0, f64::max);
        assert!(far < wide && f(&own, "cut_short") == 0.0 && f(&own, "off_survey") == 0.0, "{name}: out to {far}");
        let against = json!({ "name": "Bench", "pad": pad });
        let all = run(&mut h, &pack, &json!({ "kind": "volume", "ring": sq(cx, cy, wide), "base": "design", "against": against }));
        let near = |a: f64, b: f64, pc: f64| (a - b).abs() <= pc / 100.0 * b.abs().max(20.0);
        println!("{name}: the pad {:.1} cut, {:.1} fill; a volume against it over all it disturbs {:.1}, {:.1} (every {} ft)", f(&own, "cut_yd3"), f(&own, "fill_yd3"), f(&all, "fill_yd3"), f(&all, "cut_yd3"), all["step"]);
        assert!(near(f(&all, "fill_yd3"), f(&own, "cut_yd3"), 0.5) && near(f(&all, "cut_yd3"), f(&own, "fill_yd3"), 0.5));
        // over its own footprint: no slopes, a plane against the ground, counted here straight off the rasters
        let inside = run(&mut h, &pack, &json!({ "kind": "volume", "ring": ring, "base": "design", "against": against }));
        let (z, g, b) = (f(&pad, "z"), pad["grade_pct"].as_f64().unwrap_or(0.0) / 100.0, pad["grade_dir"].as_f64().unwrap_or(0.0).to_radians());
        let (mut cut, mut fill) = (0.0, 0.0);
        let half = (ring[1][0] - ring[0][0]) / 2.0;
        let n = (half * 4.0) as usize;
        for j in 0..n {
            for i in 0..n {
                let (x, y) = (cx - half + (i as f64 + 0.5) * 0.5, cy - half + (j as f64 + 0.5) * 0.5);
                let v = elev_of(support::stack(), x, y) - (z - ((x - cx) * b.sin() + (y - cy) * b.cos()) * g);
                if v > 0.0 { cut += v * 0.25 / 27.0 } else { fill -= v * 0.25 / 27.0 }
            }
        }
        assert!(near(f(&inside, "fill_yd3"), cut, 0.1) && near(f(&inside, "cut_yd3"), fill, 0.1), "{name}: {} {} against {cut} {fill}", inside["fill_yd3"], inside["cut_yd3"]);
        assert_eq!(inside["base"]["mode"], "design");
        assert!(row(&inside, "Cut to the pad on Bench").is_some() && row(&inside, "Base").unwrap().starts_with("pad on Bench at "), "{}", inside["rows"]);
    }
}

/// What a comparison carries beside its numbers: the range with its edge moved, the map the way the isopach is said, and
/// a refusal in words where there is nothing to compare.
#[test]
fn a_volume_against_a_design_has_its_range_its_map_and_its_refusals() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let pad = json!({ "name": "Bench", "pad": { "ring": bench(), "z": 1382.71, "ratio": 3 } });
    let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": bench(), "base": "design", "against": pad, "range": true, "map": true }));
    let g = &v["range"];
    assert_eq!((g["row"][0].as_str(), g["bases"].is_null()), (Some("Range, cut"), true), "{g}");
    let edge: Vec<f64> = g["edge"].as_array().unwrap().iter().map(|e| f(e, "fill_yd3")).collect();
    assert!(edge.windows(2).all(|w| w[1] >= w[0]) && f(g, "low_yd3") < f(&v, "fill_yd3") && f(g, "high_yd3") > f(&v, "fill_yd3"), "{g}");
    // the map: design less ground, the middle of each cell a place that was compared
    let m = &v["map"];
    let vals: sbmm_core::catalog::Values = serde_json::from_value(m["values"].clone()).unwrap();
    let cells: Vec<f32> = base64::engine::general_purpose::STANDARD.decode(m["cells"].as_str().unwrap()).unwrap().chunks(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert_eq!((vals.unit.as_str(), cells.len()), ("ft, design less ground", (vals.size[0] * vals.size[1]) as usize));
    let step = (vals.rect[2] - vals.rect[0]) / vals.size[0] as f64;
    let mut seen = 0;
    for (k, c) in cells.iter().enumerate().filter(|c| !c.1.is_nan()).step_by(97) {
        let (i, r) = (k % vals.size[0] as usize, k / vals.size[0] as usize);
        let (x, y) = (vals.rect[0] + (i as f64 + 0.5) * step, vals.rect[3] - (r as f64 + 0.5) * step);
        assert!(point_in_poly(x, y, &bench()));
        assert!((*c as f64 - (1382.71 - elev_of(support::stack(), x, y))).abs() < 0.001, "{c} at {x},{y}");
        seen += 1;
    }
    assert!(seen > 100);
    // away from it nothing changes; a pad with no elevation, a surface nobody has, and nothing at all are refused
    let off = json!({ "kind": "volume", "ring": sq(6_372_000.0, 2_129_900.0, 40.0), "base": "design", "against": pad });
    assert_eq!(ends(&mut h, &pack, &off).0, Step::Fail("the pad on Bench changes no ground inside this area".into()));
    let none = json!({ "kind": "volume", "ring": bench(), "base": "design", "against": { "surface": "borrow_eg" } });
    assert_eq!(ends(&mut h, &pack, &none).0, Step::Fail("the borrow area existing ground has no heights there".into()));
    let odd = json!({ "kind": "volume", "ring": bench(), "base": "design", "against": { "surface": "repo_fg" } });
    assert_eq!(ends(&mut h, &pack, &odd).0, Step::Fail("this pack has no surface called repo_fg".into()));
    for bad in [json!({ "pad": { "ring": bench() } }), json!({}), json!({ "heights": "AAAA" })] {
        assert!(h.start(&json!({ "kind": "volume", "ring": bench(), "base": "design", "against": bad }).to_string()).is_err(), "{bad}");
    }
    // heights handed over with the job are a surface like the pack's: a level floor half a foot under a flat step
    let s = Surface { x0: 6_371_390.0, y0: 2_129_090.0, cell: 1.0, w: 41, h: 41, zmin: 1380.0, zstep: 0.02, v: vec![1; 41 * 41] };
    let given = json!({ "heights": base64::engine::general_purpose::STANDARD.encode(s.encode()), "name": "test floor", "note": "a level floor" });
    let q = run(&mut h, &pack, &json!({ "kind": "volume", "ring": sq(6_371_410.0, 2_129_110.0, 15.0), "base": "design", "against": given }));
    let mean = f(&q, "net_yd3") * 27.0 / f(&q, "area_ft2");
    let ground = (0..900).map(|k| elev_of(support::stack(), 6_371_395.5 + (k % 30) as f64, 2_129_095.5 + (k / 30) as f64)).sum::<f64>() / 900.0;
    assert!((mean - (ground - 1380.0)).abs() < 0.05 && row(&q, "Base") == Some("test floor") && q["note"].as_str().unwrap().contains("a level floor"), "{mean} against {}", ground - 1380.0);
}

/// EA's surfaces as bases. The excavation asked for by name is the number the card says unasked, to the last figure; the
/// finished grade is the ground; its two surveys are checks, and say how far apart they stand and nothing about digging.
#[test]
fn ea_s_surfaces_are_bases_and_the_checks_say_so() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let lot = lot13();
    let unasked = run(&mut h, &pack, &json!({ "kind": "volume", "ring": lot }));
    let asked = run(&mut h, &pack, &json!({ "kind": "volume", "ring": lot, "base": "design", "against": { "surface": "res_excbottom" } }));
    assert_eq!((f(&asked, "fill_yd3"), f(&asked, "cut_yd3")), (f(&unasked["design"][0], "cut_yd3"), f(&unasked["design"][0], "fill_yd3")));
    assert!((f(&asked, "fill_yd3") - 846.4).abs() < 0.05);
    assert_eq!((asked["design"].as_array().unwrap().len(), row(&asked, "Net"), row(&asked, "Base")), (1, Some("850 cu yd to haul off"), Some("EA: residential excavation bottom")));
    let finish = run(&mut h, &pack, &json!({ "kind": "volume", "ring": lot, "base": "design", "against": { "surface": "res_finish" } }));
    assert_eq!((f(&finish, "fill_yd3"), f(&finish, "cut_yd3")), (0.0, 0.0), "the finished grade is the ground: nothing, where the current app's volume has 1.7 and 1.8");
    assert_eq!(row(&finish, "Net"), Some("none: it is the ground as it stands"));
    // a comparison named is the answer: the excavation, which an area against its own edge says unasked, is not said beside it
    assert!(row(&unasked, "Cut to the residential excavation bottom") == Some("850 cu yd over 22,848 sq ft") && !finish["rows"].to_string().contains("excavation"));
    let tin = run(&mut h, &pack, &json!({ "kind": "volume", "ring": bench(), "base": "design", "against": { "surface": "eg_ea" } }));
    println!("EA's TIN under the bench: {}", tin["rows"]);
    assert!(row(&tin, "Lidar standing above it").is_some() && row(&tin, "On the whole").is_some());
    assert!(!tin["rows"].to_string().contains("Cut") && !tin["rows"].to_string().contains("haul"), "{}", tin["rows"]);
    assert!(tin["note"].as_str().unwrap().starts_with("one survey of the ground against another: a check, not a quantity"));
    let mean = (f(&tin, "fill_yd3") - f(&tin, "cut_yd3")) * 27.0 / f(&tin, "area_ft2");
    assert!(mean.abs() < 0.1, "the two surveys agree there: {mean} ft");
}

/// Sections against a pad, and against a surface asked for: their end areas come to the pad's own cut and fill over the
/// same corridor, and the ground beside the pad, which the pad does not touch, adds nothing.
#[test]
fn sections_are_drawn_against_a_pad_or_a_surface_asked_for() {
    let Some(pack) = pack() else { return };
    let mut h = host(&pack);
    let line = [[6_371_250.0, 2_129_100.0], [6_371_550.0, 2_129_100.0]];
    let pad = json!({ "name": "Bench", "pad": { "ring": bench(), "z": 1383, "ratio": 3, "grade_pct": 2, "grade_dir": 90 } });
    let bare = run(&mut h, &pack, &json!({ "kind": "sections", "align": line, "interval": 10, "width": 400, "against": "none" }));
    assert!(bare["against"].is_null() && bare["words"].is_null());
    let s = run(&mut h, &pack, &json!({ "kind": "sections", "align": line, "interval": 10, "width": 400, "against": pad }));
    assert_eq!((s["against"].as_str(), s["words"].to_string().as_str()), (Some("Pad on Bench"), r#"["cut","fill"]"#));
    // the corridor by cells against a volume over the same rectangle
    let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": [[6_371_250.0, 2_128_900.0], [6_371_550.0, 2_128_900.0], [6_371_550.0, 2_129_300.0], [6_371_250.0, 2_129_300.0]], "base": "design", "against": pad }));
    println!("sections across the pad every 10 ft: {:.1} cut, {:.1} fill; the corridor {:.1}, {:.1}; a volume over it {:.1}, {:.1}", f(&s, "cut_yd3"), f(&s, "fill_yd3"), f(&s, "corridor_cut_yd3"), f(&s, "corridor_fill_yd3"), f(&v, "fill_yd3"), f(&v, "cut_yd3"));
    let near = |a: f64, b: f64, pc: f64| (a - b).abs() <= pc / 100.0 * b;
    assert!(near(f(&s, "corridor_cut_yd3"), f(&v, "fill_yd3"), 1.0) && near(f(&s, "corridor_fill_yd3"), f(&v, "cut_yd3"), 1.0));
    assert!(near(f(&s, "cut_yd3"), f(&v, "fill_yd3"), 4.0) && near(f(&s, "fill_yd3"), f(&v, "cut_yd3"), 4.0));
    // on the pad the design is the plane; far beside it, where the pad is the ground, it is not drawn
    let mid = &s["stations"][15];
    assert_eq!(f(mid, "x"), 6_371_400.0);
    let d = mid["design"].as_array().unwrap();
    assert!((d[100].as_f64().unwrap() - 1383.0).abs() < 0.006, "2 % towards the east, at its middle: {}", d[100]);
    assert!((s["stations"][20]["design"][100].as_f64().unwrap() - 1382.0).abs() < 0.006, "and a foot lower fifty feet on");
    assert!(d[0].is_null() && d[200].is_null() && mid["ground"][0].is_number());
    // a pad the line does not come near, and the ground alone, and a survey of EA's: each is said for what it is
    let away = run(&mut h, &pack, &json!({ "kind": "sections", "align": [[6_372_000.0, 2_129_900.0], [6_372_100.0, 2_129_900.0]], "width": 100, "against": pad }));
    assert_eq!(row(&away, "Against"), Some("the pad on Bench changes no ground under these sections"));
    let residence = [[6_370_000.0, 2_126_140.0], [6_370_300.0, 2_126_140.0]];
    let none = run(&mut h, &pack, &json!({ "kind": "sections", "align": residence, "against": "none" }));
    assert!(none["against"].is_null() && none["stations"][0].get("design").is_none());
    let asked = run(&mut h, &pack, &json!({ "kind": "sections", "align": residence, "against": { "surface": "res_excbottom" } }));
    let unasked = run(&mut h, &pack, &json!({ "kind": "sections", "align": residence }));
    assert_eq!((&asked["rows"], &asked["stations"]), (&unasked["rows"], &unasked["stations"]));
    let tin = run(&mut h, &pack, &json!({ "kind": "sections", "align": line, "against": { "surface": "eg_ea" } }));
    assert!(tin["words"].to_string() == r#"["above","below"]"# && tin["rows"][2][0] == "Lidar above the existing ground (Civil 3D TIN)", "{}", tin["rows"]);
}

// ------------------------------------------------------------ the current app's own code

fn reference() -> Value {
    let p = std::env::var("SBMM_JS_REF_EARTHWORKS").expect("set SBMM_JS_REF_EARTHWORKS");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// Sloped pads and their balance through the job are js/design.js's: its raster, its cut and fill, its balanced elevation.
/// The current app's plane RISES towards an angle counted from east; the job's falls towards a bearing.
#[test]
#[ignore = "needs SBMM_JS_REF_EARTHWORKS: the output of tests/support/earthworks_ref.mjs"]
fn a_sloped_pad_through_the_job_is_the_current_app_s() {
    let Some(pack) = pack() else { return };
    let refs = reference();
    let mut h = host(&pack);
    let (mut worst, mut n) = (0.0f64, 0);
    for p in refs["pads"].as_array().unwrap() {
        let name = p["name"].as_str().unwrap();
        let bearing = (270.0 - f(p, "grade_dir_v1")).rem_euclid(360.0);
        let pad = json!({ "ring": p["ring"], "ratio": p["ratio"], "grade_pct": p["grade_pct"], "grade_dir": bearing });
        for (which, balance) in [("mean", false), ("balanced", true)] {
            let want = &p[which];
            assert_eq!(f(want, "edge"), 0.0, "{name}: the current app's raster held all of it");
            let mut job = pad.clone();
            job["kind"] = "pad".into();
            job["balance"] = balance.into();
            let r = run(&mut h, &pack, &job);
            assert_eq!(f(&r, "z"), f(want, "z"), "{name}, {which}: its elevation");
            let d = (f(&r, "cut_yd3") - f(want, "cut_yd3")).abs().max((f(&r, "fill_yd3") - f(want, "fill_yd3")).abs());
            assert!(d < 1e-9 && f(&r, "cell") == f(want, "cell") && (f(&r, "zmin"), f(&r, "zmax")) == (f(want, "zmin"), f(want, "zmax")), "{name}, {which}: {} {} against {} {}", r["cut_yd3"], r["fill_yd3"], want["cut_yd3"], want["fill_yd3"]);
            worst = worst.max(d);
            println!("{name}, {which}: {} | cut {:.3} fill {:.3} · {d:e} cu yd from the current app's", row(&r, "Pad at").unwrap(), f(&r, "cut_yd3"), f(&r, "fill_yd3"));
            // and its own footprint against it, as the volume card runs it there (its cells rounded down, read between the raster's nodes)
            let own = &p[if balance { "own_balanced" } else { "own" }];
            let mut kept = pad.clone();
            kept["z"] = r["z"].clone();
            let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": p["ring"], "base": "design", "against": { "pad": kept, "name": name } }));
            let most = f(own, "above_yd3").max(f(own, "below_yd3"));
            assert!((f(&v, "fill_yd3") - f(own, "above_yd3")).abs() < 0.015 * most && (f(&v, "cut_yd3") - f(own, "below_yd3")).abs() < 0.015 * most, "{name}, {which}: {} {} against {} {}", v["fill_yd3"], v["cut_yd3"], own["above_yd3"], own["below_yd3"]);
            n += 1;
        }
    }
    assert_eq!(n, 12);
    println!("worst difference of a pad from the current app: {worst:e} cu yd");
}

/// EA's four surfaces against the lidar are js/isopach.js's comparisons: the kernel over the pack's own heights and tiles.
#[test]
#[ignore = "needs SBMM_JS_REF_EARTHWORKS: the output of tests/support/earthworks_ref.mjs"]
fn ea_s_surfaces_against_the_lidar_are_the_current_app_s() {
    let Some(pack) = pack() else { return };
    let refs = reference();
    let listed: Vec<Listed> = serde_json::from_slice(&chunk(&pack, INDEX)).unwrap();
    for want in refs["surfaces"].as_array().unwrap() {
        let id = want["id"].as_str().unwrap();
        let l = listed.iter().find(|l| l.id == id).unwrap();
        let s = Surface::decode(&chunk(&pack, &l.chunk)).unwrap();
        let (x0, y0, nx, ny, z) = s.window(l.bbox).unwrap();
        let d = sbmm_kernels::DesignRaster { x0, y0, cell: s.cell, nx, ny, z: &z };
        let r = sbmm_kernels::isopach(&sbmm_kernels::IsopachJob::new(d, support::stack(), s.zstep, 0.02));
        println!("{id}: {:.3} above, {:.3} below at {} ft", r.cut_ft3 / 27.0, r.fill_ft3 / 27.0, r.int_cell);
        assert_eq!((r.n as f64, r.n_changed as f64, r.n_edge as f64, r.int_cell), (f(want, "n"), f(want, "n_changed"), f(want, "n_edge"), f(want, "int_cell")), "{id}");
        assert!((r.cut_ft3 / 27.0 - f(want, "cut_yd3")).abs() < 1e-6 && (r.fill_ft3 / 27.0 - f(want, "fill_yd3")).abs() < 1e-6 && (r.lo, r.hi) == (f(want, "lo"), f(want, "hi")), "{id}");
    }
    // Lot 13 against the two residential surfaces, as the volume card runs it there: with no tolerance, and its cells
    // rounded down. The excavation is the same quantity to one part in a hundred; the finished grade, which is the
    // ground, comes to 1.7 and 1.8 cu yd there and to nothing here.
    let mut h = host(&pack);
    for l in refs["lots"].as_array().unwrap() {
        let v = run(&mut h, &pack, &json!({ "kind": "volume", "ring": l["ring"], "base": "design", "against": { "surface": l["id"] } }));
        println!("Lot 13 against {}: {:.2} above, {:.2} below ({:.2}, {:.2} in the current app)", l["id"], f(&v, "fill_yd3"), f(&v, "cut_yd3"), f(l, "above_yd3"), f(l, "below_yd3"));
        assert!((f(&v, "fill_yd3") - f(l, "above_yd3")).abs() < 0.01 * 846.4 && (f(&v, "cut_yd3") - f(l, "below_yd3")).abs() < 2.0);
    }
}
