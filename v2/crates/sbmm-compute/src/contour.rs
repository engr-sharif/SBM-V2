//! Contours at any interval: the current app's `contours` kernel over ONE
//! window of ONE grid of the survey — the finest that holds the whole area —
//! sweeping every `stride`-th node as the current app does
//! (`max(1, round(interval / cell))`), so what comes back is what it draws
//! for the same ground and interval.
//!
//! Two caps keep it from running away, and each is said in words when it
//! refuses: the nodes swept (`MOST_CELLS`) before anything is fetched, and the
//! points of contour made (`MOST_POINTS`) — past that the kernel stops, and a
//! set cut short is not handed over as if it were whole.

use super::*;
use sbmm_core::work::coord_text;
use sbmm_kernels::contours::contours;

/// The most grid cells a sweep may visit: four million (a square of 2,000 by
/// 2,000 sweep cells — the whole mine area's 1-ft grid at a 2-ft interval).
pub const MOST_CELLS: f64 = 4.0e6;
/// The most points of contour a job hands over.
pub const MOST_POINTS: usize = 200_000;

/// What contours are worked out over: a box, or an area's ring (only the
/// ground inside it is swept).
#[derive(Clone, Debug)]
pub enum Over {
    Box([f64; 4]),
    Ring(Vec<[f64; 2]>),
}

/// The ask: an interval, a base the levels are counted from, the ground, and what it is called.
#[derive(Clone, Debug)]
pub struct Ask {
    pub interval: f64,
    pub base: f64,
    pub over: Over,
    pub said: String,
}

impl Ask {
    pub fn from_json(j: &Value) -> Result<Ask, String> {
        let interval = j["interval"].as_f64().filter(|v| v.is_finite()).ok_or("the job has no interval")?;
        if !(0.25..=500.0).contains(&interval) {
            return Err("contours are 0.25 to 500 ft apart".into());
        }
        let base = j["base"].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0);
        let pts = |k: &str| -> Vec<[f64; 2]> { j[k].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default() };
        let over = match (j["box"].as_array(), pts("ring")) {
            (_, r) if r.len() >= 3 => Over::Ring(r),
            (Some(b), _) if b.len() == 4 => {
                let v: Vec<f64> = b.iter().filter_map(|x| x.as_f64()).collect();
                if v.len() != 4 || v.iter().any(|x| !x.is_finite()) || v[2] <= v[0] || v[3] <= v[1] {
                    return Err("a box is [west, south, east, north] with some ground in it".into());
                }
                Over::Box([v[0], v[1], v[2], v[3]])
            }
            _ => return Err("contours need a box or an area".into()),
        };
        Ok(Ask { interval, base, over, said: j["over"].as_str().unwrap_or("").to_string() })
    }
    fn bbox(&self) -> [f64; 4] {
        match &self.over {
            Over::Box(b) => *b,
            Over::Ring(r) => r.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]),
        }
    }
}

/// The stride the current app sweeps at for an interval on a grid.
pub fn stride_for(interval: f64, cell: f64) -> usize {
    ((interval / cell).round() as usize).max(1)
}

/// The kernel over a grid, with the levels counted from `base` and the
/// lines kept in the job's own shape. Where the base is a whole number of
/// intervals the grid is handed over untouched, so the lines are the
/// kernel's own to the last bit; otherwise the ground is lowered by the
/// remainder and the levels raised by it again.
pub fn contour_grid(g: &Grid, interval: f64, base: f64, stride: usize) -> sbmm_kernels::contours::Contours {
    let r = base.rem_euclid(interval);
    if r.abs() < 1e-9 || (interval - r).abs() < 1e-9 {
        return contours(g, interval, stride, MOST_POINTS);
    }
    let mut shifted = g.clone();
    for z in shifted.z.iter_mut() {
        *z = (*z as f64 - r) as f32;
    }
    let mut c = contours(&shifted, interval, stride, MOST_POINTS);
    for lv in c.levels.iter_mut() {
        *lv += r;
    }
    c
}

impl Host {
    pub(crate) fn contours(&mut self, ask: &Ask) -> Step {
        let b = ask.bbox();
        let Some(k) = self.survey.grids.iter().position(|g| g.covers(b)).or_else(|| self.survey.grids.iter().position(|g| g.x0 < b[2] && g.y0 < b[3] && g.x0 + (g.w - 1) as f64 * g.cell > b[0] && g.y0 + (g.h - 1) as f64 * g.cell > b[1]).map(|_| self.survey.grids.len() - 1)) else {
            return Step::Fail("Outside the surveyed ground.".into());
        };
        let g = self.survey.grids[k].clone();
        let stride = stride_for(ask.interval, g.cell);
        let cells = ((b[2] - b[0]) / g.cell + 1.0) * ((b[3] - b[1]) / g.cell + 1.0) / (stride * stride) as f64;
        // what the grid is called where it is said: the survey's three, by the ground each covers
        let grid = match g.name.as_str() {
            "dem_abp" => "mine area".to_string(),
            "dem_res" => "residential".to_string(),
            "dem_site" => "site".to_string(),
            n => n.replace("dem_", "").replace('_', " "),
        };
        if cells > MOST_CELLS {
            return Step::Fail(format!(
                "That is {} million cells of the {}-ft {grid} grid at a {} ft interval; contours are worked out over {} million at most. A smaller area, or a wider interval.",
                (cells / 1e5).round() / 10.0,
                g.cell,
                sbmm_core::own::short(ask.interval),
                MOST_CELLS / 1e6
            ));
        }
        let w = match self.survey.window(k, b, 1) {
            Ok(Some(w)) => w,
            Ok(None) => return Step::Fail("Outside the surveyed ground.".into()),
            Err(files) => return Step::Need(files),
        };
        let window = [w.i0, w.j0, w.sw, w.sh];
        let mut grid_w = grid_of(w);
        // an area's own ground only: a node outside its ring is no ground, so a line stops at its edge
        if let Over::Ring(r) = &ask.over {
            let (x0, y0) = grid_w.origin();
            for j in 0..grid_w.sh {
                for i in 0..grid_w.sw {
                    if !sbmm_kernels::point_in_poly(x0 + i as f64 * grid_w.cell, y0 + j as f64 * grid_w.cell, r) {
                        grid_w.z[j * grid_w.sw + i] = f32::NAN;
                    }
                }
            }
        }
        let c = contour_grid(&grid_w, ask.interval, ask.base, stride);
        if c.truncated {
            return Step::Fail(format!("More than {} points of contour at a {} ft interval: a smaller area, or a wider interval.", coord_text(MOST_POINTS as f64), sbmm_core::own::short(ask.interval)));
        }
        if c.is_empty() {
            return Step::Fail(format!("No contour at a {} ft interval crosses that ground.", sbmm_core::own::short(ask.interval)));
        }
        let lines: Vec<Value> = (0..c.len()).map(|q| json!({ "z": c.levels[q], "pts": c.line(q) })).collect();
        let points = c.coords.len() / 2;
        Step::Done(json!({
            "lines": lines, "interval": ask.interval, "base": ask.base, "stride": stride, "cell": g.cell, "grid": format!("{}-ft {grid}", g.cell),
            "grid_name": g.name, "window": window, "over": ask.said, "points": points,
            "said": format!("{} contours every {} ft · {} points · the {}-ft {grid} grid{}", c.len(), sbmm_core::own::short(ask.interval), coord_text(points as f64), g.cell, if stride > 1 { format!(", swept every {stride} nodes") } else { String::new() }),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hill on a grid of 300 x 200 nodes at 2 ft.
    fn hill() -> Grid {
        let (w, h, cell) = (300usize, 200usize, 2.0);
        let z: Vec<f32> = (0..w * h).map(|k| {
            let (i, j) = ((k % w) as f64, (k / w) as f64);
            (1300.0 + 40.0 * (-((i - 140.0).powi(2) + (j - 90.0).powi(2)) / 4000.0).exp() + 0.01 * i) as f32
        }).collect();
        Grid::whole(6370000.0, 2128000.0, cell, w, h, z)
    }

    #[test]
    fn a_window_of_the_grid_and_the_same_ground_alone_give_the_same_lines() {
        let g = hill();
        // a window of the whole grid, and the same nodes handed over as a grid of their own
        let (i0, j0, sw, sh) = (37usize, 21usize, 180usize, 140usize);
        let z: Vec<f32> = (0..sh).flat_map(|j| (0..sw).map(move |i| (i, j))).map(|(i, j)| g.z[(j0 + j) * g.w + i0 + i]).collect();
        let win = Grid { i0, j0, sw, sh, z: z.clone(), ..g.clone() };
        let alone = Grid::whole(g.x0 + i0 as f64 * g.cell, g.y0 + j0 as f64 * g.cell, g.cell, sw, sh, z);
        for (interval, base) in [(2.0, 0.0), (5.0, 0.0), (10.0, 0.0), (4.0, 1.0)] {
            let s = stride_for(interval, g.cell);
            let (a, b) = (contour_grid(&win, interval, base, s), contour_grid(&alone, interval, base, s));
            assert!(!a.is_empty(), "{interval}");
            assert_eq!(a, b, "{interval} ft from {base}: the window and the grid alone");
        }
        // a base that is a whole number of intervals is the kernel's own
        assert_eq!(contour_grid(&win, 2.0, 1340.0, 1), contours(&win, 2.0, 1, MOST_POINTS));
        // a base off the intervals moves every level onto it
        let c = contour_grid(&win, 4.0, 1.0, 2);
        assert!(c.levels.iter().all(|lv| ((lv - 1.0) / 4.0 - ((lv - 1.0) / 4.0).round()).abs() < 1e-9));
    }

    #[test]
    fn an_ask_is_read_and_its_refusals_are_words() {
        assert!(Ask::from_json(&json!({ "interval": 0.1, "box": [0, 0, 1, 1] })).is_err());
        assert!(Ask::from_json(&json!({ "interval": 2 })).is_err());
        assert!(Ask::from_json(&json!({ "interval": 2, "box": [5, 0, 1, 1] })).is_err());
        assert!(matches!(Ask::from_json(&json!({ "interval": 2, "ring": [[0, 0], [10, 0], [10, 10]] })).unwrap().over, Over::Ring(_)));
        assert_eq!(stride_for(10.0, 1.0), 10);
        assert_eq!(stride_for(0.5, 2.0), 1);
    }
}
