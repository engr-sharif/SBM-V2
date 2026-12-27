//! What lies under the ground, and the ground seen through (`underground.wgsl`):
//! the veil laid over the ground while what is in it is looked at, and the
//! surface of a layer that has one under the ground (the bottom of the waste).
//!
//! The surface's heights are the pack's own chunk, fetched the first time its
//! layer is on; its mesh is every third node of them, in the colours the
//! layer's grid gives what lies over it. In plan the layer is its colours laid
//! on the ground; as the view tilts they go down to the surface they are about,
//! and the ground is seen through: one fade, the one the trees come in by.

use sbmm_core::glam::DVec3;
use sbmm_core::surface::{self, Corner, Surface};

/// How `columns.wgsl` and `underground.wgsl` are told: how much of the ground is let through, and how much of the surface is drawn.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    how: [f32; 4],
}

/// The mesh is a node in so many of the surface's own, each way.
const EVERY: usize = 3;

struct Mesh {
    corners: wgpu::Buffer,
    worn: wgpu::Buffer,
    tris: wgpu::Buffer,
    indices: u32,
}

pub struct Under {
    veil: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    ghost: wgpu::RenderPipeline,
    over: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    over_bind: wgpu::BindGroup,
    pub uniform: wgpu::Buffer,
    was: Option<Uniform>,
    surface: Option<Surface>,
    mesh: Option<Mesh>,
    /// Whether the ground is asked to be seen through, and whether the surface is asked to be drawn under it (as against laid on it).
    pub see: bool,
    pub sunk: bool,
    /// Of this frame: how much of the ground is let through, and how much of the surface is drawn.
    pub through: f32,
    pub drawn: f32,
}

fn over_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, uniform: &wgpu::Buffer, reach: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("under, over the ground"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(reach) },
        ],
    })
}

impl Under {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, reach: &wgpu::TextureView) -> Under {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("under"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("underground.wgsl")).into()) });
        let uniform_at = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let picture = wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("under"), entries: &[uniform_at(0), uniform_at(1)] });
        let over = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("under, over the ground"), entries: &[uniform_at(0), uniform_at(1), picture] });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("under"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("under"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() }],
        });
        let over_bind = over_group(device, &over, globals, &uniform, reach);
        let corners = [
            Some(wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Snorm8x4] }),
            Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![2 => Unorm8x4] }),
        ];
        let blend = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let laid = |label, layout: &wgpu::BindGroupLayout, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], with_ground: bool| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
            let one = Some(wgpu::ColorTargetState { format, blend: (!with_ground).then_some(wgpu::BlendState { color: blend, alpha: if fs == "ghost_fs" { crate::post::APART } else { blend } }), write_mask: wgpu::ColorWrites::ALL });
            let two = [one.clone(), Some(wgpu::ColorTargetState { format: ground_depth, blend: None, write_mask: wgpu::ColorWrites::ALL })];
            let alone = [one];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: Default::default(),
                depth_stencil: with_ground.then(|| wgpu::DepthStencilState { format: depth, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets: if with_ground { &two } else { &alone } }),
                multiview_mask: None,
                cache: None,
            })
        };
        Under {
            veil: laid("veil", &over, "veil_vs", "veil_fs", &[], false),
            solid: laid("under", &layout, "vs", "fs", &corners, true),
            ghost: laid("under, through the ground", &over, "vs", "ghost_fs", &corners, false),
            over, bind, over_bind, uniform,
            was: None, surface: None, mesh: None, see: true, sunk: true, through: 0.0, drawn: 0.0,
        }
    }

    /// The view has another size: the ground's depth is another texture.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, reach: &wgpu::TextureView) {
        self.over_bind = over_group(device, &self.over, globals, &self.uniform, reach);
    }

    pub fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.surface = Some(Surface::decode(bytes)?);
        self.mesh = None;
        Ok(())
    }

    pub fn arrived(&self) -> bool {
        self.surface.is_some()
    }

    pub fn ready(&self) -> bool {
        self.mesh.is_some()
    }

    pub fn triangles(&self) -> usize {
        self.mesh.as_ref().map_or(0, |m| m.indices as usize / 3)
    }

    /// The mesh, made of the surface's nodes and what the layer's grid says lies over each: `(feet, colour)`, or nothing there.
    pub fn dress(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, origin: [f64; 2], over: impl Fn(f64, f64) -> Option<(f64, [u8; 4])>) {
        let Some(s) = &self.surface else { return };
        let (w, h) = ((s.w - 1) / EVERY + 1, (s.h - 1) / EVERY + 1);
        // (counted from the south-west node, which both have)
        let v = (0..h).rev().flat_map(|j| (0..w).map(move |i| (i, j))).map(|(i, j)| s.v[(s.h - 1 - j * EVERY) * s.w + i * EVERY]).collect();
        let coarse = Surface { x0: s.x0, y0: s.y0, cell: s.cell * EVERY as f64, w, h, zmin: s.zmin, zstep: s.zstep, v };
        let (mut corners, tris): (Vec<Corner>, Vec<u32>) = surface::mesh(&coarse, origin, |_, _| None);
        let mut worn = vec![0u8; corners.len() * 4];
        for (k, c) in corners.iter_mut().enumerate() {
            if let Some((ft, rgba)) = over(coarse.x0 + (k % w) as f64 * coarse.cell, coarse.y0 + (k / w) as f64 * coarse.cell) {
                c.n[3] = ft.clamp(0.0, 127.0).round() as i8;
                worn[k * 4..k * 4 + 4].copy_from_slice(&rgba);
            }
        }
        let make = |label, usage, b: &[u8]| {
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: b.len().max(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&buf, 0, b);
            buf
        };
        self.mesh = Some(Mesh {
            corners: make("under", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&corners)),
            worn: make("under", wgpu::BufferUsages::VERTEX, &worn),
            tris: make("under", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&tris)),
            indices: tris.len() as u32,
        });
    }

    /// Before a frame: how much of the ground is let through, and how much of the surface is drawn.
    pub fn set(&mut self, queue: &wgpu::Queue, through: f32, drawn: f32) {
        (self.through, self.drawn) = (through, if self.mesh.is_some() { drawn } else { 0.0 });
        let u = Uniform { how: [self.through, self.drawn, 0.0, 0.0] };
        if self.was != Some(u) {
            self.was = Some(u);
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        }
    }

    fn shape<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(m) = self.mesh.as_ref() else { return };
        pass.set_vertex_buffer(0, m.corners.slice(..));
        pass.set_vertex_buffer(1, m.worn.slice(..));
        pass.set_index_buffer(m.tris.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..m.indices, 0, 0..1);
    }

    /// With the ground, against its depth: what a cut in the ground opens to view.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.drawn > 0.0 {
            pass.set_pipeline(&self.solid);
            pass.set_bind_group(0, &self.bind, &[]);
            self.shape(pass);
        }
    }

    /// Over the ground, under everything laid on it.
    pub fn draw_veil<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.through > 0.0 {
            pass.set_pipeline(&self.veil);
            pass.set_bind_group(0, &self.over_bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Over the ground too: what the ground hides of the surface.
    pub fn draw_ghost<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.drawn > 0.0 {
            pass.set_pipeline(&self.ghost);
            pass.set_bind_group(0, &self.over_bind, &[]);
            self.shape(pass);
        }
    }

    /// The elevation of the surface at a place, between its nodes.
    fn at(&self, x: f64, y: f64) -> Option<f64> {
        let s = self.surface.as_ref()?;
        let (gx, gy) = ((x - s.x0) / s.cell, (y - s.y0) / s.cell);
        if !(gx >= 0.0 && gy >= 0.0 && gx < (s.w - 1) as f64 && gy < (s.h - 1) as f64) {
            return None;
        }
        let (i, j) = (gx as usize, gy as usize);
        let (u, v) = (gx - i as f64, gy - j as f64);
        let z = |i, j| s.z(i, j) as f64;
        let h = (z(i, j) * (1.0 - u) + z(i + 1, j) * u) * (1.0 - v) + (z(i, j + 1) * (1.0 - u) + z(i + 1, j + 1) * u) * v;
        (!h.is_nan()).then_some(h)
    }

    /// Where a ray from the eye first goes through the surface, if it is drawn (world feet, heights stretched by `z_scale` as the ground's are).
    pub fn hit(&self, o: DVec3, d: DVec3, z_scale: f64) -> Option<DVec3> {
        let s = self.surface.as_ref().filter(|_| self.drawn > 0.5)?;
        if d.z >= -1e-6 {
            return None;
        }
        let top = (s.zmin + *s.v.iter().max()? as f64 * s.zstep) * z_scale;
        let (t0, t1) = (((top - o.z) / d.z).max(0.0), (s.zmin * z_scale - o.z) / d.z);
        let above = |t: f64| { let p = o + d * t; self.at(p.x, p.y).map(|h| p.z - h * z_scale) };
        let step = (s.cell * 1.5).max((t1 - t0) / 4000.0);
        let (mut t, mut was) = (t0, None::<f64>);
        while t <= t1 {
            let now = above(t);
            if let (Some(a), Some(b)) = (was, now) {
                if a > 0.0 && b <= 0.0 {
                    let (mut lo, mut hi) = (t - step, t);
                    for _ in 0..24 {
                        let m = (lo + hi) * 0.5;
                        if above(m).is_some_and(|h| h > 0.0) { lo = m } else { hi = m }
                    }
                    return Some(o + d * hi);
                }
            }
            was = now;
            t += step;
        }
        None
    }
}
