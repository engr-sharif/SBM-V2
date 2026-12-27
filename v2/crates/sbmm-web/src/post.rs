//! The last pass (`post.wgsl`): the scene is drawn to a picture of its own, its
//! silhouettes are smoothed on the way to the glass, and a view at rest is
//! drawn again a few times, each shifted by part of a pixel, and averaged. A
//! view that moves keeps what its last pictures had of the same places.

use bytemuck::{Pod, Zeroable};

/// The average is kept in light, with room for it: a sum of display values in eight bits drifts.
const AVERAGE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 4],
    how: [f32; 4],
    kept: [f32; 4],
    back: [f32; 16],
    off: [f32; 4],
}

/// How many pictures of a view at rest there are before nothing is seen of what it looked like as it came to rest.
const YOUNG: u32 = 8;

/// How much of what following takes off an edge is given back to it on the glass.
const CRISP: f32 = 0.9;

/// How the scene's alpha is left by what is drawn over the ground without being on it: a pipe seen through the ground, a
/// symbol standing over its point, a fence's wire. The colour goes over what is there as any layer's does; the alpha
/// under it goes down by as much of the pixel as it took, and says there that the ground's distance is not this thing's
/// (`follow` in post.wgsl: found again by that distance it is looked for where it never was, and pales as the view moves).
pub const APART: wgpu::BlendComponent = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };

/// A picture of a movement, or of a view something blows about in: how it is laid over the ones before it.
pub struct Follow {
    /// From this picture's glass to the last one's (`back` in post.wgsl).
    pub back: [f32; 16],
    /// How far it was shifted, as a share of the glass, x right and y down.
    pub off: [f32; 2],
    /// The share it has in what is shown.
    pub share: f32,
}

/// The pictures a view of one size needs.
struct Pictures {
    scene: wgpu::TextureView,
    /// What was, and what is being made of it: they take turns, and the third is what the view looked like as it came
    /// to rest. None where the adapter cannot draw to such a picture (a view at rest is then the one it came to rest as).
    average: Option<[wgpu::TextureView; 3]>,
    /// Reading the scene, `before` one of those and `held` another: `[before * 3 + held]`.
    binds: Vec<wgpu::BindGroup>,
    size: [u32; 2],
}

pub struct Post {
    layout: wgpu::BindGroupLayout,
    finish: wgpu::RenderPipeline,
    gather: Option<wgpu::RenderPipeline>,
    follow: Option<wgpu::RenderPipeline>,
    show: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// Stands for the average where there is none.
    nothing: wgpu::TextureView,
    pictures: Option<Pictures>,
    format: wgpu::TextureFormat,
    /// Which of the three holds the last picture made, if one does; and which what the view looked like as it came to rest.
    last: Option<usize>,
    held: Option<usize>,
    /// The last picture was one of a movement.
    followed: bool,
}

impl Post {
    pub fn new(device: &wgpu::Device, adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> Post {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("post"), source: wgpu::ShaderSource::Wgsl(include_str!("post.wgsl").into()) });
        let tex = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex(1, true),
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                tex(3, false),
                tex(4, true),
                tex(5, false),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("post"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let make = |label, entry, target| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: target, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let can = adapter.get_texture_format_features(AVERAGE).allowed_usages.contains(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        Post {
            finish: make("finish", "finish", format),
            gather: can.then(|| make("gather", "gather", AVERAGE)),
            follow: can.then(|| make("follow", "follow", AVERAGE)),
            show: make("show", "show", format),
            layout,
            uniform: device.create_buffer(&wgpu::BufferDescriptor { label: Some("post"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor { label: Some("post"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
            nothing: picture(device, "nothing", 1, 1, wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::TEXTURE_BINDING),
            pictures: None,
            format,
            last: None,
            held: None,
            followed: false,
        }
    }

    /// Whether a view at rest can be gathered here at all.
    pub fn can_gather(&self) -> bool {
        self.gather.is_some()
    }

    /// The view is this many pixels now, and `depth` is what it writes its distances to.
    pub fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32, depth: &wgpu::TextureView) {
        let both = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let scene = picture(device, "scene", w, h, self.format, both);
        let average = self.gather.as_ref().map(|_| [(); 3].map(|_| picture(device, "average", w, h, AVERAGE, both)));
        let bind = |before: &wgpu::TextureView, held: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("post"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&scene) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(before) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(held) },
                ],
            })
        };
        let binds = match average.as_ref() {
            Some(a) => a.iter().flat_map(|x| a.iter().map(move |y| (x, y))).map(|(x, y)| bind(x, y)).collect(),
            None => vec![bind(&self.nothing, &self.nothing)],
        };
        self.pictures = Some(Pictures { scene, average, binds, size: [w, h] });
        (self.last, self.held, self.followed) = (None, None, false);
    }

    /// What the scene is drawn to.
    pub fn scene(&self) -> &wgpu::TextureView {
        &self.pictures.as_ref().expect("a view with a size").scene
    }

    /// The scene is drawn: put it on the glass. `sample` is which of a view at rest it is
    /// (1 = the first), 0 for a view that is moving, which `follow` may say how to lay over what
    /// was; `part` how much of the picture was drawn, each way; `raw` whether the glass takes
    /// display values as they are.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, glass: &wgpu::TextureView, sample: u32, part: f32, raw: bool, follow: Option<Follow>) {
        let p = self.pictures.as_ref().expect("a view with a size");
        // the first few of a view at rest have their edges smoothed as a moving view's are, so that
        // coming to rest is not seen; after that the samples themselves smooth them, and better
        let mut u = Uniform {
            size: [p.size[0] as f32, p.size[1] as f32, part, part],
            how: [1.0 / sample.max(1) as f32, (sample < 5) as u32 as f32, raw as u32 as f32, 1.0],
            kept: [0.0; 4],
            back: [0.0; 16],
            off: [0.0; 4],
        };
        let mut pass = |label, target: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, bind: &wgpu::BindGroup| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        };
        match (p.average.as_ref(), self.gather.as_ref(), self.follow.as_ref(), follow) {
            (Some(av), _, Some(along), Some(f)) if sample == 0 => {
                let from = self.last.unwrap_or(0);
                let to = (from + 1) % 3;
                (u.back, u.off) = (f.back, [f.off[0], f.off[1], 0.0, 0.0]);
                u.kept = [1.0, CRISP, f.share, self.last.is_some() as u32 as f32];
                pass("follow", &av[to], along, &p.binds[from * 3 + from]);
                pass("show", glass, &self.show, &p.binds[to * 3 + to]);
                (self.last, self.held, self.followed) = (Some(to), None, true);
            }
            (Some(av), Some(gather), _, _) if sample > 0 => {
                if sample == 1 {
                    // (only a view that comes to rest goes over into its average by degrees: one that something was changed on is at once what it is)
                    self.held = self.last.filter(|_| self.followed);
                }
                let from = self.last.unwrap_or(0);
                let to = (0..3).find(|k| Some(*k) != self.held && (*k != from || sample == 1)).unwrap();
                let share = if self.held.is_some() { 1.0 - (sample as f32 / YOUNG as f32).min(1.0) } else { 0.0 };
                u.kept = [share, CRISP, 0.0, 0.0];
                let from = if from == to { self.held.unwrap_or((to + 1) % 3) } else { from };
                pass("gather", &av[to], gather, &p.binds[from * 3 + from]);
                pass("show", glass, &self.show, &p.binds[to * 3 + self.held.unwrap_or(from)]);
                (self.last, self.followed) = (Some(to), false);
            }
            _ => {
                pass("finish", glass, &self.finish, &p.binds[0]);
                (self.last, self.held, self.followed) = (None, None, false);
            }
        }
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
    }
}

fn picture(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}
