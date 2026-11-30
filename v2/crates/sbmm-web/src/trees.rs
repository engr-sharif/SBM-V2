//! Trees standing on the ground (`trees.wgsl`; the table, the shapes and the
//! cells are sbmm-core's).
//!
//! Every tree is one instance in a buffer that is written once, when the table
//! arrives, in the order of the cells of ground the trees stand on. A frame
//! chooses, for each cell in view, a level of detail by how far the cell is,
//! and draws that cell's trees of each form with that form's mesh at that
//! level: a few hundred small draws, and nothing uploaded.

use bytemuck::{Pod, Zeroable};
use sbmm_core::camera::View;
use sbmm_core::glam::Vec3;
use sbmm_core::trees::{self, Cell, Trees, FORMS, LODS};

/// One tree as the shader takes it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Inst {
    /// x, y (feet from the pack's origin), the ground it stands on, its height.
    at: [f32; 4],
    /// The radius of its crown.
    r: f32,
    /// Its colour (sRGB), and its turn about its stem.
    tint: [u8; 4],
}

/// The trees of the site, once their table has arrived.
struct Stand {
    inst: wgpu::Buffer,
    cells: Vec<Cell>,
    count: usize,
    /// The table itself, in its own order: what a pointer is asked against.
    list: Vec<trees::Tree>,
}

pub struct Forest {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    /// Where each form's mesh at each level is in the index buffer: `(first, count)`.
    meshes: [[(u32, u32); LODS]; FORMS],
    stand: Option<Stand>,
    /// This frame's draws: `(form, level, first tree, how many)`.
    draws: Vec<(usize, usize, u32, u32)>,
    /// How far the levels of detail reach, as a share of the distances a GPU is given.
    pub detail: f64,
}

impl Forest {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer) -> Forest {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("trees"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("trees.wgsl")).into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trees"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("trees"), layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("trees"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("trees"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 32, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2] }),
                    Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32, 5 => Unorm8x4] }),
                ],
            },
            // every shape is closed, or open only underneath: the far side of one is never seen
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
        // the nine shapes in one pair of buffers; an index counts from the start of the vertex
        // buffer (WebGL2 cannot be told to count from anywhere else)
        let (mut verts, mut idx): (Vec<[f32; 8]>, Vec<u16>) = (Vec::new(), Vec::new());
        let mut meshes = [[(0u32, 0u32); LODS]; FORMS];
        for (form, row) in meshes.iter_mut().enumerate() {
            for (lod, slot) in row.iter_mut().enumerate() {
                let m = trees::mesh(form, lod);
                let base = verts.len() as u16;
                *slot = (idx.len() as u32, m.idx.len() as u32);
                idx.extend(m.idx.iter().map(|i| base + i));
                verts.extend_from_slice(&m.verts);
            }
        }
        let make = |label, usage, bytes: &[u8]| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, bytes);
            b
        };
        let mut ib_bytes: Vec<u8> = bytemuck::cast_slice(&idx).to_vec();
        ib_bytes.resize(ib_bytes.len().next_multiple_of(4), 0);
        Forest {
            pipeline,
            bind,
            vb: make("tree shapes", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&verts)),
            ib: make("tree shapes", wgpu::BufferUsages::INDEX, &ib_bytes),
            meshes,
            stand: None,
            draws: Vec::new(),
            detail: 1.0,
        }
    }

    /// The table has arrived. `origin` is the pack's, which every position on the GPU is counted from.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8], origin: [f64; 2]) -> Result<usize, String> {
        let t = Trees::from_bytes(bytes).map_err(|e| format!("trees: {e}"))?;
        let (order, cells) = trees::cells(&t);
        let inst: Vec<Inst> = order
            .iter()
            .map(|&i| {
                let tr = &t.list[i as usize];
                let c = trees::colour(tr, i as usize);
                Inst { at: [(tr.x - origin[0]) as f32, (tr.y - origin[1]) as f32, tr.z, tr.h], r: tr.r, tint: [c[0] as u8, c[1] as u8, c[2] as u8, (trees::turn(i as usize) * 255.0) as u8] }
            })
            .collect();
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("trees"), size: (inst.len().max(1) * std::mem::size_of::<Inst>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&inst));
        self.stand = Some(Stand { inst: buf, cells, count: inst.len(), list: t.list });
        Ok(inst.len())
    }

    /// The tree a ray meets first within `far` feet (the ground behind it):
    /// its place in the table, how far along the ray, and the tree.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64, trees::Tree)> {
        let s = self.stand.as_ref()?;
        trees::pick(&s.list, o, d, z_scale, far).map(|(i, at)| (i, at, s.list[i]))
    }

    /// How many trees there are; `None` until the table has arrived.
    pub fn count(&self) -> Option<usize> {
        self.stand.as_ref().map(|s| s.count)
    }

    /// Decide this frame's draws: the cells in view, each at the level of
    /// detail its distance calls for. `shown` is false when the trees are off
    /// or wholly faded. Answers `(trees, triangles)`.
    pub fn prepare(&mut self, view: &View, z_scale: f32, shown: bool) -> (u32, u32) {
        self.draws.clear();
        let Some(s) = self.stand.as_ref().filter(|_| shown) else { return (0, 0) };
        let (mut n, mut tris) = (0u32, 0u32);
        for c in &s.cells {
            // the cell's box as the view's planes read it: a crown reaches past its stem
            let reach = 40.0;
            let lo = Vec3::new((c.rect[0] - view.origin.x) as f32 - reach, (c.rect[1] - view.origin.y) as f32 - reach, c.z[0] * z_scale - view.origin.z as f32);
            let hi = Vec3::new((c.rect[2] - view.origin.x) as f32 + reach, (c.rect[3] - view.origin.y) as f32 + reach, c.z[1] * z_scale - view.origin.z as f32);
            if view.culls_aabb(lo, hi) {
                continue;
            }
            // how far the nearest point of the cell is from the eye
            let e = view.eye_rel;
            let d = (e - e.clamp(lo, hi)).length() as f64;
            let lod = trees::lod(d, self.detail);
            for form in 0..FORMS {
                let (first, end) = (c.first[form], c.first[form + 1]);
                if end > first {
                    self.draws.push((form, lod, first, end - first));
                    n += end - first;
                    tris += (end - first) * self.meshes[form][lod].1 / 3;
                }
            }
        }
        (n, tris)
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(s) = self.stand.as_ref().filter(|_| !self.draws.is_empty()) else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_vertex_buffer(1, s.inst.slice(..));
        pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint16);
        for &(form, lod, first, n) in &self.draws {
            let (i0, count) = self.meshes[form][lod];
            pass.draw_indexed(i0..i0 + count, 0, first..first + n);
        }
    }
}
