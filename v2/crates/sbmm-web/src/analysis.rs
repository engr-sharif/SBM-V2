//! Analyses: quantities worked out from the survey's own nodes.
//!
//! The view draws the ground at whatever level of detail the camera calls
//! for. A quantity someone digs from is not worked out on that: it is worked
//! out on ONE of the survey's grids, the finest that covers the whole
//! footprint, node for node as surveyed — the rule the current app follows.
//! Those nodes are the tiles of the level whose cell is the grid's, and they
//! are streamed like everything else: an analysis says which tiles it needs,
//! they are fetched ahead of what the view wants and held, and the quantity
//! is worked out when they are all here. Until then it answers "waiting".
//!
//! The arithmetic is `sbmm-kernels`: the current app's kernels, moved.

use super::*;
use sbmm_core::pack::SourceGrid;
use sbmm_core::work::{coord_text, Kind};
use sbmm_kernels::job::{build_volume_job, BaseMode};
use sbmm_kernels::volume::volume;
use sbmm_kernels::Grid;

/// Feet of ground kept round a footprint, for the kernels' own reach.
const AROUND: f64 = 24.0;
/// A footprint wider than this many tiles of its grid is not worked out here.
const MOST_TILES: usize = 400;
/// Milliseconds the tiles of an analysis are held after it was last asked for.
const HOLD_MS: f64 = 4000.0;

/// Two significant figures, as a volume is reported: a planning-level number.
fn two_figures(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let mag = 10f64.powf(v.abs().log10().floor() - 1.0);
    let r = (v / mag).round() * mag;
    let s = coord_text(r.abs());
    if r < 0.0 {
        format!("-{s}")
    } else {
        s
    }
}

impl Engine {
    /// The tiles of the survey's level `z` over a box, and whether each is here.
    fn tiles_over(&self, z: i32, b: [f64; 4]) -> Vec<(TileId, bool)> {
        let Some(s) = self.world.as_ref().and_then(|w| w.sources.first()) else { return Vec::new() };
        let ix = &s.ground.index;
        let span = pack::TILE as f64 * (2.0f64).powi(z);
        let t = |v: f64, o: f64| ((v - o) / span).floor().max(0.0) as u32;
        let mut out = Vec::new();
        for y in t(b[1], ix.origin[1])..=t(b[3], ix.origin[1]) {
            for x in t(b[0], ix.origin[0])..=t(b[2], ix.origin[0]) {
                let id = TileId { z, x, y };
                if ix.has(id) {
                    out.push((id, s.ground.is_resident(id)));
                }
            }
        }
        out
    }

    /// One of the survey's grids over a box, as the kernels take it: the nodes
    /// of the tiles there, standing alone. `None` if it has no node in the box.
    fn grid_over(&self, g: &SourceGrid, b: [f64; 4]) -> Option<Grid> {
        let s = self.world.as_ref()?.sources.first()?;
        let ix = &s.ground.index;
        let z = g.cell.log2().round() as i32;
        let cell = (2.0f64).powi(z);
        // the box in nodes of the level's lattice, kept inside the grid's own nodes
        let lo = |v: f64, o: f64, g0: f64| (((v - o) / cell).floor()).max((g0 - o) / cell) as i64;
        let hi = |v: f64, o: f64, g1: f64| (((v - o) / cell).ceil()).min((g1 - o) / cell) as i64;
        let (i0, j0) = (lo(b[0], ix.origin[0], g.x0), lo(b[1], ix.origin[1], g.y0));
        let (i1, j1) = (hi(b[2], ix.origin[0], g.x0 + (g.w - 1) as f64 * g.cell), hi(b[3], ix.origin[1], g.y0 + (g.h - 1) as f64 * g.cell));
        if i1 < i0 || j1 < j0 {
            return None;
        }
        let (w, h) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize);
        let mut out = vec![f32::NAN; w * h];
        let n = pack::NODES as i64;
        let tile = pack::TILE as i64;
        for (id, _) in self.tiles_over(z, b) {
            let Some(d) = s.ground.nodes(id) else { continue };
            let (ti, tj) = (id.x as i64 * tile, id.y as i64 * tile);
            for j in j0.max(tj)..=j1.min(tj + tile) {
                for i in i0.max(ti)..=i1.min(ti + tile) {
                    let v = d[((j - tj) * n + (i - ti)) as usize];
                    if v != 0 {
                        out[(j - j0) as usize * w + (i - i0) as usize] = ix.decode(v);
                    }
                }
            }
        }
        Some(Grid::whole(ix.origin[0] + i0 as f64 * cell, ix.origin[1] + j0 as f64 * cell, cell, w, h, out))
    }

    /// The ring of a polygon: the user's area, or a polygon of any layer.
    fn ring_of(&self, layer: &str, feature: u32) -> Option<Vec<[f64; 2]>> {
        if layer == layers::WORK {
            return self.work.features().get(feature as usize).filter(|f| f.kind == Kind::Area).map(|f| f.pts.clone());
        }
        self.layers.find(layer).and_then(|i| self.layers.outer_ring(i, feature))
    }
}

#[wasm_bindgen]
impl Engine {
    /// Is this feature an area (something `volume` can be asked about)?
    pub fn is_area(&self, layer: &str, feature: u32) -> bool {
        self.ring_of(layer, feature).is_some_and(|r| r.len() >= 3)
    }

    /// The volume of ground standing above (fill) and lying below (cut) the
    /// surface stretched across a polygon's own perimeter: the memo method of
    /// the current app. `layer` is a layer's id and `feature` a polygon in it
    /// (`mywork/features` for the user's own areas).
    ///
    /// Answers JSON: `{"state":"wait","have":n,"of":m}` while the survey's
    /// nodes under the polygon are on their way (ask again after a frame);
    /// `{"state":"none","why":"…"}` when there is nothing to work out; or
    /// `{"state":"done","rows":[[label, value]…],"note":"…", …numbers}`.
    pub fn volume(&mut self, layer: &str, feature: u32) -> String {
        let none = |why: &str| serde_json::json!({ "state": "none", "why": why }).to_string();
        let Some(ring) = self.ring_of(layer, feature) else { return none("not an area") };
        let Some(grids) = self.world.as_ref().map(|w| w.grids.clone()).filter(|g| !g.is_empty()) else { return none("this data has no survey grids") };
        let (mut b0, mut b1) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &ring {
            b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
            b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
        }
        let foot = [b0[0], b0[1], b1[0], b1[1]];
        // ONE grid: the finest that covers the whole footprint; and the coarser ones under it, for
        // a place on the perimeter where the finer has no ground
        let Some(first) = grids.iter().position(|g| g.covers(foot)) else { return none("outside the surveyed ground") };
        let around = [foot[0] - AROUND, foot[1] - AROUND, foot[2] + AROUND, foot[3] + AROUND];
        let mut need: Vec<(TileId, bool)> = Vec::new();
        let mut levels = Vec::new();
        for g in &grids[first..] {
            let z = g.cell.log2().round() as i32;
            if !levels.contains(&z) {
                levels.push(z);
                need.extend(self.tiles_over(z, around));
            }
        }
        if need.len() > MOST_TILES {
            return none("too large an area to work out here");
        }
        let have = need.iter().filter(|t| t.1).count();
        self.needed = need.iter().map(|t| t.0).collect();
        self.needed_until = now() + HOLD_MS;
        if have < need.len() {
            self.dirty = true;
            return serde_json::json!({ "state": "wait", "have": have, "of": need.len() }).to_string();
        }
        let stack: Vec<Grid> = grids[first..].iter().filter_map(|g| self.grid_over(g, around)).collect();
        let Some(built) = build_volume_job(&stack, &ring, BaseMode::Tin, 1.0) else { return none("too little surveyed ground on its edge") };
        let r = volume(&built.job);
        let cell = built.step * built.step;
        let (fill, cut) = (r.fill / 27.0, r.cut / 27.0);
        let rows = vec![
            ["Standing above its edge".to_string(), format!("{} cu yd", two_figures(fill))],
            ["Lying below its edge".to_string(), format!("{} cu yd", two_figures(cut))],
            ["Net".to_string(), format!("{} cu yd", two_figures(fill - cut))],
        ];
        let note = format!("against the surface across its own edge · {} lidar, {}-ft step · planning-level, 2 significant figures", grids[first].name.replace("dem_", "").replace('_', " "), built.step);
        serde_json::json!({
            "state": "done", "rows": rows, "note": note,
            "fill_yd3": fill, "cut_yd3": cut, "net_yd3": fill - cut,
            "area_ft2": r.n as f64 * cell, "step": built.step, "grid": grids[first].name, "perimeter_samples": built.n_perim,
        })
        .to_string()
    }
}
