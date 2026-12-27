//! The storm pipes in the ground (`pipes.wgsl`; where they lie is sbmm-core's):
//! one mesh, made when their chunk arrives, drawn once with the ground and once
//! faintly through it. Which are drawn, their colour and the water in them is a
//! row of a uniform each, so a layer switched or a storm rising writes a
//! kilobyte and no mesh.

use sbmm_core::pipes::{self, Corner, Pipes};

/// How many pipes the shader has room for.
const MOST: usize = 64;

struct Mesh {
    pipes: Pipes,
    corners: wgpu::Buffer,
    tris: wgpu::Buffer,
    n: u32,
    /// The water in each, 0 to 1.
    water: Vec<f32>,
}

pub struct Mains {
    solid: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    ghost_layout: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    ghost_bind: wgpu::BindGroup,
    mesh: Option<Mesh>,
    was: Vec<[f32; 4]>,
    shown: u32,
    pub ghosted: bool,
}

fn group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, uniform: &wgpu::Buffer, reach: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
    let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() }];
    entries.extend(reach.map(|r| wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(r) }));
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("pipes"), layout, entries: &entries })
}

impl Mains {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> Mains {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pipes"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("pipes.wgsl")).into()) });
        let uniform_at = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("pipes"), entries: &[uniform_at(0), uniform_at(1)] });
        let ghost_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pipes ghost"),
            entries: &[uniform_at(0), uniform_at(1), wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pipes"), size: (MOST * 16) as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Corner>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32, 4 => Float32, 5 => Uint32],
        })];
        let over = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let make = |layout: &wgpu::BindGroupLayout, ghost: bool| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("pipes"), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
            let solid = [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })];
            let faint = [Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: over, alpha: crate::post::APART }), write_mask: wgpu::ColorWrites::ALL })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("pipes"),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &buffers },
                primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
                depth_stencil: (!ghost).then(|| wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(if ghost { "ghost_fs" } else { "fs" }), compilation_options: Default::default(), targets: if ghost { &faint } else { &solid } }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (solid, ghost) = (make(&layout, false), make(&ghost_layout, true));
        let bind = group(device, &layout, globals, &uniform, None);
        let ghost_bind = group(device, &ghost_layout, globals, &uniform, Some(reach));
        Mains { solid, ghost, uniform, layout, ghost_layout, bind, ghost_bind, mesh: None, was: Vec::new(), shown: 0, ghosted: false }
    }

    /// The view has another size: the ground's depth is another texture.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.bind = group(device, &self.layout, globals, &self.uniform, None);
        self.ghost_bind = group(device, &self.ghost_layout, globals, &self.uniform, Some(reach));
    }

    /// The chunk has arrived.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let mut p: Pipes = serde_json::from_slice(bytes).map_err(|e| format!("pipes: {e}"))?;
        p.pipes.truncate(MOST);
        p.shafts.retain(|s| s.into < p.pipes.len());
        let (v, t) = pipes::mesh(&p, origin);
        let make = |usage, b: &[u8]| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("pipes"), size: b.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&buf, 0, b);
            buf
        };
        let n = p.pipes.len();
        self.mesh = Some(Mesh { corners: make(wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&v)), tris: make(wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&t)), n: t.len() as u32, water: vec![0.0; n], pipes: p });
        self.was.clear();
        Ok(n)
    }

    pub fn table(&self) -> Option<&Pipes> {
        self.mesh.as_ref().map(|m| &m.pipes)
    }

    /// The water in each pipe that has any, by its id; the rest are dry. Answers whether any runs.
    pub fn run(&mut self, water: &[(String, f32)]) -> bool {
        let Some(m) = self.mesh.as_mut() else { return false };
        for (w, p) in m.water.iter_mut().zip(&m.pipes.pipes) {
            *w = water.iter().find(|q| q.0 == p.id).map_or(0.0, |q| q.1.clamp(0.0, 1.0));
        }
        m.water.iter().any(|w| *w > 0.0)
    }

    pub fn running(&self) -> bool {
        self.shown > 0 && self.mesh.as_ref().is_some_and(|m| m.water.iter().any(|w| *w > 0.0))
    }

    /// Before a frame: the pipes of the layers that are on, each in the colour `of` gives its layer (none: off). Answers how many.
    pub fn prepare(&mut self, queue: &wgpu::Queue, of: impl Fn(&str) -> Option<[f32; 4]>) -> u32 {
        let Some(m) = self.mesh.as_ref() else { return 0 };
        let mut rows = vec![[0.0, 0.0, 0.0, -1.0]; MOST];
        self.shown = 0;
        for ((r, p), w) in rows.iter_mut().zip(&m.pipes.pipes).zip(&m.water) {
            if let Some(c) = of(&p.layer) {
                *r = [c[0], c[1], c[2], *w];
                self.shown += 1;
            }
        }
        if rows != self.was {
            queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&rows));
            self.was = rows;
        }
        self.shown
    }

    fn draw_as<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipeline: &'a wgpu::RenderPipeline, bind: &'a wgpu::BindGroup) {
        let Some(m) = self.mesh.as_ref().filter(|_| self.shown > 0) else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.set_vertex_buffer(0, m.corners.slice(..));
        pass.set_index_buffer(m.tris.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..m.n, 0, 0..1);
    }

    /// With the ground, against its depth: where the ground is open to them.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.draw_as(pass, &self.solid, &self.bind);
    }

    /// With the layers: what the ground hides, faint.
    pub fn draw_ghost<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.ghosted {
            self.draw_as(pass, &self.ghost, &self.ghost_bind);
        }
    }
}
