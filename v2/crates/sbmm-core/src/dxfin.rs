//! Reading a drawing exchange file (ASCII DXF, releases 12 and 2000) into
//! features: the import half of the current app's `js/dxf.js`, ported value
//! for value.
//!
//! Four steps, each the JavaScript function of the same job:
//!
//! * [`parse`] is `parseDXF`: the file as pairs of a group code and a value,
//!   the entities of the ENTITIES section, and of those the ones it reads —
//!   LINE, LWPOLYLINE, POLYLINE with its VERTEXes, POINT, TEXT and MTEXT,
//!   CIRCLE (a 32-sided ring) and ARC (an open line). Elevations, bulges,
//!   blocks and every other entity are not read. A shape with any coordinate
//!   that is not a finite number is dropped whole.
//! * [`check`] is `checkCRS`: the coordinates must read as State Plane feet,
//!   or the file is refused with what was seen rather than guessed at.
//! * [`read`] is `importText` up to the point it creates anything: parse,
//!   refuse a file with nothing read in it, check.
//! * [`features`] is the rest of `importText`: what each shape becomes in the
//!   store (a spot, a text, an area, a line), its group and its name.
//!
//! The arithmetic is the JavaScript's own, so the numbers agree to the bit:
//! numbers are read with `parseFloat`'s rules (the longest prefix that is a
//! number, so "12.5ft" is 12.5), group codes with `parseInt`'s, strings are
//! trimmed with JavaScript's set of blanks (which includes the byte-order
//! mark), and the arcs go through V8's own `Math.cos` and `Math.sin`.

use std::collections::HashMap;

/// What a shape read from the drawing is. The JavaScript's words for them
/// are "point", "line", "poly" and "text".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    Point,
    /// An open path: a LINE, an ARC, an open LWPOLYLINE or POLYLINE.
    Line,
    /// A closed path: a closed LWPOLYLINE or POLYLINE, or a CIRCLE. The points
    /// are as the file has them — a closing point equal to the first is kept.
    Ring,
    Text,
}

/// One shape read from the drawing, in the drawing's own coordinates (only x
/// and y: the JavaScript reads no elevation).
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub kind: EntityKind,
    /// The entity's layer (group code 8), or "DXF" when it has none.
    pub layer: String,
    pub pts: Vec<[f64; 2]>,
    /// A text's string, its formatting codes taken out; "text" when empty.
    pub text: Option<String>,
    /// A text's height (group code 40); 20 when it is missing or zero.
    pub height: Option<f64>,
}

/// A drawing that was accepted.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub entities: Vec<Entity>,
    /// The ENTITIES section's entity types that are not read, with how many of
    /// each, in the order first seen. A VERTEX or SEQEND that does not follow a
    /// POLYLINE is counted here. The JavaScript keeps no such count; it is
    /// worked out the same way it decides what to read.
    pub skipped: Vec<(String, usize)>,
    /// The largest |x| and |y| over every point: what the coordinate check
    /// judged the drawing on.
    pub max_abs: [f64; 2],
}

/// What a shape becomes in the store, as `importText` hands it to
/// `SBMM.tools.rebuildFeature`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureKind {
    Spot,
    Text,
    Area,
    Line,
}

/// One feature `importText` creates.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub kind: FeatureKind,
    pub pts: Vec<[f64; 2]>,
    /// "<file name without its extension> poly" or "... line", the text's own
    /// string for a text, none for a spot.
    pub name: Option<String>,
    /// "DXF/<layer>", or "DXF" for layer 0.
    pub group: String,
    /// A text's string and height (`props.text`, `props.size_ft`).
    pub text: Option<String>,
    pub size_ft: Option<f64>,
}

/// The refusal for a file in which nothing was read (`importText`'s words).
pub const NOTHING_READ: &str = "no LINE / POLYLINE / TEXT / POINT / CIRCLE / ARC entities found";

/// `parseDXF`, plus the count of entity types it did not read.
pub fn parse(text: &str) -> (Vec<Entity>, Vec<(String, usize)>) {
    let ents = entities(&pairs(text));
    let mut out = Vec::new();
    let mut skipped: Vec<(String, usize)> = Vec::new();
    let mut skip = |t: &str| match skipped.iter_mut().find(|s| s.0 == t) {
        Some(s) => s.1 += 1,
        None => skipped.push((t.to_string(), 1)),
    };
    let mut push = |kind: EntityKind, layer: &str, pts: Vec<[f64; 2]>, text: Option<String>, height: Option<f64>| {
        if pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
            out.push(Entity { kind, layer: layer.to_string(), pts, text, height });
        }
    };
    let mut i = 0;
    while i < ents.len() {
        let e = &ents[i];
        let lay = match e.str(8) { "" => "DXF", s => s };
        match e.typ.as_str() {
            "LINE" => push(EntityKind::Line, lay, vec![[e.num(10, 0), e.num(20, 0)], [e.num(11, 0), e.num(21, 0)]], None, None),
            "LWPOLYLINE" => {
                let (xs, ys) = (e.all(10), e.all(20));
                let pts: Vec<[f64; 2]> = (0..xs.len().min(ys.len())).map(|k| [js_parse_float(xs[k]), js_parse_float(ys[k])]).collect();
                let closed = e.flag();
                let pts = bent(&pts, &e.bulge, closed);
                if pts.len() >= 2 {
                    push(if closed { EntityKind::Ring } else { EntityKind::Line }, lay, pts, None, None);
                }
            }
            "POLYLINE" => {
                let closed = e.flag();
                let (mut pts, mut bulge) = (Vec::new(), Vec::new());
                let mut j = i + 1;
                while j < ents.len() && ents[j].typ == "VERTEX" {
                    pts.push([ents[j].num(10, 0), ents[j].num(20, 0)]);
                    bulge.push(ents[j].bulge.first().copied().unwrap_or(0.0));
                    j += 1;
                }
                if j < ents.len() && ents[j].typ == "SEQEND" {
                    j += 1;
                }
                i = j - 1;
                let pts = bent(&pts, &bulge, closed);
                if pts.len() >= 2 {
                    push(if closed { EntityKind::Ring } else { EntityKind::Line }, lay, pts, None, None);
                }
            }
            "POINT" => push(EntityKind::Point, lay, vec![[e.num(10, 0), e.num(20, 0)]], None, None),
            "TEXT" | "MTEXT" => {
                let s = strip_format(e.str(1));
                let h = e.num(40, 0);
                let h = if h.is_nan() || h == 0.0 { 20.0 } else { h };
                let s = if s.is_empty() { "text".to_string() } else { s };
                push(EntityKind::Text, lay, vec![[e.num(10, 0), e.num(20, 0)]], Some(s), Some(h));
            }
            "CIRCLE" => {
                let (cx, cy, r) = (e.num(10, 0), e.num(20, 0), e.num(40, 0));
                if r.is_finite() && r > 0.0 {
                    if let Some(mut p) = arc_pts(cx, cy, r, 0.0, 360.0, 32.0) {
                        p.truncate(32);
                        push(EntityKind::Ring, lay, p, None, None);
                    }
                }
            }
            "ARC" => {
                let (cx, cy, r) = (e.num(10, 0), e.num(20, 0), e.num(40, 0));
                if r.is_finite() && r > 0.0 {
                    let or0 = |v: f64| if v.is_nan() || v == 0.0 { 0.0 } else { v };
                    // `segs` is undefined for an arc, so the count comes from the sweep
                    if let Some(p) = arc_pts(cx, cy, r, or0(e.num(50, 0)), or0(e.num(51, 0)), f64::NAN) {
                        push(EntityKind::Line, lay, p, None, None);
                    }
                }
            }
            t => skip(t),
        }
        i += 1;
    }
    (out, skipped)
}

/// A path with its bends drawn: where a corner has a bulge (the tangent of a quarter of the arc's angle, turning
/// left when it is positive) the way to the next corner is that arc, a point every five degrees or so, both corners
/// exactly where they were. The current app leaves the bends out and joins the corners straight: a pad with rounded
/// corners read a twelfth too small, and a circle drawn as two arcs was no shape at all.
fn bent(pts: &[[f64; 2]], bulge: &[f64], closed: bool) -> Vec<[f64; 2]> {
    if !bulge.iter().any(|b| b.abs() > 1e-9) {
        return pts.to_vec();
    }
    let n = pts.len();
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let p = pts[i];
        out.push(p);
        let b = bulge.get(i).copied().unwrap_or(0.0);
        if (i + 1 == n && !closed) || b.abs() <= 1e-9 {
            continue;
        }
        let q = pts[(i + 1) % n];
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        if !(dx.hypot(dy) > 1e-9) {
            continue;
        }
        let sweep = 4.0 * b.atan();
        // the centre lies off the middle of the chord, to its left when the arc turns left by under half a circle
        let k = (1.0 - b * b) / (4.0 * b);
        let c = [(p[0] + q[0]) * 0.5 - dy * k, (p[1] + q[1]) * 0.5 + dx * k];
        let (r, a0) = ((p[0] - c[0]).hypot(p[1] - c[1]), (p[1] - c[1]).atan2(p[0] - c[0]));
        let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).clamp(2, 144);
        for s in 1..steps {
            let a = a0 + sweep * s as f64 / steps as f64;
            out.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        }
    }
    out
}

/// `checkCRS`: `Ok([max |x|, max |y|])`, or the JavaScript's refusal.
pub fn check(entities: &[Entity]) -> Result<[f64; 2], String> {
    let mut any = false;
    let (mut mx, mut my) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in entities.iter().flat_map(|e| &e.pts) {
        any = true;
        mx = mx.max(p[0].abs());
        my = my.max(p[1].abs());
    }
    if !any {
        return Err("no usable geometry in that DXF".into());
    }
    if mx <= 180.0 && my <= 90.0 {
        return Err(format!(
            "those look like latitude/longitude (max {}, {}), not State Plane feet — reproject the drawing to EPSG:6418 first",
            js_to_fixed3(mx),
            js_to_fixed3(my)
        ));
    }
    if mx < 1e5 {
        return Err(format!(
            "those look like local model coordinates (max {}, {}), not State Plane feet — the drawing needs georeferencing to EPSG:6418 first",
            fmt0(mx),
            fmt0(my)
        ));
    }
    if mx > 2e7 || my > 2e7 {
        return Err(format!("coordinates are out of range for State Plane feet (max {}, {}) — metres, perhaps?", fmt0(mx), fmt0(my)));
    }
    Ok([mx, my])
}

/// `importText` up to the point it creates anything. `Err` carries the words
/// the app puts after "DXF import refused — ".
pub fn read(text: &str) -> Result<Drawing, String> {
    let (entities, skipped) = parse(text);
    if entities.is_empty() {
        return Err(NOTHING_READ.into());
    }
    let max_abs = check(&entities)?;
    Ok(Drawing { entities, skipped, max_abs })
}

/// The rest of `importText`: the features it creates, in order. `file_name`
/// is the name of the file opened (its last extension is taken off for the
/// features' names). A ring whose last point is within a thousandth of a foot
/// of its first loses that point; a ring left with fewer than three points,
/// and a line with fewer than two, create nothing.
pub fn features(drawing: &Drawing, file_name: &str) -> Vec<Imported> {
    let base = strip_extension(if file_name.is_empty() { "dxf" } else { file_name });
    let mut out = Vec::new();
    for o in &drawing.entities {
        let group = if !o.layer.is_empty() && o.layer != "0" { format!("DXF/{}", o.layer) } else { "DXF".to_string() };
        match o.kind {
            EntityKind::Point => out.push(Imported { kind: FeatureKind::Spot, pts: o.pts.clone(), name: None, group, text: None, size_ft: None }),
            EntityKind::Text => out.push(Imported { kind: FeatureKind::Text, pts: o.pts.clone(), name: o.text.clone(), group, text: o.text.clone(), size_ft: o.height }),
            EntityKind::Ring => {
                let mut ring: &[[f64; 2]] = &o.pts;
                if ring.len() > 2 {
                    let (a, b) = (ring[0], ring[ring.len() - 1]);
                    if hypot(a[0] - b[0], a[1] - b[1]) < 0.001 {
                        ring = &ring[..ring.len() - 1];
                    }
                }
                if ring.len() >= 3 {
                    out.push(Imported { kind: FeatureKind::Area, pts: ring.to_vec(), name: Some(format!("{base} poly")), group, text: None, size_ft: None });
                }
            }
            EntityKind::Line => {
                if o.pts.len() >= 2 {
                    out.push(Imported { kind: FeatureKind::Line, pts: o.pts.clone(), name: Some(format!("{base} line")), group, text: None, size_ft: None });
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------ the pairs ----

/// `pairs`: the lines of the file two at a time, a group code and its value.
/// A line that does not start with a whole number is stepped over, so the
/// pairing finds its feet again after a stray line.
fn pairs(text: &str) -> Vec<(f64, &str)> {
    let raw = split_lines(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < raw.len() {
        match js_parse_int(js_trim(raw[i])) {
            None => i += 1,
            Some(c) => {
                // `c === 0` is true for -0, and an object key does not tell them apart
                out.push((c + 0.0, raw[i + 1]));
                i += 2;
            }
        }
    }
    out
}

/// `txt.split(/\r\n|\r|\n/)`.
fn split_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'\r' => {
                out.push(&text[start..i]);
                i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                start = i;
            }
            b'\n' => {
                out.push(&text[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    out.push(&text[start..]);
    out
}

struct Ent<'a> {
    typ: String,
    g: HashMap<u64, Vec<&'a str>>,
    /// For each corner (code 10) in turn, the bulge that follows it (code 42): how far the way to the next corner bends.
    bulge: Vec<f64>,
}

impl<'a> Ent<'a> {
    fn all(&self, code: u64) -> &[&'a str] {
        self.g.get(&(code as f64).to_bits()).map_or(&[], |v| v.as_slice())
    }
    /// `num(e, code, i)`.
    fn num(&self, code: u64, i: usize) -> f64 {
        self.all(code).get(i).map_or(f64::NAN, |s| js_parse_float(s))
    }
    /// `str(e, code)`.
    fn str(&self, code: u64) -> &'a str {
        self.all(code).first().map_or("", |s| js_trim(s))
    }
    /// `(e.g[70] ? parseInt(e.g[70][0], 10) : 0) & 1`.
    fn flag(&self) -> bool {
        match self.all(70).first().and_then(|s| js_parse_int(s)) {
            Some(v) => js_int32_low_bit(v),
            None => false,
        }
    }
}

/// The state machine at the top of `parseDXF`: which section the pairs are
/// in, and the entities of the ENTITIES section with their pairs.
fn entities<'a>(pairs: &[(f64, &'a str)]) -> Vec<Ent<'a>> {
    let mut ents: Vec<Ent<'a>> = Vec::new();
    let mut sec: Option<String> = None;
    let (mut want_sec, mut cur) = (false, false);
    for &(c, v) in pairs {
        let val = js_trim(v);
        if c == 0.0 {
            if val == "SECTION" {
                want_sec = true;
                cur = false;
                continue;
            }
            if val == "ENDSEC" {
                sec = None;
                cur = false;
                continue;
            }
            if val == "EOF" {
                break;
            }
            cur = sec.as_deref() == Some("ENTITIES");
            if cur {
                ents.push(Ent { typ: val.to_uppercase(), g: HashMap::new(), bulge: Vec::new() });
            }
            continue;
        }
        if want_sec && c == 2.0 {
            sec = Some(val.to_uppercase());
            want_sec = false;
            continue;
        }
        if cur {
            if let Some(e) = ents.last_mut() {
                if c == 10.0 {
                    e.bulge.push(0.0);
                } else if c == 42.0 {
                    let b = js_parse_float(v);
                    if let Some(last) = e.bulge.last_mut().filter(|_| b.is_finite()) {
                        *last = b;
                    }
                }
                e.g.entry(c.to_bits()).or_default().push(v);
            }
        }
    }
    ents
}

/// A text's formatting codes taken out: `\X...;` (a backslash, a letter, up to
/// the next semicolon) and the braces.
fn strip_format(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && c.get(i + 1).is_some_and(|x| x.is_ascii_alphabetic()) {
            if let Some(k) = c[i + 2..].iter().position(|&x| x == ';') {
                i = i + 2 + k + 1;
                continue;
            }
        }
        if c[i] != '{' && c[i] != '}' {
            out.push(c[i]);
        }
        i += 1;
    }
    out
}

/// The JavaScript gives up on an arc whose start angle is so far beyond its
/// end that turning it round a full circle at a time would take longer than
/// this many turns (it would hang, or run for minutes); here the arc is
/// dropped.
const MOST_TURNS: u32 = 10_000_000;

/// `arcPts`. `segs` NaN stands for undefined. `None` is an arc the JavaScript
/// would never finish.
fn arc_pts(cx: f64, cy: f64, r: f64, a0: f64, a1: f64, segs: f64) -> Option<Vec<[f64; 2]>> {
    let mut sweep = a1 - a0;
    let mut turns = 0;
    while sweep <= 0.0 {
        let next = sweep + 360.0;
        turns += 1;
        if next == sweep || turns > MOST_TURNS {
            return None;
        }
        sweep = next;
    }
    let want = if segs.is_nan() || segs == 0.0 { (sweep / 11.25).ceil() } else { segs };
    let n = js_max(6.0, js_min(96.0, want));
    let mut p = Vec::new();
    let mut i = 0.0;
    while i <= n {
        let a = (a0 + sweep * i / n) * std::f64::consts::PI / 180.0;
        p.push([cx + r * js_cos(a), cy + r * js_sin(a)]);
        i += 1.0;
    }
    Some(p)
}

/// `fname.replace(/\.[^.]+$/, "")`.
fn strip_extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(d) if d + 1 < name.len() => &name[..d],
        _ => name,
    }
}

// ---------------------------------------------- JavaScript's own rules ----

/// The characters `String.prototype.trim`, `parseInt` and `parseFloat` treat
/// as blank: WhiteSpace and LineTerminator. Unlike Rust's `trim`, this
/// includes the byte-order mark and excludes U+0085.
fn js_blank(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(js_blank)
}

/// `parseInt(s, 10)`, `None` for NaN.
pub fn js_parse_int(s: &str) -> Option<f64> {
    let s = s.trim_start_matches(js_blank);
    let (neg, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return None;
    }
    let v: f64 = rest[..n].parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `parseFloat(s)`: the longest prefix that is a decimal number (or
/// "Infinity"), NaN when there is none.
pub fn js_parse_float(s: &str) -> f64 {
    let s = s.trim_start_matches(js_blank);
    let b = s.as_bytes();
    let mut i = 0;
    let neg = match b.first() {
        Some(b'-') => {
            i = 1;
            true
        }
        Some(b'+') => {
            i = 1;
            false
        }
        _ => false,
    };
    if s[i..].starts_with("Infinity") {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(i);
    let mut end = i + int;
    let mut frac = 0;
    if b.get(end) == Some(&b'.') {
        frac = digits(end + 1);
        if int + frac > 0 {
            end += 1 + frac;
        }
    }
    if int + frac == 0 {
        return f64::NAN;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let mut k = end + 1;
        if matches!(b.get(k), Some(b'+' | b'-')) {
            k += 1;
        }
        let ed = digits(k);
        if ed > 0 {
            end = k + ed;
        }
    }
    let m: f64 = s[i..end].parse().unwrap_or(f64::NAN);
    if neg {
        -m
    } else {
        m
    }
}

/// `v & 1` for a whole number `v` (JavaScript's `&` takes the number modulo
/// 2^32 first; every double from 2^53 up is even, and Infinity counts as 0).
fn js_int32_low_bit(v: f64) -> bool {
    if !v.is_finite() || v.abs() >= 9007199254740992.0 {
        return false;
    }
    (v as i64) & 1 == 1
}

/// `Math.min` and `Math.max` of two: NaN if either is.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// `x.toFixed(3)` for a finite x from 0 to 1e21: the exact binary value
/// rounded to three places, a tie going up (Rust's own formatting sends a tie
/// to even: 1.0625 is "1.063" here and "1.062" there).
fn js_to_fixed3(x: f64) -> String {
    let exact = format!("{x:.1100}");
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let fb = frac.as_bytes();
    let mut digits: Vec<u8> = int.bytes().chain(fb[..3].iter().copied()).map(|c| c - b'0').collect();
    if fb[3] >= b'5' {
        let mut k = digits.len();
        loop {
            if k == 0 {
                digits.insert(0, 1);
                break;
            }
            k -= 1;
            if digits[k] == 9 {
                digits[k] = 0;
            } else {
                digits[k] += 1;
                break;
            }
        }
    }
    let s: String = digits.iter().map(|d| (d + b'0') as char).collect();
    format!("{}.{}", &s[..s.len() - 3], &s[s.len() - 3..])
}

/// `fmt0` of the app's util.js: `Math.round(v).toLocaleString("en-US")` for
/// v >= 0 — the shortest digits that read back as the number, padded with
/// zeros to its size, grouped in threes with commas.
fn fmt0(v: f64) -> String {
    let r = v.round();
    let e = format!("{r:e}");
    let (m, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: usize = exp.parse().unwrap_or(0);
    let mut d: String = m.chars().filter(char::is_ascii_digit).collect();
    while d.len() < exp + 1 {
        d.push('0');
    }
    let mut out = String::new();
    for (k, c) in d.chars().enumerate() {
        if k > 0 && (d.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// V8's two-argument `Math.hypot` (the app's `dist2d`): it scales by the
/// larger magnitude first, so it is not `sqrt(a*a + b*b)` to the bit. The
/// same function as `sbmm_kernels::geom::hypot`, which this crate cannot use.
fn hypot(a: f64, b: f64) -> f64 {
    let (x, y) = (a.abs(), b.abs());
    let m = if x > y { x } else { y };
    if m == 0.0 {
        return 0.0;
    }
    if m.is_infinite() {
        return f64::INFINITY;
    }
    let (x, y) = (x / m, y / m);
    m * (x * x + y * y).sqrt()
}

// ------------------------------------------------ Math.cos / Math.sin ------
//
// V8's `Math.cos` / `Math.sin` are fdlibm, which is not correctly rounded and
// differs from the platform's in the last bit for about one argument in
// fifty, so an arc's points would not be the app's to the bit through Rust's
// own. This is the port in `sbmm_kernels::design` (proved there against V8),
// copied because this crate does not depend on that one.

#[inline]
fn hi_word(x: f64) -> i32 {
    (x.to_bits() >> 32) as u32 as i32
}

#[allow(clippy::excessive_precision)]
fn k_sin(x: f64, y: f64, iy: i32) -> f64 {
    const S1: f64 = -1.66666666666666324348e-01;
    const S2: f64 = 8.33333333332248946124e-03;
    const S3: f64 = -1.98412698298579493134e-04;
    const S4: f64 = 2.75573137070700676789e-06;
    const S5: f64 = -2.50507602534068634195e-08;
    const S6: f64 = 1.58969099521155010221e-10;
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 {
        return x;
    }
    let z = x * x;
    let v = z * x;
    let r = S2 + z * (S3 + z * (S4 + z * (S5 + z * S6)));
    if iy == 0 {
        x + v * (S1 + z * r)
    } else {
        x - ((z * (0.5 * y - v * r) - y) - v * S1)
    }
}

#[allow(clippy::excessive_precision)]
fn k_cos(x: f64, y: f64) -> f64 {
    const C1: f64 = 4.16666666666666019037e-02;
    const C2: f64 = -1.38888888888741095749e-03;
    const C3: f64 = 2.48015872894767294178e-05;
    const C4: f64 = -2.75573143513906633035e-07;
    const C5: f64 = 2.08757232129817482790e-09;
    const C6: f64 = -1.13596475577881948265e-11;
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 {
        return 1.0;
    }
    let z = x * x;
    let r = z * (C1 + z * (C2 + z * (C3 + z * (C4 + z * (C5 + z * C6)))));
    if ix < 0x3fd3_3333 {
        return 1.0 - (0.5 * z - (z * r - x * y));
    }
    let qx = if ix > 0x3fe9_0000 { 0.28125 } else { f64::from_bits(((ix - 0x0020_0000) as u32 as u64) << 32) };
    let hz = 0.5 * z - qx;
    let a = 1.0 - qx;
    a - (hz - (z * r - x * y))
}

/// fdlibm `__ieee754_rem_pio2` for a finite x: `(n, y0, y1)`.
#[allow(clippy::excessive_precision, clippy::approx_constant)]
fn rem_pio2(x: f64) -> (i32, f64, f64) {
    const INVPIO2: f64 = 6.36619772367581382433e-01;
    const PIO2_1: f64 = 1.57079632673412561417e+00;
    const PIO2_1T: f64 = 6.07710050650619224932e-11;
    const PIO2_2: f64 = 6.07710050630396597660e-11;
    const PIO2_2T: f64 = 2.02226624879595063154e-21;
    const PIO2_3: f64 = 2.02226624871116645580e-21;
    const PIO2_3T: f64 = 8.47842766036889956997e-32;
    const NPIO2_HW: [i32; 32] = [
        0x3FF921FB, 0x400921FB, 0x4012D97C, 0x401921FB, 0x401F6A7A, 0x4022D97C, 0x4025FDBB, 0x402921FB, 0x402C463A, 0x402F6A7A, 0x4031475C, 0x4032D97C, 0x40346B9C, 0x4035FDBB, 0x40378FDB, 0x403921FB, 0x403AB41B,
        0x403C463A, 0x403DD85A, 0x403F6A7A, 0x40407E4C, 0x4041475C, 0x4042106C, 0x4042D97C, 0x4043A28C, 0x40446B9C, 0x404534AC, 0x4045FDBB, 0x4046C6CB, 0x40478FDB, 0x404858EB, 0x404921FB,
    ];
    let hx = hi_word(x);
    let ix = hx & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb {
        return (0, x, 0.0);
    }
    if ix < 0x4002_d97c {
        if hx > 0 {
            let mut z = x - PIO2_1;
            let (y0, y1);
            if ix != 0x3ff9_21fb {
                y0 = z - PIO2_1T;
                y1 = (z - y0) - PIO2_1T;
            } else {
                z -= PIO2_2;
                y0 = z - PIO2_2T;
                y1 = (z - y0) - PIO2_2T;
            }
            return (1, y0, y1);
        }
        let mut z = x + PIO2_1;
        let (y0, y1);
        if ix != 0x3ff9_21fb {
            y0 = z + PIO2_1T;
            y1 = (z - y0) + PIO2_1T;
        } else {
            z += PIO2_2;
            y0 = z + PIO2_2T;
            y1 = (z - y0) + PIO2_2T;
        }
        return (-1, y0, y1);
    }
    if ix <= 0x4139_21fb {
        let t = x.abs();
        let n = (t * INVPIO2 + 0.5) as i32;
        let fnn = n as f64;
        let mut r = t - fnn * PIO2_1;
        let mut w = fnn * PIO2_1T;
        let mut y0;
        if n < 32 && ix != NPIO2_HW[(n - 1) as usize] {
            y0 = r - w;
        } else {
            let j = ix >> 20;
            y0 = r - w;
            let mut i = j - ((hi_word(y0) >> 20) & 0x7ff);
            if i > 16 {
                let t = r;
                w = fnn * PIO2_2;
                r = t - w;
                w = fnn * PIO2_2T - ((t - r) - w);
                y0 = r - w;
                i = j - ((hi_word(y0) >> 20) & 0x7ff);
                if i > 49 {
                    let t = r;
                    w = fnn * PIO2_3;
                    r = t - w;
                    w = fnn * PIO2_3T - ((t - r) - w);
                    y0 = r - w;
                }
            }
        }
        let y1 = (r - y0) - w;
        if hx < 0 {
            return (-n, -y0, -y1);
        }
        return (n, y0, y1);
    }
    if ix >= 0x7ff0_0000 {
        return (0, f64::NAN, f64::NAN);
    }
    // the large arguments: split |x| into three 24-bit pieces
    let low = x.to_bits() as u32;
    let e0 = (ix >> 20) - 1046;
    let mut z = f64::from_bits((((ix - (e0 << 20)) as u32 as u64) << 32) | low as u64);
    let mut tx = [0f64; 3];
    for t in tx.iter_mut().take(2) {
        *t = (z as i32) as f64;
        z = (z - *t) * TWO24;
    }
    tx[2] = z;
    let mut nx = 3usize;
    while tx[nx - 1] == 0.0 {
        nx -= 1;
    }
    let (n, y0, y1) = k_rem_pio2(&tx[..nx], e0);
    if hx < 0 {
        return (-n, -y0, -y1);
    }
    (n, y0, y1)
}

const TWO24: f64 = 16777216.0;
const TWON24: f64 = 5.960_464_477_539_063e-8;

/// `scalbn` by exact powers of two (no subnormal results arise here).
fn scalbn(mut x: f64, mut n: i32) -> f64 {
    while n > 1023 {
        x *= f64::from_bits(0x7fe0_0000_0000_0000);
        n -= 1023;
    }
    while n < -1022 {
        x *= f64::from_bits(0x0010_0000_0000_0000);
        n += 1022;
    }
    x * f64::from_bits(((n + 1023) as u64) << 52)
}

/// 2/pi in 24-bit pieces (fdlibm `two_over_pi`).
const TWO_OVER_PI: [i32; 66] = [
    0xA2F983, 0x6E4E44, 0x1529FC, 0x2757D1, 0xF534DD, 0xC0DB62, 0x95993C, 0x439041, 0xFE5163, 0xABDEBB, 0xC561B7, 0x246E3A, 0x424DD2, 0xE00649, 0x2EEA09, 0xD1921C, 0xFE1DEB, 0x1CB129, 0xA73EE8, 0x8235F5, 0x2EBB44, 0x84E99C,
    0x7026B4, 0x5F7E41, 0x3991D6, 0x398353, 0x39F49C, 0x845F8B, 0xBDF928, 0x3B1FF8, 0x97FFDE, 0x05980F, 0xEF2F11, 0x8B5A0A, 0x6D1F6D, 0x367ECF, 0x27CB09, 0xB74F46, 0x3F669E, 0x5FEA2D, 0x7527BA, 0xC7EBE5, 0xF17B3D, 0x0739F7,
    0x8A5292, 0xEA6BFB, 0x5FB11F, 0x8D5D08, 0x560330, 0x46FC7B, 0x6BABF0, 0xCFBC20, 0x9AF436, 0x1DA9E3, 0x91615E, 0xE61B08, 0x659985, 0x5F14A0, 0x68408D, 0xFFD880, 0x4D7327, 0x310606, 0x1556CA, 0x73A8C9, 0x60E27B, 0xC08C6B,
];

/// fdlibm `__kernel_rem_pio2` at `prec = 2` (double-double result), over the
/// 24-bit pieces of |x| and its exponent offset `e0`.
#[allow(clippy::excessive_precision, clippy::needless_range_loop, clippy::explicit_counter_loop)]
fn k_rem_pio2(x: &[f64], e0: i32) -> (i32, f64, f64) {
    const PIO2: [f64; 8] = [
        1.57079625129699707031e+00,
        7.54978941586159635335e-08,
        5.39030252995776476554e-15,
        3.28200341580791294123e-22,
        1.27065575308067607349e-29,
        1.22933308981111328932e-36,
        2.73370053816464559624e-44,
        2.16741683877804819444e-51,
    ];
    let ipio2 = &TWO_OVER_PI;
    let jk: i32 = 4; // init_jk[2]
    let jp = jk;
    let jx = x.len() as i32 - 1;
    let mut jv = (e0 - 3) / 24;
    if jv < 0 {
        jv = 0;
    }
    let mut q0 = e0 - 24 * (jv + 1);
    let (mut iq, mut f, mut fq, mut q) = ([0i32; 20], [0f64; 20], [0f64; 20], [0f64; 20]);
    let mut j = jv - jx;
    let m = jx + jk;
    for i in 0..=m {
        f[i as usize] = if j < 0 { 0.0 } else { ipio2[j as usize] as f64 };
        j += 1;
    }
    for i in 0..=jk {
        let mut fw = 0.0;
        for j in 0..=jx {
            fw += x[j as usize] * f[(jx + i - j) as usize];
        }
        q[i as usize] = fw;
    }
    let mut jz = jk;
    let (mut z, mut n, mut ih);
    loop {
        let (mut i, mut j) = (0i32, jz);
        z = q[jz as usize];
        while j > 0 {
            let fw = ((TWON24 * z) as i32) as f64;
            iq[i as usize] = (z - TWO24 * fw) as i32;
            z = q[(j - 1) as usize] + fw;
            i += 1;
            j -= 1;
        }
        z = scalbn(z, q0);
        z -= 8.0 * (z * 0.125).floor();
        n = z as i32;
        z -= n as f64;
        ih = 0;
        if q0 > 0 {
            let i = iq[(jz - 1) as usize] >> (24 - q0);
            n += i;
            iq[(jz - 1) as usize] -= i << (24 - q0);
            ih = iq[(jz - 1) as usize] >> (23 - q0);
        } else if q0 == 0 {
            ih = iq[(jz - 1) as usize] >> 23;
        } else if z >= 0.5 {
            ih = 2;
        }
        if ih > 0 {
            n += 1;
            let mut carry = 0;
            for i in 0..jz as usize {
                let j = iq[i];
                if carry == 0 {
                    if j != 0 {
                        carry = 1;
                        iq[i] = 0x1000000 - j;
                    }
                } else {
                    iq[i] = 0xffffff - j;
                }
            }
            if q0 > 0 {
                match q0 {
                    1 => iq[(jz - 1) as usize] &= 0x7fffff,
                    2 => iq[(jz - 1) as usize] &= 0x3fffff,
                    _ => {}
                }
            }
            if ih == 2 {
                z = 1.0 - z;
                if carry != 0 {
                    z -= scalbn(1.0, q0);
                }
            }
        }
        if z == 0.0 {
            let mut jj = 0;
            let mut i = jz - 1;
            while i >= jk {
                jj |= iq[i as usize];
                i -= 1;
            }
            if jj == 0 {
                let mut k = 1;
                while iq[(jk - k) as usize] == 0 {
                    k += 1;
                }
                for i in (jz + 1)..=(jz + k) {
                    f[(jx + i) as usize] = ipio2[(jv + i) as usize] as f64;
                    let mut fw = 0.0;
                    for j in 0..=jx {
                        fw += x[j as usize] * f[(jx + i - j) as usize];
                    }
                    q[i as usize] = fw;
                }
                jz += k;
                continue;
            }
        }
        break;
    }
    if z == 0.0 {
        jz -= 1;
        q0 -= 24;
        while iq[jz as usize] == 0 {
            jz -= 1;
            q0 -= 24;
        }
    } else {
        z = scalbn(z, -q0);
        if z >= TWO24 {
            let fw = ((TWON24 * z) as i32) as f64;
            iq[jz as usize] = (z - TWO24 * fw) as i32;
            jz += 1;
            q0 += 24;
            iq[jz as usize] = fw as i32;
        } else {
            iq[jz as usize] = z as i32;
        }
    }
    let mut fw = scalbn(1.0, q0);
    let mut i = jz;
    while i >= 0 {
        q[i as usize] = fw * iq[i as usize] as f64;
        fw *= TWON24;
        i -= 1;
    }
    let mut i = jz;
    while i >= 0 {
        let mut fw = 0.0;
        let mut k = 0;
        while k <= jp && k <= jz - i {
            fw += PIO2[k as usize] * q[(i + k) as usize];
            k += 1;
        }
        fq[(jz - i) as usize] = fw;
        i -= 1;
    }
    let mut fw = 0.0;
    let mut i = jz;
    while i >= 0 {
        fw += fq[i as usize];
        i -= 1;
    }
    let y0 = if ih == 0 { fw } else { -fw };
    let mut fw = fq[0] - fw;
    for i in 1..=jz {
        fw += fq[i as usize];
    }
    let y1 = if ih == 0 { fw } else { -fw };
    (n & 7, y0, y1)
}

/// V8's `Math.cos` (fdlibm `cos`).
fn js_cos(x: f64) -> f64 {
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb {
        return k_cos(x, 0.0);
    }
    if ix >= 0x7ff0_0000 {
        return f64::NAN;
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => k_cos(y0, y1),
        1 => -k_sin(y0, y1, 1),
        2 => -k_cos(y0, y1),
        _ => k_sin(y0, y1, 1),
    }
}

/// V8's `Math.sin` (fdlibm `sin`).
fn js_sin(x: f64) -> f64 {
    let ix = hi_word(x) & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb {
        return k_sin(x, 0.0, 0);
    }
    if ix >= 0x7ff0_0000 {
        return f64::NAN;
    }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 {
        0 => k_sin(y0, y1, 1),
        1 => k_cos(y0, y1),
        2 => -k_sin(y0, y1, 1),
        _ => -k_cos(y0, y1),
    }
}
