//! Reading a table of points from a CSV file: what the current app's "Add
//! dataset" dialog computes from a dropped CSV, without the dialog.
//!
//! This is a port of `js/datasets.js` (`parseCSV`, `importCSV`,
//! `guessColumns`, `detectCRS`, `median`, `rowsToPoints`, `guessDepthField`
//! and the defaults the dialog opens with) and of `js/proj.js` (`SBMM.toLL`,
//! `SBMM.fromLL`, `SBMM.parseCoord`). The JavaScript is the reference, corners
//! included, and `tests/csvin.rs` holds the two to the same answer value by
//! value. What the JavaScript does, and so what this does:
//!
//! * the delimiter is the comma and nothing else: a semicolon or tab file
//!   reads as one column, and the dialog then has no coordinates to offer;
//! * the header row is the first row that is not blank; a blank header cell
//!   is named `col<n>` (the app draws `n` at random, this takes the column's
//!   position, which is the one deliberate difference);
//! * the easting and northing columns are found by name, and by magnitude
//!   when a name is missing; the id column by name, else the first column
//!   with no numbers in it;
//! * State Plane feet or latitude/longitude is decided from the numbers, and
//!   for latitude/longitude either column order is accepted;
//! * there is no elevation column and no degrees-minutes-seconds reading:
//!   elevation and depth stay attributes like any other column, and the depth
//!   attribute (for the 3D stick) is found afterwards by its name.
//!
//! Strings are compared with the JavaScript's own whitespace set (its `trim`,
//! `\s`, `parseFloat` and `Number` all share one, which is not Rust's) and
//! numbers are read with `parseFloat` / `Number`'s own grammar.

/// The site's affine from State Plane feet to WGS84 degrees, the six
/// coefficients of `data/affine.json` exactly as `js/proj.js` holds them:
/// `lon = lon[0]*x + lon[1]*y + lon[2]`, `lat = lat[0]*x + lat[1]*y + lat[2]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub lon: [f64; 3],
    pub lat: [f64; 3],
}

impl Affine {
    /// `data/affine.json` as shipped (±1 ft over the site).
    pub fn site() -> Affine {
        Affine {
            lon: [3.5188424862220665e-06, -2.5714242642962612e-08, -145.0347945912267],
            lat: [2.0064627311761502e-08, 2.7457258664091595e-06, 33.0328138127181],
        }
    }

    /// `SBMM.toLL(x, y)`: State Plane feet to `(lon, lat)`.
    pub fn to_ll(&self, x: f64, y: f64) -> (f64, f64) {
        let a = self;
        (a.lon[0] * x + a.lon[1] * y + a.lon[2], a.lat[0] * x + a.lat[1] * y + a.lat[2])
    }

    /// `SBMM.fromLL(lon, lat)`: the affine solved back to State Plane feet,
    /// in the JavaScript's own order of operations so the bits agree.
    pub fn from_ll(&self, lon: f64, lat: f64) -> (f64, f64) {
        let (a, b, c) = (self.lon[0], self.lon[1], self.lon[2]);
        let (d, e, f) = (self.lat[0], self.lat[1], self.lat[2]);
        let det = a * e - b * d;
        let u = lon - c;
        let v = lat - f;
        ((e * u - b * v) / det, (a * v - d * u) / det)
    }
}

/// What turns degrees into feet for a table that gives them: the plane itself
/// ([`Zone`]), or the fit the current app uses ([`Affine`]), to be compared with it.
pub trait Degrees {
    fn plane(&self, lon: f64, lat: f64) -> (f64, f64);
}
impl Degrees for Affine {
    fn plane(&self, lon: f64, lat: f64) -> (f64, f64) {
        self.from_ll(lon, lat)
    }
}
/// State Plane zone 2, exactly.
pub struct Zone;
impl Degrees for Zone {
    fn plane(&self, lon: f64, lat: f64) -> (f64, f64) {
        let p = crate::plane::from_lonlat(lon, lat);
        (p[0], p[1])
    }
}

/// The JavaScript's whitespace: what its `trim`, `\s`, `parseFloat` and
/// `Number` all skip. Not Rust's: it has U+FEFF and lacks U+0085.
pub fn js_space(c: char) -> bool {
    matches!(c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}'
        | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}'
        | '\u{3000}' | '\u{feff}')
}

/// `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// The longest prefix of `s` that is a decimal literal (sign, digits, one
/// point, an exponent) or a signed `Infinity`, as a byte length; 0 if none.
fn decimal_prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if s[i..].starts_with("Infinity") {
        return i + 8;
    }
    let d0 = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i > d0;
    if i < b.len() && b[i] == b'.' {
        let f0 = i + 1;
        let mut j = f0;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if digits || j > f0 {
            digits = true;
            i = j;
        }
    }
    if !digits {
        return 0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e0 = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e0 {
            i = j;
        }
    }
    i
}

/// A decimal literal already checked by `decimal_prefix`, as a number.
fn decimal_value(lit: &str) -> f64 {
    match lit {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => lit.parse::<f64>().unwrap_or(f64::NAN),
    }
}

/// `parseFloat(s)`: leading whitespace skipped, then the longest decimal
/// prefix; NaN when there is none (`"12 ft"` is 12, `"ft"` is NaN).
pub fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(js_space);
    let n = decimal_prefix(t);
    if n == 0 {
        return f64::NAN;
    }
    decimal_value(&t[..n])
}

/// `Number(s)` for a string: the whole trimmed string must be a number; an
/// empty one is 0; `0x`, `0o` and `0b` integers are read too.
pub fn js_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let radix = |p: &str, r: u32| -> Option<f64> {
        let body = t.strip_prefix(p).or_else(|| t.strip_prefix(&p.to_ascii_uppercase()))?;
        if body.is_empty() || !body.chars().all(|c| c.is_digit(r)) {
            return Some(f64::NAN);
        }
        // exact to 128 bits; past that the value is accumulated in f64
        match u128::from_str_radix(body, r) {
            Ok(v) => Some(v as f64),
            Err(_) => Some(body.chars().fold(0.0, |a, c| a * r as f64 + c.to_digit(r).unwrap_or(0) as f64)),
        }
    };
    if let Some(v) = radix("0x", 16).or_else(|| radix("0o", 8)).or_else(|| radix("0b", 2)) {
        return v;
    }
    let n = decimal_prefix(t);
    if n != t.len() {
        return f64::NAN;
    }
    decimal_value(t)
}

/// `+x.toFixed(2)`: the number rounded to the cent as the JavaScript rounds
/// it (on the exact binary value, a tie going away from zero) and read back.
/// Not finite or 1e21 and over, it is returned as it is; minus zero becomes
/// zero, but a small negative number rounds to minus zero, as there.
pub fn to_fixed2(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 1e21 {
        return x;
    }
    if x == 0.0 {
        return 0.0;
    }
    let m = x.abs();
    // a tie is a value whose exact decimal ends in the third place with a 5,
    // i.e. an odd multiple of an eighth; Rust breaks it to even, the
    // JavaScript upwards
    let t = format!("{m:.3}");
    let tie = (t.ends_with("125") || t.ends_with("375") || t.ends_with("625") || t.ends_with("875"))
        && t.parse::<f64>().map(|v| v == m).unwrap_or(false);
    let s = if tie { cent_up(&t[..t.len() - 1]) } else { format!("{m:.2}") };
    let v: f64 = s.parse().unwrap_or(m);
    if x < 0.0 {
        -v
    } else {
        v
    }
}

/// A decimal string with two places, one cent larger.
fn cent_up(s: &str) -> String {
    let mut d: Vec<u8> = s.bytes().collect();
    let mut i = d.len();
    loop {
        if i == 0 {
            d.insert(0, b'1');
            break;
        }
        i -= 1;
        if d[i] == b'.' {
            continue;
        }
        if d[i] == b'9' {
            d[i] = b'0';
        } else {
            d[i] += 1;
            break;
        }
    }
    String::from_utf8(d).unwrap_or_default()
}

/// `parseCSV(text)`: rows of fields. A leading byte-order mark is dropped,
/// a field may be quoted (with commas, line breaks and doubled quotes in it),
/// every carriage return outside quotes is dropped, and rows that are empty
/// or all whitespace are left out. A quote opens anywhere in a field, not only
/// at its start, and an unclosed quote runs to the end of the text.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let s = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if q {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    cur.push('"');
                    it.next();
                } else {
                    q = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut cur));
        } else if c == '\n' {
            row.push(std::mem::take(&mut cur));
            rows.push(std::mem::take(&mut row));
        } else if c == '\r' {
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        rows.push(row);
    }
    rows.retain(|r| !r.is_empty() && r.iter().any(|v| !js_trim(v).is_empty()));
    rows
}

/// A CSV read into a header and data rows. Rows keep their own length: a
/// short row has no value in its missing columns, a long row's extra fields
/// are never read.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// The refusal `importCSV` toasts for a file without a header and one row.
pub const NO_ROWS: &str = "that CSV has no data rows";
/// The refusal the dialog's "Add to map" toasts when no row has coordinates.
pub const NOTHING_TO_ADD: &str = "nothing to add — pick the Easting and Northing columns";

/// `importCSV(text)` up to the dialog: the first row is the header (each
/// name trimmed; a blank one becomes `col<position>`), the rest are the data.
pub fn parse(text: &str) -> Result<Table, String> {
    let mut rows = parse_csv(text);
    if rows.len() < 2 {
        return Err(NO_ROWS.to_string());
    }
    let header = rows
        .remove(0)
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let t = js_trim(h);
            if t.is_empty() {
                format!("col{i}")
            } else {
                t.to_string()
            }
        })
        .collect();
    Ok(Table { header, rows })
}

/// The dialog's default dataset name: the file name less its extension.
pub fn default_name(fname: Option<&str>) -> String {
    let f = match fname {
        Some(f) if !f.is_empty() => f,
        _ => "dataset",
    };
    // /\.[^.]+$/ : a dot and at least one non-dot character to the end
    match f.rfind('.') {
        Some(i) if i + 1 < f.len() => f[..i].to_string(),
        _ => f.to_string(),
    }
}

const EAST: &[&str] = &["easting", "east", "e", "x", "spx", "sp_x", "spx_ft", "sp_x_ft", "xft", "x_ft", "lon", "long", "longitude"];
const NORTH: &[&str] = &["northing", "north", "n", "y", "spy", "sp_y", "spy_ft", "sp_y_ft", "yft", "y_ft", "lat", "latitude"];
const ID: &[&str] = &[
    "id", "locid", "loc_id", "location", "name", "well", "wellid", "well_id", "boring", "boringid", "boring_id",
    "station", "point", "sample", "label",
];

/// `EAST_RE` / `NORTH_RE` / `ID_RE`: the whole name, ASCII letters in either case.
fn named(h: &str, set: &[&str]) -> bool {
    let l = h.to_ascii_lowercase();
    set.contains(&l.as_str())
}

/// What `guessColumns` answers: a column for the easting, the northing and
/// the id, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guess {
    pub x: Option<usize>,
    pub y: Option<usize>,
    pub id: Option<usize>,
}

fn cell(r: &[String], i: Option<usize>) -> Option<&str> {
    i.and_then(|i| r.get(i)).map(|s| s.as_str())
}

fn float_at(r: &[String], i: Option<usize>) -> f64 {
    cell(r, i).map(js_parse_float).unwrap_or(f64::NAN)
}

/// The middle value as the JavaScript sorts (ascending, a stable sort, two
/// infinities of one sign counted equal): the upper middle of an even count.
fn mid(mut v: Vec<f64>) -> f64 {
    v.retain(|x| !x.is_nan());
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v[v.len() >> 1]
}

/// `guessColumns(hdr, rows)`. Names decide first. When the easting or the
/// northing is not named, columns with numbers in the first 40 rows are
/// ranked by the size of their middle value: two over 100,000 are State
/// Plane (the larger the easting), else a pair between 1 and 180 is
/// longitude (over 90) and latitude. Only the missing one is filled, so a
/// named easting and a magnitude-found northing can be the same column, as
/// in the app. The id is the first named one, else the first column (not the
/// easting or northing) with no number in its first 40 rows.
pub fn guess(t: &Table) -> Guess {
    let rows = &t.rows;
    let norm: Vec<&str> = t.header.iter().map(|h| js_trim(h)).collect();
    let mut xi = norm.iter().position(|h| named(h, EAST));
    let mut yi = norm.iter().position(|h| named(h, NORTH));
    let nums = |i: usize| -> Vec<f64> {
        rows.iter().take(40).map(|r| float_at(r, Some(i))).filter(|v| !v.is_nan()).collect()
    };
    if xi.is_none() || yi.is_none() {
        let need = 2usize.max(rows.len().min(5));
        let mut cand: Vec<(usize, f64)> = Vec::new();
        for i in 0..norm.len() {
            let v = nums(i);
            if v.len() >= need {
                cand.push((i, mid(v).abs()));
            }
        }
        let mut sp: Vec<(usize, f64)> = cand.iter().copied().filter(|c| c.1 > 1e5).collect();
        if sp.len() >= 2 {
            sp.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            xi = xi.or(Some(sp[0].0));
            yi = yi.or(Some(sp[1].0));
        } else {
            let ll: Vec<(usize, f64)> = cand.iter().copied().filter(|c| c.1 > 1.0 && c.1 < 180.0).collect();
            if ll.len() >= 2 {
                let lon = ll.iter().find(|c| c.1 > 90.0);
                let lat = ll.iter().find(|c| c.1 <= 90.0);
                if let (Some(lon), Some(lat)) = (lon, lat) {
                    xi = xi.or(Some(lon.0));
                    yi = yi.or(Some(lat.0));
                }
            }
        }
    }
    let mut ii = norm.iter().position(|h| named(h, ID));
    if ii.is_none() {
        ii = (0..norm.len()).find(|&i| Some(i) != xi && Some(i) != yi && nums(i).is_empty());
    }
    Guess { x: xi, y: yi, id: ii }
}

/// How the dialog's Coordinates box is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrsChoice {
    /// "detect automatically" (the default): `detect_crs`.
    Auto,
    StatePlane,
    LonLat,
}

/// What the coordinates were read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crs {
    StatePlane,
    LonLat,
}

/// `detectCRS(xs, ys)`: a middle value over 100,000 is State Plane; both
/// within ±180 / ±90 are degrees; anything else (no numbers at all
/// included) is State Plane.
pub fn detect_crs(xs: &[f64], ys: &[f64]) -> Crs {
    let ax = mid(xs.to_vec()).abs();
    let ay = mid(ys.to_vec()).abs();
    if ax > 1e5 || ay > 1e5 {
        return Crs::StatePlane;
    }
    if ax <= 180.0 && ay <= 90.0 {
        return Crs::LonLat;
    }
    Crs::StatePlane
}

/// The dialog's choices when "Add to map" is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub x: usize,
    pub y: usize,
    pub id: Option<usize>,
    pub crs: CrsChoice,
}

impl Mapping {
    /// The dialog as it opens: the guess pre-selected. The easting and
    /// northing boxes have no "none", so a column the guess did not find
    /// shows the first column (a `<select>` with nothing selected selects its
    /// first option); the id box shows "none".
    pub fn from_guess(g: &Guess) -> Mapping {
        Mapping { x: g.x.unwrap_or(0), y: g.y.unwrap_or(0), id: g.id, crs: CrsChoice::Auto }
    }
}

/// An attribute value: a number where the field is written as one (only the
/// characters `-+0-9.eE`, and `Number` reads it), else the trimmed text.
#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
    Num(f64),
    Text(String),
}

/// One imported point: its id, State Plane feet rounded to the cent, and the
/// other columns that had a value, in the order a JavaScript object keeps
/// its keys (names that are array indices first, ascending, then the rest as
/// first seen; a repeated column name keeps its first place and its last
/// value; a column called `__proto__` is lost).
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub attrs: Vec<(String, Attr)>,
}

/// What "Add to map" makes, with what the dialog's preview said about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub points: Vec<Point>,
    /// Data rows (0 = the first after the header) with no number in the
    /// easting or northing column. The app counts them: "N rows skipped —
    /// no usable coordinates".
    pub skipped: Vec<usize>,
    pub crs: Crs,
    /// The dataset's `idField`: the id column's name, else "ID".
    pub id_field: String,
    /// The dataset's `depthField` (`guessDepthField`): the attribute the 3D
    /// stick reads, found by its name.
    pub depth_field: Option<String>,
    /// Points inside the site window (the preview's "N of M land inside").
    pub in_site: usize,
    /// Ids that occur more than once, in the order each was first repeated.
    pub duplicates: Vec<String>,
}

/// A JavaScript array index: a canonical decimal integer below 2^32 - 1.
fn array_index(k: &str) -> Option<u64> {
    if k.is_empty() || k.len() > 10 || !k.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if k.len() > 1 && k.starts_with('0') {
        return None;
    }
    let v: u64 = k.parse().ok()?;
    if v < 4_294_967_295 {
        Some(v)
    } else {
        None
    }
}

/// `a[key] = value` on a plain JavaScript object.
fn js_set(a: &mut Vec<(String, Attr)>, key: &str, v: Attr) {
    if key == "__proto__" {
        return; // setting the prototype to a number or a string does nothing
    }
    if let Some(e) = a.iter_mut().find(|e| e.0 == key) {
        e.1 = v;
        return;
    }
    a.push((key.to_string(), v));
}

/// The keys in the order a JavaScript object enumerates them.
fn js_key_order(a: &mut Vec<(String, Attr)>) {
    a.sort_by_key(|e| match array_index(&e.0) {
        Some(n) => (0u8, n),
        None => (1u8, 0),
    });
}

fn attr_of(v: &str) -> Attr {
    let n = js_number(v);
    if !n.is_nan() && v.bytes().all(|b| matches!(b, b'-' | b'+' | b'0'..=b'9' | b'.' | b'e' | b'E')) {
        Attr::Num(n)
    } else {
        Attr::Text(v.to_string())
    }
}

/// `DEPTH_RE` and the `screen|water|elev` exclusion of `guessDepthField`.
fn depth_name(k: &str) -> bool {
    let l: Vec<char> = k.chars().map(|c| c.to_ascii_lowercase()).collect();
    let low: String = l.iter().collect();
    if low.contains("screen") || low.contains("water") || low.contains("elev") {
        return false;
    }
    let letter = |c: char| c.is_ascii_alphabetic();
    let lit = |p: usize, w: &str| -> Option<usize> {
        let w: Vec<char> = w.chars().collect();
        if l.len() >= p + w.len() && l[p..p + w.len()] == w[..] {
            Some(p + w.len())
        } else {
            None
        }
    };
    let spaced = |p: usize, first: &str| -> Option<usize> {
        let mut q = lit(p, first)?;
        while q < l.len() && js_space(l[q]) {
            q += 1;
        }
        lit(q, "depth")
    };
    for p in 0..l.len() {
        if p > 0 && letter(l[p - 1]) {
            continue;
        }
        let end = spaced(p, "total")
            .or_else(|| lit(p, "td"))
            .or_else(|| lit(p, "depth"))
            .or_else(|| spaced(p, "bottom"))
            .or_else(|| spaced(p, "boring"));
        if let Some(e) = end {
            if e == l.len() || !letter(l[e]) {
                return true;
            }
        }
    }
    false
}

/// `guessDepthField(points)`: the first attribute name, among those of the
/// first 50 points in the order first met, that reads as a depth.
pub fn guess_depth_field(points: &[Point]) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for p in points.iter().take(50) {
        for (k, _) in &p.attrs {
            if !seen.contains(&k.as_str()) {
                seen.push(k);
            }
        }
    }
    seen.into_iter().find(|k| depth_name(k)).map(str::to_string)
}

/// The dialog's "Add to map" (`preview` + `rowsToPoints`, then what `add`
/// derives). A row without a number in the easting or northing column is
/// skipped. Degrees are taken in either order (the one over 90 is the
/// longitude) and converted with `a`; State Plane feet given northing first
/// are swapped. A row with no id is named `pt <n>`, n counting the points
/// kept so far. Refuses, with the app's words, when no row has coordinates.
pub fn import(t: &Table, m: &Mapping, a: &dyn Degrees) -> Result<Imported, String> {
    let (xi, yi) = (Some(m.x), Some(m.y));
    let crs = match m.crs {
        CrsChoice::StatePlane => Crs::StatePlane,
        CrsChoice::LonLat => Crs::LonLat,
        CrsChoice::Auto => {
            let xs: Vec<f64> = t.rows.iter().map(|r| float_at(r, xi)).collect();
            let ys: Vec<f64> = t.rows.iter().map(|r| float_at(r, yi)).collect();
            detect_crs(&xs, &ys)
        }
    };
    let mut points: Vec<Point> = Vec::new();
    let mut skipped = Vec::new();
    for (ri, r) in t.rows.iter().enumerate() {
        let (mut x, mut y) = (float_at(r, xi), float_at(r, yi));
        if x.is_nan() || y.is_nan() {
            skipped.push(ri);
            continue;
        }
        match crs {
            Crs::LonLat => {
                let (lon, lat) = if x.abs() > 90.0 { (x, y) } else { (y, x) };
                let p = a.plane(lon, lat);
                x = p.0;
                y = p.1;
            }
            Crs::StatePlane => {
                if x < y {
                    std::mem::swap(&mut x, &mut y);
                }
            }
        }
        let mut attrs = Vec::new();
        for (i, h) in t.header.iter().enumerate() {
            if i == m.x || i == m.y || Some(i) == m.id {
                continue;
            }
            let v = js_trim(r.get(i).map(|s| s.as_str()).unwrap_or(""));
            if v.is_empty() {
                continue;
            }
            js_set(&mut attrs, h, attr_of(v));
        }
        js_key_order(&mut attrs);
        let n = points.len() + 1;
        let id = match m.id {
            Some(_) => {
                let v = js_trim(cell(r, m.id).unwrap_or(""));
                if v.is_empty() {
                    format!("pt {n}")
                } else {
                    v.to_string()
                }
            }
            None => format!("pt {n}"),
        };
        points.push(Point { id, x: to_fixed2(x), y: to_fixed2(y), attrs });
    }
    if points.is_empty() {
        return Err(NOTHING_TO_ADD.to_string());
    }
    let in_site = points
        .iter()
        .filter(|p| p.x > 6.3e6 && p.x < 6.4e6 && p.y > 2.09e6 && p.y < 2.17e6)
        .count();
    let mut seen = std::collections::HashSet::new();
    let mut duplicates: Vec<String> = Vec::new();
    for p in &points {
        if !seen.insert(p.id.as_str()) && !duplicates.contains(&p.id) {
            duplicates.push(p.id.clone());
        }
    }
    let id_field = match m.id {
        Some(i) => t.header[i].clone(),
        None => "ID".to_string(),
    };
    let depth_field = guess_depth_field(&points);
    Ok(Imported { points, skipped, crs, id_field, depth_field, in_site, duplicates })
}

/// `SBMM.parseCoord(s)`, the "go to" box: two numbers separated by spaces,
/// commas or semicolons, read as `lat, lon` or `lon, lat` (one of them
/// beyond ±90) or as State Plane `E, N` / `N, E` (both over 100,000; the one
/// over 6,000,000 is the easting). Returns State Plane `(x, y)`. As in the
/// app a leading or trailing separator reads as a 0, and there is no
/// degrees-minutes-seconds reading.
pub fn parse_coord(s: &str, a: &dyn Degrees) -> Option<(f64, f64)> {
    let t = js_trim(s);
    let sep = |c: char| js_space(c) || c == ',' || c == ';';
    let mut m: Vec<f64> = Vec::new();
    let mut tok = String::new();
    let mut in_sep = false;
    for c in t.chars() {
        if sep(c) {
            if !in_sep {
                m.push(js_number(&tok));
                tok.clear();
            }
            in_sep = true;
        } else {
            in_sep = false;
            tok.push(c);
        }
    }
    m.push(js_number(&tok));
    m.retain(|v| !v.is_nan());
    if m.len() < 2 {
        return None;
    }
    let (a0, b0) = (m[0], m[1]);
    if a0.abs() <= 90.0 && b0.abs() <= 180.0 && b0.abs() > 90.0 {
        return Some(a.plane(b0, a0));
    }
    if b0.abs() <= 90.0 && a0.abs() <= 180.0 && a0.abs() > 90.0 {
        return Some(a.plane(a0, b0));
    }
    if a0 > 1e5 && b0 > 1e5 {
        return Some(if a0 > 6e6 { (a0, b0) } else { (b0, a0) });
    }
    None
}
