//! `hydraulics` — the harness's `hydraulics` section (test/kernels.mjs
//! `secHydraulics`, §14.1-14.6; app call site js/pipes.js `run` → `jobFor`),
//! and (ignored unless `SBMM_JS_REF_WATER` names a file) the JavaScript
//! identity — the kernel on every reference job, and the host's job builder
//! against both the harness's `pipeJobFrom` and the app's own `jobFor`:
//!
//! node v2/crates/sbmm-kernels/tests/support/water_ref.mjs /tmp/water_ref.json
//! SBMM_JS_REF_WATER=/tmp/water_ref.json cargo test -p sbmm-kernels --release --test hydraulics -- --ignored --nocapture

mod support;

use sbmm_kernels::hydraulics::{Grate, MIXED_SLOPE};
use sbmm_kernels::network::{Link, Network, Node, CAPTURE_FT};
use sbmm_kernels::{hydraulics, pipe_job, HydConduit, HydInlet, HydJob, HydNode, HydResult, PipeHost};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use support::{check, read_json, stack};

fn conduit(id: &str, from: &str, to: &str, len: f64, d: Option<f64>, n: Option<f64>, s: Option<f64>) -> HydConduit {
    HydConduit { id: id.into(), from: from.into(), to: to.into(), length_ft: Some(len), diameter_in: d, n, slope: s,
                 ..HydConduit::default() }
}
fn node(id: &str, rim: Option<f64>, inv: Option<f64>) -> HydNode {
    HydNode { id: id.into(), kind: None, rim_ft: rim, invert_ft: inv }
}
fn js_fixed(v: f64, d: usize) -> f64 { sbmm_kernels::js_to_fixed(v, d) }

// ===================== §14.1 Manning full-flow capacity ==================

#[test]
fn manning_full_flow_capacity() {
    println!("§14.1  Manning full-flow capacity");
    let cases = [(24.0, 0.012, 0.005), (18.0, 0.013, 0.01), (36.0, 0.024, 0.002)];
    let job = HydJob {
        conduits: cases.iter().enumerate().map(|(k, c)|
            conduit(&format!("c{k}"), &format!("a{k}"), &format!("b{k}"), 100.0, Some(c.0), Some(c.1), Some(c.2))).collect(),
        ..HydJob::default()
    };
    let r = hydraulics(&job);
    for (k, &(din, n, s)) in cases.iter().enumerate() {
        let d = din / 12.0;
        let a = std::f64::consts::PI * d * d / 4.0;
        let q = (1.49 / n) * a * (d / 4.0f64).powf(2.0 / 3.0) * s.sqrt();
        check(&format!("{din} in, n {n}, S {s}"), r.conduits[k].capacity_cfs.unwrap(), js_fixed(q, 2), 0.01);
        check("  full-flow velocity Q/A", r.conduits[k].v_full_fps.unwrap(), js_fixed(q / a, 2), 0.01);
    }
    check("24 in n 0.012 S 0.005 (recorded)", r.conduits[0].capacity_cfs.unwrap(), 17.38, 0.01);
    assert_eq!(r.unknown_conduits, 0, "nothing is unknown when everything is given");
}

// ===================== §14.2 nothing is invented ==========================

#[test]
fn nothing_is_invented() {
    println!("§14.2  nothing is invented");
    let mut flat = conduit("flat", "d", "e", 100.0, Some(24.0), Some(0.012), Some(0.0));
    flat.slope_provisional = true;
    flat.slope_source = Some("rim".into());
    let job = HydJob { conduits: vec![
        conduit("no_d", "a", "b", 100.0, None, Some(0.012), Some(0.01)),
        conduit("no_s", "b", "c", 100.0, Some(24.0), Some(0.012), None),
        conduit("no_n", "c", "d", 100.0, Some(24.0), None, Some(0.01)),
        flat,
    ], ..HydJob::default() };
    let r = hydraulics(&job);
    let words: Vec<(Option<f64>, Option<&str>)> = r.conduits.iter().map(|c| (c.capacity_cfs, c.unknown.as_deref())).collect();
    assert_eq!(words, vec![(None, Some("diameter")), (None, Some("slope")), (None, Some("roughness")),
                           (None, Some("adverse or flat slope"))], "no capacity, and each says why");
    assert_eq!(r.unknown_conduits, 4, "all four are unknown");
    assert!(r.conduits[3].slope_provisional && r.conduits[3].slope_source.as_deref() == Some("rim"),
            "a rim-derived slope is flagged provisional");
}

// ===================== §14.3 the HGL / EGL pass closes =====================

#[test]
fn the_hgl_egl_pass_closes() {
    println!("§14.3  the HGL / EGL pass closes");
    let mut up = conduit("upper", "n1", "n2", 200.0, Some(24.0), Some(0.012), Some(0.005));
    up.inflow_cfs = Some(12.0);
    up.next = Some("lower".into());
    let mut lo = conduit("lower", "n2", "out", 400.0, Some(24.0), Some(0.012), Some(0.004));
    lo.inflow_cfs = Some(15.0);
    let job = HydJob {
        conduits: vec![up, lo],
        nodes: vec![node("n1", Some(1360.0), Some(1350.0)), node("n2", Some(1352.0), Some(1349.0)),
                    node("out", Some(1340.0), Some(1338.0))],
        tailwater_ft: Some(1339.0), entrance_k: Some(0.5), ..HydJob::default()
    };
    let r = hydraulics(&job);
    let worst = r.energy_checks.iter().map(|e| (e.d_e - e.losses).abs()).fold(0.0, f64::max);
    println!("  sum of losses = rise in energy grade: worst {worst:e} over {} reaches", r.energy_checks.len());
    assert!(worst < 1e-6);
    let lower = r.conduits.iter().find(|c| c.id == "lower").unwrap();
    let upper = r.conduits.iter().find(|c| c.id == "upper").unwrap();
    check("the outfall reach starts at the tailwater", lower.egl_dn_ft.unwrap(), 1339.0, 1e-6);
    let a = std::f64::consts::PI;
    let sf = (15.0 * 0.012 / (1.49 * a * 0.5f64.powf(2.0 / 3.0))).powi(2);
    check("  its friction loss is Sf x L", lower.hf_ft.unwrap(), js_fixed(sf * 400.0, 4), 1e-4);
    check("  its entrance loss is 0.5 V^2/2g", lower.minor_ft.unwrap(),
          js_fixed(0.5 * (15.0 / a).powi(2) / (2.0 * 32.174), 4), 1e-4);
    assert!(upper.egl_up_ft.unwrap() > lower.egl_dn_ft.unwrap(), "the grade rises going upstream");
    assert!(r.surcharged.is_empty(), "nothing is surcharged at 15 cfs in a 17.4-cfs pipe");
    check("  the capacity ratio is Q / capacity", lower.ratio.unwrap(),
          js_fixed(15.0 / lower.capacity_cfs.unwrap(), 3), 0.001);
    assert_eq!(r.chains.len(), 1);
    assert_eq!(r.chains[0].start_source, "tailwater (given)");
    assert_eq!(r.chains[0].conduits, vec!["lower".to_string(), "upper".to_string()]);
}

// ===================== §14.4 surcharge ====================================

#[test]
fn surcharge_is_flagged_by_construction() {
    println!("§14.4  surcharge is flagged by construction");
    let mut c = conduit("small", "n1", "out", 400.0, Some(12.0), Some(0.013), Some(0.002));
    c.inflow_cfs = Some(40.0);
    let job = HydJob { conduits: vec![c], nodes: vec![node("n1", Some(1345.0), Some(1341.0)), node("out", Some(1340.0), None)],
                       tailwater_ft: Some(1341.0), ..HydJob::default() };
    let r = hydraulics(&job);
    let c = &r.conduits[0];
    assert!(c.ratio.unwrap() > 1.0, "40 cfs in a 12-in pipe is over capacity ({:?})", c.ratio);
    assert!(c.surcharged && c.surcharge_ft.is_some(), "the hydraulic grade stands above the rim");
    println!("  ratio {:?}, capacity {:?} cfs, HGL {:?} ft, surcharged by {:?} ft", c.ratio, c.capacity_cfs, c.hgl_up_ft, c.surcharge_ft);
    assert_eq!(r.surcharged, vec!["small".to_string()], "the run names it");
}

// ===================== §14.5 grate inlets =================================

#[test]
fn grate_inlets() {
    println!("§14.5  grate inlets (HEC-22 forms)");
    let grate = Some(Grate { p_ft: Some(6.0), a_ft2: Some(2.0), length_ft: Some(2.0) });
    let sag = |id: &str, g: Option<Grate>, d: f64| HydInlet { id: id.into(), form: Some("sag".into()), grate: g,
                                                              depth_ft: Some(d), ..HydInlet::default() };
    let road = HydInlet { id: "road".into(), form: Some("ongrade".into()), grate, v_fps: Some(4.0), v0_fps: Some(3.0),
                          sx: Some(0.02), e0: Some(0.7), q_cfs: Some(3.0), ..HydInlet::default() };
    let job = HydJob { inlets: vec![sag("shallow", grate, 0.4), sag("deep", grate, 1.2), sag("nosize", None, 0.4), road],
                       ..HydJob::default() };
    let r = hydraulics(&job);
    let g = 32.174;
    let qw = |d: f64| 3.0 * 6.0 * d.powf(1.5);
    let qo = |d: f64| 0.67 * 2.0 * (2.0 * g * d).sqrt();
    let (sh, dp) = (&r.inlets[0], &r.inlets[1]);
    check("0.4 ft ponded: weir rating", sh.weir_cfs.unwrap(), js_fixed(qw(0.4), 2), 0.01);
    check("  its orifice rating", sh.orifice_cfs.unwrap(), js_fixed(qo(0.4), 2), 0.01);
    assert_eq!(sh.mode.as_deref(), Some("weir"), "the weir governs");
    assert_eq!(dp.mode.as_deref(), Some("orifice"), "1.2 ft ponded: the orifice governs");
    check("  and the capacity is the orifice rating", dp.capacity_cfs.unwrap(), js_fixed(qo(1.2), 2), 0.01);
    assert!(sh.weir_cfs < sh.orifice_cfs && dp.orifice_cfs < dp.weir_cfs, "the transition is where the ratings cross");
    assert_eq!(r.inlets[2].unknown.as_deref(), Some("grate size not surveyed"));
    assert_eq!(r.inlets[2].capacity_cfs, None);
    let rd = &r.inlets[3];
    let rf = 1.0 - 0.09 * (4.0 - 3.0);
    let rs = 1.0 / (1.0 + 0.15 * 4.0f64.powf(1.8) / (0.02 * 2.0f64.powf(2.3)));
    check("on grade: the frontal-flow factor", rd.rf.unwrap(), js_fixed(rf, 4), 1e-4);
    check("  the side-flow factor", rd.rs.unwrap(), js_fixed(rs, 4), 1e-4);
    check("  the interception", rd.capacity_cfs.unwrap(), js_fixed((rf * 0.7 + rs * 0.3) * 3.0, 2), 0.01);
    assert!(rd.capacity_cfs.unwrap() <= 3.0001, "it cannot exceed the approach flow");
    let slow = HydInlet { id: "slow".into(), form: Some("ongrade".into()), grate, v_fps: Some(2.0), v0_fps: Some(3.0),
                          sx: Some(0.02), e0: Some(1.0), q_cfs: Some(3.0), ..HydInlet::default() };
    let r2 = hydraulics(&HydJob { inlets: vec![slow], ..HydJob::default() });
    check("  below the splash-over velocity the frontal flow is all caught", r2.inlets[0].rf.unwrap(), 1.0, 1e-9);
}

// ===================== §14.6 the site's own network =======================

/// `data/storm_network.json` as the structs, prepared over the whole stack
/// (as tests/accum.rs builds it), plus what the host keeps beside them.
struct Site { net: Network, materials: Vec<Option<String>>, node_size_in: Vec<Option<f64>> }

fn site() -> &'static Site {
    static N: OnceLock<Site> = OnceLock::new();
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
        let materials = d["conduits"].as_array().unwrap().iter().map(|c| c["material"].as_str().map(String::from)).collect();
        let node_size_in = d["nodes"].as_array().unwrap().iter().map(|n| n["size_in"].as_f64()).collect();
        let mut net = Network { nodes, links, capture_ft: CAPTURE_FT };
        net.prepare(stack());
        Site { net, materials, node_size_in }
    })
}

fn site_job(flows: Option<&[Option<f64>]>, broken: &dyn Fn(usize) -> bool) -> HydJob {
    let s = site();
    pipe_job(&s.net, &PipeHost { materials: &s.materials, node_size_in: &s.node_size_in, flows, broken })
}

#[test]
fn the_sites_own_network() {
    println!("§14.6  the site's own network — what is actually known");
    let s = site();
    let with_d = s.net.links.iter().filter(|l| l.size_in.is_some()).count();
    let with_inv = s.net.nodes.iter().filter(|n| n.invert_ft.is_some()).count();
    println!("  {} conduits, {with_d} with a diameter in the CAD, {} nodes, {with_inv} with a surveyed invert",
             s.net.links.len(), s.net.nodes.len());
    assert_eq!(with_inv, 2, "the two Jacobs pipes are the ones with an invert");
    let job = site_job(None, &|k| s.net.links[k].broken);
    let r = hydraulics(&job);
    assert_eq!(r.total_conduits, s.net.links.len(), "every conduit is answered, none is guessed");
    let cap = r.conduits.iter().filter(|c| c.capacity_cfs.is_some()).count();
    assert!(cap <= with_d, "a capacity appears only where the CAD gives a diameter");
    println!("  {} of them \"unknown — survey pending\", {cap} with a (provisional) capacity", r.unknown_conduits);
    for c in &r.conduits {
        println!("    {:<22} slope {:<12} {:<52} capacity {:?} unknown {:?}", c.id,
                 c.slope.map_or("—".into(), |v| format!("{v:.6}")), c.slope_source.as_deref().unwrap_or(""),
                 c.capacity_cfs, c.unknown);
    }
    // recorded from this commit (the JavaScript gives the same):
    assert_eq!(r.unknown_conduits, 25, "unknown — survey pending (recorded)");
    // the two barrels: a surveyed invert against a lidar ground is not a slope
    for id in ["herman_pipe_n", "herman_pipe_s"] {
        let c = r.conduits.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c.slope, None, "{id}: a mixed pair has no slope");
        assert_eq!(c.slope_source.as_deref(), Some(MIXED_SLOPE), "{id}: and says why");
        assert_eq!(c.capacity_cfs, None, "{id}: and so no capacity");
        assert_eq!(c.unknown.as_deref(), Some("slope"), "{id}: the missing item is named");
    }
    // the two 24-in HDPE mains run lidar ground to lidar ground: a slope, but a
    // provisional one, and so a provisional capacity (recorded from this commit)
    for (id, q) in [("herman_main_n", 29.16), ("herman_main_s", 29.25)] {
        let c = r.conduits.iter().find(|c| c.id == id).unwrap();
        assert_eq!((c.capacity_cfs, c.slope_source.as_deref(), c.slope_provisional, c.provisional),
                   (Some(q), Some("rim"), true, true), "{id}");
    }
    // the 30-in storm main has a size and no material: no roughness, no capacity
    for id in ["storm_main_upper", "storm_main_lower"] {
        let c = r.conduits.iter().find(|c| c.id == id).unwrap();
        assert_eq!(c.unknown.as_deref(), Some("roughness"), "{id}");
    }
    // the conduits with no diameter name it (and their roughness) as missing
    for c in r.conduits.iter().filter(|c| c.diameter_in.is_none()) {
        assert!(c.unknown.as_deref().is_some_and(|u| u.starts_with("diameter, roughness")), "{}: {:?}", c.id, c.unknown);
    }
    // every grate and round inlet is offered, and none has a surveyed size
    assert!(!r.inlets.is_empty());
    assert!(r.inlets.iter().all(|i| i.unknown.as_deref() == Some("grate size not surveyed")));
}

// ===================== the identity with the JavaScript ===================

#[derive(Default)]
struct Cmp { max: f64, diff: usize, n: usize, first: Vec<String> }

impl Cmp {
    fn num(&mut self, path: &str, a: f64, b: f64) {
        self.n += 1;
        if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) { return; }
        self.diff += 1;
        let d = (a - b).abs();
        self.max = if d.is_nan() { f64::INFINITY } else { self.max.max(d) };
        if self.first.len() < 12 { self.first.push(format!("{path}: rust {a:?} js {b:?}")); }
    }
    fn bad(&mut self, path: &str, what: String) {
        self.n += 1;
        self.diff += 1;
        self.max = f64::INFINITY;
        if self.first.len() < 12 { self.first.push(format!("{path}: {what}")); }
    }
    fn walk(&mut self, path: &str, a: &Value, b: &Value) {
        if let (Some(x), Some(y)) = (special(a), special(b)) { return self.num(path, x, y); }
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
                keys.sort();
                keys.dedup();
                for k in keys {
                    self.walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() { return self.bad(path, format!("length {} vs {}", x.len(), y.len())); }
                for (i, (p, q)) in x.iter().zip(y).enumerate() { self.walk(&format!("{path}[{i}]"), p, q); }
            }
            _ => { self.n += 1; if a != b { self.bad(path, format!("rust {a} js {b}")); } }
        }
    }
    fn report(&self, what: &str) {
        println!("  {:<40} {:>6} values, {:>3} not bit-identical, largest |diff| {:e}", what, self.n, self.diff, self.max);
        for f in &self.first { println!("      {f}"); }
    }
}

fn special(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => match s.as_str() {
            "nan" => Some(f64::NAN), "inf" => Some(f64::INFINITY), "-inf" => Some(f64::NEG_INFINITY),
            "-0" => Some(-0.0), _ => None,
        },
        _ => None,
    }
}
fn sp(v: f64) -> Value {
    if v.is_nan() { json!("nan") } else if v == f64::INFINITY { json!("inf") }
    else if v == f64::NEG_INFINITY { json!("-inf") } else if v == 0.0 && v.is_sign_negative() { json!("-0") }
    else { json!(v) }
}
fn on(v: Option<f64>) -> Value { v.map_or(Value::Null, sp) }
fn os(v: &Option<String>) -> Value { v.as_ref().map_or(Value::Null, |s| json!(s)) }

/// A job as the reference writes it.
fn job_of(v: &Value) -> HydJob {
    let n = |o: &Value, k: &str| special(&o[k]);
    let s = |o: &Value, k: &str| o[k].as_str().map(String::from);
    let st = |o: &Value, k: &str| o[k].as_str().unwrap_or("").to_string();
    let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    HydJob {
        conduits: arr("conduits").iter().map(|c| HydConduit {
            id: st(c, "id"), from: st(c, "from"), to: st(c, "to"), length_ft: n(c, "length_ft"),
            diameter_in: n(c, "diameter_in"), n: n(c, "n"), material: s(c, "material"), slope: n(c, "slope"),
            slope_source: s(c, "slope_source"), slope_provisional: c["slope_provisional"].as_bool() == Some(true),
            inflow_cfs: n(c, "inflow_cfs"), next: s(c, "next"),
        }).collect(),
        nodes: arr("nodes").iter().map(|q| HydNode {
            id: st(q, "id"), kind: s(q, "kind"), rim_ft: n(q, "rim_ft"), invert_ft: n(q, "invert_ft"),
        }).collect(),
        inlets: arr("inlets").iter().map(|q| HydInlet {
            id: st(q, "id"), node: s(q, "node"), form: s(q, "form"),
            grate: if q["grate"].is_object() {
                let g = &q["grate"];
                Some(Grate { p_ft: n(g, "P_ft"), a_ft2: n(g, "A_ft2"), length_ft: n(g, "length_ft") })
            } else { None },
            depth_ft: n(q, "depth_ft"), q_cfs: n(q, "Q_cfs"), cw: n(q, "Cw"), co: n(q, "Co"),
            v_fps: n(q, "V_fps"), v0_fps: n(q, "V0_fps"), sx: n(q, "Sx"), l_ft: n(q, "L_ft"), e0: n(q, "E0"),
        }).collect(),
        tailwater_ft: n(v, "tailwater_ft"),
        entrance_k: n(v, "entranceK"),
    }
}

/// A job in the JavaScript's own key names.
fn job_ser(j: &HydJob) -> Value {
    json!({
        "conduits": j.conduits.iter().map(|c| json!({
            "id": c.id, "from": c.from, "to": c.to, "length_ft": on(c.length_ft), "diameter_in": on(c.diameter_in),
            "n": on(c.n), "material": os(&c.material), "slope": on(c.slope), "slope_source": os(&c.slope_source),
            "slope_provisional": c.slope_provisional, "inflow_cfs": on(c.inflow_cfs), "next": os(&c.next),
        })).collect::<Vec<_>>(),
        "nodes": j.nodes.iter().map(|q| json!({
            "id": q.id, "kind": os(&q.kind), "rim_ft": on(q.rim_ft), "invert_ft": on(q.invert_ft),
        })).collect::<Vec<_>>(),
        "inlets": j.inlets.iter().map(|q| {
            let mut m = Map::new();
            m.insert("id".into(), json!(q.id));
            m.insert("node".into(), os(&q.node));
            m.insert("form".into(), os(&q.form));
            m.insert("grate".into(), q.grate.map_or(Value::Null, |g|
                json!({ "P_ft": on(g.p_ft), "A_ft2": on(g.a_ft2), "length_ft": on(g.length_ft) })));
            m.insert("depth_ft".into(), on(q.depth_ft));
            for (k, v) in [("Q_cfs", q.q_cfs), ("Cw", q.cw), ("Co", q.co), ("V_fps", q.v_fps), ("V0_fps", q.v0_fps),
                           ("Sx", q.sx), ("L_ft", q.l_ft), ("E0", q.e0)] { m.insert(k.into(), on(v)); }
            Value::Object(m)
        }).collect::<Vec<_>>(),
        "tailwater_ft": on(j.tailwater_ft), "entranceK": on(j.entrance_k),
    })
}

/// A result in the JavaScript's own key names.
fn res_ser(r: &HydResult) -> Value {
    json!({
        "conduits": r.conduits.iter().map(|c| json!({
            "id": c.id, "from": c.from, "to": c.to, "length_ft": on(c.length_ft), "diameter_in": on(c.diameter_in),
            "n": on(c.n), "material": os(&c.material), "slope": on(c.slope), "slope_source": os(&c.slope_source),
            "slope_provisional": c.slope_provisional, "area_ft2": on(c.area_ft2), "capacity_cfs": on(c.capacity_cfs),
            "vFull_fps": on(c.v_full_fps), "Q_peak_cfs": on(c.q_peak_cfs), "ratio": on(c.ratio),
            "surcharged": c.surcharged, "surcharge_ft": on(c.surcharge_ft),
            "hgl_up_ft": on(c.hgl_up_ft), "hgl_dn_ft": on(c.hgl_dn_ft), "egl_up_ft": on(c.egl_up_ft),
            "egl_dn_ft": on(c.egl_dn_ft), "hf_ft": on(c.hf_ft), "minor_ft": on(c.minor_ft), "v_fps": on(c.v_fps),
            "unknown": os(&c.unknown), "provisional": c.provisional,
        })).collect::<Vec<_>>(),
        "nodes": r.nodes.iter().map(|q| json!({
            "id": q.id, "hgl_ft": on(q.hgl_ft), "egl_ft": on(q.egl_ft), "rim_ft": on(q.rim_ft),
            "surcharged": q.surcharged, "via": q.via,
        })).collect::<Vec<_>>(),
        "inlets": r.inlets.iter().map(|q| json!({
            "id": q.id, "node": os(&q.node), "form": q.form, "depth_ft": on(q.depth_ft), "weir_cfs": on(q.weir_cfs),
            "orifice_cfs": on(q.orifice_cfs), "capacity_cfs": on(q.capacity_cfs), "mode": os(&q.mode),
            "unknown": os(&q.unknown), "Q_approach_cfs": on(q.q_approach_cfs), "efficiency": on(q.efficiency),
            "Rf": on(q.rf), "Rs": on(q.rs),
        })).collect::<Vec<_>>(),
        "chains": r.chains.iter().map(|c| json!({
            "tail": c.tail, "start_ft": sp(c.start_ft), "start_source": c.start_source, "conduits": c.conduits,
        })).collect::<Vec<_>>(),
        "energyChecks": r.energy_checks.iter().map(|e| json!({ "id": e.id, "dE": sp(e.d_e), "losses": sp(e.losses) }))
            .collect::<Vec<_>>(),
        "entranceK": sp(r.entrance_k), "g": sp(r.g),
        "unknownConduits": r.unknown_conduits, "totalConduits": r.total_conduits,
        "surcharged": r.surcharged,
        "worst": r.worst.as_ref().map_or(Value::Null, |w| json!({
            "id": w.id, "ratio": on(w.ratio), "capacity_cfs": on(w.capacity_cfs), "Q_peak_cfs": on(w.q_peak_cfs),
        })),
    })
}

#[test]
#[ignore = "needs SBMM_JS_REF_WATER: the output of tests/support/water_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_WATER").expect("set SBMM_JS_REF_WATER");
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let (mut total, mut diffs) = (0usize, 0usize);
    let mut tally = |c: &Cmp, what: &str| { c.report(what); total += c.n; diffs += c.diff; };

    println!("the kernel, on every reference job (the job read back from the file)");
    for e in refv["hydraulics"].as_array().unwrap() {
        let name = e["name"].as_str().unwrap();
        let mut c = Cmp::default();
        c.walk(name, &res_ser(&hydraulics(&job_of(&e["job"]))), &e["result"]);
        tally(&c, name);
    }

    println!("the host's job, built natively from the network");
    let s = site();
    let sv = &refv["site"];
    let base = site_job(None, &|k| s.net.links[k].broken);
    {
        // the harness's pipeJobFrom: the same conduits and nodes, no inlets
        let mut c = Cmp::default();
        let mine = job_ser(&base);
        let theirs = &sv["jobHarness"];
        c.walk("pipeJobFrom: conduits", &mine["conduits"], &theirs["conduits"]);
        c.walk("pipeJobFrom: nodes", &mine["nodes"], &theirs["nodes"]);
        tally(&c, "the harness's pipeJobFrom");
    }
    {
        let mut c = Cmp::default();
        c.walk("jobFor", &job_ser(&base), &sv["jobApp"]);
        tally(&c, "the app's jobFor, no storm");
    }
    {
        let flows: Vec<Option<f64>> = s.net.links.iter().map(|l| special(&sv["flows"][&l.id])).collect();
        let broken: Vec<String> = sv["broken"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let job = site_job(Some(&flows), &|k| s.net.links[k].broken || broken.contains(&s.net.links[k].id));
        let mut c = Cmp::default();
        c.walk("jobFor(flows)", &job_ser(&job), &sv["jobAppQ"]);
        tally(&c, "the app's jobFor, design flows");
        // and the kernel on the NATIVE job, against the JavaScript's result
        let want = refv["hydraulics"].as_array().unwrap().iter()
            .find(|e| e["name"] == "site: app jobFor, design flows").unwrap();
        let mut c2 = Cmp::default();
        c2.walk("site, native job", &res_ser(&hydraulics(&job)), &want["result"]);
        tally(&c2, "the kernel on the native job");
    }
    println!("hydraulics identity: {total} values, {diffs} not bit-identical");
    assert_eq!(diffs, 0, "the native hydraulics differ from the JavaScript");
}
