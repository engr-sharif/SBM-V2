//! The still water of the site as the view draws it: each body EA mapped, with the level the lidar has its
//! surface at.
//!
//! A laser off still water comes back flat: the commonest elevation inside a body's outline, to a tenth of a foot, is
//! its surface, IF a fair part of the outline has it and next to nothing inside lies lower (water is the lowest
//! ground there is), or a third of the outline has it whatever is under it (a pit with a deeper corner). A body with no such flat has none, and is drawn as the photograph has it. This is a level to
//! DRAW at; the levels an analysis starts from are its own.

use crate::{sample, Grid};
use sbmm_core::pack::Pool;
use sbmm_kernels::point_in_poly;
use serde_json::Value as J;

/// The geodatabase, where the repository has it.
pub fn source(repo: &std::path::Path) -> Option<J> {
    serde_json::from_str(&std::fs::read_to_string(repo.join("data/design_gis.json")).ok()?).ok()
}

/// Water, from the geodatabase's outlines and the survey's heights.
pub fn build(gis: &J, stack: &[Grid], origin: [f64; 2]) -> Vec<Pool> {
    let mut out: Vec<Pool> = Vec::new();
    let empty = Vec::new();
    for f in gis["features"].as_array().unwrap_or(&empty) {
        if f["properties"]["layer"] != "water" {
            continue;
        }
        let rings: Vec<&J> = match f["geometry"]["type"].as_str() {
            Some("Polygon") => vec![&f["geometry"]["coordinates"][0]],
            Some("MultiPolygon") => f["geometry"]["coordinates"].as_array().unwrap_or(&empty).iter().map(|p| &p[0]).collect(),
            _ => continue,
        };
        for r in rings {
            let ring: Vec<[f64; 2]> = r.as_array().unwrap_or(&empty).iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect();
            let Some(level) = level(&ring, stack, origin) else { continue };
            let mid = |r: &[[f64; 2]]| [r.iter().map(|p| p[0]).sum::<f64>() / r.len() as f64, r.iter().map(|p| p[1]).sum::<f64>() / r.len() as f64];
            // the geodatabase and the drawings both carry most of them
            let m = mid(&ring);
            if out.iter().any(|p| { let q = mid(&p.ring); (q[0] - m[0]).hypot(q[1] - m[1]) < 6.0 }) {
                continue;
            }
            out.push(Pool { name: f["properties"]["name"].as_str().unwrap_or("").into(), level, ring: ring.iter().map(|p| p.map(|v| (v * 10.0).round() / 10.0)).collect() });
        }
    }
    out
}

/// The flat return inside a ring, feet; `None` where there is none.
fn level(ring: &[[f64; 2]], stack: &[Grid], origin: [f64; 2]) -> Option<f64> {
    if ring.len() < 4 {
        return None;
    }
    let b = ring.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let step = (((b[2] - b[0]) * (b[3] - b[1]) / 40_000.0).sqrt() / 2.0).ceil().max(1.0) as i64 * 2;
    let mut z = Vec::new();
    let mut inside = 0usize;
    let on = |v: f64| (v as i64).div_euclid(step) * step;
    let mut y = on(b[1] - origin[1]);
    while y as f64 + origin[1] <= b[3] {
        let mut x = on(b[0] - origin[0]);
        while x as f64 + origin[0] <= b[2] {
            if point_in_poly(x as f64 + origin[0], y as f64 + origin[1], ring) {
                inside += 1;
                if let (v, Some(k)) = sample(stack, x, y) {
                    z.push(stack[k].zmin + (v as f64 - 1.0) * stack[k].step);
                }
            }
            x += step;
        }
        y += step;
    }
    // (Clear Lake: the survey has no ground under it, and its shore is not its level)
    if z.len() < 12 || z.len() * 2 < inside {
        return None;
    }
    z.sort_by(f64::total_cmp);
    let (mut best, mut n) = (0.0, 0usize);
    let mut lo = 0;
    for hi in 0..z.len() {
        while z[hi] - z[lo] > 0.2 {
            lo += 1;
        }
        if hi - lo + 1 > n {
            (n, best) = (hi - lo + 1, z[(hi + lo) / 2]);
        }
    }
    let near = z.iter().filter(|v| (*v - best).abs() <= 0.3).count();
    let under = z.iter().filter(|v| **v < best - 0.3).count();
    ((near * 10 >= z.len() && under * 10 <= z.len()) || near * 3 >= z.len()).then_some((best * 100.0).round() / 100.0)
}

/// The pools as the pack has them, against the source by the rule said another way: the level is the surface of
/// at least a tenth of the ground inside, no more than a tenth lies under it, and it is the outline's own.
pub fn verify(pools: &[Pool], gis: &J, stack: &[Grid], origin: [f64; 2]) -> Result<String, String> {
    let again = build(gis, stack, origin);
    if again.len() != pools.len() {
        return Err(format!("{} pools in the pack, {} in the source", pools.len(), again.len()));
    }
    for (p, q) in pools.iter().zip(&again) {
        let (mut at, mut under, mut n) = (0usize, 0usize, 0usize);
        for (x, y) in p.ring.iter().flat_map(|c| [(c[0], c[1])]) {
            if !p.ring.is_empty() && (x < origin[0] || y < origin[1]) {
                return Err(format!("{}: an outline outside the survey's lattice", p.name));
            }
        }
        let b = p.ring.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, c| [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[0]), b[3].max(c[1])]);
        for y in (b[1] as i64..b[3] as i64).filter(|y| (y - origin[1] as i64) % 4 == 0) {
            for x in (b[0] as i64..b[2] as i64).filter(|x| (x - origin[0] as i64) % 4 == 0) {
                if !point_in_poly(x as f64, y as f64, &p.ring) {
                    continue;
                }
                if let (v, Some(k)) = sample(stack, x - origin[0] as i64, y - origin[1] as i64) {
                    let z = stack[k].zmin + (v as f64 - 1.0) * stack[k].step;
                    n += 1;
                    at += ((z - p.level).abs() <= 0.35) as usize;
                    under += (z < p.level - 0.35) as usize;
                }
            }
        }
        if p.level != q.level || at * 12 < n || (under * 9 > n && at * 3 < n) {
            return Err(format!("{}: level {} with {at} of {n} nodes at it and {under} under it", p.name, p.level));
        }
    }
    Ok(format!("pools: {} bodies of still water at the lidar's own flat return ({})", pools.len(), pools.iter().map(|p| format!("{} {:.2}", if p.name.is_empty() { "unnamed" } else { &p.name }, p.level)).collect::<Vec<_>>().join(", ")))
}
