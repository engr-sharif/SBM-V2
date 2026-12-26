//! sbmm-pack — builds the data pack the engine streams from the repo's rasters.
//!
//! `sbmm-pack <repo> [out-dir] [built-date] [--verify] [--grade-check=<prefix>]`
//!
//! Height tiles (layer `h`) are evaluated node by node from the three terrain
//! grids by THE HEIGHT RULE of `sbmm_core::pack`: the stack is
//! `[dem_abp, dem_res, dem_site]` and a node takes the value of the first grid
//! that has a lattice node exactly there with data. Image tiles (layer
//! `ortho`) are the existing JPEG pyramid passed through byte for byte. The
//! world layers `w` and `world` (public elevation and imagery around the
//! survey, on their own lattice origin) are built in `world.rs`. The read-only
//! map layers — vector chunks `v/…`, their attributes `p/…` and the `catalog`
//! that declares them — are built in `layers.rs`; the designs that come as one
//! file each (`d/…`) in `cap.rs`; the site's earlier photographs in `past.rs`.

mod accum;
mod cap;
mod columns;
mod pipes;
mod drainage;
mod isopach;
mod rain;
mod roads;
mod standing;
mod gwater;
mod tem;
mod layers;
mod past;
mod pdi;
mod pools;
mod trees;
mod wastebody;
mod wires;
mod world;

use base64::Engine;
use rayon::prelude::*;
use sbmm_core::pack::{read_bundle, tile_key, write_bundle, HeightTile, Layer, Level, Manifest, TileRef, NODES, TILE};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
/// Chunks at this level and coarser travel in the boot bundle (raised if the
/// bundle comes out over `BOOT_MAX`).
const BOOT_Z: i32 = 4;
const BOOT_MAX: usize = 3_000_000;
const DEFLATE: u8 = 8;
const HMAX_Z: i32 = 6;
/// The stack order, finest and most-exercised first.
const STACK: [&str; 3] = ["dem_abp", "dem_res", "dem_site"];

type R<T> = Result<T, String>;

// ------------------------------------------------------------------ grids

/// One terrain grid, positioned in whole feet relative to the lattice origin.
#[derive(Clone, Debug)]
pub struct Grid {
    pub name: String,
    /// South-west node, feet from the lattice origin.
    pub ox: i64,
    pub oy: i64,
    pub cell: i64,
    pub w: i64,
    pub h: i64,
    pub zmin: f64,
    pub step: f64,
    /// Raw terrain-RGB values `R*256+G`, row 0 = NORTH (as the PNG stores them).
    pub v: Vec<u16>,
}

impl Grid {
    /// The value at a lattice node `(dx, dy)` feet from the origin, if this grid
    /// has a node exactly there and it is not NoData.
    #[inline]
    pub fn at(&self, dx: i64, dy: i64) -> Option<u16> {
        let rx = dx - self.ox;
        let ry = dy - self.oy;
        if rx < 0 || ry < 0 || rx % self.cell != 0 || ry % self.cell != 0 {
            return None;
        }
        let (i, j) = (rx / self.cell, ry / self.cell);
        if i >= self.w || j >= self.h {
            return None;
        }
        let v = self.v[((self.h - 1 - j) * self.w + i) as usize];
        (v != 0).then_some(v)
    }

    /// Extent in feet from the origin: `[x0, y0, x1, y1]` (inclusive nodes).
    pub fn extent(&self) -> [i64; 4] {
        [self.ox, self.oy, self.ox + (self.w - 1) * self.cell, self.oy + (self.h - 1) * self.cell]
    }
}

/// The stack value at a node: `(value, index of the grid it came from)`, or
/// `(0, None)` when no grid has data there.
#[inline]
pub fn sample(stack: &[Grid], dx: i64, dy: i64) -> (u16, Option<usize>) {
    for (k, g) in stack.iter().enumerate() {
        if let Some(v) = g.at(dx, dy) {
            return (v, Some(k));
        }
    }
    (0, None)
}

/// A second, independent statement of the rule for the verifier: world
/// coordinates in f64, PNG row computed from the north edge.
fn sample_ref(stack: &[Grid], origin: [f64; 2], wx: f64, wy: f64) -> u16 {
    for g in stack {
        let gx0 = origin[0] + g.ox as f64;
        let gy0 = origin[1] + g.oy as f64;
        let fi = (wx - gx0) / g.cell as f64;
        let fj = (wy - gy0) / g.cell as f64;
        if fi != fi.floor() || fj != fj.floor() {
            continue;
        }
        if fi < 0.0 || fj < 0.0 || fi >= g.w as f64 || fj >= g.h as f64 {
            continue;
        }
        let row = (g.h as f64 - 1.0 - fj) as usize; // PNG row 0 = north
        let v = g.v[row * g.w as usize + fi as usize];
        if v != 0 {
            return v;
        }
    }
    0
}

fn decode_png_rgb(bytes: &[u8]) -> R<(u32, u32, Vec<u16>)> {
    let mut dec = png::Decoder::new(bytes);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut rd = dec.read_info().map_err(|e| format!("png: {e}"))?;
    let mut buf = vec![0u8; rd.output_buffer_size()];
    let info = rd.next_frame(&mut buf).map_err(|e| format!("png: {e}"))?;
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        c => return Err(format!("png: expected RGB/RGBA, got {c:?}")),
    };
    let (w, h) = (info.width, info.height);
    let mut v = Vec::with_capacity((w * h) as usize);
    for row in 0..h as usize {
        let line = &buf[row * info.line_size..row * info.line_size + w as usize * ch];
        for px in line.chunks_exact(ch) {
            v.push((px[0] as u16) << 8 | px[1] as u16);
        }
    }
    Ok((w, h, v))
}

fn num(j: &serde_json::Value, k: &str) -> R<f64> {
    j[k].as_f64().ok_or_else(|| format!("missing number '{k}'"))
}

fn load_grids(repo: &Path) -> R<(Vec<Grid>, [f64; 2])> {
    let meta = |n: &str| -> R<serde_json::Value> {
        let p = repo.join(format!("data/{n}.json"));
        serde_json::from_str(&fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?).map_err(|e| format!("{}: {e}", p.display()))
    };
    let site = meta("dem_site")?;
    let origin = [num(&site, "x0")?, num(&site, "y0")?];
    let loaded: Vec<R<Grid>> = STACK
        .par_iter()
        .map(|n| {
            let j = meta(n)?;
            let p = repo.join(format!("data/{n}.png"));
            let (w, h, v) = decode_png_rgb(&fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?)?;
            let (jw, jh) = (num(&j, "w")? as u32, num(&j, "h")? as u32);
            if (w, h) != (jw, jh) {
                return Err(format!("{n}: png is {w}x{h}, json says {jw}x{jh}"));
            }
            let whole = |f: f64, what: &str| -> R<i64> {
                if f.fract() != 0.0 {
                    Err(format!("{n}: {what} = {f} is not a whole number of feet"))
                } else {
                    Ok(f as i64)
                }
            };
            let cell = whole(num(&j, "cell")?, "cell")?;
            if cell <= 0 {
                return Err(format!("{n}: cell must be positive"));
            }
            Ok(Grid {
                name: n.to_string(),
                ox: whole(num(&j, "x0")? - origin[0], "x0 - origin")?,
                oy: whole(num(&j, "y0")? - origin[1], "y0 - origin")?,
                cell,
                w: w as i64,
                h: h as i64,
                zmin: num(&j, "zmin")?,
                step: num(&j, "step")?,
                v,
            })
        })
        .collect();
    let grids = loaded.into_iter().collect::<R<Vec<_>>>()?;
    for g in &grids[1..] {
        if g.zmin != grids[0].zmin || g.step != grids[0].step {
            return Err(format!(
                "zmin/step differ: {} has {}/{} but {} has {}/{} — the pack needs one encoding",
                g.name, g.zmin, g.step, grids[0].name, grids[0].zmin, grids[0].step
            ));
        }
    }
    Ok((grids, origin))
}

// ------------------------------------------------------------ height tiles

/// The node values of tile `(x, y)` at level `z`, plus how many came from each grid.
fn eval_tile(stack: &[Grid], z: i32, x: u32, y: u32) -> (Vec<u16>, Vec<u32>) {
    let s = 1i64 << z;
    let (bx, by) = (x as i64 * TILE as i64, y as i64 * TILE as i64);
    let mut d = vec![0u16; (NODES * NODES) as usize];
    let mut from = vec![0u32; stack.len()];
    for j in 0..NODES as i64 {
        for i in 0..NODES as i64 {
            let (v, k) = sample(stack, (bx + i) * s, (by + j) * s);
            d[(j * NODES as i64 + i) as usize] = v;
            if let Some(k) = k {
                from[k] += 1;
            }
        }
    }
    (d, from)
}

/// Candidate tiles at level `z` covering the extent of `grids`.
fn candidates(grids: &[&Grid], z: i32) -> Vec<(u32, u32)> {
    let span = (TILE as i64) << z;
    let mut out = Vec::new();
    for g in grids {
        let e = g.extent();
        // a node on a tile's south/west edge also belongs to the tile below/left
        let (x0, y0) = ((e[0] - 1).max(0) / span, (e[1] - 1).max(0) / span);
        let (x1, y1) = (e[2] / span, e[3] / span);
        for y in y0..=y1 {
            for x in x0..=x1 {
                out.push((x as u32, y as u32));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

struct Chunk {
    layer: &'static str,
    z: i32,
    x: u32,
    y: u32,
    name: String,
    bytes: Vec<u8>,
}

pub fn chunk_name(b: &[u8]) -> String {
    Sha256::digest(b).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn build_heights(stack: &[Grid]) -> (Vec<Chunk>, BTreeMap<i32, Vec<u32>>) {
    let fine: Vec<&Grid> = stack.iter().filter(|g| g.cell == 1).collect();
    let all: Vec<&Grid> = stack.iter().collect();
    let mut chunks = Vec::new();
    let mut src_counts = BTreeMap::new();
    for z in 0..=HMAX_Z {
        let cands = candidates(if z == 0 { &fine } else { &all }, z);
        let built: Vec<(Chunk, Vec<u32>)> = cands
            .par_iter()
            .filter_map(|&(x, y)| {
                let (d, from) = eval_tile(stack, z, x, y);
                // level 0 exists only over the 1-ft grids: a tile there must take
                // at least one node from a grid with a node at every foot
                if z == 0 && !stack.iter().zip(&from).any(|(g, &n)| g.cell == 1 && n > 0) {
                    return None;
                }
                let t = HeightTile::new(z, x, y, stack[0].zmin as f32, stack[0].step as f32, d);
                if t.is_empty() {
                    return None;
                }
                let bytes = t.to_bytes(DEFLATE);
                Some((Chunk { layer: "h", z, x, y, name: chunk_name(&bytes), bytes }, from))
            })
            .collect();
        let mut sc = vec![0u32; stack.len()];
        for (c, from) in built {
            for (a, b) in sc.iter_mut().zip(&from) {
                *a += b;
            }
            chunks.push(c);
        }
        src_counts.insert(z, sc);
    }
    (chunks, src_counts)
}

// ------------------------------------------------------------- old pyramid

/// The JSON object after `SBMM_TILES.index=` in `datajs/tiles/index.js`.
fn parse_index(s: &str) -> R<serde_json::Value> {
    let at = s.find("SBMM_TILES.index=").ok_or("index.js: no 'SBMM_TILES.index='")? + "SBMM_TILES.index=".len();
    let body = s[at..].trim_end().trim_end_matches(';');
    serde_json::from_str(body).map_err(|e| format!("index.js: {e}"))
}

/// The base64 payload of one old tile line, decoded: `...="data:<mime>;base64,<...>";`
pub fn parse_tile_line(s: &str, mime: &str) -> R<Vec<u8>> {
    let tag = format!("\"data:{mime};base64,");
    let a = s.find(&tag).ok_or_else(|| format!("no {mime} data URL"))? + tag.len();
    let b = s[a..].find('"').ok_or("unterminated data URL")? + a;
    B64.decode(s[a..b].trim()).map_err(|e| format!("base64: {e}"))
}

fn old_tiles(index: &serde_json::Value, layer: &str) -> R<Vec<(i32, f64, bool, i64, i64)>> {
    let lv = index["layers"][layer]["levels"].as_object().ok_or_else(|| format!("index has no layer '{layer}'"))?;
    let mut out = Vec::new();
    for (zs, l) in lv {
        let z: i32 = zs.parse().map_err(|_| format!("bad level {zs}"))?;
        let cell = l["cell"].as_f64().ok_or("level without cell")?;
        let partial = l["partial"].as_bool().unwrap_or(false);
        for t in l["tiles"].as_array().ok_or("level without tiles")? {
            out.push((z, cell, partial, t[0].as_i64().ok_or("bad tile")?, t[1].as_i64().ok_or("bad tile")?));
        }
    }
    Ok(out)
}

struct Ortho {
    chunks: Vec<Chunk>,
    levels: BTreeMap<i32, (f64, bool)>,
    skipped_negative: Vec<String>,
}

fn build_ortho(repo: &Path, index: &serde_json::Value) -> R<Ortho> {
    let list = old_tiles(index, "ortho")?;
    let mut levels = BTreeMap::new();
    for &(z, cell, partial, _, _) in &list {
        levels.insert(z, (cell, partial));
    }
    let skipped_negative: Vec<String> = list.iter().filter(|t| t.3 < 0 || t.4 < 0).map(|t| format!("ortho/{}/{}/{}", t.0, t.3, t.4)).collect();
    let res: Vec<R<Chunk>> = list
        .par_iter()
        .filter(|t| t.3 >= 0 && t.4 >= 0)
        .map(|&(z, _, _, x, y)| {
            let p = repo.join(format!("datajs/tiles/ortho_{z}_{x}_{y}.js"));
            let s = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let bytes = parse_tile_line(&s, "image/jpeg").map_err(|e| format!("{}: {e}", p.display()))?;
            Ok(Chunk { layer: "ortho", z, x: x as u32, y: y as u32, name: chunk_name(&bytes), bytes })
        })
        .collect();
    Ok(Ortho { chunks: res.into_iter().collect::<R<_>>()?, levels, skipped_negative })
}

// ------------------------------------------------------------------ output

fn write_chunk(out: &Path, name: &str, bytes: &[u8]) -> R<()> {
    let e = |e: std::io::Error| format!("write {name}: {e}");
    fs::write(out.join(format!("http/{name}.bin")), bytes).map_err(e)?;
    fs::write(out.join(format!("file/{name}.js")), format!("__sbpk(\"{name}\",\"{}\");", B64.encode(bytes))).map_err(e)?;
    Ok(())
}

fn dir_size(p: &Path) -> u64 {
    fs::read_dir(p).map(|d| d.filter_map(|e| e.ok()?.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

fn mb(b: u64) -> String {
    format!("{:.2} MB", b as f64 / 1e6)
}

/// A grid's own tiles (`sbmm_core::survey`): beside each tile of its level
/// that does not hold purely this grid's values, a tile saying where — the
/// height rule gives a node to the first grid with ground there, so a grid
/// with a hole, or one later in the stack, is not what its level's tiles say.
/// Answers the tiles and how many nodes they take out and put in.
fn own_tiles(stack: &[Grid], g: &Grid, z: i32, have: &[(u32, u32)]) -> (Vec<HeightTile>, usize, usize) {
    use sbmm_core::survey::{AS_TILE, NONE};
    let (n, span) = (NODES as i64, TILE as i64 * g.cell);
    let made: Vec<(HeightTile, usize, usize)> = have
        .par_iter()
        .filter_map(|&(x, y)| {
            let mut d = vec![AS_TILE; (n * n) as usize];
            let (mut out, mut put) = (0, 0);
            for j in 0..n {
                for i in 0..n {
                    let (dx, dy) = (x as i64 * span + i * g.cell, y as i64 * span + j * g.cell);
                    // only the grid's own nodes are its business
                    if dx < g.ox || dy < g.oy || dx > g.ox + (g.w - 1) * g.cell || dy > g.oy + (g.h - 1) * g.cell {
                        continue;
                    }
                    let (tile, mine) = (sample(stack, dx, dy).0, g.at(dx, dy));
                    match mine {
                        None if tile != 0 => {
                            d[(j * n + i) as usize] = NONE;
                            out += 1;
                        }
                        Some(v) if v != tile => {
                            assert!(v != NONE, "a height that is the mark for none");
                            d[(j * n + i) as usize] = v;
                            put += 1;
                        }
                        _ => {}
                    }
                }
            }
            (out + put > 0).then(|| (HeightTile::new(z, x, y, g.zmin as f32, g.step as f32, d), out, put))
        })
        .collect();
    let (out, put) = made.iter().fold((0, 0), |a, t| (a.0 + t.1, a.1 + t.2));
    (made.into_iter().map(|t| t.0).collect(), out, put)
}

/// Every grid read back from the pack on disk the way an analysis reads it —
/// its level's tiles and its `own/…` chunk, through `sbmm_core::survey` — and
/// held against the raster, node for node: all of it, not a sample.
fn verify_survey(out: &Path, stack: &[Grid], man: &Manifest) -> R<bool> {
    let mut s = sbmm_core::survey::Survey::from_manifest(man, "h").ok_or("no survey heights in the manifest")?;
    s.keep = usize::MAX / 2;
    let mut ok = true;
    for (k, g) in stack.iter().enumerate() {
        let whole = [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY];
        let mut asked = 0;
        let w = loop {
            match s.window(k, whole, 0) {
                Ok(w) => break w.ok_or(format!("{}: no window", g.name))?,
                Err(files) => {
                    for f in &files {
                        if !s.put(f, &fs::read(out.join("http").join(format!("{f}.bin"))).map_err(|e| format!("{f}: {e}"))?).map_err(|e| format!("{f}: {e}"))? {
                            return Err(format!("{}: asked for {f}, which is not a file of the survey's", g.name));
                        }
                    }
                    // what was asked for and given must not be asked for again
                    asked += 1;
                    if asked > 3 {
                        return Err(format!("{}: still lacking {} files after they were given", g.name, files.len()));
                    }
                }
            }
        };
        let mut wrong = 0usize;
        let mut kinds = [0usize; 3];
        let mut worst = 0f32;
        let mut first: Option<(i64, i64)> = None;
        for j in 0..g.h {
            for i in 0..g.w {
                let want = g.at(g.ox + i * g.cell, g.oy + j * g.cell).map(|v| (g.zmin + (v as f64 - 1.0) * g.step) as f32);
                let got = w.z[(j * g.w + i) as usize];
                if want.map_or(!got.is_nan(), |z| z != got) {
                    wrong += 1;
                    first.get_or_insert((i, j));
                    match want {
                        None => kinds[0] += 1,
                        Some(_) if got.is_nan() => kinds[1] += 1,
                        Some(z) => {
                            kinds[2] += 1;
                            worst = worst.max((z - got).abs());
                        }
                    }
                }
            }
        }
        if wrong > 0 {
            println!("  {}: {} with no ground of its own read as ground, {} with ground read as none, {} read as another value (by up to {worst} ft); the first at node {first:?}", g.name, kinds[0], kinds[1], kinds[2]);
        }
        println!("grid {} as an analysis reads it from the pack: {} nodes, {wrong} differ from the raster", g.name, g.w * g.h);
        ok &= wrong == 0 && (w.sw as i64, w.sh as i64) == (g.w, g.h);
    }
    Ok(ok)
}

/// The rasters as the kernels take them: whole grids, finest first, row 0 south.
fn kernel_stack(stack: &[Grid], origin: [f64; 2]) -> Vec<sbmm_kernels::Grid> {
    stack
        .iter()
        .map(|g| {
            let (w, h) = (g.w as usize, g.h as usize);
            let mut z = vec![f32::NAN; w * h];
            for j in 0..h {
                for i in 0..w {
                    let v = g.v[(h - 1 - j) * w + i];
                    if v != 0 {
                        z[j * w + i] = (g.zmin + (v as f64 - 1.0) * g.step) as f32;
                    }
                }
            }
            sbmm_kernels::Grid::whole(origin[0] + g.ox as f64, origin[1] + g.oy as f64, g.cell as f64, w, h, z)
        })
        .collect()
}

/// The packed storm network, read back from disk and held against its source
/// and against the rasters by other code than made it: every structure and
/// conduit is there; the ground at each structure is the raster's; a moved
/// pipe mouth is on a node of the raster, at or below the surveyed invert,
/// within the search distance, and no node nearer is.
fn verify_storm(repo: &Path, out: &Path, stack: &[Grid], origin: [f64; 2], man: &sbmm_core::pack::Manifest) -> R<bool> {
    let Ok(text) = fs::read_to_string(repo.join("data/storm_network.json")) else { return Ok(true) };
    let src: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let Some((_, file)) = man.chunks.get(sbmm_compute::storm::CHUNK) else {
        println!("storm network: not in the manifest");
        return Ok(false);
    };
    let bytes = fs::read(out.join("http").join(format!("{file}.bin"))).map_err(|e| e.to_string())?;
    let net = sbmm_compute::storm::from_json(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?)?;
    let mut bad: Vec<String> = Vec::new();
    let (sn, sc) = (src["nodes"].as_array().map_or(0, |a| a.len()), src["conduits"].as_array().map_or(0, |a| a.len()));
    if (net.nodes.len(), net.links.len()) != (sn, sc) {
        bad.push(format!("{} structures and {} conduits, the source has {sn} and {sc}", net.nodes.len(), net.links.len()));
    }
    // a raster's value at one of its own nodes, feet
    let node = |g: &Grid, i: i64, j: i64| -> Option<f64> { g.at(g.ox + i * g.cell, g.oy + j * g.cell).map(|v| g.zmin + (v as f64 - 1.0) * g.step) };
    // the app's elevation at a point: the first grid, finest first, with ground there (bilinear; one corner will do where some are missing)
    let elev = |x: f64, y: f64| -> Option<(usize, f64)> {
        stack.iter().enumerate().find_map(|(k, g)| {
            let (fx, fy) = ((x - origin[0] - g.ox as f64) / g.cell as f64, (y - origin[1] - g.oy as f64) / g.cell as f64);
            if fx < 0.0 || fy < 0.0 || fx > (g.w - 1) as f64 || fy > (g.h - 1) as f64 {
                return None;
            }
            let (i, j) = ((fx.floor() as i64).min(g.w - 2), (fy.floor() as i64).min(g.h - 2));
            let c = [node(g, i, j), node(g, i + 1, j), node(g, i, j + 1), node(g, i + 1, j + 1)];
            let (u, v) = (fx - i as f64, fy - j as f64);
            match c {
                [Some(a), Some(b), Some(cc), Some(d)] => Some((k, a * (1.0 - u) * (1.0 - v) + b * u * (1.0 - v) + cc * (1.0 - u) * v + d * u * v)),
                _ => c.iter().flatten().next().map(|z| (k, *z)),
            }
        })
    };
    let mut moved = 0;
    for (n, s) in net.nodes.iter().zip(src["nodes"].as_array().into_iter().flatten()) {
        if s["id"] != n.id.as_str() || s["x"].as_f64() != Some(n.x) || s["y"].as_f64() != Some(n.y) || s["invert_ft"].as_f64() != n.invert_ft {
            bad.push(format!("{}: not the source's structure", n.id));
            continue;
        }
        let here = elev(n.x, n.y);
        match (n.ground_ft, here) {
            (Some(g), Some((_, z))) if (g - z).abs() <= 0.006 => {}
            (None, None) => {}
            (g, z) => bad.push(format!("{}: ground {g:?}, the raster says {:?}", n.id, z.map(|z| z.1))),
        }
        let Some(m) = &n.mouth else { continue };
        let (Some(inv), Some((k, ground))) = (n.invert_ft, here) else {
            bad.push(format!("{}: a pipe mouth with no invert or no ground", n.id));
            continue;
        };
        if ground <= inv {
            bad.push(format!("{}: a pipe mouth where the ground ({ground:.2}) is not above the invert ({inv:.2})", n.id));
        }
        let Some(d) = m.moved_ft else { continue };
        moved += 1;
        // on a node of that raster, at or below the invert, in reach, and the nearest such
        let g = &stack[k];
        let (i, j) = (((m.x - origin[0] - g.ox as f64) / g.cell as f64).round() as i64, ((m.y - origin[1] - g.oy as f64) / g.cell as f64).round() as i64);
        let on = (origin[0] + (g.ox + i * g.cell) as f64 - m.x).abs() < 1e-6 && (origin[1] + (g.oy + j * g.cell) as f64 - m.y).abs() < 1e-6;
        let z = node(g, i, j);
        if !on || z.is_none_or(|z| z > inv + 1e-9) || (d - (m.x - n.x).hypot(m.y - n.y)).abs() > 1e-6 || d > 30.0 {
            bad.push(format!("{}: its mouth is not a raster node at or below the invert within 30 ft ({:?} at {d:.1} ft)", n.id, z));
        }
        let reach = (30.0 / g.cell as f64).ceil() as i64 + 1;
        let (ci, cj) = (((n.x - origin[0] - g.ox as f64) / g.cell as f64).round() as i64, ((n.y - origin[1] - g.oy as f64) / g.cell as f64).round() as i64);
        let nearer = (-reach..=reach).flat_map(|b| (-reach..=reach).map(move |a| (ci + a, cj + b))).any(|(a, b)| {
            let (x, y) = (origin[0] + (g.ox + a * g.cell) as f64, origin[1] + (g.oy + b * g.cell) as f64);
            node(g, a, b).is_some_and(|z| z <= inv) && (x - n.x).hypot(y - n.y) < d - 1e-6
        });
        if nearer {
            bad.push(format!("{}: a node at or below the invert is nearer than its mouth", n.id));
        }
    }
    for (l, s) in net.links.iter().zip(src["conduits"].as_array().into_iter().flatten()) {
        let ends = (net.nodes.get(l.from).map(|n| n.id.as_str()), net.nodes.get(l.to).map(|n| n.id.as_str()));
        if s["id"] != l.id.as_str() || (s["from"].as_str(), s["to"].as_str()) != ends || s["length_ft"].as_f64() != Some(l.length_ft) || s["pts"].as_array().map_or(0, |a| a.len()) != l.pts.len() {
            bad.push(format!("{}: not the source's conduit", l.id));
        }
    }
    println!("storm network: {} structures, {} conduits, {moved} pipe mouths moved: {}", net.nodes.len(), net.links.len(), if bad.is_empty() { "ok".to_string() } else { bad.join("; ") });
    Ok(bad.is_empty())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("sbmm-pack: {e}");
        std::process::exit(1);
    }
}

fn run() -> R<()> {
    let t0 = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verify = args.iter().any(|a| a == "--verify");
    let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let repo = PathBuf::from(pos.first().ok_or("usage: sbmm-pack <repo> [out-dir] [built-date] [--verify]")?);
    let out = pos.get(1).map(PathBuf::from).unwrap_or_else(|| repo.join("v2/pack"));
    let built = pos.get(2).map(|s| s.to_string()).unwrap_or_else(|| "unknown".into());
    let grade_check = args.iter().find_map(|a| a.strip_prefix("--grade-check="));

    let (stack, origin) = load_grids(&repo)?;
    for g in &stack {
        println!("grid {:9} {}x{} cell {} ft at +({}, {}) ft", g.name, g.w, g.h, g.cell, g.ox, g.oy);
    }
    println!("loaded grids in {:.1} s", t0.elapsed().as_secs_f64());
    let index = parse_index(&fs::read_to_string(repo.join("datajs/tiles/index.js")).map_err(|e| format!("index.js: {e}"))?)?;

    let (hchunks, srcs) = build_heights(&stack);
    // ---- beside them, each grid's own tiles: what an analysis of ONE grid reads (`sbmm_core::survey`)
    let mut ochunks: Vec<Chunk> = Vec::new();
    for g in &stack {
        let z = (g.cell as f64).log2().round() as i32;
        let have: Vec<(u32, u32)> = hchunks.iter().filter(|c| c.z == z).map(|c| (c.x, c.y)).collect();
        let (tiles, out, put) = own_tiles(&stack, g, z, &have);
        let layer: &'static str = Box::leak(sbmm_core::survey::own_layer(&g.name).into_boxed_str());
        let before = ochunks.len();
        ochunks.extend(tiles.into_iter().map(|t| {
            let bytes = t.to_bytes(DEFLATE);
            Chunk { layer, z, x: t.x, y: t.y, name: chunk_name(&bytes), bytes }
        }));
        let bytes: usize = ochunks[before..].iter().map(|c| c.bytes.len()).sum();
        println!("grid {}: its level's tiles carry another grid's ground at {out} nodes where it has none, and another value than its own at {put}: {} own tiles, {}", g.name, ochunks.len() - before, mb(bytes as u64));
    }
    println!("height tiles built in {:.1} s", t0.elapsed().as_secs_f64());
    for (z, sc) in &srcs {
        let s: Vec<String> = stack.iter().zip(sc).map(|(g, n)| format!("{} {}", g.name, n)).collect();
        println!("  nodes by source, level {z}: {}", s.join(", "));
    }
    let ortho = build_ortho(&repo, &index)?;
    if !ortho.skipped_negative.is_empty() {
        println!(
            "WARNING: {} ortho tiles have a negative tile index and cannot be expressed as TileRef(u32, u32) / tile_key(u32, u32); NOT packed: {}{}",
            ortho.skipped_negative.len(),
            ortho.skipped_negative.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
            if ortho.skipped_negative.len() > 6 { ", ..." } else { "" }
        );
    }

    // ---- the world layers
    let world = world::load(&repo, origin, grade_check)?;
    let (wchunks, ichunks, ilevels) = match &world {
        None => {
            println!("no data/world/: the world layers w and world are not built");
            (Vec::new(), Vec::new(), Vec::new())
        }
        Some(w) => {
            println!("world: {}", w.water_note);
            println!("world: {}", w.grade.describe());
            let wc = w.build_heights();
            println!("world height tiles built in {:.1} s", t0.elapsed().as_secs_f64());
            let (ic, il) = w.build_images()?;
            println!("world image tiles built in {:.1} s", t0.elapsed().as_secs_f64());
            (wc, ic, il)
        }
    };

    // ---- manifest
    let mut layers = BTreeMap::new();
    let mut hl = BTreeMap::new();
    for z in 0..=HMAX_Z {
        hl.insert(z, Level { cell: (1u64 << z) as f64, partial: z == 0, tiles: Vec::new() });
    }
    let mut ol = BTreeMap::new();
    for (&z, &(cell, partial)) in &ortho.levels {
        ol.insert(z, Level { cell, partial, tiles: Vec::new() });
    }
    let mut wl = BTreeMap::new();
    for (z, partial) in world::H_LEVELS {
        wl.insert(z, Level { cell: (1u64 << z) as f64, partial, tiles: Vec::new() });
    }
    let mut il = BTreeMap::new();
    for &(z, partial) in &ilevels {
        il.insert(z, Level { cell: (1u64 << z) as f64, partial, tiles: Vec::new() });
    }
    let all: Vec<&Chunk> = hchunks.iter().chain(ortho.chunks.iter()).chain(wchunks.iter()).chain(ichunks.iter()).collect();
    for c in &all {
        let lv = match c.layer {
            "h" => &mut hl,
            "ortho" => &mut ol,
            "w" => &mut wl,
            _ => &mut il,
        };
        lv.get_mut(&c.z).unwrap().tiles.push(TileRef(c.x, c.y, c.bytes.len() as u32, c.name.clone()));
    }
    for l in hl.values_mut().chain(ol.values_mut()).chain(wl.values_mut()).chain(il.values_mut()) {
        l.tiles.sort_by_key(|t| (t.1, t.0));
    }
    layers.insert("h".to_string(), Layer { kind: "height".into(), mime: None, zmin: stack[0].zmin as f32, step: stack[0].step as f32, levels: hl, origin: None, water: None });
    for g in &stack {
        let name = sbmm_core::survey::own_layer(&g.name);
        let mut tiles: Vec<TileRef> = ochunks.iter().filter(|c| c.layer == name).map(|c| TileRef(c.x, c.y, c.bytes.len() as u32, c.name.clone())).collect();
        if tiles.is_empty() {
            continue;
        }
        tiles.sort_by_key(|t| (t.1, t.0));
        let z = (g.cell as f64).log2().round() as i32;
        layers.insert(name, Layer { kind: "own".into(), mime: None, zmin: g.zmin as f32, step: g.step as f32, levels: BTreeMap::from([(z, Level { cell: g.cell as f64, partial: true, tiles })]), origin: None, water: None });
    }
    layers.insert("ortho".to_string(), Layer { kind: "image".into(), mime: Some("image/jpeg".into()), zmin: 0.0, step: 0.0, levels: ol, origin: None, water: None });
    if let Some(w) = &world {
        layers.insert("w".to_string(), Layer { kind: "height".into(), mime: None, zmin: world::WZMIN as f32, step: world::WSTEP as f32, levels: wl, origin: Some(w.wo), water: Some(w.water) });
        layers.insert("world".to_string(), Layer { kind: "image".into(), mime: Some("image/jpeg".into()), zmin: 0.0, step: 0.0, levels: il, origin: Some(w.wo), water: None });
    }
    // ---- earlier photographs of the site
    let past = past::build(&repo)?;
    match &past {
        Some(p) => layers.extend(p.layers.clone()),
        None => println!("no data/past/: no earlier photographs are packed"),
    }
    // the box of every surveyed node, over all three grids
    let mut ext = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for g in &stack {
        for row in 0..g.h {
            for col in 0..g.w {
                if g.v[(row * g.w + col) as usize] != 0 {
                    let x = origin[0] + (g.ox + col * g.cell) as f64;
                    let y = origin[1] + (g.oy + (g.h - 1 - row) * g.cell) as f64;
                    ext = [ext[0].min(x), ext[1].min(y), ext[2].max(x), ext[3].max(y)];
                }
            }
        }
    }
    let mut source = String::from("Heights from data/dem_abp, dem_res and dem_site (terrain-RGB PNG, stacked in that order by the height rule); imagery passed through from the datajs/tiles ortho pyramid.");
    if let Some(w) = &world {
        source.push_str(&format!(
            " Layers w and world are NOT survey data: USGS 3DEP elevation and NAIP 2022 imagery via the USGS National Map services, fetched by tools/world/fetch_world.py into data/world/ (near box 8-ft nodes and 4-ft pixels, far box 64-ft nodes and 32-ft pixels), on their own lattice origin; w stacks near over far by the height rule, {}; world imagery {}.",
            w.water_note,
            w.grade.describe()
        ));
    }
    let mut man = Manifest {
        extent: ext[0].is_finite().then_some(ext),
        grids: stack.iter().map(|g| sbmm_core::pack::SourceGrid { name: g.name.clone(), x0: origin[0] + g.ox as f64, y0: origin[1] + g.oy as f64, cell: g.cell as f64, w: g.w as u32, h: g.h as u32, zmin: g.zmin, step: g.step }).collect(),
        pools: pools::source(&repo).map_or_else(Vec::new, |g| pools::build(&g, &stack, origin)),
        chunks: BTreeMap::new(),
        version: 1,
        built,
        origin,
        tile: TILE,
        layers,
        boot: Vec::new(),
        source,
    };

    // ---- the read-only map layers and the catalog (not tiles: keyed chunks)
    let lay = layers::build(&repo, &stack, origin)?;
    let mut vchunks: Vec<(String, String, Vec<u8>)> = lay.chunks(origin).into_iter().map(|(k, b)| (k, chunk_name(&b), b)).collect();
    // ---- the storm network as an analysis takes it: prepared over these same rasters
    match fs::read_to_string(repo.join("data/storm_network.json")) {
        Ok(text) => {
            let d: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("data/storm_network.json: {e}"))?;
            let net = sbmm_compute::storm::from_source(&d, &kernel_stack(&stack, origin))?;
            let moved: Vec<String> = net.nodes.iter().filter_map(|n| Some(format!("{} {:.1} ft", n.id, n.mouth.as_ref()?.moved_ft?))).collect();
            println!("storm network: {} structures, {} conduits; pipe mouths the lidar did not see, moved onto ground it did: {}", net.nodes.len(), net.links.len(), if moved.is_empty() { "none".into() } else { moved.join(", ") });
            // and what the August-2026 survey measured at the impoundment, for the overtopping analysis
            let facts = fs::read_to_string(repo.join("data/datasets/ds_survey_2026.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|d| sbmm_compute::storm::facts_from_dataset(&d));
            match &facts {
                Some(f) => println!("survey facts: water {:?} ft, pipe inverts {:?} ft, sandbag crest {:?} ft", f.water_level, f.pipe_invert, f.wall_crest),
                None => println!("no data/datasets/ds_survey_2026.json with a water-level shot: the overtopping analysis is the lidar's alone"),
            }
            let made_of = sbmm_compute::storm::materials_of(&d);
            println!("pipe materials recorded: {} of {} conduits", made_of.iter().filter(|m| m.is_some()).count(), made_of.len());
            let b = sbmm_compute::storm::to_json_full(&net, facts.as_ref(), &made_of).into_bytes();
            vchunks.push((sbmm_compute::storm::CHUNK.to_string(), chunk_name(&b), b));
        }
        Err(_) => println!("no data/storm_network.json: the storm network is not packed"),
    }
    // ---- what the worker's drainage map reads beyond the site grid and the network: EA's
    // water layer, for Clear Lake and the names of the ponds (the job of sbmm-compute that
    // works the map out again for the drains in another state)
    if let Some(gis) = layers::read(&repo, "data/design_gis.json")? {
        let b = serde_json::to_string(&sbmm_compute::drainmap::setup_of(&gis)).map_err(|e| e.to_string())?.into_bytes();
        println!("drainage setup: EA's water layer, {} features, {} bytes", sbmm_compute::drainmap::setup_of(&gis).get("features").arr().len(), b.len());
        vchunks.push((sbmm_compute::drainmap::SETUP.to_string(), chunk_name(&b), b));
    }
    // ---- the canopy height model, for the canopy stands the worker traces inside an area
    // (fetched when a job asks: it is not in the boot bundle)
    match read_canopy(&repo)? {
        Some(c) => {
            let b = c.encode();
            println!("canopy height model: {}x{} nodes at {} ft from data/chm.png, {} as {}", c.w, c.h, c.cell, mb(b.len() as u64), sbmm_compute::stands::CANOPY);
            vchunks.push((sbmm_compute::stands::CANOPY.to_string(), chunk_name(&b), b));
        }
        None => println!("no data/chm.png: the canopy height model is not packed"),
    }
    if let Some(p) = &past {
        vchunks.push((past::LIST.to_string(), chunk_name(&p.list), p.list.clone()));
    }
    {
        let kb: Vec<(String, Vec<u8>)> = vchunks.iter().map(|c| (c.0.clone(), c.2.clone())).collect();
        layers::guard_cultural(&repo, &kb, origin)?;
    }
    for (k, n, b) in &vchunks {
        man.chunks.insert(k.clone(), (b.len() as u32, n.clone()));
    }
    let vboot = lay.boot_keys();

    // ---- output tree
    if out.exists() {
        fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    fs::create_dir_all(out.join("http")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out.join("file")).map_err(|e| e.to_string())?;
    let mut uniq: HashMap<&str, &[u8]> = HashMap::new();
    for (name, bytes) in all.iter().map(|c| (&c.name, &c.bytes)).chain(ochunks.iter().map(|c| (&c.name, &c.bytes))).chain(vchunks.iter().map(|c| (&c.1, &c.2))).chain(past.iter().flat_map(|p| p.tiles.iter().map(|t| (&t.4, &t.5)))) {
        if let Some(prev) = uniq.insert(name, bytes) {
            if prev != &bytes[..] {
                return Err(format!("hash prefix collision on {name}"));
            }
        }
    }
    uniq.par_iter().map(|(n, b)| write_chunk(&out, n, b)).collect::<R<Vec<_>>>()?;

    // ---- boot bundle
    let mut boot_z = BOOT_Z;
    let bundle = loop {
        // the world layers travel only at their two coarsest levels
        let mut sel: Vec<&&Chunk> = all.iter().filter(|c| c.z >= if matches!(c.layer, "w" | "world") { world::BOOT_WORLD_Z } else { boot_z }).collect();
        sel.sort_by(|a, b| (a.layer, -a.z, a.y, a.x).cmp(&(b.layer, -b.z, b.y, b.x)));
        man.boot = sel.iter().map(|c| tile_key(c.layer, c.z, c.x, c.y)).collect();
        man.boot.extend(vboot.iter().cloned());
        let mut entries = vec![("manifest".to_string(), man.to_json().into_bytes())];
        entries.extend(sel.iter().map(|c| (tile_key(c.layer, c.z, c.x, c.y), c.bytes.clone())));
        // the catalog and the geometry of every layer on at first open
        entries.extend(vboot.iter().map(|k| (k.clone(), vchunks.iter().find(|c| &c.0 == k).unwrap().2.clone())));
        let b = write_bundle(&entries);
        if b.len() > BOOT_MAX && boot_z < HMAX_Z {
            println!("boot bundle at BOOT_Z {boot_z} is {} — over {}, raising BOOT_Z to {}", mb(b.len() as u64), mb(BOOT_MAX as u64), boot_z + 1);
            boot_z += 1;
            continue;
        }
        break b;
    };
    fs::write(out.join("http/boot.bin"), &bundle).map_err(|e| e.to_string())?;
    fs::write(out.join("file/boot.js"), format!("__sbpk(\"boot\",\"{}\");", B64.encode(&bundle))).map_err(|e| e.to_string())?;

    // ---- summary
    println!("\n{:<6} {:>5} {:>7} {:>12}", "layer", "z", "tiles", "bytes");
    for (ln, l) in &man.layers {
        let (mut n, mut b) = (0usize, 0u64);
        for (z, lv) in &l.levels {
            let s: u64 = lv.tiles.iter().map(|t| t.2 as u64).sum();
            println!("{:<6} {:>5} {:>7} {:>12}", ln, z, lv.tiles.len(), s);
            n += lv.tiles.len();
            b += s;
        }
        println!("{:<6} {:>5} {:>7} {:>12}  ({})", ln, "all", n, b, mb(b));
    }
    let (vn, vb) = (vchunks.len(), vchunks.iter().map(|c| c.2.len() as u64).sum::<u64>());
    let vboot_b: usize = vboot.iter().map(|k| vchunks.iter().find(|c| &c.0 == k).unwrap().2.len()).sum();
    println!("vector layers {}: {} keyed chunks, {} ({} of them in the boot bundle: catalog + {} geometries)", lay.layers.len(), vn, mb(vb), mb(vboot_b as u64), vboot.len() - 1);
    println!("unique chunks {} (of {} tiles and {} keyed chunks)", uniq.len(), all.len(), vn);
    println!("http/ {}   file/ {}", mb(dir_size(&out.join("http"))), mb(dir_size(&out.join("file"))));
    println!("boot bundle {} ({} bytes), BOOT_Z {}, {} chunks", mb(bundle.len() as u64), bundle.len(), boot_z, man.boot.len());
    println!("built in {:.1} s", t0.elapsed().as_secs_f64());

    if verify {
        let mut ok = run_verify(&repo, &out, &stack, origin, &hchunks, &index)?;
        if let Some(w) = &world {
            ok &= world::verify(w, &out, &wchunks, &ichunks);
        }
        ok &= layers::verify(&repo, &out, &stack, origin, &man)?;
        if let Some(g) = pools::source(&repo) {
            match pools::verify(&man.pools, &g, &stack, origin) {
                Ok(said) => println!("{said}"),
                Err(why) => {
                    println!("pools: {why}");
                    ok = false;
                }
            }
        }
        ok &= verify_storm(&repo, &out, &stack, origin, &man)?;
        ok &= verify_survey(&out, &stack, &man)?;
        ok &= verify_canopy(&repo, &out, &man)?;
        ok &= past::verify(&repo, &out, &man, &stack)?;
        println!("verified in {:.1} s total", t0.elapsed().as_secs_f64());
        if !ok {
            return Err("verification failed".into());
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ canopy

/// The canopy height model (`data/chm.json` + `data/chm.png`, terrain-RGB on
/// the grid of dem_abp) as the steps its raster holds; none without it.
fn read_canopy(repo: &Path) -> R<Option<sbmm_core::surface::Surface>> {
    let (Ok(meta), Ok(png)) = (fs::read_to_string(repo.join("data/chm.json")), fs::read(repo.join("data/chm.png"))) else { return Ok(None) };
    let j: serde_json::Value = serde_json::from_str(&meta).map_err(|e| format!("data/chm.json: {e}"))?;
    let (w, h, v) = decode_png_rgb(&png)?;
    let (jw, jh) = (num(&j, "w")? as u32, num(&j, "h")? as u32);
    if (w, h) != (jw, jh) {
        return Err(format!("chm: png is {w}x{h}, json says {jw}x{jh}"));
    }
    Ok(Some(sbmm_core::surface::Surface { x0: num(&j, "x0")?, y0: num(&j, "y0")?, cell: num(&j, "cell")?, w: w as usize, h: h as usize, zmin: num(&j, "zmin")?, zstep: num(&j, "step")?, v }))
}

/// The canopy chunk read back from the disk against the raster, node for node.
fn verify_canopy(repo: &Path, out: &Path, man: &Manifest) -> R<bool> {
    let Some(src) = read_canopy(repo)? else {
        println!("canopy: no data/chm.png, nothing packed");
        return Ok(true);
    };
    let Some((_, file)) = man.chunks.get(sbmm_compute::stands::CANOPY) else {
        println!("canopy: data/chm.png is there and the manifest names no {}", sbmm_compute::stands::CANOPY);
        return Ok(false);
    };
    let back = sbmm_core::surface::Surface::decode(&fs::read(out.join(format!("http/{file}.bin"))).map_err(|e| e.to_string())?)?;
    let same_grid = (back.x0, back.y0, back.cell, back.w, back.h, back.zmin, back.zstep) == (src.x0, src.y0, src.cell, src.w, src.h, src.zmin, src.zstep);
    let differ = if same_grid { back.v.iter().zip(&src.v).filter(|(a, b)| a != b).count() } else { src.v.len() };
    let with = back.v.iter().filter(|v| **v != 0).count();
    // step 1 is a height of zmin (0 ft): ground with nothing standing on it
    let canopy = back.v.iter().filter(|v| **v > 1).count();
    let top = back.v.iter().filter(|v| **v != 0).map(|v| back.zmin + (*v as f64 - 1.0) * back.zstep).fold(f64::NEG_INFINITY, f64::max);
    let boot = man.boot.iter().any(|k| k == sbmm_compute::stands::CANOPY);
    println!("canopy height model as a stand is traced from it: {} nodes, {} with data, {} of them with canopy, highest {:.2} ft; {} differ from the raster{}", back.v.len(), with, canopy, top, differ, if boot { "; it is in the boot bundle and must not be" } else { "" });
    Ok(same_grid && differ == 0 && !boot)
}

// ------------------------------------------------------------------ verify

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

struct Diff {
    z: i32,
    old0: bool,
    new0: bool,
    dz: f64,
    pos: (f64, f64),
    old: u16,
    new: u16,
    src: Option<usize>,
}

fn run_verify(repo: &Path, out: &Path, stack: &[Grid], origin: [f64; 2], hchunks: &[Chunk], index: &serde_json::Value) -> R<bool> {
    let mut ok = true;
    println!("\n== verify");

    // 1. every written height chunk, re-read from disk, against a fresh evaluation
    let mism: Vec<(usize, String)> = hchunks
        .par_iter()
        .map(|c| {
            let b = fs::read(out.join(format!("http/{}.bin", c.name))).unwrap_or_default();
            let t = match HeightTile::from_bytes(&b) {
                Ok(t) => t,
                Err(e) => return ((NODES * NODES) as usize, format!("{}: {e}", c.name)),
            };
            if (t.z, t.x, t.y) != (c.z, c.x, c.y) {
                return (1, format!("h/{}/{}/{} header says {}/{}/{}", c.z, c.x, c.y, t.z, t.x, t.y));
            }
            let s = (1i64 << c.z) as f64;
            let mut n = 0;
            for j in 0..NODES {
                for i in 0..NODES {
                    let wx = origin[0] + ((c.x * TILE + i) as f64) * s;
                    let wy = origin[1] + ((c.y * TILE + j) as f64) * s;
                    if t.at(i, j) != sample_ref(stack, origin, wx, wy) {
                        n += 1;
                    }
                }
            }
            (n, String::new())
        })
        .collect();
    let bad: usize = mism.iter().map(|m| m.0).sum();
    println!("1. re-read {} height chunks x {} nodes: {} mismatches", hchunks.len(), NODES * NODES, bad);
    for m in mism.iter().filter(|m| !m.1.is_empty()).take(5) {
        println!("   {}", m.1);
    }
    ok &= bad == 0;

    // 2. level independence: random (z, node) — the tile value is the rule value,
    //    and for z >= 1 the next finer level's tile agrees wherever it exists
    let tiles: HashMap<(i32, u32, u32), HeightTile> = hchunks.par_iter().map(|c| ((c.z, c.x, c.y), HeightTile::from_bytes(&c.bytes).unwrap())).collect();
    let ext = stack.iter().map(|g| g.extent()).fold([i64::MAX, i64::MAX, 0, 0], |a, e| [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])]);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut n2, mut bad2, mut finer, mut bad_finer, mut data) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let lookup = |z: i32, ni: i64, nj: i64| -> Option<u16> {
        // a node on a shared edge is in two (or four) tiles: any one will do
        for (tx, ti) in [(ni / 256, ni % 256), (ni / 256 - 1, 256)] {
            for (ty, tj) in [(nj / 256, nj % 256), (nj / 256 - 1, 256)] {
                if tx < 0 || ty < 0 || (ti == 256 && ni % 256 != 0) || (tj == 256 && nj % 256 != 0) {
                    continue;
                }
                if let Some(t) = tiles.get(&(z, tx as u32, ty as u32)) {
                    return Some(t.at(ti as u32, tj as u32));
                }
            }
        }
        None
    };
    while n2 < 200_000 {
        let z = 1 + rng.below(HMAX_Z as u64) as i32;
        let s = 1i64 << z;
        let ni = rng.below((ext[2] / s + 2) as u64) as i64;
        let nj = rng.below((ext[3] / s + 2) as u64) as i64;
        n2 += 1;
        let rule = sample_ref(stack, origin, origin[0] + (ni * s) as f64, origin[1] + (nj * s) as f64);
        data += (rule != 0) as u32;
        let got = lookup(z, ni, nj).unwrap_or(0);
        if got != rule {
            bad2 += 1;
        }
        if rule != 0 {
            if let Some(f) = lookup(z - 1, ni * 2, nj * 2) {
                finer += 1;
                if f != got {
                    bad_finer += 1;
                }
            }
        }
    }
    println!("2. {n2} random (z, node) pairs, z 1..=6 ({data} with data): {bad2} tile != rule; {finer} of them also read at level z-1: {bad_finer} disagree");
    ok &= bad2 == 0 && bad_finer == 0;

    // 3. against the existing height pyramid (a finding, not a gate)
    let old = old_tiles(index, "dem")?;
    let res: Vec<R<(Vec<Diff>, usize)>> = old
        .par_iter()
        .map(|&(z, _, _, x, y)| {
            let p = repo.join(format!("datajs/tiles/dem_{z}_{x}_{y}.js"));
            let s = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            let (w, h, v) = decode_png_rgb(&parse_tile_line(&s, "image/png")?)?;
            if (w, h) != (256, 256) {
                return Err(format!("{}: {w}x{h}", p.display()));
            }
            let t = if x >= 0 && y >= 0 { tiles.get(&(z, x as u32, y as u32)) } else { None };
            let sz = 1i64 << z;
            let mut d = Vec::new();
            for py in 0..256i64 {
                for px in 0..256i64 {
                    let ov = v[(py * 256 + px) as usize];
                    let (i, j) = (px, 255 - py);
                    let nv = t.map(|t| t.at(i as u32, j as u32)).unwrap_or(0);
                    if ov != nv {
                        let (dx, dy) = ((x * 256 + i) * sz, (y * 256 + j) * sz);
                        let src = sample(stack, dx, dy).1;
                        let dz = if ov != 0 && nv != 0 { (ov as f64 - nv as f64).abs() * stack[0].step } else { 0.0 };
                        d.push(Diff { z, old0: ov == 0, new0: nv == 0, dz, pos: (origin[0] + dx as f64, origin[1] + dy as f64), old: ov, new: nv, src });
                    }
                }
            }
            Ok((d, t.is_none() as usize))
        })
        .collect();
    let mut diffs = Vec::new();
    let mut missing = 0;
    for r in res {
        let (d, m) = r?;
        diffs.extend(d);
        missing += m;
    }
    println!("3. compared {} old dem tiles x 65,536 nodes ({} have no tile of ours): {} mismatching nodes", old.len(), missing, diffs.len());
    if !diffs.is_empty() {
        let mut by: BTreeMap<(i32, &str), (usize, f64)> = BTreeMap::new();
        for d in &diffs {
            let kind = match (d.old0, d.new0) {
                (true, false) => "old NoData, ours data",
                (false, true) => "old data, ours NoData",
                _ => "both data, differ",
            };
            let e = by.entry((d.z, kind)).or_default();
            e.0 += 1;
            e.1 = e.1.max(d.dz);
        }
        for ((z, k), (n, dz)) in &by {
            println!("   level {z}: {n:>8} {k}{}", if *dz > 0.0 { format!(" (max |dz| {dz:.2} ft)") } else { String::new() });
        }
        let el = |v: u16| if v == 0 { "NoData".to_string() } else { format!("{:.2}", stack[0].zmin + (v as f64 - 1.0) * stack[0].step) };
        let step = (diffs.len() / 5).max(1);
        for d in diffs.iter().step_by(step).take(5) {
            println!("   z{} E {:.0} N {:.0}: old {} ours {} (ours from {})", d.z, d.pos.0, d.pos.1, el(d.old), el(d.new), d.src.map(|k| stack[k].name.as_str()).unwrap_or("no grid"));
        }
    }

    // 4. the boot bundle and the files on disk
    let bb = fs::read(out.join("http/boot.bin")).map_err(|e| e.to_string())?;
    let entries = read_bundle(&bb).map_err(|e| e.to_string())?;
    let mut bad4 = Vec::new();
    if entries.first().map(|e| e.0) != Some("manifest") {
        return Err("boot bundle: first entry is not the manifest".into());
    }
    let man = Manifest::from_json(std::str::from_utf8(entries[0].1).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let keys: HashMap<&str, &[u8]> = entries.iter().cloned().collect();
    for k in &man.boot {
        if !keys.contains_key(k.as_str()) {
            bad4.push(format!("boot key {k} not in bundle"));
        }
    }
    let mut nfiles = 0;
    for (ln, l) in &man.layers {
        for (z, lv) in &l.levels {
            for TileRef(x, y, n, name) in &lv.tiles {
                nfiles += 1;
                let len = fs::metadata(out.join(format!("http/{name}.bin"))).map(|m| m.len()).unwrap_or(u64::MAX);
                if len != *n as u64 {
                    bad4.push(format!("{ln}/{z}/{x}/{y}: http/{name}.bin is {len} bytes, manifest says {n}"));
                }
                if !out.join(format!("file/{name}.js")).exists() {
                    bad4.push(format!("file/{name}.js missing"));
                }
                if let Some(b) = keys.get(tile_key(ln, *z, *x, *y).as_str()) {
                    if b.len() != *n as usize || chunk_name(b) != *name {
                        bad4.push(format!("{ln}/{z}/{x}/{y}: boot copy differs"));
                    }
                }
            }
        }
    }
    println!("4. boot bundle: {} entries, {} boot keys; {} manifest tiles checked on disk: {} problems", entries.len(), man.boot.len(), nfiles, bad4.len());
    for b in bad4.iter().take(5) {
        println!("   {b}");
    }
    ok &= bad4.is_empty();
    Ok(ok)
}

// ------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    /// `f` takes `(i, j-from-south)`; `v` is stored north row first like the PNGs.
    fn grid(name: &str, ox: i64, oy: i64, cell: i64, w: i64, h: i64, f: impl Fn(i64, i64) -> u16) -> Grid {
        let mut v = Vec::new();
        for r in 0..h {
            for i in 0..w {
                v.push(f(i, h - 1 - r));
            }
        }
        Grid { name: name.into(), ox, oy, cell, w, h, zmin: 0.0, step: 1.0, v }
    }

    fn stack() -> Vec<Grid> {
        vec![
            grid("a", 3, 3, 1, 4, 4, |i, j| if i == 1 && j == 1 { 0 } else { 100 + (j * 4 + i) as u16 }),
            grid("b", 4, 2, 1, 6, 6, |_, _| 200),
            grid("site", 0, 0, 2, 8, 8, |i, j| if i == 7 && j == 7 { 0 } else { 300 + (j * 8 + i) as u16 }),
        ]
    }

    #[test]
    fn first_grid_in_the_stack_wins() {
        let s = stack();
        assert_eq!(sample(&s, 6, 6), (100 + 3 * 4 + 3, Some(0))); // in a, b and site
        assert_eq!(sample(&s, 6, 2), (200, Some(1))); // in b and site, not a
    }

    #[test]
    fn nodata_falls_through_to_the_next_grid() {
        let s = stack();
        // a is NoData at its (1,1) = (4,4): b has it
        assert_eq!(sample(&s, 4, 4), (200, Some(1)));
        // site is NoData at its (7,7) = (14,14) and nobody else is there
        assert_eq!(sample(&s, 14, 14), (0, None));
    }

    #[test]
    fn off_lattice_positions_skip_a_grid() {
        let s = stack();
        assert_eq!(sample(&s, 1, 1), (0, None)); // odd foot, only site reaches
        assert_eq!(sample(&s, 2, 1), (0, None)); // x on site's lattice, y not
        assert_eq!(sample(&s, 3, 4), (104, Some(0))); // odd foot inside a
        assert_eq!(sample(&s, 10, 2), (300 + 8 + 5, Some(2))); // past b, on site
    }

    #[test]
    fn outside_every_grid_is_nodata() {
        let s = stack();
        assert_eq!(sample(&s, -2, 0), (0, None));
        assert_eq!(sample(&s, 16, 0), (0, None)); // site's last node is x = 14
        assert_eq!(sample(&s, 14, 0).1, Some(2));
    }

    #[test]
    fn png_row_zero_is_north() {
        let g = grid("g", 0, 0, 1, 2, 3, |i, j| (10 * j + i + 1) as u16);
        assert_eq!(&g.v[..2], &[21, 22]); // first stored row is the northmost, j = 2
        assert_eq!(g.at(0, 0), Some(1));
        assert_eq!(g.at(1, 2), Some(22));
        assert_eq!(sample_ref(&[g], [100.0, 200.0], 101.0, 202.0), 22);
    }

    #[test]
    fn the_reference_sampler_agrees_with_the_fast_one() {
        let s = stack();
        for dy in -2..18 {
            for dx in -2..18 {
                assert_eq!(sample(&s, dx, dy).0, sample_ref(&s, [6.0e6, 2.0e6], 6.0e6 + dx as f64, 2.0e6 + dy as f64), "{dx},{dy}");
            }
        }
    }

    #[test]
    fn an_old_tile_line_parses() {
        let payload = [1u8, 2, 3, 250, 251];
        let line = format!("window.SBMM_TILES=window.SBMM_TILES||{{}};SBMM_TILES[\"ortho/-1/3/4\"]=\"data:image/jpeg;base64,{}\";", B64.encode(payload));
        assert_eq!(parse_tile_line(&line, "image/jpeg").unwrap(), payload);
        assert!(parse_tile_line(&line, "image/png").is_err());
        assert!(parse_tile_line("x=\"data:image/jpeg;base64,AAAA", "image/jpeg").is_err());
        let idx = parse_index("window.SBMM_TILES=window.SBMM_TILES||{};SBMM_TILES.index={\"layers\":{\"ortho\":{\"levels\":{\"-2\":{\"cell\":0.25,\"partial\":false,\"tiles\":[[5,6,100]]}}}}};").unwrap();
        assert_eq!(old_tiles(&idx, "ortho").unwrap(), vec![(-2, 0.25, false, 5, 6)]);
    }

    #[test]
    fn a_chunk_is_named_by_the_first_16_hex_of_its_sha256() {
        assert_eq!(chunk_name(b"abc"), "ba7816bf8f01cfea"); // sha256("abc") = ba7816bf8f01cfea41...
        assert_eq!(chunk_name(b"").len(), 16);
        assert_ne!(chunk_name(b"a"), chunk_name(b"b"));
    }

    #[test]
    fn candidate_tiles_include_shared_edges() {
        let g = grid("g", 256, 0, 1, 10, 10, |_, _| 1);
        assert_eq!(candidates(&[&g], 0), vec![(0, 0), (1, 0)]); // x = 256 is tile 0's east edge too
    }
}
