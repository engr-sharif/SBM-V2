//! What is in the ground, by the laboratory: `data/pdi/`, made by
//! tools/build_pdi.py from the 2025 pre-design investigation's own tables, EA's
//! sampling database and EPA's older one.
//!
//! Two things are here. WHERE A DATASET IS READ FROM: a file of data/pdi/ is
//! the dataset of the same name in data/datasets/, corrected and completed,
//! and is read in its place; the current app reads the old ones and they are
//! left as they are. And THE METALS BY DEPTH as three chunks (`sbmm_core::metals`
//! has the table), the investigation's, EA's and EPA's, each told to the layers its
//! holes are features of.
//!
//! WHOSE GROUND IT IS. Both databases also hold samples from other people's
//! land. None of them is in data/pdi/, and `verify` makes sure that none ever
//! is: every hole of theirs must be named as one of the mine-area names are
//! (`MINE`), and none may stand inside a lot of the Colony's. It is a list of
//! what may be in, so a name nobody has thought of fails.

use crate::layers::{read, Layer, J};
use crate::R;
use sbmm_core::catalog::Catalog;
use sbmm_core::metals::Table;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const DIR: &str = "data/pdi";
pub const SRC: &str = "data/pdi/soil_metals.json";
/// Each table: its key in the pack, its section of the source, and the dataset files whose points are its holes.
pub const TABLES: [(&str, &str, &[&str]); 3] = [("m/holes", "pdi", &["borings2025", "testpits2025", "neba"]), ("m/ea", "ea", &["ea_soil"]), ("m/epa", "epa", &["nw_pile"])];

/// The names a hole of EA's may have: a prefix and how many characters follow it. All mine ground.
const MINE: [(&str, usize); 10] = [("ABWP01-", 2), ("ABWP02-", 2), ("PBA01-", 2), ("PBA02-", 2), ("NWP-", 2), ("NWRP-", 2), ("NWWRP-", 2), ("SWRP-", 2), ("WWRP-", 2), ("DR-", 2)];
/// And the wells it sampled as they were drilled, one by one: the rest of the wells are on other ground.
const WELLS: [&str; 22] = [
    "MW-41", "MW-42", "MW-43", "MW-44", "MW-45", "MW-46", "MW-47I", "MW-47S", "MW-48", "MW-49", "MW-51", "MW-53", "MW-54", "MW-55", "MW-56", "MW-57", "MW-58", "MW-59", "MW-60", "MW-70", "MW-74", "MW-75",
];

/// May a hole of EA's by this name be in the app?
pub fn mine_ground(name: &str) -> bool {
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    WELLS.contains(&name) || name.strip_prefix("EA TP-").is_some_and(|r| digits(r, 2)) || MINE.iter().any(|(p, n)| name.strip_prefix(p).is_some_and(|r| digits(r, *n)))
}

/// May a place of EPA's older ones? The northwest pile's of 2009, each with its year, and one of 2000.
pub fn epa_ground(name: &str) -> bool {
    let two = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    name == "NWR088 (2000)" || name.strip_prefix("NWP").and_then(|r| r.strip_suffix(" (2009)")).is_some_and(|r| two(r) || r.split_once('-').is_some_and(|(a, b)| two(a) && b.len() == 1 && b.as_bytes()[0].is_ascii_digit()))
}

/// The waste rock sampled where nobody wrote down, as rows of its pile's own card: by site area.
pub fn by_pile(repo: &Path) -> R<HashMap<String, Vec<(String, String)>>> {
    let Some(d) = read(repo, &format!("{DIR}/waste_by_pile.json"))? else { return Ok(HashMap::new()) };
    let n = |j: &J| j.f().map(|v| v.to_string()).unwrap_or_default();
    Ok(d.get("piles").arr().iter().map(|p| {
        let mut rows = vec![("Waste rock sampled".to_string(), format!("{} samples of the {}, {}–{}, to {} ft: positions not recorded, so by pile", n(p.get("samples")), p.get("pile").s().unwrap_or(""), p.get("from").s().unwrap_or(""), p.get("to").s().unwrap_or(""), n(p.get("deepest_ft"))))];
        for (k, name) in [("Hg", "Mercury"), ("As", "Arsenic"), ("Sb", "Antimony"), ("Tl", "Thallium")] {
            let m = p.get("metals").get(k);
            if m.get("n").f().is_some() {
                rows.push((format!("{name} (mg/kg)"), format!("{} to {}, median {}", n(m.get("min")), n(m.get("max")), n(m.get("median")))));
            }
        }
        rows.push(("Results from".into(), "EPA's Scribe database; dry or wet weight not stated".into()));
        (p.get("area").s().unwrap_or("").to_string(), rows)
    }).collect())
}

/// The dataset files, each as it is read, in the order of their names: the investigation's own (`data/pdi`), what V2 has
/// tidied (`data/v2`), and the current app's where neither has it.
pub fn files(repo: &Path) -> Vec<String> {
    let list = |dir: &str| -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(repo.join(dir)) else { return Vec::new() };
        rd.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|f| f.starts_with("ds_") && f.ends_with(".json")).collect()
    };
    let mut at: std::collections::BTreeMap<String, &str> = Default::default();
    for dir in ["data/datasets", "data/v2", DIR] {
        at.extend(list(dir).into_iter().map(|f| (f, dir)));
    }
    at.into_iter().map(|(f, dir)| format!("{dir}/{f}")).collect()
}

/// One section of the source as the pack carries it.
fn table(d: &J, section: &str) -> R<Table> {
    let text = |k: &str| serde_json::to_string(d.get(k)).expect("a value serialises");
    let source = serde_json::to_string(d.get("sources").get(section)).expect("a value serialises");
    let j = format!("{{\"units\":{},\"symbols\":{},\"levels\":{},\"source\":{source},\"records\":{}}}", text("units"), text("symbols"), text("levels"), text(section));
    Table::from_json(&j).map_err(|e| format!("{SRC}: {section}: {e}"))
}

/// The two tables, and each layer whose features are their holes told so. None without the source.
pub fn metals(repo: &Path, layers: &mut [Layer]) -> R<Option<Vec<(String, Vec<u8>)>>> {
    let Some(d) = read(repo, SRC)? else { return Ok(None) };
    let mut out = Vec::new();
    for (key, section, sets) in TABLES {
        let t = table(&d, section)?;
        let mut said = Vec::new();
        for id in sets {
            let Some(l) = layer_of(repo, id)?.and_then(|label| layers.iter_mut().find(|l| l.decl.sub.as_deref() == Some("Datasets") && l.decl.label == label)) else { return Err(format!("{SRC}: no layer is made of the dataset {id}")) };
            l.decl.metals = Some(key.into());
            said.push(format!("{} {} of {}", l.decl.id, l.geom.features.iter().filter(|f| t.records.contains_key(&f.label)).count(), l.geom.features.len()));
        }
        let bytes = serde_json::to_vec(&t).expect("a table serialises");
        println!("layers: soil metals {key}: {} holes, {} samples, {} bytes; {}", t.records.len(), t.records.values().map(Vec::len).sum::<usize>(), bytes.len(), said.join(", "));
        out.push((key.to_string(), bytes));
    }
    Ok(Some(out))
}

/// What a dataset's row is labelled, by its id.
fn layer_of(repo: &Path, id: &str) -> R<Option<String>> {
    for f in files(repo) {
        if let Some(d) = read(repo, &f)?.filter(|d| d.get("id").s() == Some(id)) {
            return Ok(Some(format!("{} ({})", d.get("name").s().unwrap_or(""), d.get("points").arr().len())));
        }
    }
    Ok(None)
}

/// The packed tables against their source, read here again by other code: every
/// sample of every hole there once, with the source's own words; every hole
/// within reach of a feature; and nobody else's ground (`labels`: the names of
/// the features of each layer that has a table).
pub fn verify(repo: &Path, cat: &Catalog, file: &dyn Fn(&str) -> R<Vec<u8>>, labels: &HashMap<String, Vec<String>>, lots: &dyn Fn(f64, f64) -> Option<String>) -> R<Vec<String>> {
    let src: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(repo.join(SRC)).map_err(|e| format!("{SRC}: {e}"))?).map_err(|e| format!("{SRC}: {e}"))?;
    let mut said = Vec::new();
    for (key, section, _) in TABLES {
        let t: serde_json::Value = serde_json::from_slice(&file(key)?).map_err(|e| format!("{key}: {e}"))?;
        // (a level is a number: 204 and 204.0 are one)
        let levels = |v: &serde_json::Value| -> Vec<(String, String, Option<f64>)> { v["levels"].as_object().into_iter().flatten().flat_map(|(n, l)| l.as_object().into_iter().flatten().map(|(m, v)| (n.clone(), m.clone(), v.as_f64())).collect::<Vec<_>>()).collect() };
        if t["units"] != src["units"] || t["symbols"] != src["symbols"] || levels(&t) != levels(&src) || levels(&t).is_empty() {
            return Err(format!("{key}: its units, metals or levels are not the source's"));
        }
        let (got, want) = (t["records"].as_object().ok_or(format!("{key}: no records"))?, src[section].as_object().ok_or(format!("{SRC}: no {section}"))?);
        let (mut samples, mut words, mut limits, mut dups) = (0usize, 0usize, 0usize, 0usize);
        if got.len() != want.len() {
            return Err(format!("{key}: {} holes, the source has {}", got.len(), want.len()));
        }
        for (hole, rows) in want {
            let mine = got.get(hole).and_then(|v| v.as_array()).ok_or(format!("{key}: {hole} is not in it"))?;
            let rows = rows.as_array().ok_or(format!("{SRC}: {hole}"))?;
            if mine.len() != rows.len() {
                return Err(format!("{key}: {hole} has {} samples, the source {}", mine.len(), rows.len()));
            }
            for (a, b) in mine.iter().zip(rows) {
                // (a depth is a number, and 5 and 5.0 are one)
                let ends = (0..2).all(|k| a[k].as_f64() == b[k].as_f64());
                if !ends || (2..6).any(|k| a[k].as_str() != b[k].as_str()) {
                    return Err(format!("{key}: {hole}: {} is not the source's", b[2]));
                }
                samples += 1;
                dups += b[5].is_string() as usize;
                for w in b[4].as_str().unwrap_or("").split(' ').filter(|w| *w != "-") {
                    words += 1;
                    limits += w.contains('U') as usize;
                }
            }
            if (section == "ea" && !mine_ground(hole)) || (section == "epa" && !epa_ground(hole)) {
                return Err(format!("{key}: a hole is not on mine ground by its name"));
            }
        }
        let of: Vec<&str> = cat.layers.iter().filter(|l| l.metals.as_deref() == Some(key)).map(|l| l.id.as_str()).collect();
        let reach: HashSet<&str> = of.iter().filter_map(|l| labels.get(*l)).flatten().map(String::as_str).collect();
        if let Some(lost) = got.keys().find(|k| !reach.contains(k.as_str())) {
            return Err(format!("{key}: {lost} is no feature of a layer that has the table"));
        }
        said.push(format!("{key}: {} holes, {samples} samples, {words} results ({limits} not detected), {dups} field duplicates beside their samples, each the source's own words, all within reach of {}", got.len(), of.join(" + ")));
    }
    // whose ground: every point of these datasets, by its name and by where it is. (The NE Borrow Area is on OU-4 land
    // and is the investigation's own: EA's and EPA's holes there are not to be here.)
    let mut n = 0;
    for f in files(repo).iter().filter(|f| f.starts_with(DIR)) {
        let Some(d) = read(repo, f)? else { continue };
        for p in d.get("points").arr() {
            let name = p.get("id").s().unwrap_or("");
            if (d.get("id").s() == Some("ea_soil") && !mine_ground(name)) || (d.get("id").s() == Some("nw_pile") && !epa_ground(name)) {
                return Err(format!("{f}: a point is not on mine ground by its name"));
            }
            if let (Some(x), Some(y)) = (p.get("x").f(), p.get("y").f()) {
                if let Some(lot) = lots(x, y).filter(|l| !l.starts_with("OU-4") || matches!(d.get("id").s(), Some("ea_soil" | "nw_pile"))) {
                    return Err(format!("{f}: {name} stands inside {lot}"));
                }
            }
            n += 1;
        }
    }
    said.push(format!("{n} points of {DIR}: EA's and EPA's each named as mine ground is, none inside a lot of the Colony's, and none of theirs on OU-4 land"));
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    #[test]
    fn a_name_that_is_not_on_the_list_is_not_mine_ground() {
        for ok in ["ABWP01-07", "PBA02-05", "NWP-10", "EA TP-01", "MW-58", "MW-47I", "WWRP-01", "DR-02"] {
            assert!(mine_ground(ok), "{ok}");
        }
        // other people's ground, by the way such places are named; a name cut short, run on, or without its prefix
        for no in ["RES02-01", "EIC01-01", "NALP-02", "SBMR-01", "NW-01", "MW-73", "MW-69", "MW-72", "TP-01", "ABWP01-7", "ABWP01-077", "ABWP03-01", "PBA01-0A", "", "010-002-57"] {
            assert!(!mine_ground(no), "{no}");
        }
        for ok in ["NWP01 (2009)", "NWP07-2 (2009)", "NWR088 (2000)"] {
            assert!(epa_ground(ok) && !mine_ground(ok), "{ok}");
        }
        for no in ["NWP01", "NWP-01", "NWP01 (2000)", "NWP001 (2009)", "NWPZ-01 (2009)", "NWP01- (2009)", "NWR089 (2000)", "SB-7", "1058SR001", ""] {
            assert!(!epa_ground(no), "{no}");
        }
    }

    #[test]
    fn a_dataset_is_read_from_the_investigation_where_it_has_it() {
        let r = repo();
        if !r.join(SRC).exists() {
            eprintln!("no repo data beside the crate: skipped");
            return;
        }
        let f = files(&r);
        assert!(f.contains(&"data/pdi/ds_testpits2025.json".into()) && !f.contains(&"data/datasets/ds_testpits2025.json".into()));
        assert!(f.contains(&"data/v2/ds_wells.json".into()) && f.contains(&"data/pdi/ds_neba.json".into()));
        // (in the order of the files' names, wherever each is)
        let names: Vec<&str> = f.iter().map(|p| p.rsplit('/').next().unwrap()).collect();
        assert!(names.windows(2).all(|w| w[0] < w[1]), "{names:?}");
    }

    #[test]
    fn a_hole_of_somebody_elses_fails_the_check() {
        let r = repo();
        if !r.join(SRC).exists() {
            eprintln!("no repo data beside the crate: skipped");
            return;
        }
        let mut layers = crate::layers::datasets(&r, &mut HashSet::new()).unwrap();
        let chunks = metals(&r, &mut layers).unwrap().unwrap();
        let labels = layers.iter().filter(|l| l.decl.metals.is_some()).map(|l| (l.decl.id.clone(), l.geom.features.iter().map(|f| f.label.clone()).collect())).collect();
        let cat = Catalog { groups: crate::layers::groups(), layers: layers.iter().map(|l| l.decl.clone()).collect(), designs: Vec::new() };
        let run = |c: &[(String, Vec<u8>)], lots: &dyn Fn(f64, f64) -> Option<String>| verify(&r, &cat, &|k| c.iter().find(|x| x.0 == k).map(|x| x.1.clone()).ok_or(format!("no {k}")), &labels, lots);
        let said = run(&chunks, &|_, _| None).unwrap();
        assert!(said[0].contains("102 holes, 506 samples, 11636 results") && said[0].contains("58 field duplicates"), "{}", said[0]);
        assert!(said[1].contains("119 holes, 522 samples"), "{}", said[1]);
        assert!(said[2].contains("16 holes, 30 samples") && said[2].contains(" 3 field duplicates"), "{}", said[2]);
        // a word changed; a hole renamed; a place inside a lot
        let mut bad = chunks.clone();
        let text = String::from_utf8(bad[1].1.clone()).unwrap();
        bad[1].1 = text.replacen("22000", "2200", 1).into_bytes();
        assert_ne!(bad[1].1, chunks[1].1);
        assert!(run(&bad, &|_, _| None).is_err());
        bad[1].1 = text.replacen("\"MW-58\":", "\"MW-73\":", 1).into_bytes();
        assert!(run(&bad, &|_, _| None).is_err());
        assert!(run(&chunks, &|x, _| (x < 6371000.0).then(|| "a lot".into())).is_err());
        // OU-4 land: the NE Borrow Area's points may stand on it, and none of EA's
        assert!(run(&chunks, &|x, y| (x > 6374000.0 && y > 2129400.0).then(|| "OU-4 North Area".into())).is_ok());
        assert!(run(&chunks, &|x, _| (x < 6371500.0).then(|| "OU-4 Study Area".into())).is_err());
    }
}
