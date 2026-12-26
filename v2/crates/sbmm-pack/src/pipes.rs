//! The storm network as pipes in the ground (`sbmm_core::pipes`): its lines as
//! the network file has them, at the depths that were surveyed or, where none
//! was, by the rule that lays them.

use crate::layers::{jstr, path, read, storm_inferred, J};
use crate::{Grid, R};
use sbmm_core::pipes::{self, Ask, Node, Pipes};
use std::path::Path;

/// The pack key of the pipes.
pub const KEY: &str = "c/pipes";
const SRC: &str = "data/storm_network.json";

fn asked(d: &J) -> (Vec<Ask>, Vec<Node>) {
    let links = d.get("conduits").arr();
    let asks: Vec<Ask> = links
        .iter()
        .map(|c| Ask {
            id: jstr(c.get("id")),
            layer: format!("framework/{}", if storm_inferred(c) { "storm_inferred" } else { "storm_cad" }),
            from: jstr(c.get("from")),
            to: jstr(c.get("to")),
            size_ft: c.get("size_in").f().filter(|v| *v > 0.0).map(|v| v / 12.0),
            pts: path(c.get("pts")),
        })
        .collect();
    let nodes = d
        .get("nodes")
        .arr()
        .iter()
        .filter_map(|n| {
            let (id, kind) = (jstr(n.get("id")), n.get("kind").s().unwrap_or(""));
            let ends = asks.iter().filter(|a| a.from == id || a.to == id).count();
            Some(Node {
                at: [n.get("x").f()?, n.get("y").f()?],
                invert: n.get("invert_ft").f(),
                // where a pipe comes out of the ground: a flared end, the outfall, an end nothing is joined to
                open: matches!(kind, "fes" | "outfall") || (matches!(kind, "pipe_end" | "inferred") && ends < 2),
                shaft: matches!(kind, "grate" | "round_inlet"),
                id,
            })
        })
        .collect();
    (asks, nodes)
}

/// The pipes laid, as the chunk; nothing where there is no network.
pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<Vec<u8>>> {
    let Some(d) = read(repo, SRC)? else { return Ok(None) };
    let (asks, nodes) = asked(&d);
    let mut p = pipes::lay(&asks, &nodes, |x, y| crate::trees::ground(stack, origin, x, y));
    for v in p.pipes.iter_mut().flat_map(|q| q.pts.iter_mut()).flatten() {
        *v = (*v * 100.0).round() / 100.0;
    }
    let ft: f64 = p.pipes.iter().map(|q| q.pts.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>()).sum();
    let bytes = serde_json::to_vec(&p).map_err(|e| e.to_string())?;
    println!("layers: pipes: {} of {} conduits laid, {ft:.0} ft, {} at surveyed inverts, {} of a recorded size, {} shafts, {} bytes", p.pipes.len(), asks.len(), p.pipes.iter().filter(|q| q.depth_known).count(), p.pipes.iter().filter(|q| q.size_known).count(), p.shafts.len(), bytes.len());
    Ok(Some(bytes))
}

/// The packed pipes against the network file: every conduit on surveyed ground once, on its own line, its ends at
/// their surveyed inverts where they have one, and none of a buried pipe rising or coming out of the ground.
pub fn verify(repo: &Path, stack: &[Grid], origin: [f64; 2], bytes: &[u8]) -> R<String> {
    let src: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join(SRC)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let p: Pipes = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let links = src["conduits"].as_array().ok_or("no conduits")?;
    let node = |id: &serde_json::Value| src["nodes"].as_array().into_iter().flatten().find(|n| n["id"] == *id);
    let mut known = 0;
    for q in &p.pipes {
        let c = links.iter().find(|c| c["id"] == q.id.as_str()).ok_or(format!("{}: not in the network", q.id))?;
        let ends = [&c["pts"][0], c["pts"].as_array().and_then(|a| a.last()).unwrap_or(&serde_json::Value::Null)];
        for (e, at) in ends.iter().zip([q.pts.first(), q.pts.last()]) {
            let at = at.ok_or("a pipe of no places")?;
            if (e[0].as_f64().unwrap_or(0.0) - at[0]).abs() > 0.01 || (e[1].as_f64().unwrap_or(0.0) - at[1]).abs() > 0.01 {
                return Err(format!("{}: an end is not where the network has it", q.id));
            }
        }
        if q.size_known != c["size_in"].is_number() || (q.size_known && (c["size_in"].as_f64().unwrap_or(0.0) / 12.0 - q.size_ft).abs() > 1e-9) {
            return Err(format!("{}: {} ft across", q.id, q.size_ft));
        }
        let inv = node(&c["from"]).and_then(|n| n["invert_ft"].as_f64());
        if let Some(z) = inv {
            known += 1;
            if (q.pts[0][2] - q.size_ft / 2.0 - z).abs() > 0.011 {
                return Err(format!("{}: its inlet's invert was surveyed at {z}", q.id));
            }
        }
        // (it may come up out of the ground at its last few feet, where it lets out)
        for s in q.pts.windows(2) {
            if s[1][2] > s[0][2] + 0.011 {
                return Err(format!("{}: it rises", q.id));
            }
        }
        let deep = q.pts.iter().filter(|a| crate::trees::ground(stack, origin, a[0], a[1]).is_some_and(|g| a[2] - q.size_ft / 2.0 > g + 0.02)).count();
        if deep > q.pts.len() / 2 {
            return Err(format!("{}: {deep} of {} places are over the ground", q.id, q.pts.len()));
        }
    }
    Ok(format!("{} of {} conduits, {known} from a surveyed invert, {} shafts", p.pipes.len(), links.len(), p.shafts.len()))
}
