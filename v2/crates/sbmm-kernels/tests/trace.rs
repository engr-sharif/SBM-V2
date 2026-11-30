//! The raindrop chained across windows (`js/water.js` traceRun) and the storm
//! network's host rules (`js/storm.js`), against the numbers
//! `test/kernels.mjs`'s storm section records, with the harness's own
//! tolerances; then three identities:
//!
//! * a ground-only trace that stays in one window IS the single kernel run,
//!   and the storm switch off IS no network at all;
//! * driving the [`Tracer`] a window at a time, with grids populated only over
//!   what it says it needs, gives exactly the whole-grid trace;
//! * (ignored unless `SBMM_JS_REF_TRACE` names a file) the app's own host code
//!   — js/storm.js and js/water.js traceRun, run in node by
//!   `tests/support/trace_ref.mjs` — gives the same runs:
//!
//! ```text
//! node v2/crates/sbmm-kernels/tests/support/trace_ref.mjs /tmp/trace_ref.json
//! SBMM_JS_REF_TRACE=/tmp/trace_ref.json cargo test -p sbmm-kernels --test trace -- --ignored --nocapture
//! ```

mod support;

use sbmm_kernels::flowpath::Reason;
use sbmm_kernels::job::{dem_at, grid_spec};
use sbmm_kernels::network::{Link, Network, Node, CAPTURE_FT};
use sbmm_kernels::trace::{trace, Trace, TraceOptions, Tracer, HALF_COARSE, HALF_FINE};
use sbmm_kernels::{flowpath, js_to_fixed, FlowJob, Grid};
use serde_json::Value;
use std::sync::OnceLock;
use support::{check, hypot, read_json, stack};

// ------------------------------------------------------------ the network --

fn opt(v: &Value) -> Option<f64> { v.as_f64() }

/// `data/storm_network.json` as the structs, prepared over the whole stack.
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
                // js/storm.js labelOf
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

fn node(id: &str) -> usize { network().nodes.iter().position(|n| n.id == id).unwrap() }
fn link(id: &str) -> usize { network().links.iter().position(|n| n.id == id).unwrap() }
fn xy(id: &str) -> (f64, f64) { let n = &network().nodes[node(id)]; (n.x, n.y) }
fn ids(t: &Trace) -> String {
    t.legs.iter().map(|l| network().links[l.link].id.as_str()).collect::<Vec<_>>().join(",")
}
fn chain(list: &[&str]) -> f64 { list.iter().map(|id| network().links[link(id)].length_ft).sum() }
fn run(x: f64, y: f64, storm: bool) -> Trace {
    trace(stack(), Some(network()), x, y, TraceOptions { storm, ..TraceOptions::default() }).expect("a run")
}
fn dist(name: &str, x: f64, y: f64, rx: f64, ry: f64, tol: f64) { check(name, hypot(x - rx, y - ry), 0.0, tol); }
fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<36} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
/// Field-for-field identity of two runs. The Debug text of an f64 is its
/// shortest round-trip decimal, so equal text is equal bits (NaN included,
/// which `==` would call different).
fn same(a: &Trace, b: &Trace) -> bool { format!("{a:?}") == format!("{b:?}") }

const S8_CHAIN: [&str; 10] = ["road_drain_8_9", "road_drain_9_10", "road_drain_10_11", "road_drain_11_12",
    "road_drain_12_13", "road_drain_13_14", "road_drain_14_15", "road_drain_15_branch", "branch", "storm_main_lower"];
const WL: (f64, f64) = (6372119.56, 2127446.20);
const LAKE_END: (f64, f64) = (6371177.0, 2127474.0);

// ---------------------------------------------------------------- rounding --

/// `toFixed` breaks an exact tie upwards and works on the exact value.
#[test]
fn to_fixed_is_javascripts() {
    for (v, d, want) in [(0.125, 2, 0.13), (1.005, 2, 1.0), (-0.125, 2, -0.13), (1336.875, 2, 1336.88),
                         (1336.625, 2, 1336.63), (2.5, 0, 3.0), (1344.6649999, 2, 1344.66), (25.55, 1, 25.6),
                         (0.0, 2, 0.0), (812.25, 1, 812.3)] {
        assert_eq!(js_to_fixed(v, d), want, "({v}).toFixed({d})");
    }
}

/// `gridSpec` over a grid that is already a window gives what the whole grid
/// gives, wherever the request lies inside the populated window.
#[test]
fn grid_spec_of_a_window() {
    let site = &stack()[2];
    let outer = grid_spec(site, Some([6371000.0, 2126000.0, 6373000.0, 2128000.0]), 2).unwrap();
    for b in [[6371500.3, 2126500.7, 6372400.1, 2127100.9], [6371000.0, 2126000.0, 6373000.0, 2128000.0]] {
        // Debug text, so NaN (NoData) compares equal to NaN
        for pad in [0, 2] {
            let (a, w) = (grid_spec(&outer, Some(b), pad).unwrap(), grid_spec(site, Some(b), pad).unwrap());
            assert!(a.z.iter().zip(&w.z).all(|(p, q)| p.to_bits() == q.to_bits()) && a.z.len() == w.z.len());
            assert_eq!((a.i0, a.j0, a.sw, a.sh, a.w, a.h, a.x0, a.y0, a.cell), (w.i0, w.j0, w.sw, w.sh, w.w, w.h, w.x0, w.y0, w.cell));
        }
    }
}

// ------------------------------------------------- §6.0 the sunken mouths --

#[test]
fn sunken_pipe_mouths() {
    let n = network();
    println!("§6.0  the sunken pipe mouths");
    exact("inlets moved", n.nodes.iter().filter(|q| q.mouth.is_some()).count(), 2);
    for (id, g, inv, x, y, z, d) in [("herman_pipe_n_inv", 1344.66, 1341.57, 6372065.0, 2127496.0, 1341.54, 25.6),
                                     ("herman_pipe_s_inv", 1344.80, 1341.53, 6372065.0, 2127497.0, 1341.50, 27.1)] {
        let m = n.nodes[node(id)].mouth.clone().expect("a mouth");
        check(&format!("{id} lidar ground"), js_to_fixed(m.ground_ft, 2), g, 0.02);
        check(&format!("{id} mouth moved"), js_to_fixed(m.moved_ft.unwrap(), 1), d, 0.2);
        dist(&format!("{id} mouth cell"), m.x, m.y, x, y, 1.5);
        check(&format!("{id} mouth cell z"), m.z.unwrap(), z, 0.02);
        assert!(m.z.unwrap() <= inv + 1e-9 && m.moved_ft.unwrap() <= 30.0 && !m.unfound);
        exact(&format!("{id} rim is still the survey's"), n.rim_for(node(id)), Some(inv));
    }
    for id in ["grate_8", "green_riser", "herman_pipe_n_end", "outfall"] {
        assert!(n.nodes[node(id)].mouth.is_none(), "{id} has no sunken invert and stays put");
    }
    let (cds, which) = n.conduits_for([6372000.0, 2127400.0, 6372100.0, 2127550.0], &|_| false);
    let k = which.iter().position(|&l| l == link("herman_pipe_n")).expect("herman_pipe_n is handed over");
    exact("conduitsFor hands the kernel the mouth", (cds[k].ix, cds[k].iy), (6372065.0, 2127496.0));
    exact("and the surveyed invert as its rim", cds[k].rim, 1341.57);
    // the rims: every lidar rim is a 0.01-ft value, as the app rounds it
    for q in &n.nodes {
        if let Some(r) = q.ground_ft { assert_eq!(js_to_fixed(r, 2), r, "{} rim is rounded", q.id); }
    }
    exact("herman_pipe_n continues into herman_main_n", n.next_of(link("herman_pipe_n")), Some(link("herman_main_n")));
    exact("herman_pipe_s continues into herman_main_s", n.next_of(link("herman_pipe_s")), Some(link("herman_main_s")));
}

/// A `next` is resolved inside the list handed over: a next conduit that is
/// off (broken or used) ends the chain.
#[test]
fn conduits_for_resolves_next_in_the_list() {
    let n = network();
    let bbox = [6371500.0, 2127000.0, 6374500.0, 2128500.0];
    let (cds, which) = n.conduits_for(bbox, &|_| false);
    let at = |id: &str| which.iter().position(|&l| l == link(id));
    let a = at("road_drain_8_9").unwrap();
    exact("road_drain_8_9 -> road_drain_9_10", cds[a].next, at("road_drain_9_10"));
    let off = link("road_drain_9_10");
    let (cds2, which2) = n.conduits_for(bbox, &|k| k == off);
    let a2 = which2.iter().position(|&l| l == link("road_drain_8_9")).unwrap();
    exact("with road_drain_9_10 off the chain ends", cds2[a2].next, None);
    assert!(!which2.contains(&off));
}

// ----------------------------------------------------- §6.5 the Spot 8 grate --

#[test]
fn spot8_grate() {
    let (x, y) = xy("grate_8");
    println!("§6.5  a drop at the Spot 8 grate");
    let s8 = run(x, y, true);
    exact("the chain it took", ids(&s8), S8_CHAIN.join(","));
    check("pipe_ft = the summed conduit lengths", s8.pipe_ft, chain(&S8_CHAIN), 0.5);
    exact("reason", s8.reason, Reason::Nodata);
    exact("outfall", s8.outfall, true);
    dist("ends in Clear Lake", s8.end[0], s8.end[1], LAKE_END.0, LAKE_END.1, 3.0);
    check("overland length (recorded)", s8.length_ft, 127.2, 1.0);

    let off = run(x, y, false);
    exact("drains off: no legs", off.legs.len(), 0);
    exact("drains off: reason", off.reason, Reason::Nodata);
    check("drains off: overland (recorded)", off.length_ft, 2233.8, 3.0);
    exact("drains off: it crosses the impoundment", off.ponds.iter().any(|p| p.cells > 200000), true);

    // every conduit broken is the drains-off answer; one broken, and the water
    // runs on to the next inlet downstream
    let all = TraceOptions { broken: (0..network().links.len()).collect(), ..TraceOptions::default() };
    let none = trace(stack(), Some(network()), x, y, all).unwrap();
    exact("every conduit broken: no legs", none.legs.len(), 0);
    check("and reproduces the drains-off answer", none.length_ft, off.length_ft, 0.01);
    let one = TraceOptions { broken: vec![link("road_drain_8_9")], ..TraceOptions::default() };
    let b = trace(stack(), Some(network()), x, y, one).unwrap();
    exact("one broken conduit: the next inlet downstream", network().links[b.legs[0].link].id.as_str(), "herman_pipe_s");
    assert!(!b.legs.iter().any(|l| l.link == link("road_drain_8_9")));
}

// --------------------------------------------------- §6.6 Frog / Green Pond --

#[test]
fn frog_pond_to_green_pond_to_the_road_drain() {
    let (x, y) = xy("frog_out");
    println!("§6.6  a drop at Frog Pond's low");
    let fr = run(x, y, true);
    let mut want = vec!["pond_culvert", "green_outlet"];
    want.extend_from_slice(&S8_CHAIN);
    exact("the chain it took", ids(&fr), want.join(","));
    check("pipe_ft = the summed conduit lengths", fr.pipe_ft, chain(&want), 0.5);
    let vias: Vec<&str> = fr.ponds.iter().filter_map(|p| p.via).map(|v| network().links[v].id.as_str()).collect();
    exact("the west pond drains through its FES", vias.join(","), "green_outlet".to_string());
    let wp = fr.ponds.iter().find(|p| p.via == Some(link("green_outlet"))).unwrap();
    check("the west pond's level = the FES rim", wp.level, network().rim_for(node("green_outlet_fes")).unwrap(), 0.05);
    let east = fr.ponds.iter().find(|p| p.via.is_none() && (p.level - 1402.44).abs() < 0.05);
    assert!(east.is_some_and(|e| e.level > wp.level), "the east lobe stops at its 1,402.44 saddle with no via");
    exact("it never enters the impoundment", fr.ponds.iter().any(|p| p.cells > 200000), false);
    exact("reason", fr.reason, Reason::Nodata);
    dist("ends in Clear Lake", fr.end[0], fr.end[1], LAKE_END.0, LAKE_END.1, 3.0);
    check("overland length (recorded)", fr.length_ft, 611.7, 3.0);
    check("the west pond's depth at overflow (recorded)", wp.depth_ft, 3.08, 0.05);

    let off = run(x, y, false);
    exact("drains off: no legs", off.legs.len(), 0);
    dist("drains off: leaves the survey to the north-east", off.end[0], off.end[1], 6375216.0, 2128916.0, 3.0);
    check("drains off: overland (recorded)", off.length_ft, 1447.4, 3.0);
}

// ------------------------------------------ §6.7 / §6.9 the Herman barrels --

#[test]
fn herman_pipe_discharge_and_both_barrels() {
    let (x, y) = xy("herman_pipe_n_end");
    println!("§6.7  the plotted west end of the North pipe");
    let hp = run(x, y, true);
    exact("the chain it took", ids(&hp), "herman_main_n".to_string());
    check("pipe_ft = E943E", hp.pipe_ft, chain(&["herman_main_n"]), 0.5);
    dist("ends in Clear Lake", hp.end[0], hp.end[1], LAKE_END.0, LAKE_END.1, 3.0);
    check("overland length (recorded)", hp.length_ft, 127.2, 1.0);
    let off = run(x, y, false);
    check("drains off: overland (recorded)", off.length_ft, 1064.0, 3.0);
    exact("drains off: no legs", off.legs.len(), 0);

    println!("§6.9  a drop at each barrel's mouth stays in pipe to the outfall");
    for (barrel, line) in [("herman_pipe_n", "herman_main_n"), ("herman_pipe_s", "herman_main_s")] {
        let m = network().nodes[network().links[link(barrel)].from].mouth.clone().unwrap();
        let d = run(m.x, m.y, true);
        exact(&format!("{barrel} chain"), ids(&d), format!("{barrel},{line}"));
        check(&format!("{barrel} pipe_ft"), d.pipe_ft, chain(&[barrel, line]), 0.5);
    }
}

// ---------------------------------------- §6.8 the Herman water-level shot --

#[test]
fn herman_water_level_drop() {
    println!("§6.8  a raindrop inside the Herman Impoundment");
    let hw = run(WL.0, WL.1, true);
    let pv = hw.ponds.iter().find(|p| p.via.is_some()).expect("a pond that leaves through a pipe");
    let via = network().links[pv.via.unwrap()].id.as_str();
    assert!(via == "herman_pipe_s" || via == "herman_pipe_n", "via {via}");
    check("pond level = the lower surveyed invert", pv.level, 1341.5, 0.05);
    check("  (recorded: 1,341.54 ft)", js_to_fixed(pv.level, 2), 1341.54, 0.005);
    let line = if via == "herman_pipe_s" { "herman_main_s" } else { "herman_main_n" };
    exact("the chain it took", ids(&hw), format!("{via},{line}"));
    check("pipe_ft = 16.5 + 795.7", hw.pipe_ft, chain(&[via, line]), 1.0);
    check("and that is 812.2 ft", hw.pipe_ft, 812.2, 0.2);
    exact("it ends at the outfall", hw.outfall, true);
    exact("reason", hw.reason, Reason::Nodata);
    dist("then overland to Clear Lake", hw.end[0], hw.end[1], LAKE_END.0, LAKE_END.1, 3.0);
    check("overland length (recorded)", hw.length_ft, 2623.9, 3.0);
    println!("  {} windows chained, cells {:?}", hw.hops + 1, hw.cells);

    let off = run(WL.0, WL.1, false);
    exact("drains off: no legs", off.legs.len(), 0);
    let big = off.ponds.iter().find(|p| p.cells > 200000 && p.depth_ft > 5.0).expect("the impoundment");
    check("drains off: fills to the lidar rim (recorded)", big.level, 1343.84, 0.02);
    check("drains off: overland (recorded)", off.length_ft, 3486.8, 3.0);
}

// ------------------------------------------------------------- identities --

/// A ground-only trace whose run stays in its first window is that one kernel
/// run (§6.1's swale drop, 1-ft grid).
#[test]
fn single_window_trace_is_the_kernel() {
    let d = read_json("test/fixtures/drop_ref.json");
    let (x, y) = (d["swale"]["drop"][0].as_f64().unwrap() - 0.5, d["swale"]["drop"][1].as_f64().unwrap() - 0.5);
    let t = trace(stack(), None, x, y, TraceOptions::default()).unwrap();
    let dem = dem_at(stack(), x, y).unwrap();
    assert_eq!(dem.cell, 1.0);
    let g = grid_spec(dem, Some([x - HALF_FINE, y - HALF_FINE, x + HALF_FINE, y + HALF_FINE]), 0).unwrap();
    let r = flowpath(&FlowJob::new(&g, x, y)).unwrap();
    assert!(r.reason != Reason::Window && r.reason != Reason::Conduit, "the run stays in its window");
    exact("hops", t.hops, 0);
    let pts: Vec<[f64; 2]> = r.pts.iter().map(|p| [p[0], p[1]]).collect();
    let zs: Vec<f64> = r.pts.iter().map(|p| p[2]).collect();
    assert_eq!(format!("{:?}", t.pts), format!("{pts:?}"));
    assert_eq!(format!("{:?}", t.zraw), format!("{zs:?}"));
    assert_eq!(format!("{:?}", t.ponds), format!("{:?}", r.ponds));
    exact("reason", t.reason, r.reason);
    assert_eq!(t.length_ft.to_bits(), r.length_ft.to_bits());
    assert_eq!(format!("{:?}", t.end), format!("{:?}", r.end));
    assert_eq!(t.steps, r.steps as i64);
    assert_eq!(t.z_last.unwrap().to_bits(), r.z_end_ft.to_bits());
    println!("  swale: {} pts, {:.1} ft, {:?} — identical to the single kernel run", t.pts.len(), t.length_ft, t.reason);
}

/// The storm switch off is exactly no network.
#[test]
fn storm_off_is_no_network() {
    for (x, y) in [xy("grate_8"), xy("frog_out"), WL, (6374800.2, 2129500.9)] {
        let off = trace(stack(), Some(network()), x, y, TraceOptions { storm: false, ..TraceOptions::default() }).unwrap();
        let none = trace(stack(), None, x, y, TraceOptions::default()).unwrap();
        assert!(same(&off, &none), "drop at {x},{y}");
        assert!(!off.storm && off.legs.is_empty());
    }
}

/// Window the stack to exactly `needs()` + 2 cells.
fn windowed(b: [f64; 4]) -> Vec<Grid> {
    stack().iter().filter_map(|g| grid_spec(g, Some(b), 2)).collect()
}

/// THE WINDOWED IDENTITY: a `Tracer` handed only the ground it asked for
/// gives exactly the whole-grid trace, field for field.
#[test]
fn windowed_tracer_equals_whole_grid_trace() {
    let cases: [(&str, (f64, f64), bool); 6] = [
        ("Herman water level, through the pipes (chains windows)", WL, true),
        ("Herman water level, drains off (chains windows)", WL, false),
        ("Spot 8 grate, pipe to an outfall off the lidar", xy("grate_8"), true),
        ("Frog Pond, two ponds and twelve pipes", xy("frog_out"), true),
        ("NE hills, runs to the hop limit", (6374800.2, 2129500.9), true),
        ("site west, ends on NoData", (6369400.1, 2125600.3), true),
    ];
    for (name, (x, y), storm) in cases {
        let opts = TraceOptions { storm, ..TraceOptions::default() };
        let whole = trace(stack(), Some(network()), x, y, opts.clone()).expect("a run");
        let mut t = Tracer::new(x, y, opts);
        let mut steps = 0;
        let mut cells = 0usize;
        loop {
            let b = t.needs();
            assert_eq!(b[2] - b[0], 2.0 * HALF_COARSE);
            let g = windowed(b);
            cells += g.iter().map(|q| q.z.len()).sum::<usize>();
            steps += 1;
            if t.advance(&g, Some(network())) { break; }
        }
        let part = t.finish().expect("a run");
        println!("  {name}: {} advances, {:.1} M cells handed over, {:?}, {} pts, {:.1} ft + {:.1} ft pipe",
                 steps, cells as f64 / 1e6, part.reason, part.pts.len(), part.length_ft, part.pipe_ft);
        assert!(same(&part, &whole), "{name}: windowed differs from whole");
        assert!(steps >= 1);
    }
    // the chained cases really did chain, and one ended on NoData
    let a = trace(stack(), Some(network()), WL.0, WL.1, TraceOptions::default()).unwrap();
    assert!(a.hops >= 3 && !a.legs.is_empty());
    let c = trace(stack(), Some(network()), 6369400.1, 2125600.3, TraceOptions::default()).unwrap();
    assert_eq!(c.reason, Reason::Nodata);
}

/// No ground under the point: nothing to report.
#[test]
fn no_ground_is_refused() {
    assert!(trace(stack(), Some(network()), 6370500.3, 2127000.7, TraceOptions::default()).is_none());
}

/// How long a chained trace takes (meaningful in a release build).
#[test]
fn timing() {
    let n = network();
    for (name, (x, y)) in [("Herman water level (5 windows, pipes)", WL), ("Spot 8 grate", xy("grate_8")),
                           ("NE hills (8 windows)", (6374800.2, 2129500.9))] {
        let t0 = std::time::Instant::now();
        let r = trace(stack(), Some(n), x, y, TraceOptions::default()).unwrap();
        println!("  {name}: {:.0} ms, {} windows, {} steps", t0.elapsed().as_secs_f64() * 1e3, r.hops + 1, r.steps);
    }
}

// ------------------------------------------------------- JavaScript identity --

fn num(v: &Value) -> f64 { v.as_f64().unwrap_or(f64::NAN) }
fn bits_eq(a: f64, b: f64) -> bool { a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) }
fn r(v: f64, d: usize) -> f64 { js_to_fixed(v, d) }
fn ro(v: Option<f64>, d: usize) -> Value { v.map_or(Value::Null, |x| Value::from(r(x, d))) }
fn same_num(name: &str, a: f64, b: &Value, bad: &mut Vec<String>) {
    let bv = num(b);
    if !(bits_eq(a, bv) || (a == 0.0 && bv == 0.0)) { bad.push(format!("{name}: {a} vs {bv}")); }
}
/// JSON values equal as the app's numbers: `6371275` and `6371275.0` are one
/// number (node writes a whole number without the point).
fn val_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(_), Value::Number(_)) => a.as_f64() == b.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| val_eq(p, q)),
        _ => a == b,
    }
}
fn same_val(name: &str, a: &Value, b: &Value, bad: &mut Vec<String>) {
    if !val_eq(a, b) { bad.push(format!("{name}: {a} vs {b}")); }
}
/// `decimate(a, n)` (js/water.js).
fn decimate(a: &[f64], n: usize) -> Vec<f64> {
    if a.len() <= n { return a.to_vec(); }
    (0..n).map(|i| a[sbmm_kernels::js_round((i * (a.len() - 1)) as f64 / (n - 1) as f64) as usize]).collect()
}

#[test]
#[ignore = "needs SBMM_JS_REF_TRACE: the output of tests/support/trace_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_TRACE").expect("set SBMM_JS_REF_TRACE");
    let js: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let n = network();
    let mut bad: Vec<String> = Vec::new();

    // the network's host state
    for q in &n.nodes {
        same_val(&format!("rim {}", q.id), &q.ground_ft.map_or(Value::Null, Value::from), &js["rims"][&q.id], &mut bad);
        let jm = &js["mouths"][&q.id];
        match &q.mouth {
            None => assert!(jm.is_null(), "{}: mouth presence", q.id),
            Some(m) => {
                same_num("mouth x", m.x, &jm["x"], &mut bad);
                same_num("mouth y", m.y, &jm["y"], &mut bad);
                same_val("mouth z", &ro(m.z, 2), &jm["z"], &mut bad);
                same_val("mouth moved", &ro(m.moved_ft, 1), &jm["moved"], &mut bad);
                same_val("mouth ground", &Value::from(r(m.ground_ft, 2)), &jm["ground"], &mut bad);
            }
        }
    }
    let (cds, which) = n.conduits_for([6371500.0, 2127000.0, 6374000.0, 2128500.0], &|_| false);
    let jc = js["conduitsFor"].as_array().unwrap();
    assert_eq!(cds.len(), jc.len(), "conduitsFor length");
    for ((c, &l), j) in cds.iter().zip(&which).zip(jc) {
        assert_eq!(n.links[l].id, j["id"].as_str().unwrap());
        for (a, k) in [(c.ix, "ix"), (c.iy, "iy"), (c.rim, "rim"), (c.ox, "ox"), (c.oy, "oy"), (c.len, "len")] {
            same_num(&format!("conduitsFor {} {k}", n.links[l].id), a, &j[k], &mut bad);
        }
        let nx = c.next.map(|q| n.links[which[q]].id.clone());
        assert_eq!(nx.as_deref(), j["next"].as_str(), "conduitsFor next");
    }

    let mut pts_n = 0usize;
    for d in js["drops"].as_array().unwrap() {
        let name = format!("{} ({})", d["name"].as_str().unwrap(), d["mode"].as_str().unwrap());
        let (x, y) = (num(&d["x"]), num(&d["y"]));
        let mode = d["mode"].as_str().unwrap();
        let opts = TraceOptions {
            storm: mode != "off",
            broken: if mode == "broken" { vec![link("road_drain_8_9")] } else { vec![] },
            ..TraceOptions::default()
        };
        let t = trace(stack(), Some(n), x, y, opts);
        let Some(t) = t else { assert!(d["pts"].is_null(), "{name}: Rust refused, JS did not"); println!("  {name:<28} refused by both"); continue; };
        assert!(!d["pts"].is_null(), "{name}: JS refused, Rust did not");
        let b0 = bad.len();
        // the path: raw, bit for bit
        let jp = d["pts"].as_array().unwrap();
        assert_eq!(t.pts.len(), jp.len(), "{name}: vertex count");
        for (k, (a, j)) in t.pts.iter().zip(jp).enumerate() {
            same_num(&format!("{name} pts[{k}].x"), a[0], &j[0], &mut bad);
            same_num(&format!("{name} pts[{k}].y"), a[1], &j[1], &mut bad);
        }
        pts_n += t.pts.len();
        // the raw sums the props were built from
        let wins = d["windows"].as_array().unwrap();
        let (mut ls, mut ps, mut st) = (0f64, 0f64, 0i64);
        for w in wins { ls += num(&w["length_ft"]); ps += num(&w["pipe_ft"]); st += num(&w["steps"]) as i64; }
        if !bits_eq(t.length_ft, ls) { bad.push(format!("{name}: raw length {} vs {}", t.length_ft, ls)); }
        if !bits_eq(t.pipe_ft, ps) { bad.push(format!("{name}: raw pipe {} vs {}", t.pipe_ft, ps)); }
        assert_eq!(t.steps, st, "{name}: steps");
        assert_eq!(t.hops + 1, wins.len(), "{name}: windows run");
        // the props, as the app rounds them
        let pr = &d["props"];
        same_val(&format!("{name} drop.x"), &Value::from(r(t.pts[0][0], 2)), &pr["drop"][0], &mut bad);
        same_val(&format!("{name} drop.y"), &Value::from(r(t.pts[0][1], 2)), &pr["drop"][1], &mut bad);
        same_val(&format!("{name} drop_z"), &ro(t.drop_z, 2), &pr["drop_z"], &mut bad);
        same_val(&format!("{name} length_ft"), &Value::from(r(t.length_ft, 1)), &pr["length_ft"], &mut bad);
        same_val(&format!("{name} fall_ft"), &ro(t.fall_ft, 2), &pr["fall_ft"], &mut bad);
        let grade = match t.fall_ft { Some(f) if t.length_ft > 0.0 => Some(r(f, 2) / t.length_ft * 100.0), _ => None };
        same_val(&format!("{name} grade_pct"), &ro(grade, 2), &pr["grade_pct"], &mut bad);
        same_val(&format!("{name} end.x"), &Value::from(r(t.end[0], 2)), &pr["end"]["x"], &mut bad);
        same_val(&format!("{name} end.y"), &Value::from(r(t.end[1], 2)), &pr["end"]["y"], &mut bad);
        same_val(&format!("{name} end.z"), &ro(if t.end[2].is_nan() { None } else { Some(t.end[2]) }, 2), &pr["end"]["z"], &mut bad);
        same_val(&format!("{name} end.z_last"), &ro(t.z_last, 2), &pr["end"]["z_last"], &mut bad);
        assert_eq!(t.reason.as_str(), pr["end"]["reason"].as_str().unwrap(), "{name}: reason");
        same_val(&format!("{name} pipe_ft"), &Value::from(r(t.pipe_ft, 1)), &pr["pipe_ft"], &mut bad);
        same_val(&format!("{name} total_ft"), &Value::from(r(t.length_ft + t.pipe_ft, 1)), &pr["total_ft"], &mut bad);
        assert_eq!(t.hops as f64, num(&pr["hops"]), "{name}: hops");
        assert_eq!(t.steps as f64, num(&pr["steps"]), "{name}: steps");
        assert_eq!(t.searched_ft, num(&pr["searched_ft"]), "{name}: searched_ft");
        assert_eq!(Value::from(t.storm), pr["storm"], "{name}: storm");
        assert_eq!(Value::from(t.outfall), pr["outfall"], "{name}: outfall");
        let grids: Vec<String> = t.cells.iter().map(|c| format!("{c}-ft")).collect();
        assert_eq!(Value::from(grids), pr["grids"], "{name}: grids");
        let zs: Vec<Value> = decimate(&t.zraw, 600).iter().map(|&v| if v.is_nan() { Value::Null } else { Value::from(r(v, 2)) }).collect();
        same_val(&format!("{name} zs"), &Value::from(zs), &pr["zs"], &mut bad);
        // legs
        let jl = pr["legs"].as_array().unwrap();
        assert_eq!(t.legs.len(), jl.len(), "{name}: legs");
        for (l, j) in t.legs.iter().zip(jl) {
            assert_eq!(n.links[l.link].id, j["id"].as_str().unwrap(), "{name}: leg id");
            assert_eq!(l.at as f64, num(&j["at"]), "{name}: leg at");
            same_val("leg length", &Value::from(r(l.length_ft, 1)), &j["length_ft"], &mut bad);
            for k in 0..2 {
                same_val("leg from", &Value::from(r(l.from[k], 2)), &j["from"][k], &mut bad);
                same_val("leg to", &Value::from(r(l.to[k], 2)), &j["to"][k], &mut bad);
            }
            same_val("leg from_z", &ro(l.from_z, 2), &j["from_z"], &mut bad);
            same_val("leg to_z", &ro(l.to_z, 2), &j["to_z"], &mut bad);
        }
        // ponds
        let jq = pr["ponds"].as_array().unwrap();
        assert_eq!(t.ponds.len(), jq.len(), "{name}: ponds");
        for (q, j) in t.ponds.iter().zip(jq) {
            same_val("pond level", &Value::from(r(q.level, 2)), &j["level"], &mut bad);
            same_val("pond depth", &Value::from(r(q.depth_ft, 2)), &j["depth_ft"], &mut bad);
            same_val("pond area", &Value::from(r(q.area_ft2, 0)), &j["area_ft2"], &mut bad);
            same_val("pond volume", &Value::from(r(q.volume_ft3, 1)), &j["volume_ft3"], &mut bad);
            assert_eq!(q.cells as f64, num(&j["cells"]));
            assert_eq!(q.via.map(|v| n.links[v].id.clone()).as_deref(), j["via"].as_str(), "{name}: pond via");
            let rings: Vec<Value> = q.rings.iter().map(|rg| Value::from(rg.iter()
                .map(|p| Value::from(vec![r(p[0], 2), r(p[1], 2)])).collect::<Vec<_>>())).collect();
            same_val("pond rings", &Value::from(rings), &j["rings"], &mut bad);
        }
        let nb = bad.len() - b0;
        println!("  {name:<28} {:>4} pts, {:>2} legs, {:>2} ponds, {} windows: {}",
                 t.pts.len(), t.legs.len(), t.ponds.len(), t.hops + 1,
                 if nb == 0 { "identical".to_string() } else { format!("{nb} differences") });
    }
    for b in bad.iter().take(30) { println!("    {b}"); }
    println!("  {pts_n} path vertices compared bit for bit; {} differences in all", bad.len());
    assert!(bad.is_empty());
}

/// A pipe that discharges off the surveyed ground (the Clear Lake outfall's
/// case, on a synthetic plane): the run ends AT the outlet, with the outlet as
/// its last vertex and no ground under it — and the window that finds that
/// out is a separate step, centred on the outlet.
#[test]
fn pipe_that_discharges_off_the_ground() {
    let z: Vec<f32> = (0..300 * 300).map(|k| (200.0 - (k % 300) as f64 * 0.1) as f32).collect();
    let g = Grid::whole(0.0, 0.0, 1.0, 300, 300, z);
    let mk = |id: &str, x: f64, y: f64| Node { id: id.into(), name: id.into(), kind: "grate".into(), x, y,
                                               invert_ft: None, rim_ft: None, ground_ft: None, mouth: None };
    let mut net = Network {
        nodes: vec![mk("in", 170.0, 150.0), mk("outfall", 800.0, 150.0)],
        links: vec![Link { id: "syn".into(), label: "in → outfall".into(), from: 0, to: 1, length_ft: 630.0,
                           size_in: None, broken: false, source: "test".into(), pts: vec![] }],
        capture_ft: CAPTURE_FT,
    };
    let stack1 = vec![g];
    net.prepare(&stack1);
    let t = trace(&stack1, Some(&net), 150.0, 150.0, TraceOptions::default()).unwrap();
    exact("reason", t.reason, Reason::Nodata);
    exact("one leg", t.legs.len(), 1);
    exact("last vertex is the outlet", t.pts[t.pts.len() - 1], [800.0, 150.0]);
    assert!(t.zraw[t.zraw.len() - 1].is_nan() && t.end[2].is_nan());
    exact("pipe_ft is the drawn length", t.pipe_ft, 630.0);
    exact("outfall", t.outfall, true);
    exact("hops (the outlet found no grid)", t.hops, 0);
    let mut tr = Tracer::new(150.0, 150.0, TraceOptions::default());
    let mut n = 0;
    while !tr.advance(&stack1, Some(&net)) { n += 1; assert_eq!(tr.needs()[0], 800.0 - HALF_COARSE); }
    exact("two advances (the window, then the outlet)", n + 1, 2);
    assert!(same(&tr.finish().unwrap(), &t));
}
