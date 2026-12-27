//! Fences and power poles standing on the ground (`standing.wgsl`; where each
//! stands, and the shapes, are sbmm-core's). The posts, the rails and the poles
//! from far are one shape — a strip that faces the eye — drawn once for each;
//! the wire another; a pole from near a third. The wires between the poles are
//! rods as well, in short pieces.

use bytemuck::cast_slice;
use sbmm_core::camera::View;
use sbmm_core::standing::{self, Block, Fences, Hung, Met, Poles, Rod};
use std::ops::Range;

/// Feet across a pixel past which a thing cannot be made out: a fence's rods and its wire (`WASHED` in the shader), what
/// is wide enough to be a shape, a pole and the wires between them, the dark at the foot of a wall; and what is too far
/// for its shadow to be.
const FENCE_PX: f32 = 5.0;
const SHAPE_PX: f32 = 0.09;
const POLE_PX: f32 = 40.0;
const FOOT_PX: f32 = 1.5;
const CAST_PX: f32 = 1.5;

/// A list on the GPU, by blocks of ground, and the runs of it that this frame draws.
struct Many {
    buf: wgpu::Buffer,
    stride: u64,
    blocks: Vec<Block>,
    drawn: Vec<Range<u32>>,
    near: Vec<Range<u32>>,
    cast: Vec<Range<u32>>,
}

impl Many {
    fn new<T: Copy, F: bytemuck::Pod>(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, mut list: Vec<T>, ends: impl Fn(&T) -> [[f32; 3]; 2], as_drawn: impl Fn(&T) -> F) -> Many {
        let blocks = standing::blocks(&mut list, ends);
        let v: Vec<F> = list.iter().map(as_drawn).collect();
        Many { buf: buffer(device, queue, label, cast_slice(&v)), stride: std::mem::size_of::<F>() as u64, blocks, drawn: Vec::new(), near: Vec::new(), cast: Vec::new() }
    }

    fn rods(device: &wgpu::Device, queue: &wgpu::Queue, list: Vec<Rod>) -> Many {
        Many::new(device, queue, "rods", list, |r| [r.a, r.b], Rod::floats)
    }

    /// Draw some runs of it, `corners` vertices to a thing. It is bound at `slot`, from where each run begins.
    fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, slot: u32, corners: u32, runs: &[Range<u32>]) {
        for r in runs {
            pass.set_vertex_buffer(slot, self.buf.slice(r.start as u64 * self.stride..r.end as u64 * self.stride));
            pass.draw(0..corners, 0..r.len() as u32);
        }
    }
}

/// One of the two layers' things, on the GPU.
struct Set {
    rods: Many,
    /// A fence's wire, a bay each; the poles, where each stands.
    own: Many,
}

pub struct Standing {
    near: wgpu::RenderPipeline,
    far: wgpu::RenderPipeline,
    wire: wgpu::RenderPipeline,
    pole: wgpu::RenderPipeline,
    casts: wgpu::RenderPipeline,
    /// The ground at the foot of the buildings' walls, and where those are.
    foot: wgpu::RenderPipeline,
    feet: Option<Many>,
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
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: on, alpha: if label == "feet" { on } else { crate::post::APART } }), write_mask: wgpu::ColorWrites::ALL })],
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
        let up = standing::FENCE_FT as f32;
        let set = Set { rods: Many::rods(device, queue, f.rods(origin)), own: Many::new(device, queue, "wire", f.wire(origin), |w| [[w[0], w[1], w[2]], [w[4], w[5], w[6] + up]], |w| *w) };
        let n = f.posts.len();
        self.fences = Some((set, f));
        Ok(n)
    }

    /// The buildings have arrived: where their walls come to the ground.
    pub fn put_feet(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, feet: &[[f32; 8]]) {
        self.feet = (!feet.is_empty()).then(|| Many::new(device, queue, "feet", feet.to_vec(), |w| [[w[0], w[1], w[4] - 1.0], [w[2], w[3], w[5] + 2.0]], |w| *w));
    }

    /// The poles have arrived. Answers how many.
    pub fn put_poles(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let p = Poles::from_bytes(bytes).map_err(|e| format!("poles: {e}"))?;
        let at: Vec<[f32; 5]> = p.list.iter().map(|q| [(q.p[0] - origin[0]) as f32, (q.p[1] - origin[1]) as f32, q.p[2] as f32, q.turn as f32, q.h]).collect();
        let set = Set { rods: Many::rods(device, queue, [p.rods(origin), p.wire_rods(origin)].concat()), own: Many::new(device, queue, "poles", at, |p| [[p[0], p[1], p[2] - 1.0], [p[0], p[1], p[2] + p[4] + 2.0]], |p| *p) };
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

    /// Which of them this frame draws. `h`: the view's height in pixels as it is drawn; `z`: how much taller than life it is.
    pub fn prepare(&mut self, view: &View, z: f32, h: f32) {
        let set = |m: &mut Many, most: f32, near: f32| {
            standing::runs(&m.blocks, view, z, h, most, false, &mut m.drawn);
            standing::runs(&m.blocks, view, z, h, near, false, &mut m.near);
            standing::runs(&m.blocks, view, z, h, CAST_PX.min(most), true, &mut m.cast);
        };
        if let Some((s, _)) = self.fences.as_mut().filter(|_| self.fences_shown) {
            set(&mut s.rods, FENCE_PX, SHAPE_PX);
            set(&mut s.own, FENCE_PX, SHAPE_PX);
        }
        if let Some((s, _)) = self.poles.as_mut().filter(|_| self.poles_shown) {
            set(&mut s.rods, POLE_PX, SHAPE_PX);
            // (a pole is a shape of its own while it is three pixels wide)
            set(&mut s.own, 0.30, SHAPE_PX);
        }
        if let Some(m) = self.feet.as_mut().filter(|_| self.feet_shown) {
            set(m, FOOT_PX, SHAPE_PX);
        }
    }

    /// With the ground, against its depth: what is near enough to have a shape.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let [fences, poles] = self.shown();
        if let Some(s) = fences.filter(|s| !s.rods.near.is_empty()) {
            pass.set_pipeline(&self.near);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.strip.slice(..));
            s.rods.draw(pass, 1, 6, &s.rods.near);
        }
        if let Some(s) = poles.filter(|s| !s.own.drawn.is_empty()) {
            pass.set_pipeline(&self.pole);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.shape.0.slice(..));
            s.own.draw(pass, 1, self.shape.1, &s.own.drawn);
        }
    }

    /// Over the picture: the ground at the foot of the walls, the wire, and what is too thin to be a shape.
    pub fn draw_over<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, light: &'a wgpu::BindGroup) {
        if let Some(m) = self.feet.as_ref().filter(|m| self.feet_shown && !m.drawn.is_empty()) {
            pass.set_pipeline(&self.foot);
            pass.set_bind_group(0, &self.over, &[]);
            pass.set_bind_group(1, light, &[]);
            m.draw(pass, 0, 36, &m.drawn);
        }
        let sets = self.shown();
        if sets.iter().flatten().all(|s| s.rods.drawn.is_empty()) {
            return;
        }
        pass.set_bind_group(1, light, &[]);
        pass.set_vertex_buffer(0, self.strip.slice(..));
        if let Some(s) = sets[0] {
            pass.set_pipeline(&self.wire);
            pass.set_bind_group(0, &self.over, &[]);
            s.own.draw(pass, 1, 6, &s.own.drawn);
        }
        pass.set_pipeline(&self.far);
        pass.set_bind_group(0, &self.over, &[]);
        for s in sets.into_iter().flatten() {
            s.rods.draw(pass, 1, 6, &s.rods.drawn);
        }
    }

    /// The posts, the rails and the poles as the sun sees them.
    pub fn cast<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        for s in self.shown().into_iter().flatten() {
            pass.set_pipeline(&self.casts);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.strip.slice(..));
            s.rods.draw(pass, 1, 6, &s.rods.cast);
        }
    }
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    if !bytes.is_empty() {
        queue.write_buffer(&b, 0, bytes);
    }
    b
}

fn over_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("standing over"),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }],
    })
}
