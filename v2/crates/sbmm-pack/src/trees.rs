//! The trees: the current app's site-wide table (`data/trees_site.json`, made
//! by `tools/build_trees.py` from the two lidar surveys), with the ground each
//! tree stands on read from the survey's own grids, as the one chunk
//! `t/trees` (`sbmm_core::trees`).
//!
//! Nothing about a tree is worked out here but that ground: where it is, how
//! tall, how wide its crown, its form and the photograph's colour are the
//! table's. A tree the survey has no ground under is left out and counted; and
//! so is what is no tree: the table was made from what stands up out of the
//! ground, and has the power poles and the wires between them as slender
//! conifers (`standing::power` says which, and how that is told).

use crate::{Grid, R};
use base64::Engine;
use sbmm_core::trees::{Tree, Trees};
use std::path::Path;

/// The pack key of the table.
pub const KEY: &str = "t/trees";

/// The ground at a point, feet: bilinear in the finest grid whose cell there
/// has ground at all four corners — how the current app reads it (`SBMM.elev`).
pub fn ground(stack: &[Grid], origin: [f64; 2], x: f64, y: f64) -> Option<f64> {
    for g in stack {
        let (x0, y0, c) = (origin[0] + g.ox as f64, origin[1] + g.oy as f64, g.cell as f64);
        let (fx, fy) = ((x - x0) / c, (y - y0) / c);
        let (i, j) = (fx.floor() as i64, fy.floor() as i64);
        if i < 0 || j < 0 || i >= g.w - 1 || j >= g.h - 1 {
            continue;
        }
        let v = |i: i64, j: i64| g.v[((g.h - 1 - j) * g.w + i) as usize];
        let (a, b, d, e) = (v(i, j), v(i + 1, j), v(i, j + 1), v(i + 1, j + 1));
        if a == 0 || b == 0 || d == 0 || e == 0 {
            continue;
        }
        let z = |v: u16| g.zmin + (v as f64 - 1.0) * g.step;
        let (u, w) = (fx - i as f64, fy - j as f64);
        let (south, north) = (z(a) + (z(b) - z(a)) * u, z(d) + (z(e) - z(d)) * u);
        return Some(south + (north - south) * w);
    }
    None
}

/// The source table, decoded: every tree but its ground (`z` is 0).
pub fn source(repo: &Path) -> R<Option<Vec<Tree>>> {
    let p = repo.join("data/trees_site.json");
    if !p.exists() {
        return Ok(None);
    }
    let d: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))?;
    let col = |k: &str| -> R<Vec<u8>> {
        let s = d["cols"][k].as_str().ok_or(format!("trees_site.json has no column {k}"))?;
        base64::engine::general_purpose::STANDARD.decode(s).map_err(|e| format!("trees_site.json column {k}: {e}"))
    };
    let num = |k: &str| d[k].as_f64().ok_or(format!("trees_site.json has no {k}"));
    let n = num("n")? as usize;
    let (x0, y0, qxy, qh, qr) = (num("x0")?, num("y0")?, num("q_xy")?, num("q_h")?, num("q_r")?);
    let (x, y, h, r, form, tint, src) = (col("x")?, col("y")?, col("h")?, col("r")?, col("form")?, col("tint")?, col("src")?);
    if x.len() != n * 2 || y.len() != n * 2 || h.len() != n * 2 || r.len() != n || form.len() != n || src.len() != n || tint.len() != n * 3 {
        return Err("trees_site.json: a column is not as long as the table".into());
    }
    let u = |b: &[u8], i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]) as f64;
    Ok(Some(
        (0..n)
            .map(|i| Tree { x: x0 + u(&x, i) * qxy, y: y0 + u(&y, i) * qxy, z: 0.0, h: (u(&h, i) * qh) as f32, r: (r[i] as f64 * qr) as f32, form: form[i], tint: [tint[i * 3], tint[i * 3 + 1], tint[i * 3 + 2]], src: src[i], id: i as u32 + 1 })
            .collect(),
    ))
}

/// What the table has that is not a tree: `[poles, wires]`, by their numbers.
pub fn none(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<[Vec<u32>; 2]> {
    Ok(crate::standing::power(repo, stack, origin)?.map(|p| { let [poles, on, row] = p.gone; [poles, [on, row].concat()] }).unwrap_or_default())
}

/// The table as the pack carries it: each tree on its ground. Answers the
/// bytes, how many trees, how many were left out for want of ground, and how
/// many because they are power poles, and wires.
pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<(Vec<u8>, usize, usize, [usize; 2])>> {
    let Some(src) = source(repo)? else { return Ok(None) };
    let gone = none(repo, stack, origin)?;
    let all = src.len();
    let mut list: Vec<Tree> = src.into_iter().filter_map(|t| Some(Tree { z: ground(stack, origin, t.x, t.y)? as f32, ..t })).collect();
    let bare = all - list.len();
    list.retain(|t| !gone.iter().any(|g| g.contains(&t.id)));
    let n = list.len();
    let bytes = Trees { list }.to_bytes(origin).map_err(|e| format!("trees: {e}"))?;
    Ok(Some((bytes, n, bare, [gone[0].len(), gone[1].len()])))
}

/// The chunk read back against the table and the grids: every tree where the
/// table has it, as tall and as wide, of its form and colour, standing on the
/// ground the grids give there. Answers what to print, or what is wrong.
pub fn verify(repo: &Path, stack: &[Grid], origin: [f64; 2], chunk: &[u8]) -> R<String> {
    let got = Trees::from_bytes(chunk).map_err(|e| format!("{KEY}: {e}"))?.list;
    let src = source(repo)?.ok_or("data/trees_site.json is gone")?;
    let gone = none(repo, stack, origin)?;
    let mut want: Vec<(Tree, f64)> = src.into_iter().filter_map(|t| Some((t, ground(stack, origin, t.x, t.y)?))).collect();
    let stood = want.len();
    want.retain(|(t, _)| !gone.iter().any(|g| g.contains(&t.id)));
    if got.len() != want.len() || want.len() + gone[0].len() + gone[1].len() != stood {
        return Err(format!("{KEY}: {} trees in the pack; {stood} in the table with ground under them, of which {} are power poles and {} wires", got.len(), gone[0].len(), gone[1].len()));
    }
    let mut worst = 0.0f64;
    for (k, (g, (w, z))) in got.iter().zip(&want).enumerate() {
        if (g.x - w.x).abs() > 1e-6 || (g.y - w.y).abs() > 1e-6 || (g.h - w.h).abs() > 0.051 || (g.r - w.r).abs() > 1e-6 || g.form != w.form || g.tint != w.tint || g.src != w.src || g.id != w.id {
            return Err(format!("{KEY}: tree {k} is not the table's: {g:?} against {w:?}"));
        }
        worst = worst.max((g.z as f64 - z).abs());
    }
    if worst > 0.03 {
        return Err(format!("{KEY}: a tree stands {worst:.3} ft off the ground the grids give"));
    }
    let by = |f: u8| got.iter().filter(|t| t.form == f).count();
    let from = |s: u8| got.iter().filter(|t| t.src == s).count();
    Ok(format!("{} trees ({} broadleaf, {} conifer, {} brush; {} from the site's lidar, {} from the USGS's), each the table's, on the grids' ground to {:.3} ft; {} of the table's are power poles and {} the wires between them, and are not here", got.len(), by(0), by(1), by(2), from(0), from(1), worst, gone[0].len(), gone[1].len()))
}

// ------------------------------------------------------------- buildings

/// The pack key of the buildings' mesh.
pub const BUILDINGS: &str = "s/buildings";

/// The buildings as the pack carries them (`sbmm_core::solids`): each of EA's
/// footprints the tree table has a height for (`buildings` in
/// `data/trees_site.json`: the canopy model inside the footprint, and the
/// photograph's colour there), stood on the ground the grids give at its
/// corners. Answers the mesh, how many stand, how many were left out (no
/// surveyed ground at any corner, not a footprint, or not a building: see
/// `walled`), and the lowest and highest eave drawn.
/// Whether a footprint on this CAD layer of EA's is something with walls. EA's
/// structures layer holds more than buildings: a building's or a shed's outline
/// (`V-BLDG-OTLN`, `V-BLDG-SHED-OTLN`) stands; a sidewalk (`V-SITE-SDWK` — one
/// of them is four acres), a concrete slab (`V-SITE-CONC`), a deck
/// (`V-BLDG-DECK`) and a roof's overhang (`V-BLDG-OVHG`, drawn round a building
/// that has its own outline, or over an open canopy) do not: stood up as a
/// block each would be a building that is not there.
pub fn walled(cad_layer: &str) -> bool {
    cad_layer.starts_with("V-BLDG") && cad_layer.ends_with("OTLN")
}

pub fn buildings(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Option<(Vec<u8>, usize, usize, [f32; 2])>> {
    let (pt, pg) = (repo.join("data/trees_site.json"), repo.join("data/design_gis.json"));
    if !pt.exists() || !pg.exists() {
        return Ok(None);
    }
    let read = |p: &Path| -> R<serde_json::Value> { serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display())) };
    let (t, g) = (read(&pt)?, read(&pg)?);
    let Some(list) = t["buildings"].as_array() else { return Ok(None) };
    let feats = g["features"].as_array().ok_or("design_gis.json has no features")?;
    let mut mesh = sbmm_core::solids::Solids::default();
    let (mut stood, mut left, mut eaves) = (0usize, 0usize, [f32::MAX, f32::MIN]);
    for b in list {
        let f = b["feature"].as_u64().and_then(|i| feats.get(i as usize));
        let ring: Vec<[f64; 2]> = f
            .filter(|f| f["properties"]["layer"] == "bldg" && f["geometry"]["type"] == "Polygon" && walled(f["properties"]["cad_layer"].as_str().unwrap_or("")))
            .and_then(|f| f["geometry"]["coordinates"][0].as_array())
            .map(|r| r.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect())
            .unwrap_or_default();
        let under: Vec<f64> = ring.iter().filter_map(|p| ground(stack, origin, p[0], p[1])).collect();
        let rgb = [0, 1, 2].map(|k| b["rgb"][k].as_u64().unwrap_or(200).min(255) as u8);
        let height = b["h_ft"].as_f64().unwrap_or(0.0) as f32;
        let stands = (!under.is_empty()).then(|| {
            let (lo, hi) = under.iter().fold((f64::MAX, f64::MIN), |a, z| (a.0.min(*z), a.1.max(*z)));
            mesh.building(&ring, [lo as f32, hi as f32], height, rgb).map(|e| (e, hi as f32))
        });
        match stands.flatten() {
            Some((e, hi)) => {
                stood += 1;
                eaves = [eaves[0].min(e), eaves[1].max(e)];
                // what these triangles are, for a pointer on them
                let shed = f.is_some_and(|f| f["properties"]["cad_layer"].as_str().unwrap_or("").contains("SHED"));
                let open = if ring.len() > 1 && ring.first() == ring.last() { &ring[..ring.len() - 1] } else { &ring[..] };
                let n = open.len().max(1) as f64;
                let mid = [open.iter().map(|p| p[0]).sum::<f64>() / n, open.iter().map(|p| p[1]).sum::<f64>() / n];
                mesh.thing(if shed { "Shed" } else { "Building" }, height, e, sbmm_core::solids::Solids::footprint_ft2(open) as f32, hi, mid);
            }
            None => left += 1,
        }
    }
    Ok(Some((mesh.to_bytes(origin), stood, left, eaves)))
}

/// The mesh read back: it is the mesh a second build makes, byte for byte, and
/// decodes whole. Answers what to print, or what is wrong.
pub fn verify_buildings(repo: &Path, stack: &[Grid], origin: [f64; 2], chunk: &[u8]) -> R<String> {
    let (again, stood, left, eaves) = buildings(repo, stack, origin)?.ok_or("the buildings' sources are gone")?;
    if again != chunk {
        return Err(format!("{BUILDINGS}: not the mesh the sources make"));
    }
    let m = sbmm_core::solids::Solids::from_bytes(chunk).map_err(|e| format!("{BUILDINGS}: {e}"))?;
    // every triangle is some building's, and each building says its own footprint
    if m.things.len() != stood || m.things.last().map(|t| t.end as usize) != Some(m.tris.len()) || m.things.iter().any(|t| !(t.area_ft2 > 2.0) || !(t.eave_ft >= 6.5 && t.eave_ft <= 22.0)) {
        return Err(format!("{BUILDINGS}: its triangles are not {stood} buildings', each with a footprint and an eave"));
    }
    let sheds = m.things.iter().filter(|t| t.label == "Shed").count();
    Ok(format!("{stood} buildings ({sheds} of them sheds; {left} left out), {} triangles each one building's, eaves {:.1} to {:.1} ft above their ground", m.tris.len(), eaves[0], eaves[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_is_read_from_the_finest_grid_that_has_it() {
        // a 1-ft grid with a hole, over a 2-ft grid that slopes: row 0 of `v` is the NORTH row
        let fine = Grid { name: "fine".into(), ox: 0, oy: 0, cell: 1, w: 3, h: 3, zmin: 100.0, step: 0.5, v: vec![1, 1, 1, 1, 0, 1, 1, 3, 5] };
        let coarse = Grid { name: "coarse".into(), ox: 0, oy: 0, cell: 2, w: 3, h: 3, zmin: 200.0, step: 1.0, v: vec![1, 1, 1, 1, 1, 1, 1, 3, 5] };
        let stack = [fine, coarse];
        // every 1-ft cell touches the hole: the 2-ft grid answers, along its south edge 200, 202, 204
        assert_eq!(ground(&stack, [0.0, 0.0], 1.0, 0.0), Some(201.0));
        assert_eq!(ground(&stack, [0.0, 0.0], 3.0, 0.0), Some(203.0));
        // an origin moves the whole stack; off the grids there is no ground
        assert_eq!(ground(&stack, [10.0, 10.0], 11.0, 10.0), Some(201.0));
        assert_eq!(ground(&stack, [0.0, 0.0], -1.0, 0.0), None);
        // with the hole filled the fine grid answers for its own cells
        let whole = Grid { v: vec![1, 1, 1, 1, 1, 1, 1, 3, 5], ..stack[0].clone() };
        assert_eq!(ground(&[whole], [0.0, 0.0], 0.5, 0.0), Some(100.5));
    }

    #[test]
    fn only_what_has_walls_is_stood_up() {
        assert!(walled("V-BLDG-OTLN") && walled("V-BLDG-SHED-OTLN"));
        for flat in ["V-SITE-SDWK", "V-SITE-CONC", "V-BLDG-DECK", "V-BLDG-OVHG", ""] {
            assert!(!walled(flat), "{flat}");
        }
    }
}
