//! Flow accumulation against `test/kernels.mjs`: its `accum` section (§13.1–
//! 13.6, the synthetic surfaces, each with the harness's own numbers and
//! tolerance), and the identity its `drainage` section proves in §11.8 —
//! what leaves the model at each cell, summed by the drainage map's own
//! label, IS that outlet's area — here on the whole site at 4 ft (the field
//! run; the 2-ft run is in the ignored test, it is slow in a debug build).
//! And (ignored unless `SBMM_JS_REF_ACCUM` names a file) the JavaScript
//! itself, value by value:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/accum_ref.mjs /tmp/accum_ref.json
//! SBMM_JS_REF_ACCUM=/tmp/accum_ref.json cargo test -p sbmm-kernels --release --test accum -- --ignored --nocapture
//! ```
//!
//! Run with `-- --nocapture` to see the numbers.

mod support;

use sbmm_kernels::accum::{LabelSum, Probe, StreamEnd};
use sbmm_kernels::drainage::DrainConduit;
use sbmm_kernels::geom::js_atan2;
use sbmm_kernels::job::grid_spec;
use sbmm_kernels::network::{Link, Network, Node, CAPTURE_FT};
use sbmm_kernels::overtop::conduits_for;
use sbmm_kernels::{accum, drainage, AccumConduit, AccumJob, AccumMethod, AccumResult, DrainageJob, DrainageResult, Grid, LabelRaster};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use support::{check, hypot, read_json, stack};

const AC: f64 = 43560.0;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<52} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}

/// `accGrid(w, h, cell, f)` of the harness: a whole grid at the origin.
fn acc_grid(w: usize, h: usize, cell: f64, f: impl Fn(f64, f64) -> f64) -> Grid {
    let mut z = vec![0f32; w * h];
    for j in 0..h { for i in 0..w { z[j * w + i] = f(i as f64, j as f64) as f32; } }
    Grid::whole(0.0, 0.0, cell, w, h, z)
}

fn run(job: &AccumJob) -> AccumResult { accum(job).expect("no in-degree overflow") }

fn method_of(s: &str) -> AccumMethod { if s == "d8" { AccumMethod::D8 } else { AccumMethod::Dinf } }

// ===================== §13.1 conservation ==================================

/// A plane tilted to the east: every interior cell drains east, so the
/// accumulation at column i is i cells (the edge column drains off the model).
#[test]
fn conservation_on_a_tilted_plane() {
    let (w, h, cell) = (40, 30, 10.0);
    let a2 = cell * cell;
    let g = acc_grid(w, h, cell, |i, _| 100.0 - i * 0.5);
    for m in ["d8", "dinf"] {
        let mut job = AccumJob::new(&g);
        job.method = method_of(m);
        job.probes = vec![[38.0 * cell, 15.0 * cell], [20.0 * cell, 15.0 * cell]];
        let r = run(&job);
        exact(&format!("{m}: the method it was asked for"), r.method.as_str(), m);
        check(&format!("{m}: what leaves = the surveyed area"), r.exit_total_ft2, r.surveyed_area_ft2, 1e-6);
        check("  and that is the whole plane", r.surveyed_area_ft2, (w * h) as f64 * a2, 1e-6);
        check("  accumulation at column 38", r.probes[0].as_ref().unwrap().acc_ft2, 38.0 * a2, 1e-6);
        check("  accumulation at column 20", r.probes[1].as_ref().unwrap().acc_ft2, 20.0 * a2, 1e-6);
        exact("  no loops", r.loops, 0);
        exact("  no flats", r.flats, 0);
    }
}

// ===================== §13.2 Tarboton's proportions ========================

/// On a plane tilted at angle `a` into the north-east quadrant the water
/// leaving a square splits between its north and east edges as sin a : cos a
/// (±0.05, rounded to three places, as the harness compares it).
#[test]
fn dinf_proportions_are_tarbotons() {
    let (n, cell) = (41usize, 10.0);
    let split = |deg: f64, m: AccumMethod| -> (f64, i64) {
        let a = deg * std::f64::consts::PI / 180.0;
        let g = acc_grid(n, n, cell, |i, j| 100.0 - (i * a.cos() + j * a.sin()) * 0.4);
        let mut probes = Vec::new();
        for j in 0..n { probes.push([(n - 1) as f64 * cell, j as f64 * cell]); }
        for i in 0..n - 1 { probes.push([i as f64 * cell, (n - 1) as f64 * cell]); }
        let mut job = AccumJob::new(&g);
        job.method = m;
        job.probes = probes;
        let r = run(&job);
        let (mut east, mut north) = (0.0, 0.0);
        for (k, p) in r.probes.iter().enumerate() {
            let v = p.as_ref().map_or(0.0, |p| p.acc_ft2);
            if k < n { east += v; } else { north += v; }
        }
        (north / (north + east), r.loops)
    };
    for deg in [0.0, 22.5, 45.0] {
        let a: f64 = deg * std::f64::consts::PI / 180.0;
        let want = a.sin() / (a.sin() + a.cos());
        let (fd, loops) = split(deg, AccumMethod::Dinf);
        let (f8, _) = split(deg, AccumMethod::D8);
        let r3 = |v: f64| sbmm_kernels::js_to_fixed(v, 3);
        check(&format!("plane at {deg} deg: the north edge's share"), r3(fd), r3(want), 0.05);
        println!("    D8 answers {f8:.3} on the same surface");
        exact("  no loops on the plane", loops, 0);
    }
}

// ===================== §13.3 divergence ====================================

/// On a cone D8 braids the radial dispersion into channels; D-infinity must
/// report a lower peak on the same surface, and both conserve.
#[test]
fn dinf_spreads_where_d8_cannot() {
    let (n, cell) = (61usize, 5.0);
    let g = acc_grid(n, n, cell, |i, j| 100.0 - hypot(i - 30.0, j - 30.0) * 0.5);
    let mut ja = AccumJob::new(&g);
    ja.method = AccumMethod::D8;
    let a = run(&ja);
    let b = run(&AccumJob::new(&g));
    println!("  D8 peak {} ft2, D-infinity peak {} ft2", a.max_acc_ft2, b.max_acc_ft2);
    assert!(b.max_acc_ft2 < a.max_acc_ft2, "D-infinity's peak on a cone is below D8's");
    check("both still conserve the plane", b.exit_total_ft2, b.surveyed_area_ft2, 1e-6);
    check("  and so does D8", a.exit_total_ft2, a.surveyed_area_ft2, 1e-6);
}

// ===================== §13.4 streams and Strahler ==========================

fn y_grid() -> Grid {
    acc_grid(121, 81, 10.0, |i, j| {
        let trunk = (i - 60.0).abs() * 0.5 + j * 0.15;
        let arm_l = ((i - 60.0) + (j - 40.0) * 0.8).abs() * 0.5 + j * 0.15;
        let arm_r = ((i - 60.0) - (j - 40.0) * 0.8).abs() * 0.5 + j * 0.15;
        100.0 + if j > 40.0 { arm_l.min(arm_r) } else { trunk }
    })
}

/// Two channels meeting in a Y: at least three links, a second-order trunk,
/// every link ending in a sink, a conduit or a junction, accumulation rising
/// down every link, the threshold reported in acres.
#[test]
fn streams_and_strahler_order() {
    let g = y_grid();
    let mut job = AccumJob::new(&g);
    job.method = AccumMethod::D8;
    job.stream_threshold_ft2 = 30000.0;
    let r = run(&job);
    println!("  {} links, {} stream cells, {} ft, orders {:?}", r.stream_count, r.stream_cells, r.stream_length_ft, r.orders);
    assert!(r.stream_count >= 3, "the Y has channels");
    assert!(r.max_order >= 2, "a second-order trunk below the junction");
    assert!(r.streams.iter().all(|s| matches!(s.ends, StreamEnd::Sink | StreamEnd::Conduit | StreamEnd::Junction)),
            "every link ends in a sink, a conduit or a junction");
    assert!(r.streams.iter().all(|s| s.acc_max_ft2 >= s.acc_min_ft2), "accumulation rises down every link");
    check("  the threshold is reported in acres", r.threshold_ac, 30000.0 / AC, 1e-9);
    let by_order: usize = r.orders.iter().map(|o| o.1).sum();
    exact("  the order histogram counts every stream cell", by_order, r.stream_cells);
}

// ===================== §13.5 a conduit carries the accumulation ============

/// A pipe from a closed bowl to open ground moves the bowl's whole area across
/// the divide; with no pipe the outlet keeps only its own hillside.
#[test]
fn a_conduit_carries_the_accumulation() {
    let (w, h, cell) = (60usize, 30usize, 10.0);
    let a2 = cell * cell;
    let g = acc_grid(w, h, cell, |i, j| {
        if i < 24.0 { 100.0 + hypot(i - 12.0, j - 15.0) * 0.4 }
        else if i < 28.0 { 130.0 - (i - 24.0) * 0.5 }
        else { 120.0 - (i - 28.0) * 0.5 }
    });
    let probes = vec![[40.0 * cell, 15.0 * cell], [12.0 * cell, 15.0 * cell]];
    let mut ja = AccumJob::new(&g);
    ja.method = AccumMethod::D8;
    ja.conduits = vec![AccumConduit { id: "pipe".into(), ix: 12.0 * cell, iy: 15.0 * cell, rim: 100.0,
                                      ox: 40.0 * cell, oy: 15.0 * cell, next: None, outfall: false }];
    ja.probes = probes.clone();
    let a = run(&ja);
    let mut jb = AccumJob::new(&g);
    jb.method = AccumMethod::D8;
    jb.probes = probes;
    let b = run(&jb);
    let pa = a.probes[0].as_ref().unwrap().acc_ft2;
    let pb = b.probes[0].as_ref().unwrap().acc_ft2;
    println!("  outlet with the pipe {} cells, without {} cells, bowl floor {} cells, pipe cells {}",
             pa / a2, pb / a2, a.probes[1].as_ref().unwrap().acc_ft2 / a2, a.pipe_cells);
    assert!(pa / a2 > 200.0, "the pipe delivers the bowl to its outlet");
    assert!(pb < pa, "with no pipe the outlet has only its own hillside");
    exact("  the pipe is reported", a.conduits, 1);
    assert!(a.pipe_cells >= 1, "its capture cells are counted");
    check("  both still conserve", a.exit_total_ft2, a.surveyed_area_ft2, 1e-6);
    // an empty conduit list is the no-conduit run to the bit
    let mut je = jb.clone();
    je.conduits = Vec::new();
    assert_eq!(run(&je), b, "an empty conduit list = no conduits");
}

// ===================== §13.6 the display raster ============================

/// Decimated by the MAXIMUM over each block: the decimated raster's peak is
/// the full-resolution peak, and sca is accumulation per unit width.
#[test]
fn the_display_raster_keeps_the_channels() {
    let g = acc_grid(121, 81, 10.0, |i, j| 100.0 + (i - 60.0).abs() * 0.5 + j * 0.15);
    let mut jf = AccumJob::new(&g);
    jf.method = AccumMethod::D8;
    let full = run(&jf);
    let mut jd = jf.clone();
    jd.stride = 4;
    let dec = run(&jd);
    let peak = dec.acc.iter().fold(f64::NEG_INFINITY, |m, &v| m.max(v as f64));
    check("the decimated raster's peak is the real peak", peak, full.max_acc_ft2, 1e-6);
    exact("  its width", dec.dw, 121usize.div_ceil(4));
    exact("  the channel mask is the same shape", dec.channel_mask.len(), dec.acc.len());
    check("  specific catchment area is accumulation per unit width", dec.sca[0] as f64 * dec.cell, dec.acc[0] as f64, 1e-6);
}

/// The atan2 the D-infinity split uses is V8's, not the platform's: spot values.
#[test]
fn atan2_spot_values() {
    exact("atan2(1, 1)", js_atan2(1.0, 1.0), std::f64::consts::FRAC_PI_4);
    exact("atan2(0, -1)", js_atan2(0.0, -1.0), std::f64::consts::PI);
    exact("atan2(-0, 1)", js_atan2(-0.0, 1.0).to_bits(), (-0.0f64).to_bits());
    exact("atan2(1, 0)", js_atan2(1.0, 0.0), std::f64::consts::FRAC_PI_2);
    assert!(js_atan2(f64::NAN, 1.0).is_nan());
    for k in 1..200 {
        let (y, x) = ((k as f64 * 0.37).sin() * 3.0, (k as f64 * 0.11).cos() * 2.0);
        assert!((js_atan2(y, x) - y.atan2(x)).abs() <= 4e-16 * 4.0, "within an ulp or two of the platform");
    }
}

// ===================== §11.8 the identity, at 4 ft =========================

/// `data/storm_network.json` as the structs, prepared over the whole stack
/// (as tests/overtop.rs builds it).
fn network() -> &'static Network {
    static N: OnceLock<Network> = OnceLock::new();
    N.get_or_init(|| {
        let d = read_json("data/storm_network.json");
        let opt = |v: &Value| v.as_f64();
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

/// The harness's `drainConduits(M, grid)` (js/storm.js mapConduits): every
/// conduit whose inlet is in the grid's box, `outfall` where it discharges at
/// an outfall node, and the v22 §S trunk rule — several conduits discharging
/// at ONE outfall node are one outlet: the trunk is the candidate the most
/// chains end at, and the others are routed into it through `next`.
fn drain_conduits(g: &Grid) -> Vec<AccumConduit> {
    let net = network();
    let (gx, gy) = g.origin();
    let bbox = [gx, gy, gx + g.sw as f64 * g.cell, gy + g.sh as f64 * g.cell];
    let link = |id: &str| net.links.iter().find(|l| l.id == id).unwrap();
    let mut cds: Vec<AccumConduit> = conduits_for(net, bbox, &[]).into_iter().map(|c| {
        let to = &net.nodes[link(&c.id).to];
        AccumConduit { id: c.id, ix: c.ix, iy: c.iy, rim: c.rim, ox: c.ox, oy: c.oy, next: c.next, outfall: to.kind == "outfall" }
    }).collect();
    // the outfall nodes, in the order their first conduit appears
    let mut at: Vec<(String, Vec<String>)> = Vec::new();
    for c in &cds {
        if !c.outfall { continue; }
        let to = net.nodes[link(&c.id).to].id.clone();
        match at.iter_mut().find(|e| e.0 == to) { Some(e) => e.1.push(c.id.clone()), None => at.push((to, vec![c.id.clone()])) }
    }
    for (_, ids) in at {
        if ids.len() < 2 { continue; }
        let by = |cds: &Vec<AccumConduit>, k: &str| cds.iter().rposition(|q| q.id == k);
        let mut tally: Vec<usize> = vec![0; ids.len()];
        for c in &cds {
            let mut k = Some(c.id.clone());
            let mut seen: Vec<String> = Vec::new();
            while let Some(kk) = k.clone() {
                let Some(p) = by(&cds, &kk) else { break };
                if seen.contains(&kk) { break; }
                seen.push(kk.clone());
                if cds[p].outfall { break; }
                k = cds[p].next.clone();
            }
            if let Some(kk) = k { if let Some(q) = ids.iter().position(|x| *x == kk) { tally[q] += 1; } }
        }
        let mut best = 0;
        for q in 0..ids.len() { if tally[q] > tally[best] { best = q; } }
        for (q, id) in ids.iter().enumerate() {
            if q == best { continue; }
            if let Some(p) = by(&cds, id) { cds[p].outfall = false; cds[p].next = Some(ids[best].clone()); }
        }
    }
    cds
}

/// The same list as the drainage kernel takes it (`next` an index: the LAST
/// conduit of that id, as the kernel's `cdIx` keeps it).
fn as_drain(cds: &[AccumConduit]) -> Vec<DrainConduit> {
    cds.iter().map(|c| DrainConduit {
        ix: c.ix, iy: c.iy, rim: c.rim, ox: c.ox, oy: c.oy, outfall: c.outfall,
        next: c.next.as_deref().and_then(|n| cds.iter().rposition(|q| q.id == n)),
    }).collect()
}

fn lake_ring() -> Vec<[f64; 2]> {
    let gis = read_json("data/design_gis.json");
    let f = gis["features"].as_array().unwrap().iter()
        .find(|f| f["properties"]["layer"] == "water" && f["properties"]["name"] == "Clear Lake").expect("Clear Lake");
    support::pts2(&f["geometry"]["coordinates"][0])
}

/// The harness's `decimateGrid(g, s)` (js/jobs.js subGrid): every s-th node.
fn decimate(g: &Grid, s: usize) -> Grid {
    let (w, h) = (g.sw.div_ceil(s), g.sh.div_ceil(s));
    let mut z = vec![0f32; w * h];
    for j in 0..h {
        let src = (g.sh - 1).min(j * s) * g.sw;
        for i in 0..w { z[j * w + i] = g.z[src + (g.sw - 1).min(i * s)]; }
    }
    Grid::whole(g.x0, g.y0, g.cell * s as f64, w, h, z)
}

fn site_grid(res: usize) -> Grid {
    let full = grid_spec(&stack()[2], None, 0).unwrap();
    if res == 2 { full } else { decimate(&full, res / 2) }
}

fn drainage_map(g: &Grid, cds: &[AccumConduit]) -> DrainageResult {
    let mut dj = DrainageJob::new(g);
    dj.conduits = as_drain(cds);
    dj.capture_ft = 3.0;
    dj.lake_ring = Some(lake_ring());
    dj.max_polys = 0;
    drainage(&dj)
}

fn labels_of(d: &DrainageResult) -> LabelRaster<'_> {
    LabelRaster { data: &d.labels, w: d.dw, h: d.dh, cell: d.cell * d.stride as f64, x0: d.x0, y0: d.y0 }
}

/// Every probe point along every outlet's longest flow path (one run, not
/// one per path: a probe reads the raster and nothing else).
fn path_probes(d: &DrainageResult) -> (Vec<[f64; 2]>, Vec<usize>) {
    let mut pts = Vec::new();
    let mut lens = Vec::new();
    for s in &d.sinks {
        if s.path.len() < 3 { continue; }
        lens.push(s.path.len());
        pts.extend_from_slice(&s.path);
    }
    (pts, lens)
}

/// §11.8 at the field run's 4 ft: D8 conserves, is acyclic and complete, and
/// what leaves the model summed by the drainage map's label IS each outlet's
/// area, to the CELL; accumulation never falls along any outlet's longest flow
/// path; D-infinity is acyclic too and within the harness's 3 %.
#[test]
fn identity_against_the_drainage_map_at_4ft() {
    let g = site_grid(4);
    let cds = drain_conduits(&g);
    let d = drainage_map(&g, &cds);
    let a2 = g.cell * g.cell;
    println!("  4-ft site {}x{}, {} conduits, {} outlets, loops {}, flats {}", g.sw, g.sh, cds.len(), d.sinks.len(), d.loops, d.flats);
    let (pp, lens) = path_probes(&d);
    let mut job = AccumJob::new(&g);
    job.method = AccumMethod::D8;
    job.conduits = cds.clone();
    job.labels = Some(labels_of(&d));
    job.probes = pp.clone();
    let a8 = run(&job);
    exact("the D8 field is acyclic", a8.loops, 0);
    exact("  and complete", a8.flats, 0);
    check("every square foot leaves the model exactly once (ac)", a8.exit_total_ft2 / AC, a8.surveyed_area_ft2 / AC, 0.001);
    exact("  over the drainage map's own surveyed ground (cells)", a8.surveyed_cells, d.surveyed);
    for s in &d.sinks {
        let b = a8.by_label.iter().find(|q| q.label == s.label);
        let got = b.map_or(-1.0, |b| b.area_ft2 / a2);
        println!("    outlet label {:>3} {:?}: accumulation {} cells, map {} cells ({:.2} ac)", s.label, s.kind, got, s.cells, s.cells as f64 * a2 / AC);
        if (s.cells as f64) * a2 >= AC { assert!(b.is_some(), "an outlet over an acre has an exit sum"); }
        if let Some(b) = b { exact("    accumulation = its catchment, to the cell", b.area_ft2, s.cells as f64 * a2); }
    }
    let sum_by: f64 = a8.by_label.iter().map(|b| b.area_ft2).sum();
    check("  the exit sums partition the surveyed ground (ac)", sum_by / AC, a8.surveyed_area_ft2 / AC, 1e-6);
    // monotone along every longest flow path
    let (mut k, mut steps, mut falls) = (0usize, 0usize, 0usize);
    for &n in &lens {
        for q in 1..n {
            if let (Some(p0), Some(p1)) = (&a8.probes[k + q - 1], &a8.probes[k + q]) {
                steps += 1;
                if p1.acc_ft2 - p0.acc_ft2 < -1e-6 { falls += 1; }
            }
        }
        k += n;
    }
    println!("  {steps} steps along {} longest paths, {falls} falls", lens.len());
    assert!(steps > 0);
    exact("accumulation never falls along a drainage flow path", falls, 0);
    println!("  D8: {} stream links, {:.2} mi, highest order {}, largest {:.2} ac", a8.stream_links, a8.stream_length_ft / 5280.0, a8.max_order, a8.max_acc_ac);
    assert!(a8.streams.iter().all(|s| matches!(s.ends, StreamEnd::Sink | StreamEnd::Conduit | StreamEnd::Junction)),
            "every stream link ends in a sink, a conduit or a junction");

    let mut jd = job.clone();
    jd.method = AccumMethod::Dinf;
    jd.probes = Vec::new();
    let ad = run(&jd);
    exact("the D-infinity field is acyclic too", ad.loops, 0);
    exact("  and complete", ad.flats, 0);
    let mut worst = 0f64;
    for s in d.sinks.iter().filter(|s| s.cells as f64 * a2 >= AC) {
        let b = ad.by_label.iter().find(|q| q.label == s.label).expect("an exit sum");
        worst = worst.max(100.0 * (b.area_ft2 - s.cells as f64 * a2).abs() / (s.cells as f64 * a2));
    }
    check("D-infinity agrees with the map to 3 % (worst outlet, %)", worst, 0.0, 3.0);
    check("  and it still conserves the site (ac)", ad.exit_total_ft2 / AC, ad.surveyed_area_ft2 / AC, 0.001);
}

// ===================== the JavaScript, value by value ======================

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
    /// number is compared by its bits.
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
    fn add(&mut self, o: Cmp) { self.n += o.n; self.diff += o.diff; self.max = self.max.max(o.max); self.first.extend(o.first); }
    fn report(&self, what: &str) {
        println!("  {:<30} {:>10} values, {:>4} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

fn f(v: f64) -> Value { if v.is_finite() { json!(v) } else { Value::Null } }

/// The two 32-bit hashes `accum_ref.mjs` takes of a raster's bytes.
fn hashes(bytes: &[u8]) -> [u32; 2] {
    let (mut h1, mut h2) = (0x811c9dc5u32, 0x01000193u32 ^ 0x5bd1e995u32);
    for &b in bytes {
        h1 = (h1 ^ b as u32).wrapping_mul(0x01000193);
        h2 = (h2 ^ b as u32).wrapping_mul(0x5bd1e995);
        h2 ^= h2 >> 15;
    }
    [h1, h2]
}

/// A raster the way `raster()` writes it: whole, or hashes and a sample.
fn raster(vals: &[f64], bytes: &[u8], limit: usize, step: usize) -> Value {
    if vals.len() <= limit { return Value::Array(vals.iter().map(|&v| f(v)).collect()); }
    let sample: Vec<Value> = vals.iter().step_by(step).map(|&v| f(v)).collect();
    json!({ "n": vals.len(), "hash": hashes(bytes), "sample": sample })
}

fn probe_v(p: &Option<Probe>) -> Value {
    match p {
        None => Value::Null,
        Some(p) => json!({ "x": f(p.x), "y": f(p.y), "acc_ft2": f(p.acc_ft2), "acc_ac": f(p.acc_ac), "stream": p.stream,
                           "order": p.order, "pond": p.pond.map_or(Value::Null, f), "conduit": p.conduit }),
    }
}
fn label_v(b: &LabelSum) -> Value { json!({ "label": b.label, "area_ft2": f(b.area_ft2), "cells": b.cells }) }

/// The result in the shape `accum_ref.mjs` writes.
fn ser(r: &AccumResult, limit: usize, step: usize) -> Value {
    let acc: Vec<f64> = r.acc.iter().map(|&v| v as f64).collect();
    let sca: Vec<f64> = r.sca.iter().map(|&v| v as f64).collect();
    let chan: Vec<f64> = r.channel_mask.iter().map(|&v| v as f64).collect();
    let fb = |v: &[f32]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let mut orders = Map::new();
    for (o, c) in &r.orders { orders.insert(o.to_string(), json!(c)); }
    json!({
        "method": r.method.as_str(), "cell": f(r.cell), "stride": r.stride, "w": r.dw, "h": r.dh, "dCell": f(r.d_cell),
        "x0": f(r.x0), "y0": f(r.y0), "gw": r.gw, "gh": r.gh,
        "acc": raster(&acc, &fb(&r.acc), limit, step), "sca": raster(&sca, &fb(&r.sca), limit, step),
        "channelMask": raster(&chan, &r.channel_mask, limit, step),
        "streams": r.streams.iter().map(|s| json!({
            "pts": s.pts.iter().map(|p| json!([f(p[0]), f(p[1])])).collect::<Vec<_>>(), "order": s.order,
            "ends": s.ends.as_str(), "length_ft": f(s.length_ft), "accMin_ft2": f(s.acc_min_ft2), "accMax_ft2": f(s.acc_max_ft2) })).collect::<Vec<_>>(),
        "streamCount": r.stream_count, "streamLinks": r.stream_links, "streamCells": r.stream_cells,
        "streamLength_ft": f(r.stream_length_ft), "maxOrder": r.max_order, "orders": orders,
        "threshold_ft2": f(r.threshold_ft2), "threshold_ac": f(r.threshold_ac),
        "probes": r.probes.iter().map(probe_v).collect::<Vec<_>>(),
        "byLabel": r.by_label.iter().map(label_v).collect::<Vec<_>>(),
        "maxAcc_ft2": f(r.max_acc_ft2), "maxAcc_ac": f(r.max_acc_ac),
        "surveyedCells": r.surveyed_cells, "surveyedArea_ft2": f(r.surveyed_area_ft2),
        "exitTotal_ft2": f(r.exit_total_ft2), "exitCells": r.exit_cells,
        "loops": r.loops, "flats": r.flats, "pondSinks": r.pond_sinks, "pipeCells": r.pipe_cells, "conduits": r.conduits,
    })
}

fn conduit_of(v: &Value) -> AccumConduit {
    let n = |k: &str| v[k].as_f64().unwrap_or(f64::NAN);
    AccumConduit { id: v["id"].as_str().unwrap().into(), ix: n("ix"), iy: n("iy"), rim: n("rim"), ox: n("ox"), oy: n("oy"),
                   next: v["next"].as_str().map(|s| s.to_string()), outfall: v["outfall"].as_bool().unwrap_or(false) }
}
fn conduit_v(c: &AccumConduit) -> Value {
    json!({ "id": c.id, "ix": f(c.ix), "iy": f(c.iy), "rim": f(c.rim), "ox": f(c.ox), "oy": f(c.oy),
            "next": c.next, "outfall": c.outfall })
}
fn pts_of(v: &Value) -> Vec<[f64; 2]> {
    v.as_array().map_or(Vec::new(), |a| a.iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect())
}
fn special(v: &Value) -> f64 {
    match v {
        Value::String(s) => match s.as_str() { "nan" => f64::NAN, "-0" => -0.0, "inf" => f64::INFINITY, "-inf" => f64::NEG_INFINITY, _ => panic!("{s}") },
        _ => v.as_f64().unwrap(),
    }
}

#[test]
#[ignore = "needs SBMM_JS_REF_ACCUM: the output of tests/support/accum_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_ACCUM").expect("set SBMM_JS_REF_ACCUM");
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let limit = refv["limit"].as_u64().unwrap() as usize;
    let step = refv["step"].as_u64().unwrap() as usize;
    let mut total = Cmp::default();

    println!("Math.atan2");
    {
        let mut c = Cmp::default();
        for (k, t) in refv["atan2"].as_array().unwrap().iter().enumerate() {
            let (y, x, r) = (special(&t[0]), special(&t[1]), special(&t[2]));
            let mine = js_atan2(y, x);
            c.n += 1;
            if mine.to_bits() != r.to_bits() && !(mine.is_nan() && r.is_nan()) {
                c.diff += 1;
                c.max = c.max.max((mine - r).abs());
                if c.first.len() < 12 { c.first.push(format!("atan2[{k}]({y:?}, {x:?}): rust {mine:?} js {r:?}")); }
            }
        }
        c.report("atan2");
        total.add(c);
    }

    println!("the synthetic surfaces (§13)");
    for s in refv["synth"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let gv = &s["grid"];
        let (w, h) = (gv["w"].as_u64().unwrap() as usize, gv["h"].as_u64().unwrap() as usize);
        let z: Vec<f32> = gv["z"].as_array().unwrap().iter().map(|v| v.as_f64().map_or(f32::NAN, |x| x as f32)).collect();
        let g = Grid::whole(0.0, 0.0, gv["cell"].as_f64().unwrap(), w, h, z);
        let jv = &s["job"];
        let mut job = AccumJob::new(&g);
        job.method = method_of(jv["method"].as_str().unwrap_or("dinf"));
        if let Some(v) = jv["stride"].as_u64() { job.stride = v as usize; }
        if let Some(v) = jv["streamThreshold_ft2"].as_f64() { job.stream_threshold_ft2 = v; }
        if let Some(v) = jv["captureFt"].as_f64() { job.capture_ft = v; }
        if let Some(c) = jv["conduits"].as_array() { job.conduits = c.iter().map(conduit_of).collect(); }
        job.probes = pts_of(&jv["probes"]);
        let r = run(&job);
        let mut c = Cmp::default();
        c.walk(name, &ser(&r, limit, step), &s["result"]);
        c.report(name);
        total.add(c);
    }

    println!("the site");
    let mut drains: Vec<(usize, Grid, Vec<AccumConduit>, DrainageResult)> = Vec::new();
    for e in refv["site"].as_array().unwrap() {
        let res = e["res"].as_u64().unwrap() as usize;
        if e.get("drain").is_none() { continue; }
        let t0 = std::time::Instant::now();
        let g = site_grid(res);
        let cds = drain_conduits(&g);
        let d = drainage_map(&g, &cds);
        println!("  {res}-ft drainage map natively in {:.2} s", t0.elapsed().as_secs_f64());
        let mut c = Cmp::default();
        let js_cds: Vec<Value> = e["conduits"].as_array().unwrap().iter().map(|v| conduit_v(&conduit_of(v))).collect();
        c.walk(&format!("{res}ft conduits"), &Value::Array(cds.iter().map(conduit_v).collect()), &Value::Array(js_cds));
        let lab: Vec<f64> = d.labels.iter().map(|&v| v as f64).collect();
        let lb: Vec<u8> = d.labels.iter().flat_map(|x| x.to_le_bytes()).collect();
        c.walk(&format!("{res}ft drainage labels"), &raster(&lab, &lb, limit, step), &e["drain"]["labels"]);
        let sinks: Vec<Value> = d.sinks.iter().map(|s| json!({ "label": s.label, "cells": s.cells, "area_ft2": f(s.cells as f64 * d.cell * d.cell), "pathN": s.path.len() })).collect();
        let js_sinks: Vec<Value> = e["drain"]["sinks"].as_array().unwrap().iter()
            .map(|s| json!({ "label": s["label"], "cells": s["cells"], "area_ft2": s["area_ft2"], "pathN": s["pathN"] })).collect();
        c.walk(&format!("{res}ft drainage sinks"), &Value::Array(sinks), &Value::Array(js_sinks));
        c.report(&format!("{res}-ft inputs"));
        total.add(c);
        drains.push((res, g, cds, d));
    }
    let mut times: Vec<String> = Vec::new();
    for e in refv["site"].as_array().unwrap() {
        if e.get("drain").is_some() { continue; }
        let name = e["name"].as_str().unwrap();
        let res = e["res"].as_u64().unwrap() as usize;
        let storm = e["storm"].as_bool().unwrap();
        let (_, g, cds, d) = drains.iter().find(|q| q.0 == res).expect("the drainage map at that resolution");
        let mut job = AccumJob::new(g);
        job.method = method_of(e["method"].as_str().unwrap());
        job.stride = e["stride"].as_u64().unwrap() as usize;
        job.capture_ft = 3.0;
        job.stream_threshold_ft2 = 5.0 * AC;
        if storm { job.conduits = cds.clone(); job.labels = Some(labels_of(d)); }
        job.probes = pts_of(&e["probes"]);
        let t0 = std::time::Instant::now();
        let r = run(&job);
        let secs = t0.elapsed().as_secs_f64();
        times.push(format!("{name}: native {:.2} s, JavaScript {:.2} s", secs, e["ms"].as_f64().unwrap() / 1000.0));
        let mut c = Cmp::default();
        c.walk(name, &ser(&r, limit, step), &e["result"]);
        c.report(name);
        total.add(c);

        // the recorded numbers, at 2 ft with the storm network, D8
        if res == 2 && storm && job.method == AccumMethod::D8 {
            let nb = e["nBarrels"].as_u64().unwrap() as usize;
            let barrel: f64 = r.probes.iter().take(nb).map(|p| p.as_ref().map_or(0.0, |p| p.acc_ft2)).sum();
            check("the accumulation at the two barrels (ac, recorded 84.09)", barrel / AC, 84.09, 0.3);
            check("the largest accumulation on the site (ac, recorded 197.82)", r.max_acc_ac, 197.82, 1.0);
            check("the stream network's length (mi, recorded 12.10)", r.stream_length_ft / 5280.0, 12.10, 0.05);
            exact("its highest Strahler order (recorded)", r.max_order, 4);
            for (kind, rec) in [(sbmm_kernels::drainage::SinkKind::Lake, 403.05), (sbmm_kernels::drainage::SinkKind::Off, 293.45),
                                (sbmm_kernels::drainage::SinkKind::Outfall, 282.00)] {
                let s = d.sinks.iter().find(|s| s.kind == kind).expect("the outlet");
                let b = r.by_label.iter().find(|q| q.label == s.label).expect("its exit sum");
                check(&format!("{kind:?}: accumulation (ac, recorded {rec})"), b.area_ft2 / AC, rec, 0.05);
                exact(&format!("{kind:?}: = the drainage map's cells"), b.area_ft2, s.cells as f64 * d.cell * d.cell);
            }
        }
        if res == 2 && storm && job.method == AccumMethod::Dinf {
            let mut worst = 0f64;
            for s in d.sinks.iter().filter(|s| s.cells as f64 * d.cell * d.cell >= AC) {
                let area = s.cells as f64 * d.cell * d.cell;
                let b = r.by_label.iter().find(|q| q.label == s.label).expect("an exit sum");
                worst = worst.max(100.0 * (b.area_ft2 - area).abs() / area);
            }
            check("D-infinity within 3 % of the map on the outlets (%)", worst, 0.0, 3.0);
        }
    }
    for t in &times { println!("  {t}"); }
    total.report("ALL");
    assert_eq!(total.diff, 0, "values that are not bit-identical");
}
