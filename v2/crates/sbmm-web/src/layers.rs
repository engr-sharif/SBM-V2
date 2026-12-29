//! Vector layers on the GPU.
//!
//! A layer is geometry that is RESIDENT: three instance buffers (line boxes,
//! fill prisms, point symbols — `sbmm-core/src/drape.rs`) and a block of
//! style. Switching a layer on or off, or changing its opacity, changes
//! nothing on the GPU but which ranges are drawn: there is no rebuild.
//!
//! The layers are drawn after the ground in their own pass, which has no depth
//! buffer of its own and READS how deep the ground is at each pixel, which the
//! ground wrote into a second target as it was drawn (`decal.wgsl`).

use bytemuck::{Pod, Zeroable};
use sbmm_core::catalog::{colour, Catalog, LayerDecl};
use sbmm_core::batch::{self, Cell};
use sbmm_core::drape::{self, FillInst, Laid, LineInst, PointInst};
use sbmm_core::camera::{Camera, View};
use sbmm_core::glam::{DVec2, DVec3, Vec3};
use sbmm_core::labels::{self, Label};
use sbmm_core::rig::Surface;
use sbmm_core::vector::{Index, VectorLayer};

const CLASSES: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Style {
    stroke: [[f32; 4]; CLASSES],
    line: [[f32; 4]; CLASSES],
    fill: [[f32; 4]; CLASSES],
    pcol: [[f32; 4]; CLASSES],
    pout: [[f32; 4]; CLASSES],
    pt: [[f32; 4]; CLASSES],
    opts: [f32; 4],
}

/// sRGB bytes to the linear colour the shaders work in (alpha stays straight).
pub fn linear(c: [u8; 4]) -> [f32; 4] {
    let f = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2]), c[3] as f32 / 255.0]
}

fn shape_id(name: &str) -> f32 {
    match name {
        "square" => 1.0,
        "triangle" => 2.0,
        "diamond" => 3.0,
        "cross" => 4.0,
        "ring" => 5.0,
        "well" => 6.0,
        "boring" => 7.0,
        _ => 0.0,
    }
}

/// A class's colour as the user has set it: the new hue, at the opacity the class was drawn with.
fn tinted(own: [u8; 4], tint: Option<[u8; 4]>) -> [u8; 4] {
    tint.map_or(own, |t| [t[0], t[1], t[2], own[3]])
}

/// What a layer's shaders read: each class's colours and sizes. A class the
/// user has put away (`away`, a bit a class) keeps its place and draws nothing;
/// one given another colour (`tints`) is drawn in it.
fn style_of(decl: &LayerDecl, opacity: f32, away: u16, tints: &[(usize, String)]) -> Style {
    let mut s = Style::zeroed();
    for (i, c) in decl.classes.iter().take(CLASSES).enumerate() {
        if away >> i & 1 == 1 {
            continue;
        }
        let tint = tints.iter().find(|t| t.0 == i).and_then(|t| colour(&t.1));
        if let Some(st) = &c.stroke {
            s.stroke[i] = linear(tinted(colour(&st.color).unwrap_or([255, 255, 255, 255]), tint));
            let dash = st.dash.unwrap_or([0.0, 0.0]);
            s.line[i] = [st.width, st.casing, dash[0], dash[1]];
        }
        if let Some(f) = &c.fill {
            s.fill[i] = linear(tinted(colour(f).unwrap_or([0, 0, 0, 0]), tint));
        }
        if let Some(p) = &c.point {
            s.pcol[i] = linear(tinted(colour(&p.color).unwrap_or([255, 255, 255, 255]), tint));
            s.pout[i] = linear(p.outline.as_deref().and_then(colour).unwrap_or([16, 22, 26, 255]));
            s.pt[i] = [p.size, shape_id(&p.shape), 0.0, 0.0];
        }
        // a line that is water moving: how fast its pattern runs (the third number of a class's symbol, which a symbol does not use)
        s.pt[i][2] = c.stroke.as_ref().map_or(0.0, |st| st.flow);
    }
    s.opts = [opacity, 0.0, 0.0, 0.0];
    // lines at levels of their own take another colour where they cross a design's surface; one the user has given holds there too
    if let Some(c) = decl.level.as_deref().and_then(|l| tints.first().and_then(|t| colour(&t.1)).or(colour(l))) {
        s.opts[1..].copy_from_slice(&linear(c)[..3]);
    }
    s
}

/// A layer whose geometry has arrived.
struct Loaded {
    vector: VectorLayer,
    index: Index,
    /// The linework at each level of detail, finest first: level 0 is every
    /// segment; the others are reduced for far views (`REDUCED_AT`) and exist
    /// only for a layer of a great many segments. A level is built the first
    /// time a view calls for it.
    lines: Vec<Level>,
    /// The level this frame draws.
    line_level: Option<usize>,
    segments: usize,
    fills: Option<Batch<FillInst>>,
    points: Option<Batch<PointInst>>,
    /// The layer's distinct names, and for each named feature `(feature, name, anchor)`.
    texts: Vec<(String, String)>,
    named: Vec<(u32, u32, [f64; 2])>,
    /// The ground under each anchor (unscaled feet), and whether it must be found again.
    named_z: Vec<Option<f32>>,
    named_stale: bool,
    /// The picture of the names, and where each name is in it: `[u, v, w, h]` of
    /// the texture and `[w, h]` in CSS pixels.
    atlas: Option<(wgpu::BindGroup, Vec<([f32; 4], [f32; 2])>)>,
    /// Whether any of its lines is water moving (a class with a `flow`).
    flows: bool,
    /// The elevation each feature carries, for a layer that has them (a design's: a contour's level, a low
    /// point's height); empty for every other. Its lines lie AT them where the layer says so (`decl.level`).
    z: Vec<Option<f64>>,
}

struct Level {
    /// Feet: no vertex left out is further than this from the line drawn.
    tol: f64,
    state: LevelState,
}

enum LevelState {
    Unbuilt,
    /// Reducing to this tolerance leaves nearly as many segments: the next finer level is drawn instead.
    NotWorth,
    Built(Batch<LineInst>),
}

/// A layer with at least this many segments is also kept reduced, at these
/// tolerances (feet).
const REDUCE_FROM: usize = 1500;
const REDUCED_AT: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

/// Instances on the GPU, arranged by place (`sbmm_core::batch`) and LAID ON
/// THE GROUND BY NEED: a cell is laid the first time it is in view, and again
/// when the ground under it has changed; a frame draws the runs of laid cells
/// the view can see. So a layer of half a million segments costs, when it
/// arrives, one sort; and a frame, what is in view.
struct Batch<T: Laid> {
    inst: Vec<T>,
    /// A cell's heights are those of what has been laid in it (none: `lo > hi`).
    cells: Vec<Cell>,
    /// Per cell: `LAID`, `STALE`.
    state: Vec<u8>,
    buf: wgpu::Buffer,
    /// This frame's runs.
    runs: Vec<(u32, u32)>,
}

const LAID: u8 = 1;
const STALE: u8 = 2;
/// About this many instances to a cell.
const PER_CELL: usize = 192;

/// What one frame may spend laying instances on the ground, and what it asks.
pub struct Laying<'a> {
    pub queue: &'a wgpu::Queue,
    pub origin: [f64; 2],
    pub ground: &'a dyn Surface,
    /// True once this frame's time for it is spent.
    pub spent: &'a dyn Fn() -> bool,
    /// Is a box (pack-relative feet, unscaled heights) in view? `None` heights: not known yet.
    pub seen: &'a dyn Fn(&[f32; 4], Option<(f32, f32)>) -> bool,
    /// Set when something in view could not be laid in time: another frame is owed.
    pub more: bool,
    pub laid: u32,
}

impl<T: Laid> Batch<T> {
    fn new(device: &wgpu::Device, label: &str, mut inst: Vec<T>) -> Option<Batch<T>> {
        if inst.is_empty() {
            return None;
        }
        let cells = batch::arrange(&mut inst, |i| { let f = i.footprint(); ([f[0], f[1], f32::INFINITY], [f[2], f[3], f32::NEG_INFINITY]) }, PER_CELL);
        // room for all of it, and nothing in it yet: a cell's instances go up when the cell is laid,
        // and no cell is drawn before that
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: std::mem::size_of_val(&inst[..]) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        Some(Batch { state: vec![0; cells.len()], inst, cells, buf, runs: Vec::new() })
    }

    /// This frame's runs: the cells in view, laid first where they need it and
    /// there is time. A cell never laid is not drawn until it is; one that is
    /// only stale is drawn as it was. Returns how many instances will be drawn.
    fn prepare(&mut self, lay: &mut Laying) -> u32 {
        let (cells, state, inst, buf) = (&mut self.cells, &mut self.state, &mut self.inst, &self.buf);
        let size = std::mem::size_of::<T>();
        self.runs.clear();
        let mut drawn = 0;
        for i in 0..cells.len() {
            let c = cells[i];
            let known = (state[i] & LAID != 0).then_some((c.lo[2], c.hi[2]));
            // laid and nothing in it has ground: nothing to draw, until the ground there changes
            if known.is_some_and(|z| z.0 > z.1) && state[i] & STALE == 0 {
                continue;
            }
            if !(lay.seen)(&[c.lo[0], c.lo[1], c.hi[0], c.hi[1]], known.filter(|z| z.0 <= z.1)) {
                continue;
            }
            if state[i] != LAID {
                if (lay.spent)() {
                    lay.more = true;
                } else {
                    let r = c.first as usize..(c.first + c.count) as usize;
                    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                    for x in &mut inst[r.clone()] {
                        x.lay(lay.origin, lay.ground);
                        if let Some(z) = x.heights() {
                            lo = lo.min(z.0);
                            hi = hi.max(z.1);
                        }
                    }
                    cells[i].lo[2] = lo;
                    cells[i].hi[2] = hi;
                    state[i] = LAID;
                    lay.queue.write_buffer(buf, (r.start * size) as u64, bytemuck::cast_slice(&inst[r]));
                    lay.laid += c.count;
                }
            }
            if state[i] & LAID != 0 && cells[i].lo[2] <= cells[i].hi[2] {
                match self.runs.last_mut() {
                    Some(r) if r.0 + r.1 == c.first => r.1 += c.count,
                    _ => self.runs.push((c.first, c.count)),
                }
                drawn += c.count;
            }
        }
        drawn
    }

    /// The ground has changed inside `rect` (pack-relative feet).
    fn ground_changed(&mut self, rect: &[f32; 4]) {
        for (c, s) in self.cells.iter().zip(&mut self.state) {
            if *s & LAID != 0 && c.lo[0] <= rect[2] && c.hi[0] >= rect[0] && c.lo[1] <= rect[3] && c.hi[1] >= rect[1] {
                *s |= STALE;
            }
        }
    }
}

/// Whose a place snapped to is: its name (its layer's, if it has none), and
/// — when it is one of the user's own features — which, for the store to name.
pub struct Owner {
    pub name: String,
    pub own: Option<u32>,
}

/// Where an aimed point snapped to (`Layers::snap`). A crossing of two
/// different things has a second owner.
pub struct Snapped {
    pub at: [f64; 2],
    pub kind: sbmm_core::snap::Kind,
    pub of: Owner,
    pub with: Option<Owner>,
}

/// The ids of the engine's own layers: the user's features, and the sketch in hand.
pub const WORK: &str = "mywork/features";
pub const SKETCH: &str = "mywork/sketch";
/// What the raindrops' runs have beside their lines: pipes, ponds, where each set down.
/// It goes on and off with the user's features and is not listed apart from them.
pub const WATER: &str = "mywork/water";
/// A layer of the engine's own that the layer tree does not list and the pick does not answer for.
pub fn unlisted(id: &str) -> bool {
    id == SKETCH || id == WATER || id == WELL_NAMES || id == WATER_NAMES
}
/// The groundwater's names, which stand at elevations of their own: a well with the level in it, a contour of the table.
pub const WELL_NAMES: &str = "mywork/gw_wells";
pub const WATER_NAMES: &str = "mywork/gw_contours";
/// Pixels a second along a line of moving water. The clock is wrapped at
/// `FLOW_WRAP_S` seconds, where the beads (45 px apart) are back where they were.
pub const FLOW_PX: f32 = 45.0;
pub const FLOW_WRAP_S: f64 = 4096.0;
const RUN: &str = "#4FC3F7";
const HERE: &str = "#3D9BFF";
const FENCE: &str = "#C9A7FF";
/// A redline: a mark-up is red, whatever it is drawn over.
const REDLINE: &str = "#FF4D4D";
const PIPE: &str = "#7FA7C9";
/// The mark of a snap: the colour of the ring a snapped vertex has always had.
const SNAP: &str = "#FFD166";

/// The sketch's class for the mark of a snap of each kind: a ring on a point
/// or a vertex, a triangle on a midpoint, a cross on a crossing, a square at
/// the foot of a perpendicular, a diamond on the nearest point of a line.
pub fn snap_class(kind: sbmm_core::snap::Kind) -> u16 {
    use sbmm_core::snap::Kind;
    match kind {
        Kind::Point | Kind::End => 3,
        Kind::Midpoint => 9,
        Kind::Intersection => 10,
        Kind::Perpendicular => 11,
        Kind::Nearest => 12,
    }
}

/// Their declarations. Classes: 0 a line, 1 an area, 2 a point (`sbmm_core::work::Store::layer`);
/// the sketch has a fourth, the mark the page points with, a fifth where the
/// device is, and a sixth for how far off that may be. Its last four are the
/// marks of a snap that is not to a point (`snap_class`): a point or a vertex
/// snapped to is marked with the fourth, the ring, as it always was.
fn own_layers() -> Vec<LayerDecl> {
    use sbmm_core::catalog::{Class, Stroke, Symbol};
    let class = |name: &str, color: &str, width: f32, fill: Option<&str>, point: Option<(&str, f32)>, dash: Option<[f32; 2]>, labelled: bool| Class {
        name: name.into(),
        stroke: Some(Stroke { color: color.into(), width, casing: 1.2, dash, flow: 0.0 }),
        fill: fill.map(String::from),
        point: point.map(|(shape, size)| Symbol { shape: shape.into(), size, color: color.into(), outline: Some("#0D1215".into()) }),
        labelled,
        naming: None,
    };
    let decl = |id: &str, label: &str, classes: Vec<Class>, priority: f32| LayerDecl {
        id: id.into(),
        group: "mywork".into(),
        sub: None,
        label: label.into(),
        on: true,
        chunk: String::new(),
        props: None,
        classes,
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
        label_priority: priority,
        provenance: None,
    };
    use sbmm_core::catalog::Naming;
    // a pond is named once it is big enough on the view to be read; a pipe, as a note
    let named = |mut c: Class, style: &str, min_px: f32| {
        c.naming = Some(Naming { style: style.into(), min_px, ..Default::default() });
        c
    };
    // where the device says it is: a dot with a light edge, and under it the circle it could be anywhere in
    let here = |mut c: Class| {
        if let Some(p) = c.point.as_mut() {
            p.outline = Some("#FFFFFF".into());
        }
        c
    };
    // water moving: a raindrop's run over the ground, and its legs through the pipes
    let flowing = |mut c: Class| {
        if let Some(st) = c.stroke.as_mut() {
            st.flow = FLOW_PX;
        }
        c
    };
    // the groundwater's names have no symbol of their own: a well's stands beside the well's, a contour's on the contour, under the ground
    let level = |id: &str, style: &str, far: f64, priority: f32| {
        let mut c = named(class("", "#FFFFFF", 0.0, None, None, None, true), style, 0.0);
        c.stroke = None;
        LayerDecl { level: Some("#FFFFFF".into()), label_max_ft_per_px: Some(far), ..decl(id, "Groundwater", vec![c], priority) }
    };
    vec![
        level(WATER_NAMES, "contour", 12.0, 3.0),
        level(WELL_NAMES, "level", 3.0, 5.0),
        decl(WATER, "Water", vec![flowing(named(class("pipe", PIPE, 2.4, None, None, Some([8.0, 5.0]), true), "note", 0.0)), named(class("pond", RUN, 1.5, Some("#4FC3F747"), None, Some([4.0, 4.0]), true), "water", 36.0), class("drop", RUN, 2.0, None, Some(("ring", 13.0)), None, false), named(class("way out", "#FFFFFF", 2.0, None, Some(("diamond", 11.0)), None, true), "note", 0.0), class("fence swath", "#C9A7FF73", 1.0, Some("#C9A7FF0F"), None, Some([3.0, 4.0]), false), named(class("route", "#FFFFFF", 2.2, None, None, Some([10.0, 5.0]), true), "note", 0.0), named(class("proposed", "#FFD166", 2.0, None, Some(("ring", 12.0)), None, true), "note", 0.0)], 19.0),
        decl(WORK, "Measurements", vec![class("distance", "#FFD166", 2.4, None, None, None, true), class("area", "#FFD166", 2.4, Some("#FFD16626"), None, None, true), class("point", "#FFD166", 2.0, None, Some(("circle", 10.0)), None, true), flowing(class("raindrop", RUN, 2.8, None, None, None, true)), class("fence", FENCE, 2.6, None, None, Some([12.0, 4.0]), true), class("dimension", "#FFD166", 1.5, None, None, None, true), class("text", "#FFFFFF", 1.4, None, Some(("circle", 5.0)), None, true), class("redline", REDLINE, 3.0, None, None, None, false), class("photo", "#FFFFFF", 2.0, None, Some(("square", 12.0)), None, true)], 20.0),
        decl(SKETCH, "Sketch", vec![class("", "#FFFFFF", 2.0, None, None, Some([7.0, 5.0]), false), class("", "#FFFFFF", 2.0, Some("#FFFFFF1F"), None, Some([7.0, 5.0]), false), class("", "#FFFFFF", 2.0, None, Some(("square", 8.0)), None, false), class("", "#FFD166", 2.0, None, Some(("ring", 16.0)), None, false), here(class("", HERE, 2.0, None, Some(("circle", 13.0)), None, false)), class("", HERE, 1.2, Some("#3D9BFF22"), None, None, false), class("", "#FFFFFF", 3.4, None, None, None, false), class("", "#FFFFFF", 2.6, None, Some(("ring", 22.0)), None, false), class("", REDLINE, 3.0, None, None, None, false), class("", SNAP, 2.0, None, Some(("triangle", 15.0)), None, false), class("", SNAP, 2.0, None, Some(("cross", 15.0)), None, false), class("", SNAP, 2.0, None, Some(("square", 12.0)), None, false), class("", SNAP, 2.0, None, Some(("diamond", 15.0)), None, false)], 0.0),
    ]
}

/// One name on the view, as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LabelInst {
    rect: [f32; 4],
    uv: [f32; 4],
    tint: [f32; 4],
    /// The way it runs, a unit across the view: `[1, 0]` is level.
    turn: [f32; 2],
}

/// The names the water table's contours could have on the view as it is (`gwater.rs`): each a place, the way the line
/// runs there, which of the layer's names it is, how steep it is across, and whether the line is a heavy one.
#[derive(Clone, Copy)]
pub struct LineName {
    pub at: DVec3,
    pub along: DVec2,
    pub text: u32,
    pub fall: f32,
    pub heavy: bool,
}

pub struct Layer {
    pub decl: LayerDecl,
    pub on: bool,
    pub opacity: f32,
    style: wgpu::Buffer,
    bind: wgpu::BindGroup,
    loaded: Option<Loaded>,
    /// The layer's picture, when it has one (a drawing sheet on the ground).
    pic: Option<Pic>,
    /// The classes the user has put away, a bit a class: not drawn, not named, not picked.
    pub away: u16,
    /// The classes the user has given another colour: `(class, "#rrggbb")`.
    pub tints: Vec<(usize, String)>,
    /// Its geometry was worked out on the page (`replace`), and is not the pack's chunk of the same key.
    replaced: bool,
    /// Its place in the tree the page lists: the catalog's order, whatever order the layers are drawn in (`order`).
    pub seat: u32,
}

/// A layer's picture: where it lies, and — once it has arrived — the picture.
struct Pic {
    uniform: wgpu::Buffer,
    rect: [f32; 4],
    /// The picture and the group it is drawn with (made again when the view changes size).
    view: Option<wgpu::TextureView>,
    bind: Option<wgpu::BindGroup>,
    /// For a layer of values (`decl.values`): its steps as they arrived, to be read at a point.
    steps: Option<Vec<u8>>,
    /// For a grid handed over as numbers (an analysis's answer): the numbers themselves, read in preference to the steps.
    exact: Option<Vec<f32>>,
    /// How much of it is laid on the ground (`lay`): all of it, unless it is also a surface under it.
    share: f32,
}

/// How a layer was left when its design went out of use: it is as it was when the design comes back.
#[derive(Clone, Debug)]
pub struct Left {
    pub on: bool,
    pub opacity: f32,
    pub away: u16,
    pub tints: Vec<(usize, String)>,
}

/// `Pic` in picture.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PicUniform {
    rect: [f32; 4],
    opts: [f32; 4],
}

/// One answer of the pick over every layer.
pub struct Found {
    pub layer: usize,
    pub feature: u32,
    pub label: String,
    pub distance: f64,
    pub inside: bool,
}

pub struct Layers {
    pub list: Vec<Layer>,
    /// The layer whose lines are standing up this frame (the fences): they are not drawn on the ground as well.
    pub stood: Option<usize>,
    pub groups: Vec<sbmm_core::catalog::Group>,
    layout: wgpu::BindGroupLayout,
    lines: wgpu::RenderPipeline,
    fills: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    prism_vb: wgpu::Buffer,
    prism_ib: wgpu::Buffer,
    quad_vb: wgpu::Buffer,
    quad_ib: wgpu::Buffer,
    pic_layout: wgpu::BindGroupLayout,
    pic_pipeline: wgpu::RenderPipeline,
    pic_sampler: wgpu::Sampler,
    box_vb: wgpu::Buffer,
    box_ib: wgpu::Buffer,
    origin: [f64; 2],
    label_layout: wgpu::BindGroupLayout,
    label_pipeline: wgpu::RenderPipeline,
    label_sampler: wgpu::Sampler,
    label_buf: wgpu::Buffer,
    label_cap: u64,
    /// This frame's names: per layer, the range of `label_buf` to draw.
    label_runs: Vec<(usize, u32, u32)>,
    /// Which candidates were shown last frame, in candidate order.
    label_shown: Vec<bool>,
    /// Boxes of the view the page's own panels cover, `[x0, y0, x1, y1]` in CSS pixels.
    pub blocked: Vec<[f32; 4]>,
    /// A place on the ground (world feet, unscaled height) no name is placed over.
    pub clear_of: Option<[f64; 3]>,
    /// The names on the last frame: `(layer, which of its texts, which of its named features (none for a contour's),
    /// [centre x, centre y, w, h])`, CSS pixels.
    label_last: Vec<(usize, u32, usize, [f32; 4])>,
    /// The contours' own, and the feet between two lines: none while they are not to be named.
    pub line_names: (Vec<LineName>, f64),
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    queue.write_buffer(&b, 0, bytes);
    b
}

/// The runs of a batch that are drawn.
fn go<'a, T: Laid>(pass: &mut wgpu::RenderPass<'a>, b: &'a Batch<T>, indices: u32) {
    if b.runs.is_empty() {
        return;
    }
    pass.set_vertex_buffer(1, b.buf.slice(..));
    for &(first, n) in &b.runs {
        pass.draw_indexed(0..indices, 0, first..first + n);
    }
}

impl Layers {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Layers {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("decal"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("decal.wgsl")).into()) });
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("decal"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                uniform(2),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("decal"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        // premultiplied colour over what the ground drew
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let pipeline = |label, vs, fs, corner: wgpu::VertexFormat, stride: u64, inst: &[wgpu::VertexAttribute], cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout { array_stride: corner.size(), step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: corner, offset: 0, shader_location: 0 }] }),
                        Some(wgpu::VertexBufferLayout { array_stride: stride, step_mode: wgpu::VertexStepMode::Instance, attributes: inst }),
                    ],
                },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let lines = pipeline(
            "lines",
            "line_vs",
            "line_fs",
            wgpu::VertexFormat::Float32x2,
            std::mem::size_of::<LineInst>() as u64,
            &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Uint32x2],
            None,
        );
        let fills = pipeline(
            "fills",
            "fill_vs",
            "fill_fs",
            wgpu::VertexFormat::Float32x2,
            std::mem::size_of::<FillInst>() as u64,
            &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Uint32x2],
            // only the faces the view leaves the prism through: one fragment a pixel, eye inside or out
            Some(wgpu::Face::Front),
        );
        let points = pipeline("points", "point_vs", "point_fs", wgpu::VertexFormat::Float32x2, std::mem::size_of::<PointInst>() as u64, &wgpu::vertex_attr_array![1 => Float32x4, 2 => Uint32x2], None);

        // a prism over a counter-clockwise triangle: (corner 0..2, bottom or top), faces wound counter-clockwise from outside
        let prism_v: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 1.0];
        let prism_i: [u16; 24] = [0, 2, 1, 3, 4, 5, 0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4, 2, 0, 3, 2, 3, 5];
        // lines and symbols are drawn with one quad: the rectangle around a box, or the symbol itself
        let quad_v: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        let quad_i: [u16; 6] = [0, 1, 2, 2, 1, 3];
        let label_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("label"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("label.wgsl")).into()) });
        let label_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("label"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let label_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("label"), bind_group_layouts: &[Some(&label_layout)], immediate_size: 0 });
        let label_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("label"),
            layout: Some(&label_pl),
            vertex: wgpu::VertexState {
                module: &label_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x2] }),
                    Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<LabelInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x2] }),
                ],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &label_shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let label_sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("label"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        // pictures on the ground: a box through the survey's height, the faces the view leaves it by
        let pic_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("picture"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("picture.wgsl")).into()) });
        let pic_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                uniform(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pic_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("picture"), bind_group_layouts: &[Some(&pic_layout)], immediate_size: 0 });
        let pic_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("picture"),
            layout: Some(&pic_pl),
            vertex: wgpu::VertexState {
                module: &pic_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Front), ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &pic_shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let pic_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // a unit box: corner = x + 2y + 4z, faces wound counter-clockwise from outside
        let box_v: [f32; 24] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        let box_i: [u16; 36] = [0, 2, 3, 0, 3, 1, 4, 5, 7, 4, 7, 6, 0, 1, 5, 0, 5, 4, 3, 2, 6, 3, 6, 7, 2, 0, 4, 2, 4, 6, 1, 3, 7, 1, 7, 5];
        let label_cap = 256u64;
        let label_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels"), size: label_cap * std::mem::size_of::<LabelInst>() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let (v, i) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        Layers {
            label_layout,
            label_pipeline,
            label_sampler,
            label_buf,
            label_cap,
            label_runs: Vec::new(),
            label_shown: Vec::new(),
            label_last: Vec::new(),
            line_names: (Vec::new(), 1.0),
            blocked: Vec::new(),
            clear_of: None,
            list: Vec::new(),
            stood: None,
            groups: Vec::new(),
            layout,
            lines,
            fills,
            points,
            prism_vb: buffer(device, queue, "prism", v, bytemuck::cast_slice(&prism_v)),
            prism_ib: buffer(device, queue, "prism", i, bytemuck::cast_slice(&prism_i)),
            quad_vb: buffer(device, queue, "quad", v, bytemuck::cast_slice(&quad_v)),
            quad_ib: buffer(device, queue, "quad", i, bytemuck::cast_slice(&quad_i)),
            pic_layout,
            pic_pipeline,
            pic_sampler,
            box_vb: buffer(device, queue, "box", v, bytemuck::cast_slice(&box_v)),
            box_ib: buffer(device, queue, "box", i, bytemuck::cast_slice(&box_i)),
            origin: [0.0, 0.0],
        }
    }

    fn bind(&self, device: &wgpu::Device, globals: &wgpu::Buffer, depth: &wgpu::TextureView, style: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("decal"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 2, resource: style.as_entire_binding() },
            ],
        })
    }

    /// The catalog has arrived: every layer exists from now on, loaded or not.
    pub fn set_catalog(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, catalog: Catalog, origin: [f64; 2]) {
        self.origin = origin;
        self.groups = catalog.groups;
        self.list.clear();
        for decl in catalog.layers {
            let opacity = decl.opacity.unwrap_or(1.0);
            let style = buffer(device, queue, "style", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&style_of(&decl, opacity, 0, &[])));
            let bind = self.bind(device, globals, depth, &style);
            // a picture, or a grid of values the engine paints into one: either lies on the ground the same way
            let pic = decl.picture.as_ref().map(|p| p.rect).or(decl.values.as_ref().map(|v| v.rect)).map(|r| {
                let rect = [(r[0] - origin[0]) as f32, (r[1] - origin[1]) as f32, (r[2] - origin[0]) as f32, (r[3] - origin[1]) as f32];
                Pic { uniform: buffer(device, queue, "picture", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&PicUniform { rect, opts: [opacity, 0.0, 0.0, 0.0] })), rect, view: None, bind: None, steps: None, exact: None, share: 1.0 }
            });
            self.list.push(Layer { on: decl.on, opacity, decl, style, bind, loaded: None, pic, away: 0, tints: Vec::new(), replaced: false, seat: self.list.len() as u32 });
            // a layer with no geometry of its own (a table of trees) has nothing to wait for
            if self.list.last().unwrap().decl.chunk.is_empty() {
                self.install(device, self.list.len() - 1, VectorLayer::default());
            }
        }
        // the engine's own two layers, last so they are drawn over everything: what the user
        // has made, and the sketch in hand. They are layers like any other — draped, named and
        // picked by the same code — whose geometry comes from the store, not from the pack.
        if !self.groups.iter().any(|g| g.id == "mywork") {
            self.groups.push(sbmm_core::catalog::Group { id: "mywork".into(), label: "My work".into() });
        }
        for decl in own_layers() {
            let style = buffer(device, queue, "style", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&style_of(&decl, 1.0, 0, &[])));
            let bind = self.bind(device, globals, depth, &style);
            // (listed after everything, any layer of the user's own that comes later among it)
            self.list.push(Layer { on: true, opacity: 1.0, decl, style, bind, loaded: None, pic: None, away: 0, tints: Vec::new(), replaced: false, seat: u32::MAX });
            self.install(device, self.list.len() - 1, VectorLayer::default());
        }
    }

    /// The depth texture was replaced (the view changed size): every layer reads the new one.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, depth: &wgpu::TextureView) {
        for i in 0..self.list.len() {
            self.list[i].bind = self.bind(device, globals, depth, &self.list[i].style);
            if let Some(p) = self.list[i].pic.as_ref().filter(|p| p.view.is_some()) {
                let bind = self.bind_picture(device, globals, depth, p);
                self.list[i].pic.as_mut().unwrap().bind = Some(bind);
            }
        }
    }

    fn bind_picture(&self, device: &wgpu::Device, globals: &wgpu::Buffer, depth: &wgpu::TextureView, p: &Pic) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture"),
            layout: &self.pic_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 2, resource: p.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(p.view.as_ref().expect("a picture that has arrived")) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.pic_sampler) },
            ],
        })
    }

    /// A layer's picture has arrived, as the browser decoded it: the picture
    /// itself and each smaller copy of it down to a few pixels, largest first
    /// (each half the one before, rounded down), every one with its colour
    /// already multiplied by its alpha. True if a layer took it.
    pub fn put_picture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, key: &str, levels: Vec<web_sys::ImageBitmap>) -> bool {
        let Some(i) = self.list.iter().position(|l| l.decl.picture.as_ref().is_some_and(|p| p.chunk == key)) else { return false };
        let Some(first) = levels.first() else { return false };
        let (w, h) = (first.width(), first.height());
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        for (k, b) in levels.into_iter().enumerate() {
            let size = wgpu::Extent3d { width: (w >> k).max(1), height: (h >> k).max(1), depth_or_array_layers: 1 };
            if (b.width(), b.height()) != (size.width, size.height) {
                return false;
            }
            queue.copy_external_image_to_texture(
                &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(b), origin: wgpu::Origin2d::ZERO, flip_y: false },
                // copied as it is: the page has already multiplied the colour by the alpha (WebGL2 takes
                // a bitmap no other way, and WebGPU would undo a premultiplied one)
                wgpu::CopyExternalImageDestInfo { texture: &tex, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false },
                size,
            );
        }
        self.list[i].pic.as_mut().unwrap().view = Some(tex.create_view(&Default::default()));
        let bind = self.bind_picture(device, globals, depth, self.list[i].pic.as_ref().unwrap());
        self.list[i].pic.as_mut().unwrap().bind = Some(bind);
        true
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|l| l.decl.id == id)
    }

    pub fn set(&mut self, queue: &wgpu::Queue, i: usize, on: bool, opacity: f32) {
        let l = &mut self.list[i];
        l.on = on;
        if l.opacity != opacity {
            l.opacity = opacity;
            queue.write_buffer(&l.style, 0, bytemuck::bytes_of(&style_of(&l.decl, opacity, l.away, &l.tints)));
            if let Some(p) = &l.pic {
                queue.write_buffer(&p.uniform, 0, bytemuck::bytes_of(&PicUniform { rect: p.rect, opts: [opacity * p.share, 0.0, 0.0, 0.0] }));
            }
        }
    }

    /// Put one class of a layer away or bring it back, and give it another
    /// colour or its own again (`None`). False if the layer has no such class.
    pub fn set_class(&mut self, queue: &wgpu::Queue, i: usize, class: usize, on: bool, tint: Option<&str>) -> bool {
        let l = &mut self.list[i];
        if class >= l.decl.classes.len().min(CLASSES) {
            return false;
        }
        l.away = if on { l.away & !(1 << class) } else { l.away | 1 << class };
        l.tints.retain(|t| t.0 != class);
        if let Some(t) = tint.filter(|t| colour(t).is_some()) {
            l.tints.push((class, t.to_string()));
        }
        queue.write_buffer(&l.style, 0, bytemuck::bytes_of(&style_of(&l.decl, l.opacity, l.away, &l.tints)));
        true
    }

    /// Whether a feature's class has been put away.
    fn put_away(&self, li: usize, feature: u32) -> bool {
        let l = &self.list[li];
        l.away != 0 && l.loaded.as_ref().and_then(|x| x.vector.features.get(feature as usize)).is_some_and(|f| l.away >> f.class & 1 == 1)
    }

    /// Pack keys of the geometry that is switched on and has not arrived.
    pub fn wanted(&self) -> impl Iterator<Item = &str> {
        let pictures = self.list.iter().filter(|l| l.on && l.pic.as_ref().is_some_and(|p| p.view.is_none())).filter_map(|l| l.decl.picture.as_ref().map(|p| p.chunk.as_str()).or(l.decl.values.as_ref().map(|v| v.chunk.as_str())));
        self.list.iter().filter(|l| l.on && l.loaded.is_none() && !l.decl.chunk.is_empty()).map(|l| l.decl.chunk.as_str()).chain(pictures)
    }

    /// The layer that is the trees: its place in the list, the pack key of their table, and whether it is on.
    pub fn trees(&self) -> Option<(usize, &str, bool)> {
        self.list.iter().enumerate().find_map(|(i, l)| Some((i, l.decl.trees.as_deref()?, l.on && l.opacity > 0.0)))
    }

    /// Whether a layer that is drawn has a line that is water moving: a view that animates goes on drawing while one has.
    pub fn flows(&self) -> bool {
        self.list.iter().any(|l| l.on && l.opacity > 0.0 && l.loaded.as_ref().is_some_and(|ld| ld.flows))
    }

    /// The layer that is the things built under a pack key (`"s/buildings"`): its place in the list, that key, and whether it is on.
    pub fn solid(&self, key: &str) -> Option<(usize, &str, bool)> {
        self.list.iter().enumerate().find_map(|(i, l)| Some((i, l.decl.solids.as_deref().filter(|k| *k == key)?, l.on && l.opacity > 0.0)))
    }

    /// The pack key of the holes that stand in the ground as columns, if any layer has them; and whether one that has is on.
    pub fn columns(&self) -> Option<(&str, bool)> {
        let key = self.list.iter().find_map(|l| l.decl.columns.as_deref())?;
        Some((key, self.list.iter().any(|l| l.decl.columns.is_some() && l.on && l.opacity > 0.0)))
    }

    /// Whether a layer is drawn: on, and not faded to nothing. False for a name that is no layer's.
    pub fn drawn(&self, id: &str) -> bool {
        self.find(id).is_some_and(|i| self.list[i].on && self.list[i].opacity > 0.0)
    }

    /// Has a layer's picture arrived? `None` for a layer that has none.
    pub fn pictured(&self, i: usize) -> Option<bool> {
        self.list[i].decl.picture.as_ref()?;
        self.list[i].pic.as_ref().map(|p| p.view.is_some())
    }

    /// Have a layer's values arrived? `None` for a layer that has none.
    pub fn valued(&self, i: usize) -> Option<bool> {
        self.list[i].decl.values.as_ref()?;
        self.list[i].pic.as_ref().map(|p| p.steps.is_some())
    }

    /// A grid of values has arrived: it is painted in its scale's colours at
    /// every size it will be seen at (each half the last: `Values::halve`, or `halve_kinds`),
    /// and kept as it came, to be read at a point. True if a layer took it.
    pub fn put_values(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, key: &str, bytes: &[u8]) -> Result<bool, String> {
        let Some(i) = self.list.iter().position(|l| l.decl.values.as_ref().is_some_and(|v| v.chunk == key)) else { return Ok(false) };
        let v = self.list[i].decl.values.clone().expect("found by it");
        let (size, steps) = sbmm_core::catalog::Values::decode(bytes).map_err(|e| format!("{key}: {e}"))?;
        if size != v.size {
            return Err(format!("{key}: {} x {} cells, declared {} x {}", size[0], size[1], v.size[0], v.size[1]));
        }
        let view = Self::paint(device, queue, &v, &steps);
        let p = self.list[i].pic.as_mut().expect("a layer of values lies on the ground as a picture does");
        p.view = Some(view);
        p.steps = Some(steps);
        let bind = self.bind_picture(device, globals, depth, self.list[i].pic.as_ref().unwrap());
        self.list[i].pic.as_mut().unwrap().bind = Some(bind);
        Ok(true)
    }

    /// A grid of steps as the picture it is drawn as: its colours at every
    /// size it will be seen at, each half the last by the grid's own rule
    /// (`Values::smaller`).
    fn paint(device: &wgpu::Device, queue: &wgpu::Queue, v: &sbmm_core::catalog::Values, steps: &[u8]) -> wgpu::TextureView {
        let size = v.size;
        let levels = 32 - size[0].max(size[1]).leading_zeros();
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("values"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (mut cur, mut w, mut h) = (steps.to_vec(), size[0] as usize, size[1] as usize);
        for k in 0..levels {
            // the texture's own sizes halve rounding down, as these do
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: k, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &v.paint(&cur),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32 * 4), rows_per_image: Some(h as u32) },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
            (cur, w, h) = v.smaller(&cur, w, h);
        }
        tex.create_view(&Default::default())
    }

    /// Hand a layer a grid that was worked out, not fetched — an analysis's
    /// answer: what it is (`v`: where it lies, its scale, its colours) and its
    /// cells, as steps of that scale or as the numbers themselves (which are
    /// then what the pointer reads, between the cells' middles). It replaces
    /// any grid the layer had. False if there is no such layer, or it is one
    /// whose picture is the pack's.
    pub fn put_grid(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, id: &str, v: sbmm_core::catalog::Values, steps: Vec<u8>, exact: Option<Vec<f32>>) -> Result<bool, String> {
        let Some(i) = self.list.iter().position(|l| l.decl.id == id && l.decl.picture.is_none()) else { return Ok(false) };
        v.check().map_err(|why| format!("{id}: {why}"))?;
        if steps.len() != (v.size[0] * v.size[1]) as usize || exact.as_ref().is_some_and(|e| e.len() != steps.len()) {
            return Err(format!("{id}: a grid that is not a cell for each of its {} x {}", v.size[0], v.size[1]));
        }
        let o = self.origin;
        let rect = [(v.rect[0] - o[0]) as f32, (v.rect[1] - o[1]) as f32, (v.rect[2] - o[0]) as f32, (v.rect[3] - o[1]) as f32];
        let opacity = self.list[i].opacity;
        let view = Self::paint(device, queue, &v, &steps);
        let mut pic = Pic { uniform: buffer(device, queue, "picture", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&PicUniform { rect, opts: [opacity, 0.0, 0.0, 0.0] })), rect, view: Some(view), bind: None, steps: Some(steps), exact, share: 1.0 };
        pic.bind = Some(self.bind_picture(device, globals, depth, &pic));
        self.list[i].pic = Some(pic);
        self.list[i].decl.values = Some(v);
        Ok(true)
    }

    /// Take a layer's worked-out grid away again. False if it had none.
    pub fn clear_grid(&mut self, id: &str) -> bool {
        let Some(l) = self.list.iter_mut().find(|l| l.decl.id == id && l.decl.picture.is_none() && l.decl.values.as_ref().is_some_and(|v| v.chunk.is_empty())) else { return false };
        l.pic = None;
        l.decl.values = None;
        true
    }

    /// The layer that has a surface under the ground (`decl.under`): which, the key of the surface, and whether it is on.
    pub fn under(&self) -> Option<(usize, &str, bool)> {
        self.list.iter().enumerate().find_map(|(i, l)| Some((i, l.decl.under.as_deref()?, l.on && l.opacity > 0.0)))
    }

    /// A layer's grid of values as it arrived, once it has.
    pub fn steps(&self, i: usize) -> Option<(&sbmm_core::catalog::Values, &[u8])> {
        let l = &self.list[i];
        Some((l.decl.values.as_ref()?, l.pic.as_ref()?.steps.as_deref()?))
    }

    /// How much of a layer's picture is laid on the ground, of its opacity: the rest of it is somewhere else (`underground.rs`).
    pub fn lay(&mut self, queue: &wgpu::Queue, i: usize, share: f32) {
        let l = &mut self.list[i];
        if let Some(p) = l.pic.as_mut().filter(|p| p.share != share) {
            p.share = share;
            queue.write_buffer(&p.uniform, 0, bytemuck::bytes_of(&PicUniform { rect: p.rect, opts: [l.opacity * share, 0.0, 0.0, 0.0] }));
        }
    }

    /// What the layers of values that are on say at a point of the ground: `(layer, value, whether it is the
    /// number itself and not a step of the scale)` (a kind's value is its step).
    pub fn values_at(&self, x: f64, y: f64) -> Vec<(usize, f64, bool)> {
        self.list
            .iter()
            .enumerate()
            .filter(|(_, l)| l.on && l.opacity > 0.0)
            .filter_map(|(i, l)| {
                let (v, p) = (l.decl.values.as_ref()?, l.pic.as_ref()?);
                Some(match &p.exact {
                    Some(e) => (i, v.read(e, x, y)?, true),
                    None => (i, v.value_of(v.step_at(p.steps.as_ref()?, x, y)?)?, false),
                })
            })
            .collect()
    }

    /// A geometry chunk has arrived. True if a layer took it.
    pub fn put(&mut self, device: &wgpu::Device, key: &str, bytes: &[u8]) -> Result<bool, String> {
        let Some(i) = self.list.iter().position(|l| !l.decl.chunk.is_empty() && l.decl.chunk == key) else { return Ok(false) };
        // a layer worked out here keeps the pack's key: the pack's own chunk, fetched before and landing after, is not its geometry
        if self.list[i].replaced {
            return Ok(false);
        }
        let vector = VectorLayer::from_bytes(bytes, self.origin).map_err(|e| format!("{key}: {e:?}"))?;
        self.install(device, i, vector);
        Ok(true)
    }

    /// A layer worked out again on the page takes the place of the pack's own:
    /// its declaration (what its classes are and how they are drawn) and its
    /// geometry, both in the forms the pack carries them. It stays on or off,
    /// and as see-through, as it was; classes put away or recoloured are as
    /// drawn again, since they may not be the same classes. False if there is
    /// no layer of that name.
    pub fn replace(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, decl: LayerDecl, bytes: &[u8], own: bool) -> Result<bool, String> {
        let Some(i) = self.find(&decl.id) else { return Ok(false) };
        let vector = VectorLayer::from_bytes(bytes, self.origin).map_err(|e| format!("{}: {e:?}", decl.id))?;
        let l = &mut self.list[i];
        l.decl = decl;
        l.away = 0;
        l.tints.clear();
        l.replaced = own;
        queue.write_buffer(&l.style, 0, bytemuck::bytes_of(&style_of(&l.decl, l.opacity, 0, &[])));
        self.install(device, i, vector);
        Ok(true)
    }

    /// A layer of the user's own (a table brought in, contours worked out),
    /// put in or put in again: its declaration and its geometry, made on the
    /// page and not fetched. A new one goes in under the engine's own layers
    /// (the measurements and the sketch stay on top), on; one already there
    /// keeps its place, whether it is on and how strongly it is drawn.
    pub fn put_own(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, decl: LayerDecl, vector: VectorLayer) {
        let i = match self.find(&decl.id) {
            Some(i) => {
                let l = &mut self.list[i];
                l.decl = decl;
                l.away = 0;
                l.tints.clear();
                queue.write_buffer(&l.style, 0, bytemuck::bytes_of(&style_of(&l.decl, l.opacity, 0, &[])));
                i
            }
            None => {
                let style = buffer(device, queue, "style", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&style_of(&decl, 1.0, 0, &[])));
                let bind = self.bind(device, globals, depth, &style);
                let at = self.find(WATER).unwrap_or(self.list.len());
                let seat = self.list.iter().map(|l| l.seat).filter(|s| *s != u32::MAX).max().map_or(0, |s| s + 1);
                self.list.insert(at, Layer { on: true, opacity: 1.0, decl, style, bind, loaded: None, pic: None, away: 0, tints: Vec::new(), replaced: false, seat });
                at
            }
        };
        self.install(device, i, vector);
    }

    /// Take a layer away altogether (one of the user's own that is gone). False if there is none of that name.
    pub fn drop_layer(&mut self, id: &str) -> bool {
        let Some(i) = self.find(id) else { return false };
        self.list.remove(i);
        self.moved();
        true
    }

    /// Layers have changed places: what was shown last frame is counted afresh, since it was counted by them.
    fn moved(&mut self) {
        self.label_shown.clear();
        self.label_last.clear();
        self.label_runs.clear();
    }

    /// Draw some layers over one another in an order of the user's: `top_down`, the one over the rest first. They
    /// share out the places they hold now; every other layer stays where it is (`sbmm_core::order`). The engine's
    /// own — what the user has made, the sketch in hand — stay over everything, whoever asks. What is drawn over is
    /// what is picked first (`pick`). False if that is how they are drawn already.
    pub fn order(&mut self, top_down: &[String]) -> bool {
        let theirs: Vec<String> = top_down.iter().filter(|id| *id != WORK && !unlisted(id)).cloned().collect();
        let ids: Vec<&str> = self.list.iter().map(|l| l.decl.id.as_str()).collect();
        let Some(from) = sbmm_core::order::share_out(&ids, &theirs) else { return false };
        let mut was: Vec<Option<Layer>> = std::mem::take(&mut self.list).into_iter().map(Some).collect();
        self.list = from.into_iter().map(|i| was[i].take().expect("each layer has one place")).collect();
        self.moved();
        true
    }

    /// The layers of a design take the places of the last one's (`prefix` is what
    /// all of them begin with): `rows` is each one's declaration with its
    /// geometry and elevations, or none while the design's file has not
    /// arrived. They stand together at the end of their group. `was` has how
    /// each layer of the name was last left — on, how strongly, its classes put
    /// away and recoloured — and is told how the ones that go are.
    #[allow(clippy::too_many_arguments)]
    pub fn lay_design(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, prefix: &str, rows: Vec<(LayerDecl, Option<(VectorLayer, Vec<Option<f64>>)>)>, was: &mut std::collections::HashMap<String, Left>) {
        self.list.retain(|l| {
            let mine = l.decl.id.starts_with(prefix);
            if mine {
                was.insert(l.decl.id.clone(), Left { on: l.on, opacity: l.opacity, away: l.away, tints: l.tints.clone() });
            }
            !mine
        });
        // (what was shown last frame is counted afresh, as when a layer is dropped)
        self.label_shown.clear();
        self.label_last.clear();
        self.label_runs.clear();
        let Some(group) = rows.first().map(|r| r.0.group.clone()) else { return };
        let mut at = self.list.iter().rposition(|l| l.decl.group == group).map_or_else(|| self.find(WATER).unwrap_or(self.list.len()), |i| i + 1);
        // in the listing they follow the rest of their group, whatever order that has been drawn in: room is made for them
        let mut seat = self.list.iter().filter(|l| l.decl.group == group && l.seat != u32::MAX).map(|l| l.seat + 1).max().unwrap_or(0);
        for l in self.list.iter_mut().filter(|l| l.seat >= seat && l.seat != u32::MAX) {
            l.seat += rows.len() as u32;
        }
        for (decl, geom) in rows {
            let left = was.get(&decl.id).cloned().unwrap_or(Left { on: decl.on, opacity: decl.opacity.unwrap_or(1.0), away: 0, tints: Vec::new() });
            let style = buffer(device, queue, "style", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&style_of(&decl, left.opacity, left.away, &left.tints)));
            let bind = self.bind(device, globals, depth, &style);
            let empty = decl.chunk.is_empty();
            self.list.insert(at, Layer { on: left.on, opacity: left.opacity, decl, style, bind, loaded: None, pic: None, away: left.away, tints: left.tints, replaced: false, seat });
            seat += 1;
            match geom {
                Some((v, z)) => self.install_at(device, at, v, z),
                None if empty => self.install(device, at, VectorLayer::default()),
                None => {}
            }
            at += 1;
        }
    }

    /// The elevations a layer's features carry, for a file of it.
    pub fn elevations(&self, i: usize) -> &[Option<f64>] {
        self.list.get(i).and_then(|l| l.loaded.as_ref()).map_or(&[], |l| &l.z)
    }

    /// The layer that is a design's surface: its place in the list, the design's key, and whether it is on.
    pub fn sheet(&self) -> Option<(usize, &str, bool)> {
        self.list.iter().enumerate().find_map(|(i, l)| Some((i, l.decl.sheet.as_deref()?, l.on && l.opacity > 0.0)))
    }

    /// The numbers of a worked-out grid, while its layer is drawn.
    pub fn numbers(&self, id: &str) -> Option<(&sbmm_core::catalog::Values, &[f32])> {
        let l = self.list.iter().find(|l| l.decl.id == id && l.on && l.opacity > 0.0)?;
        Some((l.decl.values.as_ref()?, l.pic.as_ref()?.exact.as_deref()?))
    }

    /// A layer's geometry as it is held, once it has arrived: what a file of it is written from.
    pub fn vector(&self, i: usize) -> Option<&VectorLayer> {
        self.list.get(i).and_then(|l| l.loaded.as_ref()).map(|l| &l.vector)
    }

    /// Give a layer its geometry: a chunk that has arrived, or — for the layers
    /// the engine makes itself, the user's work and the sketch in hand —
    /// whatever they hold now.
    pub fn install(&mut self, device: &wgpu::Device, i: usize, vector: VectorLayer) {
        self.install_at(device, i, vector, Vec::new());
    }

    /// The same for geometry whose features carry elevations of their own, one a feature.
    pub fn install_at(&mut self, device: &wgpu::Device, i: usize, vector: VectorLayer, z: Vec<Option<f64>>) {
        let index = Index::new(&vector);
        // the features that are named: their distinct names, and where each name goes
        let decl = &self.list[i].decl;
        let (mut texts, mut named): (Vec<(String, String)>, Vec<(u32, u32, [f64; 2])>) = (Vec::new(), Vec::new());
        let mut seen = std::collections::HashMap::new();
        for (fi, f) in vector.features.iter().enumerate() {
            let Some(class) = decl.classes.get(f.class as usize).filter(|c| c.labelled && !f.label.is_empty()) else { continue };
            let Some(at) = vector.anchor(f) else { continue };
            // a name is a text set in a style: the same word in two styles is two pictures
            let key = (f.label.clone(), class.naming.as_ref().map(|n| n.style.clone()).unwrap_or_default());
            let t = *seen.entry(key.clone()).or_insert_with(|| {
                texts.push(key);
                texts.len() as u32 - 1
            });
            named.push((fi as u32, t, at));
        }
        // made now, laid on the ground as they come into view (`Batch`)
        let segments = vector.segment_count();
        let (fills, points) = drape::area_insts(&vector, self.origin);
        let mut lines = Vec::new();
        if segments > 0 {
            lines.push(Level { tol: 0.0, state: LevelState::Unbuilt });
        }
        if segments >= REDUCE_FROM {
            lines.extend(REDUCED_AT.map(|tol| Level { tol, state: LevelState::Unbuilt }));
        }
        let (fills, points) = (Batch::new(device, "fills", fills), Batch::new(device, "points", points));
        let flows = vector.features.iter().any(|f| f.kind == sbmm_core::vector::Kind::Line && decl.classes.get(f.class as usize).and_then(|c| c.stroke.as_ref()).is_some_and(|st| st.flow > 0.0));
        self.list[i].loaded = Some(Loaded { vector, index, lines, line_level: None, segments, fills, points, texts, named, named_z: Vec::new(), named_stale: true, atlas: None, flows, z });
    }

    /// The ground has changed inside a box (world feet): what is laid there is laid again when next in view.
    pub fn ground_changed(&mut self, rect: [f64; 4]) {
        let r = [(rect[0] - self.origin[0]) as f32, (rect[1] - self.origin[1]) as f32, (rect[2] - self.origin[0]) as f32, (rect[3] - self.origin[1]) as f32];
        for l in self.list.iter_mut().filter_map(|l| l.loaded.as_mut()) {
            for v in &mut l.lines {
                if let LevelState::Built(b) = &mut v.state {
                    b.ground_changed(&r);
                }
            }
            if let Some(b) = &mut l.fills {
                b.ground_changed(&r);
            }
            if let Some(b) = &mut l.points {
                b.ground_changed(&r);
            }
            l.named_stale = true;
        }
    }

    /// Before a frame: decide what each layer that is on draws — of its fills,
    /// its points and the one level of its linework this view calls for, the
    /// cells in view — laying on the ground what needs it while `spent` says
    /// there is time. `detail` is the smallest thing worth drawing, in feet
    /// (most of a pixel of the nearest ground in view). Returns how many
    /// instances will be drawn, how many were laid, and whether another frame
    /// is owed because something in view is not ready.
    #[allow(clippy::too_many_arguments)]
    /// `calm`: the view is at rest, so a frame may take its time. Linework is
    /// reduced to a new level only then — tens of milliseconds for a layer of
    /// half a million edges, which is a dropped frame in the middle of a
    /// gesture and nothing at all once the view is still.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view: &View, z_scale: f32, ft_per_px: f64, detail: f64, ground: &dyn Surface, spent: &dyn Fn() -> bool, calm: bool) -> (u32, u32, bool) {
        // a box as the view's planes read it, widened by what a line's width or a symbol can reach past its place
        let off = [(self.origin[0] - view.origin.x) as f32, (self.origin[1] - view.origin.y) as f32, -view.origin.z as f32];
        let reach = (ft_per_px * 24.0) as f32;
        let seen = |b: &[f32; 4], z: Option<(f32, f32)>| {
            // not laid yet: its heights are not known, so any the ground could have
            let (z0, z1) = z.unwrap_or((-2000.0, 20000.0));
            !view.culls_aabb(Vec3::new(b[0] + off[0] - reach, b[1] + off[1] - reach, z0 * z_scale + off[2]), Vec3::new(b[2] + off[0] + reach, b[3] + off[1] + reach, z1 * z_scale + off[2]))
        };
        let mut lay = Laying { queue, origin: self.origin, ground, spent, seen: &seen, more: false, laid: 0 };
        let mut drawn = 0;
        let mut built = false;
        let origin = self.origin;
        for l in self.list.iter_mut() {
            let shown = l.on && l.opacity > 0.0 && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m);
            let Some(x) = l.loaded.as_mut().filter(|_| shown) else { continue };
            if let Some(b) = &mut x.fills {
                drawn += b.prepare(&mut lay);
            }
            if let Some(b) = &mut x.points {
                drawn += b.prepare(&mut lay);
            }
            // the most reduced linework whose error cannot be seen; built the first time it is called for
            x.line_level = None;
            let mut k = x.lines.iter().rposition(|v| v.tol <= detail);
            while let Some(i) = k {
                match x.lines[i].state {
                    LevelState::Built(_) => break,
                    LevelState::NotWorth => k = i.checked_sub(1),
                    LevelState::Unbuilt if built || !calm || (lay.spent)() => {
                        // one level a frame, and none in a frame of a gesture: meanwhile the nearest one there is, coarser for preference
                        lay.more = true;
                        let have = |v: &Level| matches!(v.state, LevelState::Built(_));
                        k = x.lines[i..].iter().position(have).map(|n| i + n).or_else(|| x.lines[..i].iter().rposition(have));
                        break;
                    }
                    LevelState::Unbuilt => {
                        let tol = x.lines[i].tol;
                        let segs = if tol > 0.0 { x.vector.segments_at(tol) } else { x.vector.segments() };
                        built = true;
                        x.lines[i].state = if tol > 0.0 && segs.len() * 10 > x.segments * 7 {
                            LevelState::NotWorth
                        } else {
                            let inst = if l.decl.level.is_some() { drape::level_insts(&x.vector, &segs, origin, &x.z) } else { drape::line_insts(&x.vector, &segs, origin) };
                            Batch::new(device, "lines", inst).map_or(LevelState::NotWorth, LevelState::Built)
                        };
                    }
                }
            }
            if let Some(LevelState::Built(b)) = k.map(|i| &mut x.lines[i].state) {
                drawn += b.prepare(&mut lay);
                x.line_level = k;
            }
            if x.named_stale {
                let own = |f: u32| l.decl.level.as_ref().and(x.z.get(f as usize).copied().flatten());
                x.named_z = x.named.iter().map(|n| own(n.0).or_else(|| ground.height(n.2[0], n.2[1])).map(|h| h as f32)).collect();
                x.named_stale = false;
            }
        }
        (drawn, lay.laid, lay.more)
    }

    /// Draw what `prepare` decided.
    /// `under` draws what belongs between the pictures and everything else that is laid on the ground.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, ft_per_px: f64, under: impl FnOnce(&mut wgpu::RenderPass<'a>)) {
        let shown = |l: &&Layer| l.on && l.opacity > 0.0 && l.loaded.is_some() && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m);
        // pictures first: a sheet lies under every layer's linework, wherever its layer is listed
        for l in self.list.iter().filter(|l| l.on && l.opacity > 0.0) {
            if let Some(bind) = l.pic.as_ref().and_then(|p| p.bind.as_ref()) {
                pass.set_pipeline(&self.pic_pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, self.box_vb.slice(..));
                pass.set_index_buffer(self.box_ib.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..36, 0, 0..1);
            }
        }
        under(pass);
        for (_, l) in self.list.iter().enumerate().filter(|(i, l)| shown(l) && self.stood != Some(*i)) {
            let x = l.loaded.as_ref().unwrap();
            if let Some(b) = x.fills.as_ref().filter(|b| !b.runs.is_empty()) {
                pass.set_pipeline(&self.fills);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.prism_vb.slice(..));
                pass.set_index_buffer(self.prism_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 24);
            }
            if let Some(LevelState::Built(b)) = x.line_level.map(|i| &x.lines[i].state) {
                pass.set_pipeline(&self.lines);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 6);
            }
        }
    }

    /// Whether there is a symbol to draw.
    pub fn has_points(&self, ft_per_px: f64) -> bool {
        self.list.iter().any(|l| l.on && l.opacity > 0.0 && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m) && l.loaded.as_ref().is_some_and(|x| x.points.as_ref().is_some_and(|b| !b.runs.is_empty())))
    }

    /// The symbols, on the glass itself: each is a drawing with edges of its own, the same moving and at rest.
    pub fn draw_points<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, ft_per_px: f64) {
        let shown = |l: &&Layer| l.on && l.opacity > 0.0 && l.loaded.is_some() && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m);
        for l in self.list.iter().filter(shown) {
            if let Some(b) = l.loaded.as_ref().unwrap().points.as_ref().filter(|b| !b.runs.is_empty()) {
                pass.set_pipeline(&self.points);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 6);
            }
        }
    }

    /// What is at a point of the ground: everything within `reach` feet in the
    /// layers that are on: what the point is nearest first, then what it is only
    /// inside, the topmost layer first among equals.
    /// A point whose class has no symbol: a place that is only a name. There is
    /// nothing of it on the view but the name, so the name is what is picked,
    /// and nothing snaps to it.
    fn only_a_name(&self, li: usize, feature: u32) -> bool {
        let l = &self.list[li];
        l.loaded.as_ref().and_then(|x| x.vector.features.get(feature as usize)).is_some_and(|f| f.kind == sbmm_core::vector::Kind::Point && l.decl.classes.get(f.class as usize).is_none_or(|c| c.point.is_none()))
    }

    /// `at` is the pointer on the view, in the pixels names are placed in. `up`
    /// is where the pointer meets a design's surface, if it does before the
    /// ground: lines at levels of their own lie there, and are asked for there.
    pub fn pick(&self, x: f64, y: f64, reach: f64, ft_per_px: f64, at: [f32; 2], up: Option<[f64; 2]>) -> Vec<Found> {
        let mut out = Vec::new();
        for (li, l) in self.list.iter().enumerate().rev() {
            let (Some(x_), true) = (l.loaded.as_ref(), l.on && !unlisted(&l.decl.id) && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m)) else { continue };
            let [x, y] = match (&l.decl.level, up) {
                (None, _) => [x, y],
                (Some(_), Some(p)) => p,
                (Some(_), None) => continue,
            };
            for h in x_.index.near(&x_.vector, x, y, reach) {
                if self.only_a_name(li, h.feature) || self.put_away(li, h.feature) {
                    continue;
                }
                out.push(Found { layer: li, feature: h.feature, label: x_.vector.features[h.feature as usize].label.clone(), distance: h.distance, inside: h.inside });
            }
        }
        // the names on the view that are all there is of their place
        for (li, _, k, b) in &self.label_last {
            let Some(n) = self.list[*li].loaded.as_ref().and_then(|x| x.named.get(*k).map(|n| (n.0, x.vector.features[n.0 as usize].label.clone()))) else { continue };
            if self.only_a_name(*li, n.0) && !self.put_away(*li, n.0) && (at[0] - b[0]).abs() <= b[2] * 0.5 && (at[1] - b[1]).abs() <= b[3] * 0.5 {
                out.push(Found { layer: *li, feature: n.0, label: n.1, distance: 0.0, inside: false });
            }
        }
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        out
    }

    /// Where a point aimed at the ground snaps to: the best of what everything
    /// drawn and on offers within `reach` feet (`sbmm_core::snap`: a named
    /// point, a vertex, a crossing, a midpoint, the perpendicular from `from`
    /// — the sketch's last point — and the nearest point of a line), what kind
    /// of place it is, and whose. The sketch itself offers nothing, nor does
    /// a class put away or a place that is only a name. `held` is one of the
    /// user's own features whose shape is in the hand: it offers its points
    /// and nothing of its lines, or a point being pulled off a line would
    /// stick to the line it is leaving.
    pub fn snap(&self, x: f64, y: f64, reach: f64, ft_per_px: f64, from: Option<[f64; 2]>, held: Option<u32>) -> Option<Snapped> {
        use sbmm_core::snap::{best, Mark, Seg};
        let (mut segs, mut marks, mut owners): (Vec<Seg>, Vec<Mark>, Vec<(usize, u32)>) = (Vec::new(), Vec::new(), Vec::new());
        // (a feature's edges come one after another, and a point comes once: the last owner is the only one to look at)
        let mut owner = |li: usize, feature: u32| {
            if owners.last() != Some(&(li, feature)) {
                owners.push((li, feature));
            }
            owners.len() as u32 - 1
        };
        for (li, l) in self.list.iter().enumerate().filter(|(_, l)| l.on && l.opacity > 0.0 && !unlisted(&l.decl.id) && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m)) {
            let Some(v) = l.loaded.as_ref() else { continue };
            let own = l.decl.id == WORK;
            for (feature, a, b) in v.index.segments_near(&v.vector, x, y, reach).into_iter().filter(|s| !self.put_away(li, s.0)) {
                let of = owner(li, feature);
                if own && held == Some(feature) {
                    marks.extend([a, b].map(|at| Mark { at, of, named: false }));
                } else {
                    segs.push(Seg { a, b, of });
                }
            }
            for h in v.index.near(&v.vector, x, y, reach).into_iter().filter(|h| h.distance.is_finite() && v.vector.features[h.feature as usize].kind == sbmm_core::vector::Kind::Point && !self.only_a_name(li, h.feature) && !self.put_away(li, h.feature)) {
                if let Some((at, _)) = v.vector.nearest_vertex(h.feature, x, y) {
                    // one of the user's own points is named by the store, whatever the layer writes beside it
                    marks.push(Mark { at, of: owner(li, h.feature), named: own || !v.vector.features[h.feature as usize].label.is_empty() });
                }
            }
        }
        let s = best([x, y], reach, from, &segs, &marks)?;
        // whose: its own name, or its layer's; one of the user's own by its number, for the store to name
        let whose = |of: u32| {
            let (li, feature) = owners[of as usize];
            let l = &self.list[li];
            let name = l.loaded.as_ref().map_or("", |v| v.vector.features[feature as usize].label.as_str());
            let own = (l.decl.id == WORK).then_some(feature);
            Owner { name: if name.is_empty() || own.is_some() { l.decl.label.clone() } else { name.to_string() }, own }
        };
        Some(Snapped { at: s.at, kind: s.kind, of: whose(s.of), with: s.with.filter(|w| *w != s.of).map(whose) })
    }

    /// A feature as the layer holds it to draw: its class, its own colour
    /// (`0xRRGGBB`, 0 for none) and how many parts of it there are (none: it
    /// keeps its place and has nothing on the view).
    pub fn drawn_as(&self, i: usize, feature: u32) -> Option<(u16, u32, u32)> {
        let f = self.list[i].loaded.as_ref()?.vector.features.get(feature as usize)?;
        Some((f.class, f.tint, f.parts))
    }

    /// The names of a loaded layer's features, in feature order.
    pub fn feature_names(&self, i: usize) -> Option<Vec<&str>> {
        Some(self.list[i].loaded.as_ref()?.vector.features.iter().map(|f| f.label.as_str()).collect())
    }

    pub fn feature_points(&self, i: usize) -> Option<Vec<f64>> {
        let v = &self.list[i].loaded.as_ref()?.vector;
        Some(v.features.iter().flat_map(|f| (f.kind == sbmm_core::vector::Kind::Point).then(|| v.anchor(f)).flatten().unwrap_or([f64::NAN; 2])).collect())
    }

    /// A polygon feature's outer ring (its first, if it has several parts), world feet.
    pub fn outer_ring(&self, i: usize, feature: u32) -> Option<Vec<[f64; 2]>> {
        let v = &self.list[i].loaded.as_ref()?.vector;
        let f = v.features.get(feature as usize).filter(|f| f.kind == sbmm_core::vector::Kind::Polygon)?;
        v.parts_of(f).iter().find(|p| !p.hole).map(|p| v.part(p).to_vec())
    }

    /// A feature's own shape, to mark it by: its lines (a polygon's rings,
    /// closed) and, for a point, its place.
    pub fn shape(&self, i: usize, feature: u32) -> Option<(Vec<Vec<[f64; 2]>>, Vec<[f64; 2]>)> {
        use sbmm_core::vector::Kind;
        let v = &self.list[i].loaded.as_ref()?.vector;
        let f = v.features.get(feature as usize)?;
        let (mut lines, mut marks) = (Vec::new(), Vec::new());
        for p in v.parts_of(f) {
            let mut c = v.part(p).to_vec();
            match f.kind {
                Kind::Point => marks.extend(c.first().copied()),
                Kind::Line => lines.push(c),
                Kind::Polygon => {
                    if c.first() != c.last() {
                        c.extend(c.first().copied());
                    }
                    lines.push(c);
                }
            }
        }
        lines.retain(|l| l.len() >= 2);
        (!lines.is_empty() || !marks.is_empty()).then_some((lines, marks))
    }

    /// The box around a loaded layer, or around one of its features: `[x0, y0, x1, y1]`.
    pub fn extent(&self, i: usize, feature: Option<u32>) -> Option<[f64; 4]> {
        let v = &self.list[i].loaded.as_ref()?.vector;
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let mut grow = |f: &sbmm_core::vector::Feature| {
            let x = v.bbox(f);
            b = [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])];
        };
        match feature {
            Some(f) => {
                let f = v.features.get(f as usize)?;
                grow(f);
                // a place is as big as the thing it names: going to "Herman Impoundment" frames the impoundment
                let half = f.extent as f64 * 0.5;
                b = [b[0] - half, b[1] - half, b[2] + half, b[3] + half];
            }
            None => v.features.iter().for_each(&mut grow),
        }
        b[0].is_finite().then_some(b)
    }

    /// The names a loaded layer wants drawn, each with the style it is set in,
    /// if it has no picture of them yet.
    pub fn label_texts(&self, i: usize) -> Option<&[(String, String)]> {
        let l = self.list[i].loaded.as_ref()?;
        (l.atlas.is_none() && !l.texts.is_empty()).then_some(&l.texts[..])
    }

    /// The picture of a layer's names: `rects` is `[x, y, w, h]` per name in
    /// texture pixels, in the order `label_texts` gave them; `scale` is texture
    /// pixels per CSS pixel.
    #[allow(clippy::too_many_arguments)]
    pub fn put_label_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, i: usize, source: web_sys::ImageBitmap, rects: &[f32], scale: f32) {
        let Some(l) = self.list[i].loaded.as_mut() else { return };
        let (w, h) = (source.width().max(1), source.height().max(1));
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("names"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        // straight alpha, as the picture was made: WebGL2 cannot be asked to
        // premultiply on the way in, and the shader does it in one multiply
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("names"),
            layout: &self.label_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.label_sampler) },
            ],
        });
        let where_ = rects.chunks_exact(4).map(|r| ([r[0] / w as f32, r[1] / h as f32, r[2] / w as f32, r[3] / h as f32], [r[2] / scale, r[3] / scale])).collect();
        l.atlas = Some((bind, where_));
    }

    /// Decide this frame's names. `size` is the view in CSS pixels; `z_scale`
    /// the vertical scale it is drawn at; `ground` (scaled) hides a name whose
    /// place is behind a hill.
    pub fn place_labels(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, cam: &Camera, size: DVec2, ft_per_px: f64, z_scale: f32, ground: &dyn Surface) -> u32 {
        // every candidate, layer by layer: (layer, name index within the layer)
        let mut cands: Vec<Label> = Vec::new();
        // (the layer, which of its texts, and which of its named features)
        let mut of: Vec<(usize, usize, usize)> = Vec::new();
        let mut turns: Vec<[f32; 2]> = Vec::new();
        // (a well whose water is known is named with it: its own layer's name for it stands back)
        let wells = self.list.iter().any(|l| l.decl.id == WELL_NAMES && l.loaded.as_ref().is_some_and(|x| x.atlas.is_some() && !x.named.is_empty()));
        for (li, l) in self.list.iter().enumerate() {
            let (Some(x), true) = (l.loaded.as_ref(), l.on && l.opacity > 0.0) else { continue };
            let Some((_, rects)) = x.atlas.as_ref() else { continue };
            if wells && l.decl.id.starts_with(crate::gwater::WELLS) {
                continue;
            }
            if l.decl.label_max_ft_per_px.is_some_and(|m| ft_per_px > m) || l.decl.max_ft_per_px.is_some_and(|m| ft_per_px > m) {
                continue;
            }
            // a point's name stands beside its symbol; a line's or a polygon's, and that of a point
            // with no symbol (a place that is only a name), is centred on its anchor
            for (k, n) in x.named.iter().enumerate() {
                let (Some(z), Some(r)) = (x.named_z.get(k).copied().flatten(), rects.get(n.1 as usize)) else { continue };
                let f = &x.vector.features[n.0 as usize];
                if l.away >> f.class & 1 == 1 {
                    continue;
                }
                let class = l.decl.classes.get(f.class as usize);
                // the class's own rules: big enough on the view to be named, and not a
                // name for the whole of something the view is now inside
                let naming = class.and_then(|c| c.naming.as_ref());
                if naming.is_some_and(|n| ft_per_px < n.min_ft_per_px || (n.min_px > 0.0 && x.vector.across(f) < n.min_px as f64 * ft_per_px)) {
                    continue;
                }
                let sym = class.and_then(|c| c.point.as_ref()).map(|p| p.size);
                let gap = match (f.kind == sbmm_core::vector::Kind::Point, sym) {
                    (true, Some(size)) => size * 0.5 + 4.0,
                    _ if l.decl.id == WELL_NAMES => 10.0,
                    _ => 0.0,
                };
                cands.push(Label { at: DVec3::new(n.2[0], n.2[1], (z * z_scale) as f64), size: r.1, gap, priority: l.decl.label_priority + naming.map_or(0.0, |n| n.priority), line: 0 });
                of.push((li, n.1 as usize, k));
                turns.push([1.0, 0.0]);
            }
            // the contours, each along its line; one so steep here that its lines run together has no name here
            if l.decl.id == WATER_NAMES {
                let across = |f: f32, iv: f64| f as f64 * ft_per_px / iv;
                for m in &self.line_names.0 {
                    let Some(r) = rects.get(m.text as usize) else { continue };
                    if across(m.fall, self.line_names.1) > if m.heavy { 0.09 } else { 0.045 } {
                        continue;
                    }
                    let at = DVec3::new(m.at.x, m.at.y, m.at.z * z_scale as f64);
                    let ((p, a), (q, b)) = (cam.project(at, size), cam.project(at + (m.along * ft_per_px * 12.0).extend(0.0), size));
                    let d = (q - p).normalize_or(DVec2::X);
                    if !(a && b) {
                        continue;
                    }
                    // (read from the left, or from the foot where it stands upright)
                    let d = if d.x < -1e-6 || (d.x < 1e-6 && d.y > 0.0) { -d } else { d };
                    let (c, s) = (d.x.abs() as f32, d.y.abs() as f32);
                    // (the box is the letters': the picture's own margin round them is halo)
                    let (w, h) = (r.1[0] - 4.0, r.1[1] - 5.0);
                    cands.push(Label { at, size: [w * c + h * s, w * s + h * c], gap: 0.0, priority: l.decl.label_priority + if m.heavy { 0.4 } else { 0.0 }, line: m.text + 1 });
                    of.push((li, m.text as usize, usize::MAX));
                    turns.push([d.x as f32, d.y as f32]);
                }
            }
        }
        if self.label_shown.len() != cands.len() {
            self.label_shown = vec![false; cands.len()];
        }
        // no name over the dot that says where the device is: it is the one thing on the view that must be seen
        let mut blocked = self.blocked.clone();
        if let Some(c) = self.clear_of {
            let (q, front) = cam.project(DVec3::new(c[0], c[1], c[2] * z_scale as f64), size);
            if front {
                blocked.push([q.x as f32 - 12.0, q.y as f32 - 12.0, q.x as f32 + 12.0, q.y as f32 + 12.0]);
            }
        }
        let mut placed = labels::place(&cands, cam, size, &self.label_shown, 220, &blocked);
        // in a tilted view, a name whose place is behind a hill is not shown
        if cam.elevation < 1.45 {
            let eye = cam.eye();
            placed.retain(|p| {
                let at = cands[p.label as usize].at;
                let d = at - eye;
                let far = d.length();
                // (a name on the water table is under the ground, and is read through it)
                self.list[of[p.label as usize].0].decl.id == WATER_NAMES || ground.raycast(eye, d / far).is_none_or(|hit| (hit - eye).length() > far * 0.97 - 12.0)
            });
        }
        self.label_shown.iter_mut().for_each(|s| *s = false);
        let mut inst: Vec<(usize, LabelInst)> = Vec::with_capacity(placed.len());
        self.label_last.clear();
        for p in &placed {
            self.label_shown[p.label as usize] = true;
            let (li, text, k) = of[p.label as usize];
            let x = self.list[li].loaded.as_ref().unwrap();
            let r = &x.atlas.as_ref().unwrap().1[text];
            // a feature with a colour of its own is named in it — most of the way: a name is read, and is lighter than its line
            let own = x.named.get(k).map_or(0, |n| x.vector.features[n.0 as usize].tint);
            let ch = |shift: u32| if own == 0 { 1.0 } else { 0.3 + 0.7 * ((own >> shift & 255) as f32 / 255.0) };
            inst.push((li, LabelInst { rect: [p.centre[0], p.centre[1], r.1[0], r.1[1]], uv: r.0, tint: [ch(16), ch(8), ch(0), self.list[li].opacity], turn: turns[p.label as usize] }));
            self.label_last.push((li, text as u32, k, [p.centre[0], p.centre[1], r.1[0], r.1[1]]));
        }
        inst.sort_by_key(|i| i.0);
        self.label_runs.clear();
        for (k, (li, _)) in inst.iter().enumerate() {
            match self.label_runs.last_mut() {
                Some(r) if r.0 == *li => r.2 += 1,
                _ => self.label_runs.push((*li, k as u32, 1)),
            }
        }
        let data: Vec<LabelInst> = inst.into_iter().map(|i| i.1).collect();
        if data.len() as u64 > self.label_cap {
            self.label_cap = (data.len() as u64).next_power_of_two();
            self.label_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels"), size: self.label_cap * std::mem::size_of::<LabelInst>() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        queue.write_buffer(&self.label_buf, 0, bytemuck::cast_slice(&data));
        data.len() as u32
    }

    /// The names on the last frame, as JSON: `[{layer, name, box: [centre x, centre y, w, h]}]`.
    pub fn labels_json(&self) -> String {
        let out: Vec<_> = self
            .label_last
            .iter()
            .filter_map(|(li, k, _, b)| {
                let l = &self.list[*li];
                let x = l.loaded.as_ref()?;
                Some(serde_json::json!({ "layer": l.decl.id, "name": x.texts.get(*k as usize)?.0, "box": b }))
            })
            .collect();
        serde_json::Value::Array(out).to_string()
    }

    /// Draw the names `place_labels` chose.
    pub fn draw_labels<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.label_runs.is_empty() {
            return;
        }
        pass.set_pipeline(&self.label_pipeline);
        pass.set_vertex_buffer(0, self.quad_vb.slice(..));
        pass.set_vertex_buffer(1, self.label_buf.slice(..));
        pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        for &(li, first, n) in &self.label_runs {
            if let Some((bind, _)) = self.list[li].loaded.as_ref().and_then(|l| l.atlas.as_ref()) {
                pass.set_bind_group(0, bind, &[]);
                pass.draw_indexed(0..6, 0, first..first + n);
            }
        }
    }

    pub fn loaded(&self, i: usize) -> Option<usize> {
        self.list[i].loaded.as_ref().map(|l| l.vector.features.len())
    }
}
