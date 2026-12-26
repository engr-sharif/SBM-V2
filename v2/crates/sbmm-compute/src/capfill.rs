//! The fill between a cap and the ground: how deep it is at every node of the
//! cap's surface, and how much of it there is.
//!
//! The design file states the space under its cap; this works it out again,
//! on the survey's own nodes, so the two can be said side by side. The volume
//! is the isopach kernel's (cap less ground, inside the cap's limit). That
//! kernel leaves out every cell at a raster's own edge — where a surface read
//! off a drawing is least to be trusted — and a cap's edge is where it meets
//! the ground, so those cells are real here, if thin: what they hold is summed
//! beside it, node by node, and both numbers are given.

use super::*;
use base64::Engine as _;
use sbmm_core::catalog::{Stop, Values};
use sbmm_core::surface::Surface;
use sbmm_kernels::{elev_of, isopach, point_in_poly, DesignRaster, IsopachJob};

/// Feet of fill, as shares of the scale, and the colour there: pale where it is thin.
const STOPS: [(f64, &str); 5] = [(0.0, "#FFF6C8D9"), (0.25, "#FDC878D9"), (0.5, "#F0814FD9"), (0.75, "#B8406CD9"), (1.0, "#4E2374D9")];
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

pub struct Ask {
    top: Surface,
    ring: Option<Vec<[f64; 2]>>,
    /// The thickness of the cap's own layers, feet: what goes on over the fill.
    over: f64,
}

/// The fill placed in level lifts a foot at a time: what is in place once it stands at each level, no higher than
/// `over` feet under the finished top anywhere. `nodes` are `(top, ground)`; answers the first level and the cubic
/// feet a square foot of node holds at each.
pub fn lifts(nodes: &[(f64, f64)], over: f64) -> (f64, Vec<f64>) {
    let lo = nodes.iter().map(|n| n.1).fold(f64::INFINITY, f64::min).floor();
    let hi = nodes.iter().map(|n| n.0 - over).fold(f64::NEG_INFINITY, f64::max).ceil();
    let n = if hi > lo { (hi - lo) as usize } else { 0 };
    // each node fills from its ground to its top: a foot of level is a foot of it while the level is between them
    let mut at = vec![0.0f64; n + 1];
    for (top, ground) in nodes {
        let top = top - over;
        if top <= *ground {
            continue;
        }
        let (a, b) = ((ground - lo).floor() as usize, ((top - lo).ceil() as usize).min(n));
        for (k, v) in at.iter_mut().enumerate().take(b + 1).skip(a) {
            *v += ((lo + k as f64).min(top) - ground).max(0.0);
        }
        // above its top it holds all it will
        for v in at.iter_mut().skip(b + 1) {
            *v += top - ground;
        }
    }
    (lo, at)
}

impl Ask {
    /// `{"top": the surface as a pack carries one (`Surface::encode`), base64; "ring": the cap's limit, or null; "over": feet of the cap's own layers}`.
    pub fn from_json(j: &Value) -> Result<Ask, String> {
        let bytes = j["top"].as_str().and_then(|s| B64.decode(s).ok()).ok_or("the job has no surface")?;
        let ring: Option<Vec<[f64; 2]>> = j["ring"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect());
        Ok(Ask { top: Surface::decode(&bytes)?, ring: ring.filter(|r: &Vec<_>| r.len() >= 3), over: j["over"].as_f64().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0) })
    }
}

impl Host {
    pub(crate) fn capfill(&mut self, ask: &Ask) -> Step {
        let t = &ask.top;
        let far = [t.x0 + (t.w - 1) as f64 * t.cell, t.y0 + (t.h - 1) as f64 * t.cell];
        // (the isopach's tolerance reads the ground a ground cell either side of a node)
        let reach = 2.0 * self.survey.grids.iter().map(|g| g.cell).fold(0.0, f64::max);
        let stack = match self.stack([t.x0 - reach, t.y0 - reach, far[0] + reach, far[1] + reach], 2) {
            Ok(s) => s,
            Err(files) => return Step::Need(files),
        };
        let z: Vec<f32> = (0..t.h).flat_map(|j| (0..t.w).map(move |i| (i, j))).map(|(i, j)| t.z(i, j)).collect();
        // the depth at every node, off the finest ground there: the south row first
        let mut depth = vec![f32::NAN; z.len()];
        let (mut every, mut inside, mut below, mut bare, mut deepest, mut least) = (0.0f64, 0usize, 0usize, 0usize, f64::NEG_INFINITY, f64::INFINITY);
        let mut nodes = Vec::new();
        for (k, d) in depth.iter_mut().enumerate() {
            if z[k].is_nan() {
                continue;
            }
            let (x, y) = (t.x0 + (k % t.w) as f64 * t.cell, t.y0 + (k / t.w) as f64 * t.cell);
            let g = elev_of(&stack, x, y);
            if g.is_nan() {
                bare += 1;
                continue;
            }
            let v = z[k] as f64 - g;
            *d = v as f32;
            deepest = deepest.max(v);
            least = least.min(v);
            if ask.ring.as_ref().is_none_or(|r| point_in_poly(x, y, r)) {
                inside += 1;
                nodes.push((z[k] as f64, g));
                every += v;
                below += (v < 0.0) as usize;
            }
        }
        if inside == 0 {
            return Step::Fail("the cap has no surveyed ground under it".into());
        }
        let a = t.cell * t.cell;
        let d = DesignRaster { x0: t.x0, y0: t.y0, cell: t.cell, nx: t.w, ny: t.h, z: &z };
        let r = isopach(&IsopachJob { poly: ask.ring.as_deref(), ..IsopachJob::new(d, &stack, t.zstep, self.survey.zstep()) });

        // the depth as a layer of values: a node is the middle of a cell, the north row first
        let hi = (deepest / 10.0).ceil().max(1.0) * 10.0;
        let values = Values {
            chunk: String::new(),
            rect: [t.x0 - t.cell / 2.0, t.y0 - t.cell / 2.0, far[0] + t.cell / 2.0, far[1] + t.cell / 2.0],
            size: [t.w as u32, t.h as u32],
            lo: 0.0,
            hi,
            log: false,
            unit: "ft of fill".into(),
            stops: STOPS.iter().map(|(s, c)| Stop { at: s * hi, color: (*c).into() }).collect(),
            names: Vec::new(),
            least: false,
        };
        let (first, placed) = lifts(&nodes, ask.over);
        let cells: Vec<u8> = (0..t.h).rev().flat_map(|j| depth[j * t.w..(j + 1) * t.w].iter()).flat_map(|v| v.to_le_bytes()).collect();
        Step::Done(json!({
            "values": values, "cells": B64.encode(cells),
            // the isopach's: the edge cells of the raster left out; then with every node inside the limit
            "fill_yd3": r.fill_ft3 / 27.0, "cut_yd3": r.cut_ft3 / 27.0, "edge_cells": r.n_edge,
            "nodes_yd3": every * a / 27.0, "area_ac": inside as f64 * a / 43560.0,
            // in level lifts a foot apart: cubic yards in place at each level, and what there is once the cap's layers are on
            "lifts": { "from_ft": first, "yd3": placed.iter().map(|v| (v * a / 27.0).round()).collect::<Vec<_>>(), "over_ft": ask.over, "all_yd3": nodes.iter().map(|n| (n.0 - n.1).max(0.0)).sum::<f64>() * a / 27.0 },
            "ground_above": below, "no_ground": bare, "deepest_ft": deepest, "least_ft": least, "cell": t.cell,
        }))
    }
}

#[cfg(test)]
mod lift_tests {
    use super::lifts;

    #[test]
    fn lifts_add_up() {
        // a pit 10 ft deep under a flat top, and a bench 4 ft under it; then the same with 2 ft of cap still to come
        let nodes = [(110.0, 100.0), (110.0, 106.0), (110.0, 100.5)];
        let (lo, v) = lifts(&nodes, 0.0);
        assert_eq!((lo, v.len()), (100.0, 11));
        assert_eq!((v[0], v[6], v[10]), (0.0, 6.0 + 0.0 + 5.5, 10.0 + 4.0 + 9.5));
        assert!(v.windows(2).all(|w| w[1] >= w[0]));
        let (_, less) = lifts(&nodes, 2.0);
        assert_eq!(*less.last().unwrap(), 8.0 + 2.0 + 7.5);
        // where the cap comes down to the ground there is no fill under its layers, and none is taken away
        assert_eq!(*lifts(&[(101.0, 100.0), (120.0, 100.0)], 2.0).1.last().unwrap(), 18.0);
        // a top between two levels
        assert_eq!(*lifts(&[(103.5, 100.0)], 0.0).1.last().unwrap(), 3.5);
        assert!(lifts(&[], 1.0).1.len() <= 1);
    }
}
