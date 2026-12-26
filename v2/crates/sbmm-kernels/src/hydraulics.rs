//! `hydraulics` — Manning, HEC-22 and a steady-state HGL/EGL pass over the
//! storm network (js/compute.js `hydraulicsJob`), and the host's job builder
//! (js/pipes.js `jobFor`).
//!
//! PROVISIONAL UNTIL THE INVERT SURVEY ARRIVES, and every record says which of
//! its inputs were surveyed and which were read off the lidar. Nothing is
//! invented: a conduit with no diameter has no capacity, a grate with no size
//! has no inlet capacity, and both are reported with the missing item named
//! rather than filled in with a plausible number.
//!
//! Pure arithmetic over a list — no terrain, no raster, no descent.
//!
//! * capacity — Manning full-flow, `Q = (1.49/n) A R^(2/3) S^(1/2)`,
//!   `A = pi D^2 / 4`, `R = D/4`.
//! * inlet — HEC-22 grates. In a SAG a weir until the grate drowns and an
//!   orifice after (`Qw = Cw P d^1.5`, `Qo = Co A (2 g d)^0.5`, the smaller
//!   governs); ON GRADE `Qi = Q [Rf E0 + Rs (1 - E0)]`, `Rf = 1 - 0.09 (V - V0)`
//!   clamped to [0, 1], `Rs = 1 / (1 + 0.15 V^1.8 / (Sx L^2.3))`.
//! * HGL/EGL — from each terminal conduit upstream, breadth first: the energy
//!   grade rises by the friction loss at the ACTUAL discharge plus an entrance
//!   loss `K V^2/2g`, and by nothing else; the hydraulic grade is the energy
//!   grade less the velocity head; surcharge where it stands above the
//!   upstream node's rim.
//!
//! The rounding is the app's: every reported value is `+x.toFixed(d)` and the
//! HGL pass reads the ROUNDED discharge and area back, as the JavaScript does.
//! `Math.pow` is V8's ([`crate::geom::js_pow`]). The JavaScript keeps its maps
//! in plain objects, so the order nodes are reported in before the final sort
//! is a plain object's key order (integer-like keys first, ascending, then
//! insertion order); that is reproduced, because the sort is stable.
//!
//! The one host rule ([`pipe_job`]): **a slope needs two elevations of the same
//! kind.** Both ends surveyed is a real slope; both ends off the lidar is a
//! provisional one; one of each is not a slope at all (at the sandbag wall it
//! is the surveyed pipe invert against the top of the sandbags, which comes
//! out adverse), so a mixed pair has no slope, no capacity, and says why.

use crate::geom::js_pow;
use crate::js_to_fixed;
use crate::network::Network;
use std::collections::HashMap;

/// `HYD_G`, ft/s².
pub const HYD_G: f64 = 32.174;

/// A conduit record as the kernel is handed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HydConduit {
    pub id: String,
    pub from: String,
    pub to: String,
    pub length_ft: Option<f64>,
    pub diameter_in: Option<f64>,
    /// Manning's n.
    pub n: Option<f64>,
    /// `c.material || null`: an empty string is none.
    pub material: Option<String>,
    pub slope: Option<f64>,
    pub slope_source: Option<String>,
    pub slope_provisional: bool,
    pub inflow_cfs: Option<f64>,
    /// The id of the conduit this one discharges into.
    pub next: Option<String>,
}

/// A node record as the kernel is handed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HydNode {
    pub id: String,
    pub kind: Option<String>,
    pub rim_ft: Option<f64>,
    pub invert_ft: Option<f64>,
}

/// A grate's size (`grate: { P_ft, A_ft2, length_ft }`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grate {
    /// `P_ft`, the weir perimeter.
    pub p_ft: Option<f64>,
    /// `A_ft2`, the open area.
    pub a_ft2: Option<f64>,
    pub length_ft: Option<f64>,
}

/// An inlet record as the kernel is handed it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HydInlet {
    pub id: String,
    pub node: Option<String>,
    /// `"sag"` (also when absent or empty) or anything else for on grade.
    pub form: Option<String>,
    pub grate: Option<Grate>,
    pub depth_ft: Option<f64>,
    /// `Q_cfs`, the approach flow.
    pub q_cfs: Option<f64>,
    /// `Cw` (3.0 when absent), `Co` (0.67 when absent).
    pub cw: Option<f64>,
    pub co: Option<f64>,
    /// `V_fps`, `V0_fps` (0 when absent), `Sx`, `L_ft`, `E0`.
    pub v_fps: Option<f64>,
    pub v0_fps: Option<f64>,
    pub sx: Option<f64>,
    pub l_ft: Option<f64>,
    pub e0: Option<f64>,
}

/// The `hydraulics` job.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HydJob {
    pub conduits: Vec<HydConduit>,
    pub nodes: Vec<HydNode>,
    pub inlets: Vec<HydInlet>,
    pub tailwater_ft: Option<f64>,
    /// `entranceK`, 0.5 when absent.
    pub entrance_k: Option<f64>,
}

/// A conduit of the result.
#[derive(Clone, Debug, PartialEq)]
pub struct ConduitOut {
    pub id: String,
    pub from: String,
    pub to: String,
    pub length_ft: Option<f64>,
    pub diameter_in: Option<f64>,
    pub n: Option<f64>,
    pub material: Option<String>,
    pub slope: Option<f64>,
    pub slope_source: Option<String>,
    pub slope_provisional: bool,
    pub area_ft2: Option<f64>,
    pub capacity_cfs: Option<f64>,
    /// `vFull_fps`.
    pub v_full_fps: Option<f64>,
    /// `Q_peak_cfs`.
    pub q_peak_cfs: Option<f64>,
    pub ratio: Option<f64>,
    pub surcharged: bool,
    /// Present only when surcharged (the JavaScript adds the key then).
    pub surcharge_ft: Option<f64>,
    pub hgl_up_ft: Option<f64>,
    pub hgl_dn_ft: Option<f64>,
    pub egl_up_ft: Option<f64>,
    pub egl_dn_ft: Option<f64>,
    pub hf_ft: Option<f64>,
    pub minor_ft: Option<f64>,
    pub v_fps: Option<f64>,
    /// What is missing, `", "`-joined ("diameter", "roughness", "slope",
    /// "adverse or flat slope"), or none.
    pub unknown: Option<String>,
    pub provisional: bool,
}

/// A node of the result (`nodes`).
#[derive(Clone, Debug, PartialEq)]
pub struct NodeOut {
    pub id: String,
    pub hgl_ft: Option<f64>,
    pub egl_ft: Option<f64>,
    pub rim_ft: Option<f64>,
    pub surcharged: bool,
    pub via: String,
}

/// An inlet of the result.
#[derive(Clone, Debug, PartialEq)]
pub struct InletOut {
    pub id: String,
    pub node: Option<String>,
    pub form: String,
    pub depth_ft: Option<f64>,
    pub weir_cfs: Option<f64>,
    pub orifice_cfs: Option<f64>,
    pub capacity_cfs: Option<f64>,
    /// "weir", "orifice" or "on grade".
    pub mode: Option<String>,
    pub unknown: Option<String>,
    /// `Q_approach_cfs`.
    pub q_approach_cfs: Option<f64>,
    pub efficiency: Option<f64>,
    /// `Rf`, `Rs`: present on grade only.
    pub rf: Option<f64>,
    pub rs: Option<f64>,
}

/// A chain walked from its terminal conduit.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub tail: String,
    pub start_ft: f64,
    pub start_source: String,
    pub conduits: Vec<String>,
}

/// One reach of the energy identity (`energyChecks`).
#[derive(Clone, Debug, PartialEq)]
pub struct EnergyCheck {
    pub id: String,
    /// `dE`: the rise of the energy grade over the reach.
    pub d_e: f64,
    pub losses: f64,
}

/// The worst capacity ratio.
#[derive(Clone, Debug, PartialEq)]
pub struct Worst {
    pub id: String,
    pub ratio: Option<f64>,
    pub capacity_cfs: Option<f64>,
    pub q_peak_cfs: Option<f64>,
}

/// The `hydraulics` result.
#[derive(Clone, Debug, PartialEq)]
pub struct HydResult {
    pub conduits: Vec<ConduitOut>,
    pub nodes: Vec<NodeOut>,
    pub inlets: Vec<InletOut>,
    pub chains: Vec<Chain>,
    pub energy_checks: Vec<EnergyCheck>,
    /// `entranceK`.
    pub entrance_k: f64,
    pub g: f64,
    /// `unknownConduits`, `totalConduits`.
    pub unknown_conduits: usize,
    pub total_conduits: usize,
    /// The ids of the surcharged conduits.
    pub surcharged: Vec<String>,
    pub worst: Option<Worst>,
}

/// `manningFull`: `(A, R, Q)`, or none unless D, n and S are all positive.
pub fn manning_full(d_ft: f64, n: f64, s: f64) -> Option<(f64, f64, f64)> {
    if !(d_ft > 0.0) || !(n > 0.0) || !(s > 0.0) { return None; }
    let a = std::f64::consts::PI * d_ft * d_ft / 4.0;
    let r = d_ft / 4.0;
    Some((a, r, (1.49 / n) * a * js_pow(r, 2.0 / 3.0) * s.sqrt()))
}

#[inline]
fn fx(v: f64, d: usize) -> f64 { js_to_fixed(v, d) }

/// Is `s` an array index, which a plain object lists first, ascending?
fn array_index(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) { return None; }
    if s.len() > 1 && s.starts_with('0') { return None; }
    let v: u64 = s.parse().ok()?;
    if v >= 4_294_967_295 { return None; }
    Some(v as u32)
}

/// A plain object's key order over the keys of `order` (insertion order).
fn object_order(order: &[String]) -> Vec<usize> {
    let mut ix: Vec<(u32, usize)> = Vec::new();
    let mut rest: Vec<usize> = Vec::new();
    for (k, s) in order.iter().enumerate() {
        match array_index(s) { Some(v) => ix.push((v, k)), None => rest.push(k) }
    }
    ix.sort_by_key(|p| p.0);
    ix.into_iter().map(|p| p.1).chain(rest).collect()
}

/// `hydraulicsJob(job)`.
pub fn hydraulics(job: &HydJob) -> HydResult {
    let cd = &job.conduits;
    let nd = &job.nodes;
    let k_ent = job.entrance_k.unwrap_or(0.5);
    // plain-object lookups: a later record of the same id wins
    let mut by_node: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nd.iter().enumerate() { by_node.insert(n.id.as_str(), i); }
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (i, c) in cd.iter().enumerate() { by_id.insert(c.id.as_str(), i); }

    // ---- 1. per-conduit capacity
    let mut out: Vec<ConduitOut> = Vec::with_capacity(cd.len());
    let mut rec_by_id: HashMap<&str, usize> = HashMap::new();
    let mut unknown = 0usize;
    for (i, c) in cd.iter().enumerate() {
        let d = match c.diameter_in { Some(v) if v > 0.0 => Some(v / 12.0), _ => None };
        let n = match c.n { Some(v) if v > 0.0 => Some(v), _ => None };
        let s = match c.slope { Some(v) if v.is_finite() => Some(v), _ => None };
        let mut why: Vec<&str> = Vec::new();
        if d.is_none() { why.push("diameter"); }
        if n.is_none() { why.push("roughness"); }
        if s.is_none() { why.push("slope"); }
        if let Some(sv) = s { if sv <= 0.0 { why.push("adverse or flat slope"); } }
        let m = match (d, n, s) { (Some(d), Some(n), Some(s)) if s > 0.0 => manning_full(d, n, s), _ => None };
        let q = c.inflow_cfs;
        let rec = ConduitOut {
            id: c.id.clone(), from: c.from.clone(), to: c.to.clone(),
            length_ft: c.length_ft, diameter_in: c.diameter_in, n,
            material: c.material.clone().filter(|s| !s.is_empty()),
            slope: s, slope_source: c.slope_source.clone().filter(|s| !s.is_empty()),
            slope_provisional: c.slope_provisional,
            area_ft2: m.map(|m| fx(m.0, 4)),
            capacity_cfs: m.map(|m| fx(m.2, 2)),
            v_full_fps: m.map(|m| fx(m.2 / m.0, 2)),
            q_peak_cfs: q.map(|q| fx(q, 2)),
            ratio: match (m, q) { (Some(m), Some(q)) if m.2 > 0.0 => Some(fx(q / m.2, 3)), _ => None },
            surcharged: false, surcharge_ft: None,
            hgl_up_ft: None, hgl_dn_ft: None, egl_up_ft: None, egl_dn_ft: None,
            hf_ft: None, minor_ft: None, v_fps: None,
            unknown: if why.is_empty() { None } else { Some(why.join(", ")) },
            provisional: c.slope_provisional || !why.is_empty(),
        };
        if !why.is_empty() { unknown += 1; }
        out.push(rec);
        rec_by_id.insert(c.id.as_str(), i);
    }

    // ---- 2. the HGL / EGL pass
    // `nextOf[id]` only where the next conduit exists; a key's falsiness is
    // what the JavaScript tests, so an empty id counts as no next.
    let mut next_of: HashMap<&str, &str> = HashMap::new();
    for c in cd.iter() {
        if let Some(nx) = c.next.as_deref() {
            if by_id.contains_key(nx) { next_of.insert(c.id.as_str(), nx); }
        }
    }
    let has_next = |id: &str| next_of.get(id).is_some_and(|s| !s.is_empty());
    let mut tails: Vec<&str> = Vec::new();
    for c in cd.iter() { if !has_next(&c.id) { tails.push(c.id.as_str()); } }
    let mut up_of: HashMap<&str, Vec<&str>> = HashMap::new();
    for c in cd.iter() {
        let Some(&nx2) = next_of.get(c.id.as_str()) else { continue };
        if nx2.is_empty() { continue; }
        up_of.entry(nx2).or_default().push(c.id.as_str());
    }
    // nodeOut, as a plain object: insertion order of keys + the records
    let mut node_keys: Vec<String> = Vec::new();
    let mut node_out: HashMap<String, NodeOut> = HashMap::new();
    let mut energy: Vec<EnergyCheck> = Vec::new();
    let mut chains: Vec<Chain> = Vec::new();
    let node_of = |id: &str| by_node.get(id).map(|&i| &nd[i]);
    let finite = |v: Option<f64>| v.filter(|x| x.is_finite());

    for &tail in tails.iter() {
        // startEnergy
        let tc = &cd[by_id[tail]];
        let dn = node_of(tc.to.as_str());
        let (z0, src) = if let Some(t) = finite(job.tailwater_ft) {
            (t, "tailwater (given)")
        } else if let Some(v) = dn.and_then(|n| finite(n.invert_ft)) {
            (v, "the outlet's surveyed invert")
        } else if let Some(v) = dn.and_then(|n| finite(n.rim_ft)) {
            (v, "the outlet's lidar ground (assumed)")
        } else {
            (0.0, "datum (no elevation at the outlet)")
        };
        let mut chain: Vec<String> = Vec::new();
        let mut guard = 0u32;
        let mut queue: std::collections::VecDeque<(&str, f64)> = std::collections::VecDeque::new();
        queue.push_back((tail, z0));
        let mut seen: HashMap<&str, bool> = HashMap::new();
        while let Some((id, e0)) = queue.pop_front() {
            if seen.contains_key(id) { continue; }
            let g0 = guard; guard += 1;
            if g0 > 10000 { continue; }
            seen.insert(id, true);
            let ri = rec_by_id[id];
            let (q2, a2, nn, d2, len) = {
                let r = &out[ri];
                (r.q_peak_cfs, r.area_ft2, r.n, r.diameter_in.map(|d| d / 12.0), r.length_ft)
            };
            let (mut hf, mut minor, mut v) = (None, None, None);
            let truthy = |x: Option<f64>| x.filter(|v| *v != 0.0 && !v.is_nan());
            if let (Some(q2), Some(a2), Some(nn), Some(d2)) = (q2, truthy(a2), truthy(nn), truthy(d2)) {
                let vv = q2 / a2;
                let rp = js_pow(d2 / 4.0, 2.0 / 3.0);
                let sf = js_pow(q2 * nn / (1.49 * a2 * rp), 2.0);
                let l = match len { Some(l) if l != 0.0 && !l.is_nan() => l, _ => 0.0 };
                hf = Some(sf * l);
                minor = Some(k_ent * vv * vv / (2.0 * HYD_G));
                v = Some(vv);
            }
            let e1 = match (hf, minor) { (Some(h), Some(m)) => e0 + h + m, _ => e0 };
            let vh = match v { Some(v) => v * v / (2.0 * HYD_G), None => 0.0 };
            let up_id = cd[by_id[id]].from.clone();
            let dn_id = cd[by_id[id]].to.clone();
            {
                let r = &mut out[ri];
                r.egl_dn_ft = Some(fx(e0, 4));
                r.egl_up_ft = Some(fx(e1, 4));
                r.hf_ft = hf.map(|h| fx(h, 4));
                r.minor_ft = minor.map(|m| fx(m, 4));
                r.v_fps = v.map(|v| fx(v, 2));
                r.hgl_dn_ft = Some(fx(e0 - vh, 4));
                r.hgl_up_ft = Some(fx(e1 - vh, 4));
            }
            energy.push(EnergyCheck { id: id.to_string(), d_e: e1 - e0,
                                      losses: match (hf, minor) { (Some(h), Some(m)) => h + m, _ => 0.0 } });
            let up_rim = node_of(up_id.as_str()).and_then(|n| n.rim_ft);
            {
                let r = &mut out[ri];
                if let Some(rim) = up_rim.filter(|x| x.is_finite()) {
                    if r.hgl_up_ft.unwrap() > rim {
                        r.surcharged = true;
                        r.surcharge_ft = Some(fx(r.hgl_up_ft.unwrap() - rim, 2));
                    }
                }
            }
            let r = &out[ri];
            let up_rec = NodeOut { id: up_id.clone(), hgl_ft: r.hgl_up_ft, egl_ft: r.egl_up_ft,
                                   rim_ft: up_rim, surcharged: r.surcharged, via: id.to_string() };
            if !node_out.contains_key(&up_id) { node_keys.push(up_id.clone()); }
            node_out.insert(up_id, up_rec);
            if !node_out.contains_key(&dn_id) {
                let dn_rim = node_of(dn_id.as_str()).and_then(|n| n.rim_ft);
                let rec = NodeOut { id: dn_id.clone(), hgl_ft: r.hgl_dn_ft, egl_ft: r.egl_dn_ft,
                                    rim_ft: dn_rim, surcharged: false, via: id.to_string() };
                node_keys.push(dn_id.clone());
                node_out.insert(dn_id, rec);
            }
            chain.push(id.to_string());
            if let Some(ups) = up_of.get(id) {
                for &u in ups { queue.push_back((u, e1)); }
            }
        }
        chains.push(Chain { tail: tail.to_string(), start_ft: fx(z0, 3), start_source: src.to_string(),
                            conduits: chain });
    }

    // ---- 3. the inlets
    let mut inlets: Vec<InletOut> = Vec::new();
    for q in job.inlets.iter() {
        let form = match q.form.as_deref() { Some(f) if !f.is_empty() => f.to_string(), _ => "sag".to_string() };
        let mut rec = InletOut {
            id: q.id.clone(), node: q.node.clone().filter(|s| !s.is_empty()), form,
            depth_ft: q.depth_ft, weir_cfs: None, orifice_cfs: None, capacity_cfs: None,
            mode: None, unknown: None, q_approach_cfs: q.q_cfs, efficiency: None, rf: None, rs: None,
        };
        let gr = match q.grate {
            Some(g) if g.p_ft.is_some_and(|p| p > 0.0) && g.a_ft2.is_some_and(|a| a > 0.0) => g,
            _ => {
                rec.unknown = Some("grate size not surveyed".into());
                inlets.push(rec);
                continue;
            }
        };
        let (p, a) = (gr.p_ft.unwrap(), gr.a_ft2.unwrap());
        if rec.form == "sag" {
            let d = match rec.depth_ft { Some(d) if d > 0.0 => d, _ => {
                rec.unknown = Some("ponded depth unknown".into());
                inlets.push(rec);
                continue;
            } };
            let cw = q.cw.unwrap_or(3.0);
            let co = q.co.unwrap_or(0.67);
            let qw = cw * p * js_pow(d, 1.5);
            let qo = co * a * (2.0 * HYD_G * d).sqrt();
            rec.weir_cfs = Some(fx(qw, 2));
            rec.orifice_cfs = Some(fx(qo, 2));
            rec.capacity_cfs = Some(fx(qw.min(qo), 2));
            // Math.min: NaN if either is NaN
            if qw.is_nan() || qo.is_nan() { rec.capacity_cfs = Some(f64::NAN); }
            rec.mode = Some(if qw <= qo { "weir" } else { "orifice" }.into());
        } else {
            let v0 = q.v0_fps.unwrap_or(0.0);
            // `gr.length_ft || q.L_ft`
            let lg = match gr.length_ft { Some(l) if l != 0.0 && !l.is_nan() => Some(l), _ => q.l_ft };
            let ok = q.v_fps.is_some_and(|v| v > 0.0) && q.sx.is_some_and(|s| s > 0.0)
                && lg.is_some_and(|l| l > 0.0) && q.e0.is_some() && rec.q_approach_cfs.is_some();
            if !ok {
                rec.unknown = Some("gutter flow, cross slope or grate length unknown".into());
                inlets.push(rec);
                continue;
            }
            let (v, sx, lg, e0) = (q.v_fps.unwrap(), q.sx.unwrap(), lg.unwrap(), q.e0.unwrap());
            let mut rf = 1.0 - 0.09 * (v - v0);
            if rf > 1.0 { rf = 1.0; }
            if rf < 0.0 { rf = 0.0; }
            let rs = 1.0 / (1.0 + 0.15 * js_pow(v, 1.8) / (sx * js_pow(lg, 2.3)));
            let eff = rf * e0 + rs * (1.0 - e0);
            rec.rf = Some(fx(rf, 4));
            rec.rs = Some(fx(rs, 4));
            rec.efficiency = Some(fx(eff, 4));
            rec.capacity_cfs = Some(fx(eff * rec.q_approach_cfs.unwrap(), 2));
            rec.mode = Some("on grade".into());
        }
        inlets.push(rec);
    }

    let mut nodes_out: Vec<NodeOut> = object_order(&node_keys).into_iter()
        .map(|k| node_out.remove(&node_keys[k]).expect("a node record")).collect();
    let key = |r: &NodeOut| match r.hgl_ft { Some(h) if h != 0.0 && !h.is_nan() => h, _ => 0.0 };
    nodes_out.sort_by(|a, b| {
        let d = key(b) - key(a);
        if d < 0.0 { core::cmp::Ordering::Less } else if d > 0.0 { core::cmp::Ordering::Greater }
        else { core::cmp::Ordering::Equal }
    });
    let mut worst: Option<usize> = None;
    for (i, r) in out.iter().enumerate() {
        if let Some(ra) = r.ratio {
            match worst {
                None => worst = Some(i),
                Some(w) => if ra > out[w].ratio.unwrap() { worst = Some(i); },
            }
        }
    }
    let surcharged = out.iter().filter(|r| r.surcharged).map(|r| r.id.clone()).collect();
    let worst = worst.map(|w| {
        let r = &out[w];
        Worst { id: r.id.clone(), ratio: r.ratio, capacity_cfs: r.capacity_cfs, q_peak_cfs: r.q_peak_cfs }
    });
    let total = out.len();
    HydResult {
        conduits: out, nodes: nodes_out, inlets, chains, energy_checks: energy,
        entrance_k: k_ent, g: HYD_G, unknown_conduits: unknown, total_conduits: total,
        surcharged, worst,
    }
}

/// What the host knows beside the [`Network`] structs: the Manning n per
/// material (`PIPE_N`), each link's material, each node's surveyed grate size,
/// the design storm's flow per link and which links the user has broken.
pub struct PipeHost<'a> {
    /// `material` of each link, by link index (`c.material`).
    pub materials: &'a [Option<String>],
    /// `size_in` of each node, by node index (the grate size; none surveyed today).
    pub node_size_in: &'a [Option<f64>],
    /// The design storm's peak per link, by link index; none = no storm run.
    pub flows: Option<&'a [Option<f64>]>,
    /// `SBMM.storm.statusOf(id) === "broken"`, by link index.
    pub broken: &'a dyn Fn(usize) -> bool,
}

/// `PIPE_N` (js/pipes.js): Manning's n by the CAD's material.
pub fn pipe_n(material: &str) -> Option<f64> {
    match material {
        "corrugated HDPE" => Some(0.024),
        "HDPE" => Some(0.012),
        "RCP" => Some(0.013),
        "CMP" => Some(0.024),
        _ => None,
    }
}

/// The slope source of a pair whose elevations are of different kinds.
pub const MIXED_SLOPE: &str = "mixed invert and lidar ground — not a slope";

/// `jobFor(flows)` (js/pipes.js): the job the app hands the kernel. The
/// network must be [`Network::prepare`]d (its `ground_ft` are the app's
/// `rims`).
pub fn pipe_job(net: &Network, host: &PipeHost<'_>) -> HydJob {
    let elev = |k: usize| -> (Option<f64>, bool) {
        let Some(n) = net.nodes.get(k) else { return (None, false) };
        if n.invert_ft.is_some() { return (n.invert_ft, true); }
        (n.ground_ft, false)
    };
    let conduits = net.links.iter().enumerate().map(|(k, c)| {
        let (az, asv) = elev(c.from);
        let (bz, bsv) = elev(c.to);
        // `c.length_ft || 0`
        let l = if c.length_ft.is_nan() || c.length_ft == 0.0 { 0.0 } else { c.length_ft };
        let mixed = az.is_some() && bz.is_some() && asv != bsv;
        let s = match (az, bz) { (Some(a), Some(b)) if l > 0.0 && !mixed => Some((a - b) / l), _ => None };
        let material = host.materials.get(k).cloned().flatten().filter(|m| !m.is_empty());
        let broken = (host.broken)(k);
        let inflow = host.flows.and_then(|f| f.get(k).copied().flatten())
            .filter(|q| *q > 0.0 && !broken).map(|q| js_to_fixed(q, 2));
        HydConduit {
            id: c.id.clone(), from: net.nodes[c.from].id.clone(), to: net.nodes[c.to].id.clone(),
            length_ft: Some(l), diameter_in: c.size_in,
            n: material.as_deref().and_then(pipe_n), material: material.clone(),
            slope: s,
            slope_source: Some(if mixed { MIXED_SLOPE } else if asv && bsv { "invert" } else { "rim" }.into()),
            slope_provisional: !(asv && bsv),
            inflow_cfs: inflow,
            next: net.next_of(k).map(|q| net.links[q].id.clone()),
        }
    }).collect();
    let nodes = net.nodes.iter().map(|n| HydNode {
        id: n.id.clone(), kind: Some(n.kind.clone()), rim_ft: n.ground_ft, invert_ft: n.invert_ft,
    }).collect();
    let inlets = net.nodes.iter().enumerate()
        .filter(|(_, n)| n.kind == "grate" || n.kind == "round_inlet")
        .map(|(k, n)| {
            let sz = host.node_size_in.get(k).copied().flatten().filter(|s| *s > 0.0);
            HydInlet {
                id: n.id.clone(), node: Some(n.id.clone()), form: Some("sag".into()),
                grate: sz.map(|s| Grate { p_ft: Some(4.0 * s / 12.0), a_ft2: Some((s / 12.0) * (s / 12.0)),
                                          length_ft: Some(s / 12.0) }),
                depth_ft: None, ..HydInlet::default()
            }
        }).collect();
    HydJob { conduits, nodes, inlets, tailwater_ft: None, entrance_k: Some(0.5) }
}
