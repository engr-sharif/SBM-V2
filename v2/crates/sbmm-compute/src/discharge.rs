//! The first discharge of a body of water through the storm network, as the
//! network itself says it goes.
//!
//! A raindrop set down at a conduit's inlet takes ONE barrel — the kernel's
//! rule, and right for one drop — so where a water body leaves through parallel
//! barrels (the impoundment's two 24-in pipes) a raindrop could only ever show
//! one of them. The discharge is therefore the CONDUIT CHAIN, walked from the
//! inlet to where the pipes let the water out, with every parallel barrel drawn
//! beside it in its own drawn line, and ordinary descent from there on
//! (js/water.js `pipeChainRoute`, `parallelBarrels`, `barrelWords`). The water
//! goes down the spine once: the pipe length is the spine's, not the sum of
//! the barrels (812.2 ft for the impoundment, not 1,624.5).

use crate::{grid_of, run_json, Host, Step};
use sbmm_kernels::network::Network;
use sbmm_kernels::trace::{Leg, Trace, TraceOptions, Tracer, HALF_COARSE, HALF_FINE};
use sbmm_kernels::flowpath::Reason;
use sbmm_kernels::Grid;
use serde_json::Value;

/// How far apart two barrels of one crossing may sit, ft (js/water.js `PARALLEL_FT`).
pub const PARALLEL_FT: f64 = 30.0;
/// A count in words, as a card says it.
const COUNT: [&str; 7] = ["no", "one", "two", "three", "four", "five", "six"];

/// Walk `next` from a conduit: it stops at one in `stop` (already on the
/// spine), at one that does not work, and at a repeat — a chain is a chain,
/// not a cycle (`conduitChain`).
pub fn chain(net: &Network, from: usize, stop: &[usize], off: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut k = Some(from);
    while let Some(i) = k {
        if out.contains(&i) || stop.contains(&i) || off(i) {
            break;
        }
        out.push(i);
        k = net.next_of(i);
    }
    out
}

/// A conduit whose inlet is nobody else's outlet: the head of a crossing.
fn head(net: &Network, i: usize) -> bool {
    let q = &net.links[i];
    !net.links.iter().any(|k| k.id != q.id && k.to == q.from)
}

/// The other barrels that carry the same water as conduit `i`: the same size,
/// heads of the crossing both, inlets within [`PARALLEL_FT`], nearly the same
/// length (two barrels of one crossing are the same crossing), and chains that
/// share a conduit or end at the same node (`parallelBarrels`). Empty where
/// `i` is not itself a head or has no such sibling.
pub fn barrels(net: &Network, i: usize, off: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let Some(c) = net.links.get(i) else { return Vec::new() };
    if !head(net, i) {
        return Vec::new();
    }
    let a = &net.nodes[c.from];
    let mine = chain(net, i, &[], off);
    let end = |ch: &[usize]| ch.last().map(|&k| net.links[k].to);
    let my_end = end(&mine);
    let len = |k: usize| {
        let l = &net.links[k];
        if l.length_ft.is_finite() { l.length_ft } else { (net.nodes[l.to].x - net.nodes[l.from].x).hypot(net.nodes[l.to].y - net.nodes[l.from].y) }
    };
    let mut out = Vec::new();
    for (k, q) in net.links.iter().enumerate() {
        if k == i || off(k) || q.size_in != c.size_in || !head(net, k) {
            continue;
        }
        let b = &net.nodes[q.from];
        if (b.x - a.x).hypot(b.y - a.y) > PARALLEL_FT {
            continue;
        }
        let (lo, hi) = (len(k).min(len(i)), len(k).max(len(i)));
        if !(hi > 0.0) || lo / hi < 0.75 {
            continue;
        }
        let ch = chain(net, k, &[], off);
        if !ch.iter().any(|x| mine.contains(x)) && !(my_end.is_some() && end(&ch) == my_end) {
            continue;
        }
        out.push(k);
    }
    out
}

/// `n` barrels of conduit `i`'s size, in words: "two 24-in pipes".
pub fn barrel_words(net: &Network, i: usize, n: usize) -> String {
    let size = net.links.get(i).and_then(|l| l.size_in).map_or(String::new(), |s| format!("{}-in ", s.round()));
    format!("{} {size}pipes", COUNT.get(n).copied().map_or(n.to_string(), str::to_string))
}

/// A discharge asked for: the conduit the water first leaves through, what is
/// taken not to work, and the run past the pipes' end once it is begun.
pub struct Ask {
    pub id: String,
    pub broken: Vec<String>,
    plan: Option<Plan>,
    tracer: Option<Box<Tracer>>,
}

/// The chain: the spine and its parallel branches, as link indices.
struct Plan {
    spine: Vec<usize>,
    branches: Vec<Vec<usize>>,
}

impl Ask {
    pub fn new(id: String, broken: Vec<String>) -> Ask {
        Ask { id, broken, plan: None, tracer: None }
    }
}

impl Host {
    /// One step of a discharge: the chain is laid out from the network at
    /// once, then the run on from where its spine ends is traced window by
    /// window as a raindrop's is, not let back into a conduit the chain used.
    pub(crate) fn discharge(&mut self, ask: &mut Ask) -> Step {
        if let Err(step) = self.network() {
            return step;
        }
        let Some(net) = self.network.as_ref().and_then(|n| n.as_ref()) else { return Step::Fail("this pack has no storm network".into()) };
        let broken: Vec<usize> = net.links.iter().enumerate().filter(|(_, l)| ask.broken.contains(&l.id)).map(|(k, _)| k).collect();
        if ask.plan.is_none() {
            let off = |k: usize| net.links[k].broken || broken.contains(&k);
            let Some(first) = net.links.iter().position(|l| l.id == ask.id) else { return Step::Fail(format!("no conduit called {} in the storm network", ask.id)) };
            if off(first) {
                return Step::Fail(format!("{} is taken not to work", net.links[first].label));
            }
            let spine = chain(net, first, &[], &off);
            let branches: Vec<Vec<usize>> = barrels(net, first, &off).into_iter().map(|k| chain(net, k, &spine, &off)).filter(|b| !b.is_empty()).collect();
            let last = net.links[*spine.last().expect("a chain holds its first conduit")].to;
            let used: Vec<usize> = spine.iter().chain(branches.iter().flatten()).copied().collect();
            let out = &net.nodes[last];
            ask.tracer = Some(Box::new(Tracer::new(out.x, out.y, TraceOptions { storm: true, broken: broken.clone(), used, ..Default::default() })));
            ask.plan = Some(Plan { spine, branches });
        }
        let t = ask.tracer.as_mut().expect("begun with the plan");
        // the run on from the pipes' end, as the raindrop's step runs it: the nodes round the point, then a
        // square of the one grid they pick
        let [cx, cy] = t.at();
        let c = self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
        let near = match self.survey.windows([cx - c, cy - c, cx + c, cy + c], 2) {
            Ok(w) => w,
            Err(files) => return Step::Need(files),
        };
        let near: Vec<Option<Grid>> = near.into_iter().map(|w| w.map(grid_of)).collect();
        let pick = near.iter().position(|g| g.as_ref().is_some_and(|g| sbmm_kernels::job::dem_at(std::slice::from_ref(g), cx, cy).is_some()));
        let mut stack: Vec<Grid> = Vec::new();
        for (k, g) in near.into_iter().enumerate() {
            if pick != Some(k) {
                stack.extend(g);
                continue;
            }
            let half = if self.survey.grids[k].cell <= 1.0 { HALF_FINE } else { HALF_COARSE };
            match self.survey.window(k, [cx - half, cy - half, cx + half, cy + half], 2) {
                Ok(w) => stack.extend(w.map(grid_of)),
                Err(files) => return Step::Need(files),
            }
        }
        if !t.advance(&stack, Some(net)) {
            return Step::More;
        }
        let tail = ask.tracer.take().and_then(|t| t.finish());
        let plan = ask.plan.as_ref().expect("planned");
        let (run, renamed) = assemble(net, plan, tail);
        let mut v = run_json(&run, Some(net));
        // the barrels of one crossing are one passage, said once: "two 24-in pipes"
        if let Some(legs) = v["flow"]["legs"].as_array_mut() {
            for (k, name) in renamed {
                if let Some(l) = legs.get_mut(k) {
                    l["name"] = Value::from(name);
                }
            }
        }
        v["chain"] = serde_json::json!({
            "spine": plan.spine.iter().map(|&k| net.links[k].id.clone()).collect::<Vec<_>>(),
            "parallel": plan.branches.iter().map(|b| b.iter().map(|&k| net.links[k].id.clone()).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "words": first_words(net, plan),
        });
        Step::Done(v)
    }
}

/// The first discharge in words: "through the two 24-in pipes", or through the one conduit by name.
fn first_words(net: &Network, plan: &Plan) -> String {
    let first = plan.spine[0];
    let n = 1 + plan.branches.len();
    if n > 1 { format!("through the {}", barrel_words(net, first, n)) } else { format!("through {}", net.links[first].label) }
}

/// The run: the chain's own points (the spine's inlet, then each of its
/// outlets), every leg of the spine with each parallel barrel's leg at the same
/// stretch beside it, then the run on from the spine's end. Answers which legs
/// (by index) are a set of barrels and what they are called together.
fn assemble(net: &Network, plan: &Plan, tail: Option<Trace>) -> (Trace, Vec<(usize, String)>) {
    let node_z = |n: usize| net.rim_for(n);
    let at = |n: usize| [net.nodes[n].x, net.nodes[n].y];
    let len = |k: usize| {
        let l = &net.links[k];
        if l.length_ft.is_finite() { (l.length_ft * 10.0).round() / 10.0 } else { (net.nodes[l.to].x - net.nodes[l.from].x).hypot(net.nodes[l.to].y - net.nodes[l.from].y) }
    };
    let leg = |k: usize, i: usize| {
        let l = &net.links[k];
        Leg { link: k, at: i, length_ft: len(k), from: at(l.from), from_z: node_z(l.from), to: at(l.to), to_z: node_z(l.to) }
    };
    let head = net.links[plan.spine[0]].from;
    let mut pts = vec![at(head)];
    let mut zraw = vec![node_z(head).unwrap_or(f64::NAN)];
    let mut legs: Vec<Leg> = Vec::new();
    let mut renamed: Vec<(usize, String)> = Vec::new();
    let mut pipe_ft = 0.0;
    for (i, &k) in plan.spine.iter().enumerate() {
        let side: Vec<usize> = plan.branches.iter().filter_map(|b| b.get(i).copied()).collect();
        let words = (!side.is_empty()).then(|| barrel_words(net, k, side.len() + 1));
        if let Some(w) = &words {
            renamed.push((legs.len(), w.clone()));
        }
        legs.push(leg(k, i));
        for s in side {
            if let Some(w) = &words {
                renamed.push((legs.len(), w.clone()));
            }
            legs.push(leg(s, i));
        }
        pipe_ft += len(k);
        let to = net.links[k].to;
        pts.push(at(to));
        zraw.push(node_z(to).unwrap_or(f64::NAN));
    }
    let out = net.links[*plan.spine.last().expect("a spine")].to;
    let ends_at_outfall = net.nodes[out].id == "outfall" || net.nodes[out].kind == "outfall";
    let chain_z: Vec<f64> = zraw.clone();
    let drop_z = chain_z.iter().copied().find(|v| !v.is_nan());
    let mut run = Trace {
        pts, zraw, ponds: Vec::new(), legs, reason: Reason::Nodata, end: [at(out)[0], at(out)[1], f64::NAN],
        length_ft: 0.0, pipe_ft, drop_z, z_last: chain_z.iter().rev().copied().find(|v| !v.is_nan()), fall_ft: None,
        hops: 0, steps: 0, cells: Vec::new(), searched_ft: 0.0, storm: true, outfall: ends_at_outfall,
    };
    if let Some(t) = tail {
        // the run begins where the spine ends: that point is the chain's last already
        let same = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.01;
        let skip = usize::from(t.pts.first().is_some_and(|p| same(*p, *run.pts.last().unwrap())));
        let base = run.pts.len() - skip;
        run.pts.extend(t.pts.iter().skip(skip));
        run.zraw.extend(t.zraw.iter().skip(skip));
        run.legs.extend(t.legs.into_iter().map(|mut g| { g.at += base; g }));
        run.ponds = t.ponds;
        run.reason = t.reason;
        run.end = t.end;
        run.length_ft = t.length_ft;
        run.pipe_ft += t.pipe_ft;
        if t.z_last.is_some() {
            run.z_last = t.z_last;
        }
        run.hops = t.hops;
        run.steps = t.steps;
        run.cells = t.cells;
        run.searched_ft = t.searched_ft;
        run.outfall = run.outfall || t.outfall;
    }
    run.fall_ft = match (run.drop_z, run.z_last) {
        (Some(a), Some(b)) => Some(a - b),
        _ => None,
    };
    (run, renamed)
}
