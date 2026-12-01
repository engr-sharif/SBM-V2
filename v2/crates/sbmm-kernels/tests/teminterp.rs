//! The two TEM interpretations (`temwaste`, `temseep`) against
//! `test/kernels.mjs`'s `teminterp` section: the identities of §17.1–17.3 on
//! the harness's synthetic models — kriging with the break as external drift
//! reproducing a trend that IS a function of the break, kriging exact at a
//! datum, the leave-one-out against an independent ordinary-kriging solver,
//! the uniform model and the planted channel — and §17.4, the site, with the
//! jobs built the way `js/teminterp.js` builds them and the numbers the
//! harness records (and the handover file quotes), each with the harness's
//! own tolerance.
//!
//! Run with `-- --nocapture` to see the numbers.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod support;
#[path = "support/tem_data.rs"]
mod tem_data;

use sbmm_kernels::geom::{hypot, js_exp, js_log10};
use sbmm_kernels::{temseep, temwaste, TemSeepJob, TemSeepResult, TemWasteJob, TemWasteResult, WasteHole, WasteMethod};
use support::check;
use tem_data::*;

const FTM: f64 = 1200.0 / 3937.0;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<52} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
fn at_most(name: &str, got: f64, most: f64) {
    println!("  {}  {:<52} {:e}   <= {:e}", if got <= most { "PASS" } else { "FAIL" }, name, got, most);
    assert!(got <= most, "{name}: {got} > {most}");
}
fn fixed(v: f64, d: usize) -> f64 { sbmm_kernels::js_to_fixed(v, d) }
/// `pct(name, got, ref, tol)`: within `tol` per cent.
fn pct(name: &str, got: f64, reference: f64, tol: f64) {
    let p = 100.0 * (got - reference).abs() / reference.abs();
    println!("  {}  {:<52} {:>14.1}   ref {:>12.1}   {:.3} % (<= {tol} %)", if p <= tol { "PASS" } else { "FAIL" }, name, got, reference, p);
    assert!(p <= tol, "{name}: {got} vs {reference}");
}

fn waste(job: &TemWasteJob) -> TemWasteResult { temwaste(job).expect("temwaste") }
fn seep(job: &TemSeepJob) -> TemSeepResult { temseep(job).expect("temseep") }

/// `tiOkLoo`: an independent ordinary-kriging leave-one-out — its own
/// covariance, its own elimination, nothing shared with the kernel but the
/// definition.
fn ok_loo(data: &[WasteHole], sill: f64, nug: f64, range: f64) -> f64 {
    let cov = |h: f64| if h < 1e-9 { sill } else { (sill - nug) * js_exp(-3.0 * h / range) };
    let mut se = 0.0;
    for (ti, t) in data.iter().enumerate() {
        let p: Vec<&WasteHole> = data.iter().enumerate().filter(|(i, _)| *i != ti).map(|(_, h)| h).collect();
        let n = p.len();
        let k = n + 1;
        let mut a: Vec<Vec<f64>> = Vec::new();
        let mut b: Vec<f64> = Vec::new();
        for i in 0..n {
            let mut row: Vec<f64> = (0..n).map(|j| cov(hypot(p[i].x - p[j].x, p[i].y - p[j].y))).collect();
            row.push(1.0);
            a.push(row);
            b.push(cov(hypot(p[i].x - t.x, p[i].y - t.y)));
        }
        let mut last = vec![1.0; n];
        last.push(0.0);
        a.push(last);
        b.push(1.0);
        for c in 0..k {
            let mut pv = c;
            for r in c + 1..k { if a[r][c].abs() > a[pv][c].abs() { pv = r; } }
            a.swap(c, pv);
            b.swap(c, pv);
            for r in 0..k {
                if r == c { continue; }
                let f = a[r][c] / a[c][c];
                for q in c..k { a[r][q] -= f * a[c][q]; }
                b[r] -= f * b[c];
            }
        }
        let mut z = 0.0;
        for i in 0..n { z += (b[i] / a[i][i]) * p[i].d; }
        se += (z.max(0.0) - t.d).powi(2);
    }
    (se / data.len() as f64).sqrt()
}

// ============ §17.1 a base that IS a linear function of the TEM break =======

#[test]
fn waste_base_linear_in_the_break() {
    println!("§17.1  temwaste — a base that IS a linear function of the TEM break");
    // the drop deepens eastward, so the break does too; every hole's depth is
    // exactly 3 + 0.5 x its own break, so kriging with the break as external
    // drift must reproduce the trend at EVERY node, not only at the holes
    let s = ti_synth(30, 24, 10.0, 16, Some(&|ix, _| 12.0 + ix as f64 * 1.5), None);
    let mut holes: Vec<WasteHole> = [[2, 3], [7, 18], [12, 6], [16, 20], [21, 10], [26, 4], [27, 19], [4, 12], [14, 13], [23, 15]]
        .iter().map(|&[ix, iy]| WasteHole { id: format!("H{ix}_{iy}"), x: s.x0 + ix as f64 * s.dx, y: s.y0 + iy as f64 * s.dx, d: 0.0 })
        .collect();
    let mut j = TemWasteJob::new(s.model(), holes.clone());
    j.method = WasteMethod::Tem;
    j.targets = Some(0);
    let first = waste(&j);
    for (i, h) in holes.iter_mut().enumerate() { h.d = 3.0 + 0.5 * first.holes[i].s.unwrap(); }
    let mut j = TemWasteJob::new(s.model(), holes);
    j.method = WasteMethod::Auto;
    j.targets = Some(3);
    let w = waste(&j);
    exact("auto picks borings + TEM", w.method, WasteMethod::Tem);
    let mut worst = 0f64;
    for id in 0..w.depth.len() { worst = worst.max((w.depth[id] as f64 - (3.0 + 0.5 * w.cov[id] as f64)).abs()); }
    at_most("worst |map - (3 + 0.5 break)| (ft)", worst, 1e-6);
    let tem = w.cv.tem.unwrap();
    at_most("cross-validated error, TEM (ft)", tem.rmse, 1e-6);
    check("TEM break vs depth, r", tem.r.unwrap(), 1.0, 1e-9);
    exact("proposed borings", w.targets.len(), 3);
    let mut close = 0;
    for a in 0..w.targets.len() {
        for b in a + 1..w.targets.len() {
            if hypot(w.targets[a].x - w.targets[b].x, w.targets[a].y - w.targets[b].y) < w.spacing { close += 1; }
        }
    }
    exact("proposals inside the spacing", close, 0);
}

// ============ §17.2 kriging is exact at a datum; the leave-one-out ==========

#[test]
fn waste_exact_at_a_datum() {
    println!("§17.2  temwaste — kriging is exact at a datum, and the leave-one-out is the definition");
    let s = ti_synth(26, 26, 10.0, 12, Some(&|ix, iy| 20.0 + 5.0 * (ix as f64 / 4.0).sin() + iy as f64 * 0.3), None);
    let pts = [[1, 2], [5, 20], [9, 9], [13, 3], [17, 22], [21, 12], [24, 5], [3, 14], [12, 16], [19, 7], [8, 24]];
    let depths = [4.0, 18.0, 9.0, 22.0, 12.0, 7.0, 15.0, 25.0, 3.0, 11.0, 16.0];
    let holes: Vec<WasteHole> = pts.iter().enumerate()
        .map(|(i, &[ix, iy])| WasteHole { id: format!("B{i}"), x: s.x0 + ix as f64 * s.dx, y: s.y0 + iy as f64 * s.dx, d: depths[i] })
        .collect();
    let mut j = TemWasteJob::new(s.model(), holes.clone());
    j.method = WasteMethod::Borings;
    j.targets = Some(2);
    let w = waste(&j);
    let (mut worst, mut worst_se) = (0f64, 0f64);
    for (i, &[ix, iy]) in pts.iter().enumerate() {
        worst = worst.max((w.depth[iy * s.nx + ix] as f64 - depths[i]).abs());
        worst_se = worst_se.max(w.se[iy * s.nx + ix] as f64);
    }
    at_most("worst |map - logged| at the holes (ft)", worst, 1e-6);
    at_most("standard error at the holes (ft)", worst_se, 1e-4);
    let b = w.cv.borings.unwrap();
    check("leave-one-out vs an independent OK (ft)", b.rmse, ok_loo(&holes, b.sill, b.nug_ratio * b.sill, b.range), 1e-9);
    // the average of the others is the floor, computed here from scratch
    let mut se0 = 0.0;
    for (ti, t) in holes.iter().enumerate() {
        let o: Vec<f64> = holes.iter().enumerate().filter(|(i, _)| *i != ti).map(|(_, h)| h.d).collect();
        se0 += (o.iter().sum::<f64>() / o.len() as f64 - t.d).powi(2);
    }
    check("plain-average baseline (ft)", w.cv.mean.rmse, (se0 / holes.len() as f64).sqrt(), 1e-9);
    // the volume is the map integrated at the cell, by construction
    let mut v = 0.0;
    for &d in &w.depth { if d.is_finite() { v += d as f64 * s.dx * s.dx; } }
    check("volume = sum(depth x cell) / 27 (yd3)", w.volume_yd3, v / 27.0, 0.01);
}

// ============ §17.3 temseep: a uniform model, and a planted channel =========

#[test]
fn seep_uniform_and_channel() {
    println!("§17.3  temseep — a uniform model, and a planted channel with one resistive gap");
    let mut uni = ti_synth(20, 12, 10.0, 40, None, Some(&mut |_, _, _| 1.0)); // 10 ohm-m everywhere
    let n = uni.nx * uni.ny;
    uni.surf = Some(vec![500.0; n]);
    let (mut src, mut dst) = (vec![0u8; n], vec![0u8; n]);
    for iy in 0..uni.ny { src[iy * uni.nx] = 1; dst[iy * uni.nx + uni.nx - 1] = 1; }
    let mut j = TemSeepJob::new(uni.model(), 480.0, 400.0);
    j.src = Some(&src);
    j.dst = Some(&dst);
    let u = seep(&j);
    let (mut wr, mut wc) = (0f64, 0f64);
    for id in 0..n {
        wr = wr.max((u.rho[id] as f64 - 10.0).abs());
        wc = wc.max((u.cond[id] as f64 - 80.0 * FTM / 10.0).abs());
    }
    at_most("uniform: worst |rho - 10| (ohm-m)", wr, 1e-4);
    at_most("uniform: worst |S - h/rho| (S)", wc, 1e-5);
    let route = u.route.as_ref().unwrap();
    check("uniform: bottleneck (ohm-m)", route.bottleneck, 10.0, 1e-4);
    check("uniform: route length = the straight run (ft)", route.length_ft, (uni.nx - 1) as f64 * uni.dx, 1e-6);

    // 20 ohm-m ground, a 2 ohm-m channel along row 6 from the source column to
    // the sink column, and one node of 5 ohm-m in it at column 9
    let mut ch = ti_synth(20, 12, 10.0, 40, None, Some(&mut |ix, iy, _| {
        if iy == 6 { if ix == 9 { js_log10(5.0) } else { js_log10(2.0) } } else { js_log10(20.0) }
    }));
    ch.surf = Some(vec![500.0; n]);
    let mut j = TemSeepJob::new(ch.model(), 480.0, 400.0);
    j.src = Some(&src);
    j.dst = Some(&dst);
    j.thr = 3.0;
    let a = seep(&j);
    let ra = a.route.as_ref().unwrap();
    check("channel: bottleneck = the gap (ohm-m)", ra.bottleneck, 5.0, 1e-4);
    exact("channel: the route stays in the channel", ra.nodes.iter().all(|&id| id / ch.nx == 6), true);
    exact("channel, thr 3: zones joining both", a.linked_zones, 0);
    j.thr = 6.0;
    let b = seep(&j);
    exact("channel, thr 6: zones joining both", b.linked_zones, 1);
    check("channel, thr 6: conductive area (ft2)", b.area_ft2, ch.nx as f64 * ch.dx * ch.dx, 1e-6);
}

// ============ §17.4 the site, as js/teminterp.js builds the jobs ============

#[test]
fn the_site() {
    println!("§17.4  the site, as js/teminterp.js builds the jobs (recorded — regression guards)");
    let r = app_model();
    let g = app_grid();
    let dry = dry_mask(r);
    let holes = holes_near(r);
    let mut j = TemWasteJob::new(sbmm_kernels::TemModel { mask: &dry, ..g }, holes);
    j.method = WasteMethod::Auto;
    j.break_ft = 60.0;
    j.targets = Some(5);
    j.spacing = 200.0;
    let t0 = std::time::Instant::now();
    let w = waste(&j);
    println!("        temwaste, the site: {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
    let (bor, tem) = (w.cv.borings.unwrap(), w.cv.tem.unwrap());
    exact("holes used / inside the survey", (bor.holes, w.cv.mean.n), (21, 13));
    exact("map from (auto)", w.method, WasteMethod::Borings);
    check("error, borings only (ft)", fixed(bor.rmse, 2), 12.43, 0.01);
    check("error, borings + TEM (ft)", fixed(tem.rmse, 2), 12.21, 0.01);
    check("error, plain average (ft)", fixed(w.cv.mean.rmse, 2), 12.80, 0.01);
    check("TEM break vs contact, r", fixed(tem.r.unwrap(), 3), 0.446, 0.001);
    pct("waste volume, dry footprint (yd3)", sbmm_kernels::js_round(w.volume_yd3), 647160.0, 0.5);
    exact("proposed borings", w.targets.len(), 5);
    // the handover file's own rounding of the same three errors and r
    exact("handover: ±12.4 / ±12.2 / ±12.8 ft, r = 0.45",
          (fixed(bor.rmse, 1), fixed(tem.rmse, 1), fixed(w.cv.mean.rmse, 1), fixed(tem.r.unwrap(), 2)), (12.4, 12.2, 12.8, 0.45));

    let wl = water_level();
    exact("impoundment water level, surveyed", wl, 1336.45);
    let (src, dst) = seep_masks(r);
    let band = |thr: f64| {
        let mut j = TemSeepJob::new(g, wl, wl - 100.0);
        j.thr = thr;
        j.thr_pct = 0.1;
        j.src = Some(&src);
        j.dst = Some(&dst);
        seep(&j)
    };
    let t0 = std::time::Instant::now();
    let s = band(0.0);
    println!("        temseep, the site: {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
    exact("source / sink nodes", (s.src_n, s.dst_n), (106, 23));
    check("threshold, the band's lowest 10 % (ohm-m)", fixed(s.thr, 3), 6.324, 0.001);
    let route = s.route.as_ref().unwrap();
    check("lowest connecting resistivity (ohm-m)", fixed(route.bottleneck, 3), 10.042, 0.001);
    check("route length (ft)", fixed(route.length_ft, 1), 951.1, 0.1);
    exact("zones joining both waters", s.linked_zones, 0);
    // the handover file: threshold 6.32, bottleneck 10.04, band median 10.5, 951 ft
    exact("handover: threshold / bottleneck / band median / route",
          (fixed(s.thr, 2), fixed(route.bottleneck, 2), fixed(s.stats.p50, 1), fixed(route.length_ft, 0)), (6.32, 10.04, 10.5, 951.0));
    // the bottleneck IS the threshold at which a zone first joins
    exact("zones joining, just over the bottleneck", band(route.bottleneck * 1.0001).linked_zones >= 1, true);
    exact("zones joining, just under it", band(route.bottleneck * 0.9999).linked_zones, 0);
}

/// The errors in the JavaScript's words.
#[test]
fn errors() {
    let s = ti_synth(6, 5, 10.0, 4, Some(&|_, _| 7.0), None);
    let holes: Vec<WasteHole> = (0..3).map(|i| WasteHole { id: format!("h{i}"), x: 1010.0 + 10.0 * i as f64, y: 2010.0, d: 5.0 }).collect();
    exact("too few borings inside the survey", temwaste(&TemWasteJob::new(s.model(), holes)).unwrap_err().0,
          "temwaste: 3 logged borings inside the survey — four are needed".to_string());
    let mut one = s.model();
    one.nl = 1;
    exact("a model of one layer", temwaste(&TemWasteJob::new(one, Vec::new())).unwrap_err().0,
          "temwaste: the model grid does not match".to_string());
    let mut sg = ti_synth(6, 5, 10.0, 4, Some(&|_, _| 7.0), None);
    sg.surf = Some(vec![100.0; 30]);
    exact("a band upside down", temseep(&TemSeepJob::new(sg.model(), 50.0, 60.0)).unwrap_err().0,
          "temseep: the band's top must be above its bottom".to_string());
    exact("no ground", temseep(&TemSeepJob::new(s.model(), 60.0, 50.0)).unwrap_err().0,
          "temseep: the model grid does not match".to_string());
}
