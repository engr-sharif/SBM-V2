//! Holes standing in the ground as columns (`columns.wgsl`; the chunk, the
//! bands, the shape and the pointing are sbmm-core's).
//!
//! One prism, one buffer of instances — a band of a hole each, then the
//! collars — and one draw of it with the ground, against the ground's depth;
//! then, with the layers, one more of the same buffer for what the ground
//! hides, faint. The buffer holds only what is to be drawn: the holes of the
//! layers that are on, less those a standing section draws on its own wall. It
//! is written again when either changes, not when the view moves.

use bytemuck::{Pod, Zeroable};
use sbmm_core::columns::{self, Columns, Hit, Hole};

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
    /// What the buffer holds: prisms, and the holes they are of.
    prisms: u32,
    holes: u32,
    /// The buffer is not what is to be drawn.
    stale: bool,
}

pub struct Holes {
    solid: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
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
}

impl Holes {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> Holes {
        // (how thin a column may be is said once, in sbmm-core, where a pointer is asked against the same two numbers)
        let source = format!("{}\nconst MIN_FT: f32 = {:?};\nconst MIN_PX: f32 = {:?};\n{}", include_str!("common.wgsl"), columns::MIN_FT as f32, columns::MIN_PX as f32, include_str!("columns.wgsl"));
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("columns"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let uniform = || wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("columns"), entries: &[uniform()] });
        // the ghost reads how far the ground is at its pixel, as the layers do
        let ghost_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("columns ghost"),
            entries: &[
                uniform(),
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("columns"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] });
        let ghost_bind = ghost_group(device, &ghost_layout, globals, reach);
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
        let ghost = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("columns ghost"),
            layout: Some(&ghost_pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &buffers },
            primitive,
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("ghost_fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: over, alpha: over }), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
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
            bind,
            ghost_layout,
            ghost_bind,
            vb: make("column shape", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&verts)),
            ib: make("column shape", wgpu::BufferUsages::INDEX, &ib_bytes),
            indices: idx.len() as u32,
            table: None,
            named: Vec::new(),
            ghosted: false,
        }
    }

    /// The view has another size: the ground's depth is another texture.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.ghost_bind = ghost_group(device, &self.ghost_layout, globals, reach);
    }

    /// The chunk has arrived. Answers how many holes it has.
    pub fn put(&mut self, device: &wgpu::Device, bytes: &[u8]) -> Result<usize, String> {
        let cols = Columns::from_json(std::str::from_utf8(bytes).map_err(|e| format!("columns: {e}"))?)?;
        // room for every band and both collars of every hole: the buffer is never grown
        let most = cols.holes.iter().map(|h| h.bands.len() + 2).sum::<usize>().max(1);
        let inst = device.create_buffer(&wgpu::BufferDescriptor { label: Some("columns"), size: (most * std::mem::size_of::<Inst>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let n = cols.holes.len();
        let away = taken(&cols, &self.named);
        self.table = Some(Table { on: vec![false; cols.layers.len()], away, cols, inst, prisms: 0, holes: 0, stale: true });
        Ok(n)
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

    /// Decide what is drawn: the holes of the layers `drawn` says are on.
    /// The buffer is written only when that is not what it holds. Answers
    /// `(holes, prisms)` to be drawn.
    pub fn prepare(&mut self, queue: &wgpu::Queue, origin: [f64; 2], drawn: impl Fn(&str) -> bool) -> (u32, u32) {
        let Some(t) = self.table.as_mut() else { return (0, 0) };
        let on: Vec<bool> = t.cols.layers.iter().map(|l| drawn(l.as_str())).collect();
        if on != t.on {
            t.on = on;
            t.stale = true;
        }
        if t.stale {
            t.stale = false;
            let shown = |i: usize, h: &Hole| t.on[h.layer as usize] && !t.away[i];
            let inst: Vec<Inst> = columns::instances(&t.cols, origin, shown).into_iter().map(|(at, wide, rgb)| Inst { at, wide, rgb }).collect();
            t.prisms = inst.len() as u32;
            t.holes = t.cols.holes.iter().enumerate().filter(|(i, h)| shown(*i, h)).count() as u32;
            if !inst.is_empty() {
                queue.write_buffer(&t.inst, 0, bytemuck::cast_slice(&inst));
            }
        }
        (t.holes, t.prisms)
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

    /// With the layers, over the ground: what the ground hides, faint.
    pub fn draw_ghost<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if !self.ghosted || self.table.as_ref().is_none_or(|t| t.prisms == 0) {
            return;
        }
        pass.set_pipeline(&self.ghost);
        pass.set_bind_group(0, &self.ghost_bind, &[]);
        if let Some(n) = self.bound(pass) {
            pass.draw_indexed(0..self.indices, 0, 0..n);
        }
    }
}

/// Which holes stand where a section says its own do.
fn taken(cols: &Columns, named: &[[f64; 2]]) -> Vec<bool> {
    cols.holes.iter().map(|h| named.iter().any(|p| (p[0] - h.x).hypot(p[1] - h.y) <= SAME_FT)).collect()
}

fn ghost_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("columns ghost"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }],
    })
}
