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
    lines: Option<(wgpu::Buffer, u32)>,
    fills: Option<(wgpu::Buffer, u32)>,
    points: Option<(wgpu::Buffer, u32)>,
    /// The ground's version this was draped on.
    draped_at: u64,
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
        let (v, i) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        Layers {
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
        let mut loaded = Loaded { vector, index, lines: None, fills: None, points: None, draped_at: 0 };
        self.drape(device, queue, &mut loaded, ground, ground_version);
        self.list[i].loaded = Some(loaded);
        Ok(true)
    }

    fn drape(&self, device: &wgpu::Device, queue: &wgpu::Queue, l: &mut Loaded, ground: &dyn Surface, version: u64) {
        let d = drape::drape(&l.vector, self.origin, ground);
        let v = wgpu::BufferUsages::VERTEX;
        let make = |label, bytes: &[u8], n: usize, old: Option<(wgpu::Buffer, u32)>| -> Option<(wgpu::Buffer, u32)> {
            if n == 0 {
                return None;
            }
            // the same buffer again when it is big enough: a re-drape changes heights, rarely counts
            match old {
                Some((b, _)) if b.size() >= bytes.len() as u64 => {
                    queue.write_buffer(&b, 0, bytes);
                    Some((b, n as u32))
                }
                _ => Some((buffer(device, queue, label, v, bytes), n as u32)),
            }
        };
        l.lines = make("lines", bytemuck::cast_slice(&d.lines), d.lines.len(), l.lines.take());
        l.fills = make("fills", bytemuck::cast_slice(&d.fills), d.fills.len(), l.fills.take());
        l.points = make("points", bytemuck::cast_slice(&d.points), d.points.len(), l.points.take());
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
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, ft_per_px: f64) -> u32 {
        let shown = |l: &&Layer| l.on && l.opacity > 0.0 && l.loaded.is_some() && l.decl.max_ft_per_px.is_none_or(|m| ft_per_px <= m);
        let mut drawn = 0;
        for l in self.list.iter().filter(shown) {
            let x = l.loaded.as_ref().unwrap();
            if let Some((b, n)) = &x.fills {
                pass.set_pipeline(&self.fills);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.prism_vb.slice(..));
                pass.set_vertex_buffer(1, b.slice(..*n as u64 * std::mem::size_of::<FillInst>() as u64));
                pass.set_index_buffer(self.prism_ib.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..24, 0, 0..*n);
                drawn += n;
            }
            if let Some((b, n)) = &x.lines {
                pass.set_pipeline(&self.lines);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_vertex_buffer(1, b.slice(..*n as u64 * std::mem::size_of::<LineInst>() as u64));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..6, 0, 0..*n);
                drawn += n;
            }
        }
        for l in self.list.iter().filter(shown) {
            if let Some((b, n)) = &l.loaded.as_ref().unwrap().points {
                pass.set_pipeline(&self.points);
                pass.set_bind_group(0, &l.bind, &[]);
                pass.set_vertex_buffer(0, self.quad_vb.slice(..));
                pass.set_vertex_buffer(1, b.slice(..*n as u64 * std::mem::size_of::<PointInst>() as u64));
                pass.set_index_buffer(self.quad_ib.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..6, 0, 0..*n);
                drawn += n;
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

    pub fn loaded(&self, i: usize) -> Option<usize> {
        self.list[i].loaded.as_ref().map(|l| l.vector.features.len())
    }
}
