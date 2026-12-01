//! The TEM derived maps (`temmap`) against `test/kernels.mjs`'s `temmap`
//! section: the arithmetic identities of §18.1–18.4 on the harness's own
//! synthetic models (and its own seeded generator), and §18.5 — the site,
//! built the way `js/temmaps.js` builds the jobs over the app's 20-ft kriged
//! model — with the cross-check against `temseep` and the numbers the harness
//! records (`TMREC`), each with its own tolerance.
//!
//! Run with `-- --nocapture` to see the numbers.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

mod support;
#[path = "support/tem_data.rs"]
mod tem_data;

use sbmm_kernels::geom::{hypot, js_log10, js_pow};
use sbmm_kernels::{temmap, temseep, TemDatum, TemDir, TemInterval, TemMapJob, TemMapResult, TemMapWhat, TemModel,
                   TemSeepJob, TemSupport, TemTop};
use support::check;
use tem_data::*;

const FTM: f64 = 1200.0 / 3937.0;

fn exact<T: PartialEq + std::fmt::Debug>(name: &str, got: T, want: T) {
    println!("  {}  {:<56} {:?}", if got == want { "PASS" } else { "FAIL" }, name, got);
    assert_eq!(got, want, "{name}");
}
fn at_most(name: &str, got: f64, most: f64) {
    println!("  {}  {:<56} {:e}   <= {:e}", if got <= most { "PASS" } else { "FAIL" }, name, got, most);
    assert!(got <= most, "{name}: {got} > {most}");
}
fn fixed(v: f64, d: usize) -> f64 { sbmm_kernels::js_to_fixed(v, d) }
fn p10(x: f64) -> f64 { js_pow(10.0, x) }

fn interval(m: TemModel, datum: TemDatum, a: f64, b: f64, min_cover: Option<f64>) -> TemInterval {
    let mut j = TemMapJob::new(m, TemMapWhat::Interval);
    j.datum = datum;
    j.a = a;
    j.b = b;
    if let Some(c) = min_cover { j.min_cover = c; }
    match temmap(&j).expect("an interval") { TemMapResult::Interval(i) => i, _ => unreachable!() }
}
fn top(m: TemModel, thr: f64, dir: TemDir, from: f64, blend: bool) -> TemTop {
    let mut j = TemMapJob::new(m, TemMapWhat::Top);
    j.thr = thr;
    j.dir = dir;
    j.from = from;
    j.blend = blend;
    match temmap(&j).expect("a top") { TemMapResult::Top(t) => t, _ => unreachable!() }
}
fn support_map<'a>(m: TemModel<'a>, x: &'a [f64], y: &'a [f64]) -> TemSupport {
    let mut j = TemMapJob::new(m, TemMapWhat::Support);
    j.x = x;
    j.y = y;
    match temmap(&j).expect("a support map") { TemMapResult::Support(s) => s, _ => unreachable!() }
}

/// `tmBlend`: the model between layer mid-depths as js/geophys.js blendOf
/// states it — constant above the first mid-depth and below the last, linear
/// in log10 between.
fn tm_blend(m: &TemModel, id: usize, depth: f64) -> f64 {
    let n = m.nx * m.ny;
    let mid = |l: usize| (m.top_ft[l] + m.bot_ft[l]) / 2.0;
    let nl = m.nl;
    if depth <= mid(0) { return m.log[id] as f64; }
    if depth >= mid(nl - 1) { return m.log[(nl - 1) * n + id] as f64; }
    let mut l = 0;
    while l < nl - 2 && depth >= mid(l + 1) { l += 1; }
    let f = (depth - mid(l)) / (mid(l + 1) - mid(l));
    m.log[l * n + id] as f64 * (1.0 - f) + m.log[(l + 1) * n + id] as f64 * f
}

/// `tmInterval`: an interval's three means and its conductance, from the
/// definitions.
struct Iv { t: f64, rho_g: f64, rho_l: f64, rho_t: f64, cond: f64 }
fn tm_interval(m: &TemModel, id: usize, d_t: f64, d_b: f64) -> Iv {
    let n = m.nx * m.ny;
    let (mut t, mut sv, mut sc, mut sr) = (0.0, 0.0, 0.0, 0.0);
    for l in 0..m.nl {
        let th = d_b.min(m.bot_ft[l]) - d_t.max(m.top_ft[l]);
        if !(th > 0.0) { continue; }
        let v = m.log[l * n + id] as f64;
        let rho = p10(v);
        t += th; sv += th * v; sc += th / rho; sr += th * rho;
    }
    Iv { t, rho_g: p10(sv / t), rho_l: t / sc, rho_t: sr / t, cond: sc * FTM }
}

/// The harness's generator, advanced past the draws earlier subsections took
/// (the synthetic models of §18.1–18.3 share one stream).
fn rnd_after(draws: usize) -> Lcg {
    let mut g = Lcg(20260511);
    for _ in 0..draws { g.next(); }
    g
}

// ======== §18.1 interval: two materials, one, and the order of the means ====

#[test]
fn interval_two_materials_and_the_order_of_the_means() {
    println!("§18.1  interval — two materials, one material, and the order of the three means");
    // eight 5-ft layers: 100 ohm-m over 10 ohm-m, the change at 20 ft
    let s = ti_synth(12, 10, 10.0, 8, None, Some(&mut |_, _, l| if l < 4 { 2.0 } else { 1.0 }));
    let i = interval(s.model(), TemDatum::Depth, 10.0, 30.0, None);
    exact("nodes mapped", i.n, 120);
    check("thickness covered (ft)", i.thick[7] as f64, 20.0, 1e-6);
    check("along the layers, 20/(10/100+10/10)", i.rho_l[7] as f64, 20.0 / 1.1, 1e-4);
    check("across the layers, (10*100+10*10)/20", i.rho_t[7] as f64, 55.0, 1e-4);
    check("geometric mean, sqrt(100*10)", i.rho_g[7] as f64, 1000f64.sqrt(), 1e-4);
    check("anisotropy, sqrt(55/18.18)", i.aniso[7] as f64, (55.0f64 / (20.0 / 1.1)).sqrt(), 1e-5);
    check("conductance, 1.1 ft/(ohm-m) in S", i.cond[7] as f64, 1.1 * FTM, 1e-6);
    let one = interval(s.model(), TemDatum::Depth, 0.0, 20.0, None);
    let w = (one.rho_l[3] as f64 - 100.0).abs().max((one.rho_t[3] as f64 - 100.0).abs()).max((one.rho_g[3] as f64 - 100.0).abs());
    check("one material: every mean is it", w, 0.0, 1e-3);
    check("one material: anisotropy", one.aniso[3] as f64, 1.0, 1e-6);
    // a random model: harmonic <= geometric <= arithmetic at every node, and
    // every node equal to the definitions
    let mut g = rnd_after(0);
    let rj = ti_synth(20, 16, 10.0, 10, None, Some(&mut |_, _, _| 0.3 + 2.2 * g.next()));
    let r = interval(rj.model(), TemDatum::Depth, 7.0, 41.0, None);
    let (mut bad, mut worst) = (0, 0f64);
    let m = rj.model();
    for id in 0..r.rho_l.len() {
        let (l, gm, t) = (r.rho_l[id] as f64, r.rho_g[id] as f64, r.rho_t[id] as f64);
        if !(l <= gm * (1.0 + 1e-6) && gm <= t * (1.0 + 1e-6)) { bad += 1; }
        let rf = tm_interval(&m, id, 7.0, 41.0);
        worst = worst.max((l / rf.rho_l - 1.0).abs()).max((t / rf.rho_t - 1.0).abs()).max((gm / rf.rho_g - 1.0).abs())
            .max((r.cond[id] as f64 / rf.cond - 1.0).abs()).max((r.thick[id] as f64 / rf.t - 1.0).abs());
    }
    exact("nodes out of order (L <= G <= T)", bad, 0);
    at_most("worst relative difference from the definitions", worst, 1e-6);
    exact("anisotropy is never under 1", r.stats.aniso.min >= 1.0 - 1e-6, true);
}

// ======== §18.2 interval between elevations, and how much the model holds ===

#[test]
fn interval_between_elevations() {
    println!("§18.2  interval — between elevations, and how much of it the model holds");
    let mut g = rnd_after(3200);
    let mut s = ti_synth(30, 6, 10.0, 8, None, Some(&mut |_, _, _| 0.3 + 2.2 * g.next()));
    let n = s.nx * s.ny;
    // ground rising a foot a node from 500 ft; the band 485-465 ft
    s.surf = Some((0..n).map(|id| (500 + id % s.nx) as f32).collect());
    let e = interval(s.model(), TemDatum::Elev, 485.0, 465.0, Some(0.5));
    let (mut worst, mut kept, mut want_kept, mut want_full) = (0f64, 0, 0, 0);
    let m = s.model();
    for id in 0..n {
        let ix = (id % s.nx) as f64;
        let cover = (40f64.min(35.0 + ix) - (15.0 + ix)).max(0.0);
        if cover >= 10.0 - 1e-9 { want_kept += 1; } // (the harness also asks cover > 0, which this implies)
        if cover >= 20.0 - 1e-6 { want_full += 1; }
        if e.rho_l[id].is_nan() { continue; }
        kept += 1;
        let rf = tm_interval(&m, id, 15.0 + ix, 35.0 + ix);
        worst = worst.max((e.rho_l[id] as f64 / rf.rho_l - 1.0).abs()).max((e.thick[id] as f64 / rf.t - 1.0).abs());
    }
    exact("nodes holding half the band or more", kept, want_kept);
    exact("of them, holding all of it", e.full, want_full);
    exact("dropped: under half / none of it", (e.partial, e.none), (n - want_kept - 6 * 5, 6 * 5));
    at_most("worst relative difference from the definitions", worst, 1e-6);
    let all = interval(s.model(), TemDatum::Elev, 485.0, 465.0, Some(0.0));
    exact("with no minimum, every node the band touches", all.n, n - 6 * 5);
    // on level ground an elevation band IS a depth interval
    s.surf = Some(vec![500.0; n]);
    let a = interval(s.model(), TemDatum::Elev, 490.0, 470.0, None);
    let b = interval(s.model(), TemDatum::Depth, 10.0, 30.0, None);
    let mut diff = 0f64;
    for id in 0..n { diff = diff.max((a.rho_g[id] - b.rho_g[id]).abs() as f64).max((a.cond[id] - b.cond[id]).abs() as f64); }
    exact("level ground: elevation band == depth interval", diff, 0.0);
}

// ======== §18.3 top: a layer boundary, a crossing, a sandwich ===============

#[test]
fn top_of_the_conductor() {
    println!("§18.3  top — a layer boundary, a crossing between mid-depths, a sandwich");
    // 100 over 10 ohm-m, the change deepening eastward; threshold 30
    let s = ti_synth(24, 5, 10.0, 8, Some(&|ix, _| 6.0 + ix as f64 * 1.25), None);
    let n = s.nx * s.ny;
    let lthr = js_log10(30.0);
    let ld = top(s.model(), 30.0, TemDir::Below, 0.0, false);
    let bd = top(s.model(), 30.0, TemDir::Below, 0.0, true);
    let (mut wl, mut wb, mut wv, mut opens) = (0f64, 0f64, 0f64, 0u32);
    let m = s.model();
    for id in 0..n {
        let drop = 6.0 + (id % s.nx) as f64 * 1.25;
        let mut k = 0;
        while k < 8 && (k * 5) as f64 + 2.5 < drop { k += 1; }
        wl = wl.max((ld.depth[id] as f64 - (k * 5) as f64).abs());
        let rf = if k == 0 { 0.0 } else { ((k * 5) as f64 - 2.5) + (lthr - 2.0) / (1.0 - 2.0) * 5.0 };
        wb = wb.max((bd.depth[id] as f64 - rf).abs());
        if k > 0 { wv = wv.max((p10(tm_blend(&m, id, bd.depth[id] as f64)) / 30.0 - 1.0).abs()); }
        opens += ld.open[id] as u32 + bd.open[id] as u32;
    }
    at_most("layered: worst |top - layer boundary| (ft)", wl, 1e-6);
    at_most("blended: worst |top - the crossing| (ft)", wb, 1e-5);
    at_most("blended: the model AT the top is the threshold", wv, 1e-5);
    exact("conductor runs to the end of the record", opens as usize, 2 * n);
    check("thickness, to the end of the record (ft)", (ld.thick[n - 1] + ld.depth[n - 1]) as f64, 40.0, 1e-6);

    // 100 / 10 / 100: a conductor from 10 to 20 ft
    let sw = ti_synth(6, 4, 10.0, 8, None, Some(&mut |_, _, l| if l == 2 || l == 3 { 1.0 } else { 2.0 }));
    let s1 = top(sw.model(), 30.0, TemDir::Below, 0.0, false);
    exact("sandwich: top / thickness / open", (s1.depth[5], s1.thick[5], s1.open[5]), (10.0, 10.0, 0));
    let s2 = top(sw.model(), 30.0, TemDir::Below, 12.0, false);
    exact("search from inside it: top / thickness / at the start", (s2.depth[5], s2.thick[5], s2.at_start[5]), (12.0, 8.0, 1));
    let s3 = top(sw.model(), 30.0, TemDir::Above, 0.0, false);
    exact("the resistor instead: top / thickness", (s3.depth[5], s3.thick[5]), (0.0, 10.0));
    let s4 = top(sw.model(), 30.0, TemDir::Above, 12.0, false);
    exact("the resistor under the conductor: top / open", (s4.depth[5], s4.open[5]), (20.0, 1));
    let s5 = top(sw.model(), 5.0, TemDir::Below, 0.0, true);
    exact("a threshold nothing reaches: found / never", (s5.found, s5.never), (0, 24));
    // blended sandwich: in at 7.5 + 0.5229*5, out at 17.5 + (1 - 0.5229)*5
    let s6 = top(sw.model(), 30.0, TemDir::Below, 0.0, true);
    let fr = (lthr - 2.0) / (1.0 - 2.0);
    check("blended sandwich: top (ft)", s6.depth[5] as f64, 7.5 + fr * 5.0, 1e-5);
    check("blended sandwich: thickness (ft)", s6.thick[5] as f64, (17.5 + (1.0 - fr) * 5.0) - (7.5 + fr * 5.0), 1e-5);
    // the ground gives the elevation; a layer with no value ends the record
    let mut swg = ti_synth(6, 4, 10.0, 8, None, Some(&mut |_, _, l| if l == 2 || l == 3 { 1.0 } else { 2.0 }));
    swg.surf = Some(vec![800.0; 24]);
    let s7 = top(swg.model(), 30.0, TemDir::Below, 0.0, false);
    exact("elevation of the top", s7.elev[5], 790.0);
    let mut cut = ti_synth(6, 4, 10.0, 8, None, Some(&mut |_, _, l| if l == 2 || l == 3 { 1.0 } else { 2.0 }));
    cut.log[3 * 24 + 5] = f32::NAN;
    let s8 = top(cut.model(), 30.0, TemDir::Below, 0.0, false);
    exact("record cut at 15 ft: thickness / open", (s8.thick[5], s8.open[5]), (5.0, 1));
    // a random model: a higher threshold never finds the conductor deeper
    let mut g = rnd_after(3200 + 1440);
    let rj = ti_synth(20, 16, 10.0, 10, None, Some(&mut |_, _, _| 0.3 + 2.2 * g.next()));
    let lo = top(rj.model(), 10.0, TemDir::Below, 0.0, true);
    let hi = top(rj.model(), 20.0, TemDir::Below, 0.0, true);
    let (mut deeper, mut lost) = (0, 0);
    for id in 0..lo.depth.len() {
        if !lo.depth[id].is_nan() && hi.depth[id].is_nan() { lost += 1; }
        if hi.depth[id] as f64 > lo.depth[id] as f64 + 1e-6 { deeper += 1; }
    }
    exact("raising the threshold: found deeper / lost", (deeper, lost), (0, 0));
}

// ======== §18.4 support: the nearest sounding ===============================

#[test]
fn support_nearest_sounding() {
    println!("§18.4  support — the nearest sounding");
    let mut s = ti_synth(9, 7, 10.0, 2, None, Some(&mut |_, _, _| 1.0));
    s.mask[0] = 0;
    // soundings ON nodes (2,1), (6,1), (2,5), and a fourth 3 ft from the first
    let (x, y) = ([1020.0, 1060.0, 1020.0, 1023.0], [2010.0, 2010.0, 2050.0, 2010.0]);
    let u = support_map(s.model(), &x, &y);
    exact("on a sounding: distance / which", (u.dist[9 + 2], u.near[9 + 2]), (0.0, 0));
    check("midway between two, 20 ft from each (ft)", u.dist[9 + 4] as f64, hypot(1040.0 - 1023.0, 0.0), 1e-5);
    exact("a tie keeps the lower index", u.near[3 * 9 + 2], 0);
    check("a tie's distance (ft)", u.dist[3 * 9 + 2] as f64, 20.0, 1e-6);
    exact("outside the mask: no distance, no sounding", (u.dist[0].is_nan(), u.near[0]), (true, -1));
    // nearest neighbours 3, 37, 40, 3 -> sorted 3, 3, 37, 40 -> the upper median
    check("the soundings' median spacing (ft)", u.spacing, 37.0, 1e-9);
}

// ======== §18.5 the site, as js/temmaps.js builds the jobs ==================

#[test]
fn the_site() {
    println!("§18.5  the site, as js/temmaps.js builds the jobs (recorded — regression guards)");
    let r = app_model();
    let g = app_grid();
    let n = r.nx * r.ny;
    let t0 = std::time::Instant::now();
    let i = interval(g, TemDatum::Depth, 0.0, 30.0, None);
    println!("        temmap interval, the site: {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
    exact("nodes mapped / all of the interval", (i.n, i.full), (r.nodes, r.nodes));
    let mut bad = 0;
    for id in 0..n {
        let (l, gm, t) = (i.rho_l[id] as f64, i.rho_g[id] as f64, i.rho_t[id] as f64);
        if !l.is_nan() && !(l <= gm * (1.0 + 1e-6) && gm <= t * (1.0 + 1e-6)) { bad += 1; }
    }
    exact("nodes out of order (L <= G <= T)", bad, 0);
    // TMREC, recorded in test/kernels.mjs (and in the handover file)
    check("0-30 ft geometric mean, median (ohm-m)", fixed(i.stats.rho_g.p50, 2), 14.93, 0.01);
    check("0-30 ft conductance, median (S)", fixed(i.stats.cond.p50, 3), 0.643, 0.001);
    check("0-30 ft anisotropy, median", fixed(i.stats.aniso.p50, 3), 1.037, 0.001);
    // the cross-check: the conductive-zones band, 0-100 ft below the
    // impoundment's surveyed water level, through the kernel that already
    // ships — temseep's band resistivity IS the interval's rhoL
    let wl = water_level();
    let z = vec![0u8; n];
    let mut sj = TemSeepJob::new(g, wl, wl - 100.0);
    sj.thr = 0.0;
    sj.thr_pct = 0.1;
    sj.src = Some(&z);
    sj.dst = Some(&z);
    let sp = temseep(&sj).unwrap();
    let b = interval(g, TemDatum::Elev, wl, wl - 100.0, Some(0.0));
    let (mut wr, mut wc, mut miss) = (0f64, 0f64, 0);
    for id in 0..n {
        let (p, q) = (!sp.rho[id].is_nan(), !b.rho_l[id].is_nan());
        if p != q { miss += 1; continue; }
        if !p { continue; }
        wr = wr.max((b.rho_l[id] as f64 / sp.rho[id] as f64 - 1.0).abs());
        wc = wc.max((b.cond[id] as f64 / sp.cond[id] as f64 - 1.0).abs());
    }
    exact("band nodes temseep and temmap disagree on", miss, 0);
    at_most("worst relative difference, band resistivity", wr, 1e-5);
    at_most("worst relative difference, band conductance", wc, 1e-5);

    let t = top(g, 10.0, TemDir::Below, 0.0, true);
    exact("found + never = the model's nodes", t.found + t.never, r.nodes);
    let mut wv = 0f64;
    for id in 0..n {
        if !t.depth[id].is_nan() && t.at_start[id] == 0 { wv = wv.max((p10(tm_blend(&g, id, t.depth[id] as f64)) / 10.0 - 1.0).abs()); }
    }
    at_most("the model AT every top is 10 ohm-m", wv, 1e-4);
    println!("        below 10 ohm-m: found {} · never {} · from the surface {} · to the end of the record {}",
             t.found, t.never, t.at_start_n, t.open_n);
    exact("below 10 ohm-m: found / never (recorded 3186 / 119)", (t.found, t.never), (3186, 119));
    check("depth to it, median (ft, recorded)", fixed(t.stats.depth.p50, 1), 23.7, 0.1);
    check("its thickness, median (ft, recorded)", fixed(t.stats.thick.p50, 1), 26.8, 0.1);

    let s = soundings();
    let u = support_map(g, &s.x, &s.y);
    exact("every model node has a nearest sounding", u.stats.n, r.nodes);
    at_most("no node is past the blanking distance (ft)", fixed(u.stats.max, 2), 60.0);
    println!("        distance to the nearest sounding p50 / p90 / max = {:.1} / {:.1} / {:.1} ft · spacing {:.2} ft",
             u.stats.p50, u.stats.p90, u.stats.max, u.spacing);
    check("the soundings' median spacing (ft, recorded)", fixed(u.spacing, 2), 15.39, 0.01);
    check("distance to data, median (ft, recorded)", fixed(u.stats.p50, 1), 21.3, 0.1);
    check("distance to data, at most (ft, the handover file)", fixed(u.stats.max, 1), 60.0, 0.05);
}

/// The errors in the JavaScript's words.
#[test]
fn errors() {
    let s = ti_synth(4, 3, 10.0, 3, None, Some(&mut |_, _, _| 1.0));
    let mut j = TemMapJob::new(s.model(), TemMapWhat::Interval);
    j.a = 10.0;
    j.b = 5.0;
    exact("an upside-down interval", temmap(&j).unwrap_err().0, "temmap: the interval's top must be above its bottom".into());
    j.datum = TemDatum::Elev;
    exact("an elevation band with no ground", temmap(&j).unwrap_err().0,
          "temmap: an interval between elevations needs the model's ground".into());
    let mut t = TemMapJob::new(s.model(), TemMapWhat::Top);
    t.thr = 0.0;
    exact("a threshold that is no resistivity", temmap(&t).unwrap_err().0,
          "temmap: the threshold must be a resistivity above zero".into());
    let u = TemMapJob::new(s.model(), TemMapWhat::Support);
    exact("no soundings", temmap(&u).unwrap_err().0, "temmap: no soundings".into());
    let mut short = s.model();
    short.mask = &s.mask[..5];
    exact("a grid that does not match", temmap(&TemMapJob::new(short, TemMapWhat::Top)).unwrap_err().0,
          "temmap: the model grid does not match".into());
}
