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
pub const LODS: usize = 3;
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
}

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
        for t in &self.list {
            out.extend_from_slice(&q((t.x - origin[0]) / XY_FT, "a tree stands off the table's lattice")?.to_le_bytes());
            out.extend_from_slice(&q((t.y - origin[1]) / XY_FT, "a tree stands off the table's lattice")?.to_le_bytes());
            out.extend_from_slice(&q(((t.z - zbase) / Z_FT) as f64, "a tree's ground is out of the table's range")?.to_le_bytes());
            out.extend_from_slice(&q((t.h / H_FT) as f64, "a tree is taller than the table holds")?.to_le_bytes());
            out.push(q((t.r / R_FT) as f64, "a crown is wider than the table holds")?.min(255) as u8);
            out.push(t.form.min(FORMS as u8 - 1));
            out.extend_from_slice(&t.tint);
            out.push(0);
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
        let list = b[28..]
            .chunks_exact(RECORD)
            .map(|r| Tree {
                x: origin[0] + u(r, 0) as f64 * XY_FT,
                y: origin[1] + u(r, 2) as f64 * XY_FT,
                z: zbase + u(r, 4) as f32 * Z_FT,
                h: u(r, 6) as f32 * H_FT,
                r: r[8] as f32 * R_FT,
                form: r[9].min(FORMS as u8 - 1),
                tint: [r[10], r[11], r[12]],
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

/// The table's trees sorted by cell and, within a cell, by form: the order to
/// lay them out in (indices into the table), and the cells.
pub fn cells(trees: &Trees) -> (Vec<u32>, Vec<Cell>) {
    let key = |t: &Tree| ((t.y / CELL_FT).floor() as i64, (t.x / CELL_FT).floor() as i64, t.form.min(FORMS as u8 - 1));
    let mut order: Vec<u32> = (0..trees.list.len() as u32).collect();
    order.sort_by_key(|&i| key(&trees.list[i as usize]));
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
/// sapling can still be pointed at.
pub fn pick(trees: &[Tree], o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64)> {
    let plan = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let mut best: Option<(usize, f64)> = None;
    for (i, t) in trees.iter().enumerate() {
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

/// The level of detail for trees `dist` feet from the eye: 0 near, 1 middle,
/// 2 far. `detail` scales the distances (1 on a GPU; less on a renderer that
/// counts triangles).
pub fn lod(dist: f64, detail: f64) -> usize {
    if dist < 450.0 * detail {
        0
    } else if dist < 1600.0 * detail {
        1
    } else {
        2
    }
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
    match (form, lod) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ray_meets_the_nearer_crown_and_misses_the_gap() {
        let tree = |x: f64, h: f32, r: f32, form: u8| Tree { x, y: 0.0, z: 100.0, h, r, form, tint: [0; 3] };
        let trees = [tree(50.0, 40.0, 10.0, 0), tree(120.0, 80.0, 12.0, 1), tree(200.0, 6.0, 0.5, 2)];
        // level, at the height of the first crown's middle (100 + 0.6 x 40), along the row
        let hit = pick(&trees, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(hit.0, 0);
        assert!((hit.1 - (50.0 - 9.0)).abs() < 1e-9, "the crown is drawn nine tenths of its radius wide: {}", hit.1);
        // above the first tree's top and it is the conifer behind, two thirds as wide
        let over = pick(&trees, [0.0, 0.0, 148.0], [1.0, 0.0, 0.0], 1.0, 1e4).unwrap();
        assert_eq!(over.0, 1);
        assert!((over.1 - (120.0 - 12.0 * 0.9 * 0.67)).abs() < 1e-9, "{}", over.1);
        // beside the row by more than any crown: nothing; and nothing beyond `far`
        assert_eq!(pick(&trees, [0.0, 20.0, 124.0], [1.0, 0.0, 0.0], 1.0, 1e4), None);
        assert_eq!(pick(&trees, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 1.0, 30.0), None);
        // straight down on the sapling: it is a yard thick whatever its crown, and met at its top
        let down = pick(&trees, [200.5, 0.0, 500.0], [0.0, 0.0, -1.0], 1.0, 1e4).unwrap();
        assert_eq!(down.0, 2);
        assert!(down.1 > 500.0 - 106.01 && down.1 < 500.0 - 103.0, "{}", down.1);
        // heights stretch with the ground's: at twice the relief the first crown's middle is at 248
        assert_eq!(pick(&trees, [0.0, 0.0, 124.0], [1.0, 0.0, 0.0], 2.0, 1e4), None);
        assert_eq!(pick(&trees, [0.0, 0.0, 248.0], [1.0, 0.0, 0.0], 2.0, 1e4).map(|h| h.0), Some(0));
        assert_eq!((form_name(0), form_name(1), form_name(2)), ("Broadleaf", "Conifer", "Brush"));
    }

    fn tree(x: f64, y: f64, form: u8) -> Tree {
        Tree { x, y, z: 1400.25, h: 46.3, r: 12.5, form, tint: [64, 51, 51] }
    }

    #[test]
    fn the_table_round_trips_to_its_own_steps() {
        let o = [6_368_100.0, 2_122_800.0];
        let t = Trees { list: vec![tree(o[0] + 2811.5, o[1] + 4438.0, 0), Tree { z: 1326.4, h: 6.0, r: 1.75, form: 2, tint: [0, 0, 0], ..tree(o[0] + 9000.0, o[1] + 12.5, 2) }, tree(o[0], o[1], 1)] };
        let b = t.to_bytes(o).unwrap();
        assert_eq!(b.len(), 28 + 3 * 14);
        let back = Trees::from_bytes(&b).unwrap();
        for (a, c) in t.list.iter().zip(&back.list) {
            assert!((a.x - c.x).abs() < 1e-9 && (a.y - c.y).abs() < 1e-9 && (a.z - c.z).abs() <= 0.026 && (a.h - c.h).abs() <= 0.051 && a.r == c.r && a.form == c.form && a.tint == c.tint, "{a:?} {c:?}");
        }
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
        assert_eq!([lod(100.0, 1.0), lod(1000.0, 1.0), lod(5000.0, 1.0), lod(300.0, 0.5)], [0, 1, 2, 1]);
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
}
