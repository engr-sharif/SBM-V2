//! The overtopping analysis against the numbers `test/kernels.mjs` records —
//! its `water` section (§9.2 Herman pure lidar, §10 the August-2026 survey)
//! and its `water3d` section (§4 the conduit spill) — each with the harness's
//! own tolerance and the line it comes from; the identity that section
//! proves (with no conduits every rim field is unchanged); the host's window
//! retry on a synthetic bowl; and (ignored unless `SBMM_JS_REF_OVERTOP` names
//! a file) the JavaScript itself, kernel and host, value by value:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/overtop_ref.mjs /tmp/overtop_ref.json
//! SBMM_JS_REF_OVERTOP=/tmp/overtop_ref.json cargo test -p sbmm-kernels --release --test overtop -- --ignored --nocapture
//! ```

mod support;

use sbmm_kernels::job::{dem_for_box, grid_spec};
use sbmm_kernels::network::{Link, Network, Node, CAPTURE_FT};
use sbmm_kernels::overtop::{analyse, conduits_for, AnalyseOptions, Seed, SurveyFacts};
use sbmm_kernels::{overtop, Grid, OvertopConduit, OvertopJob, OvertopReason, OvertopResult};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use support::{check, hypot, read_json, stack};

const AC: f64 = 43560.0;

// ------------------------------------------------------------ the inputs --

fn opt(v: &Value) -> Option<f64> { v.as_f64() }

/// `data/storm_network.json` as the structs, prepared over the whole stack
/// (as tests/trace.rs builds it).
fn network() -> &'static Network {
    static N: OnceLock<Network> = OnceLock::new();
    N.get_or_init(|| {
        let d = read_json("data/storm_network.json");
        let nodes: Vec<Node> = d["nodes"].as_array().unwrap().iter().map(|n| Node {
            id: n["id"].as_str().unwrap().into(), name: n["name"].as_str().unwrap_or("").into(),
            kind: n["kind"].as_str().unwrap_or("").into(),
            x: n["x"].as_f64().unwrap(), y: n["y"].as_f64().unwrap(),
            invert_ft: opt(&n["invert_ft"]), rim_ft: opt(&n["rim_ft"]), ground_ft: None, mouth: None,
        }).collect();
        let ix = |id: &str| nodes.iter().position(|n| n.id == id).unwrap_or_else(|| panic!("no node {id}"));
        let links: Vec<Link> = d["conduits"].as_array().unwrap().iter().map(|c| {
            let (from, to) = (ix(c["from"].as_str().unwrap()), ix(c["to"].as_str().unwrap()));
            Link {
                id: c["id"].as_str().unwrap().into(),
                label: format!("{} → {}", nodes[from].name, nodes[to].name),
                from, to, length_ft: c["length_ft"].as_f64().unwrap_or(f64::NAN),
                size_in: opt(&c["size_in"]), broken: c["status"].as_str() == Some("broken"),
                source: c["source"].as_str().unwrap_or("").into(),
                pts: support::pts2(&c["pts"]),
            }
        }).collect();
        let mut n = Network { nodes, links, capture_ft: CAPTURE_FT };
        n.prepare(stack());
        n
    })
}
fn node_xy(id: &str) -> (f64, f64) {
    let n = network().nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("no node {id}"));
    (n.x, n.y)
}
fn rim_for(id: &str) -> f64 {
    let k = network().nodes.iter().position(|n| n.id == id).unwrap();
    network().rim_for(k).unwrap()
}

/// `waterRing(name)`: the first water-layer feature of that name.
fn water_ring(name: &str) -> Vec<[f64; 2]> {
    let gis = read_json("data/design_gis.json");
    let f = gis["features"].as_array().unwrap().iter()
        .find(|f| f["properties"]["layer"] == "water" && f["properties"]["name"] == name)
        .unwrap_or_else(|| panic!("no water feature {name}"));
    support::pts2(&f["geometry"]["coordinates"][0])
}
fn bbox_of(r: &[[f64; 2]]) -> [f64; 4] {
    let mut b: [f64; 4] = [1e12, 1e12, -1e12, -1e12];
    for p in r { b[0] = b[0].min(p[0]); b[1] = b[1].min(p[1]); b[2] = b[2].max(p[0]); b[3] = b[3].max(p[1]); }
    b
}
fn pad800(r: &[[f64; 2]]) -> [f64; 4] { let b = bbox_of(r); [b[0] - 800.0, b[1] - 800.0, b[2] + 800.0, b[3] + 800.0] }

/// The survey's facts from `data/datasets/ds_survey_2026.json`, reduced the
/// way `surveyFacts` reduces them.
fn survey_facts() -> SurveyFacts {
    let d = read_json("data/datasets/ds_survey_2026.json");
    let pts = d["points"].as_array().unwrap();
    let by = |id: &str| pts.iter().find(|p| p["id"] == id).unwrap();
    let z = |p: &Value| p["a"]["elevation"].as_f64();
    let wl = by("Water Level");
    let inv: Vec<f64> = [z(by("SD PIPE N")), z(by("SD PIPE S"))].into_iter().flatten().collect();
    let tops: Vec<f64> = pts.iter()
        .filter(|p| p["a"]["measure_on"].as_str().is_some_and(|s| s.to_lowercase().contains("top of sand bags")))
        .filter_map(z).collect();
    SurveyFacts::from_shots(z(wl), [wl["x"].as_f64().unwrap(), wl["y"].as_f64().unwrap()], &inv, &tops)
}

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<44} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
fn pct(name: &str, got: f64, reference: f64, p: f64) {
    let d = 100.0 * (got - reference).abs() / reference.abs();
    let ok = d <= p;
    println!("  {}  {:<44} {:>16.4}   ref {:>14.4}   {:.3} % (<= {} %)", if ok { "PASS" } else { "FAIL" }, name, got, reference, d, p);
    assert!(ok, "{name}: got {got}, ref {reference}, {d} % > {p} %");
}
fn dist(name: &str, x: f64, y: f64, rx: f64, ry: f64, tol: f64) { check(name, hypot(x - rx, y - ry), 0.0, tol); }

fn site() -> &'static Grid { &stack()[2] }

/// The §9.2 Herman window: the water polygon's bbox ±800 ft on dem_site, pad 0
/// (test/kernels.mjs secWater).
fn herman_window() -> Grid {
    let ring = water_ring("Herman Impoundment");
    grid_spec(site(), Some(pad800(&ring)), 0).unwrap()
}

// ------------------------------------------------------ §9.2 pure lidar --

/// test/kernels.mjs §9.2 (lines ~1058-1100), against
/// test/fixtures/herman_ref.json with the harness's tolerances.
#[test]
fn herman_pure_lidar() {
    let href = read_json("test/fixtures/herman_ref.json");
    let ring = water_ring("Herman Impoundment");
    let g = herman_window();
    println!("§9.2  overtopping — {} x {} cells of the {}-ft grid", g.sw, g.sh, g.cell);
    exact("Herman window shape (i0/j0/sw/sh)", (g.i0, g.j0, g.sw, g.sh), (1471, 1914, 1753, 1204));
    let mut job = OvertopJob::new(&g);
    job.seed_ring = Some(ring.clone());
    let ov = overtop(&job);
    let p = ov.primary.as_ref().unwrap();
    let hp = &href["primary"];
    exact("reason", ov.reason, OvertopReason::Ok);
    check("water surface z0", ov.z0, href["z0"].as_f64().unwrap(), 0.02);
    pct("seed cells", ov.seed_cells as f64, href["seedCells"].as_f64().unwrap(), 0.5);
    check("primary spill level", p.level, hp["level"].as_f64().unwrap(), 0.05);
    check("  (the rim spill, 1343.84)", p.level, 1343.84, 0.05);
    dist("primary spill cell", p.x, p.y, hp["x"].as_f64().unwrap(), hp["y"].as_f64().unwrap(), 15.0);
    let nx = p.next.unwrap();
    dist("primary.next", nx[0], nx[1], hp["next"][0].as_f64().unwrap(), hp["next"][1].as_f64().unwrap(), 6.0);
    check("freeboard", ov.freeboard_ft, href["freeboard_ft"].as_f64().unwrap(), 0.05);
    pct("storage to spill (ft3)", ov.storage_ft3, href["storage_ft3"].as_f64().unwrap(), 3.0);
    pct("area at spill (ac)", ov.area_ft2 / AC, href["area_ft2"].as_f64().unwrap() / AC, 3.0);
    let nc = ov.clusters.len();
    println!("  {}  rim lows within +3 ft                       {nc} (4 to 6)", if (4..=6).contains(&nc) { "PASS" } else { "FAIL" });
    assert!((4..=6).contains(&nc));
    let (c2, r2) = (&ov.clusters[1], &href["clusters"][1]);
    check("rim low 2 level", c2.level, r2["level"].as_f64().unwrap(), 0.05);
    dist("rim low 2 position", c2.x, c2.y, r2["x"].as_f64().unwrap(), r2["y"].as_f64().unwrap(), 20.0);
    check("rim low 2 cells", c2.cells as f64, r2["cells"].as_f64().unwrap(), 25.0);
    let rstage = href["stage"].as_array().unwrap();
    for l in [1340.08, 1343.83] {
        let gs = ov.stage.iter().find(|s| (s.level - l).abs() < 0.13).expect("a stage row");
        let rs = rstage.iter().find(|s| (s["level"].as_f64().unwrap() - l).abs() < 0.13).expect("a ref row");
        pct(&format!("stage {l:.2} area (ac)"), gs.area_ft2 / AC, rs["area_ft2"].as_f64().unwrap() / AC, 3.0);
        pct(&format!("stage {l:.2} storage (ac-ft)"), gs.storage_ft3 / AC, rs["storage_ft3"].as_f64().unwrap() / AC, 3.0);
    }
    exact("stage rows", ov.stage.len(), rstage.len());
    exact("no conduit spill without a network", ov.conduit_spill.is_none() && ov.freeboard_conduit_ft.is_none(), true);
    let band = ov.band.as_ref().unwrap();
    let cell = g.cell;
    exact("band rectangle is half a cell out", (band.bx0, band.by0), (band.x0 - cell / 2.0, band.y0 - cell / 2.0));
    exact("band rectangle's far corner", (band.bx1, band.by1),
          (band.x0 + (g.sw as f64 - 0.5) * cell, band.y0 + (g.sh as f64 - 0.5) * cell));
    let spill_cells = ov.spill_mask.as_ref().unwrap().v.iter().filter(|&&v| v != 0).count();
    let band_cells = band.v.iter().filter(|v| !v.is_nan()).count();
    println!("  note: band cells {band_cells}, spill cells {spill_cells}");
    assert!(band_cells > 0 && spill_cells > 0);
    assert!(band.v.iter().filter(|v| !v.is_nan()).all(|&v| v > 0.0 && v as f64 <= 3.0 + 1e-6));

    // a point seed (the "pond under a click" entry point) finds the same spill
    let ctr = ring.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / ring.len() as f64, a[1] + p[1] / ring.len() as f64]);
    let mut pj = OvertopJob::new(&g);
    pj.seed_point = Some(ctr);
    let pv = overtop(&pj);
    let pp = pv.primary.as_ref().unwrap();
    check("point-seed z0", pv.z0, ov.z0, 0.02);
    check("point-seed spill level", pp.level, p.level, 0.05);
    dist("point-seed spill cell", pp.x, pp.y, p.x, p.y, 15.0);
    pct("point-seed storage", pv.storage_ft3, ov.storage_ft3, 3.0);

    // refusals are refusals
    let mut nj = OvertopJob::new(&g);
    nj.seed_ring = Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
    exact("seed off the grid", overtop(&nj).reason.as_str(), "noseed");
}

// ---------------------------------------------------- §10 the survey --

/// test/kernels.mjs §10 (lines ~1162-1187): surveyed water 1336.45, exact rows
/// at the pipe invert 1341.55 and the sandbag crest 1343.54. Reference: the
/// planner's Python (test/fixtures/survey_stage_ref.py).
#[test]
fn herman_with_the_survey() {
    let ring = water_ring("Herman Impoundment");
    let g = herman_window();
    let mut a = OvertopJob::new(&g);
    a.seed_ring = Some(ring.clone());
    let ov = overtop(&a);
    let mut job = OvertopJob::new(&g);
    job.seed_ring = Some(ring);
    job.z0_override = Some(1336.45);
    job.levels = vec![1341.55, 1343.54];
    let sv = overtop(&job);
    println!("§10   surveyed water surface 1336.45 ft, pipe invert 1341.55, sandbag crest 1343.54");
    check("z0 (surveyed override)", sv.z0, 1336.45, 1e-6);
    check("z0_lidar kept", sv.z0_lidar.unwrap(), ov.z0, 1e-6);
    check("spill level unchanged", sv.primary.as_ref().unwrap().level, ov.primary.as_ref().unwrap().level, 1e-6);
    check("freeboard from surveyed water", sv.freeboard_ft, 7.39, 0.02);
    pct("storage to spill (surveyed z0)", sv.storage_ft3, 6998937.0, 0.5);
    pct("  = 160.7 ac-ft at the rim", sv.storage_ft3 / AC, 160.7, 0.5);
    let pipe = sv.stage.iter().find(|s| s.extra && (s.level - 1341.55).abs() < 1e-6).expect("the pipe row");
    let crest = sv.stage.iter().find(|s| s.extra && (s.level - 1343.54).abs() < 1e-6).expect("the crest row");
    pct("pipe stage area (ac)", pipe.area_ft2 / AC, 22.18, 0.5);
    pct("pipe stage storage", pipe.storage_ft3, 4755100.0, 0.5);
    pct("  = 109.2 ac-ft at the pipes", pipe.storage_ft3 / AC, 109.2, 0.5);
    pct("crest stage storage", crest.storage_ft3, 6701338.0, 0.5);
    pct("  = 153.8 ac-ft at the crest", crest.storage_ft3 / AC, 153.8, 0.5);
    exact("stage table stays sorted", sv.stage.windows(2).all(|w| w[1].level >= w[0].level - 1e-9), true);
    exact("44 stage rows (42 + the two surveyed)", sv.stage.len(), 44);
}

// ------------------------------------------ §4 (water3d) the conduit spill --

/// js/water.js overtop(): one job run twice, with the network and without
/// (test/kernels.mjs overtopPair).
fn overtop_pair(ring: &[[f64; 2]], survey: bool) -> (OvertopResult, OvertopResult, Vec<OvertopConduit>) {
    let bbox = pad800(ring);
    let dem = dem_for_box(stack(), bbox).unwrap_or(site());
    let g = grid_spec(dem, Some(bbox), 0).unwrap();
    let mut a = OvertopJob::new(&g);
    a.seed_ring = Some(ring.to_vec());
    if survey { a.z0_override = Some(1336.45); a.levels = vec![1341.55, 1343.54]; }
    let cds = conduits_for(network(), bbox, &[]);
    let mut b = a.clone();
    b.conduits = cds.clone();
    b.capture_ft = 3.0;
    (overtop(&a), overtop(&b), cds)
}

/// test/kernels.mjs `identity()`: the conduit spill is ADDED beside the rim
/// analysis, so everything the rim analysis reports is the no-conduit run's.
fn identity(tag: &str, a: &OvertopResult, b: &OvertopResult) {
    exact(&format!("{tag}: primary"), format!("{:?}", b.primary), format!("{:?}", a.primary));
    exact(&format!("{tag}: clusters"), format!("{:?}", b.clusters), format!("{:?}", a.clusters));
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    exact(&format!("{tag}: band bytes"), bits(&b.band.as_ref().unwrap().v) == bits(&a.band.as_ref().unwrap().v), true);
    exact(&format!("{tag}: spill mask"), b.spill_mask == a.spill_mask, true);
    exact(&format!("{tag}: freeboard"), b.freeboard_ft.to_bits(), a.freeboard_ft.to_bits());
    exact(&format!("{tag}: storage"), b.storage_ft3.to_bits(), a.storage_ft3.to_bits());
    exact(&format!("{tag}: area"), b.area_ft2.to_bits(), a.area_ft2.to_bits());
    exact(&format!("{tag}: z0"), b.z0.to_bits(), a.z0.to_bits());
    let extra = b.stage.len() as i64 - a.stage.len() as i64;
    exact(&format!("{tag}: 0 or 1 stage rows added"), extra == 0 || extra == 1, true);
    let strip = |rows: Vec<&sbmm_kernels::overtop::StageRow>| rows.iter()
        .map(|r| (r.level.to_bits(), r.area_ft2.to_bits(), r.storage_ft3.to_bits(), format!("{:?}", r.rings)))
        .collect::<Vec<_>>();
    let bs = strip(b.stage.iter().filter(|r| !(r.via.is_some() && extra == 1)).collect());
    exact(&format!("{tag}: stage rows apart from the conduit row"), bs == strip(a.stage.iter().collect()), true);
}

/// §4.1 (test/kernels.mjs lines ~1731-1761): Frog Pond, the culvert under
/// the paved road.
#[test]
fn frog_pond_culvert() {
    println!("§4.1  Frog Pond (the EAST pond) — the culvert under the paved road");
    let (a, b, cds) = overtop_pair(&water_ring("Frog Pond"), false);
    println!("  note: conduits in the window: {}", cds.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(", "));
    let cs = b.conduit_spill.as_ref().expect("a conduit spill");
    exact("conduit spill id", cs.id.as_str(), "pond_culvert");
    check("first discharge level", cs.level, 1415.74, 0.05);
    let p = b.primary.as_ref().unwrap();
    check("rim spill unchanged", p.level, 1416.04, 0.05);
    dist("rim spill cell", p.x, p.y, 6374410.0, 2127918.0, 15.0);
    let fo = node_xy("frog_out");
    dist("the conduit spill cell is the inlet", cs.x, cs.y, fo.0, fo.1, 3.0);
    check("freeboard to first discharge", b.freeboard_conduit_ft.unwrap(), cs.level - b.z0, 1e-9);
    exact("the outlet is the culvert's own", (cs.outlet[0], cs.outlet[1]), node_xy("frog_culvert_out"));
    let vr = b.stage.iter().find(|s| s.via.as_deref() == Some("pond_culvert")).expect("one stage row carries the via");
    check("the via row is at the conduit level", vr.level, cs.level, 1e-9);
    exact("and is an exact row", vr.extra, true);
    pct("via row storage (recorded)", vr.storage_ft3 / AC, 0.82, 2.0);
    pct("via row area (recorded)", vr.area_ft2 / AC, 1.135, 2.0);
    identity("Frog Pond", &a, &b);
}

/// §4.2 (test/kernels.mjs lines ~1763-1775): Green Pond, the FES on its west
/// shore.
#[test]
fn green_pond_fes() {
    println!("§4.2  Green Pond (the WEST pond) — the FES on its west shore");
    let (a, b, _) = overtop_pair(&water_ring("Green Pond"), false);
    let cs = b.conduit_spill.as_ref().expect("a conduit spill");
    exact("conduit spill id", cs.id.as_str(), "green_outlet");
    check("first discharge level", cs.level, 1394.48, 0.05);
    check("  (recorded 1394.50 in the handover)", cs.level, 1394.50, 0.05);
    check("= the lidar ground at the FES", cs.level, rim_for("green_outlet_fes"), 1e-9);
    let p = b.primary.as_ref().unwrap();
    check("rim spill unchanged", p.level, 1399.14, 0.05);
    exact("the first discharge is more than 4 ft below the rim spill", p.level - cs.level > 4.0, true);
    identity("Green Pond", &a, &b);
}

/// §4.3 and §4.4 (test/kernels.mjs lines ~1777-1818): Herman with the
/// surveyed stages; the conduit spill merges onto the surveyed 1341.55 row;
/// the stage rings close and bound the row's area.
#[test]
fn herman_conduit_spill_and_rings() {
    println!("§4.3  Herman Impoundment — the surveyed stages of §10, plus the via");
    let ring = water_ring("Herman Impoundment");
    let (a, b, _) = overtop_pair(&ring, true);
    check("z0 (surveyed override)", b.z0, 1336.45, 1e-6);
    check("rim spill unchanged", b.primary.as_ref().unwrap().level, 1343.84, 0.05);
    check("freeboard from surveyed water", b.freeboard_ft, 7.39, 0.02);
    pct("storage to spill (surveyed z0)", b.storage_ft3, 6998937.0, 0.5);
    let cs = b.conduit_spill.as_ref().expect("a conduit spill");
    exact("conduit spill id", cs.id.as_str(), "herman_pipe_s");
    check("its level = the lower surveyed invert", cs.level, 1341.53, 1e-9);
    check("it merges onto the surveyed row", cs.stage_level, 1341.55, 1e-9);
    exact("no duplicate row", b.stage.len(), a.stage.len());
    exact("44 stage rows", b.stage.len(), 44);
    let vr: Vec<_> = b.stage.iter().filter(|s| s.via.is_some()).collect();
    exact("exactly one row carries a via", vr.len(), 1);
    check("and it is the surveyed 1341.55", vr[0].level, 1341.55, 1e-9);
    pct("pipe stage storage unchanged", vr[0].storage_ft3 / AC, 109.16, 0.5);
    pct("pipe stage area unchanged", vr[0].area_ft2 / AC, 22.18, 0.5);
    identity("Herman", &a, &b);

    println!("§4.4  stage rings");
    let spl = b.primary.as_ref().unwrap().level;
    let sp = b.stage.iter().fold(&b.stage[0], |best, s| if (s.level - spl).abs() < (best.level - spl).abs() { s } else { best });
    exact("the rim-spill row has rings", !sp.rings.is_empty(), true);
    exact("every ring closes", sp.rings.iter().all(|r| r.len() > 3
        && (r[0][0] - r[r.len() - 1][0]).abs() < 1e-6 && (r[0][1] - r[r.len() - 1][1]).abs() < 1e-6), true);
    let ar: Vec<f64> = sp.rings.iter().map(|r| sbmm_kernels::geom::ring_area(r)).collect();
    let net = ar[0] - ar[1..].iter().sum::<f64>();
    pct("ring area = the row's area_ft2", net, sp.area_ft2, 2.0);
}

/// §4.5 (test/kernels.mjs lines ~1820-1845): conduits absent vs `[]`.
#[test]
fn empty_conduit_list_is_no_network() {
    println!("§4.5  the identity — conduits absent vs conduits: []");
    let ring = water_ring("Herman Impoundment");
    let bbox = pad800(&ring);
    let dem = dem_for_box(stack(), bbox).unwrap_or(site());
    let g = grid_spec(dem, Some(bbox), 0).unwrap();
    let mut a = OvertopJob::new(&g);
    a.seed_ring = Some(ring);
    let mut e = a.clone();
    e.conduits = Vec::new();
    e.capture_ft = 3.0;
    let (ra, re) = (overtop(&a), overtop(&e));
    exact("conduitSpill is null", re.conduit_spill.is_none(), true);
    exact("freeboardConduit is null", re.freeboard_conduit_ft.is_none(), true);
    identity("empty list", &ra, &re);
    exact("no row carries a via", re.stage.iter().filter(|s| s.via.is_some()).count(), 0);
    exact("field for field (Debug text)", format!("{ra:?}") == format!("{re:?}"), true);
}

// --------------------------------------------------------------- the host --

/// js/water.js overtop() over the real stack: the survey applies to Herman
/// (its water-level shot is inside the ring) and not to Frog Pond; the
/// window and the conduits are the ones the kernel tests above build.
#[test]
fn host_builds_the_jobs_the_app_builds() {
    let facts = survey_facts();
    exact("surveyed pipe invert (mean, toFixed 2)", facts.pipe_invert, Some(1341.55));
    exact("sandbag crest (the lowest top)", facts.wall_crest, Some(1343.54));
    exact("water level", facts.water_level, Some(1336.45));
    let herman = water_ring("Herman Impoundment");
    let opts = AnalyseOptions { network: Some(network()), storm: true, broken: vec![], survey: Some(facts.clone()) };
    let h = analyse(stack(), &Seed::Ring(herman.clone()), &opts).expect("an analysis");
    exact("one attempt", (h.attempts, h.pad), (1, 800.0));
    exact("the survey applied", (h.z0_override, h.levels.clone()), (Some(1336.45), vec![1341.55, 1343.54]));
    let (_, b, _) = overtop_pair(&herman, true);
    exact("the same answer as the kernel test", format!("{:?}", h.result) == format!("{b:?}"), true);
    let frog = water_ring("Frog Pond");
    let f = analyse(stack(), &Seed::Ring(frog.clone()), &opts).unwrap();
    exact("the survey does not apply to Frog Pond", (f.z0_override, f.levels.is_empty()), (None, true));
    let (_, fb, _) = overtop_pair(&frog, false);
    exact("Frog Pond is the kernel test's answer", format!("{:?}", f.result) == format!("{fb:?}"), true);
    let off = analyse(stack(), &Seed::Ring(herman), &AnalyseOptions { storm: false, ..opts.clone() }).unwrap();
    exact("storm off hands over no conduits", (off.conduits.len(), off.result.conduit_spill.is_none()), (0, true));
}

/// The retry: a bowl whose only way out is 1,000 ft from a small pond. The
/// first window (±800 ft) fills before it spills, so the host grows the pad
/// by 800 ft and the second window finds the spill.
#[test]
fn host_retries_a_window_answer() {
    let (cell, n) = (5.0, 1000usize);
    let (x0, y0) = (0.0, 0.0);
    let (cx, cy) = (2500.0, 2500.0);
    let mut z = vec![0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let r = hypot(x0 + i as f64 * cell - cx, y0 + j as f64 * cell - cy);
            z[j * n + i] = if r < 12.0 { 99.0 } else if r < 1000.0 { (100.0 + (r - 12.0) * 0.002) as f32 } else { 90.0 };
        }
    }
    let g = Grid::whole(x0, y0, cell, n, n, z);
    let ring = vec![[cx - 10.0, cy - 10.0], [cx + 10.0, cy - 10.0], [cx + 10.0, cy + 10.0], [cx - 10.0, cy + 10.0]];
    let stk = [g];
    let a = analyse(&stk, &Seed::Ring(ring.clone()), &AnalyseOptions::default()).unwrap();
    exact("asked twice", a.attempts, 2);
    exact("with the pad grown once", a.pad, 1600.0);
    exact("and the second answer stands", a.result.reason, OvertopReason::Ok);
    check("the spill is the bowl's rim", a.result.primary.as_ref().unwrap().level, 100.0 + (995.0 - 12.0) * 0.002, 0.02);
    // the first window, asked directly, is a window answer
    let g1 = grid_spec(&stk[0], Some([cx - 810.0, cy - 810.0, cx + 810.0, cy + 810.0]), 0).unwrap();
    let mut j1 = OvertopJob::new(&g1);
    j1.seed_ring = Some(ring);
    let r1 = overtop(&j1);
    exact("the ±800-ft window alone answers window", (r1.reason, r1.primary.is_none(), r1.z0_lidar.is_none()),
          (OvertopReason::Window, true, true));
}

// ------------------------------------------------------- JavaScript identity --

#[derive(Default)]
struct Cmp { max: f64, diff: usize, n: usize, first: Vec<String> }

impl Cmp {
    fn num(&mut self, path: &str, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) || (a == 0.0 && b == 0.0) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        if d.is_nan() || d > self.max { self.max = if d.is_nan() { f64::INFINITY } else { d }; }
        if self.first.len() < 12 { self.first.push(format!("{path}: rust {a:?} js {b:?}")); }
    }
    fn bad(&mut self, path: &str, what: String) {
        self.n += 1;
        self.diff += 1;
        self.max = f64::INFINITY;
        if self.first.len() < 12 { self.first.push(format!("{path}: {what}")); }
    }
    /// Walk two JSON trees; a key absent on one side counts as null, and a
    /// number is compared by its bits (NaN is null in both files).
    fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        match (a, b) {
            (Value::Null, Value::Null) => { self.n += 1; }
            (Value::Number(_), Value::Number(_)) => self.num(path, a.as_f64().unwrap(), b.as_f64().unwrap()),
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort(); keys.dedup();
                for k in keys {
                    self.walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() { self.bad(path, format!("length {} vs {}", x.len(), y.len())); return; }
                for (i, (p, q)) in x.iter().zip(y).enumerate() { self.walk(&format!("{path}[{i}]"), p, q); }
            }
            _ => { self.n += 1; if a != b { self.bad(path, format!("rust {a} js {b}")); } }
        }
    }
    fn report(&self, what: &str) {
        println!("  {:<34} {:>10} values, {:>4} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

fn f(v: f64) -> Value { if v.is_finite() { json!(v) } else { Value::Null } }
fn of(v: Option<f64>) -> Value { v.map_or(Value::Null, f) }
fn rings_v(r: &[Vec<[f64; 2]>]) -> Value { Value::Array(r.iter().map(|q| Value::Array(q.iter().map(|p| json!([f(p[0]), f(p[1])])).collect())).collect()) }

/// The result in the shape `overtop_ref.mjs` writes (`ser`).
fn ser(r: &OvertopResult) -> Value {
    let mut o = Map::new();
    o.insert("z0".into(), f(r.z0));
    if let Some(v) = r.z0_lidar { o.insert("z0_lidar".into(), f(v)); }
    o.insert("cell".into(), f(r.cell));
    o.insert("seedCells".into(), json!(r.seed_cells));
    o.insert("seedArea_ft2".into(), f(r.seed_area_ft2));
    o.insert("primary".into(), r.primary.as_ref().map_or(Value::Null, |p| json!({
        "level": f(p.level), "x": f(p.x), "y": f(p.y),
        "next": p.next.map_or(Value::Null, |q| json!([f(q[0]), f(q[1])])) })));
    o.insert("freeboard_ft".into(), f(r.freeboard_ft));
    o.insert("storage_ft3".into(), f(r.storage_ft3));
    o.insert("area_ft2".into(), f(r.area_ft2));
    o.insert("conduitSpill".into(), r.conduit_spill.as_ref().map_or(Value::Null, |c| json!({
        "id": c.id, "level": f(c.level), "x": f(c.x), "y": f(c.y), "outlet": [f(c.outlet[0]), f(c.outlet[1])],
        "next": c.next, "mouth_moved_ft": of(c.mouth_moved_ft), "stageLevel": f(c.stage_level) })));
    o.insert("freeboardConduit_ft".into(), of(r.freeboard_conduit_ft));
    o.insert("clusters".into(), Value::Array(r.clusters.iter().map(|c| json!({
        "rank": c.rank, "level": f(c.level), "x": f(c.x), "y": f(c.y), "cells": c.cells, "above_ft": f(c.above_ft) })).collect()));
    o.insert("stage".into(), Value::Array(r.stage.iter().map(|s| {
        let mut m = Map::new();
        m.insert("level".into(), f(s.level));
        m.insert("area_ft2".into(), f(s.area_ft2));
        m.insert("storage_ft3".into(), f(s.storage_ft3));
        m.insert("rings".into(), rings_v(&s.rings));
        if s.extra { m.insert("extra".into(), json!(true)); }
        if let Some(v) = &s.via { m.insert("via".into(), json!(v)); }
        Value::Object(m)
    }).collect()));
    o.insert("band".into(), r.band.as_ref().map_or(Value::Null, |b| {
        let sp: Vec<Value> = b.v.iter().enumerate().filter(|(_, v)| !v.is_nan()).map(|(i, v)| json!([i, f(*v as f64)])).collect();
        json!({ "nx": b.nx, "ny": b.ny, "x0": f(b.x0), "y0": f(b.y0), "cell": f(b.cell), "v": sp, "n": b.v.len(),
                "bx0": f(b.bx0), "by0": f(b.by0), "bx1": f(b.bx1), "by1": f(b.by1) })
    }));
    o.insert("spillMask".into(), r.spill_mask.as_ref().map_or(Value::Null, |m| {
        let on: Vec<usize> = m.v.iter().enumerate().filter(|(_, v)| **v != 0).map(|(i, _)| i).collect();
        json!({ "nx": m.nx, "ny": m.ny, "x0": f(m.x0), "y0": f(m.y0), "cell": f(m.cell), "v": on, "n": m.v.len() })
    }));
    o.insert("reason".into(), json!(r.reason.as_str()));
    Value::Object(o)
}

fn conduit_v(c: &OvertopConduit) -> Value {
    json!({ "id": c.id, "ix": f(c.ix), "iy": f(c.iy), "rim": f(c.rim), "ox": f(c.ox), "oy": f(c.oy),
            "next": c.next, "mouth_moved_ft": of(c.mouth_moved_ft) })
}
/// A JS conduit record restricted to the fields the overtopping kernel reads.
fn conduit_js(v: &Value) -> Value {
    json!({ "id": v["id"], "ix": v["ix"], "iy": v["iy"], "rim": v["rim"], "ox": v["ox"], "oy": v["oy"],
            "next": v["next"], "mouth_moved_ft": v["mouth_moved_ft"] })
}
fn conduit_of(v: &Value) -> OvertopConduit {
    let n = |k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    OvertopConduit { id: v["id"].as_str().unwrap().into(), ix: n("ix"), iy: n("iy"), rim: n("rim"),
                     ox: n("ox"), oy: n("oy"), next: v["next"].as_str().map(|s| s.to_string()),
                     mouth_moved_ft: v["mouth_moved_ft"].as_f64() }
}

#[test]
#[ignore = "needs SBMM_JS_REF_OVERTOP: the output of tests/support/overtop_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_OVERTOP").expect("set SBMM_JS_REF_OVERTOP");
    let txt = std::fs::read_to_string(&p).expect("the reference file");
    let refv: Value = serde_json::from_str(&txt).expect("JSON");
    let mut total = Cmp::default();
    println!("the kernel, job by job");
    for k in refv["kernel"].as_array().unwrap() {
        let name = k["name"].as_str().unwrap();
        let dem = &stack()[k["dem"].as_u64().unwrap() as usize];
        let b = &k["bbox"];
        let bbox = [b[0].as_f64().unwrap(), b[1].as_f64().unwrap(), b[2].as_f64().unwrap(), b[3].as_f64().unwrap()];
        let g = grid_spec(dem, Some(bbox), 0).unwrap();
        let jv = &k["job"];
        let mut job = OvertopJob::new(&g);
        if jv["seedRing"].is_array() { job.seed_ring = Some(support::pts2(&jv["seedRing"])); }
        if jv["seedPoint"].is_array() { job.seed_point = Some([jv["seedPoint"][0].as_f64().unwrap(), jv["seedPoint"][1].as_f64().unwrap()]); }
        if let Some(v) = jv["plateauTol"].as_f64() { job.plateau_tol = v; }
        if let Some(v) = jv["rimRange"].as_f64() { job.rim_range = v; }
        if let Some(v) = jv["levelStep"].as_f64() { job.level_step = v; }
        if let Some(v) = jv["maxClusters"].as_i64() { job.max_clusters = v; }
        job.z0_override = jv["z0Override"].as_f64();
        if let Some(l) = jv["levels"].as_array() { job.levels = l.iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect(); }
        if let Some(c) = jv["conduits"].as_array() { job.conduits = c.iter().map(conduit_of).collect(); }
        if let Some(v) = jv["captureFt"].as_f64() { job.capture_ft = v; }
        let r = overtop(&job);
        let mut c = Cmp::default();
        c.walk(name, &ser(&r), &k["result"]);
        c.report(name);
        total.n += c.n; total.diff += c.diff; total.max = total.max.max(c.max); total.first.extend(c.first);
    }
    println!("the host (js/water.js overtop over js/storm.js conduitsFor)");
    let facts = survey_facts();
    {
        let hb = pad800(&water_ring("Herman Impoundment"));
        let mut c = Cmp::default();
        let rs: Vec<Value> = conduits_for(network(), hb, &[]).iter().map(conduit_v).collect();
        let js: Vec<Value> = refv["conduitsFor"].as_array().unwrap().iter().map(conduit_js).collect();
        c.walk("conduitsFor", &Value::Array(rs), &Value::Array(js));
        let fj = &refv["facts"];
        c.walk("surveyFacts", &json!([of(facts.water_level), f(facts.water_xy[0]), f(facts.water_xy[1]), of(facts.pipe_invert), of(facts.wall_crest)]),
               &json!([fj["waterLevel"], fj["waterXY"][0], fj["waterXY"][1], fj["pipeInvert"], fj["wallCrest"]]));
        c.report("conduitsFor + surveyFacts");
        total.n += c.n; total.diff += c.diff; total.max = total.max.max(c.max); total.first.extend(c.first);
    }
    let link = |id: &str| network().links.iter().position(|l| l.id == id).unwrap();
    for hv in refv["host"].as_array().unwrap() {
        let name = hv["name"].as_str().unwrap();
        let spec = &hv["spec"];
        let seed = if spec["ring"].is_array() { Seed::Ring(support::pts2(&spec["ring"])) }
                   else { Seed::Point([spec["point"][0].as_f64().unwrap(), spec["point"][1].as_f64().unwrap()]) };
        let mut opts = AnalyseOptions { network: Some(network()), storm: spec["storm"] != json!(false),
                                        broken: vec![], survey: if spec["survey"] == json!(false) { None } else { Some(facts.clone()) } };
        if name == "host_herman_broken" { opts.broken = vec![link("herman_pipe_s")]; }
        if name == "host_herman_switch_off" { opts.storm = false; }
        let a = analyse(stack(), &seed, &opts).expect("an analysis");
        let last = hv["jobs"].as_array().unwrap().last().unwrap();
        let mine = json!({
            "result": ser(&a.result), "bbox": [f(a.bbox[0]), f(a.bbox[1]), f(a.bbox[2]), f(a.bbox[3])],
            "pad": f(a.pad), "dem": a.dem, "attempts": a.attempts,
            "conduits": if a.conduits.is_empty() { Value::Null } else { Value::Array(a.conduits.iter().map(conduit_v).collect()) },
            "z0Override": of(a.z0_override),
            "levels": if a.survey_applied { json!(a.levels) } else { Value::Null },
        });
        let theirs = json!({
            "result": hv["result"], "bbox": hv["bbox"], "pad": hv["pad"], "dem": hv["dem"],
            "attempts": hv["jobs"].as_array().unwrap().len(),
            "conduits": last["conduits"].as_array().map_or(Value::Null, |c| Value::Array(c.iter().map(conduit_js).collect())),
            "z0Override": last["z0Override"], "levels": last["levels"],
        });
        let mut c = Cmp::default();
        c.walk(name, &mine, &theirs);
        c.report(name);
        total.n += c.n; total.diff += c.diff; total.max = total.max.max(c.max); total.first.extend(c.first);
    }
    total.report("ALL");
    assert_eq!(total.diff, 0, "values that are not bit-identical");
}
