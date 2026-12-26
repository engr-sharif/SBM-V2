//! The world layers: public elevation (`w`) and public imagery (`world`) around
//! the survey, from `data/world/` (written by `tools/world/fetch_world.py`).
//!
//! Both layers have their OWN lattice origin, `WO = pack origin - (65536, 65536)`,
//! so every tile index is non-negative: tile (x, y) of level z covers
//! `WO + (x, y) * 256 * 2^z`. Two nested boxes feed them, `near` (8-ft nodes,
//! 4-ft pixels) and `far` (64-ft nodes, 32-ft pixels). Heights follow the
//! survey's height rule over the stack `[near, far]`; imagery is cut from the
//! near mosaic where it reaches and from the far mosaic elsewhere, after a
//! half-way colour grade towards the survey's own January photograph.
//!
//! None of this is survey data. It is the setting the survey sits in.

use super::{candidates, chunk_name, eval_tile, Chunk, Grid, Rng, R, DEFLATE};
use rayon::prelude::*;
use sbmm_core::pack::{HeightTile, NODES, TILE};
use std::fs;
use std::path::Path;

/// One encoding for the whole `w` layer: 700..7253 ft at 0.1 ft.
pub const WZMIN: f64 = 700.0;
pub const WSTEP: f64 = 0.1;
/// The world lattice origin is this far south-west of the pack origin.
pub const WO_BACK: f64 = 65536.0;
/// Height levels: the near box alone at z3..z5 (partial), everywhere at z6..z9.
pub const H_LEVELS: [(i32, bool); 7] = [(3, true), (4, true), (5, true), (6, false), (7, false), (8, false), (9, false)];
pub const MAX_Z: i32 = 9;
/// World tiles at this level and coarser travel in the boot bundle.
pub const BOOT_WORLD_Z: i32 = 8;
const JPEG_Q: u8 = 85;
/// How far the public imagery is graded towards the survey's photograph. At
/// half the survey read as a green patch laid on a brown country; at 0.85 it
/// sits in it, and the country still looks like its own summer photograph.
pub const GRADE_BLEND: f64 = 0.85;

// ------------------------------------------------------------------ sources

/// An RGB image, row 0 = NORTH.
#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Img {
        Img { w, h, px: vec![0; w * h * 3] }
    }
    #[inline]
    pub fn get(&self, c: usize, r: usize) -> [u8; 3] {
        let o = (r * self.w + c) * 3;
        [self.px[o], self.px[o + 1], self.px[o + 2]]
    }
}

/// One box of `data/world/`, as delivered.
pub struct Src {
    pub name: String,
    /// South-west node, world feet.
    pub x0: f64,
    pub y0: f64,
    pub cell: i64,
    pub w: i64,
    pub h: i64,
    pub zmin: f64,
    pub step: f64,
    /// Raw values as the file stores them: row 0 = SOUTH, 0 = no data.
    pub raw: Vec<u16>,
    /// Feet per image pixel; the mosaic's south-west corner is `(x0, y0)`.
    pub res: i64,
    pub img: Img,
}

impl Src {
    pub fn elev(&self, v: u16) -> f64 {
        self.zmin + (v as f64 - 1.0) * self.step
    }
}

/// The source value re-expressed in the layer's own encoding. 0 stays 0.
pub fn requant(v: u16, zmin: f64, step: f64) -> R<u16> {
    if v == 0 {
        return Ok(0);
    }
    let e = zmin + (v as f64 - 1.0) * step;
    // the half-step cases (a 0.05-ft source on a 0.1-ft layer) round up, always
    let q = ((e - WZMIN) / WSTEP + 1e-6).round() + 1.0;
    if !(1.0..=65535.0).contains(&q) {
        return Err(format!("elevation {e:.2} ft does not fit the world encoding {WZMIN} + n * {WSTEP}"));
    }
    Ok(q as u16)
}

/// A source box as a `Grid` on the world lattice: positioned from WO,
/// requantised, rows flipped to the north-first order `Grid` reads.
pub fn world_grid(s: &Src, wo: [f64; 2]) -> R<Grid> {
    let whole = |f: f64, what: &str| -> R<i64> {
        if f.fract() != 0.0 {
            Err(format!("{}: {what} = {f} is not a whole number of feet from the world origin", s.name))
        } else {
            Ok(f as i64)
        }
    };
    let mut v = vec![0u16; (s.w * s.h) as usize];
    for j in 0..s.h {
        let src = &s.raw[(j * s.w) as usize..((j + 1) * s.w) as usize];
        let dst = &mut v[((s.h - 1 - j) * s.w) as usize..((s.h - j) * s.w) as usize];
        for (d, &r) in dst.iter_mut().zip(src) {
            *d = requant(r, s.zmin, s.step)?;
        }
    }
    Ok(Grid { name: s.name.clone(), ox: whole(s.x0 - wo[0], "x0")?, oy: whole(s.y0 - wo[1], "y0")?, cell: s.cell, w: s.w, h: s.h, zmin: WZMIN, step: WSTEP, v })
}

fn decode_jpeg(b: &[u8], what: &str) -> R<Img> {
    let mut d = jpeg_decoder::Decoder::new(b);
    let px = d.decode().map_err(|e| format!("{what}: {e}"))?;
    let info = d.info().ok_or_else(|| format!("{what}: no frame"))?;
    if info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
        return Err(format!("{what}: expected RGB, got {:?}", info.pixel_format));
    }
    Ok(Img { w: info.width as usize, h: info.height as usize, px })
}

fn encode_jpeg(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = jpeg_encoder::Encoder::new(&mut out, JPEG_Q);
    e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    e.encode(px, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).expect("jpeg encode");
    out
}

fn num(j: &serde_json::Value, k: &str) -> R<f64> {
    j[k].as_f64().ok_or_else(|| format!("world.json: missing number '{k}'"))
}

fn load_src(dir: &Path, j: &serde_json::Value, name: &str) -> R<Src> {
    let b = &j[name];
    let (w, h) = (num(&b["nodes"], "w")? as i64, num(&b["nodes"], "h")? as i64);
    let ef = b["elev_file"].as_str().ok_or("world.json: no elev_file")?;
    let z = fs::read(dir.join(ef)).map_err(|e| format!("{ef}: {e}"))?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_zlib(&z).map_err(|e| format!("{ef}: inflate {e:?}"))?;
    if bytes.len() != (w * h * 2) as usize {
        return Err(format!("{ef}: {} bytes, expected {}", bytes.len(), w * h * 2));
    }
    let raw: Vec<u16> = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    let res = num(b, "image_res")? as i64;
    let tp = num(b, "tile_px")? as usize;
    let t = num(b, "tiles_per_side")? as usize;
    let mut img = Img::new(tp * t, tp * t);
    let tiles = b["tiles"].as_array().ok_or("world.json: no tiles")?;
    let decoded: Vec<R<(usize, usize, Img)>> = tiles
        .par_iter()
        .map(|tj| {
            let f = tj["file"].as_str().ok_or("world.json: tile without file")?;
            let im = decode_jpeg(&fs::read(dir.join(f)).map_err(|e| format!("{f}: {e}"))?, f)?;
            if (im.w, im.h) != (tp, tp) {
                return Err(format!("{f}: {}x{}, expected {tp}x{tp}", im.w, im.h));
            }
            Ok((num(tj, "tx")? as usize, num(tj, "ty")? as usize, im))
        })
        .collect();
    for d in decoded {
        let (tx, ty, im) = d?;
        // tile (0,0) is south-west; inside each JPEG the rows run north to south
        let r0 = (t - 1 - ty) * tp;
        for r in 0..tp {
            let dst = ((r0 + r) * img.w + tx * tp) * 3;
            img.px[dst..dst + tp * 3].copy_from_slice(&im.px[r * tp * 3..(r + 1) * tp * 3]);
        }
    }
    Ok(Src { name: name.into(), x0: num(b, "x0")?, y0: num(b, "y0")?, cell: num(b, "cell")? as i64, w, h, zmin: num(b, "zmin")?, step: num(b, "step")?, raw, res, img })
}

// -------------------------------------------------------------------- water

/// The band around the tallest bin of a histogram: grown outward while the
/// neighbouring bins still hold at least 2 % of the peak's count.
/// Returns `(first bin, last bin, count inside)`.
pub fn water_band(hist: &[u64]) -> (usize, usize, u64) {
    let (mut pk, mut best) = (0usize, 0u64);
    for (i, &n) in hist.iter().enumerate() {
        if n > best {
            best = n;
            pk = i;
        }
    }
    let keep = |n: u64| n * 50 >= best;
    let (mut lo, mut hi) = (pk, pk);
    while lo > 0 && keep(hist[lo - 1]) {
        lo -= 1;
    }
    while hi + 1 < hist.len() && keep(hist[hi + 1]) {
        hi += 1;
    }
    (lo, hi, hist[lo..=hi].iter().sum())
}

// -------------------------------------------------------------------- grade

/// The survey photograph's no-data mask, by the rule `js/cartography.js` uses
/// for the same image: the neutral grey that owns the border (if any grey owns
/// a fifth of it), flood-filled in from the border, grown by one pixel.
pub fn nodata_mask(im: &Img) -> Vec<bool> {
    let (w, h) = (im.w, im.h);
    let mut hist = [0u32; 256];
    let mut border = 0u32;
    let mut tally = |p: [u8; 3]| {
        border += 1;
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        if (r - g).abs() <= 2 && (g - b).abs() <= 2 {
            hist[r as usize] += 1;
        }
    };
    for c in 0..w {
        tally(im.get(c, 0));
        tally(im.get(c, h - 1));
    }
    for r in 1..h - 1 {
        tally(im.get(0, r));
        tally(im.get(w - 1, r));
    }
    let (grey, best) = hist.iter().enumerate().max_by_key(|&(_, &n)| n).map(|(g, &n)| (g as i32, n)).unwrap();
    let mut nod = vec![false; w * h];
    if best * 5 < border {
        return nod;
    }
    let near_grey = |p: [u8; 3]| {
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        (r - grey).abs() <= 7 && (g - grey).abs() <= 7 && (b - grey).abs() <= 7 && (r - g).abs() <= 4 && (g - b).abs() <= 4
    };
    let mut stack: Vec<u32> = Vec::new();
    let seed = |p: usize, nod: &mut Vec<bool>, stack: &mut Vec<u32>| {
        if !nod[p] && near_grey(im.get(p % w, p / w)) {
            nod[p] = true;
            stack.push(p as u32);
        }
    };
    for c in 0..w {
        seed(c, &mut nod, &mut stack);
        seed((h - 1) * w + c, &mut nod, &mut stack);
    }
    for r in 0..h {
        seed(r * w, &mut nod, &mut stack);
        seed(r * w + w - 1, &mut nod, &mut stack);
    }
    while let Some(p) = stack.pop() {
        let p = p as usize;
        let x = p % w;
        if x > 0 {
            seed(p - 1, &mut nod, &mut stack);
        }
        if x + 1 < w {
            seed(p + 1, &mut nod, &mut stack);
        }
        if p >= w {
            seed(p - w, &mut nod, &mut stack);
        }
        if p + w < w * h {
            seed(p + w, &mut nod, &mut stack);
        }
    }
    // one pixel of growth eats the JPEG fringe between the grey and the photo
    let mut out = nod.clone();
    for r in 0..h {
        for c in 0..w {
            let p = r * w + c;
            if nod[p] {
                continue;
            }
            out[p] = (c > 0 && nod[p - 1]) || (c + 1 < w && nod[p + 1]) || (r > 0 && nod[p - w]) || (r + 1 < h && nod[p + w]);
        }
    }
    out
}

/// Per-channel statistics and the half-way mapping built from them.
pub struct Grade {
    pub n: u64,
    pub mean_naip: [f64; 3],
    pub sd_naip: [f64; 3],
    pub mean_site: [f64; 3],
    pub sd_site: [f64; 3],
    pub blend: f64,
    pub lut: [[u8; 256]; 3],
}

impl Grade {
    pub fn identity() -> Grade {
        let mut lut = [[0u8; 256]; 3];
        for l in lut.iter_mut() {
            for (i, v) in l.iter_mut().enumerate() {
                *v = i as u8;
            }
        }
        Grade { n: 0, mean_naip: [0.0; 3], sd_naip: [0.0; 3], mean_site: [0.0; 3], sd_site: [0.0; 3], blend: 0.0, lut }
    }

    pub fn from_stats(n: u64, mean_naip: [f64; 3], sd_naip: [f64; 3], mean_site: [f64; 3], sd_site: [f64; 3], blend: f64) -> Grade {
        let mut lut = [[0u8; 256]; 3];
        for k in 0..3 {
            for (i, v) in lut[k].iter_mut().enumerate() {
                let x = i as f64;
                let graded = (x - mean_naip[k]) * (sd_site[k] / sd_naip[k]) + mean_site[k];
                *v = (x + blend * (graded - x)).round().clamp(0.0, 255.0) as u8;
            }
        }
        Grade { n, mean_naip, sd_naip, mean_site, sd_site, blend, lut }
    }

    pub fn apply(&self, im: &mut Img) {
        im.px.par_chunks_mut(3 * 4096).for_each(|ch| {
            for p in ch.chunks_exact_mut(3) {
                for k in 0..3 {
                    p[k] = self.lut[k][p[k] as usize];
                }
            }
        });
    }

    pub fn describe(&self) -> String {
        if self.n == 0 {
            return "no colour grade (site orthophoto not found)".into();
        }
        let f = |a: [f64; 3]| format!("{:.1}/{:.1}/{:.1}", a[0], a[1], a[2]);
        format!(
            "colour graded {:.0}% of the way towards the survey's site orthophoto over {} shared 4-ft pixels (land only): R/G/B mean NAIP {} -> site {}, sd NAIP {} -> site {}",
            self.blend * 100.0,
            self.n,
            f(self.mean_naip),
            f(self.mean_site),
            f(self.sd_naip),
            f(self.sd_site)
        )
    }
}

/// The survey photograph resampled to the near mosaic's 4-ft pixels: each
/// photo pixel's centre is accumulated into the mosaic pixel that holds it.
/// Returns the averaged colour per mosaic pixel (None where the photo has
/// fewer than 4 clean pixels there).
fn site_at_near(repo: &Path, near: &Src) -> R<Option<Vec<Option<[u8; 3]>>>> {
    let (jp, ip) = (repo.join("data/ortho_site.json"), repo.join("data/ortho_site.jpg"));
    if !jp.exists() || !ip.exists() {
        return Ok(None);
    }
    let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(&jp).map_err(|e| format!("ortho_site.json: {e}"))?).map_err(|e| format!("ortho_site.json: {e}"))?;
    let (ox0, oy0, ox1, oy1) = (num(&j, "x0")?, num(&j, "y0")?, num(&j, "x1")?, num(&j, "y1")?);
    let im = decode_jpeg(&fs::read(&ip).map_err(|e| format!("ortho_site.jpg: {e}"))?, "ortho_site.jpg")?;
    let mask = nodata_mask(&im);
    // the json gives the AREA the image covers, so pixel (i, j) is centred half a pixel in
    let (rx, ry) = ((ox1 - ox0) / im.w as f64, (oy1 - oy0) / im.h as f64);
    let (nw, nh) = (near.img.w, near.img.h);
    let ytop = near.y0 + (nh as i64 * near.res) as f64;
    let mut sum = vec![[0u32; 4]; nw * nh];
    for r in 0..im.h {
        let y = oy1 - (r as f64 + 0.5) * ry;
        let nr = ((ytop - y) / near.res as f64).floor();
        if nr < 0.0 || nr >= nh as f64 {
            continue;
        }
        for c in 0..im.w {
            if mask[r * im.w + c] {
                continue;
            }
            let x = ox0 + (c as f64 + 0.5) * rx;
            let nc = ((x - near.x0) / near.res as f64).floor();
            if nc < 0.0 || nc >= nw as f64 {
                continue;
            }
            let s = &mut sum[nr as usize * nw + nc as usize];
            let p = im.get(c, r);
            s[0] += p[0] as u32;
            s[1] += p[1] as u32;
            s[2] += p[2] as u32;
            s[3] += 1;
        }
    }
    Ok(Some(sum.into_iter().map(|s| (s[3] >= 4).then(|| [0, 1, 2].map(|k| ((s[k] as f64) / s[3] as f64).round() as u8))).collect()))
}

/// Is the near mosaic pixel (c, r-from-north) water? The nearest near node at
/// or below the water level says so.
fn near_px_water(near: &Src, water: f64, c: usize, r: usize) -> bool {
    let x = near.x0 + (c as f64 + 0.5) * near.res as f64;
    let y = near.y0 + ((near.img.h - r) as f64 - 0.5) * near.res as f64;
    let i = ((x - near.x0) / near.cell as f64).round() as i64;
    let j = ((y - near.y0) / near.cell as f64).round() as i64;
    if i < 0 || j < 0 || i >= near.w || j >= near.h {
        return false;
    }
    let v = near.raw[(j * near.w + i) as usize];
    v != 0 && near.elev(v) <= water
}

fn grade_from(near: &Src, site: &[Option<[u8; 3]>], water: f64) -> Grade {
    let (mut n, mut sn, mut qn, mut ss, mut qs) = (0u64, [0f64; 3], [0f64; 3], [0f64; 3], [0f64; 3]);
    for r in 0..near.img.h {
        for c in 0..near.img.w {
            let Some(s) = site[r * near.img.w + c] else { continue };
            let p = near.img.get(c, r);
            // NAIP's own blank pixels are black
            if p.iter().max().copied().unwrap_or(0) < 3 || near_px_water(near, water, c, r) {
                continue;
            }
            n += 1;
            for k in 0..3 {
                sn[k] += p[k] as f64;
                qn[k] += (p[k] as f64).powi(2);
                ss[k] += s[k] as f64;
                qs[k] += (s[k] as f64).powi(2);
            }
        }
    }
    if n < 1000 {
        return Grade::identity();
    }
    let nf = n as f64;
    let mean = |s: [f64; 3]| s.map(|v| v / nf);
    let (mn, ms) = (mean(sn), mean(ss));
    let sd = |q: [f64; 3], m: [f64; 3]| [0, 1, 2].map(|k| (q[k] / nf - m[k] * m[k]).max(1e-6).sqrt());
    Grade::from_stats(n, mn, sd(qn, mn), ms, sd(qs, ms), GRADE_BLEND)
}

// -------------------------------------------------------------------- world

pub struct World {
    pub wo: [f64; 2],
    pub near: Src,
    pub far: Src,
    /// `[near, far]` on the world lattice, in the `w` encoding.
    pub grids: Vec<Grid>,
    pub water: f32,
    pub water_note: String,
    pub grade: Grade,
}

/// `Ok(None)` when `data/world/` is not there.
pub fn load(repo: &Path, origin: [f64; 2], grade_check: Option<&str>) -> R<Option<World>> {
    let dir = repo.join("data/world");
    let jp = dir.join("world.json");
    if !jp.exists() {
        return Ok(None);
    }
    let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(&jp).map_err(|e| format!("world.json: {e}"))?).map_err(|e| format!("world.json: {e}"))?;
    if [num(&j["origin"], "OX")?, num(&j["origin"], "OY")?] != origin {
        return Err(format!("world.json origin {:?} is not the pack origin {origin:?}", j["origin"]));
    }
    let wo = [origin[0] - WO_BACK, origin[1] - WO_BACK];
    let (near, far) = rayon::join(|| load_src(&dir, &j, "near"), || load_src(&dir, &j, "far"));
    let (mut near, mut far) = (near?, far?);
    for s in [&near, &far] {
        if s.raw.iter().any(|&v| v != 0 && requant(v, s.zmin, s.step).is_err()) {
            return Err(format!("{}: a value does not fit the world encoding", s.name));
        }
    }
    let grids = vec![world_grid(&near, wo)?, world_grid(&far, wo)?];

    // the lake: the most common elevation of the near grid, in 0.05-ft bins
    let bin = 0.05;
    let el: Vec<f64> = near.raw.iter().filter(|&&v| v != 0).map(|&v| near.elev(v)).collect();
    let lo = el.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = el.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let mut hist = vec![0u64; ((hi - lo) / bin).floor() as usize + 2];
    for e in &el {
        hist[((e - lo) / bin + 1e-6).floor() as usize] += 1;
    }
    let (b0, b1, cnt) = water_band(&hist);
    let (e0, e1) = (lo + b0 as f64 * bin, lo + b1 as f64 * bin);
    let water = (e1 + 0.25) as f32;
    let acres = cnt as f64 * (near.cell * near.cell) as f64 / 43560.0;
    let water_note = format!("water at {water:.2} ft: band {e0:.2}..{e1:.2} ft ({} bins), {cnt} near nodes, {acres:.0} acres", b1 - b0 + 1);

    let site = site_at_near(repo, &near)?;
    let grade = match &site {
        Some(s) => grade_from(&near, s, water as f64),
        None => Grade::identity(),
    };
    if let (Some(prefix), Some(s)) = (grade_check, &site) {
        write_grade_check(prefix, &near, s, &grade)?;
    }
    grade.apply(&mut near.img);
    grade.apply(&mut far.img);
    Ok(Some(World { wo, near, far, grids, water, water_note, grade }))
}

/// Before/after pictures of the survey and its surroundings at 8 ft/px: the
/// public imagery as fetched and as graded, the survey photograph pasted over
/// both where it has pixels, so the seam can be judged by eye.
fn write_grade_check(prefix: &str, near: &Src, site: &[Option<[u8; 3]>], g: &Grade) -> R<()> {
    let (mut c0, mut c1, mut r0, mut r1) = (usize::MAX, 0, usize::MAX, 0);
    for r in 0..near.img.h {
        for c in 0..near.img.w {
            if site[r * near.img.w + c].is_some() {
                c0 = c0.min(c);
                c1 = c1.max(c);
                r0 = r0.min(r);
                r1 = r1.max(r);
            }
        }
    }
    let m = 375; // 1,500 ft of margin
    let (c0, r0) = (c0.saturating_sub(m) & !1, r0.saturating_sub(m) & !1);
    let (c1, r1) = ((c1 + m).min(near.img.w - 2), (r1 + m).min(near.img.h - 2));
    let (w, h) = ((c1 - c0) / 2, (r1 - r0) / 2);
    for (tag, grade) in [("before", false), ("after", true)] {
        let mut px = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 3];
                for (dc, dr) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (c, r) = (c0 + 2 * x + dc, r0 + 2 * y + dr);
                    let p = match site[r * near.img.w + c] {
                        Some(s) => s,
                        None => {
                            let p = near.img.get(c, r);
                            if grade {
                                [0, 1, 2].map(|k| g.lut[k][p[k] as usize])
                            } else {
                                p
                            }
                        }
                    };
                    for k in 0..3 {
                        acc[k] += p[k] as u32;
                    }
                }
                for k in 0..3 {
                    px[(y * w + x) * 3 + k] = ((acc[k] + 2) / 4) as u8;
                }
            }
        }
        let path = format!("{prefix}_{tag}.jpg");
        fs::write(&path, encode_jpeg(&px, w, h)).map_err(|e| format!("{path}: {e}"))?;
        println!("grade check picture: {path}");
    }
    Ok(())
}

// ----------------------------------------------------------- height tiles

/// True when at least one cell of the tile has all four corners with data.
/// A tile whose data is only a shared edge draws nothing, and its neighbour
/// across that edge carries the same nodes, so such a tile is not emitted.
pub fn has_full_cell(d: &[u16]) -> bool {
    let n = NODES as usize;
    (0..n - 1).any(|j| (0..n - 1).any(|i| d[j * n + i] != 0 && d[j * n + i + 1] != 0 && d[(j + 1) * n + i] != 0 && d[(j + 1) * n + i + 1] != 0))
}

impl World {
    pub fn build_heights(&self) -> Vec<Chunk> {
        let mut out = Vec::new();
        for (z, partial) in H_LEVELS {
            let src: Vec<&Grid> = if partial { vec![&self.grids[0]] } else { self.grids.iter().collect() };
            let mut built: Vec<Chunk> = candidates(&src, z)
                .par_iter()
                .filter_map(|&(x, y)| {
                    let (d, _) = eval_tile(&self.grids, z, x, y);
                    if !has_full_cell(&d) {
                        return None;
                    }
                    let bytes = HeightTile::new(z, x, y, WZMIN as f32, WSTEP as f32, d).to_bytes(DEFLATE);
                    Some(Chunk { layer: "w", z, x, y, name: chunk_name(&bytes), bytes })
                })
                .collect();
            out.append(&mut built);
        }
        out
    }

    /// Image chunks and the levels they fill, `(z, partial)`.
    pub fn build_images(&self) -> R<(Vec<Chunk>, Vec<(i32, bool)>)> {
        let lvl = |res: i64, what: &str| -> R<i32> {
            if res <= 0 || res & (res - 1) != 0 {
                return Err(format!("{what}: image resolution {res} ft is not a power of two"));
            }
            Ok(res.trailing_zeros() as i32)
        };
        let (nz, fz) = (lvl(self.near.res, "near")?, lvl(self.far.res, "far")?);
        if fz <= nz || fz > MAX_Z {
            return Err(format!("image levels: near {nz}, far {fz} — expected near < far <= {MAX_Z}"));
        }
        let mut chunks = Vec::new();
        let mut levels = Vec::new();
        let mut near = Canvas::of(&self.near, self.wo)?;
        let mut z = nz;
        while z < fz {
            chunks.extend(near.chunks(z));
            levels.push((z, true));
            near = near.half()?;
            z += 1;
        }
        let mut c = Canvas::of(&self.far, self.wo)?;
        c.overlay(&near);
        drop(near);
        loop {
            chunks.extend(c.chunks(z));
            levels.push((z, false));
            if z == MAX_Z {
                break;
            }
            c = c.half()?;
            z += 1;
        }
        Ok((chunks, levels))
    }
}

// ------------------------------------------------------------ image tiles

/// An image at one level of the world lattice: `x0, y0` = its south-west
/// corner in pixels of that level from WO.
pub struct Canvas {
    pub img: Img,
    pub x0: i64,
    pub y0: i64,
}

impl Canvas {
    fn of(s: &Src, wo: [f64; 2]) -> R<Canvas> {
        let (fx, fy) = ((s.x0 - wo[0]) / s.res as f64, (s.y0 - wo[1]) / s.res as f64);
        if fx.fract() != 0.0 || fy.fract() != 0.0 || fx < 0.0 || fy < 0.0 {
            return Err(format!("{}: mosaic corner is not on its level's pixel lattice from the world origin", s.name));
        }
        Ok(Canvas { img: s.img.clone(), x0: fx as i64, y0: fy as i64 })
    }

    /// The next level: 2 x 2 box averages, in plain sRGB values.
    pub fn half(&self) -> R<Canvas> {
        let (w, h) = (self.img.w, self.img.h);
        if w % 2 != 0 || h % 2 != 0 || self.x0 % 2 != 0 || self.y0 % 2 != 0 {
            return Err("canvas does not halve onto the next level's lattice".into());
        }
        let mut o = Img::new(w / 2, h / 2);
        let src = &self.img;
        o.px.par_chunks_mut(w / 2 * 3).enumerate().for_each(|(r, row)| {
            for c in 0..w / 2 {
                for k in 0..3 {
                    let a = |cc: usize, rr: usize| src.px[(rr * w + cc) * 3 + k] as u32;
                    row[c * 3 + k] = ((a(2 * c, 2 * r) + a(2 * c + 1, 2 * r) + a(2 * c, 2 * r + 1) + a(2 * c + 1, 2 * r + 1) + 2) / 4) as u8;
                }
            }
        });
        Ok(Canvas { img: o, x0: self.x0 / 2, y0: self.y0 / 2 })
    }

    /// Paint `top` over this canvas where it has pixels.
    pub fn overlay(&mut self, top: &Canvas) {
        for r in 0..top.img.h {
            let p = top.y0 + (top.img.h - 1 - r) as i64; // row from south
            let dr = p - self.y0;
            if dr < 0 || dr >= self.img.h as i64 {
                continue;
            }
            let rr = self.img.h - 1 - dr as usize;
            for c in 0..top.img.w {
                let dc = top.x0 + c as i64 - self.x0;
                if dc < 0 || dc >= self.img.w as i64 {
                    continue;
                }
                let (s, d) = ((r * top.img.w + c) * 3, (rr * self.img.w + dc as usize) * 3);
                self.img.px[d..d + 3].copy_from_slice(&top.img.px[s..s + 3]);
            }
        }
    }

    pub fn tiles(&self) -> Vec<(u32, u32)> {
        let t = TILE as i64;
        let mut out = Vec::new();
        for y in self.y0 / t..=(self.y0 + self.img.h as i64 - 1) / t {
            for x in self.x0 / t..=(self.x0 + self.img.w as i64 - 1) / t {
                out.push((x as u32, y as u32));
            }
        }
        out
    }

    /// The 256 x 256 RGB pixels of tile (x, y), row 0 = the tile's NORTH edge;
    /// black where the canvas has no pixel.
    pub fn cut(&self, tx: u32, ty: u32) -> Vec<u8> {
        let t = TILE as usize;
        let mut px = vec![0u8; t * t * 3];
        for r in 0..t {
            let p = ty as i64 * t as i64 + (t - 1 - r) as i64; // row from south
            let dr = p - self.y0;
            if dr < 0 || dr >= self.img.h as i64 {
                continue;
            }
            let sr = self.img.h - 1 - dr as usize;
            for c in 0..t {
                let sc = tx as i64 * t as i64 + c as i64 - self.x0;
                if sc < 0 || sc >= self.img.w as i64 {
                    continue;
                }
                let s = (sr * self.img.w + sc as usize) * 3;
                px[(r * t + c) * 3..(r * t + c) * 3 + 3].copy_from_slice(&self.img.px[s..s + 3]);
            }
        }
        px
    }

    fn chunks(&self, z: i32) -> Vec<Chunk> {
        self.tiles()
            .par_iter()
            .map(|&(x, y)| {
                let bytes = encode_jpeg(&self.cut(x, y), TILE as usize, TILE as usize);
                Chunk { layer: "world", z, x, y, name: chunk_name(&bytes), bytes }
            })
            .collect()
    }
}

// ------------------------------------------------------------------ verify

/// The height rule for the world stack, restated: world feet in f64, the raw
/// file values read row 0 = south, requantised on the spot.
fn rule_ref(w: &World, wx: f64, wy: f64) -> u16 {
    for s in [&w.near, &w.far] {
        let fi = (wx - s.x0) / s.cell as f64;
        let fj = (wy - s.y0) / s.cell as f64;
        if fi != fi.floor() || fj != fj.floor() || fi < 0.0 || fj < 0.0 || fi >= s.w as f64 || fj >= s.h as f64 {
            continue;
        }
        let v = s.raw[fj as usize * s.w as usize + fi as usize];
        if v != 0 {
            return requant(v, s.zmin, s.step).unwrap_or(u16::MAX);
        }
    }
    0
}

fn mean_rgb(px: &[u8], w: usize, c0: usize, r0: usize, cw: usize, rh: usize) -> [f64; 3] {
    let mut s = [0f64; 3];
    for r in r0..r0 + rh {
        for c in c0..c0 + cw {
            for k in 0..3 {
                s[k] += px[(r * w + c) * 3 + k] as f64;
            }
        }
    }
    s.map(|v| v / (cw * rh) as f64)
}

pub fn verify(w: &World, out: &Path, hchunks: &[Chunk], ichunks: &[Chunk]) -> bool {
    let mut ok = true;

    // 5. every w tile, re-read from disk, against the restated rule
    let res: Vec<(usize, String)> = hchunks
        .par_iter()
        .map(|c| {
            let b = fs::read(out.join(format!("http/{}.bin", c.name))).unwrap_or_default();
            let t = match HeightTile::from_bytes(&b) {
                Ok(t) => t,
                Err(e) => return ((NODES * NODES) as usize, format!("{}: {e}", c.name)),
            };
            if (t.z, t.x, t.y) != (c.z, c.x, c.y) || t.zmin != WZMIN as f32 || t.step != WSTEP as f32 {
                return (1, format!("w/{}/{}/{}: header {}/{}/{} zmin {} step {}", c.z, c.x, c.y, t.z, t.x, t.y, t.zmin, t.step));
            }
            let s = (1i64 << c.z) as f64;
            let mut n = 0;
            for j in 0..NODES {
                for i in 0..NODES {
                    let wx = w.wo[0] + ((c.x * TILE + i) as f64) * s;
                    let wy = w.wo[1] + ((c.y * TILE + j) as f64) * s;
                    if t.at(i, j) != rule_ref(w, wx, wy) {
                        n += 1;
                    }
                }
            }
            (n, String::new())
        })
        .collect();
    let bad: usize = res.iter().map(|r| r.0).sum();
    println!("5. re-read {} world height chunks x {} nodes: {} mismatches", hchunks.len(), NODES * NODES, bad);
    for r in res.iter().filter(|r| !r.1.is_empty()).take(5) {
        println!("   {}", r.1);
    }
    ok &= bad == 0;

    // 6. every world image tile decodes at 256 x 256
    let dec: Vec<(i32, u32, u32, R<Img>)> = ichunks
        .par_iter()
        .map(|c| {
            let b = fs::read(out.join(format!("http/{}.bin", c.name))).unwrap_or_default();
            (c.z, c.x, c.y, decode_jpeg(&b, &c.name))
        })
        .collect();
    let mut bad6 = 0;
    let mut per: std::collections::BTreeMap<i32, usize> = Default::default();
    for (z, x, y, d) in &dec {
        *per.entry(*z).or_default() += 1;
        match d {
            Ok(im) if im.w == 256 && im.h == 256 => {}
            Ok(im) => {
                bad6 += 1;
                println!("   world/{z}/{x}/{y}: {}x{}", im.w, im.h);
            }
            Err(e) => {
                bad6 += 1;
                println!("   world/{z}/{x}/{y}: {e}");
            }
        }
    }
    println!("6. decoded {} world image tiles ({}): {} not 256x256", dec.len(), per.iter().map(|(z, n)| format!("z{z} {n}")).collect::<Vec<_>>().join(", "), bad6);
    ok &= bad6 == 0;

    // 7. level-2 tiles against the graded near mosaic, addressed through world feet
    let res2 = 1i64 << 2;
    if w.near.res != res2 {
        println!("7. skipped: near imagery is not level 2");
        return ok;
    }
    let l2: Vec<&(i32, u32, u32, R<Img>)> = dec.iter().filter(|d| d.0 == 2).collect();
    let span = TILE as f64 * res2 as f64;
    let ytop = w.near.y0 + (w.near.img.h as i64 * w.near.res) as f64;
    // the tile's west/north corner in mosaic pixels, from world feet
    let src_at = |tx: u32, ty: u32| -> (usize, usize) {
        let west = w.wo[0] + tx as f64 * span;
        let north = w.wo[1] + (ty + 1) as f64 * span;
        (((west - w.near.x0) / res2 as f64) as usize, ((ytop - north) / res2 as f64) as usize)
    };
    let mut rng = Rng(0x5DEE_CE66_D1CE_4E5B);
    let (mut worst, mut bad7) = (0f64, 0);
    let n7 = 50.min(l2.len());
    for _ in 0..n7 {
        let (_, tx, ty, im) = l2[rng.below(l2.len() as u64) as usize];
        let im = im.as_ref().unwrap();
        let (c0, r0) = src_at(*tx, *ty);
        let a = mean_rgb(&im.px, 256, 0, 0, 256, 256);
        let b = mean_rgb(&w.near.img.px, w.near.img.w, c0, r0, 256, 256);
        let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
        worst = worst.max(d);
        // a tile cut from the wrong place differs by tens of levels; the JPEG's own
        // round trip moves a dark tile's mean by up to about three
        bad7 += (d > 6.0) as usize;
    }
    println!("7. {n7} random level-2 tiles: mean colour vs graded source, worst |d| {worst:.2} per channel, {bad7} over 6");
    ok &= bad7 == 0;

    // 8. orientation: the level-2 tile whose source north and south halves
    //    differ most must show the north half at the top of the image
    let mut best: Option<(f64, &Img, [f64; 3], [f64; 3])> = None;
    for (_, tx, ty, im) in &l2 {
        let (c0, r0) = src_at(*tx, *ty);
        let n = mean_rgb(&w.near.img.px, w.near.img.w, c0, r0, 256, 128);
        let s = mean_rgb(&w.near.img.px, w.near.img.w, c0, r0 + 128, 256, 128);
        let d: f64 = (0..3).map(|k| (n[k] - s[k]).abs()).sum();
        if best.as_ref().map_or(true, |b| d > b.0) {
            best = Some((d, im.as_ref().unwrap(), n, s));
        }
    }
    if let Some((d, im, n, s)) = best {
        let top = mean_rgb(&im.px, 256, 0, 0, 256, 128);
        let bot = mean_rgb(&im.px, 256, 0, 128, 256, 128);
        let dn: f64 = (0..3).map(|k| (top[k] - n[k]).abs()).fold(0.0, f64::max);
        let ds: f64 = (0..3).map(|k| (top[k] - s[k]).abs()).fold(0.0, f64::max);
        let db: f64 = (0..3).map(|k| (bot[k] - s[k]).abs()).fold(0.0, f64::max);
        let pass = dn <= 3.0 && db <= 3.0 && ds > 10.0;
        println!(
            "8. orientation: tile with north/south contrast {d:.0}: top half vs source north |d| {dn:.2}, bottom vs south {db:.2}, top vs south {ds:.1} — {}",
            if pass { "north is up" } else { "FAILED" }
        );
        ok &= pass;
    }
    ok
}

// ------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn src(name: &str, x0: f64, y0: f64, cell: i64, w: i64, h: i64, zmin: f64, step: f64, f: impl Fn(i64, i64) -> u16) -> Src {
        let mut raw = Vec::new();
        for j in 0..h {
            for i in 0..w {
                raw.push(f(i, j)); // row 0 = south, as the files are
            }
        }
        Src { name: name.into(), x0, y0, cell, w, h, zmin, step, raw, res: 4, img: Img::new(1, 1) }
    }

    #[test]
    fn requantisation() {
        assert_eq!(requant(0, 1121.0, 0.05).unwrap(), 0);
        // 1121 ft = (1121 - 700) / 0.1 + 1
        assert_eq!(requant(1, 1121.0, 0.05).unwrap(), 4211);
        // 1121.05 is a half step: rounds up
        assert_eq!(requant(2, 1121.0, 0.05).unwrap(), 4212);
        assert_eq!(requant(3, 1121.0, 0.05).unwrap(), 4212);
        // 719 + 10 * 0.1 = 720.0 -> 201
        assert_eq!(requant(11, 719.0, 0.1).unwrap(), 201);
        assert!(requant(1, 650.0, 0.1).is_err());
        assert!(requant(1, 7300.0, 0.1).is_err());
    }

    #[test]
    fn world_height_rule() {
        let wo = [1000.0, 2000.0];
        // near: 8-ft nodes from (64, 64), 5 x 5; far: 64-ft nodes from (0, 0), 4 x 4
        let near = src("near", 1064.0, 2064.0, 8, 5, 5, 700.0, 0.1, |i, j| 100 + (j * 5 + i) as u16);
        let far = src("far", 1000.0, 2000.0, 64, 4, 4, 700.0, 0.1, |i, j| if (i, j) == (3, 3) { 0 } else { 500 + (j * 4 + i) as u16 });
        let g = vec![world_grid(&near, wo).unwrap(), world_grid(&far, wo).unwrap()];
        // both have a node at (64, 64): near wins
        assert_eq!(super::super::sample(&g, 64, 64).0, requant(100, 700.0, 0.1).unwrap());
        // near node only: (72, 64) = near (1, 0)
        assert_eq!(super::super::sample(&g, 72, 64).0, requant(101, 700.0, 0.1).unwrap());
        // only far: (128, 0) = far (2, 0)
        assert_eq!(super::super::sample(&g, 128, 0).0, requant(502, 700.0, 0.1).unwrap());
        // neither: off both lattices, and far's own no-data node
        assert_eq!(super::super::sample(&g, 136, 0).0, 0);
        assert_eq!(super::super::sample(&g, 192, 192).0, 0);
        // the verifier's restatement agrees everywhere
        let w = World { wo, near, far, grids: g.clone(), water: 0.0, water_note: String::new(), grade: Grade::identity() };
        for dy in (-8..240).step_by(8) {
            for dx in (-8..240).step_by(8) {
                assert_eq!(super::super::sample(&g, dx, dy).0, rule_ref(&w, wo[0] + dx as f64, wo[1] + dy as f64), "{dx},{dy}");
            }
        }
    }

    #[test]
    fn water_band_finder() {
        let mut h = vec![0u64; 40];
        for (i, v) in h.iter_mut().enumerate() {
            *v = 100 + (i as u64 % 7) * 10; // land: everywhere a little
        }
        h[20] = 100_000; // the lake's flat surface
        h[19] = 30_000;
        h[21] = 5_000;
        h[22] = 2_000; // exactly 2 % of the peak: kept
        h[23] = 1_999; // under: stops here
        h[18] = 1_000;
        assert_eq!(water_band(&h), (19, 22, 137_000));
    }

    #[test]
    fn image_tile_addressing_north_up() {
        // a 600 x 520 canvas whose south-west corner is pixel (300, 200) from WO
        let mut img = Img::new(600, 520);
        // marker at world pixel (q, p) = (555, 470): column q - 300, row-from-south p - 200
        let (q, p) = (555i64, 470i64);
        let (c, r) = ((q - 300) as usize, 520 - 1 - (p - 200) as usize);
        img.px[(r * 600 + c) * 3..(r * 600 + c) * 3 + 3].copy_from_slice(&[255, 10, 20]);
        let cv = Canvas { img, x0: 300, y0: 200 };
        let tiles = cv.tiles();
        assert_eq!(tiles, vec![(1, 0), (2, 0), (3, 0), (1, 1), (2, 1), (3, 1), (1, 2), (2, 2), (3, 2)]);
        let (tx, ty) = ((q / 256) as u32, (p / 256) as u32);
        assert_eq!((tx, ty), (2, 1));
        let t = cv.cut(tx, ty);
        // inside the tile: column q % 256, image row from the NORTH edge 255 - p % 256
        let (ic, ir) = ((q % 256) as usize, 255 - (p % 256) as usize);
        assert_eq!(&t[(ir * 256 + ic) * 3..(ir * 256 + ic) * 3 + 3], &[255, 10, 20]);
        assert_eq!(t.chunks_exact(3).filter(|p| p[0] == 255).count(), 1);
        // and it is nowhere in the other tiles
        for &(x, y) in &tiles {
            if (x, y) != (tx, ty) {
                assert!(cv.cut(x, y).chunks_exact(3).all(|p| p[0] != 255));
            }
        }
        // halving keeps it in the same place at half the resolution
        let h = cv.half().unwrap();
        let t2 = h.cut((q / 2 / 256) as u32, (p / 2 / 256) as u32);
        let (ic, ir) = (((q / 2) % 256) as usize, 255 - ((p / 2) % 256) as usize);
        assert!(t2[(ir * 256 + ic) * 3] > 50);
    }

    #[test]
    fn edge_only_tiles_are_not_full() {
        let n = NODES as usize;
        let mut d = vec![0u16; n * n];
        for j in 0..n {
            d[j * n] = 5; // the west column only
        }
        assert!(!has_full_cell(&d));
        d[1] = 5;
        d[n + 1] = 5;
        assert!(has_full_cell(&d));
    }

    #[test]
    fn grey_border_is_masked_but_grey_inside_is_kept() {
        let mut im = Img::new(20, 20);
        for p in im.px.chunks_exact_mut(3) {
            p.copy_from_slice(&[192, 192, 192]);
        }
        for r in 5..15 {
            for c in 5..15 {
                let o = (r * 20 + c) * 3;
                im.px[o..o + 3].copy_from_slice(if (r, c) == (10, 10) { &[192, 192, 192] } else { &[60, 120, 40] });
            }
        }
        let m = nodata_mask(&im);
        assert!(m[0] && m[4 * 20 + 4]);
        assert!(m[5 * 20 + 5]); // grown by one into the photo
        assert!(!m[7 * 20 + 7] && !m[10 * 20 + 10]);
    }
}
