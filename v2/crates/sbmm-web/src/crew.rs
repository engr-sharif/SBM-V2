//! The two engineers on the bench over the Herman Impoundment (`crew.wgsl`;
//! where every part of them is, is sbmm-core's `crew.rs`). One mesh, a matrix
//! a part, one draw; the drawing in their hands is made afresh each moment.
//!
//! They are always there. They go about it only while somebody could see them
//! do it and movement is wanted: then the view asks for frames, as it does for
//! moving water, and at any other time they stand as they were and cost nothing.

use crate::*;
use sbmm_core::crew::{self, Corner, Moment, Paper, Scene};

/// How tall one is on the view, CSS pixels, under which there is nothing to see, and over which there is something to watch.
const SEEN_PX: f64 = 7.0;
const WATCH_PX: f64 = 11.0;
/// They are helped to be this tall on it, up to so many times their size.
const HELPED_PX: f64 = 26.0;
const TIMES: f64 = 2.0;
/// How long they wave, seconds; how near an eye at eye level is to be met, feet; and how long until it is met again.
const WAVE_S: f64 = 3.4;
const MEET_FT: f64 = 30.0;
const AGAIN_S: f64 = 90.0;

/// A shadow's cells along it and across.
const LONG: usize = 8;
const WIDE: usize = 3;
const SHADES: usize = 5;
const SHADE_CORNERS: usize = SHADES * LONG * WIDE * 6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    part: [[f32; 4]; crew::ALL_PARTS * 3],
    eyes: [f32; 4],
    at: [f32; 4],
    foot: [[f32; 4]; 2],
}
const _: () = assert!(crew::ALL_PARTS == 22, "the count in crew.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Shade {
    p: [f32; 3],
    q: [f32; 2],
    long: [f32; 2],
}

pub struct Crew {
    solid: wgpu::RenderPipeline,
    paper: wgpu::RenderPipeline,
    shade: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    /// What is laid over the picture asks how far the ground is at its pixel.
    over_layout: wgpu::BindGroupLayout,
    over: wgpu::BindGroup,
    own: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    mesh: (wgpu::Buffer, wgpu::Buffer, u32),
    sheet: (wgpu::Buffer, u32),
    shades: (wgpu::Buffer, u32),
    /// Whether movement is wanted.
    pub moves: bool,
    /// The time they are at, and the view's own when it was last looked at, ms.
    clock: f64,
    last: f64,
    /// Waving: since when (seconds ago), and at whom, feet from where they keep to.
    hail: Option<(f64, [f64; 2])>,
    met: f64,
    seen: bool,
    /// How much of them there is: they fade in as they come near enough to be seen.
    there: f32,
    acts: bool,
    times: f64,
    /// Whether it rains on them, and how dark it is.
    about: (bool, f32),
    now: Option<Moment>,
}

fn buffer(device: &wgpu::Device, label: &str, size: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size.max(4).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn over_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("crew over"), layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(reach) }] })
}

impl Crew {
    #[allow(clippy::too_many_arguments)]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, light: &wgpu::BindGroupLayout, reach: &wgpu::TextureView) -> Crew {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("crew"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("crew.wgsl")).into()) });
        let one = wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("crew"), entries: &[one] });
        let over_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("crew over"),
            entries: &[one, wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }],
        });
        let uniform = buffer(device, "crew", std::mem::size_of::<Uniform>(), wgpu::BufferUsages::UNIFORM);
        let group = |b: &wgpu::Buffer| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("crew"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: b.as_entire_binding() }] });
        let laid_out = |g: &wgpu::BindGroupLayout| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("crew"), bind_group_layouts: &[Some(g), Some(light), Some(&layout)], immediate_size: 0 });
        let (stands, lies) = (laid_out(&layout), laid_out(&over_layout));
        // (a shadow is laid over the picture, as the layers are: it takes light off)
        let dark = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let own = [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let over = [Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: dark, alpha: dark }), write_mask: wgpu::ColorWrites::ALL })];
        let pipe = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], cull, laid: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(if laid { &lies } else { &stands }),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: (!laid).then(|| wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets: if laid { &over } else { &own } }),
                multiview_mask: None,
                cache: None,
            })
        };
        let corners = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Corner>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32, 4 => Uint32] })];
        let papers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Paper>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2] })];
        let shades = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Shade>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2] })];
        let (v, ix) = crew::mesh();
        let vb = buffer(device, "crew", std::mem::size_of_val(&v[..]), wgpu::BufferUsages::VERTEX);
        queue.write_buffer(&vb, 0, bytemuck::cast_slice(&v));
        let ib = buffer(device, "crew", std::mem::size_of_val(&ix[..]), wgpu::BufferUsages::INDEX);
        queue.write_buffer(&ib, 0, bytemuck::cast_slice(&ix));
        Crew {
            solid: pipe("crew", "vs_crew", "fs_crew", &corners, Some(wgpu::Face::Back), false),
            paper: pipe("crew's drawing", "vs_paper", "fs_paper", &papers, None, false),
            shade: pipe("crew's shade", "vs_shade", "fs_shade", &shades, None, true),
            bind: group(globals),
            over: over_group(device, &over_layout, globals, reach),
            over_layout,
            own: group(&uniform),
            uniform,
            mesh: (vb, ib, ix.len() as u32),
            sheet: (buffer(device, "crew's drawing", crew::SHEET_CORNERS * std::mem::size_of::<Paper>(), wgpu::BufferUsages::VERTEX), 0),
            shades: (buffer(device, "crew's shade", SHADE_CORNERS * std::mem::size_of::<Shade>(), wgpu::BufferUsages::VERTEX), 0),
            moves: false,
            clock: crew::STILL,
            last: -1.0,
            hail: None,
            met: -1.0e9,
            seen: false,
            there: 0.0,
            acts: false,
            times: 1.0,
            about: (false, 0.0),
            now: None,
        }
    }

    /// The view is another size, and what says how far the ground is with it.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.over = over_group(device, &self.over_layout, globals, reach);
    }

    /// Whether they are doing something somebody can see: the view then goes on asking for frames.
    pub fn acting(&self) -> bool {
        self.acts && (self.moves || self.hail.is_some())
    }

    /// A frame at `t` ms: whether they are in it, how large, and what the time is with them. `ground`: feet at a place
    /// in feet from where they keep to, as tall as it is drawn.
    pub fn look(&mut self, t: f64, cam: &Camera, size: DVec2, ground: &dyn Fn(f64, f64) -> f64) {
        let went = if self.last < 0.0 { 0.0 } else { ((t - self.last) / 1000.0).clamp(0.0, 0.5) };
        let dt = went.min(0.1);
        self.last = t;
        let at = DVec3::new(crew::AT[0] + 14.0, crew::AT[1] - 13.0, ground(14.0, -13.0) + 3.0);
        let eye = cam.eye();
        let (px, ahead) = cam.project(at, size);
        // feet across a pixel where they are; the bench is some fifty feet across
        let away = (at - eye).dot(cam.basis()[2]).max(1.0);
        let ft_px = away * 2.0 * (cam.fov_y() * 0.5).tan() / size.y;
        let tall = crew::tall(0) / ft_px;
        self.times = (HELPED_PX / tall).clamp(1.0, TIMES);
        let edge = 45.0 / ft_px;
        let near = (at - eye).length() < 80.0;
        let inside = near || (ahead && px.x > -edge && px.y > -edge && px.x < size.x + edge && px.y < size.y + edge);
        self.seen = inside && tall * self.times > SEEN_PX;
        self.there = ((tall * self.times - SEEN_PX) / 2.0).clamp(0.0, 1.0) as f32;
        self.acts = inside && tall * self.times >= WATCH_PX;
        if !self.acts {
            self.hail = None;
        }
        // (asked for, a wave is seen to its end even where nothing else is to move)
        if self.moves && self.acts {
            self.clock = (self.clock + dt) % crew::round_s();
        }
        if let Some(h) = self.hail.as_mut() {
            // (by the clock, that a slow machine is not waved at for a minute)
            h.0 += went;
            if h.0 > WAVE_S {
                self.hail = None;
            }
        }
        // somebody on foot has come up to them
        if self.moves && self.acts && near && t - self.met > AGAIN_S * 1000.0 {
            if let Some(m) = self.now.as_ref() {
                let here = [eye.x - crew::AT[0], eye.y - crew::AT[1]];
                let feet = (0..2).map(|i| m.feet[i].truncate()).fold(DVec2::ZERO, |a, f| a + f * 0.5);
                let off = (DVec2::new(here[0] + m.from[0], here[1] + m.from[1]) - feet).length();
                if off < MEET_FT && (eye.z - ground(here[0], here[1])).abs() < 14.0 {
                    self.met = t;
                    self.wave(eye);
                }
            }
        }
    }

    pub fn set_clock(&mut self, t: f64) {
        self.clock = t.rem_euclid(crew::round_s());
    }

    /// They turn to the eye and wave.
    pub fn wave(&mut self, eye: DVec3) {
        // (from now, however long ago the last frame was)
        self.last = -1.0;
        self.hail = Some((0.0, [eye.x - crew::AT[0], eye.y - crew::AT[1]]));
    }

    /// The moment of them this frame shows, on the GPU. `lamps`: how dark it is, 0 to 1; `sun`: towards it, and how much
    /// of the light is not its.
    pub fn prepare(&mut self, queue: &wgpu::Queue, origin: DVec3, ground: &dyn Fn(f64, f64) -> f64, rains: bool, lamps: f32, sun: Vec3) {
        self.about = (rains, lamps);
        if !self.seen {
            return;
        }
        let from = DVec2::new(crew::AT[0] - origin.x, crew::AT[1] - origin.y);
        let hail = self.hail.map(|(s, at)| { let w = (s / 0.4).clamp(0.0, 1.0) * ((WAVE_S - s) / 0.5).clamp(0.0, 1.0); (w * w * (3.0 - 2.0 * w), s, at) });
        let m = crew::moment(self.clock, &Scene { ground, from, times: self.times, rains, hail });
        let mut u = Uniform { part: [[0.0; 4]; crew::ALL_PARTS * 3], eyes: [0.0; 4], at: [lamps, self.there, 0.0, 0.0], foot: [[0.0; 4]; 2] };
        for (i, p) in m.parts.iter().enumerate() {
            let t = p.transpose();
            for (k, row) in [t.x_axis, t.y_axis, t.z_axis].into_iter().enumerate() {
                u.part[i * 3 + k] = row.as_vec4().to_array();
            }
        }
        for who in 0..2 {
            u.eyes[who] = m.eyes[who] as f32;
            u.foot[who] = m.feet[who].as_vec3().extend(self.times as f32).to_array();
        }
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        self.sheet.1 = m.sheet.len() as u32;
        if !m.sheet.is_empty() {
            queue.write_buffer(&self.sheet.0, 0, bytemuck::cast_slice(&m.sheet));
        }
        // the shade: from each foot away from the sun, laid on the ground cell by cell
        let flat = DVec2::new(sun.x as f64, sun.y as f64);
        let way = (-flat).normalize_or(DVec2::Y);
        let slope = (flat.length() / (sun.z as f64).max(0.12)).min(5.0);
        let mut out: Vec<Shade> = Vec::with_capacity(SHADE_CORNERS);
        let mut lay = |foot: DVec3, tall: f64, wide: f64| {
            let long = tall * slope;
            let point = |i: usize, k: usize| {
                let q = DVec2::new(-1.6 * wide + (long + 3.2 * wide) * i as f64 / LONG as f64, (k as f64 / WIDE as f64 * 2.0 - 1.0) * 1.6 * wide);
                let at = foot.truncate() + way * q.x + DVec2::new(-way.y, way.x) * q.y;
                let z = ground(at.x - from.x, at.y - from.y) + 0.07 * self.times;
                // (off the edge of the bench it has gone over: there it is let lie no lower than it is far)
                Shade { p: [at.x as f32, at.y as f32, z.max(foot.z - (at - foot.truncate()).length() * 1.2) as f32], q: q.as_vec2().to_array(), long: [long as f32, wide as f32] }
            };
            for i in 0..LONG {
                for k in 0..WIDE {
                    let (a, b, c, d) = (point(i, k), point(i + 1, k), point(i + 1, k + 1), point(i, k + 1));
                    out.extend([a, b, c, a, c, d]);
                }
            }
        };
        for who in 0..2 {
            lay(m.feet[who], crew::tall(who) * self.times, 1.15 * self.times);
        }
        for (part, tall, wide) in [(18, 4.6, 0.7), (20, 1.9, 0.5), (21, 1.9, 0.5)] {
            lay(m.parts[part].w_axis.truncate(), tall * self.times, wide * self.times);
        }
        self.shades.1 = out.len() as u32;
        queue.write_buffer(&self.shades.0, 0, bytemuck::cast_slice(&out));
        self.now = Some(m);
    }

    /// With what stands, before the ground.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if !self.seen || self.now.is_none() {
            return;
        }
        pass.set_pipeline(&self.solid);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_bind_group(2, &self.own, &[]);
        pass.set_vertex_buffer(0, self.mesh.0.slice(..));
        pass.set_index_buffer(self.mesh.1.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.mesh.2, 0, 0..1);
        if self.sheet.1 > 0 {
            pass.set_pipeline(&self.paper);
            pass.set_vertex_buffer(0, self.sheet.0.slice(..));
            pass.draw(0..self.sheet.1, 0..1);
        }
    }

    /// On the ground, over the picture of it.
    pub fn draw_shade<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, light: &'a wgpu::BindGroup) {
        if !self.seen || self.now.is_none() || self.shades.1 == 0 {
            return;
        }
        pass.set_pipeline(&self.shade);
        pass.set_bind_group(0, &self.over, &[]);
        pass.set_bind_group(1, light, &[]);
        pass.set_bind_group(2, &self.own, &[]);
        pass.set_vertex_buffer(0, self.shades.0.slice(..));
        pass.draw(0..self.shades.1, 0..1);
    }

    /// Which of them a ray meets within `far` feet; `reach` feet beside one is on them. `o` from the pack's origin.
    pub fn pick(&self, o: DVec3, d: DVec3, far: f64, reach: f64) -> Option<usize> {
        let m = self.now.as_ref().filter(|_| self.seen)?;
        crew::met(m, self.times, o, d, far, reach).map(|f| f.0)
    }

    /// Over the hat of one of them, feet from the pack's origin; none while they are too small to be seen or not in view.
    pub fn over(&self, who: usize) -> Option<DVec3> {
        self.now.as_ref().filter(|_| self.seen && who < 2).map(|m| m.tops[who] + DVec3::Z * 0.5 * self.times)
    }

    /// How it is with them.
    pub fn said(&self) -> serde_json::Value {
        serde_json::json!({ "seen": self.seen, "acts": self.acting(), "clock": self.clock, "times": self.times, "waves": self.hail.is_some(), "rains": self.about.0, "dark": self.about.1, "sheet": self.sheet.1, "at": self.now.as_ref().map(|m| m.feet.map(|f| { let o = m.from; [f.x - o[0] + crew::AT[0], f.y - o[1] + crew::AT[1], f.z] })) })
    }
}
