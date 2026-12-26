//! A designed surface over the ground (`sheet.wgsl`): the top of a cap, as a
//! mesh of its own nodes. Made the first time its layer is drawn and kept
//! until another design takes its place; while the layer is off nothing of it
//! is touched.

use sbmm_core::surface::Corner;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    tint: [f32; 4],
    how: [f32; 4],
}

/// What is on the GPU of it: corners, what each wears, triangles, and how many corners and indices.
struct Mesh {
    corners: wgpu::Buffer,
    worn: wgpu::Buffer,
    tris: wgpu::Buffer,
    n: usize,
    indices: u32,
}

pub struct Sheet {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    mesh: Option<Mesh>,
    was: [f32; 8],
    /// Drawn this frame; and whether it wears its values, which have to be handed over again.
    pub shown: bool,
    pub worn: bool,
    /// The elevation it is built up to, and the feet still to be laid over that; none: all of it.
    pub built: Option<(f32, f32)>,
}

impl Sheet {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, light: &wgpu::BindGroupLayout) -> Sheet {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("sheet"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("sheet.wgsl")).into()) });
        let uniform_at = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("sheet"), entries: &[uniform_at(0), uniform_at(1)] });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("sheet"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sheet"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sheet"), bind_group_layouts: &[Some(&layout), Some(light)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sheet"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4] }),
                    Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![2 => Unorm8x4] }),
                ],
            },
            // seen from over it and from under it
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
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
        Sheet { pipeline, uniform, bind, mesh: None, was: [-1.0; 8], shown: false, worn: false, built: None }
    }

    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, corners: &[Corner], tris: &[u32]) {
        let make = |label, usage, b: &[u8]| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: b.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&buf, 0, b);
            buf
        };
        self.mesh = Some(Mesh {
            corners: make("sheet", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(corners)),
            worn: make("what the sheet wears", wgpu::BufferUsages::VERTEX, &vec![0u8; corners.len() * 4]),
            tris: make("sheet", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(tris)),
            n: corners.len(),
            indices: tris.len() as u32,
        });
        self.worn = false;
    }

    /// The colours it is to wear, four bytes a corner (the fourth 0 where there is none).
    pub fn wear(&mut self, queue: &wgpu::Queue, rgba: &[u8]) {
        if let Some(m) = self.mesh.as_ref().filter(|m| rgba.len() == m.n * 4) {
            queue.write_buffer(&m.worn, 0, rgba);
            self.worn = true;
        }
    }

    /// Another design, or none: the mesh goes.
    pub fn clear(&mut self) {
        self.mesh = None;
        self.worn = false;
    }

    pub fn ready(&self) -> bool {
        self.mesh.is_some()
    }

    /// How many triangles; `None` until it has been made.
    pub fn count(&self) -> Option<usize> {
        self.mesh.as_ref().map(|m| m.indices as usize / 3)
    }

    /// Before a frame it is drawn in: its colour (linear), how much of it, and whether it wears its values.
    pub fn set(&mut self, queue: &wgpu::Queue, tint: [f32; 4], opacity: f32, worn: bool) {
        let (level, over) = self.built.unwrap_or((0.0, 0.0));
        let u = Uniform { tint: [tint[0], tint[1], tint[2], over], how: [opacity, worn as u32 as f32, self.built.is_some() as u32 as f32, level] };
        let now: [f32; 8] = bytemuck::cast(u);
        if now != self.was {
            self.was = now;
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        }
    }

    /// (group 1, the light, is the pass's.)
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(m) = self.mesh.as_ref().filter(|_| self.shown) else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, m.corners.slice(..));
        pass.set_vertex_buffer(1, m.worn.slice(..));
        pass.set_index_buffer(m.tris.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..m.indices, 0, 0..1);
    }
}
