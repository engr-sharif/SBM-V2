//! Canopy stands: every patch of canopy at or above a height inside an area,
//! traced as an area of its own (js/smartbound.js `runStands`).
//!
//! The canopy height model is the pack's `a/canopy` chunk: the lidar's canopy
//! heights on the 1-ft grid of the mine-area window, kept as the steps the
//! source raster holds (`sbmm_core::surface`), so a height read here is the
//! current app's to the bit. It is fetched the first time a job asks and kept.
//! The window handed to the kernel is the current app's own: the area's box
//! clipped to the model, and three nodes round it (`gridSpec(chm, bbox, 3)`).

use super::*;
use sbmm_core::surface::Surface;
use sbmm_kernels::smart::{canopy_stands, StandsJob};
use sbmm_kernels::js_to_fixed;

/// The pack key of the canopy height model.
pub const CANOPY: &str = "a/canopy";

/// js/smartbound.js `DEF.stands`: canopy at or above this height, feet; a
/// stand under this area dropped, square feet; the gaps closed by a disc of
/// this many cells.
pub const THRESH: f64 = 6.0;
pub const MIN_AREA: f64 = 500.0;
pub const CLOSE_R: f64 = 1.0;
/// `gridSpec(chm, bbox, 3)`: nodes kept round the area's box.
const PAD: i64 = 3;
const SQFT_PER_AC: f64 = 43560.0;

/// The window of the model the current app hands the kernel for an area's
/// box (`runStands` then `gridSpec`), or why there is none.
pub fn window(chm: &Surface, ring: &[[f64; 2]]) -> Result<Grid, String> {
    let (mut b0, mut b1) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in ring {
        b0 = [b0[0].min(p[0]), b0[1].min(p[1])];
        b1 = [b1[0].max(p[0]), b1[1].max(p[1])];
    }
    // the model only covers the mine-area window: the box is clipped to it rather than refused
    let c = chm.cell;
    let cx0 = b0[0].max(chm.x0);
    let cy0 = b0[1].max(chm.y0);
    let cx1 = b1[0].min(chm.x0 + (chm.w as f64 - 1.0) * c);
    let cy1 = b1[1].min(chm.y0 + (chm.h as f64 - 1.0) * c);
    if !(cx1 > cx0 && cy1 > cy0) {
        return Err("That area is outside the canopy height model (mine-area window only).".into());
    }
    let (w, h) = (chm.w as i64, chm.h as i64);
    let i0 = ((cx0 - chm.x0) / c).floor() as i64 - PAD;
    let j0 = ((cy0 - chm.y0) / c).floor() as i64 - PAD;
    let i1 = ((cx1 - chm.x0) / c).ceil() as i64 + PAD;
    let j1 = ((cy1 - chm.y0) / c).ceil() as i64 + PAD;
    if i1 < 0 || j1 < 0 || i0 > w - 1 || j0 > h - 1 {
        return Err("That area is outside the canopy height model.".into());
    }
    let (i0, j0) = (i0.clamp(0, w - 1) as usize, j0.clamp(0, h - 1) as usize);
    let (i1, j1) = (i1.clamp(0, w - 1) as usize, j1.clamp(0, h - 1) as usize);
    let (sw, sh) = (i1 - i0 + 1, j1 - j0 + 1);
    let mut z = Vec::with_capacity(sw * sh);
    for j in j0..=j1 {
        for i in i0..=i1 {
            z.push(chm.z(i, j));
        }
    }
    Ok(Grid { x0: chm.x0, y0: chm.y0, cell: c, w: chm.w, h: chm.h, i0, j0, sw, sh, z })
}

/// The stands inside an area, as the page keeps them and the card says them.
pub fn stands_json(chm: &Surface, ring: &[[f64; 2]]) -> Result<Value, String> {
    let g = window(chm, ring)?;
    let flat: Vec<f64> = ring.iter().flat_map(|p| [p[0], p[1]]).collect();
    let r = canopy_stands(&StandsJob { grid: &g, poly: Some(&flat), thresh: THRESH, min_area: MIN_AREA, close_r: Some(CLOSE_R), tol: None });
    if r.stands.is_empty() {
        return Err(format!("No canopy stand at or above {THRESH} ft larger than {} sq ft in that area.", coord_text(MIN_AREA)));
    }
    let mut out = Vec::new();
    for s in &r.stands {
        // `ptsFrom`: a traced ring repeats its first point; an area does not
        let mut pts: Vec<[f64; 2]> = s.coords.chunks_exact(2).take(s.n_pts).map(|q| [q[0], q[1]]).collect();
        if pts.len() > 3 {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            if (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6 {
                pts.pop();
            }
        }
        if pts.len() < 3 {
            continue;
        }
        out.push(json!({
            "pts": pts,
            "area_ft2": js_to_fixed(s.cell_area, 0),
            "area_ac": js_to_fixed(s.cell_area / SQFT_PER_AC, 4),
            "ring_area_ft2": js_to_fixed(s.ring_area, 0),
            "canopy_mean_ft": js_to_fixed(s.mean_h, 1),
            "canopy_max_ft": js_to_fixed(s.max_h, 1),
        }));
    }
    if out.is_empty() {
        return Err("Stands were found but none traced a usable ring.".into());
    }
    let ac = r.total_area / SQFT_PER_AC;
    let n = out.len();
    // the model reaches the mine area only: an area part off it is answered for the part that is on
    let part = area::part_row(area::share(ring, area::nodes(chm.x0, chm.y0, chm.cell, chm.w, chm.h, |i, j| !chm.z(i, j).is_nan())), "no canopy model");
    let mut rows = vec![
        ["Stands".to_string(), n.to_string()],
        ["Canopy area".to_string(), format!("{} ac ({} sq ft)", fixed(ac, 2), coord_text(r.total_area.round()))],
        ["Threshold".to_string(), format!("at or above {THRESH} ft canopy height")],
        ["Dropped as too small".to_string(), format!("{} under {} sq ft", r.dropped, coord_text(MIN_AREA))],
    ];
    let counted = part.as_ref().map_or(String::new(), |p| format!(" · counted over {}", p[1]));
    rows.extend(part);
    Ok(json!({
        "stands": out,
        "total_ac": ac,
        "total_ft2": r.total_area,
        "dropped": r.dropped,
        "said": format!("{n} {} — {} ac of canopy at or above {THRESH} ft{counted}", if n == 1 { "stand" } else { "stands" }, fixed(ac, 2)),
        "rows": rows,
        "note": "Lidar canopy height model · areas are canopy-cell area: a ring is an outer boundary and encloses its clearings, so its own area reads larger · planning-level",
    }))
}

impl Host {
    /// The canopy height model, from its chunk: `Err` with the file to fetch first.
    fn canopy(&mut self) -> Result<(), Step> {
        if self.canopy.is_some() {
            return Ok(());
        }
        if !self.chunks.contains_key(CANOPY) {
            return Err(Step::Fail("This pack has no canopy height model.".into()));
        }
        match self.got.remove(CANOPY) {
            Some(bytes) => {
                self.canopy = Some(Box::new(Surface::decode(&bytes).map_err(|e| Step::Fail(format!("the canopy height model: {e}")))?));
                Ok(())
            }
            None => Err(Step::Need(self.ask(CANOPY).into_iter().collect())),
        }
    }

    /// The canopy stands inside an area.
    pub(crate) fn stands(&mut self, ring: &[[f64; 2]]) -> Step {
        if let Some(step) = area::refuse(ring) {
            return step;
        }
        if let Err(step) = self.canopy() {
            return step;
        }
        match stands_json(self.canopy.as_deref().expect("read above"), ring) {
            Ok(v) => Step::Done(v),
            Err(why) => Step::Fail(why),
        }
    }
}
