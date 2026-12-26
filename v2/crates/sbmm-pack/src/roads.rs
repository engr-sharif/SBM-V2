//! Which way each road runs and where its middle is (`sbmm_core::roads`), from
//! the edges EA drew.
//!
//! An edge is a line; a road is what is between two of them. At a place near an
//! edge the other edge is looked for square to it: across the place itself
//! first. Where there is one from eight to forty-six feet away, running the same
//! way, the place is on a road; where it is on the far side, the place is
//! beside one, and is kept to ten feet out. Where both sides have one the edge
//! is between two roads, or a road and a strip between roads, and which is which
//! is not said by the lines: nothing is kept there. Nor is it where the
//! neighbours do not agree on the way: a junction has none.

use crate::layers::{path, read};
use crate::R;
use sbmm_core::roads::{Place, Roads, CELL_FT, GRAVEL, KERBED, PAVED};
use std::collections::HashMap;
use std::path::Path;

/// The pack key of the map.
pub const KEY: &str = "r/roads";
/// How wide a road can be, and how far beside it is kept.
const WIDE_FT: [f64; 2] = [8.0, 46.0];
const BESIDE_FT: f64 = 10.0;

type Seg = [[f64; 2]; 2];

/// The edges on one or more of EA's layers, side by side.
struct Edges {
    segs: Vec<Seg>,
    bins: HashMap<(i64, i64), Vec<u32>>,
}

const BIN: f64 = 48.0;

impl Edges {
    fn of(d: &crate::layers::J, layers: &[&str]) -> Edges {
        let mut e = Edges { segs: Vec::new(), bins: HashMap::new() };
        for f in d.get("features").arr() {
            if f.get("geometry").get("type").s() != Some("LineString") || !layers.contains(&f.get("properties").get("cad_layer").s().unwrap_or("")) {
                continue;
            }
            for s in path(f.get("geometry").get("coordinates")).windows(2) {
                let l = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                if l < 0.05 {
                    continue;
                }
                let k = e.segs.len() as u32;
                e.segs.push([[s[0][0], s[0][1]], [s[1][0], s[1][1]]]);
                let mut last = (i64::MAX, i64::MAX);
                for i in 0..=(l / 6.0).ceil() as usize {
                    let u = i as f64 * 6.0 / l;
                    let p = [s[0][0] + (s[1][0] - s[0][0]) * u.min(1.0), s[0][1] + (s[1][1] - s[0][1]) * u.min(1.0)];
                    let b = ((p[0] / BIN).floor() as i64, (p[1] / BIN).floor() as i64);
                    if b != last {
                        let v = e.bins.entry(b).or_default();
                        if v.last() != Some(&k) {
                            v.push(k);
                        }
                        last = b;
                    }
                }
            }
        }
        e
    }

    fn near(&self, p: [f64; 2]) -> impl Iterator<Item = &Seg> {
        let (i, j) = ((p[0] / BIN).floor() as i64, (p[1] / BIN).floor() as i64);
        (-1..=1).flat_map(move |a| (-1..=1).map(move |b| (i + a, j + b))).filter_map(|k| self.bins.get(&k)).flatten().map(|k| &self.segs[*k as usize])
    }

    /// The nearest edge to a place: how far, where on it, and the unit way it runs.
    fn nearest(&self, p: [f64; 2]) -> Option<(f64, [f64; 2], [f64; 2])> {
        self.near(p)
            .map(|[a, b]| {
                let e = [b[0] - a[0], b[1] - a[1]];
                let ll = e[0] * e[0] + e[1] * e[1];
                let u = (((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / ll).clamp(0.0, 1.0);
                let q = [a[0] + e[0] * u, a[1] + e[1] * u];
                ((p[0] - q[0]).hypot(p[1] - q[1]), q, [e[0] / ll.sqrt(), e[1] / ll.sqrt()])
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The edge across: from `q`, going `n`, the first that runs within a sixth of a turn of `t`.
    fn across(&self, q: [f64; 2], n: [f64; 2], t: [f64; 2]) -> Option<f64> {
        self.near([q[0] + n[0] * 20.0, q[1] + n[1] * 20.0])
            .filter_map(|[a, b]| {
                let e = [b[0] - a[0], b[1] - a[1]];
                let den = n[0] * e[1] - n[1] * e[0];
                if den.abs() < 1e-9 || ((e[0] * t[0] + e[1] * t[1]) / e[0].hypot(e[1])).abs() < 0.87 {
                    return None;
                }
                let d = [a[0] - q[0], a[1] - q[1]];
                let (far, u) = ((d[0] * e[1] - d[1] * e[0]) / den, (d[0] * n[1] - d[1] * n[0]) / den);
                ((-0.01..=1.01).contains(&u) && far >= WIDE_FT[0] && far <= WIDE_FT[1]).then_some(far)
            })
            .min_by(f64::total_cmp)
    }
}

/// The road a place is on or beside, if the edges say.
fn place(e: &Edges, kerbs: Option<&Edges>, p: [f64; 2]) -> Option<Place> {
    let (d, q, t) = e.nearest(p)?;
    if d > WIDE_FT[1] * 0.5 {
        return None;
    }
    // square to the edge, to the side the place is on
    let mut n = [-t[1], t[0]];
    if (p[0] - q[0]) * n[0] + (p[1] - q[1]) * n[1] < 0.0 {
        n = [-n[0], -n[1]];
    }
    let (here, there) = (e.across(q, n, t), e.across(q, [-n[0], -n[1]], t));
    let (half, from) = match (here, there) {
        (Some(w), None) if d <= w * 0.5 + 0.5 => (w * 0.5, w * 0.5 - d),
        (None, Some(w)) if d <= BESIDE_FT => (w * 0.5, w * 0.5 + d),
        _ => return None,
    };
    // which way is which: under a half turn from east; `n` points at the middle from an edge the place is inside of
    let way = t[1].atan2(t[0]).rem_euclid(std::f64::consts::PI);
    let right = [way.sin(), -way.cos()];
    let out = if here.is_some() { [-n[0], -n[1]] } else { n };
    let side = (out[0] * right[0] + out[1] * right[1]).signum();
    let of = match kerbs {
        None => GRAVEL,
        Some(k) if k.nearest(q).is_some_and(|k| k.0 < 4.0) => KERBED,
        Some(_) => PAVED,
    };
    Some(Place { across: from * side, half, way, of })
}

fn edges(repo: &Path) -> R<Option<[Edges; 3]>> {
    let Some(d) = read(repo, "data/design_gis.json")? else { return Ok(None) };
    Ok(Some([Edges::of(&d, &["V-ROAD-ASPH"]), Edges::of(&d, &["V-ROAD-GRVL"]), Edges::of(&d, &["V-ROAD-CURB-FACE", "V-ROAD-CURB"])]))
}

/// The map; nothing where there are no edges.
pub fn build(repo: &Path) -> R<Option<Vec<u8>>> {
    let Some([paved, gravel, kerbs]) = edges(repo)? else { return Ok(None) };
    let all: Vec<&Seg> = paved.segs.iter().chain(&gravel.segs).collect();
    if all.is_empty() {
        return Ok(None);
    }
    let b = all.iter().flat_map(|s| s.iter()).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let at = [((b[0] - 32.0) / CELL_FT).floor() * CELL_FT, ((b[1] - 32.0) / CELL_FT).floor() * CELL_FT];
    let (w, h) = (((b[2] + 32.0 - at[0]) / CELL_FT).ceil() as usize + 1, ((b[3] + 32.0 - at[1]) / CELL_FT).ceil() as usize + 1);
    let first: Vec<Option<Place>> = (0..w * h)
        .map(|k| {
            let p = [at[0] + (k % w) as f64 * CELL_FT, at[1] + (k / w) as f64 * CELL_FT];
            // (on two at once, asphalt over gravel, the nearer to its own middle)
            let on = |q: &Option<Place>| q.is_some_and(|q| q.across.abs() <= q.half);
            let (a, g) = (place(&paved, Some(&kerbs), p), place(&gravel, None, p));
            if on(&a) || (a.is_some() && !on(&g)) { a } else { g }
        })
        .collect();
    // where the neighbours run another way there is no way, nor where an asphalt road is suddenly another width: a junction
    let agrees = |k: usize, p: &Place| {
        let (i, j) = (k % w, k / w);
        let mut n = [0, 0];
        for (a, b) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
            let (x, y) = (i as i64 + a, j as i64 + b);
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                continue;
            }
            if let Some(q) = &first[y as usize * w + x as usize] {
// the same road is as wide there, runs the same way, and has its middle where this one's line puts it
                let near = if p.of == GRAVEL { 5.0 } else { 1.5 };
                let turn = (q.way - p.way).cos();
                let there = p.across + (a as f64 * p.way.sin() - b as f64 * p.way.cos()) * CELL_FT;
                n[(turn.abs() > 0.9 && (q.half - p.half).abs() < near && (q.across * turn.signum() - there).abs() < near) as usize] += 1;
            }
        }
        n[1] >= 2 && n[0] <= (p.of == GRAVEL) as i32
    };
    let nodes = first.iter().enumerate().map(|(k, p)| p.filter(|p| agrees(k, p)).map_or([0; 4], |p| p.pack())).collect();
    Ok(Some(Roads { at, w, h, nodes }.to_bytes()))
}

/// The map read back against the edges: along every edge there is a road beside, read half a road's width in from it as
/// the view reads it, the map's own edge is where EA's is.
pub fn verify(repo: &Path, chunk: &[u8]) -> R<String> {
    let r = Roads::from_bytes(chunk).map_err(|e| format!("{KEY}: {e}"))?;
    let e = edges(repo)?.ok_or("data/design_gis.json is gone")?;
    if build(repo)?.as_deref() != Some(chunk) {
        return Err(format!("{KEY}: not what the edges make"));
    }
    let mut said = Vec::new();
    for (name, e, of) in [("paved", &e[0], [PAVED, KERBED]), ("gravel", &e[1], [GRAVEL, GRAVEL])] {
        let (mut ft, mut read, mut off) = (0.0, 0.0, Vec::new());
        for [a, b] in &e.segs {
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            let n = (l / 10.0).ceil() as usize;
            for i in 0..n {
                let u = (i as f64 + 0.5) / n as f64;
                ft += l / n as f64;
                let p = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                if let Some(q) = r.read(p[0], p[1]).filter(|q| of.contains(&q.of)) {
                    read += l / n as f64;
                    off.push((q.across.abs() - q.half).abs());
                }
            }
        }
        off.sort_by(f64::total_cmp);
        let at = |s: f64| off.get(((off.len() as f64 * s) as usize).min(off.len().saturating_sub(1))).copied().unwrap_or(0.0);
        if off.is_empty() || at(0.5) > 0.4 || at(0.9) > 2.0 {
            return Err(format!("{KEY}: the {name} roads' edges are {:.2} ft from EA's at the median and {:.2} at nine in ten", at(0.5), at(0.9)));
        }
        said.push(format!("{name}: {read:.0} of {ft:.0} ft of edge has its road, the edge read back to {:.2} ft at the median, {:.2} at nine in ten", at(0.5), at(0.9)));
    }
    Ok(format!("{} nodes, {} of them on a road or beside one; {}", r.nodes.len(), r.nodes.iter().filter(|n| n[3] > 0).count(), said.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(lines: &[&[[f64; 2]]]) -> Edges {
        let mut s = String::from("{\"features\":[");
        for (k, l) in lines.iter().enumerate() {
            s += &format!("{}{{\"properties\":{{\"cad_layer\":\"E\"}},\"geometry\":{{\"type\":\"LineString\",\"coordinates\":{l:?}}}}}", if k > 0 { "," } else { "" });
        }
        Edges::of(&serde_json::from_str(&(s + "]}")).unwrap(), &["E"])
    }

    #[test]
    fn between_two_edges_is_a_road_and_beside_one_is_not() {
        // a road 24 ft wide running east, its middle at y = 100, its edges drawn opposite ways
        let e = edges(&[&[[0.0, 88.0], [300.0, 88.0]], &[[300.0, 112.0], [0.0, 112.0]]]);
        let p = |x, y| place(&e, None, [x, y]);
        for (y, across) in [(100.0, 0.0f64), (91.0, 9.0), (109.0, -9.0), (84.0, 16.0), (118.0, -18.0)] {
            let q = p(150.0, y).unwrap();
            assert!((q.half - 12.0).abs() < 1e-9 && q.across.abs() - across.abs() < 1e-9 && (across == 0.0 || q.across.signum() == across.signum()) && q.way.sin().abs() < 1e-9, "{y}: {q:?}");
        }
        assert!(p(150.0, 77.0).is_none() && p(150.0, 124.0).is_none());
        // a lone edge is no road; an edge with one on either side does not say which
        assert!(place(&edges(&[&[[0.0, 88.0], [300.0, 88.0]]]), None, [150.0, 95.0]).is_none());
        let two = edges(&[&[[0.0, 88.0], [300.0, 88.0]], &[[0.0, 112.0], [300.0, 112.0]], &[[0.0, 64.0], [300.0, 64.0]]]);
        assert!(place(&two, None, [150.0, 90.0]).is_none() && place(&two, None, [150.0, 110.0]).is_some());
    }
}
