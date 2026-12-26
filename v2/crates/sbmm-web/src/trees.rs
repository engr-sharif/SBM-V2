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
    /// For each cell and form, where the run of those tall enough to be shown ends (`trees::taller`).
    ends: Vec<[u32; FORMS]>,
    /// The order the trees are laid out in, and how many are tall enough.
    order: Vec<u32>,
    shown: usize,
    count: usize,
    /// The table itself, in its own order: what a pointer is asked against.
    list: Vec<trees::Tree>,
}

/// The leaves' picture, pixels high.
const FOLIAGE: usize = 128;

pub struct Forest {
    pipeline: wgpu::RenderPipeline,
    /// The same shapes as the sun sees them.
    casts: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    /// Where each form's mesh at each level is in the index buffer: `(first, count)`.
    meshes: [[[(u32, u32); LODS]; FORMS]; 2],
    /// Whether trees are drawn in leaf (`trees::leafy`), or as plain shapes, which a renderer that fills every
    /// pixel by hand can afford.
    pub leaves: bool,
    stand: Option<Stand>,
    /// This frame's draws: `(form, level, first tree, how many)`.
    draws: Vec<(usize, usize, u32, u32)>,
    /// How far the levels of detail reach, as a share of the distances a GPU is given.
    pub detail: f64,
    /// The least height shown, feet (0: every tree).
    least: f32,
}

impl Forest {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, ground_depth: wgpu::TextureFormat, depth: wgpu::TextureFormat, globals: &wgpu::Buffer, light: &wgpu::BindGroupLayout) -> Forest {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("trees"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("trees.wgsl")).into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("trees"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        // the leaves' picture, every size of it: drawn here, once, from numbers
        let sizes = trees::foliage(FOLIAGE);
        let picture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("foliage"),
            size: wgpu::Extent3d { width: sizes[0].0 as u32, height: sizes[0].1 as u32, depth_or_array_layers: 1 },
            mip_level_count: sizes.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (k, (w, h, px)) in sizes.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &picture, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                px,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(*w as u32 * 2), rows_per_image: Some(*h as u32) },
                wgpu::Extent3d { width: *w as u32, height: *h as u32, depth_or_array_layers: 1 },
            );
        }
        let leaves = picture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("foliage"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("trees"), layout: &layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&leaves) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
        ] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("trees"), bind_group_layouts: &[Some(&layout), Some(light)], immediate_size: 0 });
        let buffers = [
            Some(wgpu::VertexBufferLayout { array_stride: 40, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 6 => Float32x2] }),
            Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![3 => Float32x4, 4 => Float32, 5 => Unorm8x4] }),
        ];
        let casts = crate::light::caster(device, "trees from the sun", &shader, &layout, &buffers);
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("trees"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &buffers,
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
        // the nine shapes, plain and in leaf, in one pair of buffers; an index counts from the start of the vertex
        // buffer (WebGL2 cannot be told to count from anywhere else)
        let (mut verts, mut idx): (Vec<[f32; 10]>, Vec<u16>) = (Vec::new(), Vec::new());
        let mut meshes = [[[(0u32, 0u32); LODS]; FORMS]; 2];
        for (leaf, set) in meshes.iter_mut().enumerate() {
            for (form, row) in set.iter_mut().enumerate() {
                for (lod, slot) in row.iter_mut().enumerate() {
                    let m = if leaf == 1 { trees::leafy(form, lod) } else { trees::Leafy::from(&trees::mesh(form, lod)) };
                    let base = verts.len() as u16;
                    *slot = (idx.len() as u32, m.idx.len() as u32);
                    idx.extend(m.idx.iter().map(|i| base + i));
                    verts.extend_from_slice(&m.verts);
                }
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
            casts,
            bind,
            vb: make("tree shapes", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&verts)),
            ib: make("tree shapes", wgpu::BufferUsages::INDEX, &ib_bytes),
            meshes,
            stand: None,
            draws: Vec::new(),
            detail: 1.0,
            least: 0.0,
            leaves: true,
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
        self.stand = Some(Stand { inst: buf, ends: Vec::new(), order, shown: 0, cells, count: inst.len(), list: t.list });
        self.set_least(self.least);
        Ok(inst.len())
    }

    /// Show only the trees of a least height. Nothing goes to the GPU: the trees
    /// of a cell and form are laid out tallest first, so each run ends sooner.
    pub fn set_least(&mut self, ft: f32) {
        self.least = ft.max(0.0);
        if let Some(s) = self.stand.as_mut() {
            s.ends = s.cells.iter().map(|c| trees::taller(&s.list, &s.order, c, self.least)).collect();
            s.shown = s.cells.iter().zip(&s.ends).map(|(c, e)| (0..FORMS).map(|f| (e[f] - c.first[f]) as usize).sum::<usize>()).sum();
        }
    }

    pub fn least(&self) -> f32 {
        self.least
    }

    /// How many are tall enough to be shown (none until the table has arrived). A greater least height shows some of
    /// the same trees and no others, so this says which are shown as well as how many.
    pub fn shown(&self) -> usize {
        self.stand.as_ref().map_or(0, |s| s.shown)
    }

    /// The table, once it has arrived.
    pub fn list(&self) -> Option<&[trees::Tree]> {
        self.stand.as_ref().map(|s| &s.list[..])
    }

    /// The tree a ray meets first within `far` feet (the ground behind it), of those that are shown:
    /// its place in the table, how far along the ray, and the tree.
    pub fn pick(&self, o: [f64; 3], d: [f64; 3], z_scale: f64, far: f64) -> Option<(usize, f64, trees::Tree)> {
        let s = self.stand.as_ref()?;
        trees::pick(&s.list, self.least, o, d, z_scale, far).map(|(i, at)| (i, at, s.list[i]))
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
        for (c, ends) in s.cells.iter().zip(&s.ends) {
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
                let (first, end) = (c.first[form], ends[form]);
                if end > first {
                    self.draws.push((form, lod, first, end - first));
                    n += end - first;
                    tris += (end - first) * self.meshes[self.leaves as usize][form][lod].1 / 3;
                }
            }
        }
        (n, tris)
    }

    /// Draw what casts into a square of ground `half` feet about `mid` (feet from the pack's origin), as the sun
    /// sees it: every tree that stands in it or near enough to reach it, in a shape as fine as the map can hold.
    pub fn cast<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, mid: [f32; 2], half: f32, origin: [f64; 2]) {
        let Some(s) = self.stand.as_ref() else { return };
        let lod = if half < 500.0 { 0 } else if half < 1600.0 { 1 } else { 2 };
        // (a square on the map is a square on the ground stretched away from the sun: twice is enough to a sun 25 degrees up)
        let far = half * 2.0;
        pass.set_pipeline(&self.casts);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_vertex_buffer(1, s.inst.slice(..));
        pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint16);
        for (c, ends) in s.cells.iter().zip(&s.ends) {
            let away = |lo: f64, hi: f64, o: f64, m: f32| (((lo + hi) * 0.5 - o) as f32 - m).abs() - ((hi - lo) * 0.5) as f32;
            if away(c.rect[0], c.rect[2], origin[0], mid[0]) > far || away(c.rect[1], c.rect[3], origin[1], mid[1]) > far {
                continue;
            }
            for form in 0..FORMS {
                let (first, end) = (c.first[form], ends[form]);
                if end > first {
                    // (the plain shapes: a leaf is finer than the map)
                    let (i0, count) = self.meshes[0][form][lod];
                    pass.draw_indexed(i0..i0 + count, 0, first..end);
                }
            }
        }
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(s) = self.stand.as_ref().filter(|_| !self.draws.is_empty()) else { return };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.vb.slice(..));
        pass.set_vertex_buffer(1, s.inst.slice(..));
        pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint16);
        for &(form, lod, first, n) in &self.draws {
            let (i0, count) = self.meshes[self.leaves as usize][form][lod];
            pass.draw_indexed(i0..i0 + count, 0, first..first + n);
        }
    }
}
