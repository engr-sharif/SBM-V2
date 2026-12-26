//! The catalog: every layer the app can draw, declared once.
//!
//! A layer is DECLARED here and nowhere else: what it is called, which group
//! of the layer tree it sits in, whether it starts on, where its geometry is
//! in the pack, and how each of its classes is drawn. The map view, the 3D
//! view, the legend, the pick and the layer tree all read this one
//! declaration; there is no second place to keep in step.
//!
//! It travels in the pack as JSON under the key `catalog`. Colours are written
//! `#RRGGBB` or `#RRGGBBAA`; sizes and widths are screen pixels.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Catalog {
    /// The layer tree's groups, in order.
    pub groups: Vec<Group>,
    /// Layers, in the order they are listed within their group. Later layers
    /// draw over earlier ones.
    pub layers: Vec<LayerDecl>,
    /// Designs that each come as ONE file, a chunk of its own (`d/…`) that is
    /// not read until a row of it is switched on. Their layers are declared
    /// here so that the rows are there before the file is; one design is in use
    /// at a time, the first of them to begin with, and its layers stand at the
    /// end of their group (`capdesign.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designs: Vec<DesignDecl>,
}

/// A design the pack carries: what it is called, and its layers as its file makes them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DesignDecl {
    /// Pack key of the file (`"d/cap_r8"`).
    pub chunk: String,
    pub rev: String,
    pub date: String,
    pub title: String,
    pub layers: Vec<LayerDecl>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LayerDecl {
    /// `"<group>/<name>"`, e.g. `"framework/dus"`. Stable: sessions name layers by it.
    pub id: String,
    pub group: String,
    /// A sub-heading within the group (`"Storm drainage"`), if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    pub label: String,
    /// On when the app is first opened.
    #[serde(default)]
    pub on: bool,
    /// Pack key of the geometry (an `SBV1` vector chunk), e.g. `"v/dus"`.
    pub chunk: String,
    /// Pack key of the attributes: a JSON array with one object per feature, in
    /// the chunk's feature order. Read only when a feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub props: Option<String>,
    /// How each class of feature is drawn; a feature's `class` indexes this.
    pub classes: Vec<Class>,
    /// A picture laid on the ground under the layer's geometry: a drawing
    /// sheet, registered. The geometry is then what the picture is OF (its
    /// footprint), so the layer is found, named and picked like any other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// Pack key of a surface that lies UNDER the ground (`"g/surf_waste_bottom"`,
    /// as `sbmm_core::surface` has one): the layer's `values` are then how thick
    /// what lies over it is, and the surface wears their colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    /// Numbers on a grid over the ground (the area that drains through each
    /// cell): the engine colours them by their scale and reads them back at a
    /// point. Like a picture, it lies under the layer's geometry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Values>,
    /// Pack key of a table of trees (`"t/trees"`): the layer is those trees,
    /// standing on the ground. It has no geometry of its own (`chunk` is empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trees: Option<String>,
    /// Pack key of things built that stand on the ground: a mesh of them
    /// (`"s/buildings"`), or where each stands (`"s/fences"`, `"s/poles"`). The
    /// layer is those. It too has no geometry of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solids: Option<String>,
    /// The key of the design (`"d/cap_r8"`) whose surface this layer is: a
    /// see-through sheet at its own heights over the ground. No geometry of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The layer's lines lie at elevations of their own and not on the ground
    /// (a cap's contours, which are up on the cap). The colour is the one they
    /// take where they cross a design's surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// A key prefix (`"l/"`): the feature named N has a boring log — what was
    /// logged down the hole — in the pack chunk `<prefix>N`, where it has one.
    /// Read only when the feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<String>,
    /// Pack key of a table of laboratory results (`"m/holes"`, `"m/samples"`)
    /// in which the layer's features are looked up by name, where they are in
    /// it. Read only when a feature is asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metals: Option<String>,
    /// Pack key of the holes that stand in the ground as columns
    /// (`"c/columns"`): the layer's features that have a depth are among them,
    /// each named there by its place in this layer. One chunk for every such
    /// layer; a layer's columns are drawn while the layer is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<String>,
    /// Pack key of a table the layer's features are the rows of, in order
    /// (`"g/tem"`: for each sounding, the model that was measured there).
    /// Read only when a feature is asked about, or an analysis starts from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The layer has nothing of its own in the pack: what it shows is worked
    /// out when it is switched on, by the analysis of this name (`"tem"`: a
    /// slice through the model interpolated from the soundings), and handed to
    /// the engine as a grid of values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked: Option<String>,
    /// How strongly the layer is drawn when the app is first opened, where
    /// that is not fully (a sheet over a photograph).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// Drawn only while a screen pixel at the target is at most this many feet
    /// (a dense layer that is noise from far away).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_ft_per_px: Option<f64>,
    /// Names are drawn only while a screen pixel at the target is at most this
    /// many feet: a hundred well ids mean nothing from across the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_max_ft_per_px: Option<f64>,
    /// Which names give way to which: the greater is kept.
    #[serde(default)]
    pub label_priority: f32,
    /// Where the data came from, for the layer's information card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
}

/// A picture that lies on the ground: where it is in the pack, and where on
/// the ground. It is north up — a sheet drafted on a turned grid was turned
/// back when it was registered — and its first row is its north edge.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Picture {
    /// Pack key of the image (`"i/sheet_c103"`): a PNG, transparent where the picture has nothing.
    pub chunk: String,
    /// `[x0, y0, x1, y1]`, world feet: the outer edges of its corner pixels.
    pub rect: [f64; 4],
    /// Its size in pixels.
    pub size: [u32; 2],
}

/// Numbers on a grid that lies on the ground, north up like a picture.
///
/// A cell holds a STEP, a byte: 0 is "no value here", and 1..=255 run from the
/// scale's low end to its high end — evenly in the value, or evenly in its
/// logarithm. So a value is kept to a 254th of the scale's span (on a log
/// scale of four decades, within 2 %), which is what a colour can show and a
/// reading at the pointer can honestly say; a number someone will quote
/// belongs on a feature's own row. The grid travels as `[b"SBR1", w, h]` and
/// the steps deflated, the north row first.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Values {
    /// Pack key of the grid (`"r/accum"`).
    pub chunk: String,
    /// `[x0, y0, x1, y1]`, world feet: the outer edges of its corner cells.
    pub rect: [f64; 4],
    /// Its size in cells.
    pub size: [u32; 2],
    /// The two ends of the scale, in the unit.
    pub lo: f64,
    pub hi: f64,
    /// Steps are even in the value's logarithm (`lo` is then above zero).
    #[serde(default)]
    pub log: bool,
    /// What a value is, after the number (`"ac upstream"`).
    pub unit: String,
    /// The colour along the scale, ascending by value; between two stops it
    /// runs evenly along the scale (so along the logarithm on a log scale).
    pub stops: Vec<Stop>,
    /// When the grid is KINDS of thing rather than amounts (land cover): what
    /// each kind is called. Step k is then the kind `names[k - 1]`, drawn in
    /// `stops[k - 1]`'s colour; nothing lies between two kinds, so the scale
    /// (`lo` 1, `hi` the number of kinds) is only their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Seen from far off, a cell stands for the LEAST of the cells it covers,
    /// not the greatest: for a grid whose low values are what matters (the
    /// height above a rim's low point, where the water gets out).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub least: bool,
}

/// A value and the colour there (`#RRGGBB` or `#RRGGBBAA`: how strongly it is laid on the ground).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stop {
    pub at: f64,
    pub color: String,
}

/// The four bytes a grid of values begins with.
pub const VALUES_MAGIC: &[u8; 4] = b"SBR1";

impl Values {
    /// How far along the scale a value is, 0 at `lo` to 1 at `hi`, held to the ends.
    pub fn along(&self, v: f64) -> f64 {
        let t = if self.log { (v.max(self.lo) / self.lo).ln() / (self.hi / self.lo).ln() } else { (v - self.lo) / (self.hi - self.lo) };
        if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
    }
    /// What a builder — or a page handing over an analysis's answer — must get
    /// right, whatever key the grid travels under.
    pub fn check(&self) -> Result<(), &'static str> {
        let ordered = self.stops.windows(2).all(|w| w[1].at >= w[0].at) && self.stops.iter().all(|s| colour(&s.color).is_some());
        if !(self.rect[2] > self.rect[0] && self.rect[3] > self.rect[1]) || self.size.contains(&0) || !(self.hi > self.lo) || (self.log && !(self.lo > 0.0)) || self.stops.len() < 2 || !ordered {
            return Err("its values have no extent, no size, no scale, or no colours along it");
        }
        if self.kinds() && (self.names.len() != self.stops.len() || self.names.len() > 255 || self.log) {
            return Err("its kinds are not a name and a colour each");
        }
        Ok(())
    }
    /// The grid at half the size, by the rule that suits what it holds: the
    /// kind most of the four cells are, or the least of them, or the greatest.
    pub fn smaller(&self, steps: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
        if self.kinds() {
            Values::halve_kinds(steps, w, h)
        } else if self.least {
            Values::halve_by(steps, w, h, |m, s| s != 0 && (m == 0 || s < m))
        } else {
            Values::halve(steps, w, h)
        }
    }
    /// A grid kept as numbers (an analysis's answer, not steps), read at a
    /// point of the ground: between the four cell middles round it, evenly —
    /// what the colours on the view are — or, where one of the four holds
    /// nothing, the cell the point is in. None outside the grid or on a cell
    /// that holds nothing. (Kinds are never blended.)
    pub fn read(&self, data: &[f32], x: f64, y: f64) -> Option<f64> {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        let (u, v) = ((x - self.rect[0]) / (self.rect[2] - self.rect[0]) * w as f64, (self.rect[3] - y) / (self.rect[3] - self.rect[1]) * h as f64);
        if !(0.0..w as f64).contains(&u) || !(0.0..h as f64).contains(&v) || data.len() != w * h {
            return None;
        }
        let own = data[v as usize * w + u as usize] as f64;
        if own.is_nan() {
            return None;
        }
        let (fu, fv) = ((u - 0.5).max(0.0), (v - 0.5).max(0.0));
        let (i0, j0) = ((fu as usize).min(w - 1), (fv as usize).min(h - 1));
        let (i1, j1) = ((i0 + 1).min(w - 1), (j0 + 1).min(h - 1));
        let (a, b, c, d) = (data[j0 * w + i0] as f64, data[j0 * w + i1] as f64, data[j1 * w + i0] as f64, data[j1 * w + i1] as f64);
        if self.kinds() || a.is_nan() || b.is_nan() || c.is_nan() || d.is_nan() {
            return Some(own);
        }
        let (tu, tv) = (fu - i0 as f64, fv - j0 as f64);
        Some((a * (1.0 - tu) + b * tu) * (1.0 - tv) + (c * (1.0 - tu) + d * tu) * tv)
    }
    /// Is the grid kinds of thing, not amounts?
    pub fn kinds(&self) -> bool {
        !self.names.is_empty()
    }
    /// What the kind at a step is called; none for an amount, for nothing, or past the last kind.
    pub fn name_of(&self, step: u8) -> Option<&str> {
        self.names.get((step as usize).checked_sub(1)?).map(String::as_str)
    }
    /// The step a value is kept as; a value that is not a number, or not above zero on a log scale, is none.
    /// A kind is its own step.
    pub fn step_of(&self, v: f64) -> u8 {
        if v.is_nan() || (self.log && v <= 0.0) {
            return 0;
        }
        if self.kinds() {
            return if v >= 1.0 && v <= self.names.len() as f64 { v as u8 } else { 0 };
        }
        1 + (self.along(v) * 254.0).round() as u8
    }
    /// The value a step stands for (the middle of what was rounded to it); none for step 0.
    pub fn value_of(&self, step: u8) -> Option<f64> {
        if self.kinds() {
            return self.name_of(step).map(|_| step as f64);
        }
        let t = (step.checked_sub(1)? as f64) / 254.0;
        Some(if self.log { self.lo * (self.hi / self.lo).powf(t) } else { self.lo + (self.hi - self.lo) * t })
    }
    /// The colour of each step, straight (not premultiplied) sRGB; step 0 is clear.
    pub fn colours(&self) -> [[u8; 4]; 256] {
        let mut out = [[0u8; 4]; 256];
        if self.kinds() {
            for (k, s) in self.stops.iter().enumerate().take(255) {
                out[k + 1] = colour(&s.color).unwrap_or([0; 4]);
            }
            return out;
        }
        let stops: Vec<(f64, [u8; 4])> = self.stops.iter().filter_map(|s| Some((self.along(s.at), colour(&s.color)?))).collect();
        for (k, o) in out.iter_mut().enumerate().skip(1) {
            let t = (k - 1) as f64 / 254.0;
            let Some(j) = stops.iter().rposition(|s| s.0 <= t) else {
                *o = stops.first().map_or([0; 4], |s| s.1);
                continue;
            };
            let (a, b) = (stops[j], stops.get(j + 1).copied().unwrap_or(stops[j]));
            let u = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
            for c in 0..4 {
                o[c] = (a.1[c] as f64 + (b.1[c] as f64 - a.1[c] as f64) * u).round() as u8;
            }
        }
        out
    }
    /// The grid as it travels: `steps` is `size[0] * size[1]` bytes, the north row first.
    pub fn encode(&self, steps: &[u8]) -> Vec<u8> {
        assert_eq!(steps.len(), (self.size[0] * self.size[1]) as usize, "a step a cell");
        let mut out = VALUES_MAGIC.to_vec();
        out.extend_from_slice(&self.size[0].to_le_bytes());
        out.extend_from_slice(&self.size[1].to_le_bytes());
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(steps, 9));
        out
    }
    /// The grid read back: its size and its steps.
    pub fn decode(bytes: &[u8]) -> Result<([u32; 2], Vec<u8>), String> {
        let head = bytes.get(..12).filter(|h| &h[..4] == VALUES_MAGIC).ok_or("not a grid of values")?;
        let n = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
        let size = [n(4), n(8)];
        let cells = (size[0] as usize).checked_mul(size[1] as usize).filter(|c| *c > 0 && *c <= 1 << 26).ok_or("a grid of values of no size, or too large")?;
        let steps = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[12..], cells).map_err(|_| "a grid of values that does not inflate")?;
        if steps.len() != cells {
            return Err("a grid of values that is not a step a cell".into());
        }
        Ok((size, steps))
    }
    /// A grid as the colours it is drawn in: four bytes a cell, the colour
    /// already multiplied by how strongly it is laid on (as a picture arrives).
    pub fn paint(&self, steps: &[u8]) -> Vec<u8> {
        let lut = self.colours().map(|c| { let a = c[3] as u32; [(c[0] as u32 * a / 255) as u8, (c[1] as u32 * a / 255) as u8, (c[2] as u32 * a / 255) as u8, c[3]] });
        let mut out = Vec::with_capacity(steps.len() * 4);
        for s in steps {
            out.extend_from_slice(&lut[*s as usize]);
        }
        out
    }
    /// The grid at half the size, for when it is seen from further off: each
    /// cell the GREATEST of the four it stands for (an odd last row or column
    /// is folded into its neighbour). The greatest, not the mean: what these
    /// grids show is often a line a cell wide — a channel — and a mean loses
    /// it at the first halving, where the greatest keeps it a cell wide at
    /// every size.
    pub fn halve(steps: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
        Values::halve_by(steps, w, h, |m, s| s > m)
    }
    /// A grid at half the size, each cell the one of those it stands for that
    /// `better(kept so far, this one)` prefers (the first is kept against 0, nothing).
    fn halve_by(steps: &[u8], w: usize, h: usize, better: impl Fn(u8, u8) -> bool) -> (Vec<u8>, usize, usize) {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; nw * nh];
        for y in 0..nh {
            let (y0, y1) = ((2 * y).min(h - 1), if y == nh - 1 { h - 1 } else { 2 * y + 1 });
            for x in 0..nw {
                let (x0, x1) = ((2 * x).min(w - 1), if x == nw - 1 { w - 1 } else { 2 * x + 1 });
                let mut m = 0;
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        if better(m, steps[yy * w + xx]) {
                            m = steps[yy * w + xx];
                        }
                    }
                }
                out[y * nw + x] = m;
            }
        }
        (out, nw, nh)
    }
    /// The same for a grid of kinds: each cell the kind most of its four are,
    /// and of two that tie the earlier-listed (the scarcer things — a road, a
    /// roof — are listed first, and a tie should not erase them). Nothing
    /// counts for nothing: a cell is empty only when all it stands for is.
    pub fn halve_kinds(steps: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = vec![0u8; nw * nh];
        for y in 0..nh {
            let (y0, y1) = ((2 * y).min(h - 1), if y == nh - 1 { h - 1 } else { 2 * y + 1 });
            for x in 0..nw {
                let (x0, x1) = ((2 * x).min(w - 1), if x == nw - 1 { w - 1 } else { 2 * x + 1 });
                // at most nine cells: counted in place
                let (mut best, mut most) = (0u8, 0u32);
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let s = steps[yy * w + xx];
                        if s == 0 {
                            continue;
                        }
                        let mut n = 0;
                        for y2 in y0..=y1 {
                            for x2 in x0..=x1 {
                                n += (steps[y2 * w + x2] == s) as u32;
                            }
                        }
                        if n > most || (n == most && s < best) {
                            (best, most) = (s, n);
                        }
                    }
                }
                out[y * nw + x] = best;
            }
        }
        (out, nw, nh)
    }
    /// The step at a point of the ground; none outside the grid.
    pub fn step_at(&self, steps: &[u8], x: f64, y: f64) -> Option<u8> {
        let (u, v) = ((x - self.rect[0]) / (self.rect[2] - self.rect[0]), (self.rect[3] - y) / (self.rect[3] - self.rect[1]));
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        steps.get((v * self.size[1] as f64) as usize * self.size[0] as usize + (u * self.size[0] as f64) as usize).copied()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Class {
    /// What the legend calls it (`"1.0 ft"`); empty when the layer has one class.
    #[serde(default)]
    pub name: String,
    /// Lines and polygon outlines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// Polygon fill colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// Point symbol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Symbol>,
    /// Whether the feature's label is drawn on the view.
    #[serde(default)]
    pub labelled: bool,
    /// How and when this class's names are drawn, where that differs from the
    /// layer's plain names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub naming: Option<Naming>,
}

/// A class's own rules for its names. A class may be NOTHING BUT names — no
/// stroke, fill or symbol: a place name, a note on a drawing.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Naming {
    /// Which of the page's type styles the names are set in: `""` (plain),
    /// `"lake"`, `"water"`, `"area"` or `"note"`.
    #[serde(default)]
    pub style: String,
    /// A name is drawn once the thing it names is at least this many pixels
    /// across on the view (0: whatever its size).
    #[serde(default)]
    pub min_px: f32,
    /// A name for the whole of something goes when the view is inside it: not
    /// drawn while a screen pixel at the target is less than this many feet.
    #[serde(default)]
    pub min_ft_per_px: f64,
    /// Added to the layer's `label_priority`.
    #[serde(default)]
    pub priority: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stroke {
    pub color: String,
    pub width: f32,
    /// Width of the dark edge on each side that keeps a line readable over a
    /// bright photograph; 0 for none.
    #[serde(default)]
    pub casing: f32,
    /// Dash and gap, pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<[f32; 2]>,
    /// Pixels a second that the line's pattern — its dashes, or beads of light
    /// on a solid line — runs along it, the way its points run: a line that is
    /// water moving. 0 for a line that is still. A view that does not animate
    /// draws it as the line it is.
    #[serde(default, skip_serializing_if = "still")]
    pub flow: f32,
}

fn still(flow: &f32) -> bool {
    *flow == 0.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Symbol {
    /// `circle`, `square`, `triangle`, `diamond`, `cross`, `ring`, `well`
    /// (a circle with two opposite quarters filled) or `boring` (a crossed square).
    pub shape: String,
    /// Across, pixels.
    pub size: f32,
    pub color: String,
    /// Outline colour; a dark halo is always drawn under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
}

/// `#RRGGBB` or `#RRGGBBAA` as straight (not premultiplied) sRGB bytes.
pub fn colour(s: &str) -> Option<[u8; 4]> {
    let h = s.strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 255]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        _ => None,
    }
}

impl Catalog {
    pub fn from_json(s: &str) -> Result<Catalog, String> {
        let c: Catalog = serde_json::from_str(s).map_err(|e| e.to_string())?;
        c.check()?;
        Ok(c)
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a catalog serialises")
    }

    /// What a builder must get right: ids unique and in a known group, every
    /// colour a colour, every layer with at least one class that draws something.
    pub fn check(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for d in &self.designs {
            if !d.chunk.starts_with("d/") || d.rev.is_empty() || self.designs.iter().filter(|o| o.rev == d.rev || o.chunk == d.chunk).count() != 1 {
                return Err(format!("design {:?} has no key under d/, or no revision of its own", d.chunk));
            }
        }
        // (two designs share the names of their layers: one of them is in use at a time)
        for (k, l) in self.layers.iter().map(|l| (0, l)).chain(self.designs.iter().enumerate().flat_map(|(k, d)| d.layers.iter().map(move |l| (k + 1, l)))) {
            if !seen.insert((k, &l.id)) || (k > 0 && seen.contains(&(0, &l.id))) {
                return Err(format!("layer {} is declared twice", l.id));
            }
            if !self.groups.iter().any(|g| g.id == l.group) || !l.id.starts_with(&format!("{}/", l.group)) {
                return Err(format!("layer {} is not in a declared group", l.id));
            }
            if l.classes.is_empty() {
                return Err(format!("layer {} has no class", l.id));
            }
            if let Some(p) = &l.picture {
                if !p.chunk.starts_with("i/") || !(p.rect[2] > p.rect[0] && p.rect[3] > p.rect[1]) || p.size.contains(&0) {
                    return Err(format!("layer {}: its picture has no key under i/, no extent, or no size", l.id));
                }
            }
            if let Some(v) = &l.values {
                if !v.chunk.starts_with("r/") {
                    return Err(format!("layer {}: its values have no key under r/", l.id));
                }
                v.check().map_err(|why| format!("layer {}: {why}", l.id))?;
            }
            if l.trees.as_ref().is_some_and(|t| !t.starts_with("t/")) || l.solids.as_ref().is_some_and(|t| !t.starts_with("s/")) || (l.chunk.is_empty() && l.trees.is_none() && l.solids.is_none() && l.sheet.is_none() && l.worked.is_none()) {
                return Err(format!("layer {}: a layer has geometry (`chunk`), or is a table of trees under t/, or a mesh under s/, or a design's surface, or is worked out", l.id));
            }
            if l.sheet.as_ref().is_some_and(|k| !k.starts_with("d/")) || l.level.as_ref().is_some_and(|c| colour(c).is_none()) {
                return Err(format!("layer {}: a design's surface has the design's key under d/, and lines at levels of their own a colour", l.id));
            }
            if l.logs.as_ref().is_some_and(|k| !k.starts_with("l/")) {
                return Err(format!("layer {}: its features' logs have keys under l/", l.id));
            }
            if l.model.as_ref().is_some_and(|k| !k.starts_with("g/")) {
                return Err(format!("layer {}: the table its features are rows of has a key under g/", l.id));
            }
            if l.metals.as_ref().is_some_and(|k| !k.starts_with("m/")) {
                return Err(format!("layer {}: its table of laboratory results has a key under m/", l.id));
            }
            if l.columns.as_ref().is_some_and(|k| !k.starts_with("c/")) {
                return Err(format!("layer {}: its features' columns have a key under c/", l.id));
            }
            if l.opacity.is_some_and(|o| !(o > 0.0 && o <= 1.0)) {
                return Err(format!("layer {}: an opacity is more than 0 and at most 1", l.id));
            }
            for c in &l.classes {
                let cols = c.stroke.iter().map(|s| &s.color).chain(c.fill.iter()).chain(c.point.iter().flat_map(|p| std::iter::once(&p.color).chain(p.outline.iter())));
                let mut any = false;
                for col in cols {
                    any = true;
                    if colour(col).is_none() {
                        return Err(format!("layer {}: {col:?} is not a colour", l.id));
                    }
                }
                // a class that is only names draws no geometry, and that is allowed
                if !any && !c.labelled {
                    return Err(format!("layer {}: class {:?} draws nothing", l.id, c.name));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Catalog {
        Catalog {
            groups: vec![Group { id: "framework".into(), label: "Site framework".into() }],
            layers: vec![LayerDecl {
                id: "framework/dus".into(),
                group: "framework".into(),
                sub: None,
                label: "Decision units".into(),
                on: true,
                chunk: "v/dus".into(),
                props: Some("p/dus".into()),
                classes: vec![Class { name: String::new(), stroke: Some(Stroke { color: "#FFD23F".into(), width: 2.0, casing: 1.0, dash: None, flow: 0.0 }), fill: Some("#FFD23F1A".into()), point: None, labelled: true, naming: None }],
                picture: None,
                trees: None,
                solids: None,
                sheet: None,
                level: None,
                logs: None,
                metals: None,
                columns: None,
                under: None,
                values: None,
                model: None,
                worked: None,
                opacity: None,
                max_ft_per_px: None,
                label_max_ft_per_px: None,
                label_priority: 0.0,
                provenance: Some("ABP memo".into()),
            }],
            designs: Vec::new(),
        }
    }

    #[test]
    fn a_design_s_layers_are_declared_beside_the_others_and_only_one_design_s_are_in_use() {
        let mut c = sample();
        assert!(!c.to_json().contains("designs") && !c.to_json().contains("sheet"));
        let mut l = c.layers[0].clone();
        (l.id, l.chunk, l.level) = ("framework/cap_contours".into(), "d/cap_r8".into(), Some("#0B3D91".into()));
        let mut top = l.clone();
        (top.id, top.chunk, top.level, top.sheet) = ("framework/cap_3d_surface".into(), String::new(), None, Some("d/cap_r8".into()));
        let d = |rev: &str| DesignDecl { chunk: format!("d/cap_{rev}"), rev: rev.into(), date: "2026-11-24".into(), title: "Cap".into(), layers: vec![l.clone(), top.clone()] };
        c.designs = vec![d("r8"), d("r7")];
        assert_eq!(Catalog::from_json(&c.to_json()).unwrap(), c, "two designs may share the names of their layers");
        let mut same = c.clone();
        same.designs[1].rev = "r8".into();
        assert!(same.check().is_err(), "a revision is a design's own");
        let mut taken = c.clone();
        taken.designs[0].layers[0].id = "framework/dus".into();
        assert!(taken.check().is_err(), "a design's layer may not take another layer's name");
        c.designs[0].layers[1].sheet = Some("v/cap".into());
        assert!(c.check().is_err());
    }

    #[test]
    fn a_catalog_round_trips_and_absent_options_stay_out_of_the_json() {
        let c = sample();
        let j = c.to_json();
        assert_eq!(Catalog::from_json(&j).unwrap(), c);
        assert!(!j.contains("dash") && !j.contains("\"max_ft_per_px") && !j.contains("label_max") && !j.contains("\"sub\"") && !j.contains("naming") && !j.contains("flow") && !j.contains("logs") && !j.contains("columns"));
        // a line that is water moving, and features with logs, say so and come back the same
        let mut w = sample();
        w.layers[0].classes[0].stroke.as_mut().unwrap().flow = 30.0;
        w.layers[0].logs = Some("l/".into());
        let j = w.to_json();
        assert!(j.contains("\"flow\":30") && j.contains("\"logs\":\"l/\""));
        assert_eq!(Catalog::from_json(&j).unwrap(), w);
        w.layers[0].logs = Some("p/".into());
        assert!(w.check().is_err());
        // features that stand in the ground as columns say where those are, under their own prefix
        let mut c = sample();
        c.layers[0].columns = Some("c/columns".into());
        assert!(c.to_json().contains("\"columns\":\"c/columns\"") && c.check().is_ok());
        assert_eq!(Catalog::from_json(&c.to_json()).unwrap(), c);
        c.layers[0].columns = Some("v/columns".into());
        assert!(c.check().is_err());
    }

    fn acres() -> Values {
        Values {
            chunk: "r/accum".into(),
            rect: [100.0, 200.0, 140.0, 230.0],
            size: [4, 3],
            lo: 0.02,
            hi: 200.0,
            log: true,
            unit: "ac upstream".into(),
            stops: vec![Stop { at: 0.02, color: "#00000040".into() }, Stop { at: 2.0, color: "#64C80080".into() }, Stop { at: 200.0, color: "#FF0000".into() }],
            names: Vec::new(),
            least: false,
        }
    }

    #[test]
    fn a_grid_kept_as_numbers_is_read_between_its_cells_and_one_that_wants_its_least_keeps_it() {
        // 4 x 3 cells of 10 ft from (100, 200); the north row first
        let v = Values { log: false, lo: 0.0, hi: 3.0, ..acres() };
        let n = f32::NAN;
        let data = [0.0, 1.0, 2.0, 3.0, /**/ 1.0, 2.0, 3.0, n, /**/ 2.0, 3.0, n, n];
        // at a cell's middle it is the cell's own number
        assert_eq!(v.read(&data, 105.0, 225.0), Some(0.0));
        assert_eq!(v.read(&data, 115.0, 215.0), Some(2.0));
        // half way between two middles, half way between the two numbers; and between four
        assert_eq!(v.read(&data, 110.0, 225.0), Some(0.5));
        assert_eq!(v.read(&data, 110.0, 220.0), Some(1.0));
        // beside a cell that holds nothing there is nothing to blend with: the cell's own
        assert_eq!(v.read(&data, 126.0, 216.0), Some(3.0));
        // on a cell that holds nothing, and off the grid: nothing
        assert_eq!((v.read(&data, 135.0, 215.0), v.read(&data, 99.0, 215.0), v.read(&data, 120.0, 231.0)), (None, None, None));
        // at the grid's edge the nearest middles are the edge's own
        assert_eq!(v.read(&data, 100.5, 229.5), Some(0.0));
        // halved by the least: the low value is what a far view keeps, and nothing never wins
        let low = Values { least: true, ..v.clone() };
        assert_eq!(low.smaller(&[9, 3, 0, 0, /**/ 7, 5, 0, 8], 4, 2), (vec![3, 8], 2, 1));
        assert_eq!(v.smaller(&[9, 3, 0, 0, /**/ 7, 5, 0, 8], 4, 2), (vec![9, 8], 2, 1));
        assert!(serde_json::to_string(&low).unwrap().contains("\"least\":true") && !serde_json::to_string(&v).unwrap().contains("least"));
        // what a page may hand over is checked the same way, whatever its key
        assert!(Values { chunk: String::new(), ..v.clone() }.check().is_ok());
        assert!(Values { hi: 0.0, ..v.clone() }.check().is_err() && Values { stops: Vec::new(), ..v }.check().is_err());
    }

    #[test]
    fn a_grid_of_kinds_keeps_each_kind_its_own_step_and_halves_by_the_most() {
        let stop = |k: usize, c: &str| Stop { at: k as f64, color: c.into() };
        let v = Values { lo: 1.0, hi: 3.0, log: false, unit: String::new(), stops: vec![stop(1, "#4A9BE8"), stop(2, "#7A7E84"), stop(3, "#7CB460C0")], names: vec!["Open water".into(), "Paved road".into(), "Grass".into()], ..acres() };
        assert!(v.kinds());
        assert_eq!((v.step_of(1.0), v.step_of(3.0), v.step_of(0.0), v.step_of(4.0), v.step_of(f64::NAN)), (1, 3, 0, 0, 0));
        assert_eq!((v.value_of(2), v.value_of(0), v.value_of(4)), (Some(2.0), None, None));
        assert_eq!((v.name_of(1), v.name_of(3), v.name_of(0), v.name_of(4)), (Some("Open water"), Some("Grass"), None, None));
        let c = v.colours();
        assert_eq!((c[0], c[1], c[2], c[3], c[4]), ([0; 4], [0x4A, 0x9B, 0xE8, 255], [0x7A, 0x7E, 0x84, 255], [0x7C, 0xB4, 0x60, 0xC0], [0; 4]), "each kind its own colour, nothing between");
        // halved: the most of the four; a tie goes to the earlier-listed; nothing does not count
        let g = [3, 3, 2, 2, /**/ 3, 1, 2, 3, /**/ 0, 0, 0, 0, /**/ 0, 2, 0, 0];
        assert_eq!(Values::halve_kinds(&g, 4, 4), (vec![3, 2, 2, 0], 2, 2));
        assert_eq!(Values::halve_kinds(&[3, 2, 2, 3], 2, 2), (vec![2], 1, 1), "two and two: the earlier-listed");
        assert_eq!(Values::halve_kinds(&[5], 1, 1), (vec![5], 1, 1));
        // a road a cell wide through grass is lost at the first halving only where it is the fewer (it is not erased by a tie)
        let road = [3, 2, 3, 3, /**/ 3, 2, 3, 3];
        assert_eq!(Values::halve_kinds(&road, 4, 2).0, vec![2, 3]);
        // declared wrong: a name without a colour
        let mut cat = sample();
        cat.layers[0].values = Some(Values { names: vec!["a".into()], ..v.clone() });
        assert!(cat.check().unwrap_err().contains("kinds"));
        cat.layers[0].values = Some(v.clone());
        assert!(cat.check().is_ok());
        assert_eq!(Catalog::from_json(&cat.to_json()).unwrap(), cat);
        assert!(!serde_json::to_string(&acres()).unwrap().contains("names"), "amounts carry no names");
    }

    #[test]
    fn a_value_is_kept_as_a_step_of_its_scale_and_read_back_within_one() {
        let v = acres();
        assert_eq!((v.step_of(f64::NAN), v.step_of(0.0), v.step_of(-3.0)), (0, 0, 0), "nothing is no step");
        assert_eq!((v.step_of(0.001), v.step_of(0.02), v.step_of(200.0), v.step_of(1e6)), (1, 1, 255, 255), "held to the ends");
        assert_eq!(v.value_of(0), None);
        // read back within half a step: on four decades, under 2 %
        for k in 0..200 {
            let x = 0.02 * 1.047f64.powi(k);
            if x > 200.0 {
                break;
            }
            let back = v.value_of(v.step_of(x)).unwrap();
            assert!((back / x).ln().abs() <= (200.0f64 / 0.02).ln() / 254.0 / 2.0 + 1e-12, "{x} came back {back}");
        }
        // an even scale is even
        let lin = Values { log: false, lo: -10.0, hi: 10.0, ..acres() };
        assert_eq!((lin.step_of(-10.0), lin.step_of(0.0), lin.step_of(10.0)), (1, 128, 255));
        assert_eq!(lin.value_of(128), Some(0.0));
        // the colours: clear for nothing, each stop its own, evenly along the logarithm between
        let c = v.colours();
        assert_eq!(c[0], [0, 0, 0, 0]);
        assert_eq!((c[1], c[128], c[255]), ([0, 0, 0, 0x40], [0x64, 0xC8, 0, 0x80], [255, 0, 0, 255]));
        assert_eq!(c[64], [50, 99, 0, 96], "step 64 is 63/254 of the way: a hair under half way to the middle stop");
    }

    #[test]
    fn a_grid_of_values_travels_and_is_read_at_a_point_north_row_first() {
        let v = acres();
        let steps: Vec<u8> = (0..12).collect();
        let bytes = v.encode(&steps);
        assert_eq!(Values::decode(&bytes).unwrap(), ([4, 3], steps.clone()));
        assert!(Values::decode(&bytes[..11]).is_err() && Values::decode(b"SBR0aaaabbbbcc").is_err());
        let mut short = bytes.clone();
        short.truncate(bytes.len() - 3);
        assert!(Values::decode(&short).is_err(), "a grid cut short is not a grid");
        // cells are 10 ft; the first row is the north one
        assert_eq!(v.step_at(&steps, 101.0, 229.0), Some(0), "north-west");
        assert_eq!(v.step_at(&steps, 139.0, 229.0), Some(3), "north-east");
        assert_eq!(v.step_at(&steps, 101.0, 201.0), Some(8), "south-west");
        assert_eq!(v.step_at(&steps, 125.0, 215.0), Some(6));
        assert_eq!((v.step_at(&steps, 99.0, 215.0), v.step_at(&steps, 140.0, 215.0), v.step_at(&steps, 120.0, 230.5)), (None, None, None));
        // halved, a cell is the greatest of its four; the odd last row is folded in; a line a cell wide stays one
        assert_eq!(Values::halve(&steps, 4, 3), (vec![9, 11], 2, 1));
        let mut line = vec![0u8; 8 * 8];
        for k in 0..8 {
            line[k * 8 + k] = 200;
        }
        let (half, w, h) = Values::halve(&line, 8, 8);
        assert_eq!((w, h, half.iter().filter(|s| **s == 200).count()), (4, 4, 4));
        let (q, ..) = Values::halve(&half, w, h);
        assert_eq!(q, vec![200, 0, 0, 200]);
        assert_eq!(Values::halve(&[7], 1, 1), (vec![7], 1, 1));
        // painted: nothing is clear, a colour is multiplied by its strength
        assert_eq!(v.paint(&[0, 128, 255]), vec![0, 0, 0, 0, 50, 100, 0, 0x80, 255, 0, 0, 255]);
        // a declaration the builder got wrong is named
        let mut c = sample();
        c.layers[0].values = Some(Values { chunk: "i/accum".into(), ..acres() });
        assert!(c.check().unwrap_err().contains("values"));
        c.layers[0].values = Some(Values { lo: 0.0, ..acres() });
        assert!(c.check().is_err(), "a log scale from zero");
        c.layers[0].values = Some(acres());
        assert!(c.check().is_ok());
        assert_eq!(Catalog::from_json(&c.to_json()).unwrap(), c);
    }

    #[test]
    fn colours_parse_and_bad_declarations_are_named() {
        assert_eq!(colour("#FFD23F"), Some([255, 210, 63, 255]));
        assert_eq!(colour("#00000080"), Some([0, 0, 0, 128]));
        assert_eq!(colour("red"), None);
        let mut c = sample();
        c.layers[0].classes[0].fill = Some("yellow".into());
        assert!(c.check().unwrap_err().contains("not a colour"));
        let mut c = sample();
        c.layers.push(c.layers[0].clone());
        assert!(c.check().unwrap_err().contains("twice"));
        let mut c = sample();
        c.layers[0].group = "nowhere".into();
        assert!(c.check().unwrap_err().contains("group"));
        let mut c = sample();
        c.layers[0].classes[0] = Class::default();
        assert!(c.check().unwrap_err().contains("draws nothing"));
        // but a class that is only names is a class: a place name, a note on a drawing
        c.layers[0].classes[0] = Class { labelled: true, naming: Some(Naming { style: "water".into(), min_px: 40.0, ..Default::default() }), ..Default::default() };
        c.check().unwrap();
        assert_eq!(Catalog::from_json(&c.to_json()).unwrap(), c);
    }
}
