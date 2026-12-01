//! Shapes read off the ground at a click: the edge of a pile, the contour
//! round a place, the toe or crest of a slope, and the ground that drains
//! through a point. Each is one kernel of the current app over one window of
//! one grid, with the current app's own settings; what comes back is a shape
//! for the page to keep as the user's own — an area or a line like any they
//! drew — and a line saying what was found.

use super::*;
use sbmm_core::work::{area_text, elev_text, length_text};
use sbmm_kernels::{catchment, contour_boundary, pile_wand, toe_crest, CatchmentError, CatchmentJob, CboundJob, ToeCrestJob, WandJob};

/// Which shape is asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// A pile's edge: the memo's top-hat residual, grown from the click.
    Pile,
    /// The closed contour round the click, a quarter foot above the ground there.
    Contour,
    /// The line where the slope breaks nearest the click.
    Toe,
}

impl How {
    pub fn of(s: &str) -> Option<How> {
        Some(match s {
            "pile" => How::Pile,
            "contour" => How::Contour,
            "toe" => How::Toe,
            _ => return None,
        })
    }
    /// Half the side of the window it searches, feet: the current app's.
    fn half(self) -> f64 {
        match self {
            How::Pile => 420.0,
            How::Contour => 1300.0,
            How::Toe => 320.0,
        }
    }
}

/// A kernel's flat ring as points, without the first point again at the end.
fn pairs(c: &[f64], n: usize) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = c.chunks_exact(2).take(n).map(|q| [q[0], q[1]]).collect();
    if p.len() > 3 && p.first() == p.last() {
        p.pop();
    }
    p
}

/// A refusal as a sentence: the kernels' words begin in lower case.
fn sentence(why: &str) -> String {
    let mut c = why.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

impl Host {
    /// ONE window of ONE grid over a box: the finest grid that holds the whole
    /// box, else the coarsest, as far as it reaches. `Err` with the tiles to
    /// fetch first, or that there is no ground there.
    fn one_grid(&mut self, b: [f64; 4], pad: i64) -> Result<(Grid, String), Step> {
        let k = self.survey.grids.iter().position(|g| g.covers(b)).unwrap_or(self.survey.grids.len() - 1);
        match self.survey.window(k, b, pad) {
            Ok(Some(w)) => Ok((grid_of(w), self.survey.grids[k].name.replace("dem_", "").replace('_', " "))),
            Ok(None) => Err(Step::Fail("Outside the surveyed ground.".into())),
            Err(files) => Err(Step::Need(files)),
        }
    }

    /// A shape read off the ground at a click.
    pub(crate) fn boundary(&mut self, how: How, x: f64, y: f64) -> Step {
        let h = how.half();
        let (g, grid) = match self.one_grid([x - h, y - h, x + h, y + h], 4) {
            Ok(g) => g,
            Err(step) => return step,
        };
        let on = format!("{grid} lidar, {}-ft grid", g.cell);
        match how {
            How::Pile => {
                // the current app's settings: a 35-ft opening, three quarters of a foot of residual,
                // an 18-ft pre-smooth and the memo's 0.30 rim slope
                let job = WandJob { smooth: Some(18.0), slope_cut: Some(0.30), tol: Some(1.0), ..WandJob::new(&g, 35.0, 0.75, x, y) };
                match pile_wand(&job) {
                    Ok(r) => Step::Done(json!({
                        "pts": pairs(&r.coords, r.n_pts), "closed": true, "name": "Pile boundary",
                        "said": format!("{} · stands {} above the ground round it", area_text(r.area), length_text(r.peak)),
                        "warn": r.touched_edge.then_some("The mound reaches the edge of the ground searched: its edge there is the search's, not the pile's."),
                        "rows": [["Traced as", "a pile's edge: the ground standing above a 35-ft opening of itself".to_string()], ["Stands", format!("{} above the ground round it", length_text(r.peak))], ["Steep edge", format!("{:.0} % of it is steeper than 0.30", r.steep_pct)], ["On", on]],
                    })),
                    Err(why) => Step::Fail(sentence(&why)),
                }
            }
            How::Contour => {
                let job = CboundJob { smooth: Some(3.0), ..CboundJob::new(&g, x, y) };
                match contour_boundary(&job) {
                    Ok(r) => Step::Done(json!({
                        "pts": pairs(&r.coords, r.n_pts), "closed": true, "name": "Contour boundary",
                        "said": format!("{} inside the {} contour", area_text(r.area), elev_text(r.level)),
                        "warn": (!r.enclosing).then_some("No closed contour runs round that place: this is the largest one near it."),
                        "rows": [["Traced as", format!("the {} contour, a quarter foot above the ground clicked", elev_text(r.level))], ["On", on]],
                    })),
                    Err(why) => Step::Fail(sentence(&why)),
                }
            }
            How::Toe => {
                let job = ToeCrestJob { grid: &g, cx: x, cy: y, thresh: 0.15, smooth: Some(12.0), lag: None, tol: None };
                match toe_crest(&job) {
                    Ok(r) => Step::Done(json!({
                        "pts": pairs(&r.coords, r.n_pts), "closed": false, "name": "Toe line",
                        "said": format!("{} along the break in slope, {} from the click", length_text(r.length), length_text(r.dist_ft)),
                        "warn": Value::Null,
                        "rows": [["Traced as", "where the ground's slope crosses 0.15".to_string()], ["On", on]],
                    })),
                    Err(why) => Step::Fail(sentence(&why)),
                }
            }
        }
    }

    /// The ground that drains through a point: the pit-filled ground of one
    /// window, followed downhill. The window is the raindrop's.
    pub(crate) fn catchment_of(&mut self, x: f64, y: f64) -> Step {
        // the finest grid whose raindrop window holds the point's surroundings whole
        let fine = self.survey.grids.iter().position(|g| g.cell <= 1.0 && g.covers([x - HALF_FINE, y - HALF_FINE, x + HALF_FINE, y + HALF_FINE]));
        let h = if fine.is_some() { HALF_FINE } else { HALF_COARSE };
        let b = [x - h, y - h, x + h, y + h];
        let k = fine.unwrap_or(self.survey.grids.len() - 1);
        let g = match self.survey.window(k, b, 0) {
            Ok(Some(w)) => grid_of(w),
            Ok(None) => return Step::Fail("Outside the surveyed ground.".into()),
            Err(files) => return Step::Need(files),
        };
        match catchment(&CatchmentJob { grid: &g, x, y }) {
            Ok(r) => {
                // its outline is its largest ring; smaller rings are islands and stray cells
                let area = |p: &Vec<[f64; 2]>| (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f64>().abs() / 2.0;
                let Some(ring) = r.rings.iter().max_by(|a, b| area(a).total_cmp(&area(b))).filter(|p| p.len() >= 3) else {
                    return Step::Fail("Nothing drains through that place but the place itself.".into());
                };
                let mut pts = ring.clone();
                if pts.len() > 3 && pts.first() == pts.last() {
                    pts.pop();
                }
                Step::Done(json!({
                    "pts": pts, "closed": true, "name": "Catchment",
                    "said": format!("{} drains through here", area_text(r.area_ft2)),
                    "warn": r.touches_edge.then_some("It reaches the edge of the ground searched: more drains through here than is drawn."),
                    "area_ft2": r.area_ft2,
                    "rows": [["Drains through here", format!("{:.3} ac ({} sq ft)", r.area_ft2 / 43_560.0, coord_text(r.area_ft2))], ["On", format!("{} lidar, {}-ft grid · the ground only, no drains", self.survey.grids[k].name.replace("dem_", "").replace('_', " "), g.cell)]],
                }))
            }
            Err(CatchmentError::Outside) => Step::Fail("Outside the surveyed ground.".into()),
            Err(CatchmentError::NoTerrain) => Step::Fail("No surveyed ground under that place.".into()),
        }
    }
}
