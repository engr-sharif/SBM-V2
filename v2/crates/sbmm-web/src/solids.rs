//! Buildings standing on the ground (`solids.wgsl`; the mesh is sbmm-core's,
//! made when the pack was built). One vertex buffer, one index buffer, one draw.

use sbmm_core::solids::Solids;

pub struct Built {
    pipeline: wgpu::RenderPipeline,
    /// The same mesh as the sun sees it.
    casts: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    /// The mesh, once it has arrived: corners, indices, how many indices.
    mesh: Option<(wgpu::Buffer, wgpu::Buffer, u32)>,
    /// The mesh itself: what a pointer is asked against.
    solids: Option<Solids>,
    pub shown: bool,
}

impl Built {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, light: &wgpu::BindGroupLayout) -> Built {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("solids"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("solids.wgsl")).into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("solids"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("solids"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("solids"), bind_group_layouts: &[Some(&layout), Some(light)], immediate_size: 0 });
        // a corner as the pack carries it: place, facing and what it is of (signed bytes), colour and shade (bytes)
        let buffers = [Some(wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Unorm8x4] })];
        let casts = crate::light::caster(device, "buildings from the sun", &shader, &layout, &buffers);
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solids"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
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
        Built { pipeline, casts, bind, mesh: None, solids: None, shown: false }
    }

    /// The mesh has arrived. The pack's corner is the GPU's corner, byte for
    /// byte, once its place is counted from the pack's origin — which it is.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let s = Solids::from_bytes(bytes).map_err(|e| format!("buildings: {e}"))?;
        let again = s.to_bytes(origin);
        let nt = s.tris.len();
        let (c, t) = Solids::spans(&again).ok_or("buildings: a mesh with no corners or triangles to draw")?;
        let (corners, tris) = (&again[c], &again[t]);
        let make = |label, usage, b: &[u8]| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: b.len().max(4).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&buf, 0, b);
            buf
        };
        self.mesh = Some((make("buildings", wgpu::BufferUsages::VERTEX, corners), make("buildings", wgpu::BufferUsages::INDEX, tris), nt as u32 * 3));
        self.solids = Some(s);
        Ok(nt)
    }

    /// The building a ray meets first within `far` feet (the ground behind
    /// it), while the buildings are shown: its place among them, how far along
    /// the ray, and what the mesh says of it.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64, &sbmm_core::solids::Thing)> {
        let s = self.solids.as_ref().filter(|_| self.shown)?;
        s.pick(o, d, z_scale, far).map(|(i, at)| (i, at, &s.things[i]))
    }

    /// Where its walls come to the ground (`Solids::feet`).
    pub fn feet(&self, origin: [f64; 2]) -> Vec<[f32; 8]> {
        self.solids.as_ref().map_or(Vec::new(), |s| s.feet(origin))
    }

    /// How many triangles; `None` until the mesh has arrived.
    pub fn count(&self) -> Option<usize> {
        self.mesh.as_ref().map(|m| m.2 as usize / 3)
    }

    /// The buildings as the sun sees them.
    pub fn cast<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some((vb, ib, n)) = self.mesh.as_ref() else { return };
        pass.set_pipeline(&self.casts);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..*n, 0, 0..1);
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some((vb, ib, n)) = self.mesh.as_ref().filter(|_| self.shown) else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..*n, 0, 0..1);
    }
}
