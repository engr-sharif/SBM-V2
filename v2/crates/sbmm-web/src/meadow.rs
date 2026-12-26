//! Grass, weeds and small stones close to the eye (`meadow.wgsl`; the
//! lattices, the map of the ground round the eye and the shapes are
//! sbmm-core's). Nothing is uploaded but that map, and it only when the eye
//! has moved into ground it does not have.

use bytemuck::{Pod, Zeroable};
use sbmm_core::camera::View;
use sbmm_core::meadow::{self, Lattice, NearGround, NEAR_SIDE, NEAR_STEP, REACH};
use std::ops::Range;

/// `Ring` in meadow.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RingUniform {
    base: [i32; 4],
    a: [f32; 4],
    map: [f32; 4],
}

/// One lattice and what is planted on it.
struct Bed {
    lattice: Lattice,
    cells: wgpu::Buffer,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    indices: u32,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    runs: Vec<Range<u32>>,
}

pub struct Meadow {
    grass: wgpu::RenderPipeline,
    stones: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    near: NearGround,
    near_tex: wgpu::Texture,
    range: [f32; 2],
    beds: Vec<Bed>,
    /// Whether it is wanted at all.
    pub on: bool,
    /// What the last frame drew: tufts and stones asked for.
    pub drawn: usize,
}

fn put(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, usage: wgpu::BufferUsages, b: &[u8]) -> wgpu::Buffer {
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: b.len().max(16).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut whole = b.to_vec();
    whole.resize(b.len().next_multiple_of(4), 0);
    queue.write_buffer(&buf, 0, &whole);
    buf
}

pub fn grid(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

pub fn write(queue: &wgpu::Queue, t: &wgpu::Texture, bytes: &[u8], w: u32, h: u32, texel: u32) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        bytes,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * texel), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

impl Meadow {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, ground: &wgpu::BindGroupLayout, light: &wgpu::BindGroupLayout) -> Meadow {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("meadow"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("source.wgsl"), include_str!("meadow.wgsl")).into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("meadow"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("meadow"), bind_group_layouts: &[Some(ground), Some(light), Some(&layout)], immediate_size: 0 });
        let make = |label, vs, fs, cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] }),
                        Some(wgpu::VertexBufferLayout { array_stride: 4, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Sint16x2] }),
                    ],
                },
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
        // a blade is seen from both sides
        let grass = make("grass", "vs", "fs", None);
        let stones = make("stones", "vs_stone", "fs_stone", Some(wgpu::Face::Back));
        let near_tex = grid(device, "ground round the eye", NEAR_SIDE as u32, NEAR_SIDE as u32, wgpu::TextureFormat::R32Float);
        let mut m = Meadow { grass, stones, layout, near: NearGround::default(), near_tex, range: [0.0; 2], beds: Vec::new(), on: false, drawn: 0 };
        for ring in meadow::RINGS.iter().chain([&meadow::STONES]) {
            let lattice = Lattice::new(*ring);
            let (v, t) = if ring.blades > 0 { meadow::tuft(ring) } else { meadow::stone() };
            let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("ring"), size: std::mem::size_of::<RingUniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let bind = m.bound(device, &uniform);
            m.beds.push(Bed {
                cells: put(device, queue, "cells", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&lattice.cells)),
                vb: put(device, queue, "tuft", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&v)),
                ib: put(device, queue, "tuft", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(&t)),
                indices: t.len() as u32,
                lattice,
                uniform,
                bind,
                runs: Vec::new(),
            });
        }
        m
    }

    fn bound(&self, device: &wgpu::Device, uniform: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meadow"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.near_tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() },
            ],
        })
    }

    /// Finer ground has come in this box, world feet.
    pub fn ground_changed(&mut self, b: [f64; 4]) {
        self.near.changed(b);
    }

    /// What this frame draws, for an eye at `view`, `up` feet over the ground under it. `height` is the ground as surveyed.
    pub fn prepare(&mut self, queue: &wgpu::Queue, view: &View, z_scale: f32, up: f64, height: impl Fn(f64, f64) -> Option<f32>) {
        self.drawn = 0;
        for b in &mut self.beds {
            b.runs.clear();
        }
        if !self.on || up >= REACH {
            return;
        }
        if self.near.follow(view.eye.x, view.eye.y, height) {
            write(queue, &self.near_tex, bytemuck::cast_slice(&self.near.z), NEAR_SIDE as u32, NEAR_SIDE as u32, 4);
            self.range = self.near.range().unwrap_or([0.0; 2]);
        }
        let o = view.origin;
        let corner = self.near.at();
        for b in &mut self.beds {
            let s = b.lattice.ring.spacing;
            let base = [(view.eye_rel.x as f64 / s).floor() as i64, (view.eye_rel.y as f64 / s).floor() as i64];
            b.lattice.in_view(view, base, up, [self.range[0] * z_scale, self.range[1] * z_scale], &mut b.runs);
            if b.runs.is_empty() {
                continue;
            }
            self.drawn += b.runs.iter().map(|r| r.len()).sum::<usize>();
            let u = RingUniform {
                base: [base[0] as i32, base[1] as i32, (o.x / s).floor() as i32, (o.y / s).floor() as i32],
                a: [s as f32, b.lattice.ring.r0 as f32, b.lattice.ring.r1 as f32, (1.0 / view.px_per_rad) as f32],
                map: [(corner[0] - o.x) as f32, (corner[1] - o.y) as f32, (1.0 / NEAR_STEP) as f32, NEAR_SIDE as f32],
            };
            queue.write_buffer(&b.uniform, 0, bytemuck::bytes_of(&u));
        }
    }

    /// Drawn against the ground's own depth. `ground` is the survey's bindings, `light` those of the light.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, ground: &'a wgpu::BindGroup) {
        if self.drawn == 0 {
            return;
        }
        pass.set_bind_group(0, ground, &[]);
        for b in self.beds.iter().filter(|b| !b.runs.is_empty()) {
            pass.set_pipeline(if b.lattice.ring.blades > 0 { &self.grass } else { &self.stones });
            pass.set_bind_group(2, &b.bind, &[]);
            pass.set_vertex_buffer(0, b.vb.slice(..));
            pass.set_index_buffer(b.ib.slice(..), wgpu::IndexFormat::Uint16);
            for r in &b.runs {
                // (WebGL2 cannot start an instance count part way: the buffer is handed over from there instead)
                pass.set_vertex_buffer(1, b.cells.slice(r.start as u64 * 4..r.end as u64 * 4));
                pass.draw_indexed(0..b.indices, 0, 0..r.end - r.start);
            }
        }
    }
}
