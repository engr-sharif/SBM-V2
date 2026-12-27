//! Holes standing in the ground as columns (`columns.wgsl`; the chunk, the
//! bands, the shape and the pointing are sbmm-core's).
//!
//! One prism, one buffer of instances — a band of a hole each, then the
//! collars — and one draw of it with the ground, against the ground's depth;
//! then, with the layers, one more of the same buffer for what the ground
//! hides, faint. The buffer holds only what is to be drawn: the holes of the
//! layers that are on, less those a standing section draws on its own wall. It
//! is written again when either changes, not when the view moves.
//!
//! WHAT THE COLUMNS SHOW is what was logged down each hole, or a METAL the
//! laboratory found (`sbmm_core::metals`): the tables of it are the ones the
//! holes' cards are made from, fetched the first time a metal is asked for. The
//! stretches over a metal's level are together at the end of the buffer, and
//! are drawn once more as the glow round them.

use super::*;
use bytemuck::{Pod, Zeroable};
use sbmm_core::columns::{self, Columns, Hit, Hole};
use sbmm_core::metals::{self, Count, Read, Sample, Scale, Table as Lab};
use std::collections::BTreeMap;

/// One prism as the shader takes it (`columns::Inst`).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Inst {
    at: [f32; 4],
    wide: [f32; 3],
    rgb: [u8; 4],
}

/// How near a hole must be to a point a standing section names, feet, to be that hole.
const SAME_FT: f64 = 1.0;

/// The holes, once their chunk has arrived.
struct Table {
    cols: Columns,
    inst: wgpu::Buffer,
    /// Which of the chunk's layers are drawn.
    on: Vec<bool>,
    /// The holes a standing section draws on its wall: not drawn here while it stands.
    away: Vec<bool>,
    /// How many prisms the buffer has room for.
    room: usize,
    /// Which of the laboratory's tables each of the chunk's layers is in, if it is in one.
    lab: Vec<Option<String>>,
    /// What the buffer holds: prisms, and the holes they are of; and which of the prisms glow.
    prisms: u32,
    hot: std::ops::Range<u32>,
    holes: u32,
    /// The buffer is not what is to be drawn.
    stale: bool,
}

pub struct Holes {
    solid: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
    halo: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    ghost_layout: wgpu::BindGroupLayout,
    ghost_bind: wgpu::BindGroup,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    indices: u32,
    table: Option<Table>,
    /// Where a standing section says its holes are (world feet), kept for a chunk that arrives after it stood.
    named: Vec<[f64; 2]>,
    /// Whether the last frame drew what the ground hides.
    pub ghosted: bool,
    /// The laboratory's tables that have arrived; the metal asked for (none: what was logged); and, once every table
    /// a layer that is on needs is here, its scale.
    tables: BTreeMap<String, Lab>,
    metal: Option<String>,
    scale: Option<Scale>,
    /// The depth being read on a hole's log: where the hole is, and how far down it. A lit ring round the column there.
    read: Option<[f64; 3]>,
}

/// The ring at the depth being read: how much wider than its column, half its height in feet, and lit from within.
const READ: ([f32; 3], [u8; 4]) = ([1.75, 0.22, 2.0], [0x5F, 0xE0, 0xD3, 0xFF]);

/// What a column says of a metal at a depth: the sample that speaks for it, what it read, and its colour.
pub struct Said<'a> {
    pub sample: Option<&'a Sample>,
    pub read: Option<Read>,
    pub word: String,
    pub duplicate: Option<String>,
    pub over: bool,
    pub rgb: [u8; 3],
}

impl Holes {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, reach: &wgpu::TextureView, under: &wgpu::Buffer) -> Holes {
        // (how thin a column may be is said once, in sbmm-core, where a pointer is asked against the same two numbers)
        let source = format!("{}\n{}\nconst MIN_FT: f32 = {:?};\nconst MIN_PX: f32 = {:?};\n{}", include_str!("common.wgsl"), include_str!("round.wgsl"), columns::MIN_FT as f32, columns::MIN_PX as f32, include_str!("columns.wgsl"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("columns"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let uniform = || wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let how = wgpu::BindGroupLayoutEntry { binding: 2, ..uniform() };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("columns"), entries: &[uniform()] });
        // the ghost reads how far the ground is at its pixel, as the layers do
        let ghost_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("columns ghost"),
            entries: &[
                uniform(),
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                how,
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("columns"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] });
        let ghost_bind = ghost_group(device, &ghost_layout, globals, reach, under);
        let buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3] }),
            Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x3, 4 => Unorm8x4] }),
        ];
        // the prism is closed: the far side of one is never seen, and what the ground hides is drawn once a pixel
        let primitive = wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() };
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("columns"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let solid = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("columns"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &buffers },
            primitive,
            depth_stencil: Some(wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let ghost_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("columns ghost"), bind_group_layouts: &[Some(&ghost_layout)], immediate_size: 0 });
        // premultiplied colour over what the ground drew, as the layers are
        let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        // (the glow is added to what is there: it is told so by an alpha of nothing)
        let seen_through = |label, vs, fs| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&ghost_pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: &buffers },
            primitive,
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: over, alpha: crate::post::APART }), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let (ghost, halo) = (seen_through("columns ghost", "vs", "ghost_fs"), seen_through("columns glow", "halo_vs", "halo_fs"));
        let (verts, idx) = columns::prism();
        let make = |label, usage, bytes: &[u8]| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, bytes);
            b
        };
        let mut ib_bytes: Vec<u8> = bytemuck::cast_slice(&idx).to_vec();
        ib_bytes.resize(ib_bytes.len().next_multiple_of(4), 0);
        Holes {
            solid,
            ghost,
            halo,
            bind,
            ghost_layout,
            ghost_bind,
            vb: make("column shape", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&verts)),
            ib: make("column shape", wgpu::BufferUsages::INDEX, &ib_bytes),
            indices: idx.len() as u32,
            table: None,
            named: Vec::new(),
            ghosted: false,
            tables: BTreeMap::new(),
            metal: None,
            scale: None,
            read: None,
        }
    }

    /// The view has another size: the ground's depth is another texture.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView, under: &wgpu::Buffer) {
        self.ghost_bind = ghost_group(device, &self.ghost_layout, globals, reach, under);
    }

    /// The chunk has arrived; `lab` says which of the laboratory's tables a layer is in. Answers how many holes it has.
    pub fn put(&mut self, device: &wgpu::Device, bytes: &[u8], lab: impl Fn(&str) -> Option<String>) -> Result<usize, String> {
        let cols = Columns::from_json(std::str::from_utf8(bytes).map_err(|e| format!("columns: {e}"))?)?;
        // room for every band and both collars of every hole, and the ring at the depth being read: what was logged always fits
        let room = cols.holes.iter().map(|h| h.bands.len() + 2).sum::<usize>() + 1;
        let n = cols.holes.len();
        let away = taken(&cols, &self.named);
        let lab = cols.layers.iter().map(|l| lab(l)).collect();
        self.table = Some(Table { on: vec![false; cols.layers.len()], away, cols, inst: buffer(device, room), room, lab, prisms: 0, hot: 0..0, holes: 0, stale: true });
        self.weigh();
        Ok(n)
    }

    /// One of the laboratory's tables has arrived.
    pub fn put_lab(&mut self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let t = Lab::from_json(std::str::from_utf8(bytes).map_err(|e| format!("{key}: {e}"))?).map_err(|e| format!("{key}: {e}"))?;
        self.tables.insert(key.into(), t);
        self.weigh();
        Ok(())
    }

    /// The columns show a metal, or (none) what was logged. False if there is no such metal in the tables that are here.
    pub fn set_metal(&mut self, metal: Option<&str>) -> bool {
        if metal.is_some_and(|m| !self.tables.is_empty() && self.tables.values().all(|t| t.metal(m).is_none())) {
            return false;
        }
        self.metal = metal.map(String::from);
        self.weigh();
        true
    }

    pub fn metal(&self) -> Option<&str> {
        self.metal.as_deref()
    }

    /// The scale the metal is drawn on and the samples there are of it in the holes that are on; none until the tables are here.
    /// (Counted when it is asked, of the layers `drawn` says are on: what the page is told is not a frame behind. A hole a
    /// standing section has taken is still one of them.)
    pub fn scale(&self, drawn: impl Fn(&str) -> bool) -> Option<(&Scale, Count)> {
        let (s, t) = (self.scale.as_ref()?, self.table.as_ref());
        let mut n = Count::default();
        if let Some(t) = t {
            let on: Vec<bool> = t.cols.layers.iter().map(|l| drawn(l.as_str())).collect();
            for h in t.cols.holes.iter().filter(|h| on[h.layer as usize]) {
                if let Some((m, list)) = Self::samples(&self.tables, &t.lab, h).and_then(|(l, x)| Some((l.metal(&s.metal)?, x))) {
                    n.add(list, m, s);
                }
            }
        }
        Some((s, n))
    }

    /// The tables a metal needs that are not here, of the layers `drawn` says are on.
    pub fn lacking(&self, drawn: impl Fn(&str) -> bool) -> Vec<&str> {
        let (Some(t), Some(_)) = (&self.table, &self.metal) else { return Vec::new() };
        let mut out: Vec<&str> = t.cols.layers.iter().zip(&t.lab).filter(|(l, _)| drawn(l)).filter_map(|(_, k)| k.as_deref()).filter(|k| !self.tables.contains_key(*k)).collect();
        out.dedup();
        out
    }

    /// The metal's scale over every table that is here, and the buffer to be written again.
    fn weigh(&mut self) {
        let all: Vec<&Lab> = self.tables.values().collect();
        self.scale = self.metal.as_deref().and_then(|m| Scale::of(&all, m));
        if let Some(t) = self.table.as_mut() {
            t.stale = true;
        }
    }

    /// The samples of a hole, where its layer is in a table that is here and the hole is in it.
    fn samples<'a>(tables: &'a BTreeMap<String, Lab>, lab: &[Option<String>], h: &Hole) -> Option<(&'a Lab, &'a [Sample])> {
        let t = tables.get(lab[h.layer as usize].as_deref()?)?;
        Some((t, t.records.get(&h.name)?))
    }

    /// The holes a standing section draws on its wall, by where they are
    /// (`x, y` pairs, world feet): their columns are not drawn while it
    /// stands. None: every hole has its column again.
    pub fn set_away(&mut self, xy: &[f64]) {
        self.named = xy.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        if let Some(t) = self.table.as_mut() {
            let away = taken(&t.cols, &self.named);
            t.stale |= away != t.away;
            t.away = away;
        }
    }

    /// A hole's log is being read at a depth (`x, y`, feet down), or it is no longer. True when that is a change.
    pub fn set_read(&mut self, at: Option<[f64; 3]>) -> bool {
        let new = at != self.read;
        self.read = at;
        if let Some(t) = self.table.as_mut() {
            t.stale |= new;
        }
        new
    }

    /// Decide what is drawn: the holes of the layers `drawn` says are on.
    /// The buffer is written only when that is not what it holds. Answers
    /// `(holes, prisms)` to be drawn.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, origin: [f64; 2], drawn: impl Fn(&str) -> bool) -> (u32, u32) {
        let Some(t) = self.table.as_mut() else { return (0, 0) };
        let on: Vec<bool> = t.cols.layers.iter().map(|l| drawn(l.as_str())).collect();
        if on != t.on {
            t.on = on;
            t.stale = true;
        }
        if t.stale {
            t.stale = false;
            let shown = |i: usize, h: &Hole| t.on[h.layer as usize] && !t.away[i];
            let mut hot = 0..0;
            let mut all = match &self.scale {
                None => made_of(columns::instances(&t.cols, origin, shown)),
                Some(scale) => {
                    let (mut out, mut over) = (Vec::new(), Vec::new());
                    for (i, h) in t.cols.holes.iter().enumerate() {
                        if shown(i, h) {
                            let (m, s) = Self::samples(&self.tables, &t.lab, h).and_then(|(l, s)| Some((l.metal(&scale.metal)?, s))).unwrap_or((usize::MAX, &[]));
                            metals::instances(h, s, m, scale, origin, &mut out, &mut over);
                        }
                    }
                    hot = out.len() as u32..(out.len() + over.len()) as u32;
                    out.extend(over);
                    // the collars, over the stretches as they are over the bands; the contact's is white, because its own
                    // gold is what a result just over its level is
                    out.extend(columns::collars(&t.cols, origin, shown).into_iter().map(|(at, wide, c)| (at, wide, if c[..3] == columns::CONTACT { [0xF6, 0xF3, 0xE8, 0xFF] } else { c })));
                    out
                }
            };
            if let Some((h, d)) = self.read.and_then(|r| Some((t.cols.holes.iter().enumerate().find(|(i, h)| shown(*i, h) && (h.x - r[0]).hypot(h.y - r[1]) <= SAME_FT)?.1, r[2]))) {
                // (with no metal to glow, it is the ring that does)
                if hot.is_empty() {
                    hot = all.len() as u32..all.len() as u32 + 1;
                }
                all.push(([(h.x - origin[0]) as f32, (h.y - origin[1]) as f32, (h.z - d.clamp(0.0, h.depth)) as f32, 0.0], READ.0, READ.1));
            }
            let inst: Vec<Inst> = all.into_iter().map(|(at, wide, rgb)| Inst { at, wide, rgb }).collect();
            t.prisms = inst.len() as u32;
            t.hot = hot;
            t.holes = t.cols.holes.iter().enumerate().filter(|(i, h)| shown(*i, h)).count() as u32;
            if inst.len() > t.room {
                t.room = inst.len();
                t.inst = buffer(device, t.room);
            }
            if !inst.is_empty() {
                queue.write_buffer(&t.inst, 0, bytemuck::cast_slice(&inst));
            }
        }
        (t.holes, t.prisms)
    }

    /// What a hole says of the metal at a depth, while the columns show one.
    pub fn said(&self, h: &Hole, depth: f64) -> Option<Said<'_>> {
        let (scale, t) = (self.scale.as_ref()?, self.table.as_ref()?);
        let none = || Said { sample: None, read: None, word: String::new(), duplicate: None, over: false, rgb: metals::UNSAMPLED };
        let Some((lab, samples)) = Self::samples(&self.tables, &t.lab, h) else { return Some(none()) };
        let m = lab.metal(&scale.metal)?;
        // (the foot of the hole is the last sample's, not nothing)
        let Some(s) = metals::speaks(samples, m, depth.min(h.depth - 1e-6)).map(|i| &samples[i]) else { return Some(none()) };
        let word = |row: &str| row.split(' ').nth(m).unwrap_or("").to_string();
        let read = s.read(m)?;
        let (over, rgb) = match read { Read::Found(v) => (scale.over(v), scale.colour(v)), Read::Under(_) => (false, metals::LIMIT) };
        Some(Said { sample: Some(s), read: Some(read), word: word(&s.4), duplicate: s.5.as_deref().map(word), over, rgb })
    }

    /// How many triangles a prism is.
    pub fn faces(&self) -> u32 {
        self.indices / 3
    }

    /// The chunk, once it has arrived.
    pub fn table(&self) -> Option<&Columns> {
        self.table.as_ref().map(|t| &t.cols)
    }

    /// What is drawn and what is not: `(holes drawn, prisms, holes a standing section has taken)`.
    pub fn count(&self) -> (u32, u32, u32) {
        self.table.as_ref().map_or((0, 0, 0), |t| (t.holes, t.prisms, t.away.iter().zip(&t.cols.holes).filter(|(a, h)| **a && t.on[h.layer as usize]).count() as u32))
    }

    /// The column a ray points at, of those drawn (`columns::pick`).
    #[allow(clippy::too_many_arguments)]
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], forward: [f64; 3], z_scale: f64, px_ft: f64, reach_px: f64, far: f64) -> Option<(Hit, &Hole, &str)> {
        let t = self.table.as_ref().filter(|t| t.holes > 0)?;
        let hit = columns::pick(&t.cols, |i, h| t.on[h.layer as usize] && !t.away[i], o, d, forward, z_scale, px_ft, reach_px, far)?;
        let h = &t.cols.holes[hit.hole];
        Some((hit, h, t.cols.layers[h.layer as usize].as_str()))
    }

    fn bound<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> Option<u32> {
        let t = self.table.as_ref().filter(|t| t.prisms > 0 && !t.stale)?;
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_vertex_buffer(1, t.inst.slice(..t.prisms as u64 * std::mem::size_of::<Inst>() as u64));
        pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint16);
        Some(t.prisms)
    }

    /// With the ground, against its depth: what the ground does not hide.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.table.as_ref().is_none_or(|t| t.prisms == 0) {
            return;
        }
        pass.set_pipeline(&self.solid);
        pass.set_bind_group(0, &self.bind, &[]);
        if let Some(n) = self.bound(pass) {
            pass.draw_indexed(0..self.indices, 0, 0..n);
        }
    }

    /// With the layers, over the ground: what the ground hides, faint; and before it the glow round what is over its level.
    pub fn draw_ghost<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if !self.ghosted || self.table.as_ref().is_none_or(|t| t.prisms == 0) {
            return;
        }
        if let Some(hot) = self.table.as_ref().map(|t| t.hot.clone()).filter(|r| !r.is_empty()) {
            pass.set_pipeline(&self.halo);
            pass.set_bind_group(0, &self.ghost_bind, &[]);
            if self.bound(pass).is_some() {
                pass.draw_indexed(0..self.indices, 0, hot);
            }
        }
        pass.set_pipeline(&self.ghost);
        pass.set_bind_group(0, &self.ghost_bind, &[]);
        if let Some(n) = self.bound(pass) {
            pass.draw_indexed(0..self.indices, 0, 0..n);
        }
    }
}

/// Say to the shader what each logged stretch is made of, in the fourth number of its colour (250 and its class, waste
/// first; 254 and over, nothing): it is drawn with the grain of it (`columns.wgsl`, `made`).
fn made_of(mut all: Vec<columns::Inst>) -> Vec<columns::Inst> {
    for (_, wide, c) in all.iter_mut().filter(|i| i.1[1] == 0.0) {
        debug_assert!(wide[2] == 0.0);
        if let Some(k) = columns::CLASSES[..3].iter().position(|k| k.2 == c[..3]) {
            c[3] = 251 + k as u8;
        }
    }
    all
}

/// Which holes stand where a section says its own do.
fn taken(cols: &Columns, named: &[[f64; 2]]) -> Vec<bool> {
    cols.holes.iter().map(|h| named.iter().any(|p| (p[0] - h.x).hypot(p[1] - h.y) <= SAME_FT)).collect()
}

fn buffer(device: &wgpu::Device, room: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some("columns"), size: (room * std::mem::size_of::<Inst>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn ghost_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView, under: &wgpu::Buffer) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("columns ghost"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }, wgpu::BindGroupEntry { binding: 2, resource: under.as_entire_binding() }],
    })
}

#[wasm_bindgen]
impl Engine {
    /// Mark the depth a hole's log is being read at on its column: the hole that stands at `x, y`, `down` feet under
    /// its ground. Nothing where it has no column.
    pub fn mark_down(&mut self, x: f64, y: f64, down: f64) {
        self.holes.set_read((x.is_finite() && y.is_finite() && down.is_finite()).then_some([x, y, down]));
    }

    /// The log is no longer read there. True when it was.
    pub fn unmark_down(&mut self) -> bool {
        self.holes.set_read(None)
    }

    /// The depth marked on a hole's column, for a test: `[x, y, down]`, or nothing.
    pub fn marked_down(&self) -> Vec<f64> {
        self.holes.read.map_or(Vec::new(), |r| r.to_vec())
    }
}
