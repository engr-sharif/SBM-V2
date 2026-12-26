//! EA's residential excavation as an isopach: the excavation-bottom surface
//! less the lidar ground under it (js/isopach.js, the `isopach` kernel).
//!
//! Worked out once, here, and kept:
//!
//! * **the picture** — design less ground on a grid (`r/isopach`), cut red and
//!   fill blue either side of no change, which is not drawn. The volumes are
//!   summed at the surface's own 1-ft cell; the picture is every second cell;
//! * **the limits of excavation** as the layer's features — EA's geodatabase
//!   polygons, each with the cut inside it, by the same kernel over the same
//!   ground with the polygon as its ring (the current app's "volume of this
//!   excavation"), beside EA's own area times the depth.
//!
//! The surface is depth-based (existing ground less the depth the sheets
//! call for inside each limit), not an EA TIN: the delivered files hold no
//! proposed-grade surface for the residential lots. The manifest says so and
//! so does the layer.
//!
//! EA'S OTHER THREE SURFACES travel beside it, each its own chunk of the same
//! format, for a volume or a section that asks for one by name. None of the
//! three is a design to dig to. Two are the ground as EA had it surveyed (the
//! TIN bound into its drawings, and the borrow area's surface store): less the
//! lidar they are a CHECK of one survey against another, so their layers say
//! how far the two stand apart and give no volume. The third, the residential
//! finished grade, is the existing ground by EA's own notes: less the lidar it
//! is nothing anywhere, so it has no layer at all — a picture of no change is
//! an empty one — and is a base like the rest.

use crate::layers::{class, depth_map, exc_depth, jstr, num, obj, path, st, stroke, Layer, RefF, J};
use crate::{Grid, R};
use sbmm_core::catalog::{Catalog, Stop, Values};
use sbmm_core::surface::{Listed, INDEX};
use sbmm_core::vector::Kind;
use sbmm_kernels::{isopach, js_to_fixed, DesignRaster, IsopachJob, IsopachResult};
use std::path::Path;
use std::time::Instant;

pub const LAYER: &str = "design/isopach";
/// The picture's grid in the pack.
pub const GRID: &str = "r/isopach";
/// The surface of `data/design/surfaces.json` that is dug to: the one whose cut is a quantity.
pub const SURFACE: &str = "res_excbottom";

/// A surface as the pack lists it, beside what its manifest says of it.
pub struct Carried {
    pub id: &'static str,
    pub note: &'static str,
    /// Inside a sentence, where its label in small letters would not do.
    pub short: &'static str,
    pub asked: bool,
    pub check: bool,
    /// The layer of its difference from the lidar, and that layer's grid and name; none where there is nothing to draw.
    pub layer: Option<(&'static str, &'static str, &'static str)>,
}

/// Every surface the pack carries, in the order they are offered.
pub const CARRIED: [Carried; 4] = [
    Carried { id: SURFACE, note: "the ground less the depth the sheets call for inside each limit of excavation; not an EA TIN", short: "", asked: false, check: false, layer: Some((LAYER, GRID, "Excavation — cut against the lidar")) },
    Carried { id: "res_finish", note: "the existing ground again: the sheets call for the excavation to be filled back to it", short: "", asked: true, check: false, layer: None },
    Carried { id: "eg_ea", note: "EA's own existing-ground TIN, as it is bound into the design drawings", short: "existing ground (Civil 3D TIN)", asked: true, check: true, layer: Some(("design/eg_ea", "r/eg_ea", "EA ground less lidar")) },
    Carried { id: "borrow_eg", note: "EA's own surface of the borrow area as it was found", short: "borrow area existing ground", asked: true, check: true, layer: Some(("design/borrow_eg", "r/borrow_eg", "Borrow area less lidar")) },
];

impl Carried {
    pub fn of(id: &str) -> Option<&'static Carried> {
        CARRIED.iter().find(|c| c.id == id)
    }
    /// Its heights' key in the pack.
    pub fn heights(&self) -> String {
        format!("g/surf_{}", self.id)
    }
}

/// The heading the two checks stand under.
const CHECKS: &str = "EA's surveys against the lidar";
/// The furthest apart a check's scale runs, feet either side: beyond it the two surveys are of different ground, and its end says so.
const CHECK_FT: f64 = 1.0;
/// How near the two are to be called the same, for the share of the ground that is.
const NEAR_FT: f64 = 0.5;
const MANIFEST: &str = "data/design/surfaces.json";
const SUB: &str = "Design areas";
/// js/isopach.js `RAMP_CUT`, `RAMP_FILL`, and how strongly its legend lays them on.
const CUT: &str = "#E45A4A";
const FILL: &str = "#4F8CE6";
const STRONG: f64 = 0.93;
const FAINT: f64 = 0.11;
/// The picture's budget: every second cell of the 1-ft sum (688 x 2,075).
const PIC_CELLS: f64 = 2_000_000.0;
/// How strongly the picture is laid on when the app is first opened.
const PIC_OPACITY: f32 = 0.7;
const YD3: f64 = 27.0;

/// A surface as its manifest gives it: the raster's own steps, and what it is.
pub struct Surface {
    pub what: &'static Carried,
    pub label: String,
    pub grid: sbmm_core::surface::Surface,
    /// The box of the manifest's footprint.
    pub bbox: [f64; 4],
}

impl Surface {
    pub fn load(repo: &Path, what: &'static Carried) -> R<Option<Surface>> {
        let id = what.id;
        let Ok(text) = std::fs::read_to_string(repo.join(MANIFEST)) else { return Ok(None) };
        let m: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let Some(s) = m["surfaces"].as_array().and_then(|a| a.iter().find(|s| s["id"] == id)) else { return Ok(None) };
        let r = &s["raster"];
        let f = |k: &str| r[k].as_f64().ok_or(format!("{MANIFEST}: {id}: raster.{k}"));
        let (w, h, zmin, zstep) = (f("w")? as usize, f("h")? as usize, f("zmin")?, f("zstep")?);
        let png = repo.join("data/design").join(r["png"].as_str().unwrap_or(""));
        let Ok(bytes) = std::fs::read(&png) else { return Ok(None) };
        let (pw, ph, v) = crate::decode_png_rgb(&bytes).map_err(|e| format!("{}: {e}", png.display()))?;
        if (pw as usize, ph as usize) != (w, h) {
            return Err(format!("{}: {pw} x {ph}, the manifest says {w} x {h}", png.display()));
        }
        let fp: Vec<[f64; 2]> = s["footprint"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect());
        let (x0, y0, cell) = (f("x0")?, f("y0")?, f("step")?);
        let bbox = if fp.len() >= 3 { bounds(&fp) } else { [x0, y0, x0 + w as f64 * cell, y0 + h as f64 * cell] };
        Ok(Some(Surface { what, label: s["label"].as_str().unwrap_or(id).into(), grid: sbmm_core::surface::Surface { x0, y0, cell, w, h, zmin, zstep, v }, bbox }))
    }

    /// The window a job is handed (js/refsurf.js `gridSpec(f, bbox)`).
    pub fn window(&self, b: [f64; 4]) -> Option<(f64, f64, usize, usize, Vec<f32>)> {
        self.grid.window(b)
    }

    /// How the surface is listed in the pack, for an analysis that compares it inside a ring of its own.
    pub fn listed(&self) -> Listed {
        let w = self.what;
        Listed { id: w.id.into(), label: self.label.clone(), chunk: w.heights(), bbox: self.bbox, note: w.note.into(), short: w.short.into(), asked: w.asked, check: w.check, ours: false }
    }
}

fn bounds(p: &[[f64; 2]]) -> [f64; 4] {
    p.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])])
}

/// One limit of excavation and the cut inside it.
pub struct Limit {
    pub name: String,
    pub rings: Vec<(Vec<[f64; 2]>, bool)>,
    /// EA's own attributes, as the design layer carries them.
    pub source: J,
    pub depth_ft: f64,
    pub cut_ft3: f64,
    pub fill_ft3: f64,
    /// Cells that changed (1 ft2 each at the surface's own cell) and cells compared.
    pub changed: usize,
    pub compared: usize,
    pub deepest_ft: f64,
}

/// The whole comparison and each limit's.
pub struct Run {
    pub label: String,
    pub whole: IsopachResult,
    pub limits: Vec<Limit>,
    pub zstep: [f64; 2],
    pub secs: f64,
    /// The surface that was compared: it travels with the layer.
    pub surface: Surface,
}

impl Run {
    pub fn cut_yd3(&self) -> f64 {
        self.whole.cut_ft3 / YD3
    }
    pub fn changed_ft2(&self) -> f64 {
        self.whole.n_changed as f64 * self.whole.int_cell * self.whole.int_cell
    }
    /// The cut inside the limits, each summed on its own.
    pub fn limits_yd3(&self) -> f64 {
        self.limits.iter().map(|l| l.cut_ft3).sum::<f64>() / YD3
    }
}

/// The excavation's limits in the geodatabase's order (the design layer's).
fn exc(gis: &J) -> Vec<&J> {
    gis.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some("exc") && f.get("geometry").get("type").s() == Some("Polygon")).collect()
}

/// The comparison (js/isopach.js `show`, and `volumeIn` per limit).
pub fn run(repo: &Path, stack: &[Grid], origin: [f64; 2], gis: &J) -> R<Option<Run>> {
    let Some(s) = Surface::load(repo, &CARRIED[0])? else { return Ok(None) };
    let grids = crate::kernel_stack(stack, origin);
    let zstep_ground = stack.iter().map(|g| g.step).fold(0.0, f64::max);
    let t = Instant::now();
    let Some((x0, y0, nx, ny, z)) = s.window(s.bbox) else { return Ok(None) };
    let d = DesignRaster { x0, y0, cell: s.grid.cell, nx, ny, z: &z };
    let whole = isopach(&IsopachJob { max_cells: PIC_CELLS, ..IsopachJob::new(d, &grids, s.grid.zstep, zstep_ground) });
    let manifest = crate::layers::read(repo, MANIFEST)?;
    let depths = depth_map(manifest.as_ref());
    let mut limits = Vec::new();
    for f in exc(gis) {
        let rings: Vec<(Vec<[f64; 2]>, bool)> = f.get("geometry").get("coordinates").arr().iter().enumerate().map(|(i, r)| (path(r), i > 0)).collect();
        let Some(outer) = rings.first().map(|r| r.0.clone()).filter(|r| r.len() >= 3) else { continue };
        let p = f.get("properties");
        let name = if p.get("name").truthy() { jstr(p.get("name")) } else { "Limit of excavation".into() };
        let mut l = Limit { name, rings, source: p.clone(), depth_ft: exc_depth(&depths, p), cut_ft3: 0.0, fill_ft3: 0.0, changed: 0, compared: 0, deepest_ft: 0.0 };
        if let Some((x0, y0, nx, ny, z)) = s.window(bounds(&outer)) {
            let d = DesignRaster { x0, y0, cell: s.grid.cell, nx, ny, z: &z };
            let r = isopach(&IsopachJob { poly: Some(&outer), ..IsopachJob::new(d, &grids, s.grid.zstep, zstep_ground) });
            (l.cut_ft3, l.fill_ft3, l.changed, l.compared, l.deepest_ft) = (r.cut_ft3, r.fill_ft3, r.n_changed, r.n, r.lo);
        }
        limits.push(l);
    }
    let zstep = [s.grid.zstep, zstep_ground];
    Ok(Some(Run { label: s.label.clone(), whole, limits, zstep, secs: t.elapsed().as_secs_f64(), surface: s }))
}

// ------------------------------------------------------------ the layer

/// The scale: as far either side of no change as the deepest of the two goes,
/// to the next fifth of a foot (so its quarter points are round numbers).
pub fn scale(r: &IsopachResult) -> Values {
    let m = ((r.lo.abs().max(r.hi) * 5.0).ceil() / 5.0).max(0.2);
    let (half, oc) = (r.cell * 0.5, r.cell);
    let stops = vec![
        Stop { at: -m, color: crate::layers::col(CUT, STRONG) },
        Stop { at: 0.0, color: crate::layers::col(CUT, FAINT) },
        Stop { at: 0.0, color: crate::layers::col(FILL, FAINT) },
        Stop { at: m, color: crate::layers::col(FILL, STRONG) },
    ];
    Values {
        chunk: GRID.into(),
        rect: [r.x0 - half, r.y0 - half, r.x0 - half + r.nx as f64 * oc, r.y0 - half + r.ny as f64 * oc],
        size: [r.nx as u32, r.ny as u32],
        lo: -m,
        hi: m,
        log: false,
        unit: "ft, design less ground".into(),
        stops,
        names: Vec::new(),
        least: false,
    }
}

/// The picture as steps of that scale, the north row first. No change is nothing.
pub fn steps(r: &IsopachResult, v: &Values) -> Vec<u8> {
    let mut px = vec![0u8; r.nx * r.ny];
    for j in 0..r.ny {
        let row = (r.ny - 1 - j) * r.nx;
        for i in 0..r.nx {
            px[row + i] = v.step_of(r.dz[j * r.nx + i] as f64);
        }
    }
    px
}

fn fixed(v: f64, d: usize) -> J {
    num(js_to_fixed(v, d))
}
fn thousands(v: f64) -> String {
    let s = format!("{}", v.round() as i64);
    let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

/// What the layer says of itself.
pub fn said(m: &Run) -> String {
    let r = &m.whole;
    let fill = if r.fill_ft3 / YD3 < 0.05 { "no fill".to_string() } else { format!("{} yd³ of fill", crate::layers::js_num(js_to_fixed(r.fill_ft3 / YD3, 1))) };
    format!(
        "{} less the lidar ground: {} yd³ of cut over {} ft², {fill}, deepest {} ft. Summed at {} ft, drawn at {} ft; a difference within the two rasters' height steps ({} ft together) — and, where the ground is a coarser grid than the surface, twice its slope times the cell it cannot resolve — is no change and is not drawn. Each limit carries the cut inside it. The surface is the ground less the depth the sheets call for inside each limit, not an EA TIN. Planning-level.",
        m.label,
        thousands(m.cut_yd3()),
        thousands(m.changed_ft2()),
        crate::layers::js_num(js_to_fixed(-r.lo, 2)),
        crate::layers::js_num(r.int_cell),
        crate::layers::js_num(r.cell),
        crate::layers::js_num(js_to_fixed(m.zstep[0] + m.zstep[1], 3)),
    )
}

pub fn build(m: &Run) -> Layer {
    let v = scale(&m.whole);
    let mut l = Layer::new(LAYER, Some(SUB), "Excavation — cut against the lidar", false, vec![class("Limit of excavation", stroke(CUT, 0.9, 1.2, 0.8, None), None, None)], Some(said(m)));
    for x in &m.limits {
        let p = &x.source;
        let area = p.get("area_sf").f().unwrap_or(0.0);
        let mut row = vec![("feature", st("Limit of excavation"))];
        for k in ["area", "lot", "sheet"] {
            if p.get(k).truthy() {
                row.push((k, p.get(k).clone()));
            }
        }
        row.extend([
            ("depth_ft", num(x.depth_ft)),
            ("cut_yd3", fixed(x.cut_ft3 / YD3, 1)),
            ("ea_area_x_depth_yd3", fixed(area * x.depth_ft / YD3, 1)),
            ("ea_area_sf", num(area)),
            ("changed_sf", num(x.changed as f64)),
            ("deepest_cut_ft", fixed(-x.deepest_ft, 2)),
            ("fill_yd3", fixed(x.fill_ft3 / YD3, 1)),
            ("method", st("design less lidar, summed at the surface's own cell inside the limit")),
        ]);
        if p.get("note").truthy() {
            row.push(("note", p.get("note").clone()));
        }
        l.polygon(0, &x.name, &x.rings, obj(row));
    }
    // the surface itself, for an analysis that compares it inside a ring of its own
    l.more.push((m.surface.what.heights(), m.surface.grid.encode()));
    l.picture = Some(v.encode(&steps(&m.whole, &v)));
    l.decl.values = Some(v);
    // a foot of cut is one flat colour over a whole lot: the photograph under it has to stay readable
    l.decl.opacity = Some(PIC_OPACITY);
    l
}

// ------------------------------------------------- the checks, and the rest

/// One survey of the ground against the lidar: how far the two stand apart, over every node both have.
pub struct Apart {
    pub surface: Surface,
    /// The kernel's comparison (the volumes in it are of noise, and are recorded, not said).
    pub whole: IsopachResult,
    pub zstep_ground: f64,
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    /// Share of the nodes within `NEAR_FT`.
    pub near: f64,
    pub secs: f64,
}

/// The comparison of one surface with the ground, and what the two differ by at its nodes.
pub fn apart(surface: Surface, stack: &[Grid], origin: [f64; 2]) -> R<Apart> {
    let t = Instant::now();
    let grids = crate::kernel_stack(stack, origin);
    let zstep_ground = stack.iter().map(|g| g.step).fold(0.0, f64::max);
    let (x0, y0, nx, ny, z) = surface.window(surface.bbox).ok_or(format!("{}: no heights in its own footprint", surface.what.id))?;
    let d = DesignRaster { x0, y0, cell: surface.grid.cell, nx, ny, z: &z };
    let whole = isopach(&IsopachJob { max_cells: PIC_CELLS, ..IsopachJob::new(d, &grids, surface.grid.zstep, zstep_ground) });
    let (mut n, mut near, mut sum, mut sq) = (0usize, 0usize, 0.0f64, 0.0f64);
    for j in 0..ny {
        for i in 0..nx {
            let v = z[j * nx + i];
            if v.is_nan() {
                continue;
            }
            let g = sbmm_kernels::elev_of(&grids, x0 + i as f64 * surface.grid.cell, y0 + j as f64 * surface.grid.cell);
            if g.is_nan() {
                continue;
            }
            let dz = v as f64 - g;
            n += 1;
            sum += dz;
            sq += dz * dz;
            near += (dz.abs() <= NEAR_FT) as usize;
        }
    }
    if n == 0 {
        return Err(format!("{}: no ground under any of it", surface.what.id));
    }
    let mean = sum / n as f64;
    Ok(Apart { whole, zstep_ground, n, mean, sd: (sq / n as f64 - mean * mean).max(0.0).sqrt(), near: near as f64 / n as f64, secs: t.elapsed().as_secs_f64(), surface })
}

/// The scale of a check: to the furthest apart the two are, and no further than `CHECK_FT`.
pub fn check_scale(a: &Apart, grid: &str) -> Values {
    let v = scale(&a.whole);
    let m = v.hi.min(CHECK_FT);
    let stops = v.stops.iter().map(|s| Stop { at: s.at.signum() * if s.at == 0.0 { 0.0 } else { m }, color: s.color.clone() }).collect();
    Values { chunk: grid.into(), lo: -m, hi: m, unit: "ft, EA's survey less the lidar".into(), stops, ..v }
}

fn signed(v: f64) -> String {
    format!("{}{:.2}", if v < -0.005 { "−" } else if v >= 0.005 { "+" } else { "" }, v.abs())
}

/// What a check says of itself.
pub fn apart_said(a: &Apart) -> String {
    let acres = a.n as f64 * a.surface.grid.cell * a.surface.grid.cell / 43560.0;
    format!(
        "{}, less the lidar ground: {} ft on the mean, ±{:.2} ft (one standard deviation), {:.1} % of {} ac within {NEAR_FT} ft. A check of one survey of the ground against the other: not a design, and what lies between them is not a quantity. Drawn at {} ft; a difference within the two rasters' height steps ({} ft together) — and, where the lidar is the coarser grid, twice its slope times the cell it cannot resolve — is not drawn.",
        a.surface.what.note,
        signed(a.mean),
        a.sd,
        100.0 * a.near,
        thousands(acres),
        crate::layers::js_num(a.whole.cell),
        crate::layers::js_num(js_to_fixed(a.surface.grid.zstep + a.zstep_ground, 3)),
    )
}

/// The outline of the ground a surface covers, closed: its footprint's corners.
fn outline(b: [f64; 4]) -> Vec<[f64; 2]> {
    vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]], [b[0], b[1]]]
}

pub fn check_layer(a: &Apart) -> Option<Layer> {
    let w = a.surface.what;
    let (id, grid, label) = w.layer?;
    let v = check_scale(a, grid);
    let mut l = Layer::new(id, Some(CHECKS), label, false, vec![class("Extent of the survey", stroke("#7FD4A8", 0.9, 1.4, 0.8, None), None, None)], Some(apart_said(a)));
    let b = a.surface.bbox;
    // a line and not an area: the ground inside it is still the ground, for whoever points at it
    l.line(0, &a.surface.label, &[outline(b)], obj(vec![
        ("feature", st("EA's own survey of the existing ground")),
        ("mean_difference_ft", fixed(a.mean, 3)),
        ("standard_deviation_ft", fixed(a.sd, 3)),
        ("within_half_a_foot_pct", fixed(100.0 * a.near, 1)),
        ("compared_ac", fixed(a.n as f64 * a.surface.grid.cell * a.surface.grid.cell / 43560.0, 1)),
        ("against", st("the January-2024 lidar ground: a check of the two surveys, not a design")),
    ]));
    l.picture = Some(v.encode(&steps(&a.whole, &v)));
    l.decl.values = Some(v);
    l.decl.opacity = Some(PIC_OPACITY);
    Some(l)
}

/// Everything here for the pack: the excavation's layer, the two checks', and
/// — as chunks of the first — every surface's heights and the list of them.
/// None without the excavation's surface.
pub fn layers(repo: &Path, stack: &[Grid], origin: [f64; 2], gis: &J) -> R<Vec<Layer>> {
    let Some(m) = run(repo, stack, origin, gis)? else { return Ok(Vec::new()) };
    let mut l = build(&m);
    let r = &m.whole;
    println!(
        "layers: isopach: {SURFACE} less the ground: cut {:.1} yd3, fill {:.2} yd3, {} of {} cells changed, {} at the raster's edge left out; {} limits holding {:.1} yd3; picture {} x {} at {} ft, {} bytes; {:.1} s",
        m.cut_yd3(),
        r.fill_ft3 / YD3,
        r.n_changed,
        r.n,
        r.n_edge,
        m.limits.len(),
        m.limits_yd3(),
        r.nx,
        r.ny,
        r.cell,
        l.picture.as_ref().map_or(0, |p| p.len()),
        m.secs
    );
    let mut listed = vec![m.surface.listed()];
    let mut out = Vec::new();
    for c in &CARRIED[1..] {
        let Some(s) = Surface::load(repo, c)? else {
            println!("layers: isopach: no {} in {MANIFEST}: not carried", c.id);
            continue;
        };
        listed.push(s.listed());
        let heights = s.grid.encode();
        let a = apart(s, stack, origin)?;
        println!("layers: isopach: {} less the ground: {:+.3} ft on the mean, sd {:.3}, {:.2} % of {} nodes within {NEAR_FT} ft; {} bytes of heights; {:.1} s", c.id, a.mean, a.sd, 100.0 * a.near, a.n, heights.len(), a.secs);
        l.more.push((c.heights(), heights));
        out.extend(check_layer(&a));
    }
    l.more.push((INDEX.into(), serde_json::to_vec(&listed).expect("the list serialises")));
    out.insert(0, l);
    Ok(out)
}

/// One more surface in the list the pack carries, beside EA's (`layers` made it).
pub fn list(layers: &mut [Layer], one: Listed) -> R<()> {
    let Some(bytes) = layers.iter_mut().flat_map(|l| l.more.iter_mut()).find(|m| m.0 == INDEX).map(|m| &mut m.1) else { return Ok(()) };
    let mut all: Vec<Listed> = serde_json::from_slice(bytes).map_err(|e| format!("{INDEX}: {e}"))?;
    all.push(one);
    *bytes = serde_json::to_vec(&all).expect("the list serialises");
    Ok(())
}

// ------------------------------------------------------------ verify

/// What the current app's harness records for this comparison
/// (test/kernels.mjs `secIsopach`), with its tolerances.
const CUT_REC_YD3: f64 = 7556.1;
const CHANGED_REC_FT2: f64 = 203_975.0;
const REC_PCT: f64 = 0.5;
const FILL_MOST_YD3: f64 = 0.5;
/// How far one limit's cut may be from EA's area times its depth. Recorded,
/// not derived: the furthest is Lot 25 at 3.8 % (117.9 yd3 against 122.6),
/// where 3,183 of the limit's 3,310 ft2 are compared at all — the rest has
/// no ground under it in the shipped grids, or is the surface's own edge.
/// Every cell that is compared there is cut.
const LIMIT_PCT: f64 = 5.0;

/// The features as the verifier reads them from the source by its own code.
pub fn refs(repo: &Path) -> Vec<(String, Vec<RefF>)> {
    let mut out: Vec<_> = exc_refs(repo).into_iter().collect();
    // the checks: the box of each one's footprint, as a line round it
    let m: Option<serde_json::Value> = std::fs::read_to_string(repo.join(MANIFEST)).ok().and_then(|t| serde_json::from_str(&t).ok());
    for s in m.iter().flat_map(|m| m["surfaces"].as_array().into_iter().flatten()) {
        let Some((id, ..)) = s["id"].as_str().and_then(Carried::of).filter(|c| c.check).and_then(|c| c.layer) else { continue };
        let p: Vec<[f64; 2]> = s["footprint"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect());
        out.push((id.into(), RefF::new(Kind::Line, 0, s["label"].as_str().unwrap_or("").into(), vec![(p, false)]).into_iter().collect()));
    }
    out
}

fn exc_refs(repo: &Path) -> Option<(String, Vec<RefF>)> {
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join("data/design_gis.json")).ok()?).ok()?;
    Surface::load(repo, &CARRIED[0]).ok()??;
    let out = g["features"].as_array()?.iter().filter(|f| f["properties"]["layer"] == "exc" && f["geometry"]["type"] == "Polygon").filter_map(|f| {
        let rings: Vec<(Vec<[f64; 2]>, bool)> = f["geometry"]["coordinates"].as_array()?.iter().enumerate().map(|(i, r)| (r.as_array().map_or(Vec::new(), |a| a.iter().filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?])).collect()), i > 0)).collect();
        let name = f["properties"]["name"].as_str().filter(|s| !s.is_empty()).unwrap_or("Limit of excavation");
        RefF::new(Kind::Polygon, 0, name.to_string(), rings)
    }).collect();
    Some((LAYER.into(), out))
}

/// The comparison run again, and the layer built again from it.
pub struct Check {
    m: Run,
    built: Layer,
    /// The surfaces beside the excavation's, compared again, each with its layer if it has one.
    rest: Vec<(Apart, Option<Layer>)>,
}

/// What the current app's own kernel answers for each surface over its footprint
/// (tests/support/earthworks_ref.mjs: the `isopach` job at its own budgets): cut
/// and fill, yd3; and the mean and the standard deviation of the difference at
/// its nodes, recorded here. The volumes of a check are of its noise: they are
/// held so that the comparison is known to be the same one, and are said nowhere.
struct Rec {
    id: &'static str,
    cut_yd3: f64,
    fill_yd3: f64,
    mean: f64,
    sd: f64,
}
const RECS: [Rec; 3] = [
    Rec { id: "res_finish", cut_yd3: 0.0, fill_yd3: 0.0, mean: 0.0001, sd: 0.0070 },
    Rec { id: "eg_ea", cut_yd3: 5379.4, fill_yd3: 6945.3, mean: 0.0097, sd: 0.1608 },
    Rec { id: "borrow_eg", cut_yd3: 535.6, fill_yd3: 3755.9, mean: 0.1630, sd: 0.2715 },
];

impl Check {
    pub fn new(repo: &Path, stack: &[Grid], origin: [f64; 2], cat: &Catalog) -> R<Option<Check>> {
        if !cat.layers.iter().any(|l| l.id == LAYER) {
            return Ok(None);
        }
        let gis = crate::layers::read(repo, "data/design_gis.json")?.ok_or("the pack has the isopach and the source has no data/design_gis.json")?;
        let m = run(repo, stack, origin, &gis)?.ok_or(format!("the pack has {LAYER} and the source has no {SURFACE}"))?;
        let built = build(&m);
        let mut rest = Vec::new();
        for c in &CARRIED[1..] {
            if let Some(s) = Surface::load(repo, c)? {
                let a = apart(s, stack, origin)?;
                let l = check_layer(&a);
                rest.push((a, l));
            }
        }
        Ok(Some(Check { m, built, rest }))
    }
    /// Is the grid a layer of these has in the pack the grid made again? None for a layer that is not one of them.
    pub fn valued(&self, id: &str, v: &Values, bytes: &[u8]) -> Option<bool> {
        let l = std::iter::once(&self.built).chain(self.rest.iter().filter_map(|r| r.1.as_ref())).find(|l| l.decl.id == id)?;
        Some(l.decl.values.as_ref() == Some(v) && l.picture.as_deref() == Some(bytes))
    }
    pub fn check(&self, file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<bool> {
        let (m, r) = (&self.m, &self.m.whole);
        println!("\nthe excavation isopach ({SURFACE} less the ground), run again: {:.1} s", m.secs);
        let mut ok = true;
        let mut line = |said: String, good: bool| {
            println!("  {}  {said}", if good { "ok  " } else { "FAIL" });
            ok &= good;
        };
        let pct = |got: f64, rec: f64| 100.0 * (got - rec).abs() / rec;
        line(format!("cut {:.1} yd3 (the current app records {CUT_REC_YD3} +/- {REC_PCT} %)", m.cut_yd3()), pct(m.cut_yd3(), CUT_REC_YD3) <= REC_PCT);
        line(format!("fill {:.2} yd3 (all cut by construction: at most {FILL_MOST_YD3})", r.fill_ft3 / YD3), r.fill_ft3 / YD3 <= FILL_MOST_YD3);
        line(format!("changed over {:.0} ft2 (records {CHANGED_REC_FT2} +/- {REC_PCT} %), summed at {} ft", m.changed_ft2(), r.int_cell), pct(m.changed_ft2(), CHANGED_REC_FT2) <= REC_PCT && r.int_cell == 1.0);
        line(format!("{} cells at the raster's own edge left out, {} compared", r.n_edge, r.n), r.n_edge > 0 && r.n > r.n_changed);
        // the limits: each against EA's own area times its depth, and all of them against the whole
        let mut worst = (0.0f64, String::new());
        let (mut sum, mut ea) = (0.0, 0.0);
        for l in &m.limits {
            let area = l.source.get("area_sf").f().unwrap_or(0.0);
            let (got, want) = (l.cut_ft3 / YD3, area * l.depth_ft / YD3);
            sum += got;
            ea += want;
            println!("        {:<44} {:>7.0} ft2 x {} ft = {:>7.1} yd3   cut {:>7.1} yd3 over {:>6} of {:>6} ft2 compared, deepest {:.2} ft", l.name, area, l.depth_ft, want, got, l.changed, l.compared, -l.deepest_ft);
            // a sliver of a few square feet is its own edge
            if area >= 100.0 {
                let p = pct(got, want);
                if p > worst.0 {
                    worst = (p, format!("{} ({got:.1} against {want:.1})", l.name));
                }
            }
        }
        line(format!("{} limits: {sum:.1} yd3 inside them, EA's areas times their depths {ea:.1}; the furthest from its own is {:.1} % — {}", m.limits.len(), worst.0, worst.1), !m.limits.is_empty() && worst.0 <= LIMIT_PCT && pct(sum, ea) <= 1.0);
        line(format!("the limits hold {:.2} % of the whole cut", 100.0 * sum / m.cut_yd3()), sum <= m.cut_yd3() * 1.0005 && sum >= 0.99 * m.cut_yd3());
        // the pack's own copy: the declaration, the grid cell for cell, the rows
        match cat.layers.iter().find(|l| l.id == LAYER) {
            None => line(format!("{LAYER} is not in the catalog"), false),
            Some(d) => {
                let v = scale(r);
                let grid = file(GRID)?;
                let (size, got) = Values::decode(&grid).map_err(|e| format!("{GRID}: {e}"))?;
                let again = steps(r, &v);
                let differ = got.iter().zip(&again).filter(|(a, b)| a != b).count();
                let drawn = again.iter().filter(|s| **s != 0).count();
                line(format!("{GRID}: {} x {} steps at {} ft, {drawn} drawn, {differ} differ from the grid made again", size[0], size[1], r.cell), d.values.as_ref() == Some(&v) && size == v.size && differ == 0 && got.len() == again.len() && drawn > 0);
                // a step read back is the difference to within half a step
                let step = (v.hi - v.lo) / 254.0;
                let far = (0..r.nx * r.ny).filter_map(|k| {
                    let (i, j) = (k % r.nx, k / r.nx);
                    let z = r.dz[j * r.nx + i] as f64;
                    v.value_of(got[(r.ny - 1 - j) * r.nx + i]).map(|w| (w - z).abs())
                }).fold(0.0, f64::max);
                line(format!("a step read back is the difference to {far:.4} ft (half a step is {:.4})", step / 2.0), far <= step / 2.0 + 1e-9);
                let rows: Vec<serde_json::Value> = serde_json::from_slice(&file(d.props.as_deref().unwrap_or(""))?).map_err(|e| format!("{LAYER}: {e}"))?;
                let same = rows.len() == m.limits.len() && rows.iter().zip(&m.limits).all(|(row, l)| row["cut_yd3"].as_f64() == Some(js_to_fixed(l.cut_ft3 / YD3, 1)) && row["depth_ft"].as_f64() == Some(l.depth_ft));
                // the surfaces themselves: each listed, and its heights the raster's own, step for step
                let listed: Vec<Listed> = serde_json::from_slice(&file(INDEX)?).map_err(|e| format!("{INDEX}: {e}"))?;
                let all: Vec<&Surface> = std::iter::once(&m.surface).chain(self.rest.iter().map(|r| &r.0.surface)).collect();
                line(format!("{INDEX}: {} surfaces listed ({} of the manifest's), {} compared unasked", listed.len(), all.len(), listed.iter().filter(|l| !l.asked).count()), listed.iter().filter(|l| !l.ours).cloned().collect::<Vec<_>>() == all.iter().map(|s| s.listed()).collect::<Vec<_>>());
                for s in all {
                    let key = s.what.heights();
                    let heights = file(&key)?;
                    let back = sbmm_core::surface::Surface::decode(&heights).map_err(|e| format!("{key}: {e}"))?;
                    let have = back.v.iter().filter(|v| **v != 0).count();
                    line(format!("{key}: {} x {} heights at {} ft in {} bytes, {have} of them ground, the raster's own step for step", back.w, back.h, back.cell, heights.len()), back == s.grid && have > 0);
                }
                line(format!("{} rows, each its limit's cut and depth; off at first open, under {SUB:?}", rows.len()), same && !d.on && d.opacity == Some(PIC_OPACITY) && d.sub.as_deref() == Some(SUB) && d.provenance.as_deref() == Some(said(m).as_str()));
            }
        }
        // the surfaces beside it: the same comparison the current app makes, and what each layer says of it
        for (a, l) in &self.rest {
            let id = a.surface.what.id;
            let Some(rec) = RECS.iter().find(|r| r.id == id) else { continue };
            let (cut, fill) = (a.whole.cut_ft3 / YD3, a.whole.fill_ft3 / YD3);
            let same = |got: f64, want: f64| (got - want).abs() <= 0.0005 * want.abs() + 0.05;
            println!("  {id} less the ground, over {} of its nodes: {:.1} s", a.n, a.secs);
            line(format!("{:+.4} ft on the mean, sd {:.4}, {:.2} % within {NEAR_FT} ft (recorded {:+.4}, {:.4})", a.mean, a.sd, 100.0 * a.near, rec.mean, rec.sd), (a.mean - rec.mean).abs() < 0.0005 && (a.sd - rec.sd).abs() < 0.0005);
            line(format!("the kernel sums {cut:.1} yd3 above it and {fill:.1} below, at {} ft (the current app {:.1} and {:.1})", a.whole.int_cell, rec.cut_yd3, rec.fill_yd3), same(cut, rec.cut_yd3) && same(fill, rec.fill_yd3));
            match l {
                None => line("nothing to draw: no layer".into(), a.whole.n_changed == 0 && !cat.layers.iter().any(|d| d.id.ends_with(id))),
                Some(l) => {
                    let d = cat.layers.iter().find(|d| d.id == l.decl.id);
                    let ends = l.decl.values.as_ref().map_or(0.0, |v| v.hi);
                    line(format!("{}: drawn at {} ft to ±{ends} ft, off at first open, and says it is a check", l.decl.id, a.whole.cell), d.is_some_and(|d| !d.on && d.provenance.as_deref() == Some(apart_said(a).as_str()) && d.sub.as_deref() == Some(CHECKS)) && apart_said(a).contains("not a design"));
                }
            }
        }
        Ok(ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(lo: f64, hi: f64, dz: Vec<f32>, nx: usize, ny: usize) -> IsopachResult {
        IsopachResult { dz, nx, ny, cell: 2.0, x0: 100.0, y0: 200.0, step: 2, int_cell: 1.0, cut_ft3: 0.0, fill_ft3: 0.0, n: 0, n_changed: 0, n_edge: 0, changed_box: None, lo, hi }
    }

    #[test]
    fn the_scale_is_even_either_side_of_no_change() {
        let r = result(-1.012, 0.0, vec![f32::NAN, -1.0, -0.05, 0.5, f32::NAN, -1.012], 3, 2);
        let v = scale(&r);
        assert_eq!((v.lo, v.hi), (-1.2, 1.2));
        assert!(v.check().is_ok());
        // a node is the middle of its cell
        assert_eq!(v.rect, [99.0, 199.0, 105.0, 203.0]);
        // the north row first; no change is nothing
        let s = steps(&r, &v);
        assert_eq!((s[1], s[0] != 0, s[2] != 0), (0, true, true));
        assert_eq!(s[3], 0);
        // cut is red and fill is blue, fainter towards none
        let c = v.colours();
        let (deep, slight, up) = (c[v.step_of(-1.0) as usize], c[v.step_of(-0.05) as usize], c[v.step_of(0.5) as usize]);
        assert!(deep[0] > 200 && deep[2] < 100 && deep[3] > slight[3] && slight[0] > 200, "{deep:?} {slight:?}");
        assert!(up[2] > 200 && up[0] < 100, "{up:?}");
        // and a step is the difference again, to half a step
        let back = v.value_of(v.step_of(-1.0)).unwrap();
        assert!((back + 1.0).abs() <= 2.4 / 254.0 / 2.0 + 1e-12);
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!((thousands(7556.08), thousands(203975.0), thousands(12.0), thousands(-1234.4)), ("7,556".into(), "203,975".into(), "12".into(), "-1,234".into()));
    }
}
