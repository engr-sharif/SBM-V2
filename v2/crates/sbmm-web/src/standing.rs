//! Fences and power poles standing on the ground (`standing.wgsl`; where each
//! stands, and the shapes, are sbmm-core's). The posts, the rails and the poles
//! from far are one shape — a strip that faces the eye — drawn once for each;
//! the wire another; a pole from near a third. The wires between the poles are
//! rods as well, in short pieces.

use bytemuck::cast_slice;
use sbmm_core::standing::{self, Fences, Hung, Met, Poles, Rod};

/// One of the two layers' things, on the GPU.
struct Set {
    /// Its rods, a place in a buffer each: `(buffer, how many)`.
    rods: (wgpu::Buffer, u32),
    /// A fence's wire, a bay each; the poles, where each stands.
    own: (wgpu::Buffer, u32),
}

pub struct Standing {
    near: wgpu::RenderPipeline,
    far: wgpu::RenderPipeline,
    wire: wgpu::RenderPipeline,
    pole: wgpu::RenderPipeline,
    casts: wgpu::RenderPipeline,
    /// The ground at the foot of the buildings' walls, and where those are.
    foot: wgpu::RenderPipeline,
    feet: Option<(wgpu::Buffer, u32)>,
    bind: wgpu::BindGroup,
    /// What is drawn over the picture asks how far the ground is at its pixel, as the layers do.
    over_layout: wgpu::BindGroupLayout,
    over: wgpu::BindGroup,
    strip: wgpu::Buffer,
    shape: (wgpu::Buffer, u32),
    fences: Option<(Set, Fences)>,
    poles: Option<(Set, Poles)>,
    /// Whether each is drawn this frame: on, and the view tilted.
    pub fences_shown: bool,
    pub poles_shown: bool,
    pub feet_shown: bool,
}

impl Standing {
    #[allow(clippy::too_many_arguments)]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, light: &wgpu::BindGroupLayout, reach: &wgpu::TextureView) -> Standing {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("standing"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("standing.wgsl")).into()) });
        let uniform = || wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("standing"), entries: &[uniform()] });
        let over_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("standing over"),
            entries: &[
                uniform(),
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
            ],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("standing"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] });
        let over = over_group(device, &over_layout, globals, reach);
        // a rod's strip and a bay's sheet are the same four corners
        let corners = || Some(wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x2] });
        let rods = [corners(), Some(wgpu::VertexBufferLayout { array_stride: 44, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x3] })];
        let bays = [corners(), Some(wgpu::VertexBufferLayout { array_stride: 32, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4] })];
        let trunk = [
            Some(wgpu::VertexBufferLayout { array_stride: 28, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32] }),
            Some(wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32] }),
        ];
        let layouts = |label, group: &wgpu::BindGroupLayout| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(group), Some(light)], immediate_size: 0 });
        let (with_ground, over_picture) = (layouts("standing", &layout), layouts("standing over", &over_layout));
        let solid = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&with_ground),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // premultiplied colour over what is drawn already, as the layers are
        let on = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let thin = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&over_picture),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: on, alpha: on }), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let near = solid("rods", "vs_near", "fs_near", &rods, None);
        let pole = solid("poles", "vs_pole", "fs_pole", &trunk, Some(wgpu::Face::Back));
        let far = thin("rods from far", "vs_far", "fs_far", &rods, None);
        let wire = thin("wire", "vs_wire", "fs_wire", &bays, None);
        // (from inside the box as well as from outside it, once a pixel: its far side)
        let foot = thin("feet", "vs_foot", "fs_foot", &[Some(wgpu::VertexBufferLayout { array_stride: 32, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4] })], Some(wgpu::Face::Front));
        let casts = crate::light::caster(device, "rods from the sun", &shader, &layout, &rods);
        let mesh = standing::pole_mesh();
        let strip: [[f32; 2]; 6] = [[0.0, -1.0], [1.0, -1.0], [1.0, 1.0], [0.0, -1.0], [1.0, 1.0], [0.0, 1.0]];
        Standing {
            near,
            far,
            wire,
            pole,
            casts,
            foot,
            feet: None,
            bind,
            over_layout,
            over,
            strip: buffer(device, queue, "strip", cast_slice(&strip)),
            shape: (buffer(device, queue, "pole", cast_slice(&mesh)), mesh.len() as u32),
            fences: None,
            poles: None,
            fences_shown: false,
            poles_shown: false,
            feet_shown: false,
        }
    }

    /// The view has another size: the ground's depth is another texture.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.over = over_group(device, &self.over_layout, globals, reach);
    }

    /// The fences have arrived. `origin` is the pack's. Answers how many posts there are.
    pub fn put_fences(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let f = Fences::from_bytes(bytes).map_err(|e| format!("fences: {e}"))?;
        let wire = f.wire(origin);
        let set = Set { rods: rods(device, queue, &f.rods(origin)), own: (buffer(device, queue, "wire", cast_slice(&wire)), wire.len() as u32) };
        let n = f.posts.len();
        self.fences = Some((set, f));
        Ok(n)
    }

    /// The buildings have arrived: where their walls come to the ground.
    pub fn put_feet(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, feet: &[[f32; 8]]) {
        self.feet = (!feet.is_empty()).then(|| (buffer(device, queue, "feet", cast_slice(feet)), feet.len() as u32));
    }

    /// The poles have arrived. Answers how many.
    pub fn put_poles(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let p = Poles::from_bytes(bytes).map_err(|e| format!("poles: {e}"))?;
        let at: Vec<[f32; 5]> = p.list.iter().map(|q| [(q.p[0] - origin[0]) as f32, (q.p[1] - origin[1]) as f32, q.p[2] as f32, q.turn as f32, q.h]).collect();
        let set = Set { rods: rods(device, queue, &[p.rods(origin), p.wire_rods(origin)].concat()), own: (buffer(device, queue, "poles", cast_slice(&at)), at.len() as u32) };
        let n = p.list.len();
        self.poles = Some((set, p));
        Ok(n)
    }

    /// How many posts, and how many poles; `None` until each has arrived.
    pub fn count(&self) -> (Option<usize>, Option<usize>) {
        (self.fences.as_ref().map(|f| f.1.posts.len()), self.poles.as_ref().map(|p| p.1.list.len()))
    }

    /// The fence a ray meets first within `far` feet, while they are shown: where, and what of it.
    pub fn pick_fence(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(Met, standing::Line)> {
        let f = &self.fences.as_ref().filter(|_| self.fences_shown)?.1;
        f.pick(o, d, z_scale, far).map(|m| (m, f.lines[m.line]))
    }

    /// The pole or the wire a ray meets first, or passes within `reach` of (feet a foot along it): which, and how far along the ray.
    pub fn pick_pole(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64, reach: f64) -> Option<(Hung, f64, &Poles)> {
        let p = &self.poles.as_ref().filter(|_| self.poles_shown)?.1;
        p.pick(o, d, z_scale, far, reach).map(|(i, at)| (i, at, p))
    }

    fn shown(&self) -> [Option<&Set>; 2] {
        [self.fences.as_ref().filter(|_| self.fences_shown).map(|f| &f.0), self.poles.as_ref().filter(|_| self.poles_shown).map(|p| &p.0)]
    }

    /// With the ground, against its depth: what is near enough to have a shape.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let [fences, poles] = self.shown();
        if let Some(s) = fences {
            pass.set_pipeline(&self.near);
            pass.set_bind_group(0, &self.bind, &[]);
            self.strips(pass, &s.rods);
        }
        if let Some(s) = poles {
            pass.set_pipeline(&self.pole);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.shape.0.slice(..));
            pass.set_vertex_buffer(1, s.own.0.slice(..));
            pass.draw(0..self.shape.1, 0..s.own.1);
        }
    }

    /// Over the picture: the ground at the foot of the walls, the wire, and what is too thin to be a shape.
    pub fn draw_over<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, light: &'a wgpu::BindGroup) {
        if let Some((b, n)) = self.feet.as_ref().filter(|_| self.feet_shown) {
            pass.set_pipeline(&self.foot);
            pass.set_bind_group(0, &self.over, &[]);
            pass.set_bind_group(1, light, &[]);
            pass.set_vertex_buffer(0, b.slice(..));
            pass.draw(0..36, 0..*n);
        }
        let sets = self.shown();
        if sets.iter().all(|s| s.is_none()) {
            return;
        }
        pass.set_bind_group(1, light, &[]);
        if let Some(s) = sets[0] {
            pass.set_pipeline(&self.wire);
            pass.set_bind_group(0, &self.over, &[]);
            self.strips(pass, &s.own);
        }
        pass.set_pipeline(&self.far);
        pass.set_bind_group(0, &self.over, &[]);
        for s in sets.into_iter().flatten() {
            self.strips(pass, &s.rods);
        }
    }

    /// The posts, the rails and the poles as the sun sees them.
    pub fn cast<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        for s in self.shown().into_iter().flatten() {
            pass.set_pipeline(&self.casts);
            pass.set_bind_group(0, &self.bind, &[]);
            self.strips(pass, &s.rods);
        }
    }

    fn strips<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, (buf, n): &'a (wgpu::Buffer, u32)) {
        pass.set_vertex_buffer(0, self.strip.slice(..));
        pass.set_vertex_buffer(1, buf.slice(..));
        pass.draw(0..6, 0..*n);
    }
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    if !bytes.is_empty() {
        queue.write_buffer(&b, 0, bytes);
    }
    b
}

fn rods(device: &wgpu::Device, queue: &wgpu::Queue, list: &[Rod]) -> (wgpu::Buffer, u32) {
    let floats: Vec<[f32; 11]> = list.iter().map(Rod::floats).collect();
    (buffer(device, queue, "rods", cast_slice(&floats)), list.len() as u32)
}

fn over_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("standing over"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }],
    })
}
