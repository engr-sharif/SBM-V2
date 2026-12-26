//! Trees: the table of them, where each stands, and the shapes they are drawn
//! with.
//!
//! The table is the current app's (`data/trees_site.json`: every tree the two
//! lidar surveys found, with its height, the radius of its crown, a form —
//! broadleaf, conifer or brush — and the colour the photograph has there). The
//! pack carries it with one thing added: the ground each tree stands on, read
//! by the builder from the survey's own grids, so that the view can stand a
//! tree up without asking the ground for anything.
//!
//! A tree is drawn as one of nine small meshes — three forms at three levels
//! of detail — made here, not shipped: a trunk and a crown in a unit space the
//! shader scales by the tree's own height and crown radius. The table is
//! sorted into square cells of ground, and a level of detail is chosen a cell
//! at a time, so nothing about a tree is uploaded again when the view moves.

use crate::pack::PackError;

/// Broadleaf, conifer, brush: the table's `form`.
pub const FORMS: usize = 3;
/// Near, middle, far.
pub const LODS: usize = 4;
/// The side of a cell of ground the trees are sorted into, feet.
pub const CELL_FT: f64 = 512.0;

const MAGIC: &[u8; 4] = b"SBT1";
const XY_FT: f64 = 0.5;
const H_FT: f32 = 0.1;
const R_FT: f32 = 0.25;
const Z_FT: f32 = 0.05;
const RECORD: usize = 14;

/// One tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    /// Where its stem is, world feet.
    pub x: f64,
    pub y: f64,
    /// The ground it stands on, feet.
    pub z: f32,
    /// Its height above that ground, feet.
    pub h: f32,
    /// The radius of its crown, feet.
    pub r: f32,
    /// 0 broadleaf, 1 conifer, 2 brush.
    pub form: u8,
    /// The photograph's colour at the crown (sRGB), or black where it has none.
    pub tint: [u8; 3],
    /// Which survey found it: its place in `SOURCES`; anything past them is not known.
    pub src: u8,
    /// Its number: its place in the source table, from one, as the current app numbers it. (Not its place in this
    /// table, which leaves out a tree the survey has no ground under.)
    pub id: u32,
}

/// The two lidar surveys the table was made from, as the current app names them.
pub const SOURCES: [&str; 2] = ["Site lidar, Jan 2024 (1-ft canopy model)", "USGS 3DEP lidar (public)"];

/// The table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trees {
    pub list: Vec<Tree>,
}

impl Trees {
    /// `SBT1`, the count, the origin the positions are counted from, the
    /// elevation the ground heights are counted from; then 14 bytes a tree.
    /// Positions are kept to half a foot, heights to a tenth, crowns to a
    /// quarter, the ground to a twentieth: the table's own steps.
    pub fn to_bytes(&self, origin: [f64; 2]) -> Result<Vec<u8>, PackError> {
        let zbase = self.list.iter().map(|t| t.z).fold(f32::MAX, f32::min).floor();
        let zbase = if self.list.is_empty() { 0.0 } else { zbase };
        let mut out = Vec::with_capacity(28 + self.list.len() * RECORD);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.list.len() as u32).to_le_bytes());
        out.extend_from_slice(&origin[0].to_le_bytes());
        out.extend_from_slice(&origin[1].to_le_bytes());
        out.extend_from_slice(&zbase.to_le_bytes());
        let q = |v: f64, what: &'static str| -> Result<u16, PackError> {
            let r = v.round();
            if !(0.0..=65535.0).contains(&r) {
                return Err(PackError::Corrupt(what));
            }
            Ok(r as u16)
        };
        let mut last = 0u32;
        for t in &self.list {
            out.extend_from_slice(&q((t.x - origin[0]) / XY_FT, "a tree stands off the table's lattice")?.to_le_bytes());
            out.extend_from_slice(&q((t.y - origin[1]) / XY_FT, "a tree stands off the table's lattice")?.to_le_bytes());
            out.extend_from_slice(&q(((t.z - zbase) / Z_FT) as f64, "a tree's ground is out of the table's range")?.to_le_bytes());
            out.extend_from_slice(&q((t.h / H_FT) as f64, "a tree is taller than the table holds")?.to_le_bytes());
            out.push(q((t.r / R_FT) as f64, "a crown is wider than the table holds")?.min(255) as u8);
            out.push(t.form.min(FORMS as u8 - 1));
            out.extend_from_slice(&t.tint);
            // the last byte: which survey, counted from one, and over it how many trees of the source table were
            // left out just before this one. A table written before either was kept has nothing here, and says so
            let gap = t.id.checked_sub(last + 1).filter(|g| *g < 64).ok_or(PackError::Corrupt("the trees are not in their table's order"))?;
            last = t.id;
            out.push(if (t.src as usize) < SOURCES.len() { t.src + 1 } else { 0 } | (gap as u8) << 2);
        }
        Ok(out)
    }

    pub fn from_bytes(b: &[u8]) -> Result<Trees, PackError> {
        if b.len() < 28 {
            return Err(PackError::Truncated);
        }
        if &b[..4] != MAGIC {
            return Err(PackError::BadMagic);
        }
        let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        let origin = [f64::from_le_bytes(b[8..16].try_into().unwrap()), f64::from_le_bytes(b[16..24].try_into().unwrap())];
        let zbase = f32::from_le_bytes(b[24..28].try_into().unwrap());
        if b.len() != 28 + n * RECORD {
            return Err(PackError::Corrupt("a tree table's length is not its count"));
        }
        let u = |r: &[u8], at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
        let mut id = 0u32;
        let list = b[28..]
            .chunks_exact(RECORD)
            .map(|r| (r, { id += 1 + (r[13] >> 2) as u32; id }))
            .map(|(r, id)| Tree {
                x: origin[0] + u(r, 0) as f64 * XY_FT,
                y: origin[1] + u(r, 2) as f64 * XY_FT,
                z: zbase + u(r, 4) as f32 * Z_FT,
                h: u(r, 6) as f32 * H_FT,
                r: r[8] as f32 * R_FT,
                form: r[9].min(FORMS as u8 - 1),
                tint: [r[10], r[11], r[12]],
                src: (r[13] & 3).wrapping_sub(1),
                id,
            })
            .collect();
        Ok(Trees { list })
    }
}

// ------------------------------------------------------------------ colour

/// The current app's hash of a tree's index (`js/trees.js` `hash`), to the
/// bit: its second product is past what a JavaScript number holds exactly, so
/// it is worked in a double and wrapped as the language wraps it.
fn hash(i: u32, k: u32) -> f64 {
    let wrap = |v: f64| (v.rem_euclid(4294967296.0) as u64) as u32;
    let h = wrap(i as f64 * 374761393.0 + k as f64 * 668265263.0);
    let h = wrap(((h ^ (h >> 13)) as i32) as f64 * 1274126177.0);
    (h ^ (h >> 16)) as f64 / 4294967296.0
}

/// The colour a tree's crown is drawn in (sRGB, 0 to 255), by the current app's one rule
/// (`rgbOf`): the photograph was flown in January, when a leafless oak reads
/// grey and a crown in its neighbour's shade nearly black — so the photograph
/// sets the hue and the difference between one tree and the next, the form
/// sets the base, and the brightness is held to what foliage has. `i` is the
/// tree's place in the table.
pub fn colour(t: &Tree, i: usize) -> [f64; 3] {
    const BASE: [[f64; 3]; FORMS] = [[92.0, 116.0, 62.0], [56.0, 88.0, 58.0], [122.0, 124.0, 78.0]];
    let [mut r, mut g, mut b] = BASE[(t.form as usize).min(FORMS - 1)];
    let [mut tr, mut tg, mut tb] = t.tint.map(f64::from);
    let lum = 0.30 * tr + 0.59 * tg + 0.11 * tb;
    if lum > 1.0 {
        let k = lum.clamp(62.0, 128.0) / lum;
        tr *= k;
        tg *= k;
        tb *= k;
        tg = tg.max(tr * 1.04).max(tb * 1.10);
        r = r * 0.5 + tr * 0.5;
        g = g * 0.5 + tg * 0.5;
        b = b * 0.5 + tb * 0.5;
    }
    let v = 0.90 + 0.20 * hash(i as u32, 7);
    let w = 0.96 + 0.08 * hash(i as u32, 11);
    [(r * v * w).clamp(0.0, 255.0), (g * v).clamp(0.0, 255.0), (b * v / w).clamp(0.0, 255.0)]
}

/// A turn about its stem that is the tree's own, 0 to 1: no two neighbours show the same side.
pub fn turn(i: usize) -> f32 {
    hash(i as u32, 3) as f32
}

// ------------------------------------------------------------------- cells

/// A square of ground and the trees on it: `first[f]..first[f + 1]` are its
/// trees of form `f` in the sorted order.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// `[x0, y0, x1, y1]`, world feet.
    pub rect: [f64; 4],
    /// Lowest ground and highest top among its trees, feet.
    pub z: [f32; 2],
    pub first: [u32; FORMS + 1],
}

/// The table's trees sorted by cell and, within a cell, by form, and within a
/// form the tallest first: the order to lay them out in (indices into the
/// table), and the cells. Tallest first is what makes a least height cost
/// nothing to draw by: the trees of it are the start of every run (`taller`).
pub fn cells(trees: &Trees) -> (Vec<u32>, Vec<Cell>) {
    let key = |t: &Tree| ((t.y / CELL_FT).floor() as i64, (t.x / CELL_FT).floor() as i64, t.form.min(FORMS as u8 - 1));
    let mut order: Vec<u32> = (0..trees.list.len() as u32).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (&trees.list[a as usize], &trees.list[b as usize]);
        key(a).cmp(&key(b)).then(b.h.total_cmp(&a.h))
    });
    let mut out: Vec<Cell> = Vec::new();
    let mut at: Option<(i64, i64)> = None;
    for (k, &i) in order.iter().enumerate() {
        let t = &trees.list[i as usize];
        let (cy, cx, form) = key(t);
        if at != Some((cy, cx)) {
            if let Some(c) = out.last_mut() {
                // forms with no trees end where the next begins
                c.first[FORMS] = k as u32;
            }
            at = Some((cy, cx));
            let (x0, y0) = (cx as f64 * CELL_FT, cy as f64 * CELL_FT);
            out.push(Cell { rect: [x0, y0, x0 + CELL_FT, y0 + CELL_FT], z: [t.z, t.z + t.h], first: [k as u32; FORMS + 1] });
        }
        let c = out.last_mut().unwrap();
        c.z = [c.z[0].min(t.z), c.z[1].max(t.z + t.h)];
        // every later form begins after this tree
        for f in form as usize + 1..=FORMS {
            c.first[f] = k as u32 + 1;
        }
    }
    (order, out)
}

/// Whether a tree is of a least height: asked in the table's own tenths of a
/// foot, so that a tree of 40.0 ft is one of 40 however its height is held.
pub fn tall(t: &Tree, least: f32) -> bool {
    (t.h / H_FT).round() >= (least / H_FT).round()
}

/// Of a cell's trees, those of a least height: for each form where its run ends
/// (it begins at `first[form]`, the tallest first).
pub fn taller(trees: &[Tree], order: &[u32], c: &Cell, least: f32) -> [u32; FORMS] {
    std::array::from_fn(|f| {
        let run = &order[c.first[f] as usize..c.first[f + 1] as usize];
        c.first[f] + run.partition_point(|&i| tall(&trees[i as usize], least)) as u32
    })
}

/// How many trees of a least height there are, of each form.
pub fn by_form(trees: &[Tree], least: f32) -> [usize; FORMS] {
    let mut n = [0; FORMS];
    for t in trees.iter().filter(|t| tall(t, least)) {
        n[(t.form as usize).min(FORMS - 1)] += 1;
    }
    n
}

/// The inventory as a table: a row a tree of a least height, in the table's own
/// order and with its own number, which is the current app's. A height
/// is of the canopy over the ground the tree stands on; a crown is said across.
pub fn csv(trees: &[Tree], least: f32) -> String {
    use std::fmt::Write;
    let mut s = String::from("id,easting_ft,northing_ft,height_ft,crown_diameter_ft,form,ground_elev_ft,source\r\n");
    for t in trees.iter().filter(|t| tall(t, least)) {
        let from = SOURCES.get(t.src as usize).map_or(String::new(), |s| format!("\"{s}\""));
        let _ = write!(s, "{},{:.1},{:.1},{:.1},{:.1},{},{:.2},{from}\r\n", t.id, t.x, t.y, t.h, t.r * 2.0, form_name(t.form).to_lowercase(), t.z);
    }
    s
}

/// What a form is called.
pub fn form_name(form: u8) -> &'static str {
    match form {
        1 => "Conifer",
        2 => "Brush",
        _ => "Broadleaf",
    }
}

/// The tree a ray meets first within `far` feet of its start: its place in
/// the table, and how far along the ray. `d` is a unit direction; heights are
/// stretched by `z_scale`, as the ground's are.
///
/// A tree is taken as the shape it is drawn as, near enough to point at: an
/// upright ellipsoid from a fifth of its height to its top, as wide as its
/// crown is drawn (a conifer's two thirds of that: a cone is narrower than
/// its base over most of its height), and never thinner than a yard, so a
/// sapling can still be pointed at. One under the least height is not there.
pub fn pick(trees: &[Tree], least: f32, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64)> {
    let plan = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let mut best: Option<(usize, f64)> = None;
    for (i, t) in trees.iter().enumerate().filter(|(_, t)| tall(t, least)) {
        let a = ((t.r as f64 * 0.9).max(1.0) * if t.form == 1 { 0.67 } else { 1.0 }).max(1.5);
        let (px, py) = (t.x - o[0], t.y - o[1]);
        // the ray's line in plan passes farther from the stem than the crown reaches
        if plan > 1e-9 {
            if ((px * d[1] - py * d[0]) / plan).abs() > a {
                continue;
            }
        } else if px * px + py * py > a * a {
            continue;
        }
        let (h, z) = (t.h as f64 * z_scale, t.z as f64 * z_scale);
        let c = (0.4 * h).max(1.5);
        // the ray in the ellipsoid's own space, where it is the unit ball
        let (ox, oy, oz) = (-px / a, -py / a, (o[2] - (z + 0.6 * h)) / c);
        let (dx, dy, dz) = (d[0] / a, d[1] / a, d[2] / c);
        let (qa, qb, qc) = (dx * dx + dy * dy + dz * dz, ox * dx + oy * dy + oz * dz, ox * ox + oy * oy + oz * oz - 1.0);
        let disc = qb * qb - qa * qc;
        if disc < 0.0 || qa <= 0.0 {
            continue;
        }
        let root = disc.sqrt();
        let near = (-qb - root) / qa;
        // (from inside a crown, the way out)
        let at = if near >= 0.0 { near } else { (-qb + root) / qa };
        if at >= 0.0 && at <= far && best.is_none_or(|b| at < b.1) {
            best = Some((i, at));
        }
    }
    best
}

/// The level of detail for trees `dist` feet from the eye: 0 beside it, 1 near,
/// 2 middle, 3 far. `detail` scales the distances (1 on a GPU; less on a renderer that
/// counts triangles).
pub fn lod(dist: f64, detail: f64) -> usize {
    [170.0, 480.0, 1600.0].iter().position(|far| dist < far * detail).unwrap_or(LODS - 1)
}

// ------------------------------------------------------------------ shapes

/// A shape in a tree's own space: the stem at the origin, the ground at z 0,
/// the top at z 1; a crown's widest point one unit out. A vertex is
/// `[x, y, z, nx, ny, nz, shade, part]`: `part` is 0 for the trunk (whose
/// width is the trunk's, not the crown's) and 1 for the crown; `shade` darkens
/// the under side and the inside, where less light reaches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub verts: Vec<[f32; 8]>,
    pub idx: Vec<u16>,
}

impl Mesh {
    fn push(&mut self, p: [f32; 3], n: [f32; 3], shade: f32, part: f32) -> u16 {
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // a corner no face uses (the under side of a dome) has no direction of its own: up will do
        let n = if l > 1e-6 { [n[0] / l, n[1] / l, n[2] / l] } else { [0.0, 0.0, 1.0] };
        self.verts.push([p[0], p[1], p[2], n[0], n[1], n[2], shade, part]);
        self.verts.len() as u16 - 1
    }

    /// A tapering trunk of `sides` sides from the ground up to `top`.
    fn trunk(&mut self, sides: usize, top: f32) {
        let base = self.verts.len() as u16;
        for k in 0..sides {
            let a = k as f32 / sides as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            self.push([c, s, 0.0], [c, s, 0.0], 0.55, 0.0);
            self.push([c * 0.6, s * 0.6, top], [c, s, 0.0], 0.8, 0.0);
        }
        for k in 0..sides as u16 {
            let (a, b) = (base + k * 2, base + ((k + 1) % sides as u16) * 2);
            self.idx.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
        }
    }

    /// A cone of `sides` sides: its skirt `radius` out at `base`, its point at `apex`.
    fn cone(&mut self, sides: usize, base: f32, apex: f32, radius: f32, lit: [f32; 2]) {
        let first = self.verts.len() as u16;
        let rise = apex - base;
        for k in 0..sides {
            let a = k as f32 / sides as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            // the side's own normal leans up by the cone's slope
            self.push([c * radius, s * radius, base], [c * rise, s * rise, radius], lit[0], 1.0);
            let m = (k as f32 + 0.5) / sides as f32 * std::f32::consts::TAU;
            self.push([0.0, 0.0, apex], [m.cos() * rise, m.sin() * rise, radius], lit[1], 1.0);
        }
        for k in 0..sides as u16 {
            let (a, b) = (first + k * 2, first + ((k + 1) % sides as u16) * 2);
            self.idx.extend_from_slice(&[a, b, a + 1]);
        }
    }

    /// A rounded crown: a ball of 20 faces (or 80, `fine`), centred `centre`
    /// up the tree and `tall` from its middle to its top, lumpy if `lumps`.
    /// `dome` keeps only the upper half, standing on its own middle.
    fn ball(&mut self, fine: bool, centre: f32, tall: f32, lumps: f32, dome: bool) {
        let (pts, tris) = icosphere(fine);
        let first = self.verts.len();
        let mut at: Vec<[f32; 3]> = Vec::with_capacity(pts.len());
        let mut shade: Vec<f32> = Vec::with_capacity(pts.len());
        for (k, p) in pts.iter().enumerate() {
            // a lump is a little more or less radius, the same for a vertex however often the shape is made
            let swell = 1.0 + lumps * (hash(k as u32, 5) as f32 - 0.5) * 2.0;
            // a dome's under side is brought out to where the dome meets the ground, so the faces
            // that cross its middle come straight down to it and none folds in under it
            let (mut x, mut y, mut z) = (p[0], p[1], p[2]);
            if dome && z < 0.0 {
                let l = (x * x + y * y).sqrt().max(1e-6);
                (x, y, z) = (x / l, y / l, 0.0);
            }
            // a crown is fuller above than below: its under side is drawn up towards its middle
            let under = if !dome && z < 0.0 { 0.6 } else { 1.0 };
            at.push([x * swell, y * swell, centre + z * tall * swell * under]);
            // less light reaches the under side and the inside of a crown: it is shaded from its top down
            shade.push(0.44 + 0.56 * (z * 0.5 + 0.5));
        }
        // a face with no corner above the dome's middle lies under it, or flat on the ground
        let kept: Vec<[u16; 3]> = tris.into_iter().filter(|t| !(dome && t.iter().all(|&v| pts[v as usize][2] < 1e-4))).collect();
        // each corner faces the way the faces round it do (the larger the face, the more it counts):
        // the lumps are in the light, not only in the outline
        let mut n = vec![[0f32; 3]; at.len()];
        for t in &kept {
            let [a, b, c] = [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]];
            let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let face = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            for &k in t {
                for d in 0..3 {
                    n[k as usize][d] += face[d];
                }
            }
        }
        for k in 0..at.len() {
            self.push(at[k], n[k], shade[k], 1.0);
        }
        for t in &kept {
            self.idx.extend(t.iter().map(|&v| first as u16 + v));
        }
    }
}

/// A ball of 12 corners and 20 faces, or (`fine`) each face split in four:
/// unit vectors, and faces wound counter-clockwise from outside.
fn icosphere(fine: bool) -> (Vec<[f32; 3]>, Vec<[u16; 3]>) {
    let t = (1.0 + 5.0f32.sqrt()) / 2.0;
    let unit = |p: [f32; 3]| {
        let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        [p[0] / l, p[1] / l, p[2] / l]
    };
    let mut pts: Vec<[f32; 3]> = [[-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t], [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0]]
        .into_iter()
        .map(unit)
        .collect();
    let mut tris: Vec<[u16; 3]> = vec![[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]];
    if fine {
        let mut mid = std::collections::HashMap::new();
        let mut half = |a: u16, b: u16, pts: &mut Vec<[f32; 3]>| {
            *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let (p, q) = (pts[a as usize], pts[b as usize]);
                pts.push(unit([p[0] + q[0], p[1] + q[1], p[2] + q[2]]));
                pts.len() as u16 - 1
            })
        };
        let mut out = Vec::with_capacity(80);
        for [a, b, c] in tris {
            let (ab, bc, ca) = (half(a, b, &mut pts), half(b, c, &mut pts), half(c, a, &mut pts));
            out.extend_from_slice(&[[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        tris = out;
    }
    (pts, tris)
}

/// The shape a tree of a form is drawn with at a level of detail.
pub fn mesh(form: usize, lod: usize) -> Mesh {
    let mut m = Mesh::default();
    // (a plain shape has nothing more to show from beside it than from near)
    match (form, lod.saturating_sub(1)) {
        // broadleaf: a trunk under a rounded, lumpy crown
        (0, 0) => {
            m.trunk(5, 0.5);
            m.ball(true, 0.66, 0.34, 0.2, false);
        }
        (0, 1) => {
            m.trunk(3, 0.5);
            m.ball(false, 0.66, 0.34, 0.14, false);
        }
        (0, _) => m.ball(false, 0.62, 0.38, 0.0, false),
        // conifer: tiers of skirts narrowing to a point
        (1, 0) => {
            m.trunk(5, 0.3);
            m.cone(8, 0.16, 0.58, 1.0, [0.5, 0.8]);
            m.cone(8, 0.40, 0.82, 0.74, [0.6, 0.9]);
            m.cone(8, 0.64, 1.0, 0.46, [0.72, 1.0]);
        }
        (1, 1) => {
            m.trunk(3, 0.25);
            m.cone(6, 0.16, 0.7, 1.0, [0.62, 0.9]);
            m.cone(6, 0.5, 1.0, 0.6, [0.75, 1.0]);
        }
        (1, _) => m.cone(5, 0.12, 1.0, 1.0, [0.65, 1.0]),
        // brush: a low dome standing on the ground
        (_, 0) => m.ball(true, 0.0, 1.0, 0.2, true),
        (_, _) => m.ball(false, 0.0, 1.0, 0.0, true),
    }
    m
}

// ------------------------------------------------------------------ in leaf

/// A tree in leaf, for a GPU: a dark crown inside a shell of leaf clusters, each a small flat card the picture
/// of a cluster (`foliage`) is cut out on. The outline is then the leaves' and not the shape's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leafy {
    /// As a `Mesh`'s, and then where on its card a corner is. `part` is 2 on a card of leaves, 3 on one of needles.
    pub verts: Vec<[f32; 10]>,
    pub idx: Vec<u16>,
}

type V3 = [f32; 3];
fn add(a: V3, b: V3, k: f32) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit3(a: V3) -> V3 {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}
/// Evenly spread directions, the `k`th of `n`.
fn spread(k: usize, n: usize) -> V3 {
    let z = 1.0 - 2.0 * (k as f32 + 0.5) / n as f32;
    let (s, c) = (k as f32 * 2.399_963_2).sin_cos();
    let r = (1.0 - z * z).sqrt();
    [r * c, r * s, z]
}
impl Leafy {
    /// A shape with no cards, as it is.
    pub fn from(m: &Mesh) -> Leafy {
        Leafy { verts: m.verts.iter().map(|v| [v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], 0.0, 0.0]).collect(), idx: m.idx.clone() }
    }
    /// A card with its middle at `c`, its sides along `u` and `v` (half of each), lit as if it faced `n`; seen from both sides.
    fn card(&mut self, c: V3, u: V3, v: V3, n: V3, shade: [f32; 2], part: f32) {
        let first = self.verts.len() as u16;
        for (a, b) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = add(add(c, u, a), v, b);
            self.verts.push([p[0], p[1], p[2].max(0.0), n[0], n[1], n[2], if a < 0.0 { shade[0] } else { shade[1] }, part, a * 0.5 + 0.5, b * 0.5 + 0.5]);
        }
        let f = |k: u16| first + k;
        self.idx.extend_from_slice(&[f(0), f(1), f(2), f(0), f(2), f(3), f(0), f(2), f(1), f(0), f(3), f(2)]);
    }
    /// The dark inside of a crown: what is seen between its leaves.
    fn inside(&mut self, m: Mesh, dim: f32) {
        let first = self.verts.len() as u16;
        self.verts.extend(m.verts.iter().map(|v| [v[0], v[1], v[2], v[3], v[4], v[5], if v[7] > 0.5 { (v[6] * dim).max(0.31) } else { v[6] }, v[7], 0.0, 0.0]));
        self.idx.extend(m.idx.iter().map(|i| first + i));
    }
    /// A limb from `a` to `b`, bowed through `m`, `r0` round at its foot and `r1` at its end, in `n` lengths of four sides;
    /// it narrows upwards and is darker the further into the crown it goes.
    fn limb(&mut self, a: V3, m: V3, b: V3, r0: f32, r1: f32, n: usize) {
        let at = |t: f32| [0, 1, 2].map(|k| a[k] * (1.0 - t) * (1.0 - t) + m[k] * 2.0 * t * (1.0 - t) + b[k] * t * t);
        let first = self.verts.len() as u16;
        for j in 0..=n {
            let t = j as f32 / n as f32;
            let (p, q) = (at((t - 0.02).max(0.0)), at((t + 0.02).min(1.0)));
            let along = unit3([q[0] - p[0], q[1] - p[1], q[2] - p[2]]);
            let u = unit3(cross(along, if along[2].abs() > 0.95 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }));
            let v = cross(along, u);
            let (c, r) = (at(t), r0 + (r1 - r0) * t);
            for k in 0..4 {
                let (s, o) = (k as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                let n = [u[0] * o + v[0] * s, u[1] * o + v[1] * s, u[2] * o + v[2] * s];
                // `part` 1.25: of the crown, as wide as its place in it, and bark
                self.verts.push([c[0] + n[0] * r, c[1] + n[1] * r, (c[2] + n[2] * r).max(0.0), n[0], n[1], n[2], 0.62 - 0.25 * t, 1.25, 0.0, 0.0]);
            }
        }
        for j in 0..n as u16 {
            for k in 0..4u16 {
                let (p, q) = (first + j * 4 + k, first + j * 4 + (k + 1) % 4);
                self.idx.extend_from_slice(&[p, q, q + 4, p, q + 4, p + 4]);
            }
        }
    }
    /// A mass of leaves about `c`, `r` out and `tall` up: `n` small clusters, thick on the outside of it and on its upper
    /// side, lit as the mass is and the crown `centre` it is part of.
    #[allow(clippy::too_many_arguments)]
    fn mass(&mut self, c: V3, r: f32, tall: f32, n: usize, size: f32, squat: f32, centre: V3, seed: u32) {
        for k in 0..n {
            let i = seed * 101 + k as u32;
            let h = |j: u32| hash(i, 500 + j) as f32;
            let mut d = spread(k, n);
            d = unit3([d[0] + (h(0) - 0.5) * 0.7, d[1] + (h(1) - 0.5) * 0.7, d[2] + (h(2) - 0.5) * 0.7 + 0.12]);
            let out = 0.55 + 0.52 * h(3).sqrt();
            // the under side of a mass is flatter than its top
            let at = [c[0] + d[0] * r * out, c[1] + d[1] * r * out, c[2] + d[2] * tall * out * if d[2] < 0.0 { 0.55 } else { 1.0 }];
            let face = unit3([d[0] + (h(4) - 0.5) * 1.5, d[1] + (h(5) - 0.5) * 1.5, (d[2] + (h(6) - 0.5) * 1.5) * 0.75 + 0.1]);
            let side = unit3(cross(face, if face[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }));
            let other = cross(face, side);
            let (sn, cs) = (h(7) * std::f32::consts::TAU).sin_cos();
            let s = size * (0.75 + 0.55 * h(8));
            let flat = |a: V3| [a[0] * s, a[1] * s, a[2] * s * squat];
            let (u, v) = (add([side[0] * cs, side[1] * cs, side[2] * cs], other, sn), add([other[0] * cs, other[1] * cs, other[2] * cs], side, -sn));
            // which way it is lit: outwards from its own mass, and from the whole crown
            let w = unit3([at[0] - centre[0], at[1] - centre[1], (at[2] - centre[2]) / squat.max(0.1)]);
            let n = unit3([d[0] * 0.6 + w[0] * 0.6, d[1] * 0.6 + w[1] * 0.6, d[2] * 0.6 + w[2] * 0.5 + 0.22]);
            let shade = (0.36 + 0.36 * (d[2] * 0.5 + 0.5) + 0.26 * (w[2] * 0.5 + 0.5) + 0.30 * (out - 0.8)).clamp(0.26, 1.06);
            self.card(at, flat(u), flat(v), n, [shade, shade], 2.0);
        }
    }
    /// A broad tree: a trunk that forks, limbs out to masses of leaf, and light between them. `masses` of `each` clusters
    /// `size` across; from beside it, its limbs are there to be seen.
    fn oak(&mut self, masses: usize, each: usize, size: f32, limbs: bool, sides: usize) {
        let fork = 0.23;
        let mut m = Mesh::default();
        m.trunk(sides, if limbs { fork + 0.04 } else { 0.5 });
        if !limbs {
            // the dark inside, in place of the leaves and limbs that are not drawn
            m.ball(true, 0.63, 0.23, 0.22, false);
            for v in m.verts.iter_mut().filter(|v| v[7] > 0.5) {
                v[0] *= 0.60;
                v[1] *= 0.60;
            }
        }
        self.inside(m, if limbs { 1.0 } else { 0.42 });
        let (centre, squat) = ([0.0, 0.0, 0.54], 0.36);
        for k in 0..masses {
            let h = |j: u32| hash(k as u32, 700 + j) as f32;
            let mut d = spread(k, masses);
            d = unit3([d[0] + (h(0) - 0.5) * 0.5, d[1] + (h(1) - 0.5) * 0.5, d[2] + (h(2) - 0.5) * 0.4]);
            let out = 0.58 + 0.17 * h(3);
            let up = d[2] * if d[2] < 0.0 { 0.20 } else { 0.30 };
            let c = [d[0] * out, d[1] * out, 0.62 + up];
            let r = (0.29 + 0.12 * h(4)) * if limbs { 1.0 } else { 1.18 };
            // the limb it stands on goes out of the fork and turns up into it; the great ones carry the low outer masses
            if limbs {
                let low = fork + 0.02 + 0.16 * (d[2] * 0.5 + 0.5) + 0.05 * h(5);
                let great = 0.0125 + 0.008 * (1.0 - d[2].abs());
                self.limb([0.0, 0.0, low - 0.03], [c[0] * 0.40, c[1] * 0.40, low + (c[2] - low) * 0.42], [c[0] * 0.97, c[1] * 0.97, c[2] + 0.02], great, 0.005, 6);
            }
            self.mass(c, r, r * squat * 1.05, each, size, squat, centre, k as u32 + 1);
        }
        self.mass([0.0, 0.0, 0.67], 0.42, 0.42 * squat, each, size * 1.15, squat, centre, 40);
        if limbs {
            // and the leader, up through the middle
            self.limb([0.0, 0.0, fork], [0.03, -0.02, 0.45], [-0.04, 0.05, 0.80], 0.022, 0.006, 5);
        }
    }
    /// Brush: stems from one foot, leaves to the ground.
    fn bush(&mut self, masses: usize, each: usize, size: f32, limbs: bool) {
        let centre = [0.0, 0.0, 0.2];
        if !limbs {
            let mut m = Mesh::default();
            m.ball(false, 0.0, 0.66, 0.0, true);
            for v in m.verts.iter_mut() {
                v[0] *= 0.58;
                v[1] *= 0.58;
            }
            self.inside(m, 0.42);
        }
        for k in 0..masses {
            let h = |j: u32| hash(k as u32, 800 + j) as f32;
            let (s, c) = ((k as f32 + 0.6 * h(0)) * 2.4).sin_cos();
            // half of them round the foot, and half over those
            let low = k % 2 == 1;
            let out = if k == 0 { 0.05 } else if low { 0.52 + 0.20 * h(1) } else { 0.26 + 0.22 * h(1) };
            let at = [c * out, s * out, if low { 0.16 + 0.10 * h(2) } else { 0.48 + 0.18 * (1.0 - out) + 0.12 * h(2) }];
            if limbs && !low {
                self.limb([c * 0.03, s * 0.03, 0.0], [at[0] * 0.5, at[1] * 0.5, at[2] * 0.75], at, 0.014, 0.005, 3);
            }
            self.mass(at, (0.33 + 0.10 * h(3)) * if limbs { 1.0 } else { 1.15 }, 0.30, each, size, 0.8, centre, k as u32 + 60);
        }
    }
    /// Branches in whorls round a stem, `levels` of them of `most` branches at the foot, shorter and fewer upwards.
    fn whorls(&mut self, levels: usize, most: usize) {
        for l in 0..levels {
            let t = l as f32 / levels as f32;
            let z = 0.13 + 0.83 * t;
            let n = (most as f32 * (1.0 - 0.45 * t)).round().max(3.0) as usize;
            for k in 0..n {
                let i = (l * 16 + k) as u32;
                let r = |j: u32| hash(i, 40 + j) as f32 - 0.5;
                let a = (k as f32 + 0.5 * (l % 2) as f32 + 0.5 * r(0)) / n as f32 * std::f32::consts::TAU;
                let (s, c) = a.sin_cos();
                let long = ((1.0 - t) * 0.98 + 0.07) * (0.9 + 0.25 * r(1));
                // a branch goes out, and hangs: more the longer it is
                let fall = 0.05 + 0.09 * long + 0.03 * r(2);
                let (root, tip) = ([c * 0.02, s * 0.02, z + 0.03], [c * long, s * long, z - fall]);
                let mid = [(root[0] + tip[0]) * 0.5, (root[1] + tip[1]) * 0.5, (root[2] + tip[2]) * 0.5];
                let u = [(tip[0] - root[0]) * 0.5, (tip[1] - root[1]) * 0.5, (tip[2] - root[2]) * 0.5];
                let wide = 0.27 * long + 0.06;
                // two cards crossed along it, so that it has a breadth from every side
                for roll in [0.62f32, -0.62] {
                    let (rs, rc) = roll.sin_cos();
                    let v = [-s * wide * rc, c * wide * rc, wide * rs * 0.30];
                    let lit = 0.50 + 0.38 * t;
                    self.card(mid, u, v, unit3([c * 0.8, s * 0.8, 0.7]), [lit * 0.62, lit + 0.10], 3.0);
                }
            }
        }
        // the leader
        for (s, c) in [(0.0f32, 1.0f32), (1.0, 0.0)] {
            self.card([0.0, 0.0, 0.93], [0.0, 0.0, 0.08], [c * 0.09, s * 0.09, 0.0], [0.0, 0.0, 1.0], [0.8, 1.0], 3.0);
        }
    }
}

/// No two trees of a form are the same shape: a crown is pushed about by waves some way across it, whose place is the
/// tree's own (`seed`, its turn). `trees.wgsl` does the same (`warp`).
pub fn warp(p: [f32; 3], seed: f32) -> [f32; 3] {
    let s = seed * 57.0;
    let w = [(p[1] * 2.1 + p[2] * 3.3 + s).sin() + 0.5 * (p[2] * 7.1 - p[0] * 2.9 + s * 1.7).sin(), (p[0] * 2.3 - p[2] * 2.9 + s * 1.3).sin() + 0.5 * (p[2] * 6.3 + p[1] * 3.1 + s * 2.3).sin(), (p[0] * 1.9 + p[1] * 2.2 + s * 0.7).sin()];
    // (nothing at the stem, which stands where it stands)
    let out = (p[0] * p[0] + p[1] * p[1]).sqrt().min(0.4) * 2.5;
    [p[0] + w[0] * 0.11 * out, p[1] + w[1] * 0.11 * out, p[2] + w[2] * 0.04 * out * (p[2] * 2.5).min(1.0)]
}

/// The shape a tree of a form is drawn with, in leaf, at a level of detail.
pub fn leafy(form: usize, lod: usize) -> Leafy {
    let mut out = Leafy::default();
    let mut m = Mesh::default();
    if lod == 0 {
        match form {
            0 => out.oak(17, 34, 0.125, true, 8),
            1 => {
                m.trunk(7, 0.62);
                m.cone(8, 0.22, 0.93, 0.26, [0.42, 0.62]);
                out.inside(m, 0.62);
                out.whorls(19, 10);
            }
            _ => out.bush(13, 22, 0.145, true),
        }
        return out;
    }
    match (form, lod - 1) {
        (0, 0) => out.oak(13, 13, 0.19, false, 5),
        (0, 1) => out.oak(8, 6, 0.30, false, 3),
        (1, 0) => {
            m.trunk(6, 0.8);
            m.cone(7, 0.20, 0.95, 0.42, [0.5, 0.7]);
            out.inside(m, 0.62);
            out.whorls(11, 8);
        }
        (1, 1) => {
            m.trunk(3, 0.3);
            m.cone(6, 0.16, 0.96, 0.52, [0.55, 0.8]);
            out.inside(m, 0.75);
            out.whorls(6, 5);
        }
        (2, 0) => out.bush(10, 9, 0.21, false),
        (2, 1) => out.bush(6, 5, 0.32, false),
        _ => return Leafy::from(&mesh(form, lod)),
    }
    out
}

/// The picture a card is cut from: a cluster of leaves on its left half, a branch of needles on its right, two
/// bytes a pixel (how much of the pixel is leaf; how light that leaf is, 128 = as its tree). Every size of it
/// down to a pixel, the largest `side` high and twice that wide.
pub fn foliage(side: usize) -> Vec<(usize, usize, Vec<u8>)> {
    // drawn four times as fine and made smaller, so that a leaf's edge is an edge
    let big = side * 4;
    let mut a = vec![0f32; big * 2 * big];
    let mut l = vec![1f32; big * 2 * big];
    let mut dab = |cx: f32, cy: f32, ang: f32, long: f32, wide: f32, light: f32, half: usize| {
        let (s, c) = ang.sin_cos();
        let reach = long.max(wide) * big as f32 + 1.0;
        let (px, py) = (cx * big as f32, cy * big as f32);
        for y in (py - reach).max(0.0) as usize..((py + reach) as usize + 1).min(big) {
            for x in (px - reach).max(0.0) as usize..((px + reach) as usize + 1).min(big) {
                let (dx, dy) = ((x as f32 + 0.5 - px) / big as f32, (y as f32 + 0.5 - py) / big as f32);
                let (u, v) = ((dx * c + dy * s) / long, (dy * c - dx * s) / wide);
                // a leaf is pointed at its ends
                if u.abs() < 1.0 && v.abs() < (1.0 - u * u).powf(0.8) {
                    let k = y * big * 2 + half * big + x;
                    a[k] = 1.0;
                    l[k] = light * (1.0 - 0.18 * (1.0 - v.abs()).powi(6)) * (0.94 + 0.12 * v.signum() * 0.5);
                }
            }
        }
    };
    let h = |i: usize, k: u32| hash(i as u32, 300 + k) as f32;
    for i in 0..120 {
        // thick in the middle, loose at the edge
        let (r, t) = (h(i, 0).powf(0.62) * 0.41, h(i, 1) * std::f32::consts::TAU);
        let (x, y) = (0.5 + r * t.cos(), 0.5 + r * t.sin());
        dab(x, y, t + (h(i, 2) - 0.5) * 2.4, 0.062 + 0.03 * h(i, 3), 0.026 + 0.014 * h(i, 4), 0.72 + 0.5 * h(i, 5) * (0.6 + r), 0);
    }
    for i in 0..230 {
        // a branch along the middle from the left, its twigs fanning out and shortening to the tip
        let x = 0.02 + 0.86 * (i as f32 / 230.0);
        let up = if i % 2 == 0 { 1.0 } else { -1.0f32 };
        let room = (0.44 * (1.0 - x).powf(0.55) * (x * 6.0).min(1.0)).max(0.03) * (0.72 + 0.5 * h(i, 7));
        let ang = (0.95 - 0.35 * x + (h(i, 8) - 0.5) * 0.35) * up;
        dab(x + room * 0.5 * ang.cos(), 0.5 + room * 0.5 * ang.sin(), ang, room * 0.56, 0.0095, 0.74 + 0.5 * h(i, 9), 1);
    }
    dab(0.46, 0.5, 0.0, 0.46, 0.014, 0.55, 1);
    let mut out = Vec::new();
    let (mut w, mut hh) = (big * 2, big);
    loop {
        if hh <= side {
            out.push((w, hh, (0..w * hh).flat_map(|k| [(a[k] * 255.0) as u8, (l[k] * 128.0).min(255.0) as u8]).collect()));
        }
        if hh == 1 {
            break;
        }
        let (nw, nh) = (w / 2, hh / 2);
        let (mut na, mut nl) = (vec![0f32; nw * nh], vec![0f32; nw * nh]);
        for y in 0..nh {
            for x in 0..nw {
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| (y * 2 + j) * w + x * 2 + i);
                let sum: f32 = four.iter().map(|&k| a[k]).sum();
                na[y * nw + x] = sum * 0.25;
                nl[y * nw + x] = if sum > 1e-4 { four.iter().map(|&k| a[k] * l[k]).sum::<f32>() / sum } else { 1.0 };
            }
        }
        (a, l, w, hh) = (na, nl, nw, nh);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_the_nearer_crown_and_misses_the_gap() {
        let tree = |x: f64, h: f32, r: f32, form: u8| Tree { x, y: 0.0, z: 100.0, h, r, form, tint: [0; 3], src: 0, id: 1 };
        let trees = [tree(50.0, 40.0, 10.0, 0), tree(120.0, 80.0, 12.0, 1), tree(200.0, 6.0, 0.5, 2)];
        // level, at the height of the first crown's middle (100 + 0.6 x 40), along the row
        let hit = pick(&trees, 0.0, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(hit.0, 0);
        assert!((hit.1 - (50.0 - 9.0)).abs() < 1e-9, "the crown is drawn nine tenths of its radius wide: {}", hit.1);
        // above the first tree's top and it is the conifer behind, two thirds as wide
        let over = pick(&trees, 0.0, [0.0, 0.0, 148.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(over.0, 1);
        assert!((over.1 - (120.0 - 12.0 * 0.9 * 0.67)).abs() < 1e-9, "{}", over.1);
        // beside the row by more than any crown: nothing; and nothing beyond `far`
        assert_eq!(pick(&trees, 0.0, [0.0, 20.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        assert_eq!(pick(&trees, 0.0, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 30.0), None);
        // straight down on the sapling: it is a yard thick whatever its crown, and met at its top
        let down = pick(&trees, 0.0, [200.5, 0.0, 500.0], [0.0, 0.0, -1.0], 1.0, 1e4).unwrap();
        assert_eq!(down.0, 2);
        assert!(down.1 > 500.0 - 106.01 && down.1 < 500.0 - 103.0, "{}", down.1);
        // heights stretch with the ground's: at twice the relief the first crown's middle is at 248
        assert_eq!(pick(&trees, 0.0, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 2.0, 1e4), None);
        assert_eq!(pick(&trees, 0.0, [0.0, 0.0, 248.0], [1.0, 0.0, 0.0], 2.0, 1e4).map(|h| h.0), Some(0));
        // a tree too short to be shown is not met: the ray goes on to the next, or to nothing
        assert_eq!(pick(&trees, 50.0, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4).map(|h| h.0), Some(1));
        assert_eq!(pick(&trees, 90.0, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        assert_eq!((form_name(0), form_name(1), form_name(2)), ("Broadleaf", "Conifer", "Brush"));
    }

    fn tree(x: f64, y: f64, form: u8) -> Tree {
        Tree { x, y, z: 1400.25, h: 46.3, r: 12.5, form, tint: [64, 51, 51], src: 0, id: 1 }
    }

    #[test]
    fn the_table_round_trips_to_its_own_steps() {
        let o = [6_368_100.0, 2_122_800.0];
        let t = Trees { list: vec![tree(o[0] + 2811.5, o[1] + 4438.0, 0), Tree { z: 1326.4, h: 6.0, r: 1.75, form: 2, tint: [0, 0, 0], src: 1, id: 2, ..tree(o[0] + 9000.0, o[1] + 12.5, 2) }, Tree { src: 9, id: 66, ..tree(o[0], o[1], 1) }] };
        let b = t.to_bytes(o).unwrap();
        assert_eq!(b.len(), 28 + 3 * 14);
        let back = Trees::from_bytes(&b).unwrap();
        for (a, c) in t.list.iter().zip(&back.list) {
            assert!((a.x - c.x).abs() < 1e-9 && (a.y - c.y).abs() < 1e-9 && (a.z - c.z).abs() <= 0.026 && (a.h - c.h).abs() <= 0.051 && a.r == c.r && a.form == c.form && a.tint == c.tint, "{a:?} {c:?}");
        }
        // which survey found each is kept; one that is not of the two is not known, and nor is any of a table written before it was
        assert_eq!(back.list.iter().map(|t| SOURCES.get(t.src as usize).is_some()).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!((back.list[0].src, back.list[1].src), (0, 1));
        // and so is each one's number, over those the table had and this has not; out of order, it is not written
        assert_eq!(back.list.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2, 66]);
        assert!(Trees { list: vec![tree(o[0], o[1], 0), tree(o[0], o[1], 0)] }.to_bytes(o).is_err());
        let mut old = b.clone();
        old[28 + 13] = 0;
        assert!(SOURCES.get(Trees::from_bytes(&old).unwrap().list[0].src as usize).is_none());
        // a table that is not one, or is cut short, is refused; a tree off the lattice cannot be written
        assert!(Trees::from_bytes(&b[..b.len() - 1]).is_err() && Trees::from_bytes(b"nope").is_err());
        assert!(Trees { list: vec![tree(o[0] - 10.0, o[1], 0)] }.to_bytes(o).is_err());
        assert_eq!(Trees::from_bytes(&Trees::default().to_bytes(o).unwrap()).unwrap().list.len(), 0);
    }

    #[test]
    fn the_colour_is_the_current_apps() {
        // js/trees.js `hash`, run in node: these are its values, to the last bit
        for (i, k, js) in [(0, 7, 0.6164100945461541), (24309, 11, 0.5586681375280023), (12345, 3, 0.7810060940682888), (5, 7, 0.9253860055468976), (5, 11, 0.2515765072312206)] {
            assert_eq!(hash(i, k).to_bits(), f64::to_bits(js), "hash({i}, {k}) = {}", hash(i, k));
        }
        // and `rgbOf` for a broadleaf whose photograph reads 64, 51, 51, and for a conifer with no photograph
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-9);
        let c = colour(&tree(0.0, 0.0, 0), 0);
        assert!(near(c, [86.9169954271114, 97.80935867299316, 59.17219857389008]), "{c:?}");
        let c = colour(&Tree { tint: [0, 0, 0], ..tree(0.0, 0.0, 1) }, 5);
        assert!(near(c, [59.556700428484575, 95.48679369762539, 64.21059121166809]), "{c:?}");
    }

    #[test]
    fn trees_are_sorted_into_cells_and_forms() {
        let t = Trees { list: vec![tree(600.0, 100.0, 2), tree(10.0, 10.0, 1), tree(20.0, 500.0, 0), tree(1000.0, 1000.0, 1), tree(30.0, 30.0, 1), tree(700.0, 20.0, 0)] };
        let (order, cells) = cells(&t);
        assert_eq!(cells.len(), 3);
        // cell (0,0): one broadleaf, two conifers, no brush
        assert_eq!((cells[0].rect, cells[0].first), ([0.0, 0.0, 512.0, 512.0], [0, 1, 3, 3]));
        assert_eq!(order[..3], [2, 1, 4]);
        // cell (1,0): a broadleaf and a brush, no conifer between
        assert_eq!((cells[1].rect[0], cells[1].first), (512.0, [3, 4, 4, 5]));
        assert_eq!(cells[2].first, [5, 5, 6, 6]);
        assert_eq!(cells[0].z, [1400.25, 1400.25 + 46.3]);
        // every tree is in exactly one cell's ranges, inside its square
        let mut seen = vec![0; t.list.len()];
        for c in &cells {
            for k in c.first[0]..c.first[FORMS] {
                let tr = &t.list[order[k as usize] as usize];
                assert!(tr.x >= c.rect[0] && tr.x < c.rect[2] && tr.y >= c.rect[1] && tr.y < c.rect[3]);
                seen[order[k as usize] as usize] += 1;
            }
            for f in 0..FORMS {
                assert!((c.first[f]..c.first[f + 1]).all(|k| t.list[order[k as usize] as usize].form as usize == f));
            }
        }
        assert!(seen.iter().all(|&n| n == 1));
        assert_eq!([lod(100.0, 1.0), lod(300.0, 1.0), lod(1000.0, 1.0), lod(5000.0, 1.0), lod(160.0, 0.5)], [0, 1, 2, 3, 1]);
    }

    #[test]
    fn a_least_height_is_the_start_of_every_run_and_the_table_of_it_says_the_same_trees() {
        let at = |x: f64, h: f32, form: u8, src: u8| Tree { h, src, ..tree(x, 20.0, form) };
        let mut t = Trees { list: vec![at(10.0, 12.0, 0, 0), at(20.0, 40.0, 0, 0), at(30.0, 39.9, 0, 0), at(40.0, 71.3, 1, 1), at(50.0, 55.0, 0, 1), at(600.0, 41.0, 2, 9), at(610.0, 8.0, 2, 0)] };
        t.list.iter_mut().enumerate().for_each(|(i, t)| t.id = i as u32 + 1 + (i as u32 >= 5) as u32);
        let (order, cells) = cells(&t);
        // within a form the tallest comes first
        assert_eq!(order, [4, 1, 2, 0, 3, 5, 6]);
        for least in [0.0, 12.0, 39.95, 40.0, 41.0, 60.0, 500.0] {
            let runs: Vec<u32> = cells.iter().flat_map(|c| { let e = taller(&t.list, &order, c, least); (0..FORMS).flat_map(move |f| c.first[f]..e[f]).collect::<Vec<_>>() }).map(|k| order[k as usize]).collect();
            let mut got = runs.clone();
            got.sort();
            let want: Vec<u32> = (0..t.list.len() as u32).filter(|&i| tall(&t.list[i as usize], least)).collect();
            assert_eq!(got, want, "{least} ft");
            assert_eq!(by_form(&t.list, least).iter().sum::<usize>(), want.len());
            assert_eq!(csv(&t.list, least).lines().count(), want.len() + 1);
        }
        assert_eq!(by_form(&t.list, 40.0), [2, 1, 1]);
        // forty is forty however a tenth of a foot is held
        assert!(tall(&at(0.0, 400.0 * 0.1, 0, 0), 40.0) && !tall(&at(0.0, 399.0 * 0.1, 0, 0), 40.0));
        let c = csv(&t.list, 41.0);
        let rows: Vec<&str> = c.lines().collect();
        assert_eq!(rows[0], "id,easting_ft,northing_ft,height_ft,crown_diameter_ft,form,ground_elev_ft,source");
        assert_eq!(rows[1], "4,40.0,20.0,71.3,25.0,conifer,1400.25,\"USGS 3DEP lidar (public)\"");
        assert_eq!(rows[3], "7,600.0,20.0,41.0,25.0,brush,1400.25,", "a survey that is not known is left empty");
    }

    #[test]
    fn every_shape_is_closed_enough_to_draw_and_faces_outwards() {
        let mut most = 0;
        for form in 0..FORMS {
            let mut last = usize::MAX;
            for l in 0..LODS {
                let m = mesh(form, l);
                assert!(!m.idx.is_empty() && m.idx.len() % 3 == 0 && m.idx.iter().all(|&i| (i as usize) < m.verts.len()), "{form} {l}");
                // a farther level is never heavier
                assert!(m.idx.len() <= last, "{form} {l}: {} > {last}", m.idx.len());
                last = m.idx.len();
                most = most.max(m.idx.len() / 3);
                for v in &m.verts {
                    assert!(v[2] >= -1e-3 && v[2] <= 1.2 && (v[3] * v[3] + v[4] * v[4] + v[5] * v[5] - 1.0).abs() < 1e-3 && v[6] > 0.3 && v[6] <= 1.0, "{form} {l} {v:?}");
                }
                // each face's own winding points the way its corners' normals do: out
                for t in m.idx.chunks_exact(3) {
                    let [a, b, c] = [m.verts[t[0] as usize], m.verts[t[1] as usize], m.verts[t[2] as usize]];
                    let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                    let face = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                    let n = [a[3] + b[3] + c[3], a[4] + b[4] + c[4], a[5] + b[5] + c[5]];
                    assert!(face[0] * n[0] + face[1] * n[1] + face[2] * n[2] > 0.0, "{form} {l}: a face is wound inwards");
                }
            }
        }
        assert!(most <= 100, "the heaviest shape is {most} triangles");
    }

    #[test]
    fn a_tree_in_leaf_stays_in_its_own_space_and_costs_what_a_gpu_can_carry() {
        for form in 0..FORMS {
            let mut last = usize::MAX;
            for l in 0..LODS {
                let m = leafy(form, l);
                assert!(m.verts.len() < 4096 && m.idx.len() % 3 == 0 && m.idx.iter().all(|&i| (i as usize) < m.verts.len()), "{form} {l}");
                assert!(m.idx.len() <= last, "{form} {l}: a farther level is never heavier");
                last = m.idx.len();
                // (beside the eye there are a few dozen; near it, some hundreds)
                assert!(m.idx.len() / 3 <= if l == 0 { 3600 } else { 900 }, "{form} {l}: {} triangles", m.idx.len() / 3);
                for v in &m.verts {
                    // a crown is a unit out at its widest, less than half as much again with its leaves, and stands on the ground
                    assert!(v[0].hypot(v[1]) < 1.5 && v[2] >= -1e-3 && v[2] < 1.45, "{form} {l} {v:?}");
                    assert!(((v[3] * v[3] + v[4] * v[4] + v[5] * v[5]) - 1.0).abs() < 1e-3 && v[6] > 0.2 && v[6] <= 1.1, "{form} {l} {v:?}");
                    assert!((0.0..=1.0).contains(&v[8]) && (0.0..=1.0).contains(&v[9]));
                }
            }
        }
        assert_eq!(leafy(0, 0), leafy(0, 0), "the same tree every time it is made");
    }

    #[test]
    fn no_two_crowns_are_the_same_and_every_stem_stands_where_it_stands() {
        for s in [0.0f32, 0.31, 0.77] {
            assert_eq!(warp([0.0, 0.0, 0.4], s), [0.0, 0.0, 0.4]);
        }
        let p = [0.8, -0.3, 0.6];
        let (a, b) = (warp(p, 0.2), warp(p, 0.6));
        let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
        assert!(far(a, b) > 0.03 && far(a, p) < 0.3 && far(b, p) < 0.3);
    }

    #[test]
    fn the_leaves_picture_has_every_size_and_holds_its_leaf_through_them() {
        let f = foliage(64);
        assert_eq!(f.iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), [(128, 64), (64, 32), (32, 16), (16, 8), (8, 4), (4, 2), (2, 1)]);
        let share = |p: &(usize, usize, Vec<u8>), half: usize| {
            let (w, h) = (p.0 / 2, p.1);
            (0..w * h).map(|k| p.2[((k / w) * p.0 + half * w + k % w) * 2] as f64).sum::<f64>() / (w * h) as f64 / 255.0
        };
        for half in 0..2 {
            let first = share(&f[0], half);
            assert!((0.25..0.75).contains(&first), "half {half}: {first} of the card is leaf");
            assert!(f.iter().all(|p| (share(p, half) - first).abs() < 0.03), "half {half}");
            // nothing touches the card's far edge: a cluster is not cut off square
            assert!((0..64).all(|y| f[0].2[(y * 128 + half * 64 + 63) * 2] < 200));
        }
    }
}
