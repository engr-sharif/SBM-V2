//! The water under the site on the GPU: the wells as pipes with the water in
//! them (`wells.wgsl`), and the water table through them (`watertable.wgsl`).
//! What a well is made of, and the reading of the table at a place, are
//! sbmm-core's (`wells`).
//!
//! The page hands over the wells once, the level in each for the date looked
//! at, and the two rounds either side of that date; while the date moves
//! between two rounds only numbers change. Nothing is drawn, or kept on the
//! GPU, until it has been handed over; and nothing here asks for a frame.

use crate::layers::{self, LineName};
use crate::Engine;
use bytemuck::{Pod, Zeroable};
use sbmm_core::columns::{self, Columns};
use sbmm_core::glam::{DVec2, DVec3};
use sbmm_core::wells::{self, interval, Pair, Well};
use wasm_bindgen::prelude::*;

/// The layer of the table, and what the wells' layer's id begins with (it ends in how many there are).
/// The names a contour can have: the elevations it can be of, a half foot apart, and then the depths, a foot apart.
const LOWEST: f64 = 1290.0;
const LEVELS: u32 = 240;
const DEPTHS: u32 = 200;
const TEXTS: u32 = LEVELS + DEPTHS;
fn text(n: u32) -> String {
    if n >= LEVELS {
        return format!("{} ft down", n - LEVELS + 1);
    }
    let z = LOWEST + n as f64 * 0.5;
    if z.fract() == 0.0 { format!("1,{:03.0}", z - 1000.0) } else { format!("1,{:05.1}", z - 1000.0) }
}
fn text_of(depth: bool, level: f64) -> Option<u32> {
    let n = if depth { level - 1.0 } else { (level - LOWEST) * 2.0 };
    (n >= 0.0 && n.fract() == 0.0 && n < if depth { DEPTHS } else { LEVELS } as f64).then_some(n as u32 + if depth { LEVELS } else { 0 })
}

pub const TABLE: &str = "invest/water_table";
pub const WELLS: &str = "invest/monitoring_wells";

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Inst {
    at: [f32; 4],
    wide: [f32; 3],
    rgb: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable, Default)]
struct Uniform {
    at: [f32; 4],
    size: [f32; 4],
    walled: [f32; 4],
    scale: [f32; 4],
}

/// The wells, once they have been handed over.
struct Pipes {
    wells: Vec<Well>,
    level: Vec<Option<f64>>,
    holes: Columns,
    inst: wgpu::Buffer,
    /// The wells a standing section has on its wall, by where they are.
    away: Vec<bool>,
    count: u32,
    drawn: u32,
    on: bool,
    stale: bool,
}

/// A piece of a way the water goes: its two ends, each with how far along it is; how long the way is, whether it comes from
/// the impoundment, whether it comes to the lake, and where along it the light begins.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Piece {
    a: [f32; 4],
    b: [f32; 4],
    of: [f32; 4],
}

/// The ways, once some have been handed over.
struct Ways {
    buf: wgpu::Buffer,
    count: u32,
    lines: u32,
}

/// The table, once a round of it has been handed over.
struct Sheet {
    pair: Pair,
    tex: wgpu::Texture,
    ib: wgpu::Buffer,
    indices: u32,
    solid: wgpu::BindGroup,
    ghost: wgpu::BindGroup,
}

pub struct Water {
    wells_solid: wgpu::RenderPipeline,
    wells_ghost: wgpu::RenderPipeline,
    wells_bind: wgpu::BindGroup,
    wells_ghost_layout: wgpu::BindGroupLayout,
    wells_ghost_bind: wgpu::BindGroup,
    vb: wgpu::Buffer,
    prism_ib: wgpu::Buffer,
    prism: u32,
    pipes: Option<Pipes>,
    table_solid: wgpu::RenderPipeline,
    table_ghost: wgpu::RenderPipeline,
    table_layouts: [wgpu::BindGroupLayout; 2],
    uniform: wgpu::Buffer,
    was: Uniform,
    sheet: Option<Sheet>,
    ways_ink: wgpu::RenderPipeline,
    quad: wgpu::Buffer,
    ways: Option<Ways>,
    /// What the colour says (0 the water's elevation, 1 its depth below ground), and the ends of the colours.
    colour: [f32; 3],
    /// Whether the ways the water goes are drawn.
    arrows: bool,
    /// How far apart the contours are and which are heavy, feet, as last drawn; whether they are named; and what their
    /// names were last laid out for.
    lines: (f64, f64),
    named: bool,
    named_for: Option<(u64, bool, bool)>,
    /// The ground is cut open to show a standing section's wall.
    pub walled: bool,
    /// Drawn this frame: the table; what the ground hides of the wells.
    shown: bool,
    ghosted: bool,
}

const VF: wgpu::ShaderStages = wgpu::ShaderStages::VERTEX_FRAGMENT;

fn uniform_at(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: VF, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }
}
fn texture_at(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }
}

/// The two ways a thing under the ground is drawn: with the ground and against its depth, and over the picture where
/// the ground hides it.
#[allow(clippy::too_many_arguments)]
fn pair_of(device: &wgpu::Device, label: &str, source: &str, layouts: [&wgpu::BindGroupLayout; 2], buffers: &[Option<wgpu::VertexBufferLayout>], cull: Option<wgpu::Face>, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat) -> [wgpu::RenderPipeline; 2] {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) });
    let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
    let make = |ghost: bool| {
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(layouts[ghost as usize])], immediate_size: 0 });
        let one = |blend| Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL });
        let solid = [one(None), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let laid = [one(Some(wgpu::BlendState { color: over, alpha: over }))];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers },
            primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
            depth_stencil: (!ghost).then(|| wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(if ghost { "ghost_fs" } else { "fs" }), compilation_options: Default::default(), targets: if ghost { &laid } else { &solid } }),
            multiview_mask: None,
            cache: None,
        })
    };
    [make(false), make(true)]
}

fn filled(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut all = bytes.to_vec();
    all.resize(bytes.len().next_multiple_of(4), 0);
    queue.write_buffer(&b, 0, &all);
    b
}

impl Water {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> Water {
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("groundwater"), entries });
        let frag = wgpu::ShaderStages::FRAGMENT;
        let (wells_layout, wells_ghost_layout) = (layout(&[uniform_at(0)]), layout(&[uniform_at(0), texture_at(1, frag)]));
        // (a pipe is as thin as a hole's column may be, and its screen a third wider)
        let source = format!("{}\n{}\nconst MIN_FT: f32 = {:?};\nconst MIN_PX: f32 = {:?};\n{}", include_str!("common.wgsl"), include_str!("round.wgsl"), columns::MIN_FT as f32, columns::MIN_PX as f32 + 1.0, include_str!("wells.wgsl"));
        let buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: 24, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3] }),
            Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x3, 4 => Unorm8x4] }),
        ];
        let [wells_solid, wells_ghost] = pair_of(device, "wells", &source, [&wells_layout, &wells_ghost_layout], &buffers, Some(wgpu::Face::Back), format, ground_depth, depth);
        let table_layouts = [layout(&[uniform_at(0), uniform_at(2), texture_at(3, VF)]), layout(&[uniform_at(0), texture_at(1, frag), uniform_at(2), texture_at(3, VF)])];
        // (seen from over it and from under it)
        let [table_solid, table_ghost] = pair_of(device, "water table", concat!(include_str!("common.wgsl"), include_str!("watertable.wgsl")), [&table_layouts[0], &table_layouts[1]], &[], None, format, ground_depth, depth);
        let (verts, idx) = columns::prism();
        Water {
            wells_bind: device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("wells"), layout: &wells_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] }),
            wells_ghost_bind: ghost_group(device, &wells_ghost_layout, globals, reach),
            wells_solid,
            wells_ghost,
            ways_ink: ways_pipeline(device, &wells_ghost_layout, format),
            wells_ghost_layout,
            vb: filled(device, queue, "a well's shape", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&verts)),
            prism_ib: filled(device, queue, "a well's shape", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&idx)),
            prism: idx.len() as u32,
            pipes: None,
            table_solid,
            table_ghost,
            table_layouts,
            uniform: device.create_buffer(&wgpu::BufferDescriptor { label: Some("water table"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            was: Uniform::default(),
            sheet: None,
            quad: filled(device, queue, "a piece of a way", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&[-1.0f32, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0])),
            ways: None,
            colour: [0.0, 1318.0, 1350.0],
            arrows: true,
            lines: (2.0, 10.0),
            named: false,
            named_for: None,
            walled: false,
            shown: false,
            ghosted: false,
        }
    }

    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.wells_ghost_bind = ghost_group(device, &self.wells_ghost_layout, globals, reach);
        if let Some(s) = self.sheet.as_mut() {
            s.ghost = table_group(device, &self.table_layouts[1], globals, Some(reach), &self.uniform, &s.tex);
        }
    }

    /// The wells are drawn here, and not as columns of the holes' chunk.
    pub fn has_wells(&self) -> bool {
        self.pipes.is_some()
    }

    /// Before a frame: what of it is drawn. `wells` whether their layer is on; `table` how strongly the table's is
    /// drawn (0: off); `tilted` how far the view is over from straight down, 0 to 1; `ft_px` the feet across a pixel.
    /// Answers `(wells, prisms)`.
    pub fn prepare(&mut self, queue: &wgpu::Queue, origin: [f64; 2], wells: bool, table: f32, tilted: f32, ft_px: f64) -> (u32, u32) {
        let mut said = (0, 0);
        if let Some(p) = self.pipes.as_mut() {
            p.stale |= p.on != wells;
            p.on = wells;
            if p.stale {
                p.stale = false;
                let inst: Vec<Inst> = wells::instances(&p.wells, &p.level, origin, |i| wells && !p.away[i]).into_iter().map(|(at, wide, rgb)| Inst { at, wide, rgb }).collect();
                p.count = inst.len() as u32;
                p.drawn = if wells { p.wells.iter().zip(&p.away).filter(|(w, a)| !**a && w.foot().is_some()).count() as u32 } else { 0 };
                if !inst.is_empty() {
                    queue.write_buffer(&p.inst, 0, bytemuck::cast_slice(&inst));
                }
            }
            said = (p.drawn, p.count);
        }
        self.ghosted = tilted > 0.0 && said.1 > 0;
        self.shown = table > 0.0 && self.sheet.is_some();
        if let Some(s) = self.sheet.as_ref().filter(|_| self.shown) {
            let p = &s.pair;
            self.lines = interval(self.colour[0] > 0.5, ft_px);
            let u = Uniform {
                at: [(p.x0 - origin[0]) as f32, (p.y0 - origin[1]) as f32, p.cell as f32, p.mix],
                size: [p.nx as f32, p.ny as f32, table, self.colour[0]],
                // (smooth lines take sixteen readings of the lattice a pixel: from so far that a cell of it is a few pixels, none could be told from its straight ones)
                walled: [self.walled as u32 as f32, self.lines.1 as f32, (p.cell > 5.0 * ft_px) as u32 as f32, 0.0],
                scale: [self.colour[1], self.colour[2], self.lines.0 as f32, 0.0],
            };
            if u != self.was {
                self.was = u;
                queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
            }
        }
        said
    }

    fn pipes_in<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipe: &'a wgpu::RenderPipeline, bind: &'a wgpu::BindGroup) {
        let Some(p) = self.pipes.as_ref().filter(|p| p.count > 0 && !p.stale) else { return };
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, bind, &[]);
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_vertex_buffer(1, p.inst.slice(..p.count as u64 * std::mem::size_of::<Inst>() as u64));
        pass.set_index_buffer(self.prism_ib.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..self.prism, 0, 0..p.count);
    }

    fn table_in<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, ghost: bool) {
        let Some(s) = self.sheet.as_ref().filter(|_| self.shown) else { return };
        pass.set_pipeline(if ghost { &self.table_ghost } else { &self.table_solid });
        pass.set_bind_group(0, if ghost { &s.ghost } else { &s.solid }, &[]);
        pass.set_index_buffer(s.ib.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..s.indices, 0, 0..1);
    }

    /// With the ground, against its depth: what the ground does not hide.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.table_in(pass, false);
        self.pipes_in(pass, &self.wells_solid, &self.wells_bind);
    }

    /// With the layers, over the ground: what it hides of the table.
    pub fn draw_ghost<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.table_in(pass, true);
    }

    /// Whether this frame has anything to draw there.
    pub fn ghosted(&self) -> bool {
        self.ghosted || self.goes()
    }

    fn goes(&self) -> bool {
        self.shown && self.arrows && self.ways.as_ref().is_some_and(|w| w.count > 0)
    }

    /// On the glass: the ways the water goes, and the wells standing through the ground.
    pub fn draw_glass<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if let Some(w) = self.ways.as_ref().filter(|_| self.goes()) {
            pass.set_pipeline(&self.ways_ink);
            pass.set_bind_group(0, &self.wells_ghost_bind, &[]);
            pass.set_vertex_buffer(0, self.quad.slice(..));
            pass.set_vertex_buffer(1, w.buf.slice(..));
            pass.draw(0..6, 0..w.count);
        }
        if self.ghosted {
            self.pipes_in(pass, &self.wells_ghost, &self.wells_ghost_bind);
        }
    }

    /// The names the contours could have, when what they would be is not what it was: worked out again only as the round,
    /// what the lines are of, or how far apart they are changes; the ones on the view are chosen each frame.
    pub fn line_names(&mut self) -> Option<(Vec<LineName>, f64)> {
        let depth = self.colour[0] > 0.5;
        let on = self.named && self.shown;
        let now = on.then_some((self.lines.0.to_bits(), depth, true));
        if now == self.named_for {
            return None;
        }
        self.named_for = now;
        let (iv, heavy) = self.lines;
        let Some(s) = self.sheet.as_ref().filter(|_| on) else { return Some((Vec::new(), iv)) };
        // near enough one another along a line that wherever it crosses the view there is one on it
        let apart = (iv * if depth { 12.0 } else { 40.0 }).clamp(40.0, 160.0);
        let all = s.pair.marks(depth, iv, apart);
        Some((all.into_iter().filter_map(|m| Some(LineName { at: DVec3::new(m.x, m.y, m.z), along: DVec2::from(m.along), text: text_of(depth, m.level)?, fall: m.fall as f32, heavy: (m.level / heavy).fract().abs() < 1e-6 })).collect(), iv))
    }

    /// Whether there are ways for light to run down.
    pub fn flows(&self) -> bool {
        self.arrows && self.ways.is_some()
    }

    /// The wells a standing section has on its wall are not drawn beside it (`columns::Holes::set_away`).
    pub fn set_away(&mut self, xy: &[f64]) {
        if let Some(p) = self.pipes.as_mut() {
            let away: Vec<bool> = p.wells.iter().map(|w| xy.chunks_exact(2).any(|q| (q[0] - w.x).hypot(q[1] - w.y) <= 1.0)).collect();
            p.stale |= away != p.away;
            p.away = away;
        }
    }

    /// The well a ray points at (`columns::pick`), of those drawn: the well, how far below ground the pointer is, how
    /// far off it (pixels), and what it is there.
    #[allow(clippy::too_many_arguments)]
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], forward: [f64; 3], z_scale: f64, px_ft: f64, reach_px: f64) -> Option<(&Well, f64, f64, String, &'static str)> {
        let p = self.pipes.as_ref().filter(|p| p.on && p.count > 0)?;
        let at = |f: u32| p.wells.iter().position(|w| w.feature == f);
        let hit = columns::pick(&p.holes, |_, h| at(h.feature).is_some_and(|i| !p.away[i]), o, d, forward, z_scale, px_ft, reach_px, f64::INFINITY)?;
        let i = at(p.holes.holes[hit.hole].feature)?;
        let (w, level) = (&p.wells[i], p.level[i]);
        let z = w.head() - hit.depth;
        Some((w, w.ground - z, hit.px, w.word(z, level), if level.is_some_and(|l| z <= l) { "#3A9BE0" } else { "#C6CFD6" }))
    }

    /// The water at a place on the date looked at, while the table is drawn.
    pub fn at(&self, x: f64, y: f64) -> Option<wells::At> {
        self.sheet.as_ref().filter(|_| self.shown)?.pair.at(x, y)
    }
}

fn ways_pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ways"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("ways.wgsl")).into()) });
    let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ways"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ways"), bind_group_layouts: &[Some(layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x2] }),
                Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Piece>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4] }),
            ],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: over, alpha: over }), write_mask: wgpu::ColorWrites::ALL })] }),
        multiview_mask: None,
        cache: None,
    })
}

fn ghost_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wells ghost"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }],
    })
}

fn table_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: Option<&wgpu::TextureView>, uniform: &wgpu::Buffer, tex: &wgpu::Texture) -> wgpu::BindGroup {
    let view = tex.create_view(&Default::default());
    let mut entries = vec![
        wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&view) },
    ];
    if let Some(r) = reach {
        entries.push(wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(r) });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("water table"), layout, entries: &entries })
}

#[wasm_bindgen]
impl Engine {
    /// The wells as they are to stand in the ground: `[{"f": place in their
    /// layer, "n": name, "x", "y", "ground", "toc", "top", "bot", "depth"}…]`
    /// (`wells::Well`). From then on they are drawn as pipes, and no more as
    /// plain columns. Answers how many there are.
    pub fn put_wells(&mut self, json: &str) -> Result<u32, JsValue> {
        let wells: Vec<Well> = serde_json::from_str(json).map_err(crate::js_err)?;
        let holes = wells::holes(&wells);
        // room for every stretch a well can come to (the pipe over its screen, the screen, the sump, each cut by the
        // water once), its cap and its mark: the buffer is never grown
        let inst = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("wells"), size: (wells.len().max(1) * 7 * std::mem::size_of::<Inst>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let n = wells.len();
        self.water.pipes = Some(Pipes { level: vec![None; n], away: vec![false; n], wells, holes, inst, count: 0, drawn: 0, on: false, stale: true });
        self.dirty = true;
        Ok(n as u32)
    }

    /// The elevation of the water in each well on the date looked at, in the order the wells were handed over (NaN:
    /// not known). False if that is not one a well.
    pub fn set_well_levels(&mut self, z: &[f64]) -> bool {
        let Some(p) = self.water.pipes.as_mut().filter(|p| p.wells.len() == z.len()) else { return false };
        let level: Vec<Option<f64>> = z.iter().map(|v| v.is_finite().then_some(*v)).collect();
        if level != p.level {
            p.level = level;
            p.stale = true;
            self.dirty = true;
        }
        true
    }

    /// Two rounds of the water table, either side of a date, on one lattice (`lattice`: its south-west node, its cell
    /// and its size as five numbers): the elevation at each node and how strongly it is drawn, 0 to 1, the south row
    /// first, and the ground there. The date is `set_water_date`'s.
    pub fn put_water_table(&mut self, lattice: &[f64], za: &[f32], fa: &[f32], zb: &[f32], fb: &[f32], ground: &[f32]) -> bool {
        let &[x0, y0, cell, nx, ny] = lattice else { return false };
        let mix = self.water.sheet.as_ref().map_or(0.0, |s| s.pair.mix);
        let pair = Pair { x0, y0, cell, nx: nx as usize, ny: ny as usize, z: [za.to_vec(), zb.to_vec()], fade: [fa.to_vec(), fb.to_vec()], ground: ground.to_vec(), mix };
        if !pair.whole() || nx.max(ny) > self.device.limits().max_texture_dimension_2d as f64 {
            return false;
        }
        let (w, h) = (pair.nx as u32, pair.ny as u32);
        if self.water.sheet.as_ref().is_none_or(|s| (s.pair.nx, s.pair.ny) != (pair.nx, pair.ny)) {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("water table"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let mut ix: Vec<u32> = Vec::with_capacity(((w - 1) * (h - 1) * 6) as usize);
            for j in 0..h - 1 {
                for i in 0..w - 1 {
                    let k = j * w + i;
                    ix.extend_from_slice(&[k, k + 1, k + w + 1, k, k + w + 1, k + w]);
                }
            }
            let solid = table_group(&self.device, &self.water.table_layouts[0], &self.globals, None, &self.water.uniform, &tex);
            let ghost = table_group(&self.device, &self.water.table_layouts[1], &self.globals, Some(&self.reach), &self.water.uniform, &tex);
            self.water.sheet = Some(Sheet { pair: Pair::default(), ib: filled(&self.device, &self.queue, "water table", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&ix)), indices: ix.len() as u32, tex, solid, ghost });
        }
        let s = self.water.sheet.as_mut().expect("made above");
        s.pair = pair;
        // (whatever they were named for, it was not this)
        self.water.named_for = Some((0, false, false));
        self.name_lines();
        let s = self.water.sheet.as_mut().expect("made above");
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &s.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&s.pair.texels()),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 16), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.dirty = true;
        true
    }

    /// The ways the water goes on the round looked at: `[[[x, y, elevation]…], whether it comes from the impoundment,
    /// whether it ends in Clear Lake]…`; an empty list takes them away. Answers how many there are.
    pub fn set_water_ways(&mut self, json: &str) -> u32 {
        let ways: Vec<(Vec<[f64; 3]>, bool, bool)> = serde_json::from_str(if json.is_empty() { "[]" } else { json }).unwrap_or_default();
        let Some(o) = self.world.as_ref().map(|w| w.origin) else { return 0 };
        let mut all: Vec<Piece> = Vec::new();
        let mut lines = 0;
        for (n, (p, rim, lake)) in ways.iter().enumerate().filter(|w| w.1 .0.len() > 1) {
            lines += 1;
            let mut at = 0.0f64;
            let far: Vec<f64> = std::iter::once(0.0).chain(p.windows(2).map(|q| { at += (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1]); at })).collect();
            let of = [at as f32, *rim as u32 as f32, *lake as u32 as f32, (n as f32 * 0.618_034).fract()];
            let end = |k: usize| [(p[k][0] - o.x) as f32, (p[k][1] - o.y) as f32, p[k][2] as f32, far[k] as f32];
            all.extend((1..p.len()).map(|k| Piece { a: end(k - 1), b: end(k), of }));
        }
        self.water.ways = (!all.is_empty()).then(|| Ways { buf: filled(&self.device, &self.queue, "ways", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&all)), count: all.len() as u32, lines });
        self.dirty = true;
        lines
    }

    /// How far the date is from the first round handed over towards the second, 0 to 1.
    pub fn set_water_date(&mut self, mix: f32) {
        if let Some(s) = self.water.sheet.as_mut().filter(|s| s.pair.mix != mix.clamp(0.0, 1.0)) {
            s.pair.mix = mix.clamp(0.0, 1.0);
            self.dirty = true;
        }
    }

    /// What the table's colour says — the water's elevation, or (`depth`) how far it is below ground — the two ends of
    /// the colours, feet, and whether the ways it goes are drawn.
    pub fn set_water_style(&mut self, depth: bool, lo: f32, hi: f32, arrows: bool) {
        self.water.colour = [depth as u32 as f32, lo, hi];
        self.water.arrows = arrows;
        self.dirty = true;
    }

    /// The water table at a place on the date looked at, while it is drawn: `[its elevation, feet of fall a foot, the
    /// compass way it falls, the ground there]`; empty where it is not.
    pub fn water_at(&self, x: f64, y: f64) -> Vec<f64> {
        let (Some(a), Some(w)) = (self.water.at(x, y), self.world.as_ref()) else { return Vec::new() };
        let ground = sbmm_core::rig::Surface::height(&crate::Lands(&w.sources, 1.0), x, y).unwrap_or(f64::NAN);
        vec![a.z, a.fall, a.towards, ground]
    }

    /// The groundwater as it is drawn: `{"wells": how many were handed over, "drawn": how many stand now, "prisms",
    /// "table": whether the table is drawn, "nodes", "mix"}`.
    pub fn groundwater(&self) -> String {
        let p = self.water.pipes.as_ref();
        serde_json::json!({
            "wells": p.map_or(0, |p| p.wells.len()), "drawn": p.map_or(0, |p| p.drawn), "prisms": p.map_or(0, |p| p.count), "known": p.map_or(0, |p| p.level.iter().flatten().count()),
            "ghost": self.water.ghosted, "table": self.water.shown, "nodes": self.water.sheet.as_ref().map_or(0, |s| s.pair.nx * s.pair.ny), "mix": self.water.sheet.as_ref().map_or(0.0, |s| s.pair.mix),
            "lines": self.water.lines.0, "heavy": self.water.lines.1,
            "ways": if self.water.goes() { self.water.ways.as_ref().map_or(0, |w| w.lines) } else { 0 },
        })
        .to_string()
    }

    /// Every name a contour can have, once: the picture of them is the same for every round and however near they are
    /// looked at. Which of them are on the view, and where, is each frame's (`Layers::place_labels`).
    fn name_lines(&mut self) {
        let Some(i) = self.layers.find(layers::WATER_NAMES).filter(|&i| self.layers.loaded(i).is_none_or(|n| n == 0)) else { return };
        let mut g = sbmm_core::vector::VectorLayer::default();
        for n in 0..TEXTS {
            // (they have no place of their own: the lines' are handed over apart)
            g.push_point(0, &text(n), [0.0, 0.0]);
        }
        self.layers.install_at(&self.device, i, g, vec![None; TEXTS as usize]);
    }

    /// Whether the contours are named: not while the date moves.
    pub fn set_water_lines(&mut self, on: bool) {
        self.dirty |= self.water.named != on;
        self.water.named = on;
    }

    /// The water table where the pointer is on it — not on the ground over it — as `water_at` says it, after where
    /// that is: `[x, y, elevation, feet of fall a foot, the compass way it falls, the ground there]`; empty where the
    /// table is not drawn under the pointer.
    pub fn water_under(&self, px: f64, py: f64) -> Vec<f64> {
        let (o, d) = self.rig.cam.ray(DVec2::new(px, py), self.rig.size());
        let zs = self.cfg.z_scale as f64;
        if !self.water.shown || d.z > -1e-4 {
            return Vec::new();
        }
        // it is nearly level: from where the ray meets the level it was last found at, in a few steps
        let mut z = 0.5 * (self.water.colour[1] + self.water.colour[2]) as f64;
        if self.water.colour[0] > 0.5 || !(1000.0..2000.0).contains(&z) {
            z = 1330.0;
        }
        let mut found = None;
        for _ in 0..40 {
            let p = o + d * ((z * zs - o.z) / d.z);
            let Some(a) = self.water.at(p.x, p.y) else { found = None; break };
            let off = a.z - z;
            found = Some((p, off));
            if off.abs() < 1e-3 {
                break;
            }
            z += off * 0.8;
        }
        let Some((p, _)) = found.filter(|f| f.1.abs() < 0.05) else { return Vec::new() };
        let at = self.water_at(p.x, p.y);
        if at.is_empty() { at } else { [vec![p.x, p.y], at].concat() }
    }

    /// Names that stand at an elevation of their own, for the wells (an empty list takes them away):
    /// `[[x, y, elevation, name]…]`.
    pub fn set_water_names(&mut self, json: &str) -> bool {
        let Some(i) = self.layers.find(layers::WELL_NAMES) else { return false };
        let v: Vec<(f64, f64, f64, String)> = serde_json::from_str(if json.is_empty() { "[]" } else { json }).unwrap_or_default();
        let mut g = sbmm_core::vector::VectorLayer::default();
        let mut z = Vec::new();
        for (x, y, e, name) in &v {
            g.push_point(0, name, DVec2::new(*x, *y).to_array());
            z.push(Some(*e));
        }
        self.layers.install_at(&self.device, i, g, z);
        self.dirty = true;
        true
    }
}
