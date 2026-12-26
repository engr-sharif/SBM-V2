//! `fillDem` — the outside-in priority flood (docs/V10_WATER_SPEC.md §2
//! "Filled DEM F", v12's conduit seeding, v14's optional parent forest).
//!
//! Bit-identical to the JavaScript by construction: every value written into
//! `F` is a copy of a z, a copy of a level already in `F`, or the f32 of a
//! caller's f64 sink key — there is no arithmetic anywhere in this kernel —
//! and the traversal order is fixed by the heap's north-major tie-break, so
//! the parent forest matches cell for cell too. NaN cells stay NaN.

use crate::heap::Heap;
use crate::{W_DI, W_DJ};

/// The filled DEM of a raw `w * h` window (south-up, NaN = NoData).
///
/// `sinks` are `(cell index, key)` pairs: a conduit inlet is a SINK at its rim
/// (`F = max(z, rim)`). With `want_parent` the priority flood's parent forest
/// is returned as well (`-1` for a seed or a NoData cell).
pub fn fill(z: &[f32], w: usize, h: usize, sinks: &[(i32, f64)], want_parent: bool)
    -> (Vec<f32>, Option<Vec<i32>>)
{
    let sidx: Vec<i32> = sinks.iter().map(|s| s.0).collect();
    let skey: Vec<f64> = sinks.iter().map(|s| s.1).collect();
    let mut f = vec![0f32; w * h];
    if want_parent {
        let mut p = vec![0i32; w * h];
        fill_dem_inner(z, w, h, &sidx, &skey, &mut f, Some(&mut p));
        (f, Some(p))
    } else {
        fill_dem_inner(z, w, h, &sidx, &skey, &mut f, None);
        (f, None)
    }
}

pub(crate) fn fill_dem_inner(
    z: &[f32], w: usize, h: usize,
    sidx: &[i32], skeys: &[f64],
    f: &mut [f32], parent: Option<&mut [i32]>,
) {
    let n = w * h;
    let mut closed = vec![0u8; n];
    let mut hp = Heap::new(1 << 15);
    let mut q: Vec<i32> = vec![0; n];
    let (mut qh, mut qt) = (0usize, 0usize);

    for v in f.iter_mut() { *v = f32::NAN; }
    let mut empty: [i32; 0] = [];
    let par: &mut [i32] = match parent {
        Some(p) => { for v in p.iter_mut() { *v = -1; } p }
        None => &mut empty,
    };
    let has_par = !par.is_empty();

    // v12: a conduit inlet is a SINK at its rim. `!(key > z)` is deliberate:
    // a NaN key falls back to the ground, as in the JavaScript.
    for k in 0..sidx.len() {
        let sk = sidx[k] as usize;
        let mut key = skeys[k];
        if closed[sk] != 0 || z[sk].is_nan() { continue; }
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        if !(key > z[sk] as f64) { key = z[sk] as f64; }
        closed[sk] = 1;
        f[sk] = key as f32;
        let si = sk % w;
        let sj = (sk - si) / w;
        hp.push(key, ((h - 1 - sj) * w + si) as i32);
    }

    // Deliberate, and reproduced: the JavaScript does NOT test `closed` in
    // this loop, so a seeded sink that is also an edge cell is closed again,
    // has its key overwritten with z and is pushed a SECOND time.
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            if z[k].is_nan() { closed[k] = 1; continue; }
            let mut edge = i == 0 || j == 0 || i == w - 1 || j == h - 1;
            if !edge {
                for t in 0..8 {
                    let ni = i as i32 + W_DI[t];
                    let nj = j as i32 + W_DJ[t];
                    if ni < 0 || nj < 0 || ni >= w as i32 || nj >= h as i32 { continue; }
                    if z[nj as usize * w + ni as usize].is_nan() { edge = true; break; }
                }
            }
            if edge {
                closed[k] = 1;
                f[k] = z[k];
                hp.push(z[k] as f64, ((h - 1 - j) * w + i) as i32);
            }
        }
    }

    let wi = w as i32;
    let hi = h as i32;
    while hp.n > 0 || qh < qt {
        let (c, ci, cj, lev);
        if qh < qt {
            c = q[qh] as usize; qh += 1;
            ci = (c % w) as i32; cj = ((c - ci as usize) / w) as i32;
            lev = f[c] as f64;
        } else {
            let nm = hp.pop() as usize;
            let rr = nm / w;
            ci = (nm - rr * w) as i32;
            cj = (h - 1 - rr) as i32;
            c = cj as usize * w + ci as usize;
            lev = hp.top_key;
        }
        for t in 0..8 {
            let ni = ci + W_DI[t];
            let nj = cj + W_DJ[t];
            if ni < 0 || nj < 0 || ni >= wi || nj >= hi { continue; }
            let vi = nj as usize * w + ni as usize;
            if closed[vi] != 0 { continue; }
            closed[vi] = 1;
            if has_par { par[vi] = c as i32; }
            let zv = z[vi];
            if (zv as f64) <= lev {
                f[vi] = lev as f32;
                q[qt] = vi as i32; qt += 1;
            } else {
                f[vi] = zv;
                hp.push(zv as f64, ((h - 1 - nj as usize) * w + ni as usize) as i32);
            }
        }
    }
}
