//! Reading a CSV of points (`sbmm_core::csvin`), against what the current
//! app's "Add dataset" dialog does with the same file (`js/datasets.js`
//! `importCSV` / `guessColumns` / `detectCRS` / `rowsToPoints` /
//! `guessDepthField`, and `js/proj.js` `SBMM.fromLL` / `SBMM.parseCoord`).
//!
//! The default tests hold recorded facts of that behaviour and round-trip the
//! app's own baked tables (`data/datasets/ds_*.json`) through a CSV in State
//! Plane feet and in degrees. The ignored test is the identity with the
//! JavaScript itself: `tests/support/csvin_ref.mjs` runs the app's own code
//! over the same baked tables and some ninety written files, and every value
//! must agree to the bit.
//!
//! node v2/crates/sbmm-core/tests/support/csvin_ref.mjs /tmp/csvin_ref.json
//! SBMM_JS_REF_CSVIN=/tmp/csvin_ref.json cargo test -p sbmm-core --release --test csvin -- --ignored --nocapture

use sbmm_core::csvin::*;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().expect("repo root")
}

fn site() -> Affine {
    Affine::site()
}

fn import_text(text: &str) -> Result<Imported, String> {
    let t = parse(text)?;
    let m = Mapping::from_guess(&guess(&t));
    import(&t, &m, &site())
}

fn num(a: &Attr) -> f64 {
    match a {
        Attr::Num(v) => *v,
        Attr::Text(s) => panic!("expected a number, got text {s:?}"),
    }
}

// ---- parseCSV ----

/// `parseCSV`: quotes with commas, line breaks and doubled quotes; CR dropped;
/// a byte-order mark dropped; blank and whitespace rows left out.
#[test]
fn the_csv_reader_handles_quotes_line_ends_a_mark_and_blank_rows() {
    let rows = parse_csv("\u{feff}a,\"b, c\",\"say \"\"hi\"\"\"\r\n\r\n  ,\t\n\"two\nlines\",x\n");
    assert_eq!(
        rows,
        vec![vec!["a".to_string(), "b, c".into(), "say \"hi\"".into()], vec!["two\nlines".to_string(), "x".into()]]
    );
    // a quote opens mid-field and is not kept; an unclosed one runs to the end
    assert_eq!(parse_csv("ab\"c,d\"e,f"), vec![vec!["abc,de".to_string(), "f".into()]]);
    assert_eq!(parse_csv("a,\"open\nb,c"), vec![vec!["a".to_string(), "open\nb,c".into()]]);
    // the comma is the only delimiter
    assert_eq!(parse_csv("a;b\tc"), vec![vec!["a;b\tc".to_string()]]);
}

/// `importCSV`: fewer than two rows is refused with the app's words; header
/// names are trimmed, a blank one named by its position.
#[test]
fn a_file_without_a_data_row_is_refused_and_headers_are_trimmed() {
    for t in ["", "  \n\t\n", "ID,Easting,Northing\n", "ID,Easting,Northing\r\n\r\n,,\r\n"] {
        assert_eq!(parse(t), Err(NO_ROWS.to_string()), "{t:?}");
    }
    let t = parse(" ID ,,Easting\nA,b,1").unwrap();
    assert_eq!(t.header, vec!["ID", "col1", "Easting"]);
    assert_eq!(default_name(Some("my.wells.csv")), "my.wells");
    assert_eq!(default_name(Some("trailing.")), "trailing.");
    assert_eq!(default_name(None), "dataset");
    assert_eq!(default_name(Some("")), "dataset");
}

// ---- guessColumns ----

/// `guessColumns` by name, in every spelling the patterns take.
#[test]
fn columns_are_found_by_their_names() {
    let cases = [
        ("Easting,Northing,ID", (0, 1, 2)),
        ("X,Y,Name", (0, 1, 2)),
        ("E,N,Location", (0, 1, 2)),
        ("east,north,loc_id", (0, 1, 2)),
        ("SP_X,SP_Y,well_id", (0, 1, 2)),
        ("x_ft,y_ft,Station", (0, 1, 2)),
        ("SPX_FT,spy_ft,Sample", (0, 1, 2)),
        ("Longitude,Latitude,Point", (0, 1, 2)),
        ("Lat,Long,boring", (1, 0, 2)),
        ("ID,Lat,Lon", (2, 1, 0)),
    ];
    for (h, (x, y, id)) in cases {
        let t = parse(&format!("{h}\n1,2,3")).unwrap();
        assert_eq!(guess(&t), Guess { x: Some(x), y: Some(y), id: Some(id) }, "{h}");
    }
    // not names the patterns take
    let t = parse("Eastings,North_ing,Identifier\na,b,c").unwrap();
    assert_eq!(guess(&t), Guess { x: None, y: None, id: Some(0) });
}

/// `guessColumns` by magnitude when a name is missing, and its two corners:
/// only the missing one is filled (so it can be the named column again), and
/// a column needs numbers in at least min(rows, 5), and at least 2, rows.
#[test]
fn unnamed_columns_are_found_by_magnitude() {
    let t = parse("A,B,C,D\nw1,2127870.4,6371817.1,7\nw2,2129534.4,6373457.4,8\nw3,2127518.7,6371394.7,9").unwrap();
    assert_eq!(guess(&t), Guess { x: Some(2), y: Some(1), id: Some(0) });
    let t = parse("a,b,c\nw1,39.0012,-122.6631\nw2,39.0031,-122.6602").unwrap();
    assert_eq!(guess(&t), Guess { x: Some(2), y: Some(1), id: Some(0) });
    let t = parse("ID,X,Other\na,6371817.1,2127870.4\nb,6373457.4,2129534.4").unwrap();
    assert_eq!(guess(&t), Guess { x: Some(1), y: Some(2), id: Some(0) });
    let t = parse("ID,X,Third\na,2127870.4,6371817.1\nb,2129534.4,6373457.4").unwrap();
    assert_eq!(guess(&t), Guess { x: Some(1), y: Some(1), id: Some(0) }, "the named easting is also the northing");
    let t = parse("P,Q\n6371817.1,2127870.4").unwrap();
    assert_eq!(guess(&t), Guess { x: None, y: None, id: None }, "one row is too few");
    // the dialog shows the first column where the guess found none
    assert_eq!(Mapping::from_guess(&guess(&t)), Mapping { x: 0, y: 0, id: None, crs: CrsChoice::Auto });
}

// ---- detectCRS and rowsToPoints ----

/// `detectCRS`: State Plane over 100,000; degrees within ±180 / ±90; else feet.
#[test]
fn the_coordinate_system_is_read_from_the_numbers() {
    assert_eq!(detect_crs(&[6371817.1], &[2127870.4]), Crs::StatePlane);
    assert_eq!(detect_crs(&[-122.66, -122.67], &[39.0, 39.1]), Crs::LonLat);
    assert_eq!(detect_crs(&[39.0], &[-122.66]), Crs::StatePlane, "the northing beyond 90 is not latitude");
    assert_eq!(detect_crs(&[500.0], &[600.0]), Crs::StatePlane);
    assert_eq!(detect_crs(&[f64::NAN], &[]), Crs::StatePlane);
}

/// `rowsToPoints`: degrees in either order per row, State Plane swapped when
/// the northing comes first, the cent rounding with ties away from zero.
#[test]
fn points_land_where_the_app_puts_them() {
    let r = import_text("ID,Lat,Lon\nA,39.0012,-122.6631\nB,-122.6602,39.0031").unwrap();
    assert_eq!(r.crs, Crs::LonLat);
    let a = site();
    let (bx, by) = a.from_ll(-122.6602, 39.0031);
    assert_eq!((r.points[1].x, r.points[1].y), (to_fixed2(bx), to_fixed2(by)));
    let r = import_text("ID,Easting,Northing\nA,2127870.4,6371817.1\nB,6371817.125,2127870.375").unwrap();
    assert_eq!((r.points[0].x, r.points[0].y), (6371817.1, 2127870.4));
    assert_eq!((r.points[1].x, r.points[1].y), (6371817.13, 2127870.38));
    assert_eq!(r.in_site, 2);
}

/// `+x.toFixed(2)` on the exact binary value: ties away from zero, a small
/// negative to minus zero, minus zero to zero, 1e21 and over left alone.
#[test]
fn the_cent_rounding_is_the_javascripts() {
    assert_eq!(to_fixed2(1.125), 1.13);
    assert_eq!(to_fixed2(-2.625), -2.63);
    assert_eq!(to_fixed2(1.005), 1.0, "1.005 is just under the tie in binary");
    assert_eq!(to_fixed2(0.015), 0.01);
    assert_eq!(to_fixed2(9.995), 9.99);
    assert!(to_fixed2(-0.001) == 0.0 && to_fixed2(-0.001).is_sign_negative());
    assert!(to_fixed2(-0.0).is_sign_positive());
    assert_eq!(to_fixed2(1.5e21), 1.5e21);
    assert_eq!(to_fixed2(f64::INFINITY), f64::INFINITY);
}

/// Rows without a number in either coordinate column are skipped (counted);
/// `parseFloat` reads a leading number, so "12 ft" is 12; no id is `pt <n>`.
#[test]
fn rows_without_coordinates_are_skipped_and_ids_are_filled() {
    let r = import_text(
        "ID,Easting,Northing\nA,6371817.1,2127870.4\nB,,2129534.4\n,6371000.5ft,2128000.25 ft\nD,abc,1\n,6371394.7,2127518.7",
    )
    .unwrap();
    assert_eq!(r.skipped, vec![1, 3]);
    let ids: Vec<&str> = r.points.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["A", "pt 2", "pt 3"]);
    assert_eq!((r.points[1].x, r.points[1].y), (6371000.5, 2128000.25));
    assert_eq!(import_text("ID;Easting;Northing\nA;6371817.1;2127870.4\nB;1;2"), Err(NOTHING_TO_ADD.to_string()));
}

/// Repeated ids are kept and reported, in the order each was first repeated.
#[test]
fn repeated_ids_are_kept_and_named() {
    let r = import_text("ID,E,N\nA,6371817.1,2127870.4\nB,6373457.4,2129534.4\nB,6373457.4,2129534.4\nA,6371000,2128000")
        .unwrap();
    assert_eq!(r.points.len(), 4);
    assert_eq!(r.duplicates, vec!["B".to_string(), "A".to_string()]);
}

/// The attribute object: typed values, a JavaScript object's key order, a
/// repeated name keeping its first place and last value, `__proto__` lost.
#[test]
fn attributes_keep_a_javascript_objects_order_and_types() {
    let r = import_text("ID,E,N,zeta,2023,10,007,Note,__proto__,Note,d,t\nA,6371817.1,2127870.4,z,a,b,c,first,p,second,1e3,1998-03-01")
        .unwrap();
    let keys: Vec<&str> = r.points[0].attrs.iter().map(|a| a.0.as_str()).collect();
    assert_eq!(keys, ["10", "2023", "zeta", "007", "Note", "d", "t"]);
    assert_eq!(r.points[0].attrs[4].1, Attr::Text("second".into()));
    assert_eq!(num(&r.points[0].attrs[5].1), 1000.0);
    assert_eq!(r.points[0].attrs[6].1, Attr::Text("1998-03-01".into()));
}

/// `guessDepthField`: a depth word standing alone, not about screens, water
/// or elevations, among the first 50 points' attributes.
#[test]
fn the_depth_attribute_is_found_by_its_name() {
    let r = import_text("ID,E,N,Screen depth,Water depth,TDS,Total  depth (ft),Depth\nA,6371817.1,2127870.4,1,2,3,4,5").unwrap();
    assert_eq!(r.depth_field.as_deref(), Some("Total  depth (ft)"));
    let r = import_text("ID,E,N,subdepth\nA,6371817.1,2127870.4,1").unwrap();
    assert_eq!(r.depth_field, None);
    assert_eq!(r.id_field, "ID");
}

// ---- proj.js ----

/// `SBMM.parseCoord`: lat/lon in either order, State Plane in either order,
/// a separator at an end reading as 0, and no degrees-minutes-seconds.
#[test]
fn the_go_to_box_reads_both_kinds_of_coordinate() {
    let a = site();
    assert_eq!(parse_coord("39.0012, -122.6631", &a), Some(a.from_ll(-122.6631, 39.0012)));
    assert_eq!(parse_coord("-122.6631 39.0012", &a), Some(a.from_ll(-122.6631, 39.0012)));
    assert_eq!(parse_coord("2127870.4;6371817.1", &a), Some((6371817.1, 2127870.4)));
    assert_eq!(parse_coord("200001,100001", &a), Some((100001.0, 200001.0)));
    assert_eq!(parse_coord("200000,100000", &a), None, "100,000 itself is not over 100,000");
    assert_eq!(parse_coord(",5,6", &a), None, "reads 0, 5");
    assert_eq!(parse_coord("39°00'04\" -122°39'47\"", &a), None);
    assert_eq!(parse_coord("1, 2", &a), None);
    let (x, y) = parse_coord("39.0012 -122.6631", &a).unwrap();
    assert!(x > 6.36e6 && x < 6.39e6 && y > 2.12e6 && y < 2.14e6, "{x} {y}");
}

/// `SBMM.toLL` then `SBMM.fromLL` comes back within a millionth of a foot.
#[test]
fn the_affine_inverts() {
    let a = site();
    for (x, y) in [(6371817.1, 2127870.4), (6.36e6, 2.12e6), (6.39e6, 2.14e6)] {
        let (lon, lat) = a.to_ll(x, y);
        let (bx, by) = a.from_ll(lon, lat);
        assert!((bx - x).abs() < 1e-6 && (by - y).abs() < 1e-6, "{x} {y} -> {bx} {by}");
    }
}

// ---- the baked tables, out to a CSV and back ----

fn quote(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn val(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.as_f64().map(|f| format!("{f}")).unwrap_or_default(),
        o => o.to_string(),
    }
}

/// Every baked table, written as a CSV in State Plane feet and again in
/// degrees through the inverse affine: every point comes back where it
/// started (to the cent the import rounds to — in degrees exactly so too,
/// the affine's round trip being far under a cent) with its id and attributes.
#[test]
fn the_baked_tables_come_back_through_a_csv() {
    let a = site();
    let dir = repo().join("data/datasets");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().to_string()))
        .filter(|n| n.starts_with("ds_") && n.ends_with(".json"))
        .collect();
    names.sort();
    assert!(names.len() >= 8, "{names:?}");
    let mut total = 0;
    for n in &names {
        let ds: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(n)).unwrap()).unwrap();
        let pts = ds["points"].as_array().unwrap();
        let mut keys: Vec<String> = Vec::new();
        for p in pts {
            if let Some(o) = p["a"].as_object() {
                for k in o.keys() {
                    if !keys.contains(k) {
                        keys.push(k.clone());
                    }
                }
            }
        }
        for lonlat in [false, true] {
            let head = if lonlat { "Location,Latitude,Longitude" } else { "ID,Easting,Northing" };
            let mut csv = format!("{head},{}\n", keys.iter().map(|k| quote(k)).collect::<Vec<_>>().join(","));
            for p in pts {
                let (x, y) = (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap());
                let (c1, c2) = if lonlat {
                    let (lon, lat) = a.to_ll(x, y);
                    (format!("{lat}"), format!("{lon}"))
                } else {
                    (format!("{x}"), format!("{y}"))
                };
                let attrs: Vec<String> = keys.iter().map(|k| quote(&val(&p["a"][k.as_str()]))).collect();
                csv += &format!("{},{c1},{c2},{}\n", quote(&val(&p["id"])), attrs.join(","));
            }
            let r = import_text(&csv).unwrap_or_else(|e| panic!("{n}: {e}"));
            assert_eq!(r.crs, if lonlat { Crs::LonLat } else { Crs::StatePlane }, "{n}");
            assert_eq!(r.points.len(), pts.len(), "{n}");
            assert!(r.skipped.is_empty(), "{n}");
            for (q, p) in r.points.iter().zip(pts) {
                let (x, y) = (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap());
                assert_eq!((q.x, q.y), (to_fixed2(x), to_fixed2(y)), "{n} {} (degrees: {lonlat})", q.id);
                assert_eq!(q.id, val(&p["id"]).trim(), "{n}");
                let given = p["a"].as_object().map(|o| o.values().filter(|v| !val(v).trim().is_empty()).count());
                assert_eq!(Some(q.attrs.len()), given.or(Some(0)), "{n} {}", q.id);
            }
            total += r.points.len();
        }
    }
    println!("{} baked tables, {total} points back where they started", names.len());
}

// ---- identity with the JavaScript ----

fn bits(v: &serde_json::Value) -> f64 {
    f64::from_bits(u64::from_str_radix(v.as_str().expect("hex"), 16).expect("hex"))
}

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

fn opt(v: &serde_json::Value) -> Option<usize> {
    let n = v.as_i64().expect("index");
    (n >= 0).then_some(n as usize)
}

#[test]
#[ignore = "needs SBMM_JS_REF_CSVIN: the output of tests/support/csvin_ref.mjs"]
fn identity_with_the_javascript() {
    let p = std::env::var("SBMM_JS_REF_CSVIN").expect("set SBMM_JS_REF_CSVIN");
    let r: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("reference")).expect("json");
    let a = site();
    let mut bad: Vec<String> = Vec::new();
    let mut fail = |m: String| {
        if bad.len() < 40 {
            eprintln!("FAIL {m}");
        }
        bad.push(m);
    };

    // the affine is data/affine.json to the bit
    for k in 0..3 {
        if !same(bits(&r["affine"]["lon"][k]), a.lon[k]) || !same(bits(&r["affine"]["lat"][k]), a.lat[k]) {
            fail(format!("affine coefficient {k}"));
        }
    }

    let (mut files, mut points, mut values) = (0, 0, 0);
    for c in r["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let text = c["text"].as_str().unwrap();
        files += 1;
        let rows: Vec<Vec<String>> = serde_json::from_value(c["rows"].clone()).unwrap();
        if parse_csv(text) != rows {
            fail(format!("{name}: rows"));
        }
        let t = match parse(text) {
            Ok(t) => t,
            Err(e) => {
                if c["err"].as_str() != Some(e.as_str()) || c.get("hdr").is_some() {
                    fail(format!("{name}: refused with {e:?}, the app with {:?}", c["err"]));
                }
                continue;
            }
        };
        let hdr: Vec<String> = serde_json::from_value(c["hdr"].clone()).unwrap();
        if t.header != hdr || t.rows.len() as u64 != c["nbody"].as_u64().unwrap() {
            fail(format!("{name}: header {:?} / app {hdr:?}", t.header));
        }
        if default_name(c["fname"].as_str()) != c["dname"].as_str().unwrap() {
            fail(format!("{name}: name {:?} / app {:?}", default_name(c["fname"].as_str()), c["dname"]));
        }
        let g = guess(&t);
        let jg = (opt(&c["guess"][0]), opt(&c["guess"][1]), opt(&c["guess"][2]));
        if (g.x, g.y, g.id) != jg {
            fail(format!("{name}: guess {g:?} / app {jg:?}"));
        }
        let mut m = Mapping::from_guess(&g);
        let jm = (c["map"][0].as_u64().unwrap() as usize, c["map"][1].as_u64().unwrap() as usize, opt(&c["map"][2]));
        if (m.x, m.y, m.id) != jm {
            fail(format!("{name}: mapping {m:?} / app {jm:?}"));
        }
        m.crs = match c["crs"].as_str().unwrap() {
            "sp" => CrsChoice::StatePlane,
            "wgs84" => CrsChoice::LonLat,
            _ => CrsChoice::Auto,
        };
        let out = import(&t, &m, &a);
        let out = match (out, c["err"].as_str()) {
            (Err(e), Some(je)) => {
                if e != je {
                    fail(format!("{name}: refused {e:?} / app {je:?}"));
                }
                continue;
            }
            (Err(e), None) => {
                fail(format!("{name}: refused {e:?}, the app imported"));
                continue;
            }
            (Ok(_), Some(je)) => {
                fail(format!("{name}: imported, the app refused {je:?}"));
                continue;
            }
            (Ok(o), None) => o,
        };
        let crs = if c["crsOut"] == "wgs84" { Crs::LonLat } else { Crs::StatePlane };
        if out.crs != crs || out.skipped.len() as u64 != c["bad"].as_u64().unwrap() {
            fail(format!("{name}: {:?} {} skipped / app {} {}", out.crs, out.skipped.len(), c["crsOut"], c["bad"]));
        }
        if Some(out.in_site as u64) != c["inSite"].as_u64() || out.duplicates.len() as u64 != c["dupCount"].as_u64().unwrap() {
            fail(format!("{name}: in site {} repeated {} / app {} {}", out.in_site, out.duplicates.len(), c["inSite"], c["dupCount"]));
        }
        if out.id_field != c["idField"].as_str().unwrap() || out.depth_field.as_deref() != c["depthField"].as_str() {
            fail(format!("{name}: fields {:?} {:?} / app {} {}", out.id_field, out.depth_field, c["idField"], c["depthField"]));
        }
        let jp = c["pts"].as_array().unwrap();
        if jp.len() != out.points.len() {
            fail(format!("{name}: {} points / app {}", out.points.len(), jp.len()));
            continue;
        }
        for (q, j) in out.points.iter().zip(jp) {
            points += 1;
            if q.id != j["id"].as_str().unwrap() || !same(q.x, bits(&j["x"])) || !same(q.y, bits(&j["y"])) {
                fail(format!("{name}: point {} {} {} / app {} {} {}", q.id, q.x, q.y, j["id"], bits(&j["x"]), bits(&j["y"])));
            }
            let ja = j["a"].as_array().unwrap();
            if ja.len() != q.attrs.len() {
                fail(format!("{name}: {} attributes {:?} / app {ja:?}", q.id, q.attrs));
                continue;
            }
            for ((k, v), e) in q.attrs.iter().zip(ja) {
                values += 1;
                let ok = k == e[0].as_str().unwrap()
                    && match v {
                        Attr::Num(n) => e[1].get("n").map(|b| same(*n, bits(b))).unwrap_or(false),
                        Attr::Text(s) => e[1].get("s").and_then(|s| s.as_str()) == Some(s.as_str()),
                    };
                if !ok {
                    fail(format!("{name}: {} attribute {k:?} = {v:?} / app {e}", q.id));
                }
            }
        }
    }

    let mut n_parse = 0;
    for e in r["parse"].as_array().unwrap() {
        let s = e[0].as_str().unwrap();
        n_parse += 1;
        if !same(js_parse_float(s), bits(&e[1])) || !same(js_number(s), bits(&e[2])) {
            fail(format!("number reading {s:?}: {} {} / app {} {}", js_parse_float(s), js_number(s), bits(&e[1]), bits(&e[2])));
        }
    }
    let mut n_fixed = 0;
    for e in r["fixed"].as_array().unwrap() {
        let (x, y) = (bits(&e[0]), bits(&e[1]));
        n_fixed += 1;
        if !same(to_fixed2(x), y) {
            fail(format!("toFixed(2) of {x:e}: {} / app {y}", to_fixed2(x)));
        }
    }
    let mut n_coord = 0;
    for e in r["coord"].as_array().unwrap() {
        let s = e[0].as_str().unwrap();
        n_coord += 1;
        let got = parse_coord(s, &a);
        let ok = match (&got, e[1].as_array()) {
            (None, None) => true,
            (Some((x, y)), Some(j)) => same(*x, bits(&j[0])) && same(*y, bits(&j[1])),
            _ => false,
        };
        if !ok {
            fail(format!("go-to {s:?}: {got:?} / app {}", e[1]));
        }
    }
    let mut n_ll = 0;
    for e in r["ll"].as_array().unwrap() {
        let v: Vec<f64> = e.as_array().unwrap().iter().map(bits).collect();
        let (lon, lat) = a.to_ll(v[0], v[1]);
        let (bx, by) = a.from_ll(v[2], v[3]);
        n_ll += 1;
        if !same(lon, v[2]) || !same(lat, v[3]) || !same(bx, v[4]) || !same(by, v[5]) {
            fail(format!("affine at {} {}", v[0], v[1]));
        }
    }
    let mut n_depth = 0;
    for e in r["depth"].as_array().unwrap() {
        let k = e[0].as_str().unwrap();
        n_depth += 1;
        let p = Point { id: "p".into(), x: 0.0, y: 0.0, attrs: vec![(k.to_string(), Attr::Num(1.0))] };
        let got = guess_depth_field(&[p]);
        if got.as_deref() != e[1].as_str() {
            fail(format!("depth name {k:?}: {got:?} / app {}", e[1]));
        }
    }
    println!(
        "{files} files ({points} points, {values} attribute values), {n_parse} number strings, {n_fixed} roundings, \
         {n_coord} go-to entries, {n_ll} affine pairs, {n_depth} depth names: {} differences",
        bad.len()
    );
    assert!(bad.is_empty(), "{} differences", bad.len());
}
