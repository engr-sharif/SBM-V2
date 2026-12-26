//! Batches: a layer's instances in an order the view can cut.
//!
//! A layer is drawn as one buffer of instances — segments, triangles, symbols.
//! Drawn whole, a layer of half a million segments costs half a million
//! segments in every frame, however little of it is in view. So the instances
//! are ARRANGED once: sorted into the cells of a grid over the layer, each
//! cell a run of the buffer with a box around what is in it. A frame then
//! draws the runs whose boxes the view can see, and neighbouring runs as one.
//! Nothing is copied or rebuilt as the view moves.

use bytemuck::{Pod, Zeroable};

/// A run of a buffer and the box around the instances in it: feet from the
/// pack's origin, elevations unscaled.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Cell {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub first: u32,
    pub count: u32,
}

/// The most cells along a side of the grid.
const MOST: usize = 64;

/// Sort `items` into cells of about `per_cell` and say where each cell is.
/// `bounds` gives an instance's box, `[x0, y0, z0]` and `[x1, y1, z1]`; an
/// instance belongs to the cell its box's middle falls in, and a cell's box
/// holds the whole of every instance in it.
pub fn arrange<T: Copy>(items: &mut [T], bounds: impl Fn(&T) -> ([f32; 3], [f32; 3]), per_cell: usize) -> Vec<Cell> {
    if items.is_empty() {
        return Vec::new();
    }
    let mid = |b: &([f32; 3], [f32; 3])| [(b.0[0] + b.1[0]) * 0.5, (b.0[1] + b.1[1]) * 0.5];
    let boxes: Vec<([f32; 3], [f32; 3])> = items.iter().map(&bounds).collect();
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for b in &boxes {
        let m = mid(b);
        lo = [lo[0].min(m[0]), lo[1].min(m[1])];
        hi = [hi[0].max(m[0]), hi[1].max(m[1])];
    }
    // a grid as square on the ground as the layer allows, of about the asked number to a cell
    let cells = (items.len() as f32 / per_cell.max(1) as f32).max(1.0);
    let (w, h) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
    let nx = ((cells * w / h).sqrt().ceil() as usize).clamp(1, MOST);
    let ny = ((cells * h / w).sqrt().ceil() as usize).clamp(1, MOST);
    let key = |b: &([f32; 3], [f32; 3])| {
        let m = mid(b);
        let i = (((m[0] - lo[0]) / w * nx as f32) as usize).min(nx - 1);
        let j = (((m[1] - lo[1]) / h * ny as f32) as usize).min(ny - 1);
        (j * nx + i) as u32
    };
    // a counting sort: how many in each cell, where each cell starts, then every
    // item to its place — in the order they came, within a cell
    let keys: Vec<u32> = boxes.iter().map(key).collect();
    let mut next = vec![0u32; nx * ny + 1];
    for &k in &keys {
        next[k as usize + 1] += 1;
    }
    for c in 0..nx * ny {
        next[c + 1] += next[c];
    }
    let mut out: Vec<Cell> = Vec::new();
    let mut cell_of = vec![u32::MAX; nx * ny];
    for c in 0..nx * ny {
        if next[c + 1] > next[c] {
            cell_of[c] = out.len() as u32;
            out.push(Cell { lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3], first: next[c], count: next[c + 1] - next[c] });
        }
    }
    let was = items.to_vec();
    for (from, &k) in keys.iter().enumerate() {
        items[next[k as usize] as usize] = was[from];
        next[k as usize] += 1;
        let (c, b) = (&mut out[cell_of[k as usize] as usize], &boxes[from]);
        for a in 0..3 {
            c.lo[a] = c.lo[a].min(b.0[a]);
            c.hi[a] = c.hi[a].max(b.1[a]);
        }
    }
    out
}

/// The runs to draw: the cells `seen` says are in view (it is given the cell
/// and its number), neighbours in the buffer joined into one run. `(first,
/// count)` each.
pub fn runs(cells: &[Cell], mut seen: impl FnMut(usize, &Cell) -> bool, out: &mut Vec<(u32, u32)>) {
    out.clear();
    for (i, c) in cells.iter().enumerate() {
        if !seen(i, c) {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.0 + r.1 == c.first => r.1 += c.count,
            _ => out.push((c.first, c.count)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thousand points on a 40 x 25 lattice, 10 ft apart, shuffled.
    fn points() -> Vec<[f32; 3]> {
        let mut p: Vec<[f32; 3]> = (0..1000).map(|k| [(k % 40) as f32 * 10.0, (k / 40) as f32 * 10.0, 100.0 + (k % 7) as f32]).collect();
        let mut s = 12345u32;
        for i in (1..p.len()).rev() {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            p.swap(i, (s >> 8) as usize % (i + 1));
        }
        p
    }
    fn at(p: &[f32; 3]) -> ([f32; 3], [f32; 3]) {
        (*p, *p)
    }

    #[test]
    fn every_instance_is_in_one_cell_and_inside_its_box() {
        let mut p = points();
        let before = {
            let mut b = p.clone();
            b.sort_by(|a, b| a.partial_cmp(b).unwrap());
            b
        };
        let cells = arrange(&mut p, at, 50);
        assert!(cells.len() >= 12 && cells.len() <= 40, "{} cells", cells.len());
        // the cells tile the buffer, in order, with nothing left out
        let mut next = 0;
        for c in &cells {
            assert_eq!(c.first, next);
            next += c.count;
            for q in &p[c.first as usize..(c.first + c.count) as usize] {
                assert!((0..3).all(|a| q[a] >= c.lo[a] && q[a] <= c.hi[a]), "{q:?} outside {c:?}");
            }
        }
        assert_eq!(next, 1000);
        // and it is the same thousand points
        let mut after = p.clone();
        after.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(after, before);
        // cells are compact: none spans the layer
        assert!(cells.iter().all(|c| c.hi[0] - c.lo[0] < 200.0 && c.hi[1] - c.lo[1] < 200.0));
    }

    #[test]
    fn a_view_of_a_corner_draws_the_corner_in_few_runs() {
        let mut p = points();
        let cells = arrange(&mut p, at, 50);
        let mut out = Vec::new();
        // everything: one run
        runs(&cells, |_, _| true, &mut out);
        assert_eq!(out, vec![(0, 1000)]);
        // the south-west 100 x 100 ft: every point there is drawn, and little else
        runs(&cells, |_, c| c.lo[0] <= 100.0 && c.lo[1] <= 100.0, &mut out);
        let drawn: usize = out.iter().map(|r| r.1 as usize).sum();
        let wanted = p.iter().filter(|q| q[0] <= 100.0 && q[1] <= 100.0).count();
        let got = out.iter().flat_map(|r| &p[r.0 as usize..(r.0 + r.1) as usize]).filter(|q| q[0] <= 100.0 && q[1] <= 100.0).count();
        assert_eq!(got, wanted, "nothing in view is left out");
        assert!(drawn < 400 && out.len() <= 4, "{drawn} drawn in {} runs for {wanted} in view", out.len());
        // nothing in view: nothing drawn
        runs(&cells, |_, _| false, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn a_long_instance_is_wholly_inside_its_cell_s_box_and_an_empty_layer_has_no_cells() {
        // segments as (a, b): one runs right across the layer
        let mut segs: Vec<([f32; 3], [f32; 3])> = (0..300).map(|k| ([k as f32, 0.0, 0.0], [k as f32 + 1.0, 1.0, 0.0])).collect();
        segs.push(([0.0, 0.0, 5.0], [300.0, 1.0, 9.0]));
        let cells = arrange(&mut segs, |s| ([s.0[0].min(s.1[0]), s.0[1].min(s.1[1]), s.0[2].min(s.1[2])], [s.0[0].max(s.1[0]), s.0[1].max(s.1[1]), s.0[2].max(s.1[2])]), 30);
        let long = cells.iter().find(|c| c.hi[2] == 9.0).unwrap();
        assert!(long.lo[0] == 0.0 && long.hi[0] == 300.0);
        assert!(arrange(&mut Vec::<[f32; 3]>::new(), at, 10).is_empty());
    }

    /// `SBMM_CHUNK=<a layer's geometry chunk> cargo test --release -p sbmm-core -- --ignored --nocapture timings`
    #[test]
    #[ignore]
    fn timings_of_a_real_layer() {
        use crate::drape::{line_insts, Laid};
        use crate::vector::{Index, VectorLayer};
        use std::time::Instant;
        let Ok(path) = std::env::var("SBMM_CHUNK") else { return };
        let bytes = std::fs::read(path).unwrap();
        let o = [6_368_100.0, 2_122_800.0];
        let t = Instant::now();
        let v = VectorLayer::from_bytes(&bytes, o).unwrap();
        println!("decode            {:>7.1} ms  ({} features, {} segments)", t.elapsed().as_secs_f64() * 1e3, v.features.len(), v.segment_count());
        let t = Instant::now();
        let _ix = Index::new(&v);
        println!("pick index        {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let _ix2 = Index::new(&v);
        println!("pick index again  {:>7.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        let n = v.segments().len();
        println!("segments() alone  {:>7.1} ms ({n})", t.elapsed().as_secs_f64() * 1e3);
        for tol in [0.0, 1.0, 4.0, 16.0] {
            let t = Instant::now();
            let segs = if tol > 0.0 { v.segments_at(tol) } else { v.segments() };
            let a = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let mut inst = line_insts(&v, &segs, o);
            let b = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let cells = arrange(&mut inst, |i| { let f = i.footprint(); ([f[0], f[1], f32::INFINITY], [f[2], f[3], f32::NEG_INFINITY]) }, 192);
            println!("level {tol:>4} ft: segments {a:>6.1} ms, instances {b:>6.1} ms, arrange {:>6.1} ms  ({} instances, {} cells)", t.elapsed().as_secs_f64() * 1e3, inst.len(), cells.len());
        }
    }
}
