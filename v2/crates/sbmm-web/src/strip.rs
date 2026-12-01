//! A section standing in the ground (`strip.wgsl`): a wall along a line, from
//! the ground down to a datum, with a picture on it. The page draws the
//! picture (a fence's section) and says where on it a station and an elevation
//! are; the wall's corners carry those, so the drawing stands where it was cut.

/// One corner: its place (feet from the pack's origin; z unscaled) and where on the picture it is.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Corner {
    p: [f32; 3],
    uv: [f32; 2],
}

/// How the picture lies on the wall: the picture's `u` at the line's start and
/// its end, and its `v` at two elevations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub u: [f32; 2],
    pub z: [f64; 2],
    pub v: [f32; 2],
}

/// The wall's corners, two a sample (top, then foot), for a strip of triangles.
/// `line` is the alignment with the ground along it, `[x, y, z]` world feet (a
/// sample with no ground has a z that is not finite: it takes the ground of its
/// nearest neighbour that has one, and a line with none at all stands from the
/// datum's top). The top of the wall is the ground; its foot the datum's floor.
pub fn corners(line: &[[f64; 3]], origin: [f64; 2], s: Scale) -> Vec<([f32; 3], [f32; 2])> {
    let mut out = Vec::with_capacity(line.len() * 2);
    if line.len() < 2 {
        return out;
    }
    let mut sta = vec![0.0f64; line.len()];
    for i in 1..line.len() {
        sta[i] = sta[i - 1] + (line[i][0] - line[i - 1][0]).hypot(line[i][1] - line[i - 1][1]);
    }
    let total = sta[line.len() - 1].max(1e-9);
    let known = |i: usize| -> f64 {
        let near = (0..line.len()).filter(|&j| line[j][2].is_finite()).min_by_key(|&j| j.abs_diff(i));
        near.map_or(s.z[0], |j| line[j][2])
    };
    let v_of = |z: f64| s.v[0] + ((s.z[0] - z) / (s.z[0] - s.z[1])) as f32 * (s.v[1] - s.v[0]);
    for (i, p) in line.iter().enumerate() {
        let top = if p[2].is_finite() { p[2] } else { known(i) }.max(s.z[1]);
        let u = s.u[0] + (sta[i] / total) as f32 * (s.u[1] - s.u[0]);
        let at = [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32];
        out.push(([at[0], at[1], top as f32], [u, v_of(top)]));
        out.push(([at[0], at[1], s.z[1] as f32], [u, v_of(s.z[1])]));
    }
    out
}

pub struct Strip {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// The wall, once one stands: its corners, how many, and the picture bound with the frame's globals.
    wall: Option<(wgpu::Buffer, u32, wgpu::BindGroup)>,
}

impl Strip {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat) -> Strip {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("strip"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("strip.wgsl")).into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("strip"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("strip"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("strip"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2] })],
            },
            // seen from either side: a wall has no back
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, cull_mode: None, ..Default::default() },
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("strip"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        Strip { pipeline, layout, sampler, wall: None }
    }

    /// Stand a wall: its corners (`corners`) and the picture on it. False for a wall of no length or a picture of no size.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, corners: &[([f32; 3], [f32; 2])], picture: web_sys::ImageBitmap) -> bool {
        let (w, h) = (picture.width(), picture.height());
        if corners.len() < 4 || w == 0 || h == 0 {
            return false;
        }
        let data: Vec<Corner> = corners.iter().map(|c| Corner { p: c.0, uv: c.1 }).collect();
        let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("strip"), size: (data.len() * 20) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&vb, 0, bytemuck::cast_slice(&data));
        let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("strip"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(picture), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false },
            size,
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("strip"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.wall = Some((vb, data.len() as u32, bind));
        true
    }

    /// Take the wall away. False if none stood.
    pub fn clear(&mut self) -> bool {
        self.wall.take().is_some()
    }

    /// How many corners the wall has; `None` when none stands.
    pub fn count(&self) -> Option<u32> {
        self.wall.as_ref().map(|w| w.1)
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some((vb, n, bind)) = self.wall.as_ref() else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.draw(0..*n, 0..1);
    }
}
