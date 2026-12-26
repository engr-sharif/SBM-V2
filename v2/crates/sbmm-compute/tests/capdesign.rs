//! The reader of a cap design: both designs the pack carries, the first
//! export's schema, every refusal the current app's own test has, the surface
//! against its picture node for node, and the layers a design becomes; then
//! the fill between the cap and the ground, from the pack's own tiles.

#[path = "../../sbmm-kernels/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use sbmm_core::capdesign::{looks_like, read, Design, FileKind, DEPTH, SURFACE};
use sbmm_core::glam::DVec3;
use sbmm_core::layer::J;
use serde_json::{json, Value};
use std::path::PathBuf;

const SITE: [f64; 4] = [6_368_140.0, 2_122_900.0, 6_377_838.0, 2_131_798.0];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}
fn text(rel: &str) -> String {
    std::fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}
fn value(rel: &str) -> Value {
    serde_json::from_str(&text(rel)).unwrap()
}
fn why(v: &Value) -> String {
    read(&v.to_string(), Some(SITE)).expect_err("refused")
}

#[test]
fn both_designs_are_read_and_become_the_layers_their_files_name() {
    for (rel, rev, n) in [("data/cap_design.json", "r8", 16), ("data/cap_design_r7.json", "r7", 16)] {
        let (t, v) = (text(rel), value(rel));
        assert!(looks_like(&t));
        let d = read(&t, Some(SITE)).unwrap();
        assert_eq!((d.rev.as_str(), d.schema, d.layers.len()), (rev, 2, v["layers"].as_array().unwrap().len()));
        assert_eq!(d.layers.len(), n);
        assert_eq!(d.status, "DRAFT. Concept level, not a grading design.");
        // the numbers and the parameters are the file's, in its order, with its words
        for (mine, k) in [(&d.numbers, "numbers"), (&d.params, "params")] {
            let theirs = v[k].as_array().unwrap();
            assert_eq!(mine.len(), theirs.len());
            for (a, b) in mine.iter().zip(theirs) {
                assert_eq!((a.key.as_str(), a.label.as_str()), (b["key"].as_str().unwrap(), b["label"].as_str().unwrap()));
                assert_eq!(serde_json::to_value(&a.value).unwrap(), b["value"]);
            }
        }
        let key = format!("d/cap_{rev}");
        let built = d.build(&key);
        assert_eq!(built.len(), n + 2);
        for (b, l) in built.iter().zip(v["layers"].as_array().unwrap()) {
            let (decl, feats) = (b.decl(), l["features"].as_array().unwrap());
            assert_eq!(decl.id, format!("framework/cap_{}", l["key"].as_str().unwrap()));
            assert_eq!(decl.label, l["name"].as_str().unwrap());
            assert_eq!((decl.chunk.as_str(), decl.on), (key.as_str(), false), "every row is off to begin with");
            assert_eq!(b.layer.geom.features.len(), feats.len(), "{}", decl.id);
            assert_eq!((b.layer.props.len(), b.z.len()), (feats.len(), feats.len()));
            // its colour is the file's
            let c = &decl.classes[0];
            let drawn = c.stroke.as_ref().map(|s| s.color.clone()).or(c.point.as_ref().map(|p| p.color.clone())).unwrap();
            assert!(drawn == l["color"].as_str().unwrap() || l["kind"] == "note", "{}: {drawn}", decl.id);
            assert_eq!(decl.level.is_some(), l["three"] == "level");
            for (p, f) in b.layer.props.iter().zip(feats) {
                assert_eq!(p.get("name").s(), f["props"]["name"].as_str());
                assert_eq!(p.get("note").s(), f["props"]["note"].as_str());
                assert!(p.get("design").s().unwrap().contains("concept"), "a row that leaves as a file says it is a concept");
            }
            assert!(decl.provenance.as_ref().unwrap().contains("CONCEPT"));
        }
        let ids: Vec<&str> = built[n..].iter().map(|b| b.decl().id.as_str()).collect();
        assert_eq!(ids, [SURFACE, DEPTH]);
        assert_eq!(built[n].decl().sheet.as_deref(), Some(key.as_str()));
        assert_eq!(built[n].decl().opacity, Some(0.62));
        // a catalog takes them
        let mut cat = sbmm_core::catalog::Catalog { groups: vec![sbmm_core::catalog::Group { id: "framework".into(), label: "Site framework".into() }], ..Default::default() };
        cat.designs.push(sbmm_core::catalog::DesignDecl { chunk: key.clone(), rev: rev.into(), date: d.date.clone(), title: d.title.clone(), layers: built.iter().map(|b| b.decl().clone()).collect() });
        cat.check().unwrap();
        // the contours carry their level, and an index one is named by it
        let con = built.iter().find(|b| b.decl().id == "framework/cap_contours").unwrap();
        assert!(con.z.iter().all(|z| z.is_some_and(|z| (1380.0..1428.0).contains(&z))));
        assert_eq!(con.decl().level.as_deref(), Some("#0B3D91"));
        assert!(con.layer.geom.features.iter().any(|f| f.class == 1 && f.label == "1,400 ft"));
        // a note is numbered, a mark has the colour the file gives it
        let notes = built.iter().find(|b| b.decl().id == "framework/cap_segments").unwrap();
        assert_eq!(notes.layer.geom.features[0].label, "1. North notch");
        assert!(built.iter().find(|b| b.decl().id == "framework/cap_outlets").unwrap().layer.geom.features.iter().any(|f| f.tint == 0xFFFFFF));
    }
}

/// The picture's pixels, by the `png` crate: another reader than the one tested.
fn steps(rel: &str) -> (usize, usize, Vec<u16>) {
    let v = value(rel);
    let b64 = v["raster"]["png"].as_str().unwrap().split_once(',').unwrap().1.to_string();
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
    let mut r = png::Decoder::new(&bytes[..]).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let i = r.next_frame(&mut buf).unwrap();
    assert_eq!(i.color_type, png::ColorType::Rgb);
    (i.width as usize, i.height as usize, buf[..i.buffer_size()].chunks_exact(3).map(|p| p[0] as u16 * 256 + p[1] as u16).collect())
}

#[test]
fn the_surface_is_the_picture_node_for_node() {
    for (rel, w, h, nodes) in [("data/cap_design.json", 300, 339, 77306), ("data/cap_design_r7.json", 300, 355, 78136), ("test/fixtures/cap_design_r1.json", 182, 235, 0)] {
        let d = read(&text(rel), Some(SITE)).unwrap();
        let (pw, ph, v) = steps(rel);
        assert_eq!((pw, ph, d.top.w, d.top.h), (w, h, w, h));
        assert_eq!(d.top.v, v, "{rel}: every step is the picture's");
        assert!(nodes == 0 || d.nodes == nodes);
        let r = &value(rel)["raster"];
        let (zmin, step) = (r["zmin"].as_f64().unwrap(), r["step"].as_f64().unwrap());
        // and at every node the surface read as heights is the step's own
        for j in 0..h - 1 {
            for i in 0..w - 1 {
                let s = v[(h - 1 - j) * w + i];
                let z = d.at(d.top.x0 + i as f64 * d.top.cell, d.top.y0 + j as f64 * d.top.cell);
                match (s, z) {
                    (0, None) => {}
                    (s, Some(z)) if s != 0 => {
                        let want = zmin + (s as f64 - 1.0) * step;
                        assert!((z - want).abs() < 2e-4, "{rel} node {i},{j}: {z} for {want}");
                    }
                    other => panic!("{rel} node {i},{j}: {other:?}"),
                }
            }
        }
    }
}

#[test]
fn a_ray_meets_the_cap_from_above_where_the_cap_is() {
    let d = read(&text("data/cap_design.json"), Some(SITE)).unwrap();
    let (x, y) = (6_371_965.0, 2_128_930.0);
    let z = d.at(x, y).unwrap();
    assert!((z - 1420.0).abs() < 8.0, "{z}");
    for k in [1.0, 1.5] {
        // straight down, and slanting in from 4,000 ft off
        let down = d.raycast(DVec3::new(x, y, 9000.0), DVec3::new(0.0, 0.0, -1.0), k).unwrap();
        assert!((down.z - z * k).abs() < 0.05, "{down}");
        let o = DVec3::new(x - 4000.0, y - 2500.0, 3000.0 * k);
        let hit = d.raycast(o, (DVec3::new(x, y, z * k) - o).normalize(), k).unwrap();
        assert!((hit - DVec3::new(x, y, z * k)).length() < 0.5, "{hit}");
    }
    assert!(d.raycast(DVec3::new(x - 900.0, y, 9000.0), DVec3::new(0.0, 0.0, -1.0), 1.0).is_none());
    assert!(d.at(6_371_500.0, 2_128_500.0).is_none(), "off the cap there is no cap");
    assert!(d.limit().unwrap().len() > 200);
}

#[test]
fn the_first_export_is_read_too() {
    let f = value("test/fixtures/cap_design_r1.json");
    let layer = |k: &str| f["layers"].as_array().unwrap().iter().find(|l| l["key"] == k).unwrap().clone();
    let by = |k: &str| -> Value { f[k].as_array().unwrap().iter().map(|e| (e["key"].as_str().unwrap().to_string(), e["value"].clone())).collect::<serde_json::Map<_, _>>().into() };
    let feats = |k: &str| layer(k)["features"].as_array().unwrap().clone();
    // a schema 1 file as the first export wrote it: numbers by key, points and notes and sections beside the layers
    let old = json!({
        "schema": 1, "id": f["id"], "rev": "r0-schema1", "date": f["date"], "title": f["title"], "status": f["status"],
        "params": by("params"), "numbers": by("numbers"),
        "layers": f["layers"].as_array().unwrap().iter().filter(|l| l["kind"] == "poly" || (l["kind"] == "line" && l["key"] != "sections")).map(|l| { let mut l = l.clone(); l.as_object_mut().unwrap().remove("three"); l }).collect::<Vec<_>>(),
        "points": feats("points").iter().map(|p| json!({ "name": p["props"]["name"], "x": p["pt"][0], "y": p["pt"][1], "elev_ft": p["props"]["elev_ft"], "note": p["props"]["note"] })).collect::<Vec<_>>(),
        "segments": feats("segments").iter().map(|p| json!({ "n": p["props"]["id"], "x": p["pt"][0], "y": p["pt"][1], "name": p["props"]["name"], "edge_ft": p["props"]["edge_ft"], "text": p["props"]["note"] })).collect::<Vec<_>>(),
        "sections": feats("sections").iter().map(|p| json!({ "name": p["props"]["label"], "pts": p["pts"] })).collect::<Vec<_>>(),
        "raster": f["raster"],
    });
    let d = read(&old.to_string(), Some(SITE)).unwrap();
    let has = |k: &str| d.layers.iter().find(|l| l.key == k).unwrap();
    assert_eq!((has("points").kind, has("segments").kind, has("sections").kind), (FileKind::Point, FileKind::Note, FileKind::Line));
    assert_eq!(has("segments").features.len(), feats("segments").len());
    assert!(!has("sections").on && has("sections").features[0].props[0].1 == J::Str("Section A".into()));
    // its number keys are their own labels
    assert!(d.numbers.iter().any(|e| e.label == "fill limit ac" && e.value.f() == Some(5.14)));
    assert_eq!(d.number("airspace_cy"), Some(205_813.0));
    assert!(d.limit().is_some(), "the limit of the fill stands in for the cap's");
    assert_eq!(read(&text("test/fixtures/cap_design_r1.json"), Some(SITE)).unwrap().layers.len(), 10);
}

#[test]
fn what_is_wrong_with_a_file_is_said_in_words() {
    let good = value("test/fixtures/cap_design_r1.json");
    let with = |f: &dyn Fn(&mut Value)| { let mut v = good.clone(); f(&mut v); why(&v) };
    // the current app's own five
    assert_eq!(read("this is not json {", None).unwrap_err(), "it is not a JSON file");
    assert_eq!(why(&json!({ "schema": 2, "rev": "bad-empty", "numbers": [], "params": [] })), "the design has no layers");
    assert_eq!(with(&|v| v["raster"]["w"] = json!(183)), "the cap surface raster says 183 x 235 cells but its image is 182 x 235");
    let off = with(&|v| { let p = &mut v["layers"][0]["features"][0]["pts"][0][0]; *p = json!(p.as_f64().unwrap() + 2e6); });
    assert!(off.starts_with("a coordinate in layer \"fill\", feature 1 is off the site (E 8") && off.ends_with("State Plane feet expected"), "{off}");
    assert_eq!(with(&|v| v["schema"] = json!(9)), "the file is not a cap design (schema 1 or 2 expected)");
    // and the rest of what the reader looks at
    for (what, f) in [
        ("no revision id", &(|v: &mut Value| v["rev"] = json!("  ")) as &dyn Fn(&mut Value)),
        ("two layers share the key \"fill\"", &|v| v["layers"][1]["key"] = json!("fill")),
        ("no usable key", &|v| v["layers"][0]["key"] = json!("3d_surface")),
        ("has the kind \"blob\"", &|v| v["layers"][0]["kind"] = json!("blob")),
        ("has no features list", &|v| v["layers"][0]["features"] = json!(3)),
        ("has too few points", &|v| v["layers"][0]["features"][0]["pts"] = json!([[6371900.0, 2128900.0], [6371910.0, 2128900.0]])),
        ("is not a number", &|v| v["layers"][0]["features"][0]["pts"][3] = json!(["east", 2128900.0])),
        ("none of its features has an elev_ft", &|v| v["layers"][1]["three"] = json!("level")),
        ("cannot be drawn as \"level\"", &|v| v["layers"][7]["three"] = json!("level")),
        ("no cap surface raster", &|v| v["raster"] = Value::Null),
        ("not a PNG data URL", &|v| v["raster"]["png"] = json!("data:image/jpeg;base64,AAAA")),
        ("not valid base64", &|v| v["raster"]["png"] = json!("data:image/png;base64,**not**")),
        ("is not a PNG image", &|v| v["raster"]["png"] = json!("data:image/png;base64,AAAA")),
        ("could not be read", &|v| { let p = v["raster"]["png"].as_str().unwrap().to_string(); v["raster"]["png"] = json!(&p[..p.len() / 2 / 4 * 4 - 2]); }),
        ("no usable cell size", &|v| v["raster"]["cell"] = json!(0)),
        ("no usable zmin and step", &|v| v["raster"]["step"] = json!(-1)),
        ("elevations are out of range", &|v| v["raster"]["zmin"] = json!(90000)),
        ("has no key of its own", &|v| v["numbers"][1]["key"] = v["numbers"][0]["key"].clone()),
        ("\"numbers\" is not a list", &|v| v["numbers"] = json!("none")),
    ] {
        let said = with(f);
        assert!(said.contains(what), "{what}: {said}");
    }
    assert_eq!(why(&json!([1, 2])), "the file is not a cap design (no design object in it)");
    // what a session or a GeoJSON file is, it is not taken for
    assert!(!looks_like("{\"type\":\"FeatureCollection\",\"features\":[]}") && !looks_like("not json"));
    // and one that is wrong is still taken for a design, so it is refused as one
    let mut w = good.clone();
    w["raster"]["w"] = json!(183);
    assert!(looks_like(&w.to_string()));
}

#[test]
fn what_a_file_says_too_long_or_in_a_colour_that_is_none_is_cut_or_left_at_what_it_would_be() {
    let mut v = value("test/fixtures/cap_design_r1.json");
    v["layers"][0]["color"] = json!("red; background: url(x)");
    v["layers"][0]["dash"] = json!("5 5\" onload=\"");
    v["layers"][0]["name"] = json!("x".repeat(500));
    v["surface"] = json!({ "opacity": 9, "color": "blue" });
    let d: Design = read(&v.to_string(), Some(SITE)).unwrap();
    assert_eq!((d.layers[0].color.as_str(), d.layers[0].dash, d.layers[0].name.len()), ("#D40000", None, 80));
    assert_eq!((d.surface_opacity, d.surface_color.as_str(), d.surface_name.as_str()), (1.0, "#3B82F6", "Cap surface in 3D"));
}

/// The worker's job on a design, fed from the pack on disk; none where no pack is built.
fn fill_of(d: &Design) -> Option<Value> {
    use base64::Engine as _;
    use sbmm_compute::{Host, Step};
    let pack = repo().join("v2/pack/http");
    let Ok(boot) = std::fs::read(pack.join("boot.bin")) else {
        eprintln!("no pack built: the fill is not worked out here");
        return None;
    };
    let entries = sbmm_core::pack::read_bundle(&boot).unwrap();
    let mut h = Host::new(std::str::from_utf8(entries.iter().find(|e| e.0 == "manifest").unwrap().1).unwrap()).unwrap();
    let id = h.start(&json!({ "kind": "capfill", "top": base64::engine::general_purpose::STANDARD.encode(d.top.encode()), "ring": d.limit() }).to_string()).unwrap();
    loop {
        match h.step(id) {
            Step::Need(files) => files.iter().for_each(|n| h.put(n, &std::fs::read(pack.join(format!("{n}.bin"))).unwrap()).unwrap()),
            Step::More => {}
            Step::Done(v) => return Some(v),
            Step::Fail(why) => panic!("{why}"),
        }
    }
}

#[test]
fn the_fill_under_the_cap_is_the_file_s_own_figure_to_a_hundredth_of_a_percent() {
    // (what each comes to here: recorded, a guard against a change of ground or of kernel)
    for (rel, isopach, nodes) in [("data/cap_design.json", 314_871.2, 315_382.1), ("data/cap_design_r7.json", 316_287.9, 316_705.4)] {
        let d = read(&text(rel), Some(SITE)).unwrap();
        let Some(r) = fill_of(&d) else { return };
        let f = |k: &str| r[k].as_f64().unwrap();
        // the same sum straight off the repository's rasters, node by node inside the limit
        let (t, ring) = (&d.top, d.limit().unwrap());
        let (mut sum, mut n) = (0.0, 0);
        for j in 0..t.h {
            for i in 0..t.w {
                let (x, y) = (t.x0 + i as f64 * t.cell, t.y0 + j as f64 * t.cell);
                let z = t.z(i, j) as f64;
                if !z.is_nan() && sbmm_kernels::point_in_poly(x, y, ring) {
                    sum += (z - sbmm_kernels::job::elev(support::stack(), x, y)) * t.cell * t.cell / 27.0;
                    n += 1;
                }
            }
        }
        println!("{rel}: file {:?} cu yd; isopach {:.1}, {} edge cells left out; every node {:.1} (off the rasters {sum:.1}); deepest {:.2} ft, least {:.2}; {:.3} ac", d.number("airspace_cy"), f("fill_yd3"), r["edge_cells"], f("nodes_yd3"), f("deepest_ft"), f("least_ft"), f("area_ac"));
        assert!((f("nodes_yd3") - sum).abs() < 0.05, "the pack's tiles are the rasters: {} for {sum}", f("nodes_yd3"));
        assert_eq!(f("area_ac"), n as f64 * t.cell * t.cell / 43560.0);
        assert!((f("area_ac") - d.number("cap_limit_ac").unwrap()).abs() < 0.01);
        let file = d.number("airspace_cy").unwrap();
        assert!((f("nodes_yd3") - file).abs() / file < 1e-4, "{} against the file's {file}", f("nodes_yd3"));
        assert!((f("nodes_yd3") - nodes).abs() < 0.5 && (f("fill_yd3") - isopach).abs() < 1.0);
        assert!(f("fill_yd3") < f("nodes_yd3") && f("cut_yd3") == 0.0 && r["ground_above"] == 0 && r["no_ground"] == 0);
        // the depth layer's cells are the depths themselves, the north row first
        use base64::Engine as _;
        let b = base64::engine::general_purpose::STANDARD.decode(r["cells"].as_str().unwrap()).unwrap();
        let cells: Vec<f32> = b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(cells.len(), t.w * t.h);
        let v: sbmm_core::catalog::Values = serde_json::from_value(r["values"].clone()).unwrap();
        v.check().unwrap();
        // (at a node of the cap: between two, the ground has a node of its own)
        let (x, y) = (6_371_966.0, 2_128_930.0);
        let want = d.at(x, y).unwrap() - sbmm_kernels::job::elev(support::stack(), x, y);
        assert!((v.read(&cells, x, y).unwrap() - want).abs() < 0.01, "{:?} for {want}", v.read(&cells, x, y));
        assert!(v.hi >= f("deepest_ft") && v.lo == 0.0);
    }
}
