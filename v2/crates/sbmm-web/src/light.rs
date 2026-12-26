//! The light on the view where it is not the light of the photograph
//! (`light.wgsl`): the shadows the ground casts, as a map of the whole survey
//! (`sbmm_core::relief`), and those of what stands on it, as a depth map drawn
//! from the sun. With the sun where the photograph has it neither is made or
//! read: the photograph has its own.

use sbmm_core::relief::{half, Relief, MIRROR_NONE};
use sbmm_core::still::Fit;

/// The depth map's side, pixels.
const SIDE: u32 = 2048;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Light {
    pub layout: wgpu::BindGroupLayout,
    pub bind: wgpu::BindGroup,
    sampler: wgpu::Sampler,
    compare: wgpu::Sampler,
    /// The map of the ground's shadows, and where it lies: its corner (world feet) and size.
    map: (wgpu::TextureView, wgpu::Texture),
    at: Option<([f64; 2], [f64; 2])>,
    things: wgpu::TextureView,
    /// What water mirrors — the survey's ground and what stands on it — where that lies, and what it was made of.
    mirror: (wgpu::TextureView, wgpu::Texture),
    mirror_at: Option<([f64; 2], [f64; 2])>,
    mirrors: Option<usize>,
    /// The picture clouds are cut from, and whether it has been made: it is the first time there are any.
    clouds: (wgpu::TextureView, wgpu::Sampler),
    clouded: bool,
    /// The survey's heights the shadows are swept over, and how much of the sky each of its nodes sees.
    relief: Option<(Relief, Vec<f32>)>,
    /// The level those heights are of.
    level: i32,
    /// The sun the map was last made for.
    swept: Option<[f32; 3]>,
    /// Whether what stands on the ground casts too (a renderer that counts triangles goes without).
    pub things_cast: bool,
    /// What the depth map was last drawn for.
    fit: Option<Fit>,
}

impl Light {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Light {
        let both = wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: both, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: both, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison), count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: both, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: both, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("light"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            ..Default::default()
        });
        let map = ground_map(device, 1, 1);
        write(queue, &map.1, 1, 1, &[half(-200.0), half(1.0)]);
        // a map of nothing until the sun is moved: a view of one pixel stands for it
        let things = depth_map(device, 1);
        let clouds = (
            cloud_map(device, queue, &[vec![0, 0]]),
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("clouds"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
        );
        let mirror = ground_map(device, 1, 1);
        write(queue, &mirror.1, 1, 1, &[half(MIRROR_NONE), half(MIRROR_NONE)]);
        let bind = bound(device, &layout, &map.0, &sampler, &things, &compare, &mirror.0, &clouds);
        Light { layout, bind, sampler, compare, map, at: None, things, mirror, mirror_at: None, mirrors: None, clouds, clouded: false, relief: None, level: i32::MAX, swept: None, things_cast: true, fit: None }
    }

    /// Make the picture clouds are cut from, if it is not made (some 15 ms, once).
    pub fn cloud(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.clouded {
            self.clouded = true;
            self.clouds.0 = cloud_map(device, queue, &sbmm_core::air::cloud_picture());
            self.bind = bound(device, &self.layout, &self.map.0, &self.sampler, &self.things, &self.compare, &self.mirror.0, &self.clouds);
        }
    }

    /// Whether the heights held are of level `z` or finer.
    pub fn has(&self, z: i32) -> bool {
        self.relief.is_some() && self.level <= z
    }

    /// The survey's heights, whole, at level `z`; `coarse` the same a level or two up, which is what the sky is measured over.
    pub fn put(&mut self, relief: Relief, coarse: &Relief, z: i32) {
        let open = coarse.onto(&coarse.openness(), &relief);
        self.relief = Some((relief, open));
        self.level = z;
        self.swept = None;
    }

    /// Make the map for a sun, if it is not made for it already. False when there are no heights to make it from yet.
    pub fn sweep(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, sun: [f32; 3]) -> bool {
        let Some((r, open)) = self.relief.as_ref() else { return false };
        if self.swept == Some(sun) {
            return true;
        }
        let shade = r.shade(sun);
        let texels: Vec<u16> = shade.iter().zip(open).flat_map(|(s, o)| [half(*s), half(*o)]).collect();
        let size = self.map.1.size();
        if (size.width, size.height) != (r.w as u32, r.h as u32) {
            self.map = ground_map(device, r.w as u32, r.h as u32);
            self.bind = bound(device, &self.layout, &self.map.0, &self.sampler, &self.things, &self.compare, &self.mirror.0, &self.clouds);
        }
        write(queue, &self.map.1, r.w as u32, r.h as u32, &texels);
        // a node is a texel's middle: the map reaches half a cell beyond them
        self.at = Some(([r.origin[0] - 0.5 * r.cell, r.origin[1] - 0.5 * r.cell], [r.w as f64 * r.cell, r.h as f64 * r.cell]));
        self.swept = Some(sun);
        true
    }

    /// Is what water mirrors made with this many trees standing? (None of them when their layer is off.)
    pub fn mirrored(&self, standing: usize) -> bool {
        self.mirrors == Some(standing)
    }

    /// Make it: the ground at a level that is always in memory, and the trees on it.
    pub fn put_mirror(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, r: &Relief, trees: &[sbmm_core::trees::Tree]) {
        let texels: Vec<u16> = r.mirror(trees).iter().flat_map(|m| [half(m[0]), half(m[1])]).collect();
        self.mirror = ground_map(device, r.w as u32, r.h as u32);
        write(queue, &self.mirror.1, r.w as u32, r.h as u32, &texels);
        self.mirror_at = Some(([r.origin[0] - 0.5 * r.cell, r.origin[1] - 0.5 * r.cell], [r.w as f64 * r.cell, r.h as f64 * r.cell]));
        self.mirrors = Some(trees.len());
        self.bind = bound(device, &self.layout, &self.map.0, &self.sampler, &self.things, &self.compare, &self.mirror.0, &self.clouds);
    }

    /// Where it lies, as `place` says of the map of the light.
    pub fn mirror_place(&self, origin: [f64; 2]) -> [f32; 4] {
        self.mirror_at.map_or([0.0; 4], |(o, s)| [(o[0] - origin[0]) as f32, (o[1] - origin[1]) as f32, (1.0 / s[0]) as f32, (1.0 / s[1]) as f32])
    }

    /// Where the map lies, for the frame's globals: its corner from `origin`, and one over its size.
    pub fn place(&self, origin: [f64; 2]) -> [f32; 4] {
        self.at.map_or([0.0; 4], |(o, s)| [(o[0] - origin[0]) as f32, (o[1] - origin[1]) as f32, (1.0 / s[0]) as f32, (1.0 / s[1]) as f32])
    }

    /// Is the depth map drawn for this piece of ground? If not it is about to be: answers the map to draw into.
    pub fn draw_for(&mut self, device: &wgpu::Device, fit: Fit) -> Option<&wgpu::TextureView> {
        if self.fit == Some(fit) {
            return None;
        }
        if self.fit.is_none() {
            self.things = depth_map(device, SIDE);
            self.bind = bound(device, &self.layout, &self.map.0, &self.sampler, &self.things, &self.compare, &self.mirror.0, &self.clouds);
        }
        self.fit = Some(fit);
        Some(&self.things)
    }
}

fn ground_map(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::TextureView, wgpu::Texture) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow of the ground"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    (t.create_view(&Default::default()), t)
}

fn write(queue: &wgpu::Queue, t: &wgpu::Texture, w: u32, h: u32, texels: &[u16]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        bytemuck::cast_slice(texels),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

fn depth_map(device: &wgpu::Device, side: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow of what stands"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// A picture of two numbers a pixel, and its smaller selves.
fn cloud_map(device: &wgpu::Device, queue: &wgpu::Queue, levels: &[Vec<u8>]) -> wgpu::TextureView {
    let side = 1u32 << (levels.len() - 1);
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("clouds"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (k, level) in levels.iter().enumerate() {
        let w = side >> k;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &t, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            level,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 2), rows_per_image: Some(w) },
            wgpu::Extent3d { width: w, height: w, depth_or_array_layers: 1 },
        );
    }
    t.create_view(&Default::default())
}

fn bound(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, map: &wgpu::TextureView, sampler: &wgpu::Sampler, things: &wgpu::TextureView, compare: &wgpu::Sampler, mirror: &wgpu::TextureView, clouds: &(wgpu::TextureView, wgpu::Sampler)) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("light"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(map) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(things) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(compare) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(mirror) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&clouds.0) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&clouds.1) },
        ],
    })
}

/// A pipeline that draws a thing's depth and nothing else, from the sun.
pub fn caster(device: &wgpu::Device, label: &str, shader: &wgpu::ShaderModule, globals: &wgpu::BindGroupLayout, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]) -> wgpu::RenderPipeline {
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(globals)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pl),
        vertex: wgpu::VertexState { module: shader, entry_point: Some("vs_sun"), compilation_options: Default::default(), buffers },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}
