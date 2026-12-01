//! Earthworks on a shape of the user's: a graded pad on an area, with its
//! side slopes run out to where they meet the ground, the cut and the fill of
//! it, and the elevation at which the two balance; and cross-sections along a
//! line, station by station, with end areas against a design surface where
//! the pack has one under them.
//!
//! Each job is built the way the current app builds it (`js/design.js`
//! `jobFor` and `balance`, `js/sections.js` `regenerate`) and run by the
//! kernels ported from it; the recorded numbers are held in `tests/pack.rs`.

use super::*;
use sbmm_core::work::{area_text, elev_text, length_text};
use sbmm_kernels::design::{balance, design, BalanceJob, BalanceResult, DesignJob, DesignResult, PadKind, PadSide};
use sbmm_kernels::job::sample_perimeter;
use sbmm_kernels::volume::DesignGrid;
use sbmm_kernels::{elev_of, end_area_volumes, js_to_fixed, sections, SectionsJob};

/// A pad asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct PadAsk {
    pub ring: Vec<[f64; 2]>,
    /// Its elevation at its middle; None: the mean of the ground round its edge.
    pub z: Option<f64>,
    /// Side slopes, horizontal to one vertical.
    pub ratio: f64,
    /// A fall across it, per cent, and the bearing it falls towards (degrees
    /// clockwise from north); 0: level.
    pub grade_pct: f64,
    pub grade_dir: f64,
    /// Find the elevation at which cut and fill are equal.
    pub balance: bool,
    /// Contours of the graded surface every so many feet (0: none).
    pub contours: f64,
}

impl PadAsk {
    pub fn from_json(j: &Value) -> Result<PadAsk, String> {
        let ring: Vec<[f64; 2]> = j["ring"].as_array().map(|a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()).unwrap_or_default();
        if ring.len() < 3 || ring.iter().flatten().any(|v| !v.is_finite()) {
            return Err("the job has no ring of three points or more".into());
        }
        let num = |k: &str, d: f64| j[k].as_f64().filter(|v| v.is_finite()).unwrap_or(d);
        let ratio = num("ratio", 3.0);
        if !(0.25..=20.0).contains(&ratio) {
            return Err("side slopes run from a quarter to one up to twenty to one".into());
        }
        let grade_pct = num("grade_pct", 0.0);
        if grade_pct.abs() > 50.0 {
            return Err("a pad falls no more than fifty per cent".into());
        }
        Ok(PadAsk { ring, z: j["z"].as_f64().filter(|v| v.is_finite()), ratio, grade_pct, grade_dir: num("grade_dir", 0.0), balance: j["balance"].as_bool().unwrap_or(false), contours: num("contours", 0.0).max(0.0) })
    }
}

/// The ground round a footprint's edge, every four feet: lowest, highest, mean (`rimStats`).
fn rim(stack: &[Grid], pts: &[[f64; 2]]) -> Option<[f64; 3]> {
    let zs: Vec<f64> = sample_perimeter(pts, 4.0).iter().map(|p| elev_of(stack, p[0], p[1])).filter(|z| !z.is_nan()).collect();
    if zs.is_empty() {
        return None;
    }
    let (mut lo, mut hi, mut sum) = (f64::INFINITY, f64::NEG_INFINITY, 0f64);
    for &z in &zs {
        lo = lo.min(z);
        hi = hi.max(z);
        sum += z;
    }
    Some([lo, hi, sum / zs.len() as f64])
}

fn perimeter(p: &[[f64; 2]]) -> f64 {
    (0..p.len()).map(|i| sbmm_kernels::geom::hypot(p[i][0] - p[(i + 1) % p.len()][0], p[i][1] - p[(i + 1) % p.len()][1])).sum()
}

fn bbox_of(p: &[[f64; 2]]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for q in p {
        b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
    }
    b
}

/// The box a pad's slopes may reach, and the raster it is worked on: the
/// current app's `apronFor` and `jobFor`. `cell` is the finest grid's that
/// holds the footprint.
fn reach(pts: &[[f64; 2]], st: [f64; 3], z: f64, ask: &PadAsk, cell: f64) -> ([f64; 4], f64, usize, usize) {
    let b = bbox_of(pts);
    let spread = (st[1] - z).abs().max((st[0] - z).abs()).max(5.0);
    let tilt = if ask.grade_pct != 0.0 { ask.grade_pct.abs() / 100.0 * perimeter(pts) / 4.0 } else { 0.0 };
    let ap = ((spread + tilt + 10.0) * ask.ratio * 1.35).clamp(40.0, 2500.0);
    let (bx0, by0, bx1, by1) = (b[0] - ap, b[1] - ap, b[2] + ap, b[3] + ap);
    let mut c = cell;
    while ((bx1 - bx0) / c + 1.0) * ((by1 - by0) / c + 1.0) > 260000.0 {
        c *= 2.0;
    }
    ([bx0, by0, bx1, by1], c, ((bx1 - bx0) / c).floor() as usize + 1, ((by1 - by0) / c).floor() as usize + 1)
}

fn job_of<'a>(pts: &[[f64; 2]], ask: &PadAsk, z: f64, b: [f64; 4], cell: f64, nx: usize, ny: usize, grids: &'a [Grid], contours: f64) -> DesignJob<'a> {
    let n = pts.len() as f64;
    DesignJob {
        poly: pts.to_vec(),
        kind: if ask.grade_pct != 0.0 { PadKind::Plane } else { PadKind::Pad },
        pad_z: z,
        ratio: ask.ratio,
        side: PadSide::Out,
        grade_pct: ask.grade_pct,
        grade_dir_deg: ask.grade_dir,
        anchor_x: pts.iter().map(|p| p[0]).sum::<f64>() / n,
        anchor_y: pts.iter().map(|p| p[1]).sum::<f64>() / n,
        x0: b[0],
        y0: b[1],
        cell,
        nx,
        ny,
        grids,
        contour_interval: contours,
    }
}

/// The packed lines of a result as lists of points.
fn lines(offsets: &[u32], coords: &[f64]) -> Vec<Vec<[f64; 2]>> {
    offsets.windows(2).map(|w| coords[w[0] as usize * 2..w[1] as usize * 2].chunks_exact(2).map(|p| [r2(p[0]), r2(p[1])]).collect()).collect()
}

fn pad_json(ask: &PadAsk, r: &DesignResult, z: f64, st: [f64; 3], grid: &str, cell: f64, balanced: Option<u32>) -> Value {
    let (cut, fill) = (r.cut / 27.0, r.fill / 27.0);
    let daylight = lines(&r.dl_offsets, &r.dl_coords);
    let ring_area = |p: &Vec<[f64; 2]>| (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f64>().abs() / 2.0;
    let disturbed = daylight.first().map_or(0.0, ring_area);
    let mut rows = vec![
        ["Pad at".to_string(), if ask.grade_pct != 0.0 { format!("{} at its middle, falling {} % towards {:.0}°", elev_text(z), ask.grade_pct, ask.grade_dir) } else { elev_text(z) }],
        ["Cut".to_string(), format!("{} cu yd", two_figures(cut))],
        ["Fill".to_string(), format!("{} cu yd", two_figures(fill))],
        ["Net".to_string(), format!("{} cu yd {}", two_figures((cut - fill).abs()), if cut >= fill { "to haul off" } else { "to bring in" })],
    ];
    if disturbed > 0.0 {
        rows.push(["Ground disturbed".to_string(), format!("{} inside the daylight line", area_text(disturbed))]);
    }
    rows.push(["Ground round its edge".to_string(), format!("{} to {}", elev_text(st[0]), elev_text(st[1]))]);
    let mut note = format!("{}:1 side slopes run out to the ground · {grid} lidar, worked at {cell} ft · planning-level, 2 significant figures", ask.ratio);
    if let Some(n) = balanced {
        note = format!("cut and fill balanced in {n} halvings · {note}");
    }
    json!({
        "rows": rows, "note": note, "z": z, "cut_yd3": cut, "fill_yd3": fill, "net_yd3": cut - fill,
        "rim": { "lo": st[0], "hi": st[1], "mean": st[2] }, "balanced": balanced.is_some(),
        "daylight": daylight, "disturbed_ft2": disturbed,
        "contours": lines(&r.c_offsets, &r.c_coords).into_iter().zip(&r.c_levels).map(|(pts, lv)| json!({ "pts": pts, "level": lv })).collect::<Vec<_>>(),
        "cell": cell, "zmin": r.zmin, "zmax": r.zmax,
    })
}

impl Host {
    /// A pad, as far as the tiles in hand allow. `solved` holds the balanced
    /// elevation between steps, once it has been found.
    pub(crate) fn pad(&mut self, ask: &PadAsk, solved: &mut Option<(f64, u32)>) -> Step {
        let pts = &ask.ring;
        let foot = bbox_of(pts);
        let Some(k) = self.survey.grids.iter().position(|g| g.covers(foot)).or(Some(self.survey.grids.len() - 1)) else { unreachable!() };
        let (cell0, name) = (self.survey.grids[k].cell, self.survey.grids[k].name.replace("dem_", "").replace('_', " "));
        // the ground round its edge first: it says how far the slopes may run
        let near = match self.stack([foot[0] - 8.0, foot[1] - 8.0, foot[2] + 8.0, foot[3] + 8.0], 2) {
            Ok(s) => s,
            Err(files) => return Step::Need(files),
        };
        let Some(st) = rim(&near, pts) else { return Step::Fail("No surveyed ground on its edge.".into()) };
        let z0 = ask.z.unwrap_or_else(|| js_to_fixed(st[2], 2));
        if ask.balance && solved.is_none() {
            let (b, cell, nx, ny) = reach(pts, st, z0, ask, cell0);
            let grids = match self.stack(b, 2) {
                Ok(s) => s,
                Err(files) => return Step::Need(files),
            };
            // the current app's balance: the same job on a raster of 90,000 nodes at most, bracketed from the rim
            let mut j = job_of(pts, ask, z0, b, cell, nx, ny, &grids, 0.0);
            let mut coarse = 1f64;
            while (j.nx as f64 / coarse) * (j.ny as f64 / coarse) > 90000.0 {
                coarse *= 2.0;
            }
            if coarse > 1.0 {
                j.cell *= coarse;
                j.nx = ((j.nx as f64 / coarse).floor() as usize).max(4);
                j.ny = ((j.ny as f64 / coarse).floor() as usize).max(4);
            }
            let span = (st[1] - st[0]).abs();
            match balance(&BalanceJob { design: j, target_net_ft3: 0.0, z_lo: st[0] - span - 60.0, z_hi: st[1] + span + 60.0, iters: 40.0 }) {
                Ok(BalanceResult::Solved { z, iters, .. }) => {
                    *solved = Some((js_to_fixed(z, 2), iters as u32));
                    return Step::More;
                }
                Ok(BalanceResult::OutOfReach { z_lo, z_hi, .. }) => return Step::Fail(format!("No elevation between {} and {} balances its cut and fill.", elev_text(z_lo), elev_text(z_hi))),
                Err(why) => return Step::Fail(why),
            }
        }
        let z = solved.map_or(z0, |s| s.0);
        let (b, cell, nx, ny) = reach(pts, st, z, ask, cell0);
        let grids = match self.stack(b, 2) {
            Ok(s) => s,
            Err(files) => return Step::Need(files),
        };
        let r = design(&job_of(pts, ask, z, b, cell, nx, ny, &grids, ask.contours));
        if r.n == 0 {
            return Step::Fail("No surveyed ground there.".into());
        }
        Step::Done(pad_json(ask, &r, z, st, &name, cell, solved.map(|s| s.1)))
    }

    /// Cross-sections along a line: the ground station by station, and, where
    /// a design surface of the pack lies under the swath, the surface with the
    /// cut and fill end areas and their average-end-area volumes.
    pub(crate) fn sections(&mut self, align: &[[f64; 2]], interval: f64, width: f64) -> Step {
        let half = width / 2.0;
        let b = bbox_of(align);
        let swath = [b[0] - half, b[1] - half, b[2] + half, b[3] + half];
        if let Err(step) = self.surfaces() {
            return step;
        }
        let under: Option<Listed> = self.surfaces.iter().flatten().find(|s| s.bbox[0] < swath[2] && s.bbox[2] > swath[0] && s.bbox[1] < swath[3] && s.bbox[3] > swath[1]).cloned();
        if let Some(s) = &under {
            if let Err(step) = self.heights(&s.chunk) {
                return step;
            }
        }
        let grids = match self.stack(swath, 2) {
            Ok(s) => s,
            Err(files) => return Step::Need(files),
        };
        if grids.is_empty() {
            return Step::Fail("Outside the surveyed ground.".into());
        }
        let zg = self.survey.zstep();
        let against = under.as_ref().and_then(|s| {
            let h = self.heights.get(&s.chunk)?;
            let (x0, y0, nx, ny, z) = h.window(swath)?;
            // a surface's box is wider than its heights: under the swath it may have none
            if z.iter().all(|v| v.is_nan()) {
                return None;
            }
            Some((DesignGrid { x0, y0, cell: h.cell, nx, ny, z }, h.zstep, s.label.clone()))
        });
        let job = SectionsJob { align: align.to_vec(), interval, width, off_step: 2.0, grids: &grids, chm: None, dgrid: against.as_ref().map(|a| &a.0), zstep_design: against.as_ref().map_or(f64::NAN, |a| a.1), zstep_ground: if against.is_some() { zg } else { f64::NAN } };
        let r = match sections(&job) {
            Ok(r) => r,
            Err(why) => return Step::Fail(why),
        };
        // a station's profile: null where there is no ground (or no design) under an offset
        let prof = |v: &[f32], st: usize| -> Vec<Value> { v[st * r.no..(st + 1) * r.no].iter().map(|z| if z.is_nan() { Value::Null } else { json!(r2(*z as f64)) }).collect() };
        let stations: Vec<Value> = (0..r.ns)
            .map(|st| {
                let mut o = json!({ "sta": r2(r.sta[st]), "x": r2(r.cx[st]), "y": r2(r.cy[st]), "nx": r.nx[st], "ny": r.ny[st], "ground": prof(&r.ground, st) });
                if let Some(d) = &r.design {
                    o["design"] = Value::Array(prof(d, st));
                }
                if let (Some(c), Some(f)) = (&r.cut_a, &r.fill_a) {
                    o["cut_ft2"] = json!(r2(c[st]));
                    o["fill_ft2"] = json!(r2(f[st]));
                }
                o
            })
            .collect();
        let vols = end_area_volumes(&r);
        let mut rows = vec![["Stations".to_string(), format!("{} along {}, every {}", r.ns, length_text(r.total), length_text(r.interval))], ["Each".to_string(), format!("{} wide, a level every {} ft", length_text(width), r.off_step)]];
        let mut note = "lidar ground · planning-level".to_string();
        if let (Some((cut, fill)), Some(a)) = (vols, &against) {
            rows.push([format!("Cut to the {}", a.2.to_lowercase()), format!("{} cu yd by average end area", two_figures(cut / 27.0))]);
            if fill / 27.0 >= 0.05 {
                rows.push([format!("Fill to the {}", a.2.to_lowercase()), format!("{} cu yd", two_figures(fill / 27.0))]);
            }
            note = format!("end areas against the {}, less the two rasters' tolerance · {note}, 2 significant figures", a.2.to_lowercase());
        }
        Step::Done(json!({
            "rows": rows, "note": note, "stations": stations, "offsets": r.no, "off_step": r.off_step, "half": r.half, "total": r.total, "interval": r.interval,
            "against": against.as_ref().map(|a| a.2.clone()),
            "cut_yd3": vols.map(|v| v.0 / 27.0), "fill_yd3": vols.map(|v| v.1 / 27.0),
        }))
    }
}
