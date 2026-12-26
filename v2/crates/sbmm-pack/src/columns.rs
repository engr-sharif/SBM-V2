//! The holes as columns: every boring, test pit and well that has a depth,
//! stood in the ground the grids give under it, as the one chunk `c/columns`
//! (`sbmm_core::columns` has the chunk, the two rules for a hole's bands, and
//! the shapes).
//!
//! WHICH holes is the current app's rule for a depth stick (js/datasets.js): a
//! dataset that names a depth field and is not told otherwise (`style.stick3d`;
//! a dataset of wells or borings has sticks unless it says no), and of its
//! points those whose depth is a number above zero.
//!
//! WHAT a hole is made of is read here from two sources and nothing is worked
//! out beyond them: the 2025 logs' contacts (`data/borings_logs.json`), and the
//! laboratory's mercury by depth against its two levels
//! (`data/lab_metals.json`). The current app colours a logged hole's stick by
//! its strata's classes; a column is the LOGGED CONTACTS instead — what the app
//! leads with everywhere else, and what a fence's section draws.

use crate::layers::{jstr, read, Layer, J, LOGS_OF, LOGS_SRC, METALS_SRC};
use crate::{Grid, R};
use sbmm_core::catalog::Catalog;
use sbmm_core::columns::{self, Band, Columns, Hole};
use sbmm_core::vector::{VectorLayer, UNITS_PER_FT};
use std::collections::HashMap;
use std::path::Path;

/// The pack key of the columns.
pub const KEY: &str = "c/columns";

/// The dataset files, in the order they are baked and registered in.
fn files(repo: &Path) -> Vec<String> {
    let mut f: Vec<String> = match std::fs::read_dir(repo.join("data/datasets")) {
        Ok(rd) => rd.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|f| f.starts_with("ds_") && f.ends_with(".json")).collect(),
        Err(_) => Vec::new(),
    };
    f.sort();
    f
}

/// The mercury of one sample against the levels: `None` where it was not read.
fn mercury(sample: &J, rod: Option<f64>, pmb: Option<f64>) -> Option<u8> {
    sample.get("m").get("Hg").f().map(|v| columns::level(v, rod, pmb))
}

/// The columns, and each layer that has any told so. Answers the chunk, or
/// nothing where no dataset has holes with a depth.
pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2], layers: &mut [Layer]) -> R<Option<Vec<u8>>> {
    let logs = read(repo, LOGS_SRC)?;
    let logged: HashMap<&str, &J> = logs.iter().flat_map(|l| l.get("holes").arr()).filter_map(|h| Some((h.get("id").s()?, h))).collect();
    let metals = read(repo, METALS_SRC)?;
    let (rod, pmb) = (metals.as_ref().and_then(|m| m.get("levels").get("ROD").get("Hg").f()), metals.as_ref().and_then(|m| m.get("levels").get("PMB").get("Hg").f()));
    let mut out = Columns::default();
    let (mut left, mut by) = (0usize, [0usize; 3]);
    for f in files(repo) {
        let Some(d) = read(repo, &format!("data/datasets/{f}"))? else { continue };
        let pts = d.get("points").arr();
        let kind = d.get("kind").s().unwrap_or("generic");
        let sticks = match d.get("style").get("stick3d") {
            J::Bool(b) => *b,
            _ => matches!(kind, "wells" | "borings"),
        };
        let Some(field) = d.get("depthField").s().filter(|_| sticks && !pts.is_empty()) else { continue };
        // the layer the dataset became: its row is labelled with its name and how many points it has
        let label = format!("{} ({})", d.get("name").s().unwrap_or(""), pts.len());
        let Some(layer) = layers.iter_mut().find(|l| l.decl.sub.as_deref() == Some("Datasets") && l.decl.label == label) else {
            return Err(format!("{f}: no layer is labelled {label:?}"));
        };
        let with_logs = d.get("id").s() == Some(LOGS_OF);
        let li = out.layers.len() as u32;
        let before = out.holes.len();
        // (a point with no place is no feature: the features are counted as the layer was built)
        let mut feature = 0u32;
        for p in pts {
            let (Some(x), Some(y)) = (p.get("x").f(), p.get("y").f()) else { continue };
            feature += 1;
            let name = jstr(p.get("id"));
            let Some(deep) = p.get("a").get(field).f().filter(|v| *v > 0.0) else { continue };
            if layer.geom.features.get(feature as usize - 1).map(|g| g.label.as_str()) != Some(name.as_str()) {
                return Err(format!("{f}: point {name} is not feature {} of {}", feature - 1, layer.decl.id));
            }
            let Some(z) = crate::trees::ground(stack, origin, x, y) else {
                left += 1;
                continue;
            };
            let mut h = Hole { layer: li, feature: feature - 1, name: name.clone(), x, y, z: (z * 100.0).round() / 100.0, depth: deep, bands: Vec::new(), contact: None, water: None };
            let log = logged.get(name.as_str()).filter(|_| with_logs);
            let lab = metals.as_ref().map(|m| m.get("holes").get(&name).get("intervals").arr()).filter(|iv| !iv.is_empty());
            if let Some(log) = log {
                // the log's own depth is the hole's (the dataset's was made from it)
                h.depth = log.get("depth").f().filter(|v| *v > 0.0).unwrap_or(deep);
                let c = log.get("contacts");
                h.contact = c.get("native_contact").f();
                h.bands = columns::bands_logged(h.depth, h.contact, c.get("bedrock_top").f());
                let w = log.get("water");
                h.water = w.get("depth").f().filter(|_| w.get("encountered") == &J::Bool(true));
                by[0] += 1;
            } else if let Some(iv) = lab {
                let samples: Vec<(f64, f64, Option<u8>)> = iv.iter().filter_map(|s| Some((s.get("top").f()?, s.get("base").f()?, mercury(s, rod, pmb)))).collect();
                h.bands = columns::bands_sampled(h.depth, &samples);
                by[1] += 1;
            } else {
                h.bands = vec![Band(0.0, h.depth, columns::NOT_LOGGED)];
                by[2] += 1;
            }
            out.holes.push(h);
        }
        if out.holes.len() > before {
            out.layers.push(layer.decl.id.clone());
            layer.decl.columns = Some(KEY.into());
        }
    }
    if out.holes.is_empty() {
        println!("layers: columns: no dataset has holes with a depth");
        return Ok(None);
    }
    out.check()?;
    let bytes = out.to_json().into_bytes();
    println!("layers: columns: {} holes of {} layers ({} by their logged contacts, {} by mercury against the levels, {} not logged), {left} left out for want of ground, {} bytes", out.holes.len(), out.layers.len(), by[0], by[1], by[2], bytes.len());
    Ok(Some(bytes))
}

/// The packed columns against their sources, read here again by other code
/// (serde_json's own values, and each rule said a depth at a time rather than
/// a band at a time): every hole that should stand does and no other, each a
/// feature of its layer where the layer has it, on the ground the grids give
/// there; and down each, every quarter of a foot, the class the source gives
/// that depth. Answers what to print, or what is wrong.
pub fn verify(repo: &Path, stack: &[Grid], origin: [f64; 2], cat: &Catalog, file: &dyn Fn(&str) -> R<Vec<u8>>) -> R<String> {
    let json = |rel: &str| -> Option<serde_json::Value> { serde_json::from_str(&std::fs::read_to_string(crate::layers::source_of(repo, rel)).ok()?).ok() };
    let got = Columns::from_json(std::str::from_utf8(&file(KEY)?).map_err(|e| format!("{KEY}: {e}"))?)?;
    let told: Vec<&str> = cat.layers.iter().filter(|l| l.columns.as_deref() == Some(KEY)).map(|l| l.id.as_str()).collect();
    if cat.layers.iter().any(|l| l.columns.as_ref().is_some_and(|k| k != KEY)) || told.len() != got.layers.len() || got.layers.iter().any(|l| !told.contains(&l.as_str())) {
        return Err(format!("{KEY}: its layers are {:?}, the catalog's {told:?}", got.layers));
    }
    let logs = json(LOGS_SRC);
    let metals = json(METALS_SRC);
    let hg = |which: &str| metals.as_ref().and_then(|m| m["levels"][which]["Hg"].as_f64());
    let (rod, pmb) = (hg("ROD"), hg("PMB"));
    let (mut seen, mut depths, mut left, mut worst) = (0usize, 0usize, 0usize, 0.0f64);
    let mut kinds = [0usize; 3];
    for f in files(repo) {
        let Some(d) = json(&format!("data/datasets/{f}")) else { continue };
        let pts = d["points"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let sticks = d["style"]["stick3d"].as_bool().unwrap_or(matches!(d["kind"].as_str(), Some("wells" | "borings")));
        let Some(field) = d["depthField"].as_str().filter(|_| sticks) else { continue };
        let label = format!("{} ({})", d["name"].as_str().unwrap_or(""), pts.len());
        let Some(decl) = cat.layers.iter().find(|l| l.sub.as_deref() == Some("Datasets") && l.label == label) else { continue };
        let li = got.layers.iter().position(|l| *l == decl.id);
        let geom = VectorLayer::from_bytes(&file(&decl.chunk)?, origin).map_err(|e| format!("{}: {e}", decl.chunk))?;
        let mine: HashMap<&str, &Hole> = got.holes.iter().filter(|h| Some(h.layer as usize) == li).map(|h| (h.name.as_str(), h)).collect();
        let mut stand = 0usize;
        for p in pts {
            let (Some(x), Some(y), Some(name)) = (p["x"].as_f64(), p["y"].as_f64(), p["id"].as_str()) else { continue };
            let Some(deep) = p["a"][field].as_f64().filter(|v| *v > 0.0) else {
                if mine.contains_key(name) {
                    return Err(format!("{KEY}: {name} of {} has no depth and stands", decl.id));
                }
                continue;
            };
            let Some(z) = crate::trees::ground(stack, origin, x, y) else {
                left += 1;
                continue;
            };
            let h = *mine.get(name).ok_or(format!("{KEY}: {name} of {} does not stand", decl.id))?;
            stand += 1;
            // where the source has it, on the grids' ground, and the feature of its layer it says it is
            let feat = geom.features.get(h.feature as usize).filter(|g| g.label == name).and_then(|g| geom.coords.get(geom.parts.get(g.part0 as usize)?.start as usize));
            if (h.x - x).abs() > 1e-6 || (h.y - y).abs() > 1e-6 || !feat.is_some_and(|c| (c[0] - x).abs() <= 1.0 / UNITS_PER_FT && (c[1] - y).abs() <= 1.0 / UNITS_PER_FT) {
                return Err(format!("{KEY}: {name} is not where its source, or its layer's feature {}, has it", h.feature));
            }
            worst = worst.max((h.z - z).abs());
            let log = logs.as_ref().filter(|_| d["id"].as_str() == Some(LOGS_OF)).and_then(|l| l["holes"].as_array()?.iter().find(|q| q["id"].as_str() == Some(name)));
            let lab = metals.as_ref().and_then(|m| m["holes"][name]["intervals"].as_array()).filter(|iv| !iv.is_empty());
            let depth = log.and_then(|l| l["depth"].as_f64()).filter(|v| *v > 0.0).unwrap_or(deep);
            if (h.depth - depth).abs() > 1e-9 {
                return Err(format!("{KEY}: {name} is {} ft deep, its source {depth}", h.depth));
            }
            let (nc, rk) = (log.and_then(|l| l["contacts"]["native_contact"].as_f64()), log.and_then(|l| l["contacts"]["bedrock_top"].as_f64()));
            let water = log.filter(|l| l["water"]["encountered"].as_bool() == Some(true)).and_then(|l| l["water"]["depth"].as_f64());
            if h.contact != nc || h.water != water {
                return Err(format!("{KEY}: {name} states contact {:?} and water {:?}, its log {nc:?} and {water:?}", h.contact, h.water));
            }
            kinds[if log.is_some() { 0 } else if lab.is_some() { 1 } else { 2 }] += 1;
            // down the hole, the class of each depth as the source gives it
            let mut k = 0;
            loop {
                let at = (k as f64 + 0.5) * 0.25;
                if at >= depth {
                    break;
                }
                k += 1;
                // (within a hundredth of a foot of a contact a depth is either side's)
                if [nc, rk].iter().flatten().any(|c| (at - c).abs() <= 0.011) {
                    continue;
                }
                let want = if log.is_some() {
                    if nc.is_some_and(|c| at < c) {
                        columns::WASTE
                    } else if rk.is_none_or(|r| at < r) {
                        columns::NATIVE
                    } else {
                        columns::BEDROCK
                    }
                } else if let Some(iv) = lab {
                    let over = |lv: Option<f64>| iv.iter().any(|s| s["top"].as_f64().is_some_and(|t| t <= at) && s["base"].as_f64().is_some_and(|b| at < b) && s["m"]["Hg"].as_f64().is_some_and(|v| lv.is_some_and(|l| v > l)));
                    let read = iv.iter().any(|s| s["top"].as_f64().is_some_and(|t| t <= at) && s["base"].as_f64().is_some_and(|b| at < b) && s["m"]["Hg"].is_number());
                    if over(rod) {
                        columns::OVER_ROD
                    } else if over(pmb) {
                        columns::OVER_PMB
                    } else if read {
                        columns::BELOW
                    } else {
                        columns::NOT_SAMPLED
                    }
                } else {
                    columns::NOT_LOGGED
                };
                let is = Columns::class_at(h, at);
                if is != want {
                    return Err(format!("{KEY}: {name} at {at} ft is {}, its source says {}", columns::CLASSES[is as usize].0, columns::CLASSES[want as usize].0));
                }
                depths += 1;
            }
        }
        if stand != mine.len() {
            return Err(format!("{KEY}: {} holes of {} stand, {stand} in its source with a depth and ground under them", mine.len(), decl.id));
        }
        seen += stand;
    }
    if seen != got.holes.len() {
        return Err(format!("{KEY}: {} holes stand, {seen} in the sources", got.holes.len()));
    }
    if worst > 0.006 {
        return Err(format!("{KEY}: a hole stands {worst:.3} ft off the ground the grids give"));
    }
    Ok(format!("{} holes of {} layers ({} by their logged contacts, {} by mercury against the levels, {} not logged), {left} without ground left out; each where its source and its layer have it, on the grids' ground to {worst:.3} ft, and the source's class at {depths} depths", got.holes.len(), got.layers.len(), kinds[0], kinds[1], kinds[2]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    /// The datasets' layers and their columns, built from the repository's own data.
    fn built(r: &Path) -> (Vec<Layer>, Columns, Vec<Grid>, [f64; 2]) {
        let (stack, origin) = crate::load_grids(r).unwrap();
        let mut layers = crate::layers::datasets(r, &mut HashSet::new()).unwrap();
        let bytes = build(r, &stack, origin, &mut layers).unwrap().expect("the datasets have holes with a depth");
        (layers, Columns::from_json(std::str::from_utf8(&bytes).unwrap()).unwrap(), stack, origin)
    }

    #[test]
    fn every_logged_hole_stands_as_its_contacts_and_every_pit_as_its_mercury() {
        let r = repo();
        if !r.join(LOGS_SRC).exists() || !r.join("data/dem_site.json").exists() {
            eprintln!("no repo data beside the crate: skipped");
            return;
        }
        let (layers, cols, stack, origin) = built(&r);
        let src = |rel: &str| -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(r.join(rel)).unwrap()).unwrap() };
        let of = |name: &str, layer: &str| cols.holes.iter().find(|h| h.name == name && cols.layers[h.layer as usize].contains(layer)).unwrap_or_else(|| panic!("{name} does not stand"));

        // the logs: all of them, each band's ends the log's own contacts, read off the source
        let logs = src(LOGS_SRC);
        let holes = logs["holes"].as_array().unwrap();
        assert!(holes.len() >= 44);
        let mut waste = 0;
        for l in holes {
            let (name, depth) = (l["id"].as_str().unwrap(), l["depth"].as_f64().unwrap());
            let h = of(name, "soil_borings_2025");
            let (nc, rk) = (l["contacts"]["native_contact"].as_f64(), l["contacts"]["bedrock_top"].as_f64());
            let mut want: Vec<(f64, f64, u8)> = Vec::new();
            let a = nc.unwrap_or(0.0).min(depth);
            let b = rk.unwrap_or(depth).clamp(a, depth);
            if a > 0.01 {
                want.push((0.0, a, columns::WASTE));
                waste += 1;
            }
            if b - a > 0.01 {
                want.push((if a > 0.01 { a } else { 0.0 }, b, columns::NATIVE));
            }
            if depth - b > 0.01 {
                want.push((b, depth, columns::BEDROCK));
            }
            assert_eq!(h.bands.iter().map(|b| (b.0, b.1, b.2)).collect::<Vec<_>>(), want, "{name}");
            assert_eq!((h.depth, h.contact), (depth, nc), "{name}");
            let wet = l["water"]["encountered"].as_bool() == Some(true);
            assert_eq!(h.water, l["water"]["depth"].as_f64().filter(|_| wet), "{name}");
        }
        assert!(waste > 20, "{waste} holes with waste");
        let borings = cols.layers.iter().position(|l| l.contains("soil_borings_2025")).unwrap();
        assert_eq!(cols.holes.iter().filter(|h| h.layer as usize == borings).count(), holes.len());

        // the test pits: at the middle of every sample, the worst mercury of the samples that cover it
        let metals = src(METALS_SRC);
        let (rod, pmb) = (metals["levels"]["ROD"]["Hg"].as_f64().unwrap(), metals["levels"]["PMB"]["Hg"].as_f64().unwrap());
        let pits: serde_json::Value = src("data/datasets/ds_testpits2025.json");
        let (mut read, mut over) = (0, 0);
        for p in pits["points"].as_array().unwrap() {
            let name = p["id"].as_str().unwrap();
            let h = of(name, "test_pits_2025");
            let iv = metals["holes"][name]["intervals"].as_array().unwrap();
            for s in iv {
                let at = (s["top"].as_f64().unwrap() + s["base"].as_f64().unwrap()) * 0.5;
                if at >= h.depth {
                    continue;
                }
                let most = iv.iter().filter(|q| q["top"].as_f64().unwrap() <= at && at < q["base"].as_f64().unwrap()).filter_map(|q| q["m"]["Hg"].as_f64()).fold(f64::NAN, f64::max);
                let want = if most.is_nan() { columns::NOT_SAMPLED } else if most > rod { columns::OVER_ROD } else if most > pmb { columns::OVER_PMB } else { columns::BELOW };
                assert_eq!(Columns::class_at(h, at), want, "{name} at {at} ft: {most} mg/kg");
                read += 1;
                over += (want == columns::OVER_ROD || want == columns::OVER_PMB) as usize;
            }
            assert!(h.contact.is_none() && h.water.is_none());
        }
        assert!(read > 100 && over > 0, "{read} samples read, {over} over a level");

        // a hole with neither is one band to its depth; and the whole chunk reads back against its sources
        let plain = cols.holes.iter().filter(|h| h.bands.len() == 1 && h.bands[0].2 == columns::NOT_LOGGED).count();
        assert!(plain > 0);
        let chunks: HashMap<String, Vec<u8>> = layers.iter().map(|l| (l.decl.chunk.clone(), l.geom.to_bytes(origin))).chain([(KEY.to_string(), cols.to_json().into_bytes())]).collect();
        let cat = Catalog { groups: crate::layers::groups(), layers: layers.iter().map(|l| l.decl.clone()).collect(), designs: Vec::new() };
        let said = verify(&r, &stack, origin, &cat, &|k| chunks.get(k).cloned().ok_or(format!("no chunk {k}"))).unwrap();
        eprintln!("{said}");

        // and a column that is not its source's is refused: a contact moved, a hole dropped
        let refused = |c: &Columns| {
            let mut m = chunks.clone();
            m.insert(KEY.into(), c.to_json().into_bytes());
            verify(&r, &stack, origin, &cat, &|k| m.get(k).cloned().ok_or(format!("no chunk {k}"))).is_err()
        };
        let mut moved = cols.clone();
        let k = moved.holes.iter().position(|h| h.bands.len() >= 2 && h.bands[0].1 > 2.0).unwrap();
        moved.holes[k].bands[0].1 -= 1.0;
        moved.holes[k].bands[1].0 -= 1.0;
        assert!(refused(&moved));
        let mut fewer = cols.clone();
        fewer.holes.pop();
        assert!(refused(&fewer));
        let mut off = cols.clone();
        off.holes[0].z += 0.5;
        assert!(refused(&off));
    }

    /// The colours of a log's classes are the page's own (its strip log and its
    /// fence draw the same hole): one palette in two languages, held together here.
    #[test]
    fn the_classes_of_a_log_are_the_colours_the_page_draws_them_in() {
        let p = repo().join("v2/app/src/borelog.ts");
        let Ok(page) = std::fs::read_to_string(&p) else {
            eprintln!("no page beside the crate: skipped");
            return;
        };
        let hex = |c: [u8; 3]| format!("\"#{:02X}{:02X}{:02X}\"", c[0], c[1], c[2]);
        for (key, class) in [("waste", columns::WASTE), ("native", columns::NATIVE), ("bedrock", columns::BEDROCK), ("unknown", columns::NOT_LOGGED)] {
            assert!(page.contains(&format!("{key}: {}", hex(columns::CLASSES[class as usize].2))), "{key}");
        }
        assert!(page.contains(&format!("contact: {}", hex(columns::CONTACT))));
        assert!(page.contains(&hex(columns::WATER)));
    }
}
