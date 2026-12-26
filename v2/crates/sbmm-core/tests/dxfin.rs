//! Reading a drawing exchange file: the import half of the current app's
//! `js/dxf.js` (`parseDXF`, `checkCRS` and `importText`, which `js/io.js`
//! `handleFile` calls when a .dxf is opened or dropped on the map).
//!
//! The default tests hold facts recorded from the current app's own reader.
//! And (ignored unless `SBMM_JS_REF_DXFIN` names a file) the JavaScript
//! itself, field by field, coordinates to the bit:
//!
//! ```text
//! node v2/crates/sbmm-core/tests/support/dxfin_ref.mjs /tmp/dxfin_ref.json
//! SBMM_JS_REF_DXFIN=/tmp/dxfin_ref.json cargo test -p sbmm-core --release --test dxfin -- --ignored --nocapture
//! ```

use sbmm_core::dxfin::{check, features, js_parse_float, js_parse_int, js_trim, parse, read, Drawing, EntityKind, FeatureKind, NOTHING_READ};
use sbmm_core::work::{dxf, Flow, Kind, Leg, Pond, Store};
use serde_json::Value;

const O: [f64; 2] = [6_371_000.0, 2_129_000.0];
fn at(x: f64, y: f64) -> [f64; 2] {
    [O[0] + x, O[1] + y]
}

/// The drawing the rewrite writes (`sbmm_core::work::dxf`) for a distance, an
/// area, a named point and a raindrop's run with a pond and a pipe. Its text
/// is kept in tests/support so the JavaScript reader is run over it too.
fn rewrite_store() -> Store {
    let mut s = Store::default();
    s.add(Kind::Line, "Haul road", &[at(0.0, 0.0), at(100.25, 0.5), at(100.0, 50.125)]);
    s.add(Kind::Area, "Pad\nA", &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0)]);
    s.add(Kind::Point, "MW-1", &[at(5.5, 5.25)]);
    let pts = [at(0.0, 0.0), at(10.0, 0.0), at(20.0, 0.0), at(120.0, 50.0), at(130.0, 50.0)];
    let flow = Flow {
        legs: vec![Leg { at: 2, pts: vec![at(20.0, 0.0), at(60.0, 40.0), at(120.0, 50.0)], ..Default::default() }],
        ponds: vec![Pond { rings: vec![vec![at(0.0, -5.0), at(8.0, -5.0), at(8.0, 5.0)]], ..Default::default() }],
        ..Default::default()
    };
    s.add_flow("", &pts, flow);
    s
}
const REWRITE_SAMPLE: &str = include_str!("support/dxfin_rewrite_sample.dxf");

fn ok(text: &str) -> Drawing {
    read(text).unwrap_or_else(|e| panic!("refused: {e}"))
}
fn lf(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}
fn entities_section(body: &str) -> String {
    format!("0\nSECTION\n2\nENTITIES\n{body}0\nENDSEC\n0\nEOF\n")
}

#[test]
fn the_rewrites_own_drawing_reads_back_as_it_was_written() {
    let s = rewrite_store();
    let d = dxf(s.features());
    // compared with its line endings made alike, in case a checkout rewrites them
    assert_eq!(d.replace("\r\n", "\n"), REWRITE_SAMPLE.replace("\r\n", "\n"), "tests/support/dxfin_rewrite_sample.dxf is what work::dxf writes for rewrite_store()");
    let r = ok(&d);
    let kinds: Vec<(EntityKind, &str)> = r.entities.iter().map(|e| (e.kind, e.layer.as_str())).collect();
    use EntityKind::*;
    assert_eq!(
        kinds,
        [(Line, "SBMM-DISTANCE"), (Ring, "SBMM-AREA"), (Line, "SBMM-FLOW"), (Line, "SBMM-FLOW"), (Ring, "WATER-PONDS"), (Line, "WATER-PIPES"), (Text, "SBMM-DISTANCE"), (Text, "SBMM-AREA"), (Point, "SBMM-SPOT"), (Text, "SBMM-SPOT"), (Text, "SBMM-FLOW")]
    );
    // the coordinates were written to six places; these are exact at that
    assert_eq!(r.entities[0].pts, [at(0.0, 0.0), at(100.25, 0.5), at(100.0, 50.125)]);
    assert_eq!(r.entities[8].pts, [at(5.5, 5.25)]);
    // a name is a text six feet tall beside the first point; the line break became a space
    assert_eq!((r.entities[7].text.as_deref(), r.entities[7].height, r.entities[7].pts[0]), (Some("Pad A"), Some(6.0), at(3.0, 3.0)));
    assert!(r.skipped.is_empty());
    let f = features(&r, "work.dxf");
    assert_eq!(f.len(), 11);
    assert_eq!((f[1].kind, f[1].name.as_deref(), f[1].group.as_str(), f[1].pts.len()), (FeatureKind::Area, Some("work poly"), "DXF/SBMM-AREA", 3));
    assert_eq!((f[8].kind, f[8].name.as_deref(), f[8].group.as_str()), (FeatureKind::Spot, None, "DXF/SBMM-SPOT"));
    assert_eq!((f[9].kind, f[9].name.as_deref(), f[9].text.as_deref(), f[9].size_ft), (FeatureKind::Text, Some("MW-1"), Some("MW-1"), Some(6.0)));
}

const E: f64 = 6_371_000.0;
const N: f64 = 2_129_000.0;

#[test]
fn a_release_12_drawing_is_read_entity_by_entity() {
    // what the app's own exporter writes (js/dxf.js buildDXF): LINE, POLYLINE with VERTEXes and SEQEND, POINT, TEXT
    let body = lf(&[
        ("0", "LINE"), ("8", "SBMM-TEXT"), ("10", "6371005.000000"), ("20", "2129005.000000"), ("30", "0.0"), ("11", "6371020.000000"), ("21", "2129020.000000"), ("31", "0.0"),
        ("0", "POLYLINE"), ("8", "PILES"), ("66", "1"), ("70", "1"), ("10", "0.0"), ("20", "0.0"), ("30", "0.0"),
        ("0", "VERTEX"), ("8", "PILES"), ("10", "6371300.000000"), ("20", "2129300.000000"), ("30", "0.0"),
        ("0", "VERTEX"), ("8", "PILES"), ("10", "6371360.000000"), ("20", "2129300.000000"), ("30", "0.0"),
        ("0", "VERTEX"), ("8", "PILES"), ("10", "6371330.000000"), ("20", "2129350.000000"), ("30", "0.0"),
        ("0", "VERTEX"), ("8", "PILES"), ("10", "6371300.000000"), ("20", "2129300.000000"), ("30", "0.0"),
        ("0", "SEQEND"), ("8", "PILES"),
        ("0", "POINT"), ("8", "SBMM-SPOT"), ("10", "6371012.345678"), ("20", "2129009.876543"), ("30", "0.0"),
        ("0", "TEXT"), ("8", "SBMM-TEXT"), ("10", "6371020.000000"), ("20", "2129020.000000"), ("30", "0.0"), ("40", "12.500000"), ("1", "Stockpile north"), ("50", "0.000000"),
    ]);
    let r = ok(&entities_section(&body).replace('\n', "\r\n"));
    let e = &r.entities;
    assert_eq!(e.len(), 4);
    assert_eq!((e[0].kind, e[0].layer.as_str(), e[0].pts.clone()), (EntityKind::Line, "SBMM-TEXT", vec![[E + 5.0, N + 5.0], [E + 20.0, N + 20.0]]));
    // a closed polyline keeps the closing vertex it was written with
    assert_eq!((e[1].kind, e[1].pts.len(), e[1].pts[3]), (EntityKind::Ring, 4, [E + 300.0, N + 300.0]));
    assert_eq!(e[2].pts, [[6371012.345678, 2129009.876543]]);
    assert_eq!((e[3].text.as_deref(), e[3].height), (Some("Stockpile north"), Some(12.5)));
    assert_eq!(r.max_abs, [6371360.0, 2129350.0]);
    // importText: the closing vertex goes, a point is a spot, a text keeps its height
    let f = features(&r, "app_drawings.dxf");
    assert_eq!((f[0].kind, f[0].name.as_deref(), f[0].group.as_str()), (FeatureKind::Line, Some("app_drawings line"), "DXF/SBMM-TEXT"));
    assert_eq!((f[1].kind, f[1].pts.len(), f[1].name.as_deref()), (FeatureKind::Area, 3, Some("app_drawings poly")));
    assert_eq!((f[2].kind, f[2].name.clone()), (FeatureKind::Spot, None));
    assert_eq!((f[3].kind, f[3].name.as_deref(), f[3].text.as_deref(), f[3].size_ft), (FeatureKind::Text, Some("Stockpile north"), Some("Stockpile north"), Some(12.5)));
}

#[test]
fn a_release_2000_drawing_reads_lwpolylines_and_drops_elevations() {
    let body = lf(&[
        ("0", "LWPOLYLINE"), ("100", "AcDbPolyline"), ("8", "LIMIT"), ("90", "4"), ("70", "1"),
        ("10", "6371000"), ("20", "2129000"), ("42", "0"), ("10", "6371020"), ("20", "2129000"), ("10", "6371020"), ("20", "2129020"), ("10", "6371000"), ("20", "2129020"),
        // a 3D polyline: its elevations are not read
        ("0", "POLYLINE"), ("8", "3D"), ("66", "1"), ("70", "8"),
        ("0", "VERTEX"), ("10", "6371001"), ("20", "2129001"), ("30", "1340.25"), ("0", "VERTEX"), ("10", "6371011"), ("20", "2129021"), ("30", "1345.5"), ("0", "SEQEND"),
        // the 10s and 20s are paired in order, whatever lies between them; an odd x out is left over
        ("0", "LWPOLYLINE"), ("8", "UNEVEN"), ("10", "6371000"), ("10", "6371001"), ("10", "6371002"), ("20", "2129000"), ("20", "2129001"), ("38", "1340"),
        // the flag is read as parseInt does: "3.7" is 3, odd; 2^53 + 1 reads as 2^53, even
        ("0", "LWPOLYLINE"), ("8", "B"), ("70", "3.7"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"), ("10", "6371009"), ("20", "2129009"),
        ("0", "LWPOLYLINE"), ("8", "E"), ("70", "9007199254740993"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"),
    ]);
    let r = ok(&entities_section(&body));
    let k: Vec<(EntityKind, usize)> = r.entities.iter().map(|e| (e.kind, e.pts.len())).collect();
    assert_eq!(k, [(EntityKind::Ring, 4), (EntityKind::Line, 2), (EntityKind::Line, 2), (EntityKind::Ring, 3), (EntityKind::Line, 2)]);
    assert_eq!(r.entities[0].pts, [[E, N], [E + 20.0, N], [E + 20.0, N + 20.0], [E, N + 20.0]]);
    assert_eq!(r.entities[2].pts, [[E, N], [E + 1.0, N + 1.0]]);
}

#[test]
fn either_line_ending_padding_and_stray_lines_are_read_alike() {
    let lfv = entities_section(&lf(&[("0", "POINT"), ("8", "P"), ("10", "6371001"), ("20", "2129002")]));
    for text in [lfv.clone(), lfv.replace('\n', "\r\n"), lfv.replace('\n', "\r")] {
        assert_eq!(ok(&text).entities[0].pts, [[E + 1.0, N + 2.0]]);
    }
    // codes padded and entity names in lower case; the layer is trimmed
    let padded = "  0\r\nSECTION\r\n  2\r\nentities\r\n  0\r\nline\r\n  8\r\n  Road  \r\n 10\r\n  6371001  \r\n 20\r\n\t2129002\r\n 11\r\n6371003\r\n 21\r\n2129004\r\n  0\r\nENDSEC\r\n";
    let r = ok(padded);
    assert_eq!((r.entities[0].kind, r.entities[0].layer.as_str()), (EntityKind::Line, "Road"));
    // a line that is not a code is stepped over and the pairs find their feet again
    let stray = entities_section("0\nPOINT\nstray\n8\nS\n10\n6371001\n20\n2129001\n");
    assert_eq!(ok(&stray).entities[0].layer, "S");
    // a byte-order mark is trimmed as JavaScript trims it; U+0085 is not a blank there
    let bom = "\u{feff}0\nSECTION\n2\nENTITIES\n0\nPOINT\n8\n\u{3000}Lay\u{2029}\n10\n6371001\n20\n2129002\n0\nPOINT\n8\n\u{85}NEL\n10\n6371001\n20\n2129002\n";
    let r = ok(bom);
    assert_eq!((r.entities[0].layer.as_str(), r.entities[1].layer.as_str()), ("Lay", "\u{85}NEL"));
    // a code is parseInt'd: "-0" is 0, "10abc" is 10, "1.5e1" is 1, "0x0A" is 0 (a new entity)
    let odd = entities_section("-0\nPOINT\n+8\nX\n10abc\n6371005\n20\n2129006\n-0\nLINE\n10\n6371000\n1.5e1\n9\n20\n2129000\n11\n6371002\n21\n2129003\n0x0A\nignored\n");
    let (e, skipped) = parse(&odd);
    assert_eq!((e.len(), e[0].layer.as_str(), e[1].pts[1]), (2, "X", [E + 2.0, N + 3.0]));
    assert_eq!(skipped, [("IGNORED".to_string(), 1)]);
}

#[test]
fn only_the_entities_section_is_read_and_eof_ends_the_file() {
    let t = lf(&[
        ("0", "SECTION"), ("2", "BLOCKS"), ("0", "POINT"), ("10", "6371000"), ("20", "2129000"), ("0", "ENDSEC"),
        ("0", "SECTION"), ("2", "entities"), ("0", "POINT"), ("8", "in"), ("10", "6371001"), ("20", "2129001"),
        // a lower-case "section" is not a section: the pairs run on inside ENTITIES
        ("0", "section"), ("0", "POINT"), ("8", "after"), ("10", "6371002"), ("20", "2129002"),
        ("0", "ENDSEC"), ("0", "POINT"), ("8", "between"), ("10", "6371003"), ("20", "2129003"),
        // a SECTION whose name has not come yet is named by the next code 2, even one inside an entity
        ("0", "SECTION"), ("0", "POINT"), ("8", "unnamed"), ("10", "6371004"), ("20", "2129004"), ("2", "ENTITIES"),
        ("0", "POINT"), ("8", "named"), ("10", "6371005"), ("20", "2129005"),
        ("0", "EOF"), ("0", "POINT"), ("8", "after EOF"), ("10", "6371007"), ("20", "2129007"),
    ]);
    let (e, skipped) = parse(&t);
    let layers: Vec<&str> = e.iter().map(|e| e.layer.as_str()).collect();
    assert_eq!(layers, ["in", "after", "named"]);
    assert_eq!(skipped, [("SECTION".to_string(), 1)]);
}

#[test]
fn polylines_that_do_not_close_their_sequence_are_still_read() {
    let t = entities_section(&lf(&[
        ("0", "VERTEX"), ("10", "6371000"), ("20", "2129000"), ("0", "SEQEND"),
        ("0", "POLYLINE"), ("8", "noend"), ("0", "VERTEX"), ("10", "6371000"), ("20", "2129000"), ("0", "VERTEX"), ("10", "6371005"), ("20", "2129005"),
        ("0", "LINE"), ("8", "L"), ("10", "6371000"), ("20", "2129000"), ("11", "6371001"), ("21", "2129001"),
        // a vertex with no x drops the whole polyline
        ("0", "POLYLINE"), ("8", "bad"), ("0", "VERTEX"), ("10", "6371000"), ("20", "2129000"), ("0", "VERTEX"), ("20", "2129005"), ("0", "SEQEND"),
        ("0", "POLYLINE"), ("8", "one"), ("0", "VERTEX"), ("10", "6371000"), ("20", "2129000"), ("0", "SEQEND"), ("0", "SEQEND"),
    ]));
    let (e, skipped) = parse(&t);
    let got: Vec<(&str, usize)> = e.iter().map(|e| (e.layer.as_str(), e.pts.len())).collect();
    assert_eq!(got, [("noend", 2), ("L", 2)]);
    assert_eq!(skipped, [("VERTEX".to_string(), 1), ("SEQEND".to_string(), 2)]);
}

#[test]
fn a_texts_formatting_codes_are_taken_out_as_the_app_takes_them_out() {
    let t = entities_section(&lf(&[
        // MTEXT: only the first code 1 is read; "\P" has no semicolon of its own, so it takes everything to the next one
        ("0", "MTEXT"), ("8", "ANNO"), ("10", "6371070"), ("20", "2129080"), ("40", "0"), ("3", "first chunk that is not read "),
        ("1", "{\\fArial|b1|i0|c0|p34;Excavate\\Pto\\P1 ft} \\C1;depth\\ and {more}"),
        ("0", "TEXT"), ("8", "t"), ("10", "6371000"), ("20", "2129000"), ("1", "   "), ("40", "-3"),
        ("0", "TEXT"), ("8", "t"), ("10", "6371000"), ("20", "2129000"), ("1", "a \\\\P; b \\9x; c \\Hnosemi"),
        ("0", "TEXT"), ("8", "t"), ("10", "6371000"), ("1", "no y"),
    ]));
    let (e, _) = parse(&t);
    let got: Vec<(Option<&str>, Option<f64>)> = e.iter().map(|e| (e.text.as_deref(), e.height)).collect();
    assert_eq!(got, [(Some("Excavatedepth\\ and more"), Some(20.0)), (Some("text"), Some(-3.0)), (Some("a \\ b \\9x; c \\Hnosemi"), Some(20.0))]);
}

#[test]
fn circles_and_arcs_become_paths_through_v8s_cosine() {
    let arc = |lay: &str, a0: &str, a1: &str| lf(&[("0", "ARC"), ("8", lay), ("10", "6371000"), ("20", "2129000"), ("40", "30"), ("50", a0), ("51", a1)]);
    let t = entities_section(&(lf(&[("0", "CIRCLE"), ("8", "c"), ("10", "6371050"), ("20", "2129050"), ("40", "12.5")])
        + &lf(&[("0", "CIRCLE"), ("8", "zero"), ("10", "6371000"), ("20", "2129000"), ("40", "0")])
        + &arc("wrap", "350", "10")
        + &arc("full", "45", "45")
        + &arc("big sweep", "-720", "0")
        + &arc("far angles", "1e8", "100000077.7")
        + &arc("inf both", "Infinity", "Infinity")
        + &arc("inf end", "0", "Infinity")));
    let (e, _) = parse(&t);
    let got: Vec<(&str, EntityKind, usize)> = e.iter().map(|e| (e.layer.as_str(), e.kind, e.pts.len())).collect();
    use EntityKind::*;
    // a circle is 32 points with no repeat; an arc is a sweep / 11.25 degrees a segment, 6 to 96; an arc with both
    // angles Infinity has no points at all and is kept (every one of its no points is finite)
    assert_eq!(got, [("c", Ring, 32), ("wrap", Line, 7), ("full", Line, 33), ("big sweep", Line, 65), ("far angles", Line, 8), ("inf both", Line, 0)]);
    // recorded from the app (Math.cos / Math.sin are fdlibm)
    assert_eq!(e[0].pts[1], [6371062.259816005, 2129052.438629025]);
    assert_eq!(e[1].pts[0], [6371029.54423259, 2128994.79055467]);
    assert_eq!(e[4].pts[0], [6371005.209445321, 2128970.455767408]);
    // with no other geometry that point-less arc is "no usable geometry", not "nothing found"
    assert_eq!(read(&entities_section(&arc("x", "Infinity", "Infinity"))), Err("no usable geometry in that DXF".to_string()));
    // an arc the app would turn round for ever (or for minutes) is dropped here
    assert!(parse(&entities_section(&arc("hang", "Infinity", "5"))).0.is_empty());
    assert!(parse(&entities_section(&arc("hang", "0", "-1e300"))).0.is_empty());
    assert_eq!(parse(&entities_section(&arc("turns", "100000", "3"))).0[0].pts.len(), 9);
}

#[test]
fn a_drawing_not_in_state_plane_feet_is_refused_with_what_was_seen() {
    let line = |x1: &str, y1: &str, x2: &str, y2: &str| entities_section(&lf(&[("0", "LINE"), ("10", x1), ("20", y1), ("11", x2), ("21", y2)]));
    let pts = |list: &[(&str, &str)]| entities_section(&list.iter().map(|(x, y)| lf(&[("0", "POINT"), ("10", x), ("20", y)])).collect::<String>());
    assert_eq!(read(&line("-122.6625", "39.0035", "-122.661", "39.0040")).unwrap_err(), "those look like latitude/longitude (max 122.662, 39.004), not State Plane feet — reproject the drawing to EPSG:6418 first");
    // toFixed sends an exact tie up
    assert_eq!(read(&pts(&[("1.0625", "0.0625"), ("-0.5", "-0.0005")])).unwrap_err(), "those look like latitude/longitude (max 1.063, 0.063), not State Plane feet — reproject the drawing to EPSG:6418 first");
    assert_eq!(read(&line("1234.5", "99999.4", "5", "6")).unwrap_err(), "those look like local model coordinates (max 1,235, 99,999), not State Plane feet — the drawing needs georeferencing to EPSG:6418 first");
    assert_eq!(read(&line("100", "1e30", "5", "6")).unwrap_err(), "those look like local model coordinates (max 100, 1,000,000,000,000,000,000,000,000,000,000), not State Plane feet — the drawing needs georeferencing to EPSG:6418 first");
    assert_eq!(read(&line("6371000", "2129000", "2.5e7", "1e6")).unwrap_err(), "coordinates are out of range for State Plane feet (max 25,000,000, 2,129,000) — metres, perhaps?");
    assert_eq!(read(&line("6371000", "2129000", "6371000", "123456789012345680000")).unwrap_err(), "coordinates are out of range for State Plane feet (max 6,371,000, 123,456,789,012,345,680,000) — metres, perhaps?");
    assert_eq!(read(&line("1e5", "0", "2e7", "2e7")).map(|d| d.max_abs), Ok([2e7, 2e7]));
    assert_eq!(check(&[]), Err("no usable geometry in that DXF".to_string()));
}

#[test]
fn broken_files_are_refused_with_the_apps_words() {
    let good = entities_section(&lf(&[("0", "LWPOLYLINE"), ("8", "a"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"), ("10", "6371009"), ("20", "2129009"), ("0", "TEXT"), ("10", "6371000"), ("20", "2129000"), ("1", "x")]));
    // truncated mid-entity: the polyline lost its last y, so its 10s and 20s pair two points, and a closed
    // ring of two creates nothing
    let cut = &good[..good.find("20\n2129009").unwrap()];
    let r = ok(cut);
    assert_eq!((r.entities.len(), r.entities[0].pts.len(), features(&r, "t.dxf").len()), (1, 2, 0));
    // truncated mid-number: the polyline's second x reads 6371 and has no y to pair with, so one point is left
    // and nothing is read
    let cut = &good[..good.find("6371009").unwrap() + 4];
    assert_eq!(read(cut).unwrap_err(), NOTHING_READ);
    for broken in [
        "",
        "\r\n\r\n   \n",
        "0\nEOF\n",
        "AutoCAD Binary DXF\r\n\u{1a}\u{0}\u{0}\u{0}SECTION\u{0}\u{2}HEADER\u{0}",
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nLINE\n10\n6371000\n20\n2129000\n11\n6371001\n21\n2129000\n0\nENDSEC\n0\nEOF\n",
    ] {
        assert_eq!(read(broken).unwrap_err(), "no LINE / POLYLINE / TEXT / POINT / CIRCLE / ARC entities found");
    }
}

#[test]
fn what_each_shape_becomes_in_the_store() {
    let rings = entities_section(&lf(&[
        ("0", "LWPOLYLINE"), ("8", "repeat"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"), ("10", "6371009"), ("20", "2129009"), ("10", "6371000"), ("20", "2129000"),
        ("0", "LWPOLYLINE"), ("8", "two"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"),
        ("0", "LWPOLYLINE"), ("8", "hair"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"), ("10", "6371000.0007"), ("20", "2129000.0007"),
        ("0", "LWPOLYLINE"), ("8", "just over"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("10", "6371009"), ("20", "2129000"), ("10", "6371009"), ("20", "2129009"), ("10", "6371000.001"), ("20", "2129000"),
        ("0", "LWPOLYLINE"), ("8", "0"), ("10", "6371000"), ("20", "2129000"), ("10", "6371000"), ("20", "2129000"),
    ]));
    let r = ok(&rings);
    let f = features(&r, "plan.v2.dxf");
    let got: Vec<(FeatureKind, &str, usize, Option<&str>)> = f.iter().map(|f| (f.kind, f.group.as_str(), f.pts.len(), f.name.as_deref())).collect();
    assert_eq!(got, [(FeatureKind::Area, "DXF/repeat", 3, Some("plan.v2 poly")), (FeatureKind::Area, "DXF/just over", 4, Some("plan.v2 poly")), (FeatureKind::Line, "DXF", 2, Some("plan.v2 line"))]);
    // the name is the file's without its last extension; no file name is "dxf"
    let name = |file: &str| features(&r, file)[0].name.clone().unwrap();
    assert_eq!([name("plan"), name("plan."), name(""), name("a.b.c")], ["plan poly", "plan. poly", "dxf poly", "a.b poly"]);
    // an entity with no layer is on "DXF", so its group is "DXF/DXF"
    let r = ok(&entities_section(&lf(&[("0", "POINT"), ("10", "6371000"), ("20", "2129000")])));
    assert_eq!((r.entities[0].layer.as_str(), features(&r, "x")[0].group.as_str()), ("DXF", "DXF/DXF"));
}

#[test]
fn numbers_are_read_by_javascripts_rules() {
    let pf = js_parse_float;
    assert_eq!([pf("6371000ft"), pf("  .25e0xyz"), pf("+6371000."), pf("2129000e"), pf("1E+2"), pf("-.5e-1")], [6371000.0, 0.25, 6371000.0, 2129000.0, 100.0, -0.05]);
    assert_eq!([pf("Infinity"), pf("-Infinityx"), pf("0x611D58"), pf("1e400")], [f64::INFINITY, f64::NEG_INFINITY, 0.0, f64::INFINITY]);
    assert!(pf("").is_nan() && pf(".").is_nan() && pf("e5").is_nan() && pf("infinity").is_nan() && pf("+-1").is_nan());
    assert_eq!(pf("6371000.1234567890123456789").to_bits(), 6371000.123456789f64.to_bits());
    assert_eq!([js_parse_int(" 10abc"), js_parse_int("-0"), js_parse_int("+8"), js_parse_int("1.5e1"), js_parse_int("x1")], [Some(10.0), Some(-0.0), Some(8.0), Some(1.0), None]);
    assert_eq!([js_trim("\u{feff} a \u{3000}"), js_trim("\u{85}a")], ["a", "\u{85}a"]);
}

// ------------------------------------------- identity with the JavaScript ----

fn bits(v: &Value) -> f64 {
    v.as_str().map(|s| f64::from_bits(u64::from_str_radix(s, 16).expect("hex bits"))).expect("a number as its bits")
}
fn pts_of(v: &Value) -> Vec<[f64; 2]> {
    v.as_array().unwrap().iter().map(|p| [bits(&p[0]), bits(&p[1])]).collect()
}
fn same_pts(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p[0].to_bits() == q[0].to_bits() && p[1].to_bits() == q[1].to_bits())
}
fn opt_bits(v: &Value) -> Option<f64> {
    if v.is_null() { None } else { Some(bits(v)) }
}
fn same_opt(a: Option<f64>, b: Option<f64>) -> bool {
    a.map(f64::to_bits) == b.map(f64::to_bits)
}

#[test]
#[ignore = "needs SBMM_JS_REF_DXFIN: the output of tests/support/dxfin_ref.mjs"]
fn javascript_reference_identity() {
    let p = std::env::var("SBMM_JS_REF_DXFIN").expect("set SBMM_JS_REF_DXFIN");
    let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("the reference file")).expect("JSON");
    let (mut n_ent, mut n_feat, mut n_pts, mut fails) = (0usize, 0usize, 0usize, Vec::<String>::new());
    for c in refv["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let text = c["text"].as_str().unwrap();
        let (ents, skipped) = parse(text);
        let want = c["entities"].as_array().unwrap();
        let mut bad = Vec::new();
        if ents.len() != want.len() {
            bad.push(format!("{} entities against {}", ents.len(), want.len()));
        }
        for (k, (e, w)) in ents.iter().zip(want).enumerate() {
            let kind = match e.kind {
                EntityKind::Point => "point",
                EntityKind::Line => "line",
                EntityKind::Ring => "poly",
                EntityKind::Text => "text",
            };
            let wp = pts_of(&w["pts"]);
            n_pts += wp.len();
            if kind != w["kind"] || e.layer != w["layer"].as_str().unwrap() || e.text.as_deref() != w["text"].as_str() || !same_opt(e.height, opt_bits(&w["h"])) || !same_pts(&e.pts, &wp) {
                bad.push(format!("entity {k}: {e:?} against {w}"));
            }
        }
        n_ent += want.len();
        let ws: Vec<(String, usize)> = c["skipped"].as_array().unwrap().iter().map(|s| (s[0].as_str().unwrap().to_string(), s[1].as_u64().unwrap() as usize)).collect();
        if skipped != ws {
            bad.push(format!("skipped {skipped:?} against {ws:?}"));
        }
        let file = c["file"].as_str().unwrap();
        match (read(text), c["import"].get("err")) {
            (Err(e), Some(w)) => {
                if e != w.as_str().unwrap() {
                    bad.push(format!("refused with {e:?} against {w}"));
                }
            }
            (Ok(d), None) => {
                let got = features(&d, file);
                let want = c["import"]["features"].as_array().unwrap();
                if got.len() != want.len() {
                    bad.push(format!("{} features against {}", got.len(), want.len()));
                }
                for (k, (f, w)) in got.iter().zip(want).enumerate() {
                    let kind = match f.kind {
                        FeatureKind::Spot => "spot",
                        FeatureKind::Text => "text",
                        FeatureKind::Area => "area",
                        FeatureKind::Line => "line",
                    };
                    if kind != w["type"] || f.group != w["group"].as_str().unwrap() || f.name.as_deref() != w["name"].as_str() || f.text.as_deref() != w["text"].as_str() || !same_opt(f.size_ft, opt_bits(&w["size"])) || !same_pts(&f.pts, &pts_of(&w["pts"])) {
                        bad.push(format!("feature {k}: {f:?} against {w}"));
                    }
                }
                n_feat += want.len();
            }
            (Ok(_), Some(w)) => bad.push(format!("accepted; the app refuses with {w}")),
            (Err(e), None) => bad.push(format!("refused with {e:?}; the app accepts it")),
        }
        println!("  {}  {name}", if bad.is_empty() { "PASS" } else { "FAIL" });
        for b in bad.iter().take(6) {
            println!("        {b}");
        }
        if !bad.is_empty() {
            fails.push(name.to_string());
        }
    }
    println!("{} cases, {n_ent} entities ({n_pts} points), {n_feat} features: {} differ", refv["cases"].as_array().unwrap().len(), fails.len());
    assert!(fails.is_empty(), "differ: {fails:?}");
}

fn shoelace(p: &[[f64; 2]]) -> f64 {
    let o = p[0];
    (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); (a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1]) }).sum::<f64>().abs() / 2.0
}

#[test]
fn a_bend_between_two_corners_is_drawn_as_the_arc_it_is() {
    // a 100 x 60 pad with 20-ft corner radii: the current app joins the corners straight and reads 5,200 sq ft
    let q = (std::f64::consts::PI / 8.0).tan().to_string();
    let corners = [(20.0, 0.0, false), (80.0, 0.0, true), (100.0, 20.0, false), (100.0, 40.0, true), (80.0, 60.0, false), (20.0, 60.0, true), (0.0, 40.0, false), (0.0, 20.0, true)];
    let text: Vec<(String, String)> = [("0", "LWPOLYLINE"), ("8", "PAD"), ("70", "1")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .chain(corners.iter().flat_map(|&(x, y, bend)| {
            let mut v = vec![("10".to_string(), (E + x).to_string()), ("20".to_string(), (N + y).to_string())];
            if bend {
                v.push(("42".into(), q.clone()));
            }
            v
        }))
        .collect();
    let pairs: Vec<(&str, &str)> = text.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let r = ok(&entities_section(&lf(&pairs)));
    let area = shoelace(&r.entities[0].pts);
    let true_area = 100.0 * 60.0 - (4.0 - std::f64::consts::PI) * 400.0;
    assert!((area - true_area).abs() < 4.0, "{area} for {true_area}");
    assert!(corners.iter().all(|&(x, y, _)| r.entities[0].pts.contains(&[E + x, N + y])), "every corner where it was");
    // a tank drawn as two half circles, as AutoCAD writes a DONUT or a joined circle: a shape, and round
    for turn in ["1", "-1"] {
        let r = ok(&entities_section(&lf(&[("0", "LWPOLYLINE"), ("8", "TANK"), ("70", "1"), ("10", "6371000"), ("20", "2129000"), ("42", turn), ("10", "6371030"), ("20", "2129000"), ("42", turn)])));
        let p = &r.entities[0].pts;
        assert!(p.iter().all(|c| ((c[0] - E - 15.0).hypot(c[1] - N) - 15.0).abs() < 1e-6), "{turn}: {p:?}");
        assert!((shoelace(p) - std::f64::consts::PI * 225.0).abs() < 5.0);
    }
    // a quarter turn to the left in an open run, and the same in an old-style polyline, whose bends are on its vertices
    let new = ok(&entities_section(&lf(&[("0", "LWPOLYLINE"), ("8", "R"), ("70", "0"), ("10", "6371000"), ("20", "2129000"), ("42", &q), ("10", "6371010"), ("20", "2129010")])));
    let old = ok(&entities_section(&lf(&[("0", "POLYLINE"), ("8", "R"), ("70", "0"), ("0", "VERTEX"), ("10", "6371000"), ("20", "2129000"), ("42", &q), ("0", "VERTEX"), ("10", "6371010"), ("20", "2129010"), ("0", "SEQEND")])));
    assert_eq!(new.entities[0].pts, old.entities[0].pts);
    // turning left from (0, 0) to (10, 10) by a quarter: the centre is at (0, 10), so the run bows out to the right
    assert!(new.entities[0].pts.iter().all(|c| ((c[0] - E).hypot(c[1] - N - 10.0) - 10.0).abs() < 1e-6));
}
