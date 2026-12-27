//! The read-only map layers: decision units, piles, EA's native design GIS,
//! the storm network, the August-2026 survey linework, the named site areas,
//! the sample results, the baked point datasets and the survey contours.
//!
//! Each layer becomes three things in the pack: its geometry (`v/<name>`, an
//! `SBV1` vector chunk), its attributes (`p/<name>`, a JSON array with one
//! object per feature in the chunk's feature order) and its declaration in the
//! catalog (`catalog`). The declaration restates how the current app draws the
//! layer — its label, group, sub-heading, default, colours, widths, dashes,
//! symbol — read off the module that builds it (named on each builder below),
//! so a style that lives in the JS is written here once and nowhere else.
//!
//! The cultural-resources layers are NOT here and must never be: they are
//! protected (NHPA s.304 / ARPA s.9) and the pack has no gate in front of it.
//! `guard_cultural` fails the build if anything from data/cultural.json, or the
//! word itself, turns up in any chunk this module wrote.

use crate::{Grid, R};
use sbmm_core::catalog::{Catalog, Class, Group, LayerDecl, Naming, Symbol};
use sbmm_core::vector::{Kind, VectorLayer, UNITS_PER_FT};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

// ------------------------------------------------------------ ordered JSON, style helpers, the layer

// They live in sbmm-core now (`sbmm_core::layer`), so the worker can build a
// layer exactly as the pack does; re-exported here so the rest of the pack is
// as it was.
pub use sbmm_core::layer::{col, js_num, Layer, J};
pub(crate) use sbmm_core::layer::{class, num, obj, path, st, stroke, xy};

/// Where a source of the pack is read from: a dataset that V2 has tidied (`data/v2/`, made by a script in `tools/`)
/// is read in place of the current app's own, which is left as it is.
pub(crate) fn source_of(repo: &Path, rel: &str) -> std::path::PathBuf {
    rel.strip_prefix("data/datasets/").map(|f| repo.join("data/v2").join(f)).filter(|p| p.exists()).unwrap_or_else(|| repo.join(rel))
}

pub(crate) fn read(repo: &Path, rel: &str) -> R<Option<J>> {
    let p = source_of(repo, rel);
    if !p.exists() {
        return Ok(None);
    }
    let s = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_str(&s).map(Some).map_err(|e| format!("{}: {e}", p.display()))
}

/// `esc()` of js/util.js.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

/// The row id `SBMM.addLayerRow` (js/map.js) makes from a label when the module
/// passes none: tags stripped, trimmed, lower case, every run of anything but
/// a-z and 0-9 one underscore, no underscore at either end, 48 characters.
pub fn slug(label: &str) -> String {
    let mut s = String::new();
    let mut tag = false;
    for c in label.chars() {
        match (tag, c) {
            (false, '<') => tag = true,
            (true, '>') => tag = false,
            (false, c) => s.push(c),
            _ => {}
        }
    }
    let mut o = String::new();
    let mut gap = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            o.push(c);
            gap = false;
        } else if !gap {
            o.push('_');
            gap = true;
        }
    }
    let o: String = o.trim_matches('_').chars().take(48).collect();
    if o.is_empty() {
        "layer".into()
    } else {
        o
    }
}

/// `addLayerRow`'s second rule: a slug a group already has gets `_2`, `_3`, ...
fn unique_id(taken: &mut HashSet<String>, id: String) -> String {
    let mut out = id.clone();
    let mut n = 2;
    while taken.contains(&out) {
        out = format!("{id}_{n}");
        n += 1;
    }
    taken.insert(out.clone());
    out
}

pub(crate) fn sym(shape: &str, size: f32, color: String, outline: Option<String>) -> Option<Symbol> {
    Some(Symbol { shape: shape.into(), size, color, outline })
}
/// A class that is nothing but names, set in one of the page's type styles.
fn names(name: &str, style: &str, min_px: f32, min_ft_per_px: f64, priority: f32) -> Class {
    Class { name: name.into(), stroke: None, fill: None, point: None, labelled: true, naming: Some(Naming { style: style.into(), min_px, min_ft_per_px, priority }) }
}


pub struct Built {
    pub layers: Vec<Layer>,
    pub catalog: Catalog,
    /// Chunks that belong to no one layer: `(key, bytes)` (the tables of laboratory results).
    pub extra: Vec<(String, Vec<u8>)>,
}

/// The current app's groups, in its order and with the labels its layer tree
/// shows (index.html `.lsectitle`). The cultural group is deliberately absent.
pub fn groups() -> Vec<Group> {
    [("base", "Base"), ("framework", "Site framework"), ("design", "Residential design (EA 2025)"), ("invest", "Investigations"), ("mywork", "My work")]
        .iter()
        .map(|(id, label)| Group { id: id.to_string(), label: label.to_string() })
        .collect()
}

/// Layers whose features are named on the view: `(id, or a prefix ending in *;
/// the coarsest scale at which the names show, feet per pixel; priority)`.
const NAMED: [(&str, Option<f64>, f32); 13] = [
    ("framework/dus", None, 9.0),
    ("invest/site_areas", None, 8.0),
    ("framework/piles", Some(6.0), 7.0),
    ("design/gis_lots", Some(4.0), 5.0),
    ("invest/monitoring_wells*", Some(3.0), 4.0),
    ("invest/soil_borings*", Some(3.0), 4.0),
    ("invest/test_pits*", Some(3.0), 3.0),
    ("invest/ne_borrow_area*", Some(3.0), 3.0),
    ("invest/soil_ea_mine_area*", Some(2.0), 2.5),
    ("invest/northwest_pile*", Some(2.0), 2.5),
    ("invest/surface_water_samples*", Some(3.0), 3.0),
    ("invest/samples", Some(1.6), 2.0),
    ("framework/storm_nodes", Some(1.6), 1.0),
];

/// The layers that are on the first time the app is opened (see `build`), by what their ids begin with: the site as it
/// stands, the names of its places, and the wells. The work on it (decision units, piles, the design) is a press away.
const FIRST_VISIT_ON: [&str; 6] = ["base/place_names", "base/trees", "base/buildings", "base/fences", "base/poles", "invest/monitoring_wells"];

pub fn build(repo: &Path, stack: &[Grid], origin: [f64; 2]) -> R<Built> {
    let skip = |what: &str, rel: &str| println!("layers: no {rel}: {what} not built");
    let mut base = Vec::new();
    let mut framework = Vec::new();
    let mut design = Vec::new();
    let mut invest = Vec::new();

    // contours (js/layers.js): Base, "Contours — lidar survey" sub-group
    for (key, label, color, on, major) in CONTOURS {
        match read(repo, &format!("data/{key}.json"))? {
            Some(d) => base.push(contours(&d, stack, origin, key, label, color, on, major)),
            None => skip(label, &format!("data/{key}.json")),
        }
    }
    let gis = read(repo, "data/design_gis.json")?;
    // the names of the places (js/home.js `placeSpecs`): Base, after the contours
    if let Some(d) = &gis {
        base.push(places(d, read(repo, "data/site_areas.json")?.as_ref(), read(repo, "data/dus.json")?.as_ref(), stack, origin));
    }
    // the trees (js/trees.js): Base. Not geometry: a table, each tree stood on the ground
    match crate::trees::build(repo, stack, origin)? {
        Some((bytes, n, left, [poles, wires])) => {
            println!("layers: trees: {n}; {left} of the table's left out for want of ground under them, {poles} because they are power poles and {wires} because they are the wires between them, {} bytes", bytes.len());
            let mut l = Layer::new("base/trees", None, "Trees", true, vec![class("", None, None, sym("circle", 8.0, col("#5C743E", 1.0), Some(col("#1B2413", 1.0))))], Some("Every tree the two lidar surveys found (the site's own, January 2024, inside the mine area; the public USGS 3DEP survey around it): where it stands, its height, the radius of its crown and its form. {NONE}Drawn standing once the view is tilted; in plan the photograph shows them.".replace("{NONE}", &if poles + wires > 0 { format!("{} of what they took for trees is not here: {poles} are power poles and {wires} the wires between them. ", poles + wires) } else { String::new() })));
            l.decl.chunk = String::new();
            l.decl.props = None;
            l.decl.trees = Some(crate::trees::KEY.into());
            l.picture = Some(bytes);
            base.push(l);
        }
        None => skip("the trees", "data/trees_site.json"),
    }
    // the buildings (js/built3d.js): EA's footprints at the lidar's height under the photograph's roof colour
    match crate::trees::buildings(repo, stack, origin)? {
        Some((bytes, stood, left, eaves)) => {
            println!("layers: buildings: {stood} stand, {left} left out, eaves {:.1} to {:.1} ft, {} bytes", eaves[0], eaves[1], bytes.len());
            let mut l = Layer::new("base/buildings", None, "Buildings", true, vec![class("", stroke("#2A2F33", 1.0, 1.0, 0.0, None), Some(col("#C9C5BC", 1.0)), None)], Some("EA's building footprints (its CAD), each at the height the lidar reads inside it, under the colour the photograph has for its roof. The roof's shape is not surveyed: a footprint of four corners is given a low gable, any other a flat roof. Drawn standing once the view is tilted; in plan the photograph shows them.".into()));
            l.decl.chunk = String::new();
            l.decl.props = None;
            l.decl.solids = Some(crate::trees::BUILDINGS.into());
            l.picture = Some(bytes);
            base.push(l);
        }
        None => skip("the buildings", "data/trees_site.json"),
    }
    // the fences and the power poles (js/built3d.js): EA's lines and points, stood up. A mesh each, like the buildings
    let mut stands = |id: &str, key: &str, label: &str, look: Class, about: &str, bytes: Vec<u8>, said: String| {
        println!("layers: {}: {said}, {} bytes", label.to_lowercase(), bytes.len());
        let mut l = Layer::new(id, None, label, true, vec![look], Some(about.into()));
        l.decl.chunk = String::new();
        l.decl.props = None;
        l.decl.solids = Some(key.into());
        l.picture = Some(bytes);
        base.push(l);
    };
    match crate::standing::fences(repo, stack, origin)? {
        Some(b) => {
            let said = crate::standing::said_fences(&b)?;
            stands("base/fences", crate::standing::FENCES, "Fences", class("", stroke("#C3C8CC", 1.0, 1.4, 0.8, None), None, None), "EA's fence lines (its CAD), on the survey's ground. Their height and what they are made of are not surveyed: each is drawn as a common chain-link fence, 4.5 ft high with a post about every 8 ft, and breaks where the survey has no ground. Drawn standing once the view is tilted.", b, said);
        }
        None => skip("the fences", "data/design_gis.json"),
    }
    match crate::standing::poles(repo, stack, origin)? {
        Some(b) => {
            let said = crate::standing::said_poles(&b)?;
            stands("base/poles", crate::standing::POLES, "Power poles and wires", class("", None, None, sym("circle", 6.0, col("#6B5745", 1.0), Some(col("#14100C", 1.0)))), "The points EA's CAD calls power poles, on the survey's ground, each as high as the lidar has it, or 34 ft where it does not say. EA drew no conductors: a wire is drawn only where the site's lidar of January 2024 saw one, at the heights it was seen at. The crossarms, and how many wires hang on them, are not surveyed. Drawn standing once the view is tilted.", b, said);
        }
        None => skip("the power poles", "data/design_gis.json"),
    }
    // Site framework: decision units, piles, then the storm network
    match read(repo, "data/dus.json")? {
        Some(d) => framework.push(dus(&d)),
        None => skip("decision units", "data/dus.json"),
    }
    match read(repo, "data/piles.json")? {
        Some(d) => framework.push(piles(&d)),
        None => skip("waste piles", "data/piles.json"),
    }
    match read(repo, "data/storm_network.json")? {
        Some(d) => framework.extend(storm(&d)),
        None => skip("storm drainage", "data/storm_network.json"),
    }
    // the drainage map (js/drainage.js, js/wherewater.js), worked out here once
    framework.extend(crate::drainage::layers(repo, stack, origin, gis.as_ref())?);
    // Residential design: EA's geodatabase and CAD
    match &gis {
        Some(d) => design.extend(design_gis(d, read(repo, "data/design/surfaces.json")?.as_ref())),
        None => skip("EA design GIS", "data/design_gis.json"),
    }
    // the excavation against the lidar (js/isopach.js), worked out here once; and EA's own surveys of the ground against it
    if let Some(d) = &gis {
        let l = crate::isopach::layers(repo, stack, origin, d)?;
        if l.is_empty() {
            skip("the excavation isopach", "data/design/surfaces.json");
        }
        design.extend(l);
    }
    match read_cad(repo)? {
        Some((core, feats)) => {
            let (cad, reports) = cad_layers(&core, &feats);
            for r in &reports {
                let text: usize = r.text.iter().map(|t| t.1).sum();
                println!("layers: cad_{}: {} in the payload, {} suppressed, {} of {} text packed as names, {} hatch boundaries and {} block inserts packed", r.key, r.source, r.suppressed, r.named, text, r.hatch, r.block);
                for (c, m) in &r.merged {
                    println!("layers: cad_{}: class {c:?} draws {}", r.key, m.join(", "));
                }
                for (n, k) in &r.off_colour {
                    println!("layers: cad_{}: {k} feature(s) of {n} carry a colour other than their class's", r.key);
                }
            }
            design.extend(cad);
        }
        None => skip("EA native CAD", "datajs/d_cad_native.js"),
    }
    // the drawing sheets, last in the group as the current app lists them (a picture is drawn
    // under every layer's linework, wherever its layer is listed)
    match read(repo, "data/design_ea.json")? {
        Some(d) => design.extend(sheets(repo, &d)?),
        None => skip("the drawing sheets", "data/design_ea.json"),
    }
    // Investigations, in the tree's order: the samples, the survey sub-group,
    // the site areas, then the static Datasets sub-group at the bottom.
    // Row ids are made in REGISTRATION order (samples, datasets, survey, site
    // areas), which is the order addLayerRow de-duplicates slugs in.
    let mut taken: HashSet<String> = HashSet::new();
    let samples = match read(repo, "data/points.json")? {
        Some(d) => {
            taken.insert("samples".into());
            Some(samples_layer(&d))
        }
        None => {
            skip("sample results", "data/points.json");
            None
        }
    };
    let datasets = datasets(repo, &mut taken)?;
    if datasets.is_empty() {
        skip("point datasets", "data/datasets/ds_*.json");
    }
    let survey = match read(repo, "data/survey_2026.json")? {
        Some(d) => survey(&d),
        None => {
            skip("survey linework", "data/survey_2026.json");
            Vec::new()
        }
    };
    let areas = match read(repo, "data/site_areas.json")? {
        Some(d) => Some(site_areas(&d, &crate::pdi::by_pile(repo)?)),
        None => {
            skip("site areas", "data/site_areas.json");
            None
        }
    };
    invest.extend(samples);
    invest.extend(survey);
    invest.extend(areas);
    invest.extend(datasets);
    // the bottom of the waste between the holes, and what an area's volume is taken against it by
    let (body, under) = crate::wastebody::layers(repo, stack, origin)?;
    invest.extend(body);
    if let Some(s) = under {
        crate::isopach::list(&mut design, s)?;
    }
    // the water under the site: the table through its wells, worked out round by round (gwater.rs)
    let (table, groundwater) = crate::gwater::build(repo, stack, origin)?.map_or((None, Vec::new()), |(l, c)| (Some(l), c));
    invest.extend(table);
    // the geophysics: the soundings as they were measured
    invest.extend(crate::tem::layers(repo)?);

    let mut layers: Vec<Layer> = base.into_iter().chain(framework).chain(design).chain(invest).collect();
    // WHAT IS ON WHEN THE APP IS FIRST OPENED is a decision, made here and nowhere
    // else: the two layers that say what the site is. Each module's own default in
    // the current app is not it — there, a first visit switches every vector layer
    // off — and a map that opens with forty layers on is not a map anyone reads.
    for l in &mut layers {
        l.decl.on = FIRST_VISIT_ON.iter().any(|f| l.decl.id.starts_with(f));
        // WHICH LAYERS SHOW THEIR NAMES, from how close, and which names win: also a
        // decision made here. The current app prints none of these on the map.
        if let Some(&(_, max, priority)) = NAMED.iter().find(|n| l.decl.id == n.0 || (n.0.ends_with('*') && l.decl.id.starts_with(n.0.trim_end_matches('*')))) {
            l.decl.label_max_ft_per_px = max;
            l.decl.label_priority = priority;
            for c in &mut l.decl.classes {
                c.labelled = true;
            }
        }
    }
    let mut extra = metals(repo, &mut layers)?;
    // the holes that have a depth, as columns standing in the ground (js/overlays3d.js: the depth sticks)
    if let Some(bytes) = crate::columns::build(repo, stack, origin, &mut layers)? {
        extra.push((crate::columns::KEY.to_string(), bytes));
    }
    // the storm network as pipes in the ground
    if let Some(bytes) = crate::pipes::build(repo, stack, origin)? {
        extra.push((crate::pipes::KEY.to_string(), bytes));
    }
    // which way the roads run, for the ground's close-up look
    if let Some(bytes) = crate::roads::build(repo)? {
        println!("layers: roads: which way each runs, {} bytes", bytes.len());
        extra.push((crate::roads::KEY.to_string(), bytes));
    }
    extra.extend(groundwater);
    // the Northwest Pit cap designs: each a file of its own, its layers declared beside the rest
    let (designs, files) = crate::cap::build(repo, stack, origin)?;
    if designs.is_empty() {
        skip("the Northwest Pit cap", "data/cap_design.json");
    }
    extra.extend(files);
    let catalog = Catalog { groups: groups(), layers: layers.iter().map(|l| l.decl.clone()).collect(), designs };
    catalog.check()?;
    let mut names = HashSet::new();
    for l in &layers {
        // a layer's own key: its geometry's, or — for one that has none — its table's or its mesh's
        let own = l.decl.trees.clone().or(l.decl.solids.clone()).unwrap_or(l.decl.chunk.clone());
        // a layer that is worked out has nothing in the pack to name
        if l.decl.worked.is_some() {
            if !l.decl.chunk.is_empty() || l.decl.props.is_some() || l.picture.is_some() || !l.geom.features.is_empty() {
                return Err(format!("layer {} is worked out, and has something in the pack as well", l.decl.id));
            }
            continue;
        }
        if !names.insert(own) || l.decl.picture.as_ref().is_some_and(|p| !names.insert(p.chunk.clone())) {
            return Err(format!("two layers share the chunk key {}", l.decl.chunk));
        }
        if l.decl.values.as_ref().is_some_and(|v| !names.insert(v.chunk.clone())) {
            return Err(format!("two layers share the chunk key of {}'s values", l.decl.id));
        }
        if (l.decl.picture.is_some() || l.decl.values.is_some() || l.decl.trees.is_some() || l.decl.solids.is_some()) != l.picture.is_some() {
            return Err(format!("layer {} declares a picture (or a grid, a table, a mesh) and has none, or has one it does not declare", l.decl.id));
        }
    }
    Ok(Built { layers, catalog, extra })
}

impl Built {
    /// Every chunk: `(key, bytes)` — the catalog, then per layer its geometry
    /// and its attributes.
    pub fn chunks(&self, origin: [f64; 2]) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![("catalog".to_string(), self.catalog.to_json().into_bytes())];
        for l in &self.layers {
            // a table of trees is its layer's whole content: no geometry, no attributes
            if let (Some(key), Some(bytes)) = (l.decl.trees.as_ref().or(l.decl.solids.as_ref()), &l.picture) {
                out.push((key.clone(), bytes.clone()));
                continue;
            }
            if l.decl.worked.is_some() {
                continue;
            }
            out.push((l.decl.chunk.clone(), l.geom.to_bytes(origin)));
            out.push((l.decl.props.clone().unwrap(), serde_json::to_string(&l.props).expect("attributes serialise").into_bytes()));
            if let (Some(p), Some(bytes)) = (&l.decl.picture, &l.picture) {
                out.push((p.chunk.clone(), bytes.clone()));
            }
            if let (Some(v), Some(bytes)) = (&l.decl.values, &l.picture) {
                out.push((v.chunk.clone(), bytes.clone()));
            }
            out.extend(l.more.iter().cloned());
        }
        out.extend(self.extra.iter().cloned());
        out.push(("names".to_string(), serde_json::to_string(&self.names()).expect("names serialise").into_bytes()));
        out
    }

    /// What a place can be found by: for every layer whose features have names
    /// of their own, the names in feature order (`""` for one that has none).
    /// A layer whose features share a few labels — a CAD group's are its CAD
    /// layers' names, a contour set's its elevations — is not in it: a search
    /// for "MW-32" should find a well, not four hundred contours. It is one
    /// small chunk, fetched the first time something is searched for, so a
    /// place can be found in a layer that has never been switched on.
    pub fn names(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        let mut out = std::collections::BTreeMap::new();
        for l in &self.layers {
            let names: Vec<String> = l.geom.features.iter().map(|f| f.label.clone()).collect();
            let distinct: HashSet<&str> = names.iter().map(String::as_str).filter(|n| !n.is_empty()).collect();
            if !distinct.is_empty() && distinct.len() * 2 >= names.len() {
                out.insert(l.decl.id.clone(), names);
            }
        }
        out
    }
    /// What travels in the boot bundle: the catalog and the geometry of every
    /// layer that is on when the app first opens. Attributes never do.
    pub fn boot_keys(&self) -> Vec<String> {
        let mut k = vec!["catalog".to_string()];
        k.extend(self.layers.iter().filter(|l| l.decl.on && !l.decl.chunk.is_empty()).map(|l| l.decl.chunk.clone()));
        k
    }
}

// ------------------------------------------------------------ the layers

const SHEET_SUB: &str = "Sheets (draped)";
const SHEET_EDGE: &str = "#9FB6C2";

/// Width and height of a PNG, from its header.
pub fn png_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let be = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    (bytes.get(..8)? == b"\x89PNG\r\n\x1a\n" && bytes.get(12..16)? == b"IHDR").then_some(())?;
    Some([be(16)?, be(20)?])
}

/// EA's drawing sheets, each laid on the ground where it was registered
/// (js/designea.js, `data/design_ea.json`): the sheet's plan, turned north up
/// when it was registered, as a picture over the rectangle the registration
/// gives it. One layer a sheet, off until asked for, named as the current app
/// names its rows; the layer's own geometry is the sheet's footprint. A sheet
/// with no registration (C-101, the index sheet) has no picture and no layer.
fn sheets(repo: &Path, d: &J) -> R<Vec<Layer>> {
    let mut out = Vec::new();
    let mut all: Vec<&(String, J)> = d.get("sheets").entries().iter().collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, s) in all {
        let r = s.get("raster");
        let (Some(file), Some(x0), Some(y0), Some(x1), Some(y1)) = (r.get("file").s(), r.get("x0").f(), r.get("y0").f(), r.get("x1").f(), r.get("y1").f()) else { continue };
        let path = repo.join("data/design").join(file);
        let Ok(bytes) = std::fs::read(&path) else {
            println!("layers: no {}: sheet {name} not built", path.display());
            continue;
        };
        let size = png_size(&bytes).ok_or(format!("{file} is not a PNG"))?;
        if (Some(size[0] as f64), Some(size[1] as f64)) != (r.get("w").f(), r.get("h").f()) {
            return Err(format!("{file} is {} x {} and its registration says otherwise", size[0], size[1]));
        }
        let subject = s.get("subject").s().unwrap_or("");
        let early = s.get("design_set").s() == Some("90%");
        let label = format!("{name}{}{}", if subject.is_empty() { String::new() } else { format!(" · {subject}") }, if early { " (90 %)" } else { "" });
        let set = if early { "the 90 % Pre-Final Design set (May 2025); absent from the Final set" } else { "EA Final Residential Design, September 2025" };
        let key = slug(name);
        let mut l = Layer::new(
            &format!("design/sheet_{key}"),
            Some(SHEET_SUB),
            &label,
            false,
            vec![class("", stroke(SHEET_EDGE, 0.9, 1.2, 0.8, Some([6.0, 4.0])), None, None)],
            Some(format!("{name} — {subject}. From {set}. The plan as registered: {} ft a pixel; {}.", js_num(r.get("ft_per_px").f().unwrap_or(0.0)), s.get("method").s().unwrap_or("registered by its printed nodes"))),
        );
        l.decl.picture = Some(sbmm_core::catalog::Picture { chunk: format!("i/sheet_{key}"), rect: [x0, y0, x1, y1], size });
        l.decl.opacity = Some(0.85);
        l.picture = Some(bytes);
        let ring = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]];
        let keep = |k: &str| s.get(k).clone();
        l.polygon(0, name, &[(ring, false)], obj(vec![("sheet", st(name)), ("subject", st(subject)), ("design_set", keep("design_set")), ("ft_per_px", r.get("ft_per_px").clone()), ("rotation_deg", keep("rot_deg")), ("residual_max_ft", keep("resid_max_ft")), ("ortho_agree_ft", keep("ortho_agree_ft"))]));
        out.push(l);
    }
    // ---- every drawing as it was plotted, whole, for the page to lay out flat: the title block, the
    // notes and the details with the plan, and the sheets that lie nowhere on the ground among them.
    // Each travels as its own chunk, fetched when it is opened; one short list says what there is and
    // how a pixel of each is a place (its own affine, or one a plan where a sheet has several).
    if let (Some(first), Ok(text)) = (out.first_mut(), std::fs::read_to_string(repo.join("data/sheets_full.json"))) {
        let full: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("data/sheets_full.json: {e}"))?;
        let six = |a: &serde_json::Value| -> Option<[f64; 6]> { Some([a["a"].as_f64()?, a["b"].as_f64()?, a["c"].as_f64()?, a["d"].as_f64()?, a["e"].as_f64()?, a["f"].as_f64()?]) };
        let mut list = Vec::new();
        let (mut placed, mut bytes_all) = (0usize, 0usize);
        for sh in full["sheets"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let (Some(id), Some(file)) = (sh["sheet"].as_str(), sh["file"].as_str()) else { continue };
            let Ok(bytes) = std::fs::read(repo.join("data/design").join(file)) else {
                println!("layers: no data/design/{file}: sheet {id} is not laid out flat");
                continue;
            };
            let key = format!("{FULL_SHEET}{}", slug(id));
            let affine = six(&sh["affine"]);
            placed += affine.is_some() as usize;
            bytes_all += bytes.len();
            let views: Vec<serde_json::Value> = sh["viewports"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().filter_map(|v| Some(serde_json::json!({ "name": v["name"].as_str().unwrap_or(""), "px": v["px"], "affine": six(&v["affine"])? }))).collect();
            list.push(serde_json::json!({
                "id": id, "title": sh["title"].as_str().unwrap_or(""), "set": sh["design_set"].as_str().unwrap_or(""), "chunk": key,
                "size": [sh["w"], sh["h"]], "affine": affine, "viewports": views, "layer": format!("design/sheet_{}", slug(id)),
            }));
            first.more.push((key, bytes));
        }
        println!("layers: sheets laid out flat: {} drawings ({placed} placed on the ground), {:.1} MB, a chunk each", list.len(), bytes_all as f64 / 1e6);
        first.more.push((FULL_SHEETS.into(), serde_json::to_vec(&list).expect("the list serialises")));
    }
    Ok(out)
}

/// The pack key of the list of whole drawing sheets, and the prefix of each one's image.
pub const FULL_SHEETS: &str = "g/sheets";
pub const FULL_SHEET: &str = "s/full_";

fn ring_area(r: &[[f64; 2]]) -> f64 {
    (0..r.len()).map(|i| r[i][0] * r[(i + 1) % r.len()][1] - r[(i + 1) % r.len()][0] * r[i][1]).sum::<f64>().abs() / 2.0
}
pub(crate) fn in_ring(r: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut c = false;
    let mut j = r.len() - 1;
    for i in 0..r.len() {
        if (r[i][1] > y) != (r[j][1] > y) && x < (r[j][0] - r[i][0]) * (y - r[i][1]) / (r[j][1] - r[i][1]) + r[i][0] {
            c = !c;
        }
        j = i;
    }
    c
}
/// Where a ring's name goes (js/home.js `labelPoint`): its centroid when that
/// is inside it, else the middle of the widest chord through the centroid's row.
pub fn name_point(r: &[[f64; 2]]) -> Option<[f64; 2]> {
    let c = ring_centroid(r)?;
    if in_ring(r, c[0], c[1]) {
        return Some(c);
    }
    let mut xs: Vec<f64> = (0..r.len()).filter_map(|i| {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        ((p[1] > c[1]) != (q[1] > c[1])).then(|| p[0] + (c[1] - p[1]) * (q[0] - p[0]) / (q[1] - p[1]))
    }).collect();
    xs.sort_by(f64::total_cmp);
    Some(xs.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).map(|w| [(w[0] + w[1]) / 2.0, c[1]]).unwrap_or(c))
}

/// What the place-name layer names, from EA's geodatabase: `(layer key, what
/// the card calls it)`.
const PLACE_KINDS: [(&str, &str); 3] = [("water", "Water body"), ("ou", "Operable unit"), ("repo", "Repository / stockpile")];
/// A place is named once it is this many pixels across (js/home.js: 40).
pub const PLACE_MIN_PX: f32 = 40.0;

/// The names of the places — the lake, the impoundment and the ponds, the
/// operable units, the repository and the stockpiles, the residential lots as
/// one name — each a point that is nothing but its name, carrying how far
/// across the thing it names is so the view can tell when it is big enough to
/// be named (js/home.js `placeSpecs`; the piles are named by their own layer).
/// With them the named areas of the site plan that EA's data does not name, and
/// the ground between the piles, so the opening map says where everything is.
fn places(d: &J, areas: Option<&J>, dus: Option<&J>, stack: &[Grid], origin: [f64; 2]) -> Layer {
    let classes = vec![
        names("Clear Lake", "lake", 0.0, 0.0, 4.0),
        names("Water", "water", PLACE_MIN_PX, 0.0, 3.0),
        names("Areas", "area", PLACE_MIN_PX, 0.0, 0.0),
        // a name for all the lots goes once the view is among them (zoom 1: half a foot to the pixel)
        names("Residential lots", "area", 0.0, 0.5, 1.0),
        // the mine area comes before the parts of it from across the site, and leaves them the view from close by
        names("Mine area", "area", PLACE_MIN_PX, 1.5, 2.0),
    ];
    let prov = "Names from EA's geodatabase (data/design_gis.json: water bodies, operable units, repository and stockpiles) and from the site plan (SBMM.kmz: the waste rock cells, West Rock Dam, the borrow and staging areas), each placed inside the largest outline of that name.";
    let mut l = Layer::new("base/place_names", None, "Place names", true, classes, Some(prov.into()));
    l.decl.label_priority = 8.5;
    // the biggest outline of each name
    let mut best: Vec<(usize, String, Vec<[f64; 2]>)> = Vec::new();
    for f in d.get("features").arr() {
        let p = f.get("properties");
        let (Some(kind), Some(name)) = (PLACE_KINDS.iter().position(|k| Some(k.0) == p.get("layer").s()), p.get("name").s()) else { continue };
        if name.is_empty() || name.starts_with("Unnamed") {
            continue;
        }
        let g = f.get("geometry");
        let rings: Vec<Vec<[f64; 2]>> = match g.get("type").s() {
            Some("Polygon") => vec![path(g.get("coordinates").at(0))],
            Some("MultiPolygon") => g.get("coordinates").arr().iter().map(|q| path(q.at(0))).collect(),
            _ => continue,
        };
        let Some(big) = rings.into_iter().filter(|r| r.len() >= 3).max_by(|a, b| ring_area(a).total_cmp(&ring_area(b))) else { continue };
        match best.iter_mut().find(|b| b.0 == kind && b.1 == name) {
            Some(b) => {
                if ring_area(&big) > ring_area(&b.2) {
                    b.2 = big;
                }
            }
            None => best.push((kind, name.to_string(), big)),
        }
    }
    // the middle of the surveyed ground: the lake is named where it meets the site
    let site = stack.iter().max_by_key(|g| g.w * g.cell * g.h).map(|g| [origin[0] + (g.ox + g.w * g.cell / 2) as f64, origin[1] + (g.oy + g.h * g.cell / 2) as f64]);
    for (kind, name, ring) in &best {
        let area = ring_area(ring);
        let lake = name == "Clear Lake";
        let at = match (lake, site) {
            // the lake's outline is the whole lake and its middle is miles away: the vertex
            // nearest the site, 1,400 ft further out into the water: clear of the wells along the shore
            (true, Some(c)) => ring.iter().copied().min_by(|a, b| (a[0] - c[0]).hypot(a[1] - c[1]).total_cmp(&(b[0] - c[0]).hypot(b[1] - c[1]))).map(|v| {
                let far = (v[0] - c[0]).hypot(v[1] - c[1]).max(1.0);
                let out = [v[0] + (v[0] - c[0]) / far * 1400.0, v[1] + (v[1] - c[1]) / far * 1400.0];
                if in_ring(ring, out[0], out[1]) { out } else { v }
            }),
            _ => name_point(ring),
        };
        let Some(at) = at else { continue };
        let shown = if *kind == 1 && name == "OU-1" { "Mine area · OU-1".to_string() } else { name.clone() };
        let p = obj(vec![("name", st(name)), ("kind", st(PLACE_KINDS[*kind].1)), ("acres", num((area / 43560.0 * 100.0).round() / 100.0)), ("source", st("EA geodatabase"))]);
        let class = if lake { 0 } else if *kind == 0 { 1 } else if name == "OU-1" { 4 } else { 2 };
        l.geom.push_place(class, &shown, at, if lake { 0.0 } else { area.sqrt() });
        l.props.push(p);
    }
    // the residential lots as one name, on the lot nearest the middle of them all
    // (the box of the lots falls in the lake: they stand in an L round the shore)
    let lots: Vec<[f64; 2]> = d.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some("lots") && f.get("geometry").get("type").s() == Some("Polygon")).filter_map(|f| ring_centroid(&path(f.get("geometry").get("coordinates").at(0)))).collect();
    if !lots.is_empty() {
        let n = lots.len() as f64;
        let mean = [lots.iter().map(|c| c[0]).sum::<f64>() / n, lots.iter().map(|c| c[1]).sum::<f64>() / n];
        let at = lots.iter().copied().min_by(|a, b| (a[0] - mean[0]).hypot(a[1] - mean[1]).total_cmp(&(b[0] - mean[0]).hypot(b[1] - mean[1]))).unwrap();
        let exc = d.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some("exc")).count();
        l.geom.push_place(3, "Residential lots", at, 0.0);
        l.props.push(obj(vec![("name", st("Residential lots")), ("lots", num(lots.len() as f64)), ("excavation_limits", num(exc as f64)), ("source", st("EA geodatabase"))]));
    }
    // the site plan's own names, where the geodatabase has none of that name
    for f in areas.map(|a| a.get("features").arr()).unwrap_or_default() {
        let (name, ring) = (jstr(f.get("name")), path(f.get("rings").at(0)));
        if ring.len() < 3 || best.iter().any(|b| b.1 == name) {
            continue;
        }
        let Some(at) = name_point(&ring) else { continue };
        let area = ring_area(&ring);
        l.geom.push_place(2, area_called(&name), at, area.sqrt());
        l.props.push(obj(vec![("name", st(area_called(&name))), ("kind", st("Site area")), ("acres", num((area / 43560.0 * 100.0).round() / 100.0)), ("source", st("SBMM.kmz · not surveyed"))]));
    }
    // the ground between the piles: what the decision units divide, named once, in the biggest of them
    let units: Vec<Vec<[f64; 2]>> = dus.map(|d| d.arr().iter().map(|u| path(u.get("ring"))).filter(|r| r.len() >= 3).collect()).unwrap_or_default();
    if let Some(at) = units.iter().max_by(|a, b| ring_area(a).total_cmp(&ring_area(b))).and_then(|r| name_point(r)) {
        let area: f64 = units.iter().map(|r| ring_area(r)).sum();
        l.geom.push_place(2, BETWEEN, at, area.sqrt());
        l.props.push(obj(vec![("name", st(BETWEEN)), ("kind", st("Site area")), ("acres", num((area / 43560.0 * 100.0).round() / 100.0)), ("source", st("the decision units"))]));
    }
    l
}
const BETWEEN: &str = "Area between piles";
/// What an area of the site plan is called on the view: its own name, but for the one that says how it was placed.
fn area_called(name: &str) -> &str {
    if name == "Borrow Area Location Approximate" { "Borrow Area" } else { name }
}

/// `(key, label, colour, on, index interval)` of js/layers.js: the 10-ft site
/// set is on and draws every 50 ft heavier; the 2-ft ABP set is off, gated to
/// zoom -1 and draws every 10 ft heavier.
pub const CONTOURS: [(&str, &str, &str, bool, f64); 2] = [
    ("contours_site", "Contours — 10 ft (site)", "#6E8593", true, 50.0),
    ("contours_abp", "Contours — 2 ft (ABP)", "#87A9B8", false, 10.0),
];
/// Leaflet zoom z is 2^z screen pixels per foot, and js/layers.js draws the
/// 2-ft set only at zoom -1 and closer: two feet to the pixel.
pub const MINOR_CONTOUR_FT_PER_PX: f64 = 2.0;
/// js/layers.js `CHORD_MIN_FT`.
pub const CHORD_MIN_FT: f64 = 60.0;

/// Does the analysis have ground at a point: `SBMM.elev(x, y)` is not NaN.
/// The stack is walked finest first; a grid answers when the point is inside
/// it and any of the four nodes round the point has data (Dem.at in js/dem.js:
/// bilinear, or the first corner with data when some are NoData; NaN only when
/// all four are, or at the grid's last row or column).
pub fn has_ground(stack: &[Grid], origin: [f64; 2], x: f64, y: f64) -> bool {
    for g in stack {
        let (x0, y0, c) = (origin[0] + g.ox as f64, origin[1] + g.oy as f64, g.cell as f64);
        if x < x0 || y < y0 || x > x0 + (g.w - 1) as f64 * c || y > y0 + (g.h - 1) as f64 * c {
            continue;
        }
        let (fx, fy) = ((x - x0) / c, (y - y0) / c);
        let (i, j) = (fx.floor() as i64, fy.floor() as i64);
        if i < 0 || j < 0 || i >= g.w - 1 || j >= g.h - 1 {
            continue;
        }
        let v = |i: i64, j: i64| g.v[((g.h - 1 - j) * g.w + i) as usize];
        if v(i, j) != 0 || v(i + 1, j) != 0 || v(i, j + 1) != 0 || v(i + 1, j + 1) != 0 {
            return true;
        }
    }
    false
}

/// js/layers.js `splitOverNodata`: a vertex with no ground under it is not a
/// contour vertex (dropped, the run breaks there), and within a run a segment
/// over 60 ft whose midpoint has no ground is the chord a contour closes with
/// round the survey's edge (the run breaks there too).
pub fn split_over_nodata(pts: &[[f64; 2]], ground: impl Fn(f64, f64) -> bool) -> Vec<Vec<[f64; 2]>> {
    let mut runs = Vec::new();
    let mut cur: Option<Vec<[f64; 2]>> = None;
    for &p in pts {
        if !ground(p[0], p[1]) {
            if let Some(c) = cur.take() {
                runs.push(c);
            }
            continue;
        }
        match cur.as_mut() {
            Some(c) => {
                let a = *c.last().unwrap();
                let d = ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
                if d > CHORD_MIN_FT && !ground((a[0] + p[0]) / 2.0, (a[1] + p[1]) / 2.0) {
                    runs.push(std::mem::replace(c, vec![p]));
                    continue;
                }
                c.push(p);
            }
            None => cur = Some(vec![p]),
        }
    }
    if let Some(c) = cur {
        runs.push(c);
    }
    runs
}

#[allow(clippy::too_many_arguments)]
fn contours(d: &J, stack: &[Grid], origin: [f64; 2], key: &str, label: &str, color: &str, on: bool, major: f64) -> Layer {
    let classes = vec![
        class("intermediate", stroke(color, 0.5, 0.7, 0.0, None), None, None),
        class("index", stroke(color, 0.85, 1.5, 0.0, None), None, None),
    ];
    let mut l = Layer::new(&format!("base/{key}"), Some("Contours — lidar survey"), label, on, classes, Some(format!("The surveyor's contours (data/{key}.json), display only: vertices with no lidar ground under them and the chords over NoData are dropped, as the current app draws them")));
    if key == "contours_abp" {
        l.decl.max_ft_per_px = Some(MINOR_CONTOUR_FT_PER_PX);
    }
    for c in d.arr() {
        let Some(lv) = c.at(0).f() else { continue };
        // one feature per source polyline; its runs are its parts
        let runs: Vec<Vec<[f64; 2]>> = split_over_nodata(&path(c.at(1)), |x, y| has_ground(stack, origin, x, y)).into_iter().filter(|r| r.len() >= 2).collect();
        let heavy = lv % major == 0.0;
        l.line(heavy as u16, &format!("{} ft", js_num(lv)), &runs, obj(vec![("elevation_ft", num(lv))]));
    }
    l
}

/// js/layers.js `DU_COLOR`; a DU not in it is drawn #ccc.
const DU_CLASSES: [(&str, &[&str], &str); 3] = [("DU-1N / DU-1S", &["DU-1N", "DU-1S"], "#E4796A"), ("DU-2", &["DU-2"], "#5B8FF9"), ("DU-3", &["DU-3"], "#4FCE9B")];

pub fn du_class(name: &str) -> u16 {
    DU_CLASSES.iter().position(|c| c.1.contains(&name)).unwrap_or(DU_CLASSES.len()) as u16
}

fn dus(d: &J) -> Layer {
    let du = |name: &str, c: &str| class(name, stroke(c, 1.0, 2.0, 1.0, None), Some(col(c, 0.10)), None);
    let mut classes: Vec<Class> = DU_CLASSES.iter().map(|c| du(c.0, c.2)).collect();
    if d.arr().iter().any(|x| du_class(x.get("name").s().unwrap_or("")) as usize == DU_CLASSES.len()) {
        classes.push(du("other", "#CCCCCC"));
    }
    let mut l = Layer::new("framework/dus", None, "Decision units (rev7)", true, classes, Some("ABP decision units, rev 7 (data/dus.json)".into()));
    for x in d.arr() {
        let name = x.get("name").s().unwrap_or("");
        let mut rings = vec![(path(x.get("ring")), false)];
        rings.extend(x.get("holes").arr().iter().map(|h| (path(h), true)));
        l.polygon(du_class(name), name, &rings, x.without(&["ring", "holes"]));
    }
    l
}

fn piles(d: &J) -> Layer {
    let classes = vec![
        class("topo", stroke("#8BE04B", 1.0, 2.0, 0.9, None), Some(col("#8BE04B", 0.001)), None),
        class("traced (Fig 2)", stroke("#E8B34B", 1.0, 1.5, 0.9, Some([5.0, 4.0])), Some(col("#E8B34B", 0.001)), None),
    ];
    let mut l = Layer::new("framework/piles", None, "Waste piles (topo / Fig-2)", true, classes, Some("ABP waste piles: top-hat delineation of the 1-ft topo, and the four piles traced from the memo's Fig 2 (data/piles.json)".into()));
    for p in d.arr() {
        let name = p.get("name").s().unwrap_or("");
        let traced = name.contains("Fig 2");
        let pr = p.get("props");
        let label = if p.get("name").truthy() {
            name.to_string()
        } else if pr.truthy() {
            format!("{} — part {} (topo)", jstr(pr.get("pile")), jstr(pr.get("part")))
        } else {
            "pile".into()
        };
        // the popup reads the pile's own fields: keep the name, lift `props` up a level
        let mut a = vec![("name".to_string(), p.get("name").clone())];
        a.extend(pr.entries().iter().cloned());
        l.polygon(traced as u16, &label, &[(path(p.get("ring")), false)], J::Obj(a));
    }
    l
}

/// A value as a JS template string writes it.
pub(crate) fn jstr(j: &J) -> String {
    match j {
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) => js_num(n.as_f64().unwrap_or(f64::NAN)),
        J::Str(s) => s.clone(),
        _ => String::new(),
    }
}

// ---- EA's native design GIS (js/designgis.js)

/// js/designgis.js `GROUPS`: the payload's group key -> the sub-heading.
const GIS_SUBS: [(&str, &str); 3] = [("design", "Design areas"), ("bound", "Boundaries"), ("exist", "Existing conditions")];
/// js/designgis.js `ON`.
const GIS_ON: [&str; 4] = ["exc", "repo", "staging", "haul"];
const EXC_1FT: &str = "#FF4A2E";
const EXC_HALF: &str = "#FFA23E";

/// The depth a limit of excavation is dug to: js/designgis.js `depthOf`, read
/// from the design-surface manifest's `depth_polygons` by name and printed
/// area; the sheet-note default 1.0 ft otherwise.
pub(crate) fn depth_map(surfaces: Option<&J>) -> HashMap<String, f64> {
    let mut m = HashMap::new();
    if let Some(s) = surfaces {
        for x in s.get("surfaces").arr().iter().filter(|x| x.get("id").s() == Some("res_excbottom")) {
            for d in x.get("depth_polygons").arr() {
                if d.get("area_sf_printed").truthy() {
                    if let Some(v) = d.get("depth_ft").f() {
                        m.insert(format!("{}|{}", jstr(d.get("name")), jstr(d.get("area_sf_printed"))), v);
                    }
                }
            }
        }
    }
    m
}
pub fn exc_depth(m: &HashMap<String, f64>, p: &J) -> f64 {
    let area = if p.get("area_sf").truthy() { jstr(p.get("area_sf")) } else { "0".into() };
    let name = if p.get("name").truthy() { jstr(p.get("name")) } else { String::new() };
    *m.get(&format!("{name}|{area}")).unwrap_or(&1.0)
}
/// 1.0 ft solid red, 0.5 ft dashed orange (js/designgis.js `excStyle`).
pub fn exc_class(depth: f64) -> u16 {
    if depth <= 0.75 {
        1
    } else {
        0
    }
}

/// js/designgis.js `ringCentroid`, closing vertex and all.
fn ring_centroid(r: &[[f64; 2]]) -> Option<[f64; 2]> {
    if r.is_empty() {
        return None;
    }
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        let f = p[0] * q[1] - q[0] * p[1];
        a += f;
        cx += (p[0] + q[0]) * f;
        cy += (p[1] + q[1]) * f;
    }
    if a.abs() < 1e-9 {
        return Some(r[0]);
    }
    Some([cx / (3.0 * a), cy / (3.0 * a)])
}

/// The four 6-inch call-outs (js/designgis.js `addHalfFootCallouts`): leader
/// notes that survive only as paper-space text, placed where the app places
/// them — off the centroid of that sheet's limit of excavation, stepped per
/// sheet so two on one sheet do not stack.
fn callouts(d: &J, surfaces: Option<&J>) -> Vec<([f64; 2], J)> {
    let mut out = Vec::new();
    let Some(s) = surfaces else { return out };
    let mut seen: HashMap<String, usize> = HashMap::new();
    for x in s.get("surfaces").arr().iter().filter(|x| x.get("id").s() == Some("res_excbottom")) {
        for o in x.get("depth_overrides_unapplied").arr() {
            let sheet = jstr(o.get("sheet"));
            let host = d.get("features").arr().iter().find(|f| f.get("properties").get("layer").s() == Some("exc") && jstr(f.get("properties").get("sheet")) == sheet && f.get("geometry").get("type").s() == Some("Polygon"));
            let Some(host) = host else { continue };
            let Some(c) = ring_centroid(&path(host.get("geometry").get("coordinates").at(0))) else { continue };
            let n = seen.entry(sheet.clone()).or_insert(0);
            let i = *n as f64;
            *n += 1;
            let at = [c[0] + 34.0 + i * 30.0, c[1] - 34.0 - i * 30.0];
            out.push((
                at,
                obj(vec![
                    ("name", st(&format!("6 in call-out — sheet {sheet}"))),
                    ("sheet", st(&sheet)),
                    ("depth_ft", o.get("depth_ft").clone()),
                    ("text", o.get("text").clone()),
                    ("layer", st("exc")),
                    ("note", st("Region not delineated by EA — verify. A leader call-out points at a spot, not an area, so this depth is not applied to the excavation-bottom surface; the marker sits at the centroid of this sheet's limit of excavation because the leader survives only as paper-space text.")),
                ]),
            ));
        }
    }
    out
}

/// The classes of one GIS layer, and which class a feature of it is drawn in.
type ClassOf = Box<dyn Fn(&J, &str) -> u16>;
fn cf(f: impl Fn(&J, &str) -> u16 + 'static) -> ClassOf {
    Box::new(f)
}

pub fn gis_classes(key: &str, group: &str, color: &str, d: &J) -> (Vec<Class>, ClassOf) {
    let design = group == "design";
    let poly = || {
        if design {
            class("", stroke(color, 1.0, 2.2, 1.0, None), Some(col(color, 0.09)), None)
        } else {
            class("", stroke(color, 0.8, 1.0, 0.0, None), Some(col(color, 0.03)), None)
        }
    };
    let line = |w: f32, dash: Option<[f32; 2]>| class("", stroke(color, 1.0, w, if design { 0.9 } else { 0.0 }, dash), None, None);
    match key {
        "exc" => (
            vec![
                class("1.0 ft", stroke(EXC_1FT, 1.0, 2.6, 1.1, None), Some(col(EXC_1FT, 0.11)), None),
                class("0.5 ft", stroke(EXC_HALF, 1.0, 2.4, 1.1, Some([7.0, 4.0])), Some(col(EXC_HALF, 0.09)), None),
                class("6 in call-out", None, None, sym("circle", 10.0, col(EXC_HALF, 1.0), Some("#12181C".into()))),
            ],
            cf(|p, ty| if ty == "Point" { 2 } else { exc_class(p.get("depth_ft").f().unwrap_or(1.0)) }),
        ),
        // v45 "drawn as what they are": the under-layer the app strokes beneath
        // a road, a fence, a building outline or a shoreline is the casing here
        "road" => (vec![class("", stroke("#D9DEE2", 0.95, 1.7, 1.35, None), None, None)], cf(|_, _| 0)),
        "fence" => (vec![class("", stroke(color, 0.95, 1.15, 0.825, Some([7.0, 4.0])), None, None)], cf(|_, _| 0)),
        "water" => (vec![class("", stroke("#9AD6FF", 0.95, 1.3, 1.45, None), Some(col("#3F96D8", 0.2)), None)], cf(|_, _| 0)),
        "bldg" => (
            vec![
                class("footprint", stroke("#F4EFE6", 0.95, 1.5, 0.0, None), Some(col("#EFE9DD", 0.26)), None),
                class("outline (open)", stroke("#F4EFE6", 0.95, 1.3, 0.95, None), None, None),
            ],
            cf(|_, ty| (ty != "Polygon") as u16),
        ),
        // every utility point is drawn alike; one class per kind so the legend
        // and the pick can name it
        "util" => {
            let mut kinds: Vec<String> = Vec::new();
            for f in d.get("features").arr() {
                let p = f.get("properties");
                if p.get("layer").s() == Some("util") {
                    let k = jstr(p.get("name"));
                    if !kinds.contains(&k) {
                        kinds.push(k);
                    }
                }
            }
            let classes = kinds.iter().map(|k| class(k, None, None, sym("circle", 5.6, col(color, 0.95), Some("#0D1215".into())))).collect();
            (classes, cf(move |p, _| kinds.iter().position(|k| *k == jstr(p.get("name"))).unwrap_or(0) as u16))
        }
        "haul" => (vec![line(2.6, None)], cf(|_, _| 0)),
        "daylight" => (vec![line(1.8, Some([5.0, 3.0]))], cf(|_, _| 0)),
        _ => match d.get("layers").arr().iter().find(|l| l.get("key").s() == Some(key)).and_then(|l| l.get("kind").s()) {
            Some("polygon") => (vec![poly()], cf(|_, _| 0)),
            Some("point") => (vec![class("", None, None, sym("circle", 5.6, col(color, 0.95), Some("#0D1215".into())))], cf(|_, _| 0)),
            _ => (vec![line(1.8, None)], cf(|_, _| 0)),
        },
    }
}

fn design_gis(d: &J, surfaces: Option<&J>) -> Vec<Layer> {
    let depths = depth_map(surfaces);
    let mut out = Vec::new();
    for (gkey, sub) in GIS_SUBS {
        for spec in d.get("layers").arr().iter().filter(|l| l.get("group").s() == Some(gkey)) {
            let key = spec.get("key").s().unwrap_or("");
            let feats: Vec<&J> = d.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some(key)).collect();
            if feats.is_empty() {
                continue;
            }
            let color = spec.get("color").s().unwrap_or("#cccccc");
            let (classes, class_of) = gis_classes(key, gkey, color, d);
            let label = format!("{} ({})", jstr(spec.get("name")), jstr(spec.get("count")));
            let prov = spec.get("provenance").s().map(|s| s.to_string());
            let mut l = Layer::new(&format!("design/gis_{key}"), Some(sub), &label, GIS_ON.contains(&key), classes, prov);
            for f in feats {
                let g = f.get("geometry");
                let mut p = f.get("properties").clone();
                if key == "exc" {
                    // the app writes the depth onto the feature so its popup sees it
                    if let J::Obj(v) = &mut p {
                        v.push(("depth_ft".into(), num(exc_depth(&depths, f.get("properties")))));
                    }
                }
                let name = if p.get("name").truthy() { jstr(p.get("name")) } else { "Design feature".into() };
                let ty = g.get("type").s().unwrap_or("");
                let c = class_of(&p, ty);
                match ty {
                    "Polygon" => {
                        let rings: Vec<(Vec<[f64; 2]>, bool)> = g.get("coordinates").arr().iter().enumerate().map(|(i, r)| (path(r), i > 0)).collect();
                        l.polygon(c, &name, &rings, p);
                    }
                    "LineString" => l.line(c, &name, &[path(g.get("coordinates"))], p),
                    "Point" => {
                        if let Some(at) = xy(g.get("coordinates")) {
                            l.point(c, &name, at, p);
                        }
                    }
                    _ => {}
                }
            }
            if key == "exc" {
                for (at, p) in callouts(d, surfaces) {
                    let name = jstr(p.get("name"));
                    l.point(2, &name, at, p);
                }
            }
            out.push(l);
        }
    }
    out
}

// ---- EA's native CAD (js/cadnative.js)

/// The sub-heading every CAD layer sits under in the design group.
pub const CAD_SUB: &str = "EA CAD (native)";
/// The engine's style table holds at most this many classes per layer.
pub const MAX_CLASSES: usize = 16;
/// js/cadnative.js `DEFAULT_LAYER_OFF` (planner rulings F1 / D2): EA's sheet
/// viewport frames, the AutoCAD match lines and a detail call-out with its
/// leader parked out in the lake. All three are annotation about the drawings,
/// not anything on the ground, and the current app hides them by default. A
/// pack has no Layer manager to bring them back from, so they are left out of
/// it altogether rather than shipped as a class nobody can see.
pub const CAD_SUPPRESSED: [&str; 3] = ["G-ANNO-SYMB", "G-ANNO-MATC", "G-ANNO-DETL-PROP"];
/// js/cadnative.js `RELABEL`: the CAD groups whose shipped label collides with
/// a curated layer's say which one they are.
const CAD_RELABEL: [(&str, &str); 6] = [
    ("exc", "Limits of excavation — CAD linework"),
    ("du", "Decision units — CAD linework"),
    ("haul", "Haul and access routes — CAD linework"),
    ("staging", "Stockpile and staging — CAD linework"),
    ("tree", "Trees and vegetation — CAD linework"),
    ("contour", "Contours — CAD (EA drafting)"),
];
/// js/cadnative.js `render`'s `isDesign` list ("repo" and "borrow" are in that
/// list too, but the payload has no group by either name).
const CAD_DESIGN: [&str; 5] = ["exc", "daylight", "grade", "staging", "haul"];
/// What `SBMM.popups.forCad` reads off a feature, in the order it prints them.
const CAD_POPUP: [&str; 17] = ["layer", "type", "block", "text", "depth_ft", "depth_uncertain", "depth_source", "z_min", "z_max", "z", "attribs", "linetype", "lineweight", "pattern", "file", "handle", "also_in"];

/// The JSON a datajs payload assigns: `SBMM_DATA["<key>"]=<json>;`.
pub fn js_assigned(s: &str, key: &str) -> R<J> {
    let tag = format!("SBMM_DATA[\"{key}\"]=");
    let at = s.find(&tag).ok_or_else(|| format!("no {tag} in the payload"))? + tag.len();
    let body = s[at..].trim_end();
    let body = body.strip_suffix(';').unwrap_or(body);
    serde_json::from_str(body).map_err(|e| format!("{key}: {e}"))
}

/// EA's CAD as the current app holds it once both halves are in: the eager
/// core (`datajs/d_cad_native.js`) and the deferred half it names in
/// `lazy_payload` (`datajs/d_<name>.js`, the feature list as one JSON string),
/// concatenated in that order — the order js/cadnative.js `index()` files the
/// features in, and so the order each group draws them in. The pre-v31 shape
/// (the string inline under `lazy`) is read too.
pub fn read_cad(repo: &Path) -> R<Option<(J, Vec<J>)>> {
    let p = repo.join("datajs/d_cad_native.js");
    if !p.exists() {
        return Ok(None);
    }
    let core = js_assigned(&fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?, "cad_native")?;
    let text = match (core.get("lazy").s(), core.get("lazy_payload").s()) {
        (Some(s), _) => Some(s.to_string()),
        (None, Some(k)) => {
            let lp = repo.join(format!("datajs/d_{k}.js"));
            match js_assigned(&fs::read_to_string(&lp).map_err(|e| format!("{}: {e}", lp.display()))?, k)? {
                J::Str(s) => Some(s),
                _ => return Err(format!("{}: the deferred half is not a JSON string", lp.display())),
            }
        }
        _ => None,
    };
    let mut feats: Vec<J> = core.get("features").arr().to_vec();
    if let Some(t) = text {
        let lz: J = serde_json::from_str(&t).map_err(|e| format!("cad_native_lazy: {e}"))?;
        feats.extend(lz.arr().iter().cloned());
    }
    Ok(Some((core, feats)))
}

/// How the current app strokes one CAD layer: the colour EA gave its entities
/// (ByLayer resolved, read off the features), the width js/cadnative.js
/// `render` gives an open line (1.9 design, 1.0 otherwise) or a closed outline
/// (2.0 / 1.1), and the daylight group's dash. No fill: that module never fills.
#[derive(Clone, Debug, PartialEq)]
pub struct CadStyle {
    pub color: String,
    pub width: f32,
    pub dash: Option<[f32; 2]>,
    /// The layer has block inserts, drawn as a dot.
    pub point: bool,
}

impl CadStyle {
    fn draws_like(&self, o: &CadStyle) -> bool {
        self.color == o.color && self.width == o.width && self.dash == o.dash
    }
    fn class(&self, name: &str) -> Class {
        // a block insert: L.circleMarker radius 2.2, a dark 1-px edge, fill at .9
        let point = self.point.then(|| Symbol { shape: "circle".into(), size: 4.4, color: col(&self.color, 0.9), outline: Some("#0D1215".into()) });
        class(name, stroke(&self.color, 1.0, self.width, 0.0, self.dash), None, point)
    }
}

/// The style of one CAD layer from the features of it that are packed. A
/// layer whose entities carry more than one colour takes its commonest (the
/// first seen on a tie); a class has one colour. Its width follows the
/// commonest of open lines and closed outlines among its lines.
pub fn cad_style(group: &str, feats: &[&J]) -> CadStyle {
    let design = CAD_DESIGN.contains(&group);
    let mut colours: Vec<(String, usize)> = Vec::new();
    let (mut open, mut closed, mut point) = (0usize, 0usize, false);
    for f in feats {
        let c = f.get("color").s().unwrap_or("#cccccc").to_uppercase();
        match colours.iter_mut().find(|e| e.0 == c) {
            Some(e) => e.1 += 1,
            None => colours.push((c, 1)),
        }
        match f.get("kind").s() {
            Some("point") | Some("block") => point = true,
            _ if f.get("closed").truthy() => closed += 1,
            _ => open += 1,
        }
    }
    let mut best = 0;
    for (i, e) in colours.iter().enumerate() {
        if e.1 > colours[best].1 {
            best = i;
        }
    }
    let color = colours.get(best).map(|e| e.0.clone()).unwrap_or_else(|| "#CCCCCC".into());
    let is_closed = closed > open;
    let width = match (design, is_closed) {
        (true, true) => 2.0,
        (true, false) => 1.9,
        (false, true) => 1.1,
        (false, false) => 1.0,
    };
    let dash = (group == "daylight" && !is_closed).then_some([5.0, 3.0]);
    CadStyle { color, width, dash, point }
}

/// One class of a CAD layer: its name, how it draws and which CAD layers
/// (indices into the list it was made from) are drawn in it.
#[derive(Clone, Debug, PartialEq)]
pub struct CadClass {
    pub name: String,
    pub style: CadStyle,
    pub members: Vec<usize>,
}

/// One class per CAD layer `(name, style, features)`, in the order given, while
/// that fits the style table. Over it, CAD layers the app draws identically
/// (same colour, width and dash; nothing is filled) share the class of the
/// first of them; still over it, the least populated classes go into a last
/// class called "other", drawn as its most populated member.
pub fn cad_merge(layers: &[(String, CadStyle, usize)], max: usize) -> Vec<CadClass> {
    let one: Vec<CadClass> = layers.iter().enumerate().map(|(i, l)| CadClass { name: l.0.clone(), style: l.1.clone(), members: vec![i] }).collect();
    if one.len() <= max {
        return one;
    }
    let mut out: Vec<CadClass> = Vec::new();
    for (i, l) in layers.iter().enumerate() {
        match out.iter_mut().find(|c| c.style.draws_like(&l.1)) {
            Some(c) => {
                c.members.push(i);
                c.style.point |= l.1.point;
            }
            None => out.push(CadClass { name: l.0.clone(), style: l.1.clone(), members: vec![i] }),
        }
    }
    if out.len() <= max {
        return out;
    }
    let pop = |c: &CadClass| c.members.iter().map(|&i| layers[i].2).sum::<usize>();
    let mut rank: Vec<usize> = (0..out.len()).collect();
    rank.sort_by(|&a, &b| pop(&out[b]).cmp(&pop(&out[a])).then(a.cmp(&b)));
    let keep: HashSet<usize> = rank[..max - 1].iter().copied().collect();
    let (mut kept, mut rest): (Vec<CadClass>, Vec<CadClass>) = (Vec::new(), Vec::new());
    for (i, c) in out.into_iter().enumerate() {
        if keep.contains(&i) {
            kept.push(c);
        } else {
            rest.push(c);
        }
    }
    let mut lead = &rest[0];
    for c in &rest[1..] {
        if pop(c) > pop(lead) {
            lead = c;
        }
    }
    let mut style = lead.style.clone();
    style.point = rest.iter().any(|c| c.style.point);
    let mut members: Vec<usize> = rest.iter().flat_map(|c| c.members.iter().copied()).collect();
    members.sort();
    kept.push(CadClass { name: "other".into(), style, members });
    kept
}

/// What happened to one CAD group on its way into the pack.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CadReport {
    pub key: String,
    /// Features the payload files under this group (what the app draws for it).
    pub source: usize,
    pub suppressed: usize,
    /// Text entities, per CAD layer.
    pub text: Vec<(String, usize)>,
    /// Those of them that say something and have a place: packed, as names.
    pub named: usize,
    pub hatch: usize,
    pub block: usize,
    /// Kinds the app does not draw.
    pub other: usize,
    /// Merged classes: the class and the CAD layers drawn in it.
    pub merged: Vec<(String, Vec<String>)>,
    /// CAD layers drawn in a colour other than their class's: (layer, features).
    pub off_colour: Vec<(String, usize)>,
}

/// The CAD layers: one per UI group of the payload (js/cadnative.js `build`,
/// in its order), one class per EA CAD layer. Every line, closed outline,
/// hatch boundary and leader is a line — a closed one closed by repeating its
/// first vertex, never a polygon: the app draws CAD outlines unfilled and only
/// the stroke takes a click, and a polygon would answer a click anywhere
/// inside it. A block insert is a point. Text is not packed.
pub fn cad_layers(core: &J, feats: &[J]) -> (Vec<Layer>, Vec<CadReport>) {
    let meta = core.get("meta");
    let (mut layers, mut reports) = (Vec::new(), Vec::new());
    for spec in meta.get("groups").arr() {
        let key = spec.get("key").s().unwrap_or("");
        let mut rep = CadReport { key: key.into(), ..Default::default() };
        let mut by_layer: Vec<(String, Vec<&J>)> = Vec::new();
        let mut kept: Vec<&J> = Vec::new();
        let mut notes: Vec<(&J, [f64; 2], String)> = Vec::new();
        for f in feats.iter().filter(|f| f.get("group").s() == Some(key)) {
            rep.source += 1;
            let name = f.get("layer").s().unwrap_or("").to_string();
            if CAD_SUPPRESSED.contains(&name.as_str()) {
                rep.suppressed += 1;
                continue;
            }
            match f.get("kind").s() {
                Some("text") => {
                    match rep.text.iter_mut().find(|t| t.0 == name) {
                        Some(t) => t.1 += 1,
                        None => rep.text.push((name, 1)),
                    }
                    // what it says, where it is written: a name on the view and nothing else
                    if let (Some(t), Some(at)) = (cad_text(f), xy(f.get("coords"))) {
                        notes.push((f, at, t));
                    }
                    continue;
                }
                Some("hatch") => rep.hatch += 1,
                Some("block") => rep.block += 1,
                Some("line") | Some("leader") | Some("point") => {}
                _ => {
                    rep.other += 1;
                    continue;
                }
            }
            kept.push(f);
            match by_layer.iter_mut().find(|e| e.0 == name) {
                Some(e) => e.1.push(f),
                None => by_layer.push((name, vec![f])),
            }
        }
        if by_layer.is_empty() && notes.is_empty() {
            reports.push(rep);
            continue;
        }
        rep.named = notes.len();
        let styles: Vec<(String, CadStyle, usize)> = by_layer.iter().map(|(n, fs)| (n.clone(), cad_style(key, fs), fs.len())).collect();
        let classes = cad_merge(&styles, MAX_CLASSES - !notes.is_empty() as usize);
        for c in classes.iter().filter(|c| c.members.len() > 1) {
            rep.merged.push((c.name.clone(), c.members.iter().map(|&i| styles[i].0.clone()).collect()));
        }
        let mut class_of: HashMap<&str, u16> = HashMap::new();
        for (ci, c) in classes.iter().enumerate() {
            for &i in &c.members {
                class_of.insert(styles[i].0.as_str(), ci as u16);
            }
        }
        let label = CAD_RELABEL.iter().find(|r| r.0 == key).map(|r| r.1.to_string()).unwrap_or_else(|| jstr(spec.get("label")));
        let label = format!("{label} ({})", jstr(spec.get("count")));
        let text: usize = rep.text.iter().map(|t| t.1).sum();
        let prov = format!(
            "{} — native CAD, group \"{key}\" (datajs/d_cad_native.js and its deferred half). One class per EA CAD layer, coloured as EA drew it (ByLayer resolved). Closed outlines and hatch boundaries are drawn as lines, unfilled, as the current app draws them; {} of its {text} text entities say something and are written where EA wrote them, from {CAD_TEXT_FT_PER_PX} ft to the pixel and closer; {} features on {} are left out as paper annotation.",
            jstr(meta.get("source")),
            notes.len(),
            rep.suppressed,
            CAD_SUPPRESSED.join(", ")
        );
        let mut decls: Vec<Class> = classes.iter().map(|c| c.style.class(&c.name)).collect();
        if !notes.is_empty() {
            decls.push(names(CAD_TEXT, "note", 0.0, 0.0, 0.0));
        }
        let mut l = Layer::new(&format!("design/cad_{key}"), Some(CAD_SUB), &label, false, decls, Some(prov));
        if !notes.is_empty() {
            l.decl.label_max_ft_per_px = Some(CAD_TEXT_FT_PER_PX);
            l.decl.label_priority = 0.5;
        }
        for (name, fs) in &by_layer {
            let ci = class_of[name.as_str()];
            let want = &classes[ci as usize].style.color;
            let off = fs.iter().filter(|f| f.get("color").s().map(|c| c.to_uppercase()) != Some(want.clone())).count();
            if off > 0 {
                rep.off_colour.push((name.clone(), off));
            }
        }
        // in the payload's own order, which is the order the app draws them in
        for f in kept {
            let name = f.get("layer").s().unwrap_or("");
            let ci = class_of[name];
            let p = J::Obj(CAD_POPUP.iter().filter(|k| !matches!(f.get(k), J::Null)).map(|k| (k.to_string(), f.get(k).clone())).collect());
            match f.get("kind").s() {
                Some("point") | Some("block") => {
                    if let Some(at) = xy(f.get("coords")) {
                        l.point(ci, name, at, p);
                    }
                }
                _ => l.line(ci, name, &[cad_run(f)], p),
            }
        }
        // the text after everything drawn, so the drawn features keep the payload's order
        for (f, at, t) in notes {
            let p = J::Obj(CAD_POPUP.iter().filter(|k| !matches!(f.get(k), J::Null)).map(|k| (k.to_string(), f.get(k).clone())).collect());
            l.point(classes.len() as u16, &t, at, p);
        }
        layers.push(l);
        reports.push(rep);
    }
    (layers, reports)
}

/// The class EA's text is in, in each CAD layer that has any.
pub const CAD_TEXT: &str = "Text";
/// EA's text is 4 to 5 ft tall on the drawing: it is written on the view from
/// two feet to the pixel and closer.
pub const CAD_TEXT_FT_PER_PX: f64 = 2.0;

/// What a CAD text entity says, on one line: its lines joined, or nothing if it says nothing.
pub fn cad_text(f: &J) -> Option<String> {
    let t: Vec<&str> = f.get("text").s()?.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    (!t.is_empty()).then(|| t.join(" · "))
}

/// A CAD line's vertices, closed by repeating the first when the entity is
/// closed and the source did not already repeat it.
pub fn cad_run(f: &J) -> Vec<[f64; 2]> {
    let mut pts = path(f.get("coords"));
    if f.get("closed").truthy() && pts.len() > 1 && pts.first() != pts.last() {
        pts.push(pts[0]);
    }
    pts
}

// ---- storm drainage (js/storm.js)

const STORM: &str = "#7FA7C9";
const STORM_BROKEN: &str = "#E4796A";
const STORM_SUB: &str = "Storm drainage — EA CAD + Jacobs survey";
/// js/storm.js `GLYPH`, in its order, as the nearest catalog symbol. The app's
/// glyphs are outlines on a 14-px icon; an outline is a transparent fill with
/// the storm colour as the outline.
const STORM_KINDS: [(&str, &str, f32, bool); 8] = [
    ("grate", "square", 11.0, false),
    ("round_inlet", "ring", 11.0, false),
    ("fes", "triangle", 11.0, false),
    ("pipe_end", "cross", 9.0, true),
    ("bend", "circle", 5.2, true),
    ("junction", "square", 11.0, false),
    ("outfall", "triangle", 12.0, true),
    ("inferred", "diamond", 11.0, false),
];

pub fn storm_inferred(c: &J) -> bool {
    matches!(c.get("source").s(), Some("inferred") | Some("structures_chain"))
}

fn storm(d: &J) -> Vec<Layer> {
    let nodes = d.get("nodes").arr();
    let byid: HashMap<&str, &J> = nodes.iter().filter_map(|n| Some((n.get("id").s()?, n))).collect();
    let kind_of = |n: &J| {
        let k = n.get("kind").s().unwrap_or("");
        if STORM_KINDS.iter().any(|s| s.0 == k) {
            k.to_string()
        } else {
            "inferred".into()
        }
    };
    let kinds: Vec<&(&str, &str, f32, bool)> = STORM_KINDS.iter().filter(|s| nodes.iter().any(|n| kind_of(n) == s.0)).collect();
    let mut out = Vec::new();
    for spec in d.get("layers").arr() {
        let key = spec.get("key").s().unwrap_or("");
        let label = format!("{} ({})", jstr(spec.get("name")), jstr(spec.get("count")));
        let prov = spec.get("provenance").s().map(|s| s.to_string());
        let id = format!("framework/{key}");
        match key {
            "storm_nodes" => {
                let classes = kinds
                    .iter()
                    .map(|(k, shape, size, filled)| {
                        let fill = if *filled || *shape == "ring" { col(STORM, 1.0) } else { col(STORM, 0.0) };
                        class(&k.replace('_', " "), None, None, sym(shape, *size, fill, (!filled).then(|| col(STORM, 1.0))))
                    })
                    .collect();
                let mut l = Layer::new(&id, Some(STORM_SUB), &label, true, classes, prov);
                for n in nodes {
                    let k = kind_of(n);
                    let c = kinds.iter().position(|s| s.0 == k).unwrap_or(0) as u16;
                    let name = if n.get("name").truthy() { jstr(n.get("name")) } else { jstr(n.get("id")) };
                    if let (Some(x), Some(y)) = (n.get("x").f(), n.get("y").f()) {
                        l.point(c, &name, [x, y], n.without(&["x", "y"]));
                    }
                }
                out.push(l);
            }
            "storm_cad" | "storm_inferred" => {
                let dash = (key == "storm_inferred").then_some([9.0, 6.0]);
                let classes = vec![class("assumed working", stroke(STORM, 0.92, 2.5, 1.1, dash), None, None), class("broken", stroke(STORM_BROKEN, 1.0, 3.0, 1.1, Some([2.0, 5.0])), None, None)];
                let mut l = Layer::new(&id, Some(STORM_SUB), &label, true, classes, prov);
                for c in d.get("conduits").arr().iter().filter(|c| storm_inferred(c) == (key == "storm_inferred")) {
                    let pts = path(c.get("pts"));
                    if pts.len() < 2 {
                        continue;
                    }
                    // js/storm.js `labelOf`: each end's structure name (its id when it has none)
                    let nm = |id: &J| byid.get(jstr(id).as_str()).filter(|n| n.get("name").truthy()).map(|n| jstr(n.get("name"))).unwrap_or_else(|| jstr(id));
                    let label = format!("{} → {}", nm(c.get("from")), nm(c.get("to")));
                    let broken = c.get("status").s() == Some("broken");
                    l.line(broken as u16, &label, &[pts], c.without(&["pts"]));
                }
                out.push(l);
            }
            _ => {}
        }
    }
    out
}

// ---- the August-2026 survey (js/survey.js)

pub fn survey_heavy(key: &str) -> bool {
    matches!(key, "survey_pipe" | "survey_wall" | "survey_pit")
}

fn survey(d: &J) -> Vec<Layer> {
    let mut out = Vec::new();
    for spec in d.get("layers").arr() {
        let key = spec.get("key").s().unwrap_or("");
        let feats: Vec<&J> = d.get("features").arr().iter().filter(|f| f.get("properties").get("layer").s() == Some(key)).collect();
        if feats.is_empty() {
            continue;
        }
        let color = spec.get("color").s().unwrap_or("#FF9F1C");
        let heavy = survey_heavy(key);
        let dash = (key == "survey_pipe").then_some([8.0, 4.0]);
        let classes = vec![if heavy { class("", stroke(color, 0.95, 2.4, 1.0, dash), None, None) } else { class("", stroke(color, 0.7, 1.2, 0.0, dash), None, None) }];
        let label = format!("{} ({})", jstr(spec.get("name")), jstr(spec.get("count")));
        let mut l = Layer::new(&format!("invest/survey_{key}"), Some("Survey — Aug 2026 (Jacobs)"), &label, true, classes, spec.get("provenance").s().map(|s| s.to_string()));
        for f in feats {
            let g = f.get("geometry");
            if g.get("type").s() != Some("LineString") {
                continue;
            }
            let p = f.get("properties").clone();
            let name = if p.get("name").truthy() { jstr(p.get("name")) } else { "Survey linework".into() };
            l.line(0, &name, &[path(g.get("coordinates"))], p);
        }
        out.push(l);
    }
    out
}

// ---- the named site areas (js/siteareas.js)

fn site_areas(d: &J, sampled: &std::collections::HashMap<String, Vec<(String, String)>>) -> Layer {
    let c = "#C9B37E";
    let classes = vec![class("", stroke(c, 0.85, 1.2, 0.0, Some([6.0, 4.0])), Some(col(c, 0.03)), None)];
    let feats = d.get("features").arr();
    let label = format!("Site areas — SBMM.kmz ({})", feats.len());
    let mut l = Layer::new("invest/site_areas", None, &label, false, classes, d.get("source").s().map(|s| s.to_string()));
    for f in feats {
        let rings: Vec<(Vec<[f64; 2]>, bool)> = f.get("rings").arr().iter().enumerate().map(|(i, r)| (path(r), i > 0)).collect();
        let Some(outer) = rings.first().filter(|r| r.0.len() >= 3) else { continue };
        // the popup shows what js/siteareas.js `props()` computes from the outline
        let r = &outer.0;
        let mut a = 0.0;
        let mut j = r.len() - 1;
        for i in 0..r.len() {
            a += (r[j][0] + r[i][0]) * (r[j][1] - r[i][1]);
            j = i;
        }
        let ac = (a / 2.0).abs() / 43560.0;
        let name = jstr(f.get("name"));
        let mut p = vec![("name", f.get("name").clone()), ("acres", num((ac * 100.0).round() / 100.0)), ("area_sf", num((ac * 43560.0).round())), ("note", st("outline from SBMM.kmz · not surveyed"))];
        // and what was sampled of the pile that stands there, by nobody knows where on it
        p.extend(sampled.get(&name).into_iter().flatten().map(|(k, v)| (k.as_str(), st(v))));
        let p = obj(p);
        l.polygon(0, &name, &rings, p);
    }
    l
}

// ---- sample results (js/layers.js `symbolizePoints`, its default "exc" mode)

fn samples_layer(d: &J) -> Layer {
    let s = |c: &str| sym("circle", 9.0, col(c, 0.95), Some("#0D1215".into()));
    let classes = vec![class("exceeds RG", None, None, s("#E4796A")), class("below", None, None, s("#5FBF8F"))];
    let pts: Vec<&J> = d.arr().iter().filter(|p| p.get("sampled").truthy()).collect();
    let mut l = Layer::new("invest/samples", None, &format!("Sample results ({})", pts.len()), false, classes, None);
    for p in pts {
        if let (Some(x), Some(y)) = (p.get("x").f(), p.get("y").f()) {
            let c = if p.get("exc").truthy() { 0 } else { 1 };
            l.point(c, &jstr(p.get("id")), [x, y], p.without(&["x", "y"]));
        }
    }
    l
}

// ---- baked point datasets (js/datasets.js)

/// `KIND_DEFAULT`: the colour and symbol a dataset's kind gives it.
pub fn kind_default(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "wells" => ("#4FD2E8", "well"),
        "borings" => ("#E8B34B", "boring"),
        _ => ("#7CD0E6", "circle"),
    }
}

/// The row id of a dataset: the slug of its row's label, which is the escaped
/// name and the point count.
pub fn dataset_slug(name: &str, n: usize) -> String {
    slug(&format!("{} ({n})", esc(name)))
}

pub(crate) fn datasets(repo: &Path, taken: &mut HashSet<String>) -> R<Vec<Layer>> {
    // (in the order of the files' names: tools/build_data.py bakes them so, and that is the order js/datasets.js
    // registers them in; a file the investigation has corrected is read from there)
    let mut out = Vec::new();
    for f in crate::pdi::files(repo) {
        let Some(d) = read(repo, &f)? else { continue };
        let pts = d.get("points").arr();
        if pts.is_empty() {
            continue; // add() refuses a dataset with no points
        }
        let kind = match d.get("kind").s() {
            Some(k @ ("generic" | "wells" | "borings")) => k,
            _ => "generic",
        };
        let (kc, ks) = kind_default(kind);
        let style = d.get("style");
        let color = style.get("color").s().unwrap_or(kc).to_string();
        let shape = style.get("shape").s().unwrap_or(ks).to_string();
        let size = style.get("size").f().unwrap_or(6.0) as f32;
        let name = jstr(d.get("name"));
        let id = unique_id(taken, dataset_slug(&name, pts.len()));
        // the filled symbols carry a thin dark edge; the well and the boring are
        // drawn by their own convention (js/datasets.js `svgSymbol`)
        let outline = (!matches!(shape.as_str(), "well" | "boring")).then(|| "#0D1215".to_string());
        let mut c = class("", None, None, sym(&shape, size * 2.0, col(&color, 1.0), outline));
        c.labelled = style.get("labels").truthy();
        let on = d.get("defaultOn") != &J::Bool(false);
        let mut l = Layer::new(&format!("invest/{id}"), Some("Datasets"), &format!("{name} ({})", pts.len()), on, vec![c], d.get("source").s().map(|s| s.to_string()));
        for p in pts {
            if let (Some(x), Some(y)) = (p.get("x").f(), p.get("y").f()) {
                let label = jstr(p.get("id"));
                let mut a = vec![("id".to_string(), J::Str(label.clone()))];
                a.extend(p.get("a").entries().iter().cloned());
                l.point(0, &label, [x, y], J::Obj(a));
            }
        }
        // the 2025 borings: what was logged down each hole travels as a chunk of its own
        if d.get("id").s() == Some(LOGS_OF) {
            if let Some(logs) = read(repo, LOGS_SRC)? {
                let named: HashSet<&str> = l.geom.features.iter().map(|f| f.label.as_str()).collect();
                for h in logs.get("holes").arr() {
                    let id = jstr(h.get("id"));
                    if !named.contains(id.as_str()) {
                        return Err(format!("{LOGS_SRC}: hole {id} is not a point of {f}"));
                    }
                    l.more.push((format!("{LOGS}{id}"), serde_json::to_string(h).expect("a log serialises").into_bytes()));
                }
                l.decl.logs = Some(LOGS.into());
                println!("layers: boring logs: {} holes of {}, {} bytes", l.more.len(), l.geom.features.len(), l.more.iter().map(|m| m.1.len()).sum::<usize>());
            }
        }
        out.push(l);
    }
    Ok(out)
}

/// The laboratory's metals, where they are read from, and the two tables they
/// travel as: by hole (the 2025 borings' and test pits' intervals) and by
/// sample location (the validated suites).
pub(crate) const METALS_SRC: &str = "data/lab_metals.json";
pub const METALS: [(&str, &str); 2] = [("m/holes", "holes"), ("m/samples", "samples")];

/// The lab metals as two chunks, and each layer whose features are in one told
/// so: a table is `{units, levels, records}` — the screening levels with the
/// records they screen, so a card needs nothing else. A point dataset is
/// looked up in the holes, the sample results in the samples; a layer none of
/// whose features is in its table is not told anything.
fn metals(repo: &Path, layers: &mut [Layer]) -> R<Vec<(String, Vec<u8>)>> {
    let Some(d) = read(repo, METALS_SRC)? else {
        println!("layers: no {METALS_SRC}: no laboratory results on any card");
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    // the holes' are the investigation's own tables and EA's where the repository has them (pdi.rs)
    let own = crate::pdi::metals(repo, layers)?;
    let holes = own.is_some();
    out.extend(own.into_iter().flatten());
    for (key, section) in METALS.into_iter().filter(|m| !holes || m.1 != "holes") {
        let records = d.get(section);
        let ids: HashSet<&str> = records.entries().iter().map(|e| e.0.as_str()).collect();
        let mut said = Vec::new();
        for l in layers.iter_mut().filter(|l| if section == "samples" { l.decl.id == "invest/samples" } else { l.decl.sub.as_deref() == Some("Datasets") }) {
            let n = l.geom.features.iter().filter(|f| ids.contains(f.label.as_str())).count();
            if n > 0 {
                l.decl.metals = Some(key.to_string());
                said.push(format!("{} {n} of {}", l.decl.id, l.geom.features.len()));
            }
        }
        let table = obj(vec![("units", d.get("units").clone()), ("levels", d.get("levels").clone()), ("records", records.clone())]);
        let bytes = serde_json::to_string(&table).expect("a table serialises").into_bytes();
        println!("layers: lab metals by {section}: {} records, {} bytes; {}", ids.len(), bytes.len(), if said.is_empty() { "no layer has any".to_string() } else { said.join(", ") });
        out.push((key.to_string(), bytes));
    }
    Ok(out)
}

/// The packed lab metals against their source: each table's records and levels
/// are the source's own, and every record belongs to a feature of a layer that
/// was told of the table (a record no card can reach is a record lost).
fn verify_metals(repo: &Path, cat: &Catalog, file: &dyn Fn(&str) -> R<Vec<u8>>, labels: &HashMap<String, Vec<String>>) -> R<Vec<String>> {
    let Some(src) = vread(repo, METALS_SRC) else { return Ok(Vec::new()) };
    let mut said = Vec::new();
    let holes = repo.join(crate::pdi::SRC).exists();
    if holes {
        said = crate::pdi::verify(repo, cat, file, labels, &lots_of(repo))?;
    }
    for (key, section) in METALS.into_iter().filter(|m| !holes || m.1 != "holes") {
        let t: serde_json::Value = serde_json::from_slice(&file(key)?).map_err(|e| format!("{key}: {e}"))?;
        if t["records"] != src[section] || t["levels"] != src["levels"] || t["units"] != src["units"] {
            return Err(format!("{key} is not the source's {section}"));
        }
        let of: Vec<&LayerDecl> = cat.layers.iter().filter(|l| l.metals.as_deref() == Some(key)).collect();
        let reach: HashSet<&str> = of.iter().filter_map(|l| labels.get(&l.id)).flatten().map(String::as_str).collect();
        let records = src[section].as_object().ok_or(format!("{METALS_SRC}: no {section}"))?;
        let lost: Vec<&String> = records.keys().filter(|k| !reach.contains(k.as_str())).collect();
        if !lost.is_empty() {
            return Err(format!("{key}: {} records belong to no feature of a layer that has the table ({})", lost.len(), lost.iter().take(4).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
        }
        said.push(format!("{key}: {} records, each the source's own, all within reach of {}", records.len(), of.iter().map(|l| l.id.as_str()).collect::<Vec<_>>().join(" + ")));
    }
    Ok(said)
}

/// Which of the Elem Colony's lots, or which part of OU-4, a place is inside, if it is inside one (EA's geodatabase).
pub(crate) fn lots_of(repo: &Path) -> impl Fn(f64, f64) -> Option<String> {
    let d = vread(repo, "data/design_gis.json").unwrap_or_default();
    let lots: Vec<(String, Vec<[f64; 2]>)> = d["features"].as_array().into_iter().flatten().filter(|f| f["properties"]["layer"] == "lots" || vs(&f["properties"]["name"]).starts_with("OU-4")).map(|f| (vs(&f["properties"]["name"]), vpath(&f["geometry"]["coordinates"][0]))).collect();
    move |x, y| lots.iter().find(|l| in_ring(&l.1, x, y)).map(|l| l.0.clone())
}

/// The key prefix of a boring's log, the dataset whose points have them, and where they are read from.
pub const LOGS: &str = "l/";
pub(crate) const LOGS_OF: &str = "borings2025";
pub(crate) const LOGS_SRC: &str = "data/borings_logs.json";

/// The packed boring logs against their source: every hole of the source is a
/// chunk that reads back as the same JSON, and is a named point of its layer.
fn verify_logs(repo: &Path, d: &LayerDecl, v: &VectorLayer, file: &dyn Fn(&str) -> R<Vec<u8>>, man: &sbmm_core::pack::Manifest) -> R<String> {
    let prefix = d.logs.as_deref().unwrap_or("");
    let src = vread(repo, LOGS_SRC).ok_or(format!("no {LOGS_SRC}"))?;
    let holes = src["holes"].as_array().ok_or("no holes in the source")?;
    let named: HashSet<&str> = v.features.iter().map(|f| f.label.as_str()).collect();
    let mut bytes = 0;
    for h in holes {
        let id = h["id"].as_str().ok_or("a hole with no id")?;
        if !named.contains(id) {
            return Err(format!("hole {id} is not a point of the layer"));
        }
        let b = file(&format!("{prefix}{id}"))?;
        bytes += b.len();
        let back: serde_json::Value = serde_json::from_slice(&b).map_err(|e| format!("{prefix}{id}: {e}"))?;
        if &back != h {
            return Err(format!("{prefix}{id} is not the hole of the source"));
        }
    }
    let packed = man.chunks.keys().filter(|k| k.starts_with(prefix)).count();
    if packed != holes.len() {
        return Err(format!("{packed} logs in the pack, {} holes in the source", holes.len()));
    }
    Ok(format!("logs: {} holes of {} points, each the source's own, {bytes} bytes", holes.len(), v.features.len()))
}

// ------------------------------------------------------------ the guard

/// Fail if the word "cultural", or any name, attribute text or coordinate from
/// data/cultural.json, is in any chunk this module wrote. The values found are
/// never printed: naming the chunk is enough.
pub fn guard_cultural(repo: &Path, chunks: &[(String, Vec<u8>)], origin: [f64; 2]) -> R<()> {
    let mut needles: Vec<String> = Vec::new();
    let mut points: HashSet<(i64, i64)> = HashSet::new();
    let q = |v: f64, o: f64| ((v - o) * UNITS_PER_FT).round() as i64;
    if let Some(c) = read(repo, "data/cultural.json")? {
        let mut text = |s: &str, min: usize| {
            let t = s.trim();
            if t.chars().count() >= min && t.parse::<f64>().is_err() {
                needles.push(t.to_lowercase());
            }
        };
        for l in c.get("layers").arr() {
            for (_, v) in l.entries() {
                if let Some(s) = v.s() {
                    text(s, 12);
                }
            }
        }
        for f in c.get("features").arr() {
            if let Some(s) = f.get("name").s() {
                text(s, 5);
            }
            for (_, v) in f.get("attrs").entries() {
                if let Some(s) = v.s() {
                    text(s, 10);
                }
            }
            let mut walk = vec![f.get("coords")];
            while let Some(j) = walk.pop() {
                if let Some(p) = xy(j) {
                    points.insert((q(p[0], origin[0]), q(p[1], origin[1])));
                } else {
                    walk.extend(j.arr());
                }
            }
        }
    }
    let hit = |s: &str| {
        let s = s.to_lowercase();
        s.contains("cultural") || needles.iter().any(|n| s.contains(n.as_str()))
    };
    for (k, b) in chunks {
        if k.to_lowercase().contains("cultural") {
            return Err(format!("chunk key {k} names the cultural resources"));
        }
        if k.starts_with("v/") {
            let v = VectorLayer::from_bytes(b, origin).map_err(|e| format!("{k}: {e}"))?;
            if v.features.iter().any(|f| hit(&f.label)) {
                return Err(format!("{k}: a label carries cultural-resources text"));
            }
            if v.coords.iter().any(|c| points.contains(&(q(c[0], origin[0]), q(c[1], origin[1])))) {
                return Err(format!("{k}: a vertex sits on a cultural-resources location"));
            }
        } else if k.starts_with("d/") {
            // a design file: its text, and every place in it
            let text = sbmm_core::capdesign::unpack(b)?;
            if hit(&text) {
                return Err(format!("{k}: carries cultural-resources text"));
            }
            let d = sbmm_core::capdesign::read(&text, None)?;
            if d.layers.iter().flat_map(|l| &l.features).flat_map(|f| &f.pts).any(|c| points.contains(&(q(c[0], origin[0]), q(c[1], origin[1])))) {
                return Err(format!("{k}: a point sits on a cultural-resources location"));
            }
        } else if k.starts_with("i/") || k.starts_with("t/") || k.starts_with("s/") {
            // a picture, or a table of numbers: not text, and a search of it for a word would only ever find noise
        } else if hit(&String::from_utf8_lossy(b)) {
            return Err(format!("{k}: carries cultural-resources text"));
        }
    }
    Ok(())
}

// ------------------------------------------------------------ verify

/// One feature as the verifier reads it straight from the source, by its own
/// code: serde_json's `Value`, not the builder's ordered reader.
pub(crate) struct RefF {
    kind: Kind,
    class: u16,
    label: String,
    parts: Vec<(Vec<[f64; 2]>, bool)>,
}

fn vpt(v: &serde_json::Value) -> Option<[f64; 2]> {
    Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?])
}
fn vpath(v: &serde_json::Value) -> Vec<[f64; 2]> {
    v.as_array().map(|a| a.iter().filter_map(vpt).collect()).unwrap_or_default()
}
fn vread(repo: &Path, rel: &str) -> Option<serde_json::Value> {
    serde_json::from_str(&fs::read_to_string(source_of(repo, rel)).ok()?).ok()
}
fn vs(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => js_num(n.as_f64().unwrap()),
        serde_json::Value::Null => "null".into(),
        o => o.to_string(),
    }
}
fn vtruthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64() != Some(0.0),
        serde_json::Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

impl RefF {
    pub(crate) fn new(kind: Kind, class: u16, label: String, parts: Vec<(Vec<[f64; 2]>, bool)>) -> Option<RefF> {
        let need = match kind {
            Kind::Point => 1,
            Kind::Line => 2,
            Kind::Polygon => 3,
        };
        let parts: Vec<(Vec<[f64; 2]>, bool)> = parts
            .into_iter()
            .map(|(mut p, h)| {
                if kind == Kind::Polygon && p.len() > 1 && p.first() == p.last() {
                    p.pop();
                }
                (p, h)
            })
            .filter(|(p, _)| p.len() >= need)
            .collect();
        (!parts.is_empty()).then_some(RefF { kind, class, label, parts })
    }
}

/// Ground under a point, said a second way: through the grids' own lattice
/// lookup (`Grid::at`) at the four nodes round the point.
fn ground_ref(stack: &[Grid], origin: [f64; 2], x: f64, y: f64) -> bool {
    for g in stack {
        let (dx, dy) = (x - origin[0], y - origin[1]);
        let c = g.cell as f64;
        let (i, j) = (((dx - g.ox as f64) / c).floor() as i64, ((dy - g.oy as f64) / c).floor() as i64);
        let inside = dx >= g.ox as f64 && dy >= g.oy as f64 && dx <= (g.ox + (g.w - 1) * g.cell) as f64 && dy <= (g.oy + (g.h - 1) * g.cell) as f64;
        if !inside || i >= g.w - 1 || j >= g.h - 1 {
            continue;
        }
        let n = |a: i64, b: i64| g.at(g.ox + (i + a) * g.cell, g.oy + (j + b) * g.cell).is_some();
        if n(0, 0) || n(1, 0) || n(0, 1) || n(1, 1) {
            return true;
        }
    }
    false
}

fn reference(repo: &Path, stack: &[Grid], origin: [f64; 2], cat: &Catalog, cad: Option<&[serde_json::Value]>) -> HashMap<String, Vec<RefF>> {
    use serde_json::Value as V;
    let mut m: HashMap<String, Vec<RefF>> = HashMap::new();
    let arr = |v: &V| v.as_array().cloned().unwrap_or_default();
    for (key, _, _, _, major) in CONTOURS {
        if let Some(d) = vread(repo, &format!("data/{key}.json")) {
            let mut out = Vec::new();
            for c in arr(&d) {
                let lv = c[0].as_f64().unwrap();
                // the split, again: walk the vertices, keep runs on ground, cut long chords over NoData
                let (mut runs, mut run): (Vec<Vec<[f64; 2]>>, Vec<[f64; 2]>) = (Vec::new(), Vec::new());
                for p in vpath(&c[1]) {
                    if !ground_ref(stack, origin, p[0], p[1]) {
                        runs.push(std::mem::take(&mut run));
                        continue;
                    }
                    if let Some(a) = run.last().copied() {
                        let mid = [(a[0] + p[0]) * 0.5, (a[1] + p[1]) * 0.5];
                        if (p[0] - a[0]).hypot(p[1] - a[1]) > 60.0 && !ground_ref(stack, origin, mid[0], mid[1]) {
                            runs.push(std::mem::take(&mut run));
                        }
                    }
                    run.push(p);
                }
                runs.push(run);
                let parts = runs.into_iter().filter(|r| r.len() >= 2).map(|r| (r, false)).collect();
                out.extend(RefF::new(Kind::Line, ((lv / major).fract() == 0.0) as u16, format!("{} ft", js_num(lv)), parts));
            }
            m.insert(format!("base/{key}"), out);
        }
    }
    if let Some(d) = vread(repo, "data/dus.json") {
        let cls = |n: &str| match n {
            "DU-1N" | "DU-1S" => 0,
            "DU-2" => 1,
            "DU-3" => 2,
            _ => 3,
        };
        m.insert(
            "framework/dus".into(),
            arr(&d)
                .iter()
                .filter_map(|x| {
                    let n = x["name"].as_str().unwrap_or("");
                    let mut parts = vec![(vpath(&x["ring"]), false)];
                    parts.extend(arr(&x["holes"]).iter().map(|h| (vpath(h), true)));
                    RefF::new(Kind::Polygon, cls(n), n.into(), parts)
                })
                .collect(),
        );
    }
    if let Some(d) = vread(repo, "data/piles.json") {
        m.insert(
            "framework/piles".into(),
            arr(&d)
                .iter()
                .filter_map(|p| {
                    let n = p["name"].as_str().unwrap_or("");
                    let label = if !n.is_empty() { n.to_string() } else if p["props"].is_object() { format!("{} — part {} (topo)", vs(&p["props"]["pile"]), vs(&p["props"]["part"])) } else { "pile".into() };
                    RefF::new(Kind::Polygon, n.contains("Fig 2") as u16, label, vec![(vpath(&p["ring"]), false)])
                })
                .collect(),
        );
    }
    if let Some(d) = vread(repo, "data/design_gis.json") {
        let depths: HashMap<String, f64> = vread(repo, "data/design/surfaces.json")
            .map(|s| {
                arr(&s["surfaces"])
                    .iter()
                    .filter(|x| x["id"] == "res_excbottom")
                    .flat_map(|x| arr(&x["depth_polygons"]))
                    .filter(|p| vtruthy(&p["area_sf_printed"]))
                    .map(|p| (format!("{}|{}", vs(&p["name"]), vs(&p["area_sf_printed"])), p["depth_ft"].as_f64().unwrap_or(1.0)))
                    .collect()
            })
            .unwrap_or_default();
        for decl in cat.layers.iter().filter(|l| l.id.starts_with("design/gis_")) {
            let key = &decl.id["design/gis_".len()..];
            let mut out = Vec::new();
            for f in arr(&d["features"]).iter().filter(|f| f["properties"]["layer"] == key) {
                let p = &f["properties"];
                let g = &f["geometry"];
                let label = if vtruthy(&p["name"]) { vs(&p["name"]) } else { "Design feature".into() };
                let ty = g["type"].as_str().unwrap_or("");
                // the class, restated from the class names the catalog gave this layer
                let cname = match key {
                    "exc" => {
                        let k = format!("{}|{}", if vtruthy(&p["name"]) { vs(&p["name"]) } else { String::new() }, if vtruthy(&p["area_sf"]) { vs(&p["area_sf"]) } else { "0".into() });
                        if *depths.get(&k).unwrap_or(&1.0) <= 0.75 { "0.5 ft" } else { "1.0 ft" }.to_string()
                    }
                    "bldg" => if ty == "Polygon" { "footprint" } else { "outline (open)" }.to_string(),
                    "util" => vs(&p["name"]),
                    _ => String::new(),
                };
                let class = decl.classes.iter().position(|c| c.name == cname).unwrap_or(usize::MAX) as u16;
                let r = match ty {
                    "Polygon" => RefF::new(Kind::Polygon, class, label, arr(&g["coordinates"]).iter().enumerate().map(|(i, r)| (vpath(r), i > 0)).collect()),
                    "LineString" => RefF::new(Kind::Line, class, label, vec![(vpath(&g["coordinates"]), false)]),
                    "Point" => vpt(&g["coordinates"]).and_then(|p| RefF::new(Kind::Point, class, label, vec![(vec![p], false)])),
                    _ => None,
                };
                out.extend(r);
            }
            if key == "exc" {
                // the call-outs: off the centroid of the first limit on that sheet, stepped per sheet
                let mut per: HashMap<String, f64> = HashMap::new();
                let ovr: Vec<V> = vread(repo, "data/design/surfaces.json").map(|s| arr(&s["surfaces"]).iter().filter(|x| x["id"] == "res_excbottom").flat_map(|x| arr(&x["depth_overrides_unapplied"])).collect()).unwrap_or_default();
                for o in ovr {
                    let sheet = vs(&o["sheet"]);
                    let Some(h) = arr(&d["features"]).into_iter().find(|f| f["properties"]["layer"] == "exc" && vs(&f["properties"]["sheet"]) == sheet && f["geometry"]["type"] == "Polygon") else { continue };
                    let r = vpath(&h["geometry"]["coordinates"][0]);
                    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
                    for (i, p) in r.iter().enumerate() {
                        let q = r[(i + 1) % r.len()];
                        let k = p[0] * q[1] - q[0] * p[1];
                        a += k;
                        cx += (p[0] + q[0]) * k;
                        cy += (p[1] + q[1]) * k;
                    }
                    let c = if a.abs() < 1e-9 { r[0] } else { [cx / (3.0 * a), cy / (3.0 * a)] };
                    let i = per.entry(sheet.clone()).or_insert(0.0);
                    let at = [c[0] + 34.0 + *i * 30.0, c[1] - 34.0 - *i * 30.0];
                    *i += 1.0;
                    out.extend(RefF::new(Kind::Point, 2, format!("6 in call-out — sheet {sheet}"), vec![(vec![at], false)]));
                }
            }
            m.insert(decl.id.clone(), out);
        }
    }
    if let Some(d) = vread(repo, "data/storm_network.json") {
        let nodes = arr(&d["nodes"]);
        let name_of = |id: &V| nodes.iter().find(|n| n["id"] == *id && vtruthy(&n["name"])).map(|n| vs(&n["name"])).unwrap_or_else(|| vs(id));
        if let Some(decl) = cat.layers.iter().find(|l| l.id == "framework/storm_nodes") {
            let known = ["grate", "round_inlet", "fes", "pipe_end", "bend", "junction", "outfall", "inferred"];
            m.insert(
                decl.id.clone(),
                nodes
                    .iter()
                    .filter_map(|n| {
                        let k = n["kind"].as_str().filter(|k| known.contains(k)).unwrap_or("inferred").replace('_', " ");
                        let class = decl.classes.iter().position(|c| c.name == k).unwrap_or(usize::MAX) as u16;
                        let label = if vtruthy(&n["name"]) { vs(&n["name"]) } else { vs(&n["id"]) };
                        RefF::new(Kind::Point, class, label, vec![(vec![[n["x"].as_f64()?, n["y"].as_f64()?]], false)])
                    })
                    .collect(),
            );
        }
        for key in ["storm_cad", "storm_inferred"] {
            let inferred = key == "storm_inferred";
            let v: Vec<RefF> = arr(&d["conduits"])
                .iter()
                .filter(|c| matches!(c["source"].as_str(), Some("inferred") | Some("structures_chain")) == inferred)
                .filter_map(|c| RefF::new(Kind::Line, (c["status"] == "broken") as u16, format!("{} → {}", name_of(&c["from"]), name_of(&c["to"])), vec![(vpath(&c["pts"]), false)]))
                .collect();
            m.insert(format!("framework/{key}"), v);
        }
    }
    if let Some(d) = vread(repo, "data/survey_2026.json") {
        for f in arr(&d["features"]) {
            let p = &f["properties"];
            if f["geometry"]["type"] != "LineString" {
                continue;
            }
            let label = if vtruthy(&p["name"]) { vs(&p["name"]) } else { "Survey linework".into() };
            let id = format!("invest/survey_{}", vs(&p["layer"]));
            m.entry(id).or_default().extend(RefF::new(Kind::Line, 0, label, vec![(vpath(&f["geometry"]["coordinates"]), false)]));
        }
    }
    if let Some(d) = vread(repo, "data/site_areas.json") {
        m.insert(
            "invest/site_areas".into(),
            arr(&d["features"]).iter().filter_map(|f| RefF::new(Kind::Polygon, 0, vs(&f["name"]), arr(&f["rings"]).iter().enumerate().map(|(i, r)| (vpath(r), i > 0)).collect())).collect(),
        );
    }
    if let Some(d) = vread(repo, "data/points.json") {
        m.insert(
            "invest/samples".into(),
            arr(&d).iter().filter(|p| vtruthy(&p["sampled"])).filter_map(|p| RefF::new(Kind::Point, if vtruthy(&p["exc"]) { 0 } else { 1 }, vs(&p["id"]), vec![(vec![[p["x"].as_f64()?, p["y"].as_f64()?]], false)])).collect(),
        );
    }
    // a dataset is found by its row label in the catalog, so the slug rule is
    // not restated here: the row label is "<name> (<count>)". (The investigation's own
    // are read last, and take the place of those of the same label.)
    for dir in ["data/datasets", "data/v2", "data/pdi"] {
        for e in fs::read_dir(repo.join(dir)).into_iter().flatten().flatten() {
            let f = e.file_name().into_string().unwrap_or_default();
            if !(f.starts_with("ds_") && f.ends_with(".json")) {
                continue;
            }
            let Some(d) = vread(repo, &format!("{dir}/{f}")) else { continue };
            let pts = arr(&d["points"]);
            let label = format!("{} ({})", vs(&d["name"]), pts.len());
            let Some(decl) = cat.layers.iter().find(|l| l.group == "invest" && l.sub.as_deref() == Some("Datasets") && l.label == label) else { continue };
            m.insert(decl.id.clone(), pts.iter().filter_map(|p| RefF::new(Kind::Point, 0, vs(&p["id"]), vec![(vec![[p["x"].as_f64()?, p["y"].as_f64()?]], false)])).collect());
        }
    }
    if let Some(feats) = cad {
        for decl in cat.layers.iter().filter(|l| l.id.starts_with("design/cad_")) {
            let key = &decl.id["design/cad_".len()..];
            let mine: Vec<&V> = feats.iter().filter(|f| f["group"] == key && cad_drawn(f)).collect();
            // the class, restated from the class names the catalog gave this layer: its
            // own name; failing that (merged) the class stroked in the layer's commonest
            // colour; failing that "other"
            let mut colour_of: HashMap<String, Vec<(String, usize)>> = HashMap::new();
            for f in &mine {
                let e = colour_of.entry(vs(&f["layer"])).or_default();
                let c = f["color"].as_str().unwrap_or("#cccccc").to_uppercase();
                match e.iter_mut().find(|x| x.0 == c) {
                    Some(x) => x.1 += 1,
                    None => e.push((c, 1)),
                }
            }
            let class_of = |layer: &str| -> u16 {
                if let Some(i) = decl.classes.iter().position(|c| c.name == layer) {
                    return i as u16;
                }
                let cs = &colour_of[layer];
                let top = cs.iter().fold(&cs[0], |a, b| if b.1 > a.1 { b } else { a });
                let by_colour = decl.classes.iter().position(|c| c.name != "other" && c.stroke.as_ref().is_some_and(|s| s.color == top.0));
                by_colour.or_else(|| decl.classes.iter().position(|c| c.name == "other")).unwrap_or(usize::MAX) as u16
            };
            let text_class = decl.classes.iter().position(|c| c.name == CAD_TEXT && c.stroke.is_none()).unwrap_or(usize::MAX) as u16;
            let said = feats.iter().filter(|f| f["group"] == key).filter_map(cad_named).filter_map(|(t, at)| RefF::new(Kind::Point, text_class, t, vec![(vec![at], false)]));
            let out = mine
                .iter()
                .filter_map(|f| {
                    let layer = vs(&f["layer"]);
                    let class = class_of(&layer);
                    match f["kind"].as_str() {
                        Some("point") | Some("block") => RefF::new(Kind::Point, class, layer, vec![(vec![vpt(&f["coords"])?], false)]),
                        _ => {
                            let mut run = vpath(&f["coords"]);
                            if f["closed"] == true && run.len() > 1 && run[0] != run[run.len() - 1] {
                                run.push(run[0]);
                            }
                            RefF::new(Kind::Line, class, layer, vec![(run, false)])
                        }
                    }
                })
                .chain(said)
                .collect();
            m.insert(decl.id.clone(), out);
        }
    }
    // the names of the places: the biggest outline of each name in EA's water, operable-unit
    // and repository layers, then the lots as one name. Where a name stands is checked apart
    // from this (it is inside the outline it names), so the point is `name_point`'s here too.
    if let Some(d) = vread(repo, "data/design_gis.json") {
        let feats = arr(&d["features"]);
        let outer = |g: &V| -> Vec<Vec<[f64; 2]>> {
            match g["type"].as_str() {
                Some("Polygon") => vec![vpath(&g["coordinates"][0])],
                Some("MultiPolygon") => arr(&g["coordinates"]).iter().map(|q| vpath(&q[0])).collect(),
                _ => Vec::new(),
            }
        };
        let mut seen: Vec<(String, String, Vec<[f64; 2]>)> = Vec::new();
        for f in &feats {
            let (layer, name) = (vs(&f["properties"]["layer"]), vs(&f["properties"]["name"]));
            if !["water", "ou", "repo"].contains(&layer.as_str()) || name.is_empty() || name.starts_with("Unnamed") {
                continue;
            }
            for r in outer(&f["geometry"]).into_iter().filter(|r| r.len() >= 3) {
                match seen.iter_mut().find(|e| e.0 == layer && e.1 == name) {
                    Some(e) => {
                        if shoelace(&r).abs() > shoelace(&e.2).abs() {
                            e.2 = r;
                        }
                    }
                    None => seen.push((layer.clone(), name.clone(), r)),
                }
            }
        }
        let mut out: Vec<RefF> = Vec::new();
        for (layer, name, ring) in &seen {
            let (class, label) = match (layer.as_str(), name.as_str()) {
                (_, "Clear Lake") => (0, name.clone()),
                ("water", _) => (1, name.clone()),
                ("ou", "OU-1") => (4, "Mine area · OU-1".to_string()),
                _ => (2, name.clone()),
            };
            // the lake's name is not at `name_point`: any point of the layer's is taken for it below
            let at = if class == 0 { PLACE_LAKE } else { name_point(ring).unwrap_or(ring[0]) };
            out.extend(RefF::new(Kind::Point, class, label, vec![(vec![at], false)]));
        }
        if feats.iter().any(|f| f["properties"]["layer"] == "lots" && f["geometry"]["type"] == "Polygon") {
            out.extend(RefF::new(Kind::Point, 3, "Residential lots".into(), vec![(vec![PLACE_LAKE], false)]));
        }
        for f in vread(repo, "data/site_areas.json").iter().flat_map(|d| arr(&d["features"])) {
            let (name, ring) = (vs(&f["name"]), vpath(&f["rings"][0]));
            if !seen.iter().any(|e| e.1 == name) {
                out.extend(RefF::new(Kind::Point, 2, area_called(&name).to_string(), vec![(vec![name_point(&ring).unwrap_or(ring[0])], false)]));
            }
        }
        let units: Vec<Vec<[f64; 2]>> = vread(repo, "data/dus.json").iter().flat_map(|d| arr(d)).map(|u| vpath(&u["ring"])).collect();
        if let Some(ring) = units.iter().max_by(|a, b| shoelace(a).abs().total_cmp(&shoelace(b).abs())) {
            out.extend(RefF::new(Kind::Point, 2, "Area between piles".into(), vec![(vec![name_point(ring).unwrap_or(ring[0])], false)]));
        }
        m.insert("base/place_names".into(), out);
    }
    // the drawing sheets: each one's rectangle, straight from its registration
    if let Some(d) = vread(repo, "data/design_ea.json") {
        for (name, s) in d["sheets"].as_object().into_iter().flatten() {
            let r = &s["raster"];
            let (Some(x0), Some(y0), Some(x1), Some(y1)) = (r["x0"].as_f64(), r["y0"].as_f64(), r["x1"].as_f64(), r["y1"].as_f64()) else { continue };
            m.insert(format!("design/sheet_{}", slug(name)), RefF::new(Kind::Polygon, 0, name.clone(), vec![(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], false)]).into_iter().collect());
        }
    }
    m
}

/// Where the names of the places stand, against EA's outlines read again: each
/// inside an outline of its own name and carrying that outline's size (the
/// square root of the biggest one's area); the lake's inside the lake and
/// sizeless; the lots' on a lot.
fn places_stand(repo: &Path, v: &VectorLayer) -> Vec<String> {
    let mut bad = Vec::new();
    let Some(d) = vread(repo, "data/design_gis.json") else { return vec!["data/design_gis.json not read".into()] };
    let empty = Vec::new();
    let feats = d["features"].as_array().unwrap_or(&empty);
    let (areas, dus) = (vread(repo, "data/site_areas.json").unwrap_or_default(), vread(repo, "data/dus.json").unwrap_or_default());
    let rings = |f: &serde_json::Value| -> Vec<Vec<[f64; 2]>> {
        let g = &f["geometry"];
        match g["type"].as_str() {
            Some("Polygon") => vec![vpath(&g["coordinates"][0])],
            Some("MultiPolygon") => g["coordinates"].as_array().map(|a| a.iter().map(|q| vpath(&q[0])).collect()).unwrap_or_default(),
            _ => Vec::new(),
        }
    };
    // winding number, not the crossing rule the builder uses
    let inside = |r: &[[f64; 2]], p: [f64; 2]| -> bool {
        let mut w = 0i32;
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            let left = (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]);
            if a[1] <= p[1] && b[1] > p[1] && left > 0.0 {
                w += 1;
            } else if a[1] > p[1] && b[1] <= p[1] && left < 0.0 {
                w -= 1;
            }
        }
        w != 0
    };
    for f in &v.features {
        let at = v.part(&v.parts_of(f)[0])[0];
        let (layer, name): (&[&str], &str) = match f.class {
            3 => (&["lots"], ""),
            _ if f.label == "Mine area · OU-1" => (&["ou"], "OU-1"),
            _ => (&["water", "ou", "repo"], f.label.as_str()),
        };
        // the ones the geodatabase has not: the site plan's, and the ground the decision units divide
        let mut own: Vec<Vec<[f64; 2]>> = feats.iter().filter(|g| layer.contains(&g["properties"]["layer"].as_str().unwrap_or("")) && (name.is_empty() || g["properties"]["name"] == name)).flat_map(rings).filter(|r| r.len() >= 3).collect();
        let between = name == "Area between piles";
        if between {
            own = dus.as_array().unwrap_or(&empty).iter().map(|u| vpath(&u["ring"])).collect();
        } else if own.is_empty() {
            own = areas["features"].as_array().unwrap_or(&empty).iter().filter(|g| area_called(g["name"].as_str().unwrap_or("")) == name).map(|g| vpath(&g["rings"][0])).collect();
        }
        if !own.iter().any(|r| inside(r, at)) {
            bad.push(format!("{:?} does not stand inside an outline of that name", f.label));
        }
        let across = if f.class == 0 || f.class == 3 { 0.0 } else if between { own.iter().map(|r| shoelace(r).abs()).sum::<f64>().sqrt().round() } else { own.iter().map(|r| shoelace(r).abs()).fold(0.0, f64::max).sqrt().round() };
        if f.extent as f64 != across {
            bad.push(format!("{:?} is {} ft across, its outline {across}", f.label, f.extent));
        }
    }
    bad
}

/// In the reference, a place whose point is not restated (the lake's name, the
/// lots' one name): `verify` checks those where they stand instead.
const PLACE_LAKE: [f64; 2] = [f64::NAN, f64::NAN];

/// Both halves of EA's CAD payload read again as serde_json values: the UI
/// groups the core declares, and the features — the core's, then the deferred
/// half's (a JSON string holding the list). The payload files 52 features
/// under a group "survey" that it declares no row for; the app never draws
/// them, and neither does the pack.
fn cad_values(repo: &Path) -> Option<(Vec<String>, Vec<serde_json::Value>)> {
    let after = |s: &str, key: &str| -> Option<serde_json::Value> {
        let tag = format!("SBMM_DATA[\"{key}\"]=");
        let rest = s[s.find(&tag)? + tag.len()..].trim_end();
        serde_json::from_str(rest.strip_suffix(';').unwrap_or(rest)).ok()
    };
    let core = after(&fs::read_to_string(repo.join("datajs/d_cad_native.js")).ok()?, "cad_native")?;
    let mut feats = core["features"].as_array().cloned().unwrap_or_default();
    let lazy = match (&core["lazy"], core["lazy_payload"].as_str()) {
        (serde_json::Value::String(t), _) => Some(t.clone()),
        (_, Some(k)) => after(&fs::read_to_string(repo.join(format!("datajs/d_{k}.js"))).ok()?, k)?.as_str().map(|t| t.to_string()),
        _ => None,
    };
    if let Some(t) = lazy {
        let v: serde_json::Value = serde_json::from_str(&t).ok()?;
        feats.extend(v.as_array().cloned().unwrap_or_default());
    }
    let groups = core["meta"]["groups"].as_array().map(|a| a.iter().map(|g| vs(&g["key"])).collect()).unwrap_or_default();
    Some((groups, feats))
}

/// Is a CAD feature one the pack carries: not on a suppressed layer, and a kind
/// the current app draws other than text.
fn cad_drawn(f: &serde_json::Value) -> bool {
    !CAD_SUPPRESSED.contains(&f["layer"].as_str().unwrap_or("")) && matches!(f["kind"].as_str(), Some("line" | "leader" | "hatch" | "point" | "block"))
}

/// A text entity the pack writes on the view: not suppressed, saying something, at a place.
fn cad_named(f: &serde_json::Value) -> Option<(String, [f64; 2])> {
    if CAD_SUPPRESSED.contains(&f["layer"].as_str().unwrap_or("")) || f["kind"] != "text" {
        return None;
    }
    let said: Vec<&str> = f["text"].as_str()?.split('\n').map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    (!said.is_empty()).then_some(())?;
    Some((said.join(" · "), vpt(&f["coords"])?))
}
/// Per CAD group: `[features, on a suppressed layer, text, drawn, text written as names]`.
fn cad_tally<'a>(feats: impl Iterator<Item = &'a serde_json::Value>) -> HashMap<String, [usize; 5]> {
    let mut m: HashMap<String, [usize; 5]> = HashMap::new();
    for f in feats {
        let t = m.entry(vs(&f["group"])).or_default();
        t[0] += 1;
        if CAD_SUPPRESSED.contains(&f["layer"].as_str().unwrap_or("")) {
            t[1] += 1;
        } else if f["kind"] == "text" {
            t[2] += 1;
        }
        if cad_drawn(f) {
            t[3] += 1;
        }
        if cad_named(f).is_some() {
            t[4] += 1;
        }
    }
    m
}

/// The bytes of a `file/<name>.js` chunk: `__sbpk("<name>","<base64>");`.
fn parse_file_chunk(js: &str) -> R<Vec<u8>> {
    use base64::Engine;
    let b = js.rsplit_once(",\"").and_then(|(_, b)| b.strip_suffix("\");")).ok_or("not a file chunk")?;
    base64::engine::general_purpose::STANDARD.decode(b).map_err(|e| format!("base64: {e}"))
}

fn shoelace(r: &[[f64; 2]]) -> f64 {
    let mut a = 0.0;
    for i in 0..r.len() {
        let (p, q) = (r[i], r[(i + 1) % r.len()]);
        a += (p[0] - r[0][0]) * (q[1] - r[0][1]) - (q[0] - r[0][0]) * (p[1] - r[0][1]);
    }
    0.5 * a
}

/// Re-read every vector chunk and attribute chunk from disk and hold them up
/// against the sources read again by separate code; print the table and the
/// area check. Returns false on any disagreement.
pub fn verify(repo: &Path, out: &Path, stack: &[Grid], origin: [f64; 2], man: &sbmm_core::pack::Manifest) -> R<bool> {
    let mut ok = true;
    println!("\n== verify: vector layers");
    let file = |key: &str| -> R<Vec<u8>> {
        let (n, name) = man.chunks.get(key).ok_or_else(|| format!("manifest has no chunk {key}"))?;
        let b = fs::read(out.join(format!("http/{name}.bin"))).map_err(|e| format!("{key}: {e}"))?;
        if b.len() != *n as usize || crate::chunk_name(&b) != *name {
            return Err(format!("{key}: http/{name}.bin does not match the manifest"));
        }
        let js = fs::read_to_string(out.join(format!("file/{name}.js"))).map_err(|e| format!("{key}: file/{name}.js: {e}"))?;
        if parse_file_chunk(&js)? != b {
            return Err(format!("{key}: file/{name}.js differs from http/{name}.bin"));
        }
        Ok(b)
    };
    let cat = Catalog::from_json(std::str::from_utf8(&file("catalog")?).map_err(|e| e.to_string())?)?;
    let cad = cad_values(repo);
    let mut refs = reference(repo, stack, origin, &cat, cad.as_ref().map(|c| &c.1[..]));
    // the drainage map is computed, not read: its reference is the job run again
    let drain = crate::drainage::Check::new(repo, stack, origin, &file, &cat)?;
    if let Some(d) = &drain {
        refs.extend(d.refs());
    }
    refs.extend(crate::tem::refs(repo));
    let iso = crate::isopach::Check::new(repo, stack, origin, &cat)?;
    if iso.is_some() {
        refs.extend(crate::isopach::refs(repo));
    }
    // so is the bottom of the waste
    let body = crate::wastebody::Check::new(repo, stack, origin)?;
    if body.is_some() {
        refs.extend(crate::wastebody::refs(repo));
    }
    let mut cad_rows: Vec<(String, usize, usize, usize, usize)> = Vec::new();
    let tol = 1.0 / UNITS_PER_FT;
    println!("{:<44} {:>6} {:>8} {:>9} {:>4}  {}", "layer", "feats", "vertices", "bytes", "on", "check");
    let (mut tot_b, mut tot_f) = (0u64, 0usize);
    let (mut pictures, mut grids) = (0usize, 0usize);
    let mut areas = Vec::new();
    let mut metal_names: HashMap<String, Vec<String>> = HashMap::new();
    for d in &cat.layers {
        // a table of trees, or a mesh, has no geometry to read back: it is itself, against its source
        if let Some(key) = d.trees.as_ref().or(d.solids.as_ref()) {
            let read = if d.trees.is_some() { crate::trees::verify(repo, stack, origin, &file(key)?) } else {
                match key.as_str() {
                    crate::standing::FENCES => crate::standing::verify_fences(repo, stack, origin, &file(key)?),
                    crate::standing::POLES => crate::standing::verify_poles(repo, stack, origin, &file(key)?),
                    _ => crate::trees::verify_buildings(repo, stack, origin, &file(key)?),
                }
            };
            match read {
                Ok(said) => println!("{:<44} {said}", d.id),
                Err(why) => {
                    ok = false;
                    println!("{:<44} FAIL {why}", d.id);
                }
            }
            continue;
        }
        // a layer that is worked out has nothing in the pack: its analysis is checked where it is run
        if let Some(by) = &d.worked {
            println!("{:<44} worked out when it is switched on ({by})", d.id);
            continue;
        }
        let vb = file(&d.chunk)?;
        let v = VectorLayer::from_bytes(&vb, origin).map_err(|e| format!("{}: {e}", d.chunk))?;
        let pb = file(d.props.as_deref().unwrap_or(""))?;
        let props: Vec<serde_json::Value> = serde_json::from_slice(&pb).map_err(|e| format!("{}: {e}", d.id))?;
        let mut bad: Vec<String> = Vec::new();
        if d.metals.is_some() {
            metal_names.insert(d.id.clone(), v.features.iter().map(|f| f.label.clone()).collect());
        }
        if d.logs.is_some() {
            match verify_logs(repo, d, &v, &file, man) {
                Ok(said) => println!("{:<44} {said}", d.id),
                Err(why) => bad.push(format!("logs: {why}")),
            }
        }
        // a picture: the file the registration names, byte for byte, over the rectangle it gives
        if let Some(g) = &d.values {
            // (computed or cut down from a source here, not read: each grid's own check reads it back cell by cell)
            let bytes = file(&g.chunk).unwrap_or_default();
            let again = match d.id.as_str() {
                crate::accum::RASTER => drain.as_ref().and_then(|c| c.flow.as_ref()).is_some_and(|c| c.valued(g, &bytes)),
                crate::rain::COVER => drain.as_ref().and_then(|c| c.rain.as_ref()).is_some_and(|c| c.valued(g, &bytes)),
                id => iso.as_ref().and_then(|c| c.valued(id, g, &bytes)).or(body.as_ref().and_then(|c| c.valued(id, g, &bytes))).unwrap_or(false),
            };
            if !again {
                bad.push("its values are not the grid made again".into());
            }
            grids += 1;
        }
        if let Some(p) = &d.picture {
            let pb = file(&p.chunk)?;
            let ea: serde_json::Value = serde_json::from_str(&fs::read_to_string(repo.join("data/design_ea.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let sheet = ea["sheets"].as_object().and_then(|m| m.iter().find(|(k, _)| format!("i/sheet_{}", slug(k)) == p.chunk)).map(|(_, s)| &s["raster"]);
            match sheet {
                Some(r) => {
                    let src = fs::read(repo.join("data/design").join(r["file"].as_str().unwrap_or(""))).unwrap_or_default();
                    let rect = [r["x0"].as_f64(), r["y0"].as_f64(), r["x1"].as_f64(), r["y1"].as_f64()].map(|v| v.unwrap_or(f64::NAN));
                    if src != pb || png_size(&pb) != Some(p.size) || rect != p.rect {
                        bad.push("its picture is not the registered sheet's".into());
                    }
                    // and the layer's own geometry is that rectangle
                    let e = v.coords.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |e, c| [e[0].min(c[0]), e[1].min(c[1]), e[2].max(c[0]), e[3].max(c[1])]);
                    if !(0..4).all(|k| (e[k] - p.rect[k]).abs() <= tol) {
                        bad.push("its footprint is not its picture's rectangle".into());
                    }
                    pictures += 1;
                }
                None => bad.push(format!("no sheet is registered for {}", p.chunk)),
            }
        }
        if props.len() != v.features.len() {
            bad.push(format!("{} attribute rows for {} features", props.len(), v.features.len()));
        }
        match refs.get(&d.id) {
            None => bad.push("no reference read".into()),
            Some(r) => {
                if r.len() != v.features.len() {
                    bad.push(format!("{} features, source has {}", v.features.len(), r.len()));
                }
                for (fi, (f, rf)) in v.features.iter().zip(r).enumerate() {
                    if bad.len() > 4 {
                        break;
                    }
                    if f.kind != rf.kind || f.class != rf.class || f.label != rf.label {
                        bad.push(format!("feature {fi}: {:?}/{}/{:?} against {:?}/{}/{:?}", f.kind, f.class, f.label, rf.kind, rf.class, rf.label));
                        continue;
                    }
                    if (f.class as usize) >= d.classes.len() {
                        bad.push(format!("feature {fi}: class {} not declared", f.class));
                    }
                    let parts = v.parts_of(f);
                    if parts.len() != rf.parts.len() {
                        bad.push(format!("feature {fi}: {} parts, source {}", parts.len(), rf.parts.len()));
                        continue;
                    }
                    for (p, (rp, hole)) in parts.iter().zip(&rf.parts) {
                        // (a reference point that is not a number is one this table does not restate)
                        let c = v.part(p);
                        if p.hole != *hole || c.len() != rp.len() || c.iter().zip(rp).any(|(a, b)| (a[0] - b[0]).abs() > tol || (a[1] - b[1]).abs() > tol) {
                            bad.push(format!("feature {fi}: a part's vertices differ"));
                            break;
                        }
                    }
                }
                if d.classes.iter().any(|c| c.stroke.is_none() && c.fill.is_none() && c.point.is_none() && !c.labelled) {
                    bad.push("a class draws nothing".into());
                }
                if d.id == "base/place_names" {
                    bad.extend(places_stand(repo, &v));
                }
                // the area check: triangles from the chunk against the shoelace of the source rings
                if v.features.iter().any(|f| f.kind == Kind::Polygon) {
                    let tri: f64 = v.triangles().iter().map(|(_, t)| 0.5 * ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs()).sum();
                    let (mut raw, mut lat) = (0.0, 0.0);
                    let snap = |r: &[[f64; 2]]| -> Vec<[f64; 2]> { r.iter().map(|p| [((p[0] - origin[0]) * UNITS_PER_FT).round() / UNITS_PER_FT, ((p[1] - origin[1]) * UNITS_PER_FT).round() / UNITS_PER_FT]).collect() };
                    for rf in r.iter().filter(|f| f.kind == Kind::Polygon) {
                        for (ring, hole) in &rf.parts {
                            let s = if *hole { -1.0 } else { 1.0 };
                            raw += s * shoelace(ring).abs();
                            lat += s * shoelace(&snap(ring)).abs();
                        }
                    }
                    let rel = (tri - lat).abs() / lat.abs().max(1e-12);
                    if rel > 1e-6 {
                        bad.push(format!("area: triangles {:.6} ac, rings {:.6} ac ({rel:.2e})", tri / 43560.0, lat / 43560.0));
                    }
                    areas.push((d.id.clone(), tri / 43560.0, lat / 43560.0, raw / 43560.0, rel));
                }
            }
        }
        let verts = v.coords.len();
        if d.id.starts_with("design/cad_") {
            cad_rows.push((d.id.clone(), v.features.len(), verts, vb.len(), pb.len()));
        }
        tot_b += (vb.len() + pb.len()) as u64;
        tot_f += v.features.len();
        println!("{:<44} {:>6} {:>8} {:>9} {:>4}  {}", d.id, v.features.len(), verts, vb.len(), if d.on { "on" } else { "off" }, if bad.is_empty() { "ok".into() } else { bad.join("; ") });
        ok &= bad.is_empty();
    }
    println!("{} layers, {} features, {} bytes of geometry and attributes; {} pictures, each the registered sheet byte for byte over its rectangle; {} grids of values, each made again", cat.layers.len(), tot_f, tot_b, pictures, grids);
    match verify_metals(repo, &cat, &file, &metal_names) {
        Ok(said) => said.iter().for_each(|l| println!("lab metals: {l}")),
        Err(why) => {
            ok = false;
            println!("lab metals: FAIL {why}");
        }
    }
    // the cap designs: each the file in data/ byte for byte, its layers declared as the file has them
    match crate::cap::verify(repo, stack, origin, &cat, &file, &man.boot) {
        Ok(said) => println!("cap designs: {said}"),
        Err(why) => {
            ok = false;
            println!("cap designs: FAIL {why}");
        }
    }
    if let Ok(bytes) = file(crate::roads::KEY) {
        match crate::roads::verify(repo, &bytes) {
            Ok(said) => println!("roads: {said}"),
            Err(why) => {
                ok = false;
                println!("roads: FAIL {why}");
            }
        }
    }
    if let Ok(bytes) = file(crate::pipes::KEY) {
        match crate::pipes::verify(repo, stack, origin, &bytes) {
            Ok(said) => println!("pipes: {said}"),
            Err(why) => {
                ok = false;
                println!("pipes: FAIL {why}");
            }
        }
    }
    // the holes as columns: each against the dataset, the log or the laboratory table it was read from
    if cat.layers.iter().any(|l| l.columns.is_some()) {
        match crate::columns::verify(repo, stack, origin, &cat, &file) {
            Ok(said) => println!("columns: {said}"),
            Err(why) => {
                ok = false;
                println!("columns: FAIL {why}");
            }
        }
    }
    // EA's CAD: the count each layer must carry, from the payload the app reads and
    // again from the plain JSON the builder writes beside it (data/design/cad_native.json)
    if !cad_rows.is_empty() || cad.is_some() {
        let pay = cad.as_ref().map(|c| cad_tally(c.1.iter())).unwrap_or_default();
        let json: HashMap<String, [usize; 5]> = vread(repo, "data/design/cad_native.json").and_then(|j| j["features"].as_array().map(|a| cad_tally(a.iter()))).unwrap_or_default();
        println!("\nEA native CAD: payload features, less the suppressed layers ({}) and the text that says nothing, against the chunk", CAD_SUPPRESSED.join(", "));
        println!("{:<22} {:>7} {:>6} {:>6} {:>6} {:>7} {:>7} {:>8} {:>9} {:>9}  check", "layer", "payload", "supp", "text", "names", "expect", "packed", "vertices", "geom B", "attr B");
        let (mut tf, mut tv, mut tb) = (0usize, 0usize, 0usize);
        for (id, nf, nv, gb, ab) in &cad_rows {
            let key = &id["design/cad_".len()..];
            let t = pay.get(key).copied().unwrap_or_default();
            let mut bad = Vec::new();
            if t[3] != t[0] - t[1] - t[2] {
                bad.push(format!("{} features of kinds the app does not draw", t[0] - t[1] - t[2] - t[3]));
            }
            if *nf != t[3] + t[4] {
                bad.push(format!("{nf} packed, payload says {}", t[3] + t[4]));
            }
            if !json.is_empty() && json.get(key).copied().unwrap_or_default() != t {
                bad.push(format!("data/design/cad_native.json says {:?}", json.get(key)));
            }
            println!("{:<22} {:>7} {:>6} {:>6} {:>6} {:>7} {:>7} {:>8} {:>9} {:>9}  {}", id, t[0], t[1], t[2], t[4], t[3] + t[4], nf, nv, gb, ab, if bad.is_empty() { "ok".into() } else { bad.join("; ") });
            ok &= bad.is_empty();
            (tf, tv, tb) = (tf + nf, tv + nv, tb + gb + ab);
        }
        // every declared group with anything to carry has its layer
        for key in cad.as_ref().map(|c| &c.0[..]).unwrap_or_default() {
            let t = pay.get(key).copied().unwrap_or_default();
            if t[3] + t[4] > 0 && !cad_rows.iter().any(|r| r.0 == format!("design/cad_{key}")) {
                println!("design/cad_{key}: {} features to carry and no layer", t[3] + t[4]);
                ok = false;
            }
        }
        println!("{} CAD layers, {tf} features, {tv} vertices, {tb} bytes of geometry and attributes", cad_rows.len());
    }
    println!("\npolygon areas (acres): triangles of the chunk against the source rings' shoelace, outer minus holes");
    println!("{:<44} {:>14} {:>14} {:>14} {:>9}", "layer", "triangles", "rings (1/128)", "rings (raw)", "rel");
    for (id, t, l, r, rel) in &areas {
        println!("{id:<44} {t:>14.6} {l:>14.6} {r:>14.6} {rel:>9.1e}");
    }
    match crate::gwater::check(repo, stack, origin, &file, &cat) {
        Ok(said) => said.iter().for_each(|s| println!("\n{s}")),
        Err(why) => {
            println!("\ngroundwater: FAIL: {why}");
            ok = false;
        }
    }
    match crate::tem::check(repo, &file, &cat) {
        Ok(Some(said)) => println!("\n{said}"),
        Ok(None) => {}
        Err(why) => {
            println!("\nTEM soundings: FAIL: {why}");
            ok = false;
        }
    }
    if let Some(c) = &iso {
        ok &= c.check(&file, &cat)?;
    }
    if let Some(c) = &body {
        ok &= c.check(stack, origin, &file, &cat)?;
    }
    if let Some(d) = &drain {
        ok &= d.check(&file, &cat, origin)?;
        if let Some(f) = &d.flow {
            ok &= f.check(&file, &cat, origin, d.merged())?;
        }
        if let Some(r) = &d.rain {
            ok &= r.check(&file, &cat)?;
        }
    }
    // the boot bundle carries the catalog and every on layer's geometry, and no attributes
    let bb = fs::read(out.join("http/boot.bin")).map_err(|e| e.to_string())?;
    let entries = sbmm_core::pack::read_bundle(&bb).map_err(|e| e.to_string())?;
    let keys: HashMap<&str, &[u8]> = entries.iter().cloned().collect();
    let mut want: Vec<String> = vec!["catalog".into()];
    // (a layer with no geometry of its own — the trees — has none to carry)
    want.extend(cat.layers.iter().filter(|l| l.on && !l.chunk.is_empty()).map(|l| l.chunk.clone()));
    let mut bad = Vec::new();
    for k in &want {
        match (keys.get(k.as_str()), man.chunks.get(k)) {
            (Some(b), Some((n, name))) if b.len() == *n as usize && crate::chunk_name(b) == *name => {}
            _ => bad.push(format!("{k} missing or different in the boot bundle")),
        }
        if !man.boot.contains(k) {
            bad.push(format!("{k} not in manifest.boot"));
        }
    }
    if keys.keys().any(|k| k.starts_with("p/")) {
        bad.push("attributes in the boot bundle".into());
    }
    if let Some(k) = keys.keys().find(|k| k.starts_with("v/") && !want.iter().any(|w| w == *k)) {
        bad.push(format!("{k} is off by default but in the boot bundle"));
    }
    println!("boot bundle: catalog + {} on-by-default geometries: {} problems", want.len() - 1, bad.len());
    for b in bad.iter().take(5) {
        println!("   {b}");
    }
    ok &= bad.is_empty();
    // and the guard once more, over what is on disk
    let mut chunks = Vec::new();
    for k in man.chunks.keys() {
        chunks.push((k.clone(), file(k)?));
    }
    match guard_cultural(repo, &chunks, origin) {
        Ok(()) => println!("cultural resources: none of data/cultural.json, nor the word, in {} chunks", chunks.len()),
        Err(e) => {
            println!("cultural resources: {e}");
            ok = false;
        }
    }
    Ok(ok)
}

// ------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dataset_row_id_is_the_slug_of_its_label() {
        assert_eq!(dataset_slug("Soil borings (2025 geotech)", 44), "soil_borings_2025_geotech_44");
        assert_eq!(dataset_slug("Borings — historical (1988–2024)", 13), "borings_historical_1988_2024_13");
        assert_eq!(dataset_slug("XRF — soil, native vs waste (2026)", 25), "xrf_soil_native_vs_waste_2026_25");
        // escaped before the slug, as the row's HTML label is
        assert_eq!(dataset_slug("Wells & piezometers", 3), "wells_amp_piezometers_3");
        assert_eq!(slug("<b>  Élan  </b>"), "lan");
        assert_eq!(slug("***"), "layer");
        assert_eq!(slug(&"a".repeat(60)).len(), 48);
        let mut taken: HashSet<String> = ["samples".to_string()].into();
        assert_eq!(unique_id(&mut taken, "samples".into()), "samples_2");
        assert_eq!(unique_id(&mut taken, "samples".into()), "samples_3");
    }

    #[test]
    fn styled_layers_put_each_feature_in_its_class() {
        // decision units by name; excavation limits by depth; utility points by kind
        assert_eq!((du_class("DU-1N"), du_class("DU-1S"), du_class("DU-2"), du_class("DU-3"), du_class("DU-9")), (0, 0, 1, 2, 3));
        assert_eq!((exc_class(1.0), exc_class(0.5), exc_class(0.75)), (0, 1, 1));
        let m: HashMap<String, f64> = [("Limit — Lot 7|4706".to_string(), 0.5)].into();
        let p = |n: &str, a: f64| obj(vec![("name", st(n)), ("area_sf", num(a))]);
        assert_eq!(exc_depth(&m, &p("Limit — Lot 7", 4706.0)), 0.5, "an integral area keys as JS writes it");
        assert_eq!(exc_depth(&m, &p("Limit — Lot 7", 4707.0)), 1.0, "the sheet-note default");
        let d: J = serde_json::from_str(r#"{"layers":[{"key":"util","kind":"point"}],"features":[
            {"properties":{"layer":"util","name":"Power pole"}},{"properties":{"layer":"util","name":"Sign"}},
            {"properties":{"layer":"util","name":"Power pole"}}]}"#).unwrap();
        let (classes, of) = gis_classes("util", "exist", "#D4B04A", &d);
        assert_eq!(classes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Power pole", "Sign"]);
        assert_eq!(of(&d.get("features").arr()[1].get("properties").clone(), "Point"), 1);
        let (classes, of) = gis_classes("bldg", "exist", "#C8A2C8", &d);
        assert_eq!((classes.len(), of(&J::Null, "Polygon"), of(&J::Null, "LineString")), (2, 0, 1));
        assert_eq!(classes[0].fill.as_deref(), Some("#EFE9DD42"), "fill opacity .26 folded into the alpha");
        let st = storm(&serde_json::from_str(r#"{"nodes":[{"id":"a","kind":"grate","x":1,"y":2,"name":"A"},{"id":"b","kind":"weird","x":3,"y":4}],
            "conduits":[{"id":"c","from":"a","to":"b","source":"inferred","status":"broken","pts":[[1,2],[3,4]]}],
            "layers":[{"key":"storm_nodes","name":"S","count":2},{"key":"storm_inferred","name":"I","count":1}]}"#).unwrap());
        assert_eq!(st[0].geom.features.iter().map(|f| f.class).collect::<Vec<_>>(), [0, 1], "an unknown kind is drawn as inferred");
        assert_eq!((st[0].decl.classes[1].name.as_str(), st[0].geom.features[1].label.as_str()), ("inferred", "b"));
        assert_eq!((st[1].geom.features[0].class, st[1].geom.features[0].label.as_str()), (1, "A → b"));
        assert_eq!(st[1].decl.classes[0].stroke.as_ref().unwrap().dash, Some([9.0, 6.0]));
    }

    #[test]
    fn a_closed_ring_with_a_hole_becomes_an_open_ring_and_a_hole_part() {
        let d: J = serde_json::from_str(r#"[{"name":"DU-3","ring":[[0,0],[100,0],[100,60],[0,60],[0,0]],
            "holes":[[[40,20],[60,20],[60,40],[40,40],[40,20]]]}]"#).unwrap();
        let l = dus(&d);
        assert_eq!(l.geom.features.len(), 1);
        assert_eq!(l.geom.parts.len(), 2);
        assert_eq!((l.geom.parts[0].len, l.geom.parts[0].hole), (4, false), "the closing vertex is dropped");
        assert_eq!((l.geom.parts[1].len, l.geom.parts[1].hole), (4, true));
        assert_eq!(l.props, vec![obj(vec![("name", st("DU-3"))])], "the geometry is not in the attributes");
        let area: f64 = l.geom.triangles().iter().map(|(_, t)| 0.5 * ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs()).sum();
        assert!((area - 5600.0).abs() < 1e-9);
    }

    #[test]
    fn contours_drop_vertices_off_the_ground_and_break_at_chords_over_nodata() {
        // a 2-ft grid of 20 x 20 nodes with a NoData block at columns 5..=8
        let (w, h) = (20i64, 20i64);
        let mut v = vec![0u16; (w * h) as usize];
        for row in 0..h {
            for i in 0..w {
                v[(row * w + i) as usize] = if (5..=8).contains(&i) { 0 } else { 500 };
            }
        }
        let g = Grid { name: "g".into(), ox: 0, oy: 0, cell: 2, w, h, zmin: 0.0, step: 1.0, v };
        let o = [1000.0, 2000.0];
        let s = [g];
        // ground while any of the four nodes round the point has data
        assert!(has_ground(&s, o, 1000.0 + 9.0, 2010.0)); // columns 4 and 5: node 4 has data
        assert!(!has_ground(&s, o, 1000.0 + 13.0, 2010.0)); // columns 6 and 7: neither
        assert!(!has_ground(&s, o, 1000.0 + 38.5, 2010.0), "the last column has no cell beyond it");
        assert!(!has_ground(&s, o, 999.0, 2010.0));
        let gr = |x: f64, y: f64| has_ground(&s, o, x, y);
        let p = |x: f64| [1000.0 + x, 2010.0];
        // a vertex in the hole: dropped, and the run breaks
        let runs = split_over_nodata(&[p(1.0), p(3.0), p(13.0), p(20.0), p(24.0)], gr);
        assert_eq!(runs, vec![vec![p(1.0), p(3.0)], vec![p(20.0), p(24.0)]]);
        // a short step over the hole is kept; the midpoint test needs over 60 ft
        assert_eq!(split_over_nodata(&[p(3.0), p(20.0)], gr), vec![vec![p(3.0), p(20.0)]]);
        // a long chord whose midpoint is over NoData breaks the run
        let wide: Vec<u16> = (0..200 * 4).map(|k| if (40..=80).contains(&(k % 200)) { 0 } else { 1 }).collect();
        let g2 = Grid { name: "g2".into(), ox: 0, oy: 0, cell: 1, w: 200, h: 4, zmin: 0.0, step: 1.0, v: wide };
        let s2 = [g2];
        let gr2 = |x: f64, y: f64| has_ground(&s2, o, x, y);
        let q = |x: f64| [1000.0 + x, 2001.5];
        assert_eq!(split_over_nodata(&[q(10.0), q(100.0), q(110.0)], gr2), vec![vec![q(10.0)], vec![q(100.0), q(110.0)]]);
        // the verifier's second statement agrees everywhere on both grids
        for k in 0..400 {
            let (x, y) = (995.0 + k as f64 * 0.11, 2000.0 + (k % 9) as f64 * 1.3);
            assert_eq!(has_ground(&s, o, x, y), ground_ref(&s, o, x, y), "{x},{y}");
            assert_eq!(has_ground(&s2, o, x, y), ground_ref(&s2, o, x, y), "{x},{y}");
        }
    }

    #[test]
    fn ordered_json_keeps_key_order_and_round_trips() {
        let s = r#"{"zeta":1,"alpha":[true,null,"x",2.5],"mid":{"b":1,"a":2}}"#;
        let j: J = serde_json::from_str(s).unwrap();
        assert_eq!(serde_json::to_string(&j).unwrap(), s);
        assert_eq!(serde_json::to_string(&j.without(&["alpha"])).unwrap(), r#"{"zeta":1,"mid":{"b":1,"a":2}}"#);
        assert_eq!((js_num(1330.0), js_num(1341.55), col("#ff4a2e", 0.11)), ("1330".to_string(), "1341.55".to_string(), "#FF4A2E1C".to_string()));
    }

    #[test]
    fn a_datajs_payload_reads_as_the_json_it_assigns() {
        let core = js_assigned("window.SBMM_DATA=window.SBMM_DATA||{};SBMM_DATA[\"cad_native\"]={\"a\":[1,2]};\n", "cad_native").unwrap();
        assert_eq!(core.get("a").arr().len(), 2);
        // the deferred half is a JSON string holding JSON
        let lz = js_assigned(r#"window.SBMM_DATA=window.SBMM_DATA||{};SBMM_DATA["cad_native_lazy"]="[{\"layer\":\"0\"}]";"#, "cad_native_lazy").unwrap();
        let inner: J = serde_json::from_str(lz.s().unwrap()).unwrap();
        assert_eq!(inner.at(0).get("layer").s(), Some("0"));
        assert!(js_assigned("SBMM_DATA[\"other\"]={};", "cad_native").is_err());
    }

    fn cad_f(layer: &str, kind: &str, color: &str, closed: bool) -> J {
        serde_json::from_str(&format!(r#"{{"layer":"{layer}","kind":"{kind}","color":"{color}","closed":{closed},"coords":[[0,0],[10,0],[10,10]]}}"#)).unwrap()
    }

    #[test]
    fn a_cad_layer_is_styled_as_the_app_draws_it() {
        let (a, b, c) = (cad_f("L", "line", "#0000ff", false), cad_f("L", "line", "#00FF00", true), cad_f("L", "line", "#0000FF", true));
        let s = cad_style("misc", &[&a, &b, &c]);
        assert_eq!((s.color.as_str(), s.width, s.dash, s.point), ("#0000FF", 1.1, None, false), "the commonest colour; closed outlines are the majority");
        assert_eq!(cad_style("exc", &[&a]).width, 1.9);
        assert_eq!(cad_style("exc", &[&b, &c]).width, 2.0);
        assert_eq!(cad_style("daylight", &[&a]).dash, Some([5.0, 3.0]));
        assert_eq!(cad_style("daylight", &[&b]).dash, None, "the app dashes only an open daylight line");
        let blk = cad_f("L", "block", "#7F1F00", false);
        let cl = cad_style("misc", &[&blk]).class("L");
        assert_eq!(cl.point.as_ref().map(|p| (p.size, p.color.as_str())), Some((4.4, "#7F1F00E6")));
        assert!(cl.fill.is_none(), "CAD is never filled");
    }

    #[test]
    fn cad_classes_merge_identical_styles_then_the_least_populated() {
        let st = |c: &str| CadStyle { color: c.into(), width: 1.0, dash: None, point: false };
        let few: Vec<(String, CadStyle, usize)> = (0..3).map(|i| (format!("L{i}"), st("#111111"), 1)).collect();
        assert_eq!(cad_merge(&few, 16).len(), 3, "under the table: one class per CAD layer even when they draw alike");
        // five layers, two of them drawn alike, into a table of four
        let five = vec![("A".to_string(), st("#111111"), 5), ("B".into(), st("#222222"), 9), ("C".into(), st("#111111"), 1), ("D".into(), st("#333333"), 2), ("E".into(), st("#444444"), 3)];
        let m = cad_merge(&five, 4);
        assert_eq!(m.iter().map(|c| (c.name.as_str(), c.members.clone())).collect::<Vec<_>>(), [("A", vec![0, 2]), ("B", vec![1]), ("D", vec![3]), ("E", vec![4])]);
        // and into a table of three: the least populated (D, 2) and the next (E, 3) go to "other", drawn as E
        let m = cad_merge(&five, 3);
        assert_eq!(m.iter().map(|c| (c.name.as_str(), c.members.clone())).collect::<Vec<_>>(), [("A", vec![0, 2]), ("B", vec![1]), ("other", vec![3, 4])]);
        assert_eq!(m[2].style.color, "#444444");
    }

    #[test]
    fn cad_layers_leave_out_paper_annotation_and_text_and_keep_the_payload_order() {
        let core: J = serde_json::from_str(r##"{"meta":{"source":"EA","groups":[
            {"key":"anno","label":"Annotation and labels","count":5,"layers":["D-NOTE","G-ANNO-SYMB"]},
            {"key":"exc","label":"Limits of excavation","count":1,"layers":["X"]},
            {"key":"topo","label":"Existing topography","count":1,"layers":["T"]}]}}"##).unwrap();
        let feats: Vec<J> = serde_json::from_str(r##"[
            {"group":"anno","layer":"D-NOTE","kind":"line","type":"LWPOLYLINE","color":"#A55200","closed":true,"coords":[[0,0],[10,0],[10,10]],"file":"C-BASE","handle":"1A","aci":31,"lineweight":35,"linetype":"Continuous"},
            {"group":"anno","layer":"G-ANNO-SYMB","kind":"line","type":"LWPOLYLINE","color":"#00FF00","closed":true,"coords":[[0,0],[5,0],[5,5],[0,0]]},
            {"group":"anno","layer":"D-NOTE","kind":"text","type":"MTEXT","color":"#A55200","text":"LOT 15\n29,361 SF\n ","coords":[1,1]},
            {"group":"anno","layer":"V-SITE-MISC","kind":"block","type":"INSERT","block":"SITE UNKNOWN","color":"#7F1F00","coords":[2,3],"z":1336.0},
            {"group":"anno","layer":"D-NOTE","kind":"leader","type":"MULTILEADER","color":"#A55200","closed":false,"coords":[[0,0,9],[3,4,9]]},
            {"group":"exc","layer":"X","kind":"hatch","type":"HATCH","color":"#0000FF","closed":true,"pattern":"ANSI31","coords":[[0,0],[4,0],[4,4],[0,0]]},
            {"group":"topo","layer":"T","kind":"text","type":"TEXT","color":"#FFFFFF","coords":[0,0]}]"##).unwrap();
        let (layers, reps) = cad_layers(&core, &feats);
        assert_eq!(layers.len(), 2, "a group left with nothing to draw has no layer");
        let a = &layers[0];
        assert_eq!((a.decl.id.as_str(), a.decl.label.as_str(), a.decl.sub.as_deref(), a.decl.on), ("design/cad_anno", "Annotation and labels (5)", Some(CAD_SUB), false));
        assert_eq!(a.decl.classes.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["D-NOTE", "V-SITE-MISC", CAD_TEXT]);
        assert_eq!(a.geom.features.iter().map(|f| (f.kind, f.class, f.label.as_str())).collect::<Vec<_>>(), [(Kind::Line, 0, "D-NOTE"), (Kind::Point, 1, "V-SITE-MISC"), (Kind::Line, 0, "D-NOTE"), (Kind::Point, 2, "LOT 15 · 29,361 SF")], "what is drawn in the payload's order, then what is written");
        let text = &a.decl.classes[2];
        assert!(text.labelled && text.stroke.is_none() && text.point.is_none() && text.naming.as_ref().unwrap().style == "note", "the text is a class that is only names");
        assert_eq!((a.decl.label_max_ft_per_px, a.props.len()), (Some(CAD_TEXT_FT_PER_PX), 4));
        assert_eq!(a.geom.parts[0].len, 4, "a closed outline is a closed line: its first vertex repeated");
        assert_eq!(serde_json::to_string(&a.props[0]).unwrap(), r#"{"layer":"D-NOTE","type":"LWPOLYLINE","linetype":"Continuous","lineweight":35,"file":"C-BASE","handle":"1A"}"#, "what the popup shows, in its order");
        assert_eq!(serde_json::to_string(&a.props[1]).unwrap(), r#"{"layer":"V-SITE-MISC","type":"INSERT","block":"SITE UNKNOWN","z":1336.0}"#);
        assert_eq!((reps[0].source, reps[0].suppressed, reps[0].text.clone(), reps[0].named, reps[0].block), (5, 1, vec![("D-NOTE".to_string(), 1)], 1, 1));
        let x = &layers[1];
        assert_eq!(x.decl.label, "Limits of excavation — CAD linework (1)");
        assert_eq!((x.geom.features[0].kind, x.geom.parts[0].len, reps[1].hatch), (Kind::Line, 4, 1), "a hatch is its boundary, unfilled");
        assert_eq!(x.decl.classes[0].stroke.as_ref().unwrap().width, 2.0);
        assert_eq!((reps[2].text.clone(), reps[2].named), (vec![("T".to_string(), 1)], 0), "text that says nothing is not packed, and makes no layer");
    }

    #[test]
    fn a_name_stands_inside_what_it_names() {
        // a square: its middle
        assert_eq!(name_point(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]), Some([5.0, 5.0]));
        // a C open to the east: its centroid is in the gap, so the name moves onto the spine
        let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 2.0], [2.0, 2.0], [2.0, 8.0], [10.0, 8.0], [10.0, 10.0], [0.0, 10.0]];
        let at = name_point(&c).unwrap();
        assert!(in_ring(&c, at[0], at[1]) && at[0] < 2.0, "{at:?}");
    }

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    #[test]
    fn the_guard_refuses_cultural_text_anywhere() {
        let o = [0.0, 0.0];
        let ok = vec![("catalog".to_string(), b"{\"groups\":[]}".to_vec())];
        assert!(guard_cultural(Path::new("/nonexistent"), &ok, o).is_ok());
        for bad in [("catalog", &b"{\"id\":\"Cultural\"}"[..]), ("p/x", &b"[{\"note\":\"cultural site\"}]"[..])] {
            assert!(guard_cultural(Path::new("/nonexistent"), &[(bad.0.to_string(), bad.1.to_vec())], o).is_err());
        }
        let mut v = VectorLayer::default();
        v.push_point(0, "a CULTURAL point", [1.0, 2.0]);
        assert!(guard_cultural(Path::new("/nonexistent"), &[("v/x".into(), v.to_bytes(o))], o).is_err());
        assert!(guard_cultural(Path::new("/nonexistent"), &[("v/cultural".into(), VectorLayer::default().to_bytes(o))], o).is_err());
    }

    /// The real pack: no cultural group, layer or chunk, and nothing from
    /// data/cultural.json in any chunk — a name, an attribute or a location.
    #[test]
    fn the_real_layers_carry_nothing_of_the_cultural_resources() {
        let r = repo();
        if !r.join("data/dus.json").exists() {
            eprintln!("no repo data beside the crate: skipped");
            return;
        }
        let (stack, origin) = crate::load_grids(&r).unwrap();
        let b = build(&r, &stack, origin).unwrap();
        assert!(!b.catalog.groups.iter().any(|g| g.id.contains("cultural")));
        assert!(!b.catalog.to_json().to_lowercase().contains("cultural"));
        let chunks = b.chunks(origin);
        guard_cultural(&r, &chunks, origin).unwrap();
        // and the guard does see the file: a chunk carrying one of its locations is refused
        if let Some(c) = read(&r, "data/cultural.json").unwrap() {
            let f = &c.get("features").arr()[0];
            let mut walk = vec![f.get("coords")];
            let mut at = None;
            while let Some(j) = walk.pop() {
                if let Some(p) = xy(j) {
                    at = Some(p);
                    break;
                }
                walk.extend(j.arr());
            }
            let mut v = VectorLayer::default();
            v.push_point(0, "x", at.unwrap());
            assert!(guard_cultural(&r, &[("v/x".into(), v.to_bytes(origin))], origin).is_err());
        }
    }
}
