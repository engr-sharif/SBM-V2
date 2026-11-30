//! Vector layers on the GPU.
//!
//! A layer is geometry that is RESIDENT: three instance buffers (line boxes,
//! fill prisms, point symbols — `sbmm-core/src/drape.rs`) and a block of
//! style. Switching a layer on or off, or changing its opacity, changes
//! nothing on the GPU but which ranges are drawn: there is no rebuild.
//!
//! The layers are drawn after the ground in their own pass, which has no depth
//! buffer of its own and READS how deep the ground is at each pixel, which the
//! ground wrote into a second target as it was drawn (`decal.wgsl`).

use bytemuck::{Pod, Zeroable};
use sbmm_core::catalog::{colour, Catalog, LayerDecl};
use sbmm_core::drape::{self, FillInst, LineInst, PointInst};
use sbmm_core::batch::{self, Cell};
use sbmm_core::camera::{Camera, View};
use sbmm_core::glam::{DVec2, DVec3, Vec3};
use sbmm_core::labels::{self, Label};
use sbmm_core::rig::Surface;
use sbmm_core::vector::{Index, VectorLayer};

const CLASSES: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Style {
    stroke: [[f32; 4]; CLASSES],
    line: [[f32; 4]; CLASSES],
    fill: [[f32; 4]; CLASSES],
    pcol: [[f32; 4]; CLASSES],
    pout: [[f32; 4]; CLASSES],
    pt: [[f32; 4]; CLASSES],
    opts: [f32; 4],
}

/// sRGB bytes to the linear colour the shaders work in (alpha stays straight).
fn linear(c: [u8; 4]) -> [f32; 4] {
    let f = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2]), c[3] as f32 / 255.0]
}

fn shape_id(name: &str) -> f32 {
    match name {
        "square" => 1.0,
        "triangle" => 2.0,
        "diamond" => 3.0,
        "cross" => 4.0,
        "ring" => 5.0,
        "well" => 6.0,
        "boring" => 7.0,
        _ => 0.0,
    }
}

fn style_of(decl: &LayerDecl, opacity: f32) -> Style {
    let mut s = Style::zeroed();
    for (i, c) in decl.classes.iter().take(CLASSES).enumerate() {
        if let Some(st) = &c.stroke {
            s.stroke[i] = linear(colour(&st.color).unwrap_or([255, 255, 255, 255]));
            let dash = st.dash.unwrap_or([0.0, 0.0]);
            s.line[i] = [st.width, st.casing, dash[0], dash[1]];
        }
        if let Some(f) = &c.fill {
            s.fill[i] = linear(colour(f).unwrap_or([0, 0, 0, 0]));
        }
        if let Some(p) = &c.point {
            s.pcol[i] = linear(colour(&p.color).unwrap_or([255, 255, 255, 255]));
            s.pout[i] = linear(p.outline.as_deref().and_then(colour).unwrap_or([16, 22, 26, 255]));
            s.pt[i] = [p.size, shape_id(&p.shape), 0.0, 0.0];
        }
    }
    s.opts = [opacity, 0.0, 0.0, 0.0];
    s
}

/// A layer whose geometry has arrived.
struct Loaded {
    vector: VectorLayer,
    index: Index,
    lines: Option<Batch>,
    /// The same linework reduced for far views: `(tolerance in feet, instances)`,
    /// finest first. Only a layer with a great many segments has any.
    coarse: Vec<(f64, Batch)>,
    fills: Option<Batch>,
    points: Option<Batch>,
    /// The ground's version this was draped on.
    draped_at: u64,
    /// The layer's distinct names, and for each named feature `(feature, name, anchor)`.
    texts: Vec<String>,
    named: Vec<(u32, u32, [f64; 2])>,
    /// The ground under each anchor (unscaled feet), found when the layer is draped.
    named_z: Vec<Option<f32>>,
    /// The picture of the names, and where each name is in it: `[u, v, w, h]` of
    /// the texture and `[w, h]` in CSS pixels.
    atlas: Option<(wgpu::BindGroup, Vec<([f32; 4], [f32; 2])>)>,
}

/// A layer with at least this many segments is also kept reduced, at these
/// tolerances (feet).
const REDUCE_FROM: usize = 1500;
const REDUCED_AT: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

/// Instances on the GPU, arranged so a frame draws only the runs in view
/// (`sbmm_core::batch`).
struct Batch {
    buf: wgpu::Buffer,
    cells: Vec<Cell>,
}

/// About this many instances to a cell.
const PER_CELL: usize = 192;

fn line_box(l: &LineInst) -> ([f32; 3], [f32; 3]) {
    ([l.a[0].min(l.b[0]), l.a[1].min(l.b[1]), l.zmin], [l.a[0].max(l.b[0]), l.a[1].max(l.b[1]), l.zmax])
}
fn fill_box(f: &FillInst) -> ([f32; 3], [f32; 3]) {
    let p = f.p;
    ([p[0][0].min(p[1][0]).min(p[2][0]), p[0][1].min(p[1][1]).min(p[2][1]), f.zmin], [p[0][0].max(p[1][0]).max(p[2][0]), p[0][1].max(p[1][1]).max(p[2][1]), f.zmax])
}
fn point_box(p: &PointInst) -> ([f32; 3], [f32; 3]) {
    ([p.xy[0], p.xy[1], p.z], [p.xy[0], p.xy[1], p.z])
}

/// One name on the view, as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LabelInst {
    rect: [f32; 4],
    uv: [f32; 4],
    tint: [f32; 4],
}

pub struct Layer {
    pub decl: LayerDecl,
    pub on: bool,
    pub opacity: f32,
    style: wgpu::Buffer,
    bind: wgpu::BindGroup,
    loaded: Option<Loaded>,
}

/// One answer of the pick over every layer.
pub struct Found {
    pub layer: usize,
    pub feature: u32,
    pub label: String,
    pub distance: f64,
    pub inside: bool,
}

pub struct Layers {
    pub list: Vec<Layer>,
    pub groups: Vec<sbmm_core::catalog::Group>,
    layout: wgpu::BindGroupLayout,
    lines: wgpu::RenderPipeline,
    fills: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    prism_vb: wgpu::Buffer,
    prism_ib: wgpu::Buffer,
    quad_vb: wgpu::Buffer,
    quad_ib: wgpu::Buffer,
    origin: [f64; 2],
    label_layout: wgpu::BindGroupLayout,
    label_pipeline: wgpu::RenderPipeline,
    label_sampler: wgpu::Sampler,
    label_buf: wgpu::Buffer,
    label_cap: u64,
    /// This frame's names: per layer, the range of `label_buf` to draw.
    label_runs: Vec<(usize, u32, u32)>,
    /// Which candidates were shown last frame, in candidate order.
    label_shown: Vec<bool>,
    /// Boxes of the view the page's own panels cover, `[x0, y0, x1, y1]` in CSS pixels.
    pub blocked: Vec<[f32; 4]>,
    /// The names on the last frame: `(layer, name, [centre x, centre y, w, h])`, CSS pixels.
    label_last: Vec<(usize, u32, [f32; 4])>,
}

fn buffer(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, usage: wgpu::BufferUsages, bytes: &[u8]) -> wgpu::Buffer {
    let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes.len().max(4).next_multiple_of(4) as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    queue.write_buffer(&b, 0, bytes);
    b
}

impl Layers {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Layers {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("decal"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("decal.wgsl")).into()) });
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("decal"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                uniform(2),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("decal"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        // premultiplied colour over what the ground drew
        let blend = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let pipeline = |label, vs, fs, corner: wgpu::VertexFormat, stride: u64, inst: &[wgpu::VertexAttribute], cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout { array_stride: corner.size(), step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: corner, offset: 0, shader_location: 0 }] }),
                        Some(wgpu::VertexBufferLayout { array_stride: stride, step_mode: wgpu::VertexStepMode::Instance, attributes: inst }),
                    ],
                },
                primitive: wgpu::PrimitiveState { cull_mode: cull, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let lines = pipeline(
            "lines",
            "line_vs",
            "line_fs",
            wgpu::VertexFormat::Float32x2,
            std::mem::size_of::<LineInst>() as u64,
            &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Uint32x2],
            None,
        );
        let fills = pipeline(
            "fills",
            "fill_vs",
            "fill_fs",
            wgpu::VertexFormat::Float32x2,
            std::mem::size_of::<FillInst>() as u64,
            &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Uint32x2],
            // only the faces the view leaves the prism through: one fragment a pixel, eye inside or out
            Some(wgpu::Face::Front),
        );
        let points = pipeline("points", "point_vs", "point_fs", wgpu::VertexFormat::Float32x2, std::mem::size_of::<PointInst>() as u64, &wgpu::vertex_attr_array![1 => Float32x4, 2 => Uint32x2], None);

        // a prism over a counter-clockwise triangle: (corner 0..2, bottom or top), faces wound counter-clockwise from outside
        let prism_v: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 1.0];
        let prism_i: [u16; 24] = [0, 2, 1, 3, 4, 5, 0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4, 2, 0, 3, 2, 3, 5];
        // lines and symbols are drawn with one quad: the rectangle around a box, or the symbol itself
        let quad_v: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        let quad_i: [u16; 6] = [0, 1, 2, 2, 1, 3];
        let label_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("label"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("label.wgsl")).into()) });
        let label_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("label"),
            entries: &[
                uniform(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let label_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("label"), bind_group_layouts: &[Some(&label_layout)], immediate_size: 0 });
        let label_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("label"),
            layout: Some(&label_pl),
            vertex: wgpu::VertexState {
                module: &label_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x2] }),
                    Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<LabelInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![1 => Float32x4, 2 => Float32x4, 3 => Float32x4] }),
                ],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &label_shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let label_sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("label"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let label_cap = 256u64;
        let label_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels"), size: label_cap * std::mem::size_of::<LabelInst>() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let (v, i) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        Layers {
            label_layout,
            label_pipeline,
            label_sampler,
            label_buf,
            label_cap,
            label_runs: Vec::new(),
            label_shown: Vec::new(),
            label_last: Vec::new(),
            blocked: Vec::new(),
            list: Vec::new(),
            groups: Vec::new(),
            layout,
            lines,
            fills,
            points,
            prism_vb: buffer(device, queue, "prism", v, bytemuck::cast_slice(&prism_v)),
            prism_ib: buffer(device, queue, "prism", i, bytemuck::cast_slice(&prism_i)),
            quad_vb: buffer(device, queue, "quad", v, bytemuck::cast_slice(&quad_v)),
            quad_ib: buffer(device, queue, "quad", i, bytemuck::cast_slice(&quad_i)),
            origin: [0.0, 0.0],
        }
    }

    fn bind(&self, device: &wgpu::Device, globals: &wgpu::Buffer, depth: &wgpu::TextureView, style: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("decal"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 2, resource: style.as_entire_binding() },
            ],
        })
    }

    /// The catalog has arrived: every layer exists from now on, loaded or not.
    pub fn set_catalog(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, depth: &wgpu::TextureView, catalog: Catalog, origin: [f64; 2]) {
        self.origin = origin;
        self.groups = catalog.groups;
        self.list.clear();
        for decl in catalog.layers {
            let style = buffer(device, queue, "style", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&style_of(&decl, 1.0)));
            let bind = self.bind(device, globals, depth, &style);
            self.list.push(Layer { on: decl.on, opacity: 1.0, decl, style, bind, loaded: None });
        }
    }

    /// The depth texture was replaced (the view changed size): every layer reads the new one.
    pub fn rebind(&mut self, device: &wgpu::Device, globals: &wgpu::Buffer, depth: &wgpu::TextureView) {
        for i in 0..self.list.len() {
            self.list[i].bind = self.bind(device, globals, depth, &self.list[i].style);
        }
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|l| l.decl.id == id)
    }

    pub fn set(&mut self, queue: &wgpu::Queue, i: usize, on: bool, opacity: f32) {
        let l = &mut self.list[i];
        l.on = on;
        if l.opacity != opacity {
            l.opacity = opacity;
            queue.write_buffer(&l.style, 0, bytemuck::bytes_of(&style_of(&l.decl, opacity)));
        }
    }

    /// Pack keys of the geometry that is switched on and has not arrived.
    pub fn wanted(&self) -> impl Iterator<Item = &str> {
        self.list.iter().filter(|l| l.on && l.loaded.is_none()).map(|l| l.decl.chunk.as_str())
    }

    /// A geometry chunk has arrived. True if a layer took it.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: &str, bytes: &[u8], ground: &dyn Surface, ground_version: u64) -> Result<bool, String> {
        let Some(i) = self.list.iter().position(|l| l.decl.chunk == key) else { return Ok(false) };
        let vector = VectorLayer::from_bytes(bytes, self.origin).map_err(|e| format!("{key}: {e:?}"))?;
        let index = Index::new(&vector);
        // the features that are named: their distinct names, and where each name goes
        let decl = &self.list[i].decl;
        let (mut texts, mut named): (Vec<String>, Vec<(u32, u32, [f64; 2])>) = (Vec::new(), Vec::new());
        let mut seen = std::collections::HashMap::new();
        for (fi, f) in vector.features.iter().enumerate() {
            if f.label.is_empty() || !decl.classes.get(f.class as usize).is_some_and(|c| c.labelled) {
                continue;
            }
            let Some(at) = vector.anchor(f) else { continue };
            let t = *seen.entry(f.label.clone()).or_insert_with(|| {
                texts.push(f.label.clone());
                texts.len() as u32 - 1
            });
            named.push((fi as u32, t, at));
        }
        let mut loaded = Loaded { vector, index, lines: None, coarse: Vec::new(), fills: None, points: None, draped_at: 0, texts, named, named_z: Vec::new(), atlas: None };
        self.drape(device, queue, &mut loaded, ground, ground_version);
        self.list[i].loaded = Some(loaded);
        Ok(true)
    }

    fn drape(&self, device: &wgpu::Device, queue: &wgpu::Queue, l: &mut Loaded, ground: &dyn Surface, version: u64) {
        let mut d = drape::drape(&l.vector, self.origin, ground);
        // arranged by place, then uploaded: into the same buffer again when it is
        // big enough (a re-drape changes heights, rarely counts)
        fn make<T: bytemuck::Pod>(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, items: &mut [T], bounds: fn(&T) -> ([f32; 3], [f32; 3]), old: Option<Batch>) -> Option<Batch> {
            if items.is_empty() {
                return None;
            }
            let cells = batch::arrange(items, bounds, PER_CELL);
            let bytes: &[u8] = bytemuck::cast_slice(items);
            let buf = match old {
                Some(b) if b.buf.size() >= bytes.len() as u64 => {
                    queue.write_buffer(&b.buf, 0, bytes);
                    b.buf
                }
                _ => buffer(device, queue, label, wgpu::BufferUsages::VERTEX, bytes),
            };
            Some(Batch { buf, cells })
        }
        l.lines = make(device, queue, "lines", &mut d.lines, line_box, l.lines.take());
        l.fills = make(device, queue, "fills", &mut d.fills, fill_box, l.fills.take());
        l.points = make(device, queue, "points", &mut d.points, point_box, l.points.take());
        // a layer of thousands of segments is also kept reduced, for views in
        // which most of them are smaller than a pixel
        l.coarse.clear();
        let mut last = d.lines.len();
        if last >= REDUCE_FROM {
            for tol in REDUCED_AT {
                let segs = l.vector.segments_at(tol);
                if segs.len() * 10 > last * 7 {
                    continue; // not enough fewer to be worth a level
                }
                let mut inst = drape::lines(&l.vector, &segs, self.origin, ground);
                last = segs.len();
                if let Some(b) = make(device, queue, "lines, reduced", &mut inst, line_box, None) {
                    l.coarse.push((tol, b));
                }
            }
        }
        l.named_z = l.named.iter().map(|n| ground.height(n.2[0], n.2[1]).map(|h| h as f32)).collect();
        l.draped_at = version;
    }

    /// The ground has changed since some layer was draped: bring ONE layer up
    /// to date (a frame's worth of work). True if there is more to do.
    pub fn refresh(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, ground: &dyn Surface, version: u64) -> bool {
        let stale = |l: &Layer| l.on && l.loaded.as_ref().is_some_and(|x| x.draped_at != version);
        let Some(i) = self.list.iter().position(stale) else { return false };
        let mut loaded = self.list[i].loaded.take().unwrap();
        self.drape(device, queue, &mut loaded, ground, version);
        self.list[i].loaded = Some(loaded);
        self.list.iter().any(stale)
    }

    /// Draw every layer that is on, in catalog order: fills, then lines; then every layer's points on top.
    /// Draw the layers that are on: of each, the runs the view can see.
    /// `detail` is the smallest thing worth drawing, in feet (most of a pixel of
    /// the nearest ground in view); `z_scale` the vertical scale of the view.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, view: &View, z_scale: f32, ft_per_px: f64, detail: f64) -> u32 {
        let shown = |l: &&Layer| l.on && l.opacity > 0.0 && l.loaded.is_some() && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m);
        // a cell's box as the view's planes read it; widened by what a line's width or a symbol can reach past its place
        let off = [(self.origin[0] - view.origin.x) as f32, (self.origin[1] - view.origin.y) as f32, -view.origin.z as f32];
        let reach = (ft_per_px * 24.0) as f32;
        let seen = |c: &Cell| {
            let lo = Vec3::new(c.lo[0] + off[0] - reach, c.lo[1] + off[1] - reach, c.lo[2] * z_scale + off[2]);
            let hi = Vec3::new(c.hi[0] + off[0] + reach, c.hi[1] + off[1] + reach, c.hi[2] * z_scale + off[2]);
            !view.culls_aabb(lo, hi)
        };
        let mut runs: Vec<(u32, u32)> = Vec::new();
        let mut drawn = 0;
        let mut go = |pass: &mut wgpu::RenderPass<'a>, b: &'a Batch, indices: u32| {
            batch::runs(&b.cells, seen, &mut runs);
            if runs.is_empty() {
                return;
            }
            pass.set_vertex_buffer(1, b.buf.slice(..));
            for &(first, n) in &runs {
                pass.draw_indexed(0..indices, 0, first..first + n);
                drawn += n;
            }
        };
        for l in self.list.iter().filter(shown) {
            let x = l.loaded.as_ref().unwrap();
            if let Some(b) = &x.fills {
                pass.set_pipeline(&self.fills);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.prism_vb.slice(..));
                pass.set_index_buffer(self.prism_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 24);
            }
            // the most reduced linework whose error cannot be seen
            let reduced = x.coarse.iter().rev().find(|c| c.0 <= detail).map(|c| &c.1);
            if let Some(b) = reduced.or(x.lines.as_ref()) {
                pass.set_pipeline(&self.lines);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 6);
            }
        }
        for l in self.list.iter().filter(shown) {
            if let Some(b) = &l.loaded.as_ref().unwrap().points {
                pass.set_pipeline(&self.points);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                go(pass, b, 6);
            }
        }
        drawn
    }

    /// What is at a point of the ground: everything within `reach` feet in the
    /// layers that are on: what the point is nearest first, then what it is only
    /// inside, the topmost layer first among equals.
    pub fn pick(&self, x: f64, y: f64, reach: f64, ft_per_px: f64) -> Vec<Found> {
        let mut out = Vec::new();
        for (li, l) in self.list.iter().enumerate().rev() {
            let (Some(x_), true) = (l.loaded.as_ref(), l.on && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m)) else { continue };
            for h in x_.index.near(&x_.vector, x, y, reach) {
                out.push(Found { layer: li, feature: h.feature, label: x_.vector.features[h.feature as usize].label.clone(), distance: h.distance, inside: h.inside });
            }
        }
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        out
    }

    /// The box around a loaded layer, or around one of its features: `[x0, y0, x1, y1]`.
    pub fn extent(&self, i: usize, feature: Option<u32>) -> Option<[f64; 4]> {
        let v = &self.list[i].loaded.as_ref()?.vector;
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let mut grow = |f: &sbmm_core::vector::Feature| {
            let x = v.bbox(f);
            b = [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])];
        };
        match feature {
            Some(f) => grow(v.features.get(f as usize)?),
            None => v.features.iter().for_each(&mut grow),
        }
        b[0].is_finite().then_some(b)
    }

    /// The names a loaded layer wants drawn, if it has no picture of them yet.
    pub fn label_texts(&self, i: usize) -> Option<&[String]> {
        let l = self.list[i].loaded.as_ref()?;
        (l.atlas.is_none() && !l.texts.is_empty()).then_some(&l.texts[..])
    }

    /// The picture of a layer's names: `rects` is `[x, y, w, h]` per name in
    /// texture pixels, in the order `label_texts` gave them; `scale` is texture
    /// pixels per CSS pixel.
    #[allow(clippy::too_many_arguments)]
    pub fn put_label_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, globals: &wgpu::Buffer, i: usize, source: web_sys::ImageBitmap, rects: &[f32], scale: f32) {
        let Some(l) = self.list[i].loaded.as_mut() else { return };
        let (w, h) = (source.width().max(1), source.height().max(1));
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("names"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        // straight alpha, as the picture was made: WebGL2 cannot be asked to
        // premultiply on the way in, and the shader does it in one multiply
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("names"),
            layout: &self.label_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.label_sampler) },
            ],
        });
        let where_ = rects.chunks_exact(4).map(|r| ([r[0] / w as f32, r[1] / h as f32, r[2] / w as f32, r[3] / h as f32], [r[2] / scale, r[3] / scale])).collect();
        l.atlas = Some((bind, where_));
    }

    /// Decide this frame's names. `size` is the view in CSS pixels; `z_scale`
    /// the vertical scale it is drawn at; `ground` (scaled) hides a name whose
    /// place is behind a hill.
    pub fn place_labels(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, cam: &Camera, size: DVec2, ft_per_px: f64, z_scale: f32, ground: &dyn Surface) -> u32 {
        // every candidate, layer by layer: (layer, name index within the layer)
        let mut cands: Vec<Label> = Vec::new();
        let mut of: Vec<(usize, usize)> = Vec::new();
        for (li, l) in self.list.iter().enumerate() {
            let (Some(x), true) = (l.loaded.as_ref(), l.on && l.opacity > 0.0) else { continue };
            let Some((_, rects)) = x.atlas.as_ref() else { continue };
            if l.decl.label_max_ft_per_px.is_some_and(|m| ft_per_px > m) || l.decl.max_ft_per_px.is_some_and(|m| ft_per_px > m) {
                continue;
            }
            // a point's name stands beside its symbol; a line's or a polygon's is centred on its anchor
            let sym = l.decl.classes.iter().filter_map(|c| c.point.as_ref()).map(|p| p.size).fold(0.0f32, f32::max);
            for (k, n) in x.named.iter().enumerate() {
                let (Some(z), Some(r)) = (x.named_z.get(k).copied().flatten(), rects.get(n.1 as usize)) else { continue };
                let point = x.vector.features[n.0 as usize].kind == sbmm_core::vector::Kind::Point;
                let gap = if point { sym * 0.5 + 4.0 } else { 0.0 };
                cands.push(Label { at: DVec3::new(n.2[0], n.2[1], (z * z_scale) as f64), size: r.1, gap, priority: l.decl.label_priority });
                of.push((li, k));
            }
        }
        if self.label_shown.len() != cands.len() {
            self.label_shown = vec![false; cands.len()];
        }
        let mut placed = labels::place(&cands, cam, size, &self.label_shown, 220, &self.blocked);
        // in a tilted view, a name whose place is behind a hill is not shown
        if cam.elevation < 1.45 {
            let eye = cam.eye();
            placed.retain(|p| {
                let at = cands[p.label as usize].at;
                let d = at - eye;
                let far = d.length();
                ground.raycast(eye, d / far).is_none_or(|hit| (hit - eye).length() > far * 0.97 - 12.0)
            });
        }
        self.label_shown.iter_mut().for_each(|s| *s = false);
        let mut inst: Vec<(usize, LabelInst)> = Vec::with_capacity(placed.len());
        self.label_last.clear();
        for p in &placed {
            self.label_shown[p.label as usize] = true;
            let (li, k) = of[p.label as usize];
            let x = self.list[li].loaded.as_ref().unwrap();
            let r = &x.atlas.as_ref().unwrap().1[x.named[k].1 as usize];
            inst.push((li, LabelInst { rect: [p.centre[0], p.centre[1], r.1[0], r.1[1]], uv: r.0, tint: [1.0, 1.0, 1.0, self.list[li].opacity] }));
            self.label_last.push((li, x.named[k].1, [p.centre[0], p.centre[1], r.1[0], r.1[1]]));
        }
        inst.sort_by_key(|i| i.0);
        self.label_runs.clear();
        for (k, (li, _)) in inst.iter().enumerate() {
            match self.label_runs.last_mut() {
                Some(r) if r.0 == *li => r.2 += 1,
                _ => self.label_runs.push((*li, k as u32, 1)),
            }
        }
        let data: Vec<LabelInst> = inst.into_iter().map(|i| i.1).collect();
        if data.len() as u64 > self.label_cap {
            self.label_cap = (data.len() as u64).next_power_of_two();
            self.label_buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("labels"), size: self.label_cap * std::mem::size_of::<LabelInst>() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        queue.write_buffer(&self.label_buf, 0, bytemuck::cast_slice(&data));
        data.len() as u32
    }

    /// The names on the last frame, as JSON: `[{layer, name, box: [centre x, centre y, w, h]}]`.
    pub fn labels_json(&self) -> String {
        let out: Vec<_> = self
            .label_last
            .iter()
            .filter_map(|(li, t, b)| {
                let l = &self.list[*li];
                Some(serde_json::json!({ "layer": l.decl.id, "name": l.loaded.as_ref()?.texts.get(*t as usize)?, "box": b }))
            })
            .collect();
        serde_json::Value::Array(out).to_string()
    }

    /// Draw the names `place_labels` chose.
    pub fn draw_labels<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.label_runs.is_empty() {
            return;
        }
        pass.set_pipeline(&self.label_pipeline);
        pass.set_vertex_buffer(0, self.quad_vb.slice(..));
        pass.set_vertex_buffer(1, self.label_buf.slice(..));
        pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
        for &(li, first, n) in &self.label_runs {
            if let Some((bind, _)) = self.list[li].loaded.as_ref().and_then(|l| l.atlas.as_ref()) {
                pass.set_bind_group(0, bind, &[]);
                pass.draw_indexed(0..6, 0, first..first + n);
            }
        }
    }

    pub fn loaded(&self, i: usize) -> Option<usize> {
        self.list[i].loaded.as_ref().map(|l| l.vector.features.len())
    }
}
