//! Earthworks on a shape of the user's: a graded pad on an area, with its
//! side slopes run out to where they meet the ground, the cut and the fill of
//! it, and the elevation at which the two balance; and cross-sections along a
//! line, station by station, with end areas against a design surface where
//! the pack has one under them.
//!
//! Each job is built the way the current app builds it (`js/design.js`
//! `jobFor` and `balance`, `js/sections.js` `regenerate`) and run by the
//! kernels ported from it; the recorded numbers are held in `tests/pack.rs`.
//! Three things are put right round them. A pad's raster grows until its slopes
//! have met the ground inside it (there a 200-ft pad on a hillside is cut off
//! where a guess at its reach ends, and the cut and fill beyond are not
//! counted); the ground disturbed is every node changed, not the inside of the
//! longest daylight line; and sections close at the line's end, where the
//! last part of an interval had no volume.

use super::*;
use sbmm_core::work::{area_text, elev_text, length_text};
use sbmm_kernels::design::{balance, design, BalanceJob, BalanceResult, DesignJob, DesignResult, PadKind, PadSide};
use sbmm_kernels::job::sample_perimeter;
use sbmm_kernels::volume::DesignGrid;
use sbmm_kernels::{elev_of, end_area_volumes, js_to_fixed, sections, SectionsJob, SectionsResult};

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

pub(crate) fn bbox_of(p: &[[f64; 2]]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for q in p {
        b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
    }
    b
}

/// How far out a pad's slopes are followed at most, feet.
const FARTHEST: f64 = 5000.0;

/// How far out a pad's slopes may reach, as the current app guesses it (`apronFor`).
fn apron(pts: &[[f64; 2]], st: [f64; 3], z: f64, ask: &PadAsk) -> f64 {
    let spread = (st[1] - z).abs().max((st[0] - z).abs()).max(5.0);
    let tilt = if ask.grade_pct != 0.0 { ask.grade_pct.abs() / 100.0 * perimeter(pts) / 4.0 } else { 0.0 };
    ((spread + tilt + 10.0) * ask.ratio * 1.35).clamp(40.0, 2500.0)
}

/// The box a pad is worked on, `ap` feet round its footprint, and the raster
/// (the current app's `jobFor`). `cell` is the finest grid's that holds the footprint.
fn reach(pts: &[[f64; 2]], ap: f64, cell: f64) -> ([f64; 4], f64, usize, usize) {
    let b = bbox_of(pts);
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
        // the kernel's plane RISES towards an angle counter-clockwise from east; this pad falls towards a bearing
        grade_dir_deg: 270.0 - ask.grade_dir,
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

#[allow(clippy::too_many_arguments)]
fn pad_json(ask: &PadAsk, r: &DesignResult, z: f64, st: [f64; 3], grid: &str, cell: f64, balanced: Option<u32>, said: Vec<[String; 2]>) -> Value {
    let (cut, fill) = (r.cut / 27.0, r.fill / 27.0);
    let daylight = lines(&r.dl_offsets, &r.dl_coords);
    let disturbed = r.disturbed as f64 * cell * cell;
    let mut rows = vec![
        ["Pad at".to_string(), if ask.grade_pct != 0.0 { format!("{} at its middle, falling {} % towards {:.0}°", elev_text(z), ask.grade_pct, ask.grade_dir) } else { elev_text(z) }],
        ["Cut".to_string(), format!("{} cu yd", two_figures(cut))],
        ["Fill".to_string(), format!("{} cu yd", two_figures(fill))],
        ["Net".to_string(), format!("{} cu yd {}", two_figures((cut - fill).abs()), if cut >= fill { "to haul off" } else { "to bring in" })],
    ];
    if disturbed > 0.0 {
        rows.push(["Ground disturbed".to_string(), format!("{}, the pad and its slopes{}", area_text(disturbed), if daylight.len() > 1 { format!(" · {} daylight lines", daylight.len()) } else { String::new() })]);
    }
    if r.off_survey > 0 {
        rows.push(["Slopes".to_string(), "run off the surveyed ground: the cut and fill beyond it are not counted".to_string()]);
    }
    if r.cut_short > 0 {
        rows.push(["Slopes".to_string(), format!("still off the ground {} out: not followed further", length_text(FARTHEST))]);
    }
    rows.extend(said);
    rows.push(["Ground round its edge".to_string(), format!("{} to {}", elev_text(st[0]), elev_text(st[1]))]);
    let mut note = format!("{}:1 side slopes run out to the ground · {grid} lidar, worked at {cell} ft · planning-level, 2 significant figures", ask.ratio);
    if let Some(n) = balanced {
        note = format!("cut and fill balanced in {n} halvings · {note}");
    }
    json!({
        "rows": rows, "note": note, "z": z, "cut_yd3": cut, "fill_yd3": fill, "net_yd3": cut - fill,
        "rim": { "lo": st[0], "hi": st[1], "mean": st[2] }, "balanced": balanced.is_some(),
        "daylight": daylight, "disturbed_ft2": disturbed, "cut_short": r.cut_short, "off_survey": r.off_survey,
        "contours": lines(&r.c_offsets, &r.c_coords).into_iter().zip(&r.c_levels).map(|(pts, lv)| json!({ "pts": pts, "level": lv })).collect::<Vec<_>>(),
        "cell": cell, "zmin": r.zmin, "zmax": r.zmax,
    })
}

/// One station as the page draws it, `sta` feet along: its profiles are null
/// where there is no ground (or no design) under an offset.
fn station(r: &SectionsResult, st: usize, sta: f64) -> Value {
    let prof = |v: &[f32]| -> Vec<Value> { v[st * r.no..(st + 1) * r.no].iter().map(|z| if z.is_nan() { Value::Null } else { json!(r2(*z as f64)) }).collect() };
    let mut o = json!({ "sta": r2(sta), "x": r2(r.cx[st]), "y": r2(r.cy[st]), "nx": r.nx[st], "ny": r.ny[st], "ground": prof(&r.ground) });
    if let Some(d) = &r.design {
        o["design"] = Value::Array(prof(d));
    }
    if let (Some(c), Some(f)) = (&r.cut_a, &r.fill_a) {
        o["cut_ft2"] = json!(r2(c[st]));
        o["fill_ft2"] = json!(r2(f[st]));
    }
    o
}

/// A line's end is a station of its own when it lies this far past the last one, feet.
const END_FT: f64 = 0.1;

/// The section at the line's end, when no whole interval lands there: the
/// kernel run on the line's last straight alone, one interval long, so its
/// second station is the end. None where the last station is the end already.
fn closing(job: &SectionsJob, r: &SectionsResult) -> Option<SectionsResult> {
    if r.ns == 0 || r.total - r.sta[r.ns - 1] < END_FT {
        return None;
    }
    let far = |a: [f64; 2], b: [f64; 2]| sbmm_kernels::geom::hypot(b[0] - a[0], b[1] - a[1]);
    let last = *job.align.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>().iter().rev().find(|w| far(w[0], w[1]) > 0.0)?;
    // (an interval a hair under the straight's length: the last station is then ON its end, whatever the rounding)
    let e = sections(&SectionsJob { align: last.to_vec(), interval: far(last[0], last[1]) * (1.0 - 1e-12), ..job.clone() }).ok()?;
    (e.ns == 2).then_some(e)
}

/// The cut and the fill of the whole swath, cubic feet: every cell of the
/// design surface nearer than half its width to the line and not past either
/// end of it, against the ground under it, with the end areas' own tolerance.
/// Round a bend this counts each place once, which end areas do not.
fn corridor(align: &[[f64; 2]], half: f64, d: &DesignGrid, grids: &[Grid], zstep_design: f64, zstep_ground: f64) -> Option<(f64, f64)> {
    let inside = |x: f64, y: f64| -> bool {
        let (mut best, mut within) = (f64::INFINITY, false);
        for (k, w) in align.windows(2).enumerate() {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let l2 = dx * dx + dy * dy;
            if l2 == 0.0 {
                continue;
            }
            let t = ((x - w[0][0]) * dx + (y - w[0][1]) * dy) / l2;
            let c = t.clamp(0.0, 1.0);
            let dd = (x - w[0][0] - c * dx).hypot(y - w[0][1] - c * dy);
            if dd < best {
                // past the line's first or last point it is beyond the corridor's square end
                (best, within) = (dd, !(k == 0 && t < 0.0 || k + 2 == align.len() && t > 1.0));
            }
        }
        within && best <= half
    };
    let r = sbmm_kernels::DesignRaster { x0: d.x0, y0: d.y0, cell: d.cell, nx: d.nx, ny: d.ny, z: &d.z };
    let v = sbmm_kernels::isopach::isopach_where(&sbmm_kernels::IsopachJob::new(r, grids, zstep_design, zstep_ground), &inside);
    (v.n > 0).then_some((v.cut_ft3, v.fill_ft3))
}

impl Host {
    /// A pad, as far as the tiles in hand allow. `solved` holds the balanced
    /// elevation between steps, once it has been found, and `out` how far round
    /// the footprint it is worked on, once the first guess proved too near.
    pub(crate) fn pad(&mut self, ask: &PadAsk, solved: &mut Option<(f64, u32)>, out: &mut Option<f64>) -> Step {
        let pts = &ask.ring;
        if let Some(step) = area::refuse(pts) {
            return step;
        }
        let water = match self.water_row(pts) {
            Ok(w) => w,
            Err(step) => return step,
        };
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
            let (b, cell, nx, ny) = reach(pts, out.unwrap_or_else(|| apron(pts, st, z0, ask)), cell0);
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
        let ap = out.unwrap_or_else(|| apron(pts, st, z, ask));
        let (b, cell, nx, ny) = reach(pts, ap, cell0);
        let grids = match self.stack(b, 2) {
            Ok(s) => s,
            Err(files) => return Step::Need(files),
        };
        let r = design(&job_of(pts, ask, z, b, cell, nx, ny, &grids, ask.contours));
        if r.n == 0 {
            return Step::Fail("No surveyed ground there.".into());
        }
        // a slope still off the ground at the raster's edge goes on past it: a wider raster, and the pad again
        // (a balance found on the narrower one was a balance of what it held)
        if r.cut_short > 0 && ap < FARTHEST {
            *out = Some((ap * 1.6).min(FARTHEST));
            *solved = None;
            return Step::More;
        }
        let said = [area::ground_row(pts, &near), water].into_iter().flatten().collect();
        Step::Done(pad_json(ask, &r, z, st, &name, cell, solved.map(|s| s.1), said))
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
        let stations: Vec<Value> = (0..r.ns).map(|st| station(&r, st, r.sta[st])).collect();
        // the line's end, where no whole interval lands on it: a last station there, and the part between
        let end = closing(&job, &r);
        let mut stations = stations;
        let (mut vols, mut beside) = (end_area_volumes(&r), None);
        if let Some(e) = &end {
            stations.push(station(e, 1, r.total));
            if let (Some((c, f)), Some(ca), Some(fa), Some(eca), Some(efa)) = (vols, &r.cut_a, &r.fill_a, &e.cut_a, &e.fill_a) {
                let l = r.total - r.sta[r.ns - 1];
                vols = Some((c + (ca[r.ns - 1] + eca[1]) / 2.0 * l, f + (fa[r.ns - 1] + efa[1]) / 2.0 * l));
            }
        }
        // the same corridor summed cell by cell: what the end areas stand in for
        if let Some(a) = &against {
            beside = corridor(align, half, &a.0, &grids, a.1, zg);
        }
        let mut rows = vec![["Stations".to_string(), format!("{} along {}, every {}{}", stations.len(), length_text(r.total), length_text(r.interval), if end.is_some() { " and at its end" } else { "" })], ["Each".to_string(), format!("{} wide, a level every {} ft", length_text(width), r.off_step)]];
        let mut note = "lidar ground · planning-level".to_string();
        if let (Some((cut, fill)), Some(a)) = (vols, &against) {
            rows.push([format!("Cut to the {}", a.2.to_lowercase()), format!("{} cu yd by average end area", two_figures(cut / 27.0))]);
            if fill / 27.0 >= 0.05 {
                rows.push([format!("Fill to the {}", a.2.to_lowercase()), format!("{} cu yd", two_figures(fill / 27.0))]);
            }
            if let Some((c, f)) = beside {
                rows.push(["The whole corridor, cell by cell".to_string(), if f / 27.0 >= 0.05 { format!("cut {} cu yd, fill {} cu yd", two_figures(c / 27.0), two_figures(f / 27.0)) } else { format!("cut {} cu yd", two_figures(c / 27.0)) }]);
            }
            note = format!("end areas against the {}, less the two rasters' tolerance · {note}, 2 significant figures", a.2.to_lowercase());
        }
        Step::Done(json!({
            "rows": rows, "note": note, "stations": stations, "offsets": r.no, "off_step": r.off_step, "half": r.half, "total": r.total, "interval": r.interval,
            "against": against.as_ref().map(|a| a.2.clone()),
            "cut_yd3": vols.map(|v| v.0 / 27.0), "fill_yd3": vols.map(|v| v.1 / 27.0),
            "corridor_cut_yd3": beside.map(|v| v.0 / 27.0), "corridor_fill_yd3": beside.map(|v| v.1 / 27.0),
        }))
    }
}
