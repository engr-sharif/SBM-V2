//! Earlier photographs of the site (`data/past/`, made by `tools/past/build_past.py` from public
//! sources): each a layer of kind `"past"`, its tiles passed through as they are, and one keyed
//! chunk, `past`, that says what each is, when it was taken, whose it is and how it was laid.
//!
//! None of it travels in the boot bundle, and nothing asks for it until a year is looked at.

use crate::{chunk_name, Grid, R};
use sbmm_core::pack::{read_bundle, tile_key, Layer, Level, Manifest, TileRef};
use sbmm_core::past::{KIND, PX};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// The key of the list of them.
pub const LIST: &str = "past";
/// What all of them together may weigh.
const MOST: usize = 20_000_000;

pub struct Past {
    /// `(layer, level, x, y, file name, bytes)`.
    pub tiles: Vec<(String, i32, u32, u32, String, Vec<u8>)>,
    pub layers: BTreeMap<String, Layer>,
    pub list: Vec<u8>,
}

fn source(repo: &Path) -> R<Option<serde_json::Value>> {
    let Ok(text) = fs::read_to_string(repo.join("data/past/past.json")) else { return Ok(None) };
    serde_json::from_str(&text).map(Some).map_err(|e| format!("data/past/past.json: {e}"))
}

pub fn build(repo: &Path) -> R<Option<Past>> {
    let Some(j) = source(repo)? else { return Ok(None) };
    if j["tile_px"].as_u64() != Some(PX as u64) {
        return Err(format!("data/past/past.json: tiles of {} pixels, the engine reads {PX}", j["tile_px"]));
    }
    let mut out = Past { tiles: Vec::new(), layers: BTreeMap::new(), list: Vec::new() };
    let mut list = Vec::new();
    for p in j["photographs"].as_array().ok_or("data/past/past.json: no photographs")? {
        let text = |k: &str| p[k].as_str().map(str::to_string).ok_or(format!("data/past/past.json: a photograph without '{k}'"));
        let (id, file) = (text("id")?, text("file")?);
        let blob = fs::read(repo.join("data/past").join(&file)).map_err(|e| format!("data/past/{file}: {e}"))?;
        let mut levels: BTreeMap<i32, Level> = BTreeMap::new();
        for (key, b) in read_bundle(&blob).map_err(|e| format!("data/past/{file}: {e}"))? {
            let n: Vec<i64> = key.split('/').filter_map(|s| s.parse().ok()).collect();
            let [z, x, y] = n[..] else { return Err(format!("data/past/{file}: a tile called '{key}'")) };
            let name = chunk_name(b);
            levels.entry(z as i32).or_insert_with(|| Level { cell: 0.5 * (2.0f64).powi(z as i32), partial: true, tiles: Vec::new() }).tiles.push(TileRef(x as u32, y as u32, b.len() as u32, name.clone()));
            out.tiles.push((id.clone(), z as i32, x as u32, y as u32, name, b.to_vec()));
        }
        for l in levels.values_mut() {
            l.tiles.sort_by_key(|t| (t.1, t.0));
        }
        out.layers.insert(id.clone(), Layer { kind: KIND.into(), mime: Some("image/jpeg".into()), zmin: 0.0, step: 0.0, levels, origin: None, water: None });
        list.push(serde_json::json!({
            "id": id, "label": text("label")?, "date": text("date")?, "what": text("what")?, "by": text("by")?, "source": text("source")?, "via": text("via")?,
            "licence": text("licence")?, "native": text("native")?, "pixel_ft": p["pixel_ft"], "placed": p["placed"], "within_ft": p["within_ft"],
        }));
    }
    out.list = serde_json::to_string(&list).map_err(|e| e.to_string())?.into_bytes();
    Ok(Some(out))
}

/// Every tile as it is on the disk: what `data/past` has, a picture of the size the engine reads, one
/// of a pyramid that reaches the whole site, over every place the survey has ground; and dated, sourced,
/// left out of the boot bundle, and no heavier together than was allowed.
pub fn verify(repo: &Path, out: &Path, man: &Manifest, stack: &[Grid]) -> R<bool> {
    let Some(p) = build(repo)? else {
        println!("earlier photographs: none in data/past");
        return Ok(!man.layers.values().any(|l| l.kind == KIND));
    };
    let mut bad: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (layer, z, x, y, name, bytes) in &p.tiles {
        let key = tile_key(layer, *z, *x, *y);
        total += bytes.len();
        if fs::read(out.join(format!("http/{name}.bin"))).ok().as_ref() != Some(bytes) {
            bad.push(format!("{key}: not on the disk as it was made"));
        }
        let mut d = jpeg_decoder::Decoder::new(&bytes[..]);
        match d.read_info().ok().and_then(|()| d.info()) {
            Some(i) if (i.width as u32, i.height as u32) == (PX, PX) => {}
            i => bad.push(format!("{key}: {:?}", i.map(|i| (i.width, i.height)))),
        }
        if man.boot.contains(&key) {
            bad.push(format!("{key}: in the boot bundle"));
        }
    }
    // where the survey has ground, looked at every 64 ft: the finest level of each has a tile over it, and so has every level above
    let site = stack.last().ok_or("no grids")?;
    let step = 64 / site.cell;
    let ground: Vec<(i64, i64)> = (0..site.h / step).flat_map(|j| (0..site.w / step).map(move |i| (i * 64, j * 64))).map(|(a, b)| (site.ox + a, site.oy + b)).filter(|&(a, b)| site.at(a, b).is_some()).collect();
    for (id, l) in &p.layers {
        if man.layers.get(id) != Some(l) {
            bad.push(format!("{id}: not in the manifest as it was made"));
        }
        for (z, lv) in &l.levels {
            let has: std::collections::HashSet<(u32, u32)> = lv.tiles.iter().map(|t| (t.0, t.1)).collect();
            let side = 256i64 << z;
            let bare = ground.iter().filter(|(a, b)| !has.contains(&((a / side) as u32, (b / side) as u32))).count();
            if bare > 0 {
                bad.push(format!("{id} level {z}: {bare} of {} places on the ground have no tile", ground.len()));
            }
        }
        if l.levels.iter().next_back().map(|(_, v)| v.tiles.len()) != Some(1) {
            bad.push(format!("{id}: no one tile holds the whole site"));
        }
    }
    let list: Vec<serde_json::Value> = serde_json::from_slice(&p.list).map_err(|e| e.to_string())?;
    let mut last = String::new();
    for e in &list {
        let date = e["date"].as_str().unwrap_or("");
        if date.len() != 10 || date <= last.as_str() || !e["licence"].as_str().unwrap_or("").starts_with("Public domain") || !e["within_ft"].is_number() {
            bad.push(format!("{}: its date, licence or place is not said", e["id"]));
        }
        last = date.to_string();
    }
    if total > MOST {
        bad.push(format!("{total} bytes, over {MOST}"));
    }
    println!(
        "earlier photographs: {} from {} to {}, {} tiles, {:.2} MB, over {} places the survey has ground: {}",
        list.len(), list.first().map_or("", |e| e["date"].as_str().unwrap_or("")), last, p.tiles.len(), total as f64 / 1e6, ground.len(),
        if bad.is_empty() { "ok".to_string() } else { bad.iter().take(8).cloned().collect::<Vec<_>>().join("; ") }
    );
    Ok(bad.is_empty())
}
