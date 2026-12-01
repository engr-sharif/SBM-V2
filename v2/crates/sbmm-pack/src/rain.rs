//! The design storm, worked out when the pack is built (js/runoff.js).
//!
//! The drainage map says where the water goes; this says how much, in a design
//! storm, over that map's own catchments. In the current app it is a dialog
//! and a run of three kernels in the browser; the builder has the same
//! rasters and the same kernels, so the pack ships:
//!
//! * `framework/cover` — the land cover the curve numbers are read off, as a
//!   grid of KINDS (`catalog::Values` with names): what the ground is at each
//!   place, and the curve number that goes with it;
//! * `a/runoff` — every storm the current app's dialog offers, run: per storm
//!   the site and each catchment (area, composite CN, runoff depth and volume,
//!   time of concentration and its segments, the Rational peak under its area
//!   limit, the unit-hydrograph peak and the hydrograph), each named pond
//!   routed through its own stage table, and the volume split over "where the
//!   water goes";
//! * `a/runoff_setup` — what those storms were run over, so the worker can run
//!   a storm the pack did not bake (`sbmm_compute::rainfall`, where the runs
//!   themselves live: the pack and the worker run one piece of code).
//!
//! The jobs are the app's own, built the way `js/runoff.js` builds them: the
//! drainage map's label rasters as it decimates them, its areas (full
//! resolution), its longest flow paths lifted onto the ground, a straight
//! path of the map's own length for a first-capture catchment, the D8
//! accumulation raster for TR-55's channel test, NRCS Type IA, the settings'
//! defaults. A pond's stage table is the overtopping analysis of EA's own
//! water polygon, with the August-2026 survey where it applies.
//!
//! Every number rests on rulings the card prints: the rainfall depths
//! (provisional until the Atlas 14 export replaces them), the soil group of
//! each kind of cover, the cover map itself.

use crate::accum::Flow;
use crate::drainage::{Names, Run};
use crate::layers::{class, col, Layer, J};
use crate::R;
use sbmm_core::catalog::{Catalog, Stop, Values};
use sbmm_kernels::drainage::SinkKind;
use sbmm_compute::rainfall::{self, n, Ask, Ran};
use sbmm_kernels::network::Network;
use sbmm_kernels::overtop::{self, AnalyseOptions, Seed, SurveyFacts};
use sbmm_kernels::runoff::{Distribution, RunoffCatchment, StageRow};
use sbmm_kernels::{elev_of, point_in_poly};
use serde_json::{json, Value};
use std::path::Path;
use std::time::Instant;

pub const COVER: &str = "framework/cover";
/// The cover's grid in the pack.
pub const COVER_GRID: &str = "r/cover";
/// The storms, run.
pub const CHUNK: &str = "a/runoff";
pub const SUB: &str = "Design storm";

const SQFT_PER_AC: f64 = 43560.0;
/// js/runoff.js `storms`: the return periods offered at 24 hours, and the one-hour storm "for the pipes".
const ARI_24H: [u32; 4] = [2, 10, 25, 100];
const ARI_1H: u32 = 25;
/// js/runoff.js `defaults`: the storm the dialog opens on, and the distribution.
const DEFAULT_STORM: &str = "25:24";
const DIST: &str = rainfall::DIST;
/// js/runoff.js `routeAll`: a pond is routed when EA names its water and it holds this much, the six biggest catchments first.
const ROUTE_MIN_FT2: f64 = 20000.0;
const ROUTE_MOST: usize = 6;
use rainfall::SERIES_POINTS;
const COVER_OPACITY: f32 = 0.6;

// ------------------------------------------------------------ the cover

/// `data/cover.json` and `data/cover.png`, read: the kinds of cover and what every 2-ft cell is.
pub struct Cover {
    pub classes: Vec<CoverKind>,
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub w: usize,
    pub h: usize,
    /// A class id a cell, row-major, the SOUTH row first (as the kernel reads it).
    pub data: Vec<u8>,
    pub hsg_rule: String,
    /// The areas the cover's own builder recorded, by class key.
    pub recorded_ft2: Vec<(String, f64)>,
}

pub struct CoverKind {
    pub id: usize,
    pub key: String,
    pub name: String,
    pub rgb: [u8; 3],
    pub cn_c: Option<f64>,
    pub cn_d: Option<f64>,
    pub hsg: Option<String>,
    pub c: Option<f64>,
    pub n_sheet: Option<f64>,
    pub paved: bool,
}

impl CoverKind {
    /// The curve number that goes with the kind: its own soil group's.
    pub fn cn(&self) -> Option<f64> {
        if self.hsg.as_deref() == Some("D") { self.cn_d } else { self.cn_c }
    }
}

impl Cover {
    pub fn read(repo: &Path) -> R<Option<Cover>> {
        let Some(meta) = crate::layers::read(repo, "data/cover.json")? else { return Ok(None) };
        let Ok(bytes) = std::fs::read(repo.join("data").join(meta.get("png").s().unwrap_or("cover.png"))) else { return Ok(None) };
        let g = meta.get("grid");
        let (Some(x0), Some(y0), Some(cell), Some(w), Some(h)) = (g.get("x0").f(), g.get("y0").f(), g.get("cell").f(), g.get("w").f(), g.get("h").f()) else { return Err("data/cover.json: no grid".into()) };
        let (w, h) = (w as usize, h as usize);
        let classes: Vec<CoverKind> = meta
            .get("classes")
            .arr()
            .iter()
            .map(|c| CoverKind {
                id: c.get("id").f().unwrap_or(0.0) as usize,
                key: c.get("key").s().unwrap_or("").into(),
                name: c.get("name").s().unwrap_or("").into(),
                rgb: [0, 1, 2].map(|k| c.get("rgb").at(k).f().unwrap_or(0.0) as u8),
                cn_c: c.get("cn").get("C").f(),
                cn_d: c.get("cn").get("D").f(),
                hsg: c.get("hsg").s().map(|s| s.to_string()),
                c: c.get("c").f(),
                n_sheet: c.get("n_sheet").f(),
                paved: c.get("paved").f().unwrap_or(0.0) != 0.0,
            })
            .collect();
        if meta.get("row0").s() != Some("north") {
            return Err("data/cover.json: the picture's first row is not said to be the north one".into());
        }
        // the picture's colours ARE the classes: a colour that is none of them is no cover
        let mut rd = {
            let mut dec = png::Decoder::new(&bytes[..]);
            dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            dec.read_info().map_err(|e| format!("data/cover.png: {e}"))?
        };
        let mut buf = vec![0u8; rd.output_buffer_size()];
        let info = rd.next_frame(&mut buf).map_err(|e| format!("data/cover.png: {e}"))?;
        let ch = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            c => return Err(format!("data/cover.png: expected RGB, got {c:?}")),
        };
        if (info.width as usize, info.height as usize) != (w, h) {
            return Err(format!("data/cover.png is {} x {} and data/cover.json says {w} x {h}", info.width, info.height));
        }
        let mut data = vec![0u8; w * h];
        let (mut last, mut last_id) = ([0u8; 3], 0u8);
        for r in 0..h {
            let line = &buf[r * info.line_size..r * info.line_size + w * ch];
            let dst = (h - 1 - r) * w;
            for (i, px) in line.chunks_exact(ch).enumerate() {
                let rgb = [px[0], px[1], px[2]];
                if rgb != last {
                    last = rgb;
                    last_id = classes.iter().find(|c| c.rgb == rgb).map_or(0, |c| c.id as u8);
                }
                data[dst + i] = last_id;
            }
        }
        let recorded_ft2 = meta.get("areas_ft2").entries().iter().filter_map(|(k, v)| Some((k.clone(), v.f()?))).collect();
        Ok(Some(Cover { classes, x0, y0, cell, w, h, data, hsg_rule: meta.get("hsg_rule").s().unwrap_or("").into(), recorded_ft2 }))
    }

    /// The kinds a place can be (every class but "outside the surveyed ground"), in the cover's own order.
    fn kinds(&self) -> Vec<&CoverKind> {
        self.classes.iter().filter(|c| c.id > 0).collect()
    }

    /// The layer's declaration: a grid of kinds at twice the cover's cell.
    pub fn scale(&self) -> Values {
        let kinds = self.kinds();
        let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        let (x, y) = (self.x0 - self.cell * 0.5, self.y0 - self.cell * 0.5);
        // (an odd last row or column is folded into its neighbour by the halving, so the grid still spans the whole cover)
        Values {
            chunk: COVER_GRID.into(),
            rect: [x, y, x + self.w as f64 * self.cell, y + self.h as f64 * self.cell],
            size: [(self.w / 2).max(1) as u32, (self.h / 2).max(1) as u32],
            lo: 1.0,
            hi: kinds.len() as f64,
            log: false,
            unit: String::new(),
            stops: kinds.iter().enumerate().map(|(k, c)| Stop { at: (k + 1) as f64, color: hex(c.rgb) }).collect(),
            names: kinds.iter().map(|c| said(c)).collect(),
            least: false,
        }
    }

    /// The grid the layer ships: the cover's cells, the north row first, at
    /// half the size (`Values::halve_kinds`: the kind most of the four are; a
    /// road or a roof wins a tie over the grass beside it). 2 ft is what the
    /// storm is worked out on; 4 ft is what a view can show without a
    /// texture four times the size.
    pub fn steps(&self) -> Vec<u8> {
        let kinds = self.kinds();
        let step_of: Vec<u8> = (0..=255usize).map(|id| kinds.iter().position(|c| c.id == id).map_or(0, |k| (k + 1) as u8)).collect();
        let mut north = vec![0u8; self.w * self.h];
        for j in 0..self.h {
            let src = (self.h - 1 - j) * self.w;
            for i in 0..self.w {
                north[j * self.w + i] = step_of[self.data[src + i] as usize];
            }
        }
        Values::halve_kinds(&north, self.w, self.h).0
    }

    /// Acres of each kind, counted off the 2-ft cells.
    fn acres(&self) -> Vec<f64> {
        let mut n = vec![0u64; 256];
        for v in &self.data {
            n[*v as usize] += 1;
        }
        self.kinds().iter().map(|c| n[c.id] as f64 * self.cell * self.cell / SQFT_PER_AC).collect()
    }
}

/// A kind of cover as the legend and the pointer say it.
fn said(c: &CoverKind) -> String {
    match c.cn() {
        Some(cn) => format!("{} · CN {}", c.name, crate::layers::js_num(cn)),
        None => c.name.clone(),
    }
}

/// The cover's layer.
pub fn cover_layer(cover: &Cover) -> Layer {
    let v = cover.scale();
    let classes = cover.kinds().iter().map(|c| class(&said(c), None, Some(col(&format!("#{:02X}{:02X}{:02X}", c.rgb[0], c.rgb[1], c.rgb[2]), 1.0)), None)).collect();
    let mut l = Layer::new(
        COVER,
        Some(SUB),
        "Land cover (curve numbers)",
        false,
        classes,
        Some(format!(
            "What the ground is, for the design storm's curve numbers: grass by default, then bare ground from the photograph, woods from the canopy model, mine waste (the decision units, the piles, EA's repository and staging areas), gravel and paved roads, roofs, open water. Soil group: {}. Worked out on {}-ft cells; shown at {} ft.",
            cover.hsg_rule,
            crate::layers::js_num(cover.cell),
            crate::layers::js_num(cover.cell * 2.0)
        )),
    );
    l.picture = Some(v.encode(&cover.steps()));
    l.decl.values = Some(v);
    l.decl.opacity = Some(COVER_OPACITY);
    l
}

/// What the August-2026 survey measured at the impoundment, from its dataset in the source.
pub fn facts(repo: &Path) -> Option<SurveyFacts> {
    let d: Value = serde_json::from_str(&std::fs::read_to_string(repo.join("data/datasets/ds_survey_2026.json")).ok()?).ok()?;
    sbmm_compute::storm::facts_from_dataset(&d)
}

// ------------------------------------------------------------ the rainfall

/// `data/rainfall.json`, as far as the storms need it.
pub struct Rain {
    pub provisional: bool,
    pub source: String,
    /// The depths and the distributions, as a storm reads them.
    pub r: rainfall::Rainfall,
    dist_name: String,
}

impl Rain {
    pub fn read(repo: &Path) -> R<Option<Rain>> {
        let Some(d) = crate::layers::read(repo, "data/rainfall.json")? else { return Ok(None) };
        let mut table = Vec::new();
        let durations: Vec<String> = d.get("durations").arr().iter().filter_map(|k| k.s().map(|s| s.to_string())).collect();
        for k in &durations {
            let row = d.get("table").get(k);
            let Some(hours) = row.get("hours").f() else { continue };
            table.push((hours, row.get("depths").entries().iter().filter_map(|(a, v)| Some((a.parse().ok()?, v.f()?))).collect()));
        }
        // every distribution the dialog offers (a storm the pack bakes is run on IA; the worker's on any of them)
        let mut dists = Vec::new();
        for (key, dd) in d.get("distributions").entries() {
            let nums = |k: &str| -> Vec<f64> { dd.get(k).arr().iter().filter_map(|v| v.f()).collect() };
            if let Some(x) = Some(Distribution { t_h: nums("t_h"), f: nums("f") }).filter(|x| x.t_h.len() >= 2 && x.t_h.len() == x.f.len()) {
                dists.push((key.clone(), x));
            }
        }
        let dd = d.get("distributions").get(DIST);
        Ok(Some(Rain { provisional: d.get("provisional").truthy(), source: d.get("source").s().unwrap_or("").into(), r: rainfall::Rainfall { table, dists }, dist_name: dd.get("name").s().unwrap_or(DIST).into() }))
    }

    fn depth(&self, ari: u32, hours: f64) -> Option<f64> {
        self.r.depth(ari, hours)
    }

    /// js/runoff.js `storms`: each under the dialog's defaults.
    pub fn storms(&self) -> Vec<Ask> {
        let mut out: Vec<Ask> = ARI_24H.iter().filter_map(|&ari| Some(Ask::offered(format!("{ari}:24"), format!("{ari}-year, 24-hour"), ari, 24.0, self.depth(ari, 24.0)?))).collect();
        if let Some(p) = self.depth(ARI_1H, 1.0) {
            out.push(Ask::offered(format!("{ARI_1H}:1"), format!("{ARI_1H}-year, 1-hour (the pipes)"), ARI_1H, 1.0, p));
        }
        out
    }
}

// ------------------------------------------------------------ the catchments

/// What the builder has in hand when the storms are run.
pub struct Site<'a> {
    /// The survey's grids as the kernels read them, finest first.
    pub stack: &'a [sbmm_kernels::Grid],
    pub net: Option<&'a Network>,
    pub facts: Option<SurveyFacts>,
    pub gis: Option<&'a J>,
    /// The drainage map (outfalls merged), and the same with each discharge pipe its own outlet.
    pub m: &'a Run,
    pub s: &'a Run,
    pub names: &'a Names<'a>,
    pub flow: &'a Flow,
}

/// A first-capture catchment as js/runoff.js lists it, with the pond it is (for the routing).
struct First {
    cat: RunoffCatchment,
    pond: Option<usize>,
    /// The link it leaves through.
    via: Option<usize>,
}

/// js/runoff.js `liftPath`: a flow path with the ground's elevation at each point; a point off the ground is left out.
fn lift(stack: &[sbmm_kernels::Grid], path: &[[f64; 2]]) -> Vec<[f64; 3]> {
    path.iter().filter_map(|p| Some([p[0], p[1], Some(elev_of(stack, p[0], p[1])).filter(|z| !z.is_nan())?])).collect()
}

/// js/runoff.js `synthPath`: a first-capture catchment has a longest flow
/// LENGTH and no polyline, so the kernel is handed a straight line into the
/// pond of exactly that length, carrying the real fall from the catchment's
/// farthest outline vertex.
fn synth(stack: &[sbmm_kernels::Grid], rings: &[Vec<[f64; 2]>], longest_ft: f64, entry: [f64; 2]) -> Vec<[f64; 3]> {
    let (mut far, mut fd) = (None, -1.0);
    for p in rings.iter().flatten() {
        let d = (p[0] - entry[0]).hypot(p[1] - entry[1]);
        if d > fd {
            (fd, far) = (d, Some(*p));
        }
    }
    let Some(far) = far.filter(|_| longest_ft > 0.0) else { return Vec::new() };
    let (zf, ze) = (elev_of(stack, far[0], far[1]), elev_of(stack, entry[0], entry[1]));
    if zf.is_nan() || ze.is_nan() {
        return Vec::new();
    }
    let k = if fd != 0.0 { fd } else { 1.0 };
    let (dx, dy) = ((entry[0] - far[0]) / k, (entry[1] - far[1]) / k);
    vec![[entry[0] - dx * longest_ft, entry[1] - dy * longest_ft, zf], [entry[0], entry[1], ze]]
}

fn outlets(site: &Site) -> Vec<RunoffCatchment> {
    let m = site.m;
    let a2 = m.cell * m.cell;
    m.r.sinks
        .iter()
        .filter(|s| s.cells > 0)
        .map(|s| RunoffCatchment { label: s.label as i64, name: Some(site.names.sink(m, s)), kind: Some(kind_word(s.kind).into()), area_ft2: Some(s.cells as f64 * a2), path: lift(site.stack, &s.path) })
        .collect()
}

fn kind_word(k: SinkKind) -> &'static str {
    match k {
        SinkKind::Lake => "lake",
        SinkKind::Outfall => "outfall",
        SinkKind::Off => "off",
        SinkKind::Pond => "pond",
        SinkKind::Loop => "loop",
        SinkKind::Flat => "flat",
    }
}

fn firsts(site: &Site) -> Vec<First> {
    let m = site.m;
    let a2 = m.cell * m.cell;
    let mut out = Vec::new();
    for (k, p) in m.r.ponds.iter().enumerate() {
        if p.contributing_cells <= 0 {
            continue;
        }
        out.push(First {
            cat: RunoffCatchment { label: p.label as i64, name: Some(site.names.pond(p.entry)), kind: Some("pond".into()), area_ft2: Some(p.contributing_cells as f64 * a2), path: synth(site.stack, &p.contributing_rings, p.longest_ft, p.entry) },
            pond: Some(k),
            via: p.via.and_then(|v| m.links.get(v).copied()),
        });
    }
    for q in &m.r.inlets {
        let (Some(c), Some(&l)) = (m.cds.get(q.conduit), m.links.get(q.conduit)) else { continue };
        if q.cells <= 0 {
            continue;
        }
        out.push(First { cat: RunoffCatchment { label: q.label as i64, name: Some(site.names.inlet(l)), kind: Some("inlet".into()), area_ft2: Some(q.cells as f64 * a2), path: synth(site.stack, &q.rings, q.longest_ft, [c.ix, c.iy]) }, pond: None, via: Some(l) });
    }
    out
}

/// The accumulation raster as js/accum.js `rasterSpec` hands it over: the
/// greatest value in each block of about a million and a half cells' worth —
/// twice the cell the pack's own raster is kept at, so each cell here is the
/// greatest of four there (the greatest of greatests: the same number).
fn accum_for_storm(f: &Flow, m: &Run) -> (Vec<f32>, usize, usize, f64) {
    let r = &f.r;
    let want = m.r.stride.max(1);
    assert!(want % r.stride == 0, "the drainage map's decimation is a multiple of the accumulation raster's");
    let k = want / r.stride;
    let (w, h) = (r.dw.div_ceil(k), r.dh.div_ceil(k));
    let mut out = vec![0f32; w * h];
    for j in 0..r.dh {
        for i in 0..r.dw {
            let v = r.acc[j * r.dw + i];
            let o = &mut out[(j / k) * w + i / k];
            if v > *o {
                *o = v;
            }
        }
    }
    (out, w, h, r.cell * want as f64)
}

// ------------------------------------------------------------ the runs

/// What the storms are run over (`rainfall::Setup`), and what the builder
/// keeps beside it for its log and its checks.
struct Setup {
    cover: Cover,
    rain: Rain,
    set: rainfall::Setup,
    secs_tables: f64,
}

/// A pond to route, before it is a `rainfall::Routed`: which first-capture catchment it is, and its conduit.
struct Routed {
    first: usize,
    name: String,
    stage: Vec<StageRow>,
    rim: f64,
    weir_len: f64,
    conduit: Option<(f64, String)>,
    down: Option<usize>,
}

/// js/runoff.js `waterRingFor`: EA's named water polygon whose middle is on the pond, else the one round the pond's entry.
fn water_ring(gis: Option<&J>, rings: &[Vec<[f64; 2]>], entry: [f64; 2]) -> Option<(String, Vec<[f64; 2]>)> {
    let named: Vec<(String, Vec<[f64; 2]>)> = gis?
        .get("features")
        .arr()
        .iter()
        .filter_map(|f| {
            let p = f.get("properties");
            let name = p.get("name").s().filter(|n| !n.is_empty() && *n != "Unnamed Water Feature")?;
            if p.get("layer").s() != Some("water") || f.get("geometry").get("type").s() != Some("Polygon") {
                return None;
            }
            Some((name.to_string(), crate::layers::path(f.get("geometry").get("coordinates").at(0))))
        })
        .collect();
    let mid = |r: &[[f64; 2]]| { let n = r.len().max(1) as f64; [r.iter().map(|p| p[0]).sum::<f64>() / n, r.iter().map(|p| p[1]).sum::<f64>() / n] };
    named.iter().find(|(_, ring)| { let c = mid(ring); rings.iter().any(|r| point_in_poly(c[0], c[1], r)) }).or_else(|| named.iter().find(|(_, ring)| point_in_poly(entry[0], entry[1], ring))).cloned()
}

fn setup(repo: &Path, site: &Site) -> R<Option<Setup>> {
    let (Some(cover), Some(rain)) = (Cover::read(repo)?, Rain::read(repo)?) else { return Ok(None) };
    let (m, s) = (site.m, site.s);
    let firsts = firsts(site);
    // which ponds are routed does not turn on the storm: a catchment's area is the map's own
    let a2 = m.cell * m.cell;
    let mut wanted: Vec<(usize, String, Vec<[f64; 2]>)> = firsts
        .iter()
        .enumerate()
        .filter_map(|(k, f)| {
            let p = &m.r.ponds[f.pond?];
            if p.cells as f64 * a2 <= ROUTE_MIN_FT2 {
                return None;
            }
            let (name, ring) = water_ring(site.gis, &p.rings, p.entry)?;
            Some((k, name, ring))
        })
        .collect();
    wanted.sort_by(|a, b| firsts[b.0].cat.area_ft2.partial_cmp(&firsts[a.0].cat.area_ft2).unwrap_or(std::cmp::Ordering::Equal));
    wanted.truncate(ROUTE_MOST);
    let t = Instant::now();
    let opts = AnalyseOptions { network: site.net, storm: true, broken: Vec::new(), survey: site.facts.clone() };
    let mut routed = Vec::new();
    for (k, name, ring) in wanted {
        // js/water.js `stageTable`: the overtopping analysis of the water's own outline
        let Some(a) = overtop::analyse(site.stack, &Seed::Ring(ring), &opts) else { continue };
        let r = &a.result;
        let Some(primary) = r.primary.as_ref().filter(|_| !r.stage.is_empty()) else { continue };
        let conduit = r.conduit_spill.as_ref().map(|c| (if c.stage_level.is_finite() { c.stage_level } else { c.level }, c.id.clone()));
        routed.push(Routed {
            first: k,
            name,
            stage: r.stage.iter().map(|x| StageRow { level: x.level, area_ft2: x.area_ft2, storage_ft3: x.storage_ft3 }).collect(),
            rim: primary.level,
            weir_len: r.clusters.first().map_or(r.cell, |c| r.cell.max(c.cells as f64 * r.cell)),
            conduit,
            down: None,
        });
    }
    // the chain: a pond whose conduit discharges on another routed pond is upstream of it
    for k in 0..routed.len() {
        let to = firsts[routed[k].first].via.zip(site.net).and_then(|(l, n)| n.nodes.get(n.links[l].to));
        routed[k].down = to.and_then(|to| (0..routed.len()).find(|&q| q != k && firsts[routed[q].first].pond.is_some_and(|p| m.r.ponds[p].rings.iter().any(|r| point_in_poly(to.x, to.y, r)))));
    }
    // where the water goes: an outlet of the merged map is one class, or — the storm outfall — two, by their areas
    let (wcs, _) = crate::drainage::ww_classes(s, site.names);
    let cells: Vec<f64> = wcs.iter().map(|c| c.cells as f64).collect();
    let piped = (cells[1] + cells[2]).max(1.0);
    let goes = m
        .r
        .sinks
        .iter()
        .filter_map(|x| {
            Some((x.label as i64, match x.kind {
                SinkKind::Lake => vec![(0, 1.0)],
                SinkKind::Off => vec![(3, 1.0)],
                SinkKind::Outfall => vec![(1, cells[1] / piped), (2, cells[2] / piped)],
                _ => return None,
            }))
        })
        .collect();
    let goes_ac = cells.iter().map(|c| c * s.cell * s.cell / SQFT_PER_AC).collect();
    // the conduit a pond leaves through, as the network labels it
    let routed = routed
        .into_iter()
        .map(|p| rainfall::Routed {
            conduit_label: p.conduit.as_ref().map(|c| site.net.and_then(|net| net.links.iter().find(|l| l.id == c.1)).map_or(c.1.clone(), |l| l.label.clone())),
            first: p.first,
            name: p.name,
            stage: p.stage,
            rim: p.rim,
            weir_len: p.weir_len,
            conduit: p.conduit,
            down: p.down,
        })
        .collect();
    let (acc, aw, ah, acell) = accum_for_storm(site.flow, m);
    let set = rainfall::Setup {
        labels: rainfall::Labels { x0: m.r.x0, y0: m.r.y0, cell: m.d_cell(), w: m.r.dw, h: m.r.dh, labels: m.r.labels.clone(), first: m.r.first.clone() },
        cover: rainfall::CoverGrid {
            x0: cover.x0,
            y0: cover.y0,
            cell: cover.cell,
            w: cover.w,
            h: cover.h,
            data: cover.data.clone(),
            kinds: cover.classes.iter().map(|k| rainfall::CoverKind { id: k.id, key: k.key.clone(), cn_c: k.cn_c, cn_d: k.cn_d, hsg: k.hsg.clone(), c: k.c, n_sheet: k.n_sheet, paved: k.paved }).collect(),
        },
        acc: rainfall::Accum { data: acc, w: aw, h: ah, cell: acell },
        rain: rain.r.clone(),
        outlets: outlets(site),
        firsts: firsts.into_iter().map(|f| f.cat).collect(),
        routed,
        goes,
        goes_ac,
        goes_classes: crate::drainage::CLASSES.iter().map(|c| (c.0.to_string(), c.1.to_string())).collect(),
        ids: m.r.sinks.iter().map(|x| (x.label as i64, crate::drainage::sink_id(m, site.net, x))).collect(),
    };
    Ok(Some(Setup { cover, rain, set, secs_tables: t.elapsed().as_secs_f64() }))
}

/// What was built: the cover's layer (carrying the storms' chunk), and the runs it came from.
pub struct Built {
    pub layer: Layer,
    pub bytes: Vec<u8>,
    /// The setup's chunk.
    pub setup_bytes: Vec<u8>,
    setup: Setup,
    ran: Vec<Ran>,
    pub secs: f64,
}

pub fn build(repo: &Path, site: &Site) -> R<Option<Built>> {
    let t = Instant::now();
    let Some(set) = setup(repo, site)? else { return Ok(None) };
    let ran: Vec<Ran> = set.rain.storms().iter().map(|st| rainfall::run(&set.set, st)).collect();
    let acres = set.cover.acres();
    let a0 = ran.first().map(|r| &r.a.assumptions);
    let doc = json!({
        "provisional": set.rain.provisional,
        "source": set.rain.source,
        "distribution": set.rain.dist_name,
        "default": DEFAULT_STORM,
        "drains": site.net.is_some(),
        "grid_ft": site.m.cell, "labels_ft": site.m.d_cell(),
        "assumptions": {
            "p2_24_in": set.rain.depth(2, 24.0), "hsg_rule": set.cover.hsg_rule,
            "sheet_max_ft": a0.map(|a| a.sheet_max_ft), "channel_start_ac": a0.map(|a| a.channel_start_ac), "channel_n": a0.map(|a| a.channel_n), "channel_r_ft": a0.map(|a| a.channel_r_ft),
            "min_tc_min": a0.map(|a| a.min_tc_min), "rational_max_ac": a0.map(|a| a.rational_max_ac), "upstream_area": a0.map(|a| a.upstream_area.as_str()),
        },
        "cover": set.cover.kinds().iter().zip(&acres).map(|(c, ac)| json!({ "key": c.key, "name": c.name, "acres": n(*ac, 2), "cn": c.cn(), "hsg": c.hsg, "c": c.c })).collect::<Vec<_>>(),
        "storms": ran.iter().map(|r| rainfall::storm_json(&set.set, r)).collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    let setup_bytes = set.set.encode();
    let mut layer = cover_layer(&set.cover);
    layer.more.push((CHUNK.into(), bytes.clone()));
    layer.more.push((rainfall::SETUP.into(), setup_bytes.clone()));
    Ok(Some(Built { layer, bytes, setup_bytes, setup: set, ran, secs: t.elapsed().as_secs_f64() }))
}

impl Built {
    /// One line of what the storms found, for the builder's log.
    pub fn said(&self) -> String {
        let d = self.ran.iter().find(|r| r.st.id == DEFAULT_STORM).or(self.ran.first());
        let Some(d) = d else { return "no storm in the rainfall table".into() };
        let t = &d.a.totals;
        let ponds: Vec<String> = d.ponds.iter().map(|(k, r, ..)| format!("{} {:.2} to {:.2} ft{}", self.setup.set.routed[*k].name, r.stage0, r.peak_level, if r.overtops { " OVER THE RIM" } else if r.through_conduit { " (out through its conduit)" } else { "" })).collect();
        format!(
            "{} storms run over {} outlets and {} first captures; {}: {} in, {:.2} ac at CN {:.1}, {:.2} ac-ft, peak {:.1} cfs; ponds routed: {}; cover {} x {} kinds at {} ft, {} bytes; the setup {} bytes; {:.1} s ({:.1} s of it the ponds' stage tables)",
            self.ran.len(), self.setup.set.outlets.len(), self.setup.set.firsts.len(), d.st.name, d.st.p_in, t.area_ac, t.cn, t.volume_acft, t.q_peak_cfs,
            if ponds.is_empty() { "none".into() } else { ponds.join("; ") },
            self.layer.decl.values.as_ref().map_or(0, |v| v.size[0]), self.layer.decl.values.as_ref().map_or(0, |v| v.size[1]), self.setup.cover.cell * 2.0, self.layer.picture.as_ref().map_or(0, |b| b.len()), self.setup_bytes.len(), self.secs, self.setup.secs_tables,
        )
    }

    /// Is this grid the cover's, as made again?
    pub fn valued(&self, v: &Values, bytes: &[u8]) -> bool {
        self.layer.decl.values.as_ref() == Some(v) && self.layer.picture.as_deref() == Some(bytes)
    }

    /// Read the layer and the storms back from the pack and check them
    /// against this second run and the numbers the current app's harness
    /// records (test/kernels.mjs `RUNOFF_REC` and its §12.5, §12.6).
    pub fn check(&self, file: &dyn Fn(&str) -> R<Vec<u8>>, cat: &Catalog) -> R<bool> {
        let mut ok = true;
        println!("\ndesign storm: the cover and the storms read back from the pack, against the jobs run again ({:.1} s) and the recorded numbers", self.secs);
        let mut line = |what: String, pass: bool| {
            println!("  {:<92} {}", what, if pass { "ok" } else { "FAIL" });
            ok &= pass;
        };
        let Some(d) = cat.layers.iter().find(|l| l.id == COVER) else {
            line(format!("{COVER} is not in the catalog"), false);
            return Ok(false);
        };
        line(format!("{COVER}: off at first open, under {SUB:?}, a kind a class"), !d.on && d.sub.as_deref() == Some(SUB) && d.values.as_ref().is_some_and(|v| v.kinds() && v.names.len() == d.classes.len() && v.names.iter().zip(&d.classes).all(|(a, b)| *a == b.name)));
        let cover = &self.setup.cover;
        if let Some(v) = &d.values {
            let bytes = file(&v.chunk)?;
            let (size, got) = Values::decode(&bytes).map_err(|e| format!("{COVER_GRID}: {e}"))?;
            // every cell of the grid against the 2-ft cover it stands for: it is one of the kinds its four cells are, and the one most of them are
            let kinds = cover.kinds();
            let (mut wrong, mut strangers) = (0usize, 0usize);
            for j in 0..size[1] as usize {
                for i in 0..size[0] as usize {
                    let mut count = [0u8; 16];
                    let (j1, i1) = (if j + 1 == size[1] as usize { cover.h } else { 2 * j + 2 }, if i + 1 == size[0] as usize { cover.w } else { 2 * i + 2 });
                    for jj in 2 * j..j1 {
                        for ii in 2 * i..i1 {
                            // (the grid's first row is the north one; the cover's data is south first)
                            let id = cover.data[(cover.h - 1 - jj) * cover.w + ii] as usize;
                            count[kinds.iter().position(|c| c.id == id).map_or(0, |k| k + 1)] += 1;
                        }
                    }
                    let s = got[j * size[0] as usize + i] as usize;
                    let most = count[1..].iter().copied().max().unwrap_or(0);
                    if s == 0 {
                        wrong += (most > 0) as usize;
                    } else if count[s] == 0 {
                        strangers += 1;
                    } else if count[s] < most {
                        wrong += 1;
                    }
                }
            }
            line(format!("the grid is the cover made again, byte for byte ({} bytes): {} x {} cells, each the kind most of its 2-ft cells are ({wrong} are not, {strangers} are a kind none of theirs is)", bytes.len(), size[0], size[1]), self.valued(v, &bytes) && wrong == 0 && strangers == 0 && size == v.size);
            let e = [cover.x0 - cover.cell * 0.5, cover.y0 - cover.cell * 0.5, cover.x0 + (cover.w as f64 - 0.5) * cover.cell, cover.y0 + (cover.h as f64 - 0.5) * cover.cell];
            line(format!("it lies on the cover's own rectangle {:?}", v.rect), v.rect == e);
        }
        // the cover's areas, counted here off the picture, against what its own builder recorded
        let mut worst = 0.0f64;
        let mut cells = vec![0u64; 256];
        for v in &cover.data {
            cells[*v as usize] += 1;
        }
        for (key, rec) in &cover.recorded_ft2 {
            if let Some(c) = cover.classes.iter().find(|c| c.key == *key) {
                worst = worst.max((cells[c.id] as f64 * cover.cell * cover.cell - rec).abs());
            }
        }
        line(format!("every kind's area, counted off data/cover.png, is the area data/cover.json records ({} kinds, worst difference {worst} ft2)", cover.recorded_ft2.len()), worst == 0.0 && cover.recorded_ft2.len() == cover.classes.len());

        // ---- the storms
        let bytes = file(CHUNK)?;
        line(format!("{CHUNK} is the storms run again, byte for byte ({} bytes)", bytes.len()), bytes == self.bytes);
        // the setup the worker runs any storm over: the storms run again from it are these storms
        let sb = file(rainfall::SETUP)?;
        let back = rainfall::Setup::decode(&sb);
        let again = back.as_ref().is_ok_and(|b| {
            self.ran.iter().all(|r| {
                let mine = serde_json::to_vec(&rainfall::storm_json(&self.setup.set, r)).ok();
                let theirs = serde_json::to_vec(&rainfall::storm_json(b, &rainfall::run(b, &r.st))).ok();
                mine.is_some() && mine == theirs
            })
        });
        line(format!("{}: the storms run again from it are {CHUNK}, byte for byte ({} bytes{})", rainfall::SETUP, sb.len(), back.as_ref().err().map_or(String::new(), |e| format!("; {e}"))), sb == self.setup_bytes && again);
        let doc: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{CHUNK}: {e}"))?;
        let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
        let storms = doc["storms"].as_array().cloned().unwrap_or_default();
        let ids: Vec<&str> = storms.iter().filter_map(|s| s["id"].as_str()).collect();
        line(format!("the storms the dialog offers: {}", ids.join(", ")), ids == ["2:24", "10:24", "25:24", "100:24", "25:1"] && doc["default"] == DEFAULT_STORM);
        let Some(st) = storms.iter().find(|s| s["id"] == DEFAULT_STORM) else {
            line("the default storm is not among them".into(), false);
            return Ok(false);
        };
        let site = &st["site"];
        line(format!("{}: {} in over {:.2} ac at CN {:.1} is {:.2} ac-ft (recorded 6.4, 978.49, 82.2, 356.69)", st["name"].as_str().unwrap_or(""), f(&st["p_in"]), f(&site["area_ac"]), f(&site["cn"]), f(&site["volume_acft"])), f(&st["p_in"]) == 6.4 && (f(&site["area_ac"]) - 978.49).abs() <= 0.05 && (f(&site["cn"]) - 82.2).abs() <= 0.5 && (f(&site["volume_acft"]) - 356.69).abs() <= 1.0);
        for (id, tc, peak) in [("lake", 54.6, 438.9), ("off", 6.5, 427.7), ("outfall:storm_main_lower", 27.8, 392.7)] {
            let c = st["catchments"].as_array().and_then(|a| a.iter().find(|c| c["id"] == id));
            let (gt, gp, rat, ac) = c.map_or((f64::NAN, f64::NAN, true, 0.0), |c| (f(&c["tc_min"]), f(&c["peak_cfs"]), c["rational_cfs"].is_null(), f(&c["area_ac"])));
            line(format!("{id}: Tc {gt:.1} min, peak {gp:.1} cfs (recorded {tc}, {peak}); {ac:.2} ac is over the Rational method's limit, so no Rational peak: {rat}"), (gt - tc).abs() <= 0.5 && (gp - peak).abs() <= 5.0 && rat);
        }
        line(format!("the site's peak: {:.1} cfs (recorded 1,034.8); the channel test read the accumulation raster: {}", f(&site["peak_cfs"]), doc["assumptions"]["upstream_area"]), (f(&site["peak_cfs"]) - 1034.8).abs() <= 10.0 && doc["assumptions"]["upstream_area"].as_str().is_some_and(|s| s.contains("accum")));
        let vols: f64 = st["catchments"].as_array().map_or(0.0, |a| a.iter().map(|c| f(&c["volume_acft"])).sum());
        let goes: f64 = st["goes"].as_array().map_or(0.0, |a| a.iter().map(|c| f(&c["volume_acft"])).sum());
        let goes_ac: f64 = st["goes"].as_array().map_or(0.0, |a| a.iter().map(|c| f(&c["acres"])).sum());
        line(format!("the catchments' volumes ({vols:.2} ac-ft) and the four classes' ({goes:.2}, over {goes_ac:.2} ac) are the site's"), (vols - f(&site["volume_acft"])).abs() <= 0.05 && (goes - f(&site["volume_acft"])).abs() <= 0.1 && (goes_ac - f(&site["area_ac"])).abs() <= 0.05);
        // the ponds: none overtops in this storm; the impoundment stays under its pipes, Frog Pond leaves through its culvert
        let pond = |name: &str| st["ponds"].as_array().and_then(|a| a.iter().find(|p| p["name"].as_str().is_some_and(|n| n.contains(name)))).cloned().unwrap_or(Value::Null);
        for (name, rim, conduit, peak, through) in [("Herman", 1343.84, 1341.55, 1337.27, false), ("Frog", 1416.04, 1415.74, 1415.75, true), ("Green", 1399.14, 1394.50, 1393.11, false)] {
            let p = pond(name);
            line(format!("{name}: rim {:.2}, conduit {:.2}, peak {:.2} ft (recorded {rim}, {conduit}, {peak}); over the rim {}, out through its conduit {}; balance {:.3} %", f(&p["rim_ft"]), f(&p["conduit_ft"]), f(&p["peak_ft"]), p["overtops"], p["through_conduit"], f(&p["balance_pct"])), (f(&p["rim_ft"]) - rim).abs() <= 0.02 && (f(&p["conduit_ft"]) - conduit).abs() <= 0.02 && (f(&p["peak_ft"]) - peak).abs() <= 0.05 && p["overtops"] == false && p["through_conduit"] == through && f(&p["balance_pct"]).abs() <= 0.5);
        }
        // across the storms: more rain is more runoff, and a series is never longer than a chart needs
        let by = |id: &str, k: &str| storms.iter().find(|s| s["id"] == id).map_or(f64::NAN, |s| f(&s["site"][k]));
        let rising = by("2:24", "volume_acft") < by("10:24", "volume_acft") && by("10:24", "volume_acft") < by("25:24", "volume_acft") && by("25:24", "volume_acft") < by("100:24", "volume_acft");
        let longest = storms.iter().flat_map(|s| s["catchments"].as_array().cloned().unwrap_or_default()).map(|c| c["q"].as_array().map_or(0, |q| q.len())).max().unwrap_or(0);
        line(format!("the 2-, 10-, 25- and 100-year storms run off {:.1}, {:.1}, {:.1} and {:.1} ac-ft; no series longer than {longest} points", by("2:24", "volume_acft"), by("10:24", "volume_acft"), by("25:24", "volume_acft"), by("100:24", "volume_acft")), rising && longest <= SERIES_POINTS && longest > 100);
        // a thinned series keeps its peak
        let kept = self.ran.iter().all(|r| {
            let s = storms.iter().find(|s| s["id"] == r.st.id.as_str());
            r.a.catchments.iter().all(|c| {
                let top = c.hydro.q.iter().cloned().fold(0.0, f64::max);
                s.and_then(|s| s["catchments"].as_array()).and_then(|a| a.iter().find(|x| x["name"] == c.name.as_str())).and_then(|x| x["q"].as_array()).is_some_and(|q| (q.iter().map(f).fold(0.0, f64::max) - top).abs() <= 0.051)
            })
        });
        line("every hydrograph shipped peaks where the kernel's own does, to the tenth it is printed to".into(), kept);
        Ok(ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_capture_gets_a_straight_path_of_the_maps_own_length_with_the_real_fall() {
        // a plane falling to the east, 1 ft in 10
        let g = sbmm_kernels::Grid { x0: 0.0, y0: 0.0, cell: 10.0, w: 30, h: 30, i0: 0, j0: 0, sw: 30, sh: 30, z: (0..900).map(|k| 100.0 - (k % 30) as f32).collect() };
        let stack = [g];
        let ring = vec![vec![[50.0, 100.0], [200.0, 100.0], [200.0, 150.0], [50.0, 150.0]]];
        let p = synth(&stack, &ring, 400.0, [200.0, 100.0]);
        assert_eq!(p.len(), 2);
        // the farthest vertex is (50, 150): the path points from there to the entry, 400 ft long, ending at the entry
        let len = (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]);
        assert!((len - 400.0).abs() < 1e-9);
        assert_eq!([p[1][0], p[1][1]], [200.0, 100.0]);
        assert!((p[0][2] - 95.0).abs() < 1e-4 && (p[1][2] - 80.0).abs() < 1e-4, "{p:?}");
        // no outline, or no length: no path (the kernel then takes the least time of concentration)
        assert!(synth(&stack, &[], 400.0, [200.0, 100.0]).is_empty() && synth(&stack, &ring, 0.0, [200.0, 100.0]).is_empty());
        // a path off the ground loses the points that are off it
        assert_eq!(lift(&stack, &[[50.0, 50.0], [5000.0, 50.0], [100.0, 50.0]]).len(), 2);
    }
}
