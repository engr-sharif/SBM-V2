//! Layers of one's own in the store: a table brought in as one layer, kept by
//! a session and opened again, an old session that has none, the current
//! app's datasets, undo, and the layer out as a file read back.

use sbmm_core::dxfin::{read, EntityKind};
use sbmm_core::layerout;
use sbmm_core::own::{from_contours, from_table, Ask, Body, Style};
use sbmm_core::work::{Kind, Store};

const PITS: &str = "Location,Easting,Northing,Hg (mg/kg),Kind,Ground elev (ft)\nT-1,6371500,2129300,12.5,pit,1340.2\nT-2,6371520,2129310,,boring,1341\nT-3,6371540,2129330,40,pit,1339.5\nT-4,6371560,2129350,4,pit,\n";

fn pits() -> sbmm_core::own::Own {
    from_table(PITS, "pits.csv", &Ask { by: Some("Kind".into()), elev: Some(5), ..Default::default() }).unwrap().0
}

#[test]
fn a_table_layer_is_one_edit_and_goes_round_a_session() {
    let mut s = Store::default();
    s.add(Kind::Point, "", &[[6371000.0, 2129000.0]]).unwrap();
    let id = s.add_own(pits());
    assert_eq!(s.owns().len(), 1);
    assert_eq!(s.owns()[0].layer_id(), format!("mywork/own{id}"));
    // restyled: one edit, a new revision (so it is drawn again), and undone back to the old one
    let rev = s.owns()[0].rev;
    assert!(s.restyle_own(id, Style { color: "#FF8800".into(), labels: true, label_col: Some("Kind".into()), ..s.owns()[0].style.clone() }, Some("Test pits")));
    assert!(s.owns()[0].rev != rev && s.owns()[0].name == "Test pits");
    assert!(!s.restyle_own(id, s.owns()[0].style.clone(), None), "nothing changed, no edit");
    assert_eq!(s.undo().as_deref(), Some("restyle Test pits"));
    assert_eq!(s.owns()[0].rev, rev);
    assert_eq!(s.redo().as_deref(), Some("restyle Test pits"));

    // a session carries it beside the features, and opening it ADDS it as one edit with them
    let file = s.session();
    let v: serde_json::Value = serde_json::from_str(&file).unwrap();
    assert_eq!(v["layers"].as_array().unwrap().len(), 1);
    let mut t = Store::default();
    let o = t.open(&file).unwrap();
    assert_eq!(o.took, 2);
    assert_eq!(t.owns().len(), 1);
    let (a, b) = (&s.owns()[0], &t.owns()[0]);
    assert_eq!((&a.name, &a.style, &a.body, &a.source), (&b.name, &b.style, &b.body, &b.source), "the layer comes back as it went");
    assert_eq!(t.undo().as_deref(), Some("open 1 feature and 1 layer"));
    assert!(t.owns().is_empty() && t.features().is_empty());

    // the store kept between visits: the same, and a store of features alone is still a list
    let mut u = Store::default();
    u.load(&s.to_json()).unwrap();
    assert_eq!(u.owns()[0].body, s.owns()[0].body);
    assert_eq!(u.features().len(), 1);
    assert!(Store::default().to_json().starts_with('['));

    // taken away: one edit, undone
    assert!(s.remove_own(id));
    assert!(s.owns().is_empty());
    assert_eq!(s.undo().as_deref(), Some("remove the layer Test pits"));
    assert_eq!(s.owns().len(), 1);
}

#[test]
fn an_old_session_and_the_current_app_s_datasets_open() {
    // this app's session from before there were layers of one's own
    let old = r#"{"app":"SBMM Site Explorer V2","version":1,"features":[{"id":3,"kind":"line","name":"Distance 1","pts":[[6371000,2129000],[6371100,2129000]]}]}"#;
    let mut s = Store::default();
    assert_eq!(s.open(old).unwrap().took, 1);
    assert!(s.owns().is_empty());
    let mut l = Store::default();
    assert_eq!(l.load(r#"[{"id":3,"kind":"point","name":"P","pts":[[6371000,2129000]]}]"#).unwrap(), 1);
    // the current app's session with an imported dataset: a layer, its symbol and colour as they were
    let v1 = r##"{"v":8,"features":[],"datasets":[{"id":"ds1","name":"Air stations","kind":"generic","source":"imported CSV, this session","idField":"Station","style":{"color":"#E57373","shape":"square","size":6,"labels":true},"points":[{"id":"A-1","x":6371000.5,"y":2129000.25,"a":{"PM10":12,"note":"roof"}},{"id":"A-2","x":6371100,"y":2129050,"a":{"PM10":30}}]}]}"##;
    let mut s = Store::default();
    assert_eq!(s.open(v1).unwrap().took, 1);
    let o = &s.owns()[0];
    assert_eq!((o.name.as_str(), o.style.shape.as_str(), o.style.color.as_str(), o.style.size, o.style.labels), ("Air stations", "square", "#E57373", 12.0, true));
    let Body::Table { cols, id_col, rows, .. } = &o.body else { panic!() };
    assert_eq!(cols, &["PM10", "note"]);
    assert_eq!(id_col, "Station");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].v[1], serde_json::Value::Null);
}

#[test]
fn a_classed_table_layer_leaves_as_files_that_read_back() {
    let o = pits();
    let l = o.build();
    let g: serde_json::Value = serde_json::from_str(&layerout::geojson(&l.decl, &l.geom, &l.props, &o.z_of(), None)).unwrap();
    let f = g["features"].as_array().unwrap();
    assert_eq!(f.len(), 4);
    assert_eq!(f[0]["properties"]["Location"], "T-1");
    assert_eq!(f[0]["properties"]["class"], "pit");
    assert_eq!(f[0]["properties"]["Hg (mg/kg)"], 12.5);
    assert_eq!(f[0]["geometry"]["coordinates"][2], 1340.2, "the elevation column is its Z");
    assert_eq!(f[3]["geometry"]["coordinates"].as_array().unwrap().len(), 2, "a row with no elevation has none");
    let d = read(&layerout::dxf(&l.decl, &l.geom, &o.z_of())).unwrap();
    let on = |layer: &str, kind: EntityKind| d.entities.iter().filter(|e| e.layer == layer && e.kind == kind).count();
    assert_eq!(on("PITS-PIT", EntityKind::Point), 3);
    assert_eq!(on("PITS-BORING", EntityKind::Point), 1);
    assert_eq!(on("PITS-PIT", EntityKind::Text), 3, "each point named");
}

#[test]
fn contours_are_a_layer_with_their_levels_as_z() {
    let job = serde_json::json!({ "interval": 2.0, "base": 0.0, "grid": "1-ft mine area", "cell": 1.0, "over": "the view",
        "lines": [{ "z": 1340.0, "pts": [[6371000.0, 2129000.0], [6371010.0, 2129004.0], [6371020.0, 2129001.0]] }, { "z": 1342.0, "pts": [[6371000.0, 2129020.0], [6371020.0, 2129022.0]] }, { "z": 1350.0, "pts": [[6371000.0, 2129040.0], [6371020.0, 2129042.0], [6371010.0, 2129050.0], [6371000.0, 2129040.0]] }] });
    let o = from_contours(&job, 5, "").unwrap();
    assert_eq!(o.name, "Contours 2 ft");
    let l = o.build();
    assert_eq!(l.geom.features.len(), 3);
    assert_eq!(l.geom.features.iter().map(|f| f.class).collect::<Vec<_>>(), [1, 0, 1], "every fifth is an index contour");
    assert_eq!(l.geom.features[0].label, "1,340 ft");
    assert!(l.geom.features[1].label.is_empty());
    let text = layerout::dxf(&l.decl, &l.geom, &o.z_of());
    let d = read(&text).unwrap();
    assert_eq!(d.entities.iter().filter(|e| e.layer == "CONTOURS_2_FT-INDEX_CONTOUR").count(), 2);
    assert_eq!(d.entities.iter().filter(|e| e.layer == "CONTOURS_2_FT-CONTOUR").count(), 1);
    assert!(text.contains("POLYLINE\r\n8\r\nCONTOURS_2_FT-CONTOUR\r\n66\r\n1\r\n70\r\n0\r\n10\r\n0.0\r\n20\r\n0.0\r\n30\r\n1342.000000"), "the polyline's elevation is its level");
    let mut s = Store::default();
    s.add_own(o);
    assert_eq!(s.undo().as_deref(), Some("add the layer Contours 2 ft"));
    assert!(from_contours(&serde_json::json!({ "interval": 2.0, "lines": [] }), 5, "").is_err());
}
