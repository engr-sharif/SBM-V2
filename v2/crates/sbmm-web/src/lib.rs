//! sbmm-web — the engine as the browser sees it.
//!
//! One `Engine` owns one canvas (an `HTMLCanvasElement` or an `OffscreenCanvas`,
//! so it can live in a worker) and draws the scene with wgpu: WebGPU where the
//! browser has it, WebGL2 where it does not. The same shaders run on both.

use bytemuck::{Pod, Zeroable};
use sbmm_core::camera::Camera;
use sbmm_core::glam::{DVec2, DVec3, Vec3};
use sbmm_core::rig::{Pose, Rig, Surface};
use sbmm_core::terrain::Scaled;
use sbmm_core::pack::{self, HeightTile, Manifest, NODES};
use sbmm_core::pages::ImagePager;
use sbmm_core::terrain::{Ground, LodConfig, Patch, TileId, TileIndex, PATCH_QUADS};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Layers of the two array textures: how many tiles are resident at once.
const HEIGHT_LAYERS: u32 = 224;
const IMAGE_LAYERS: u32 = 256;
/// The boot bundle carries every tile at or above this level; they are never evicted.
const PIN_Z: i32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [f32; 16],
    eye: [f32; 4],
    hq: [f32; 4],
    sun: [f32; 4],
    sun0: [f32; 4],
    misc: [f32; 4],
    img: [f32; 4],
    cam_r: [f32; 4],
    cam_u: [f32; 4],
    cam_f: [f32; 4],
    fog: [f32; 4],
}

/// Before any ground has arrived.
struct NoGround;
impl Surface for NoGround {
    fn height(&self, _: f64, _: f64) -> Option<f64> {
        None
    }
}

/// The streamed ground and its picture.
struct World {
    origin: DVec3,
    ground: Ground,
    pager: ImagePager,
    heights: wgpu::Texture,
    images: wgpu::Texture,
    table: wgpu::Texture,
    bind: wgpu::BindGroup,
    /// chunk key -> file name
    names: HashMap<String, String>,
    /// what the last frame asked for, most wanted first: `"<key> <name>"`
    wanted: Vec<String>,
}

#[wasm_bindgen]
pub struct Engine {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    backend: String,
    adapter_name: String,
    srgb_target: bool,

    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sky: wgpu::RenderPipeline,
    sky_bind: wgpu::BindGroup,
    globals: wgpu::Buffer,
    grid_vb: wgpu::Buffer,
    grid_ib: wgpu::Buffer,
    grid_indices: u32,
    instances: wgpu::Buffer,
    instance_cap: u64,
    sampler: wgpu::Sampler,

    world: Option<World>,
    rig: Rig,
    /// Where "the whole site" is: the middle of the survey and the range that fits it.
    home: Option<(DVec3, f64)>,
    moving: bool,
    /// Drawing-buffer pixels per pointer pixel.
    scale: f64,
    /// When the last frame was drawn, milliseconds on the caller's clock.
    last: f64,
    /// Something changed that a frame has not shown yet.
    dirty: bool,
    cfg: LodConfig,
    lod_tint: bool,
    imagery: bool,
    /// Longest-to-shortest footprint the photograph is filtered over: 1 = off.
    aniso: f32,
    /// towards the sun now, and in the photograph
    sun: Vec3,
    sun0: Vec3,
    stats: [f64; 12],
}

fn js_err<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Unit vector towards a sun at a compass azimuth and an elevation, degrees.
fn sun_dir(az: f32, el: f32) -> Vec3 {
    let (a, e) = (az.to_radians(), el.to_radians());
    Vec3::new(a.sin() * e.cos(), a.cos() * e.cos(), e.sin())
}

#[wasm_bindgen]
impl Engine {
    /// Create an engine on a canvas of `css_w` x `css_h` pointer pixels drawn at
    /// `scale` buffer pixels each. `force_gl` skips WebGPU even where it exists.
    pub async fn create(canvas: JsValue, css_w: f64, css_h: f64, scale: f64, force_gl: bool) -> Result<Engine, JsValue> {
        console_error_panic_hook::set_once();
        let (width, height) = ((css_w * scale).round() as u32, (css_h * scale).round() as u32);
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = if force_gl { wgpu::Backends::GL } else { wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL };
        let instance = wgpu::util::new_instance_with_webgpu_detection(desc).await;

        let target = if let Some(c) = canvas.dyn_ref::<web_sys::OffscreenCanvas>() {
            wgpu::SurfaceTarget::OffscreenCanvas(c.clone())
        } else if let Some(c) = canvas.dyn_ref::<web_sys::HtmlCanvasElement>() {
            wgpu::SurfaceTarget::Canvas(c.clone())
        } else {
            return Err(JsValue::from_str("not a canvas"));
        };
        let surface = instance.create_surface(target).map_err(js_err)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(js_err)?;
        let info = adapter.get_info();
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor { label: Some("sbmm"), required_features: wgpu::Features::empty(), required_limits: limits, ..Default::default() })
            .await
            .map_err(js_err)?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: Default::default(),
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let depth = make_depth(&device, config.width, config.height);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("terrain"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("terrain.wgsl")).into()) });
        let tex = |binding, sample_type, view_dimension, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex(1, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2Array, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex(2, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2Array, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                tex(4, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("terrain"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Patch>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![1 => Float32x2, 2 => Uint32x4],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual), // reverse-Z
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("sky"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("sky.wgsl")).into()) });
        let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sky"), bind_group_layouts: &[Some(&sky_layout)], immediate_size: 0 });
        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&sky_pl),
            vertex: wgpu::VertexState { module: &sky_shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            // drawn after the ground, only where the depth is still the far plane
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sky_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &sky_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let (grid_vb, grid_ib, grid_indices) = make_grid(&device, &queue, PATCH_QUADS);
        let instance_cap = 4096u64;
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("patches"),
            size: instance_cap * std::mem::size_of::<Patch>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        Ok(Engine {
            surface,
            device,
            queue,
            srgb_target: format.is_srgb(),
            config,
            depth,
            backend: format!("{:?}", info.backend),
            adapter_name: info.name.clone(),
            pipeline,
            layout,
            sky,
            sky_bind,
            globals,
            grid_vb,
            grid_ib,
            grid_indices,
            instances,
            instance_cap,
            sampler,
            world: None,
            rig: {
                let cam = Camera { target: DVec3::ZERO, azimuth: 0.0, elevation: std::f64::consts::FRAC_PI_2, range: 9000.0, aspect: css_w / css_h.max(1.0), viewport_h: css_h * scale };
                Rig::new(cam, DVec2::new(css_w, css_h))
            },
            home: None,
            moving: false,
            scale,
            last: -1.0,
            dirty: true,
            cfg: LodConfig::default(),
            lod_tint: false,
            imagery: true,
            aniso: 1.0,
            // the photograph was taken at a late-January midday: sun due south, 33 degrees up
            sun: sun_dir(180.0, 33.0),
            sun0: sun_dir(180.0, 33.0),
            stats: [0.0; 12],
        })
    }

    pub fn backend(&self) -> String {
        format!("{} · {}", self.backend, self.adapter_name)
    }

    /// The chunks of a bundle, as `[key, bytes, key, bytes, ...]`.
    pub fn bundle_entries(bytes: &[u8]) -> Result<js_sys::Array, JsValue> {
        let out = js_sys::Array::new();
        for (k, v) in pack::read_bundle(bytes).map_err(js_err)? {
            out.push(&JsValue::from_str(k));
            out.push(&js_sys::Uint8Array::from(v));
        }
        Ok(out)
    }

    /// The pack's manifest: what exists. Creates the GPU side of the world.
    pub fn set_manifest(&mut self, json: &str) -> Result<(), JsValue> {
        let m = Manifest::from_json(json).map_err(js_err)?;
        let hi = TileIndex::from_manifest(&m, "h").ok_or_else(|| JsValue::from_str("the pack has no height layer"))?;
        let ii = TileIndex::from_manifest(&m, "ortho").ok_or_else(|| JsValue::from_str("the pack has no ortho layer"))?;
        let mut names = HashMap::new();
        for (name, layer) in &m.layers {
            for (&z, lv) in &layer.levels {
                for t in &lv.tiles {
                    names.insert(pack::tile_key(name, z, t.0, t.1), t.3.clone());
                }
            }
        }
        let array = |label, format, side, layers, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let max = self.device.limits().max_texture_array_layers;
        let heights = array("heights", wgpu::TextureFormat::R16Uint, NODES, HEIGHT_LAYERS.min(max), wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let images = array(
            "images",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            pack::TILE,
            IMAGE_LAYERS.min(max),
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let pager = ImagePager::new(ii, IMAGE_LAYERS.min(max), PIN_Z);
        let side = pager.table_side();
        let levels = (pager.index.z_hi - pager.index.z_lo + 1) as u32;
        let table = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("page table"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = |t: &wgpu::Texture, d| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(d), ..Default::default() });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view(&heights, wgpu::TextureViewDimension::D2Array)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view(&images, wgpu::TextureViewDimension::D2Array)) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&view(&table, wgpu::TextureViewDimension::D2)) },
            ],
        });
        let origin = DVec3::new(m.origin[0], m.origin[1], 0.0);
        if let Some(e) = m.extent {
            // open on the whole survey, in plan
            self.rig.bounds = e;
            let fit = ((e[3] - e[1]) / 2.0).max((e[2] - e[0]) / 2.0 / self.rig.cam.aspect) / (sbmm_core::camera::FOV_OPEN * 0.5).tan();
            self.rig.cam.target = DVec3::new((e[0] + e[2]) * 0.5, (e[1] + e[3]) * 0.5, 0.0);
            self.rig.cam.range = fit * 1.04;
            self.home = Some((self.rig.cam.target, self.rig.cam.range));
        }
        self.dirty = true;
        let ground = Ground::new(hi, HEIGHT_LAYERS.min(max), PIN_Z);
        self.world = Some(World { origin, ground, pager, heights, images, table, bind, names, wanted: Vec::new() });
        Ok(())
    }

    /// A height chunk has arrived. False when there is no room for it this frame.
    pub fn put_height(&mut self, bytes: &[u8]) -> Result<bool, JsValue> {
        let Some(w) = self.world.as_mut() else { return Ok(false) };
        let t = HeightTile::from_bytes(bytes).map_err(js_err)?;
        let Some(layer) = w.ground.insert(&t) else { return Ok(false) };
        self.dirty = true;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &w.heights, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&t.data),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(NODES * 2), rows_per_image: Some(NODES) },
            wgpu::Extent3d { width: NODES, height: NODES, depth_or_array_layers: 1 },
        );
        Ok(true)
    }

    /// An image chunk has arrived, already decoded by the browser.
    pub fn put_image(&mut self, z: i32, x: u32, y: u32, source: web_sys::ImageBitmap) -> bool {
        let Some(w) = self.world.as_mut() else { return false };
        let Some(layer) = w.pager.insert(TileId { z, x, y }) else { return false };
        self.dirty = true;
        self.queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo {
                texture: &w.images,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            wgpu::Extent3d { width: pack::TILE, height: pack::TILE, depth_or_array_layers: 1 },
        );
        true
    }

    /// What the last frame asked for, most wanted first: `"<key> <file name>"`.
    pub fn wanted(&self) -> Vec<String> {
        self.world.as_ref().map(|w| w.wanted.clone()).unwrap_or_default()
    }

    // ---- the camera -------------------------------------------------------

    fn with_ground<R>(&mut self, f: impl FnOnce(&mut Rig, &dyn Surface) -> R) -> R {
        self.dirty = true;
        match self.world.as_ref() {
            Some(w) => f(&mut self.rig, &Scaled(&w.ground, self.cfg.z_scale)),
            None => f(&mut self.rig, &NoGround),
        }
    }

    /// A pointer gesture, in pointer pixels and milliseconds on the event's own clock.
    /// `kind`: 0 grab the ground, 1 drag it, 2 let go, 3 begin an orbit, 4 orbit.
    pub fn pointer(&mut self, kind: u32, x: f64, y: f64, t_ms: f64) {
        let (p, t) = (DVec2::new(x, y), t_ms / 1000.0);
        self.with_ground(|rig, s| match kind {
            0 => rig.grab(p, t, s),
            1 => rig.drag(p, t),
            2 => rig.release(t),
            3 => rig.orbit_begin(p, t, s),
            4 => rig.orbit_drag(p, t),
            _ => {}
        });
    }

    /// Zoom about a pixel: the range is multiplied by `exp(amount)`, eased.
    pub fn zoom(&mut self, x: f64, y: f64, amount: f64) {
        self.with_ground(|rig, s| rig.zoom(DVec2::new(x, y), amount, s));
    }

    /// Two fingers: `begin` when they land, then their midpoint, spread and angle as they move.
    pub fn pinch(&mut self, begin: bool, x: f64, y: f64, spread: f64, angle: f64) {
        self.with_ground(|rig, s| if begin { rig.pinch_begin(DVec2::new(x, y), spread, angle, s) } else { rig.pinch_move(DVec2::new(x, y), spread, angle) });
    }

    /// Fly to a pose. Any part given as NaN stays as it is; angles in degrees;
    /// `seconds` NaN lets the rig choose, 0 is at once.
    pub fn fly(&mut self, x: f64, y: f64, azimuth: f64, elevation: f64, range: f64, seconds: f64) {
        let some = |v: f64| (!v.is_nan()).then_some(v);
        let target = (!x.is_nan() && !y.is_nan()).then(|| DVec3::new(x, y, self.rig.cam.target.z));
        let pose = Pose { target, azimuth: some(azimuth).map(f64::to_radians), elevation: some(elevation).map(f64::to_radians), range: some(range) };
        self.rig.fly_to(pose, some(seconds));
        self.dirty = true;
    }

    /// Fly to the whole site, in plan, north up.
    pub fn home(&mut self) {
        if let Some((t, r)) = self.home {
            self.rig.fly_to(Pose { target: Some(t), azimuth: Some(0.0), elevation: Some(std::f64::consts::FRAC_PI_2), range: Some(r) }, None);
            self.dirty = true;
        }
    }

    /// Straight down with north up, or back to a tilted view.
    pub fn set_plan(&mut self, plan: bool) {
        self.rig.set_plan(plan);
        self.dirty = true;
    }

    /// `[x, y, z, azimuth deg, elevation deg, range, feet per pointer pixel at the target]`.
    pub fn camera(&self) -> Vec<f64> {
        let c = &self.rig.cam;
        vec![c.target.x, c.target.y, c.target.z / self.cfg.z_scale as f64, c.azimuth.to_degrees().rem_euclid(360.0), c.elevation.to_degrees(), c.range, c.ft_per_px() * self.scale]
    }

    /// The ground under a pixel: `[x, y, elevation]`, or empty over the sky.
    pub fn pick(&self, x: f64, y: f64) -> Vec<f64> {
        let Some(w) = self.world.as_ref() else { return Vec::new() };
        let s = Scaled(&w.ground, self.cfg.z_scale);
        let (o, d) = self.rig.cam.ray(DVec2::new(x, y), self.rig.size());
        match s.raycast(o, d) {
            Some(p) => vec![p.x, p.y, p.z / self.cfg.z_scale as f64],
            None => Vec::new(),
        }
    }

    pub fn set_options(&mut self, pixel_error: f32, z_scale: f32, lod_tint: bool, imagery: bool) {
        self.cfg.pixel_error = pixel_error;
        self.cfg.z_scale = z_scale;
        self.lod_tint = lod_tint;
        self.imagery = imagery;
        self.dirty = true;
    }

    /// Anisotropic filtering of the photograph, 1 (off) to 8. Nearly free on a
    /// GPU; on a software renderer it costs more than the rest of the frame.
    pub fn set_anisotropy(&mut self, ratio: f32) {
        self.aniso = ratio.clamp(1.0, 8.0);
        self.dirty = true;
    }

    /// Where the sun is, compass azimuth and elevation in degrees.
    pub fn set_sun(&mut self, azimuth: f32, elevation: f32) {
        self.sun = sun_dir(azimuth, elevation.clamp(4.0, 90.0));
        self.dirty = true;
    }

    pub fn resize(&mut self, css_w: f64, css_h: f64, scale: f64) {
        self.scale = scale;
        self.config.width = ((css_w * scale).round() as u32).max(1);
        self.config.height = ((css_h * scale).round() as u32).max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = make_depth(&self.device, self.config.width, self.config.height);
        self.rig.resize(DVec2::new(css_w, css_h), scale);
        self.dirty = true;
    }

    /// Advance to `t_ms` and draw if anything changed. Returns `[patches,
    /// triangles, select ms, frame cpu ms, visited, culled, height tiles
    /// resident, image tiles resident, wanted, range0, moving, drew]`. An idle
    /// engine (`moving` 0, nothing new) draws nothing and costs nothing.
    pub fn frame(&mut self, t_ms: f64) -> Result<Vec<f64>, JsValue> {
        let t0 = now();
        // a frame after a rest is the first of a movement, not one that took the whole rest
        let dt = if self.last < 0.0 { 0.0 } else if self.moving { (t_ms - self.last) / 1000.0 } else { ((t_ms - self.last) / 1000.0).min(1.0 / 60.0) };
        self.last = t_ms;
        let moving = match self.world.as_ref() {
            Some(w) => self.rig.update(dt, &Scaled(&w.ground, self.cfg.z_scale)),
            None => self.rig.update(dt, &NoGround),
        };
        self.moving = moving;
        self.stats[10] = moving as u32 as f64;
        self.stats[11] = 0.0;
        if !moving && !self.dirty {
            return Ok(self.stats.to_vec());
        }
        self.dirty = false;

        let origin = self.world.as_ref().map(|w| w.origin).unwrap_or(self.rig.cam.target);
        let view = self.rig.cam.view(origin);
        let mut g = Globals {
            view_proj: view.view_proj.to_cols_array(),
            eye: [view.eye_rel.x, view.eye_rel.y, view.eye_rel.z, 0.0],
            hq: [0.0, 0.02, self.cfg.morph_start, self.cfg.z_scale],
            sun: [self.sun.x, self.sun.y, self.sun.z, 0.38],
            sun0: [self.sun0.x, self.sun0.y, self.sun0.z, 1.0],
            misc: [0.0, if self.srgb_target { 0.0 } else { 1.0 }, self.lod_tint as u32 as f32, self.imagery as u32 as f32],
            img: [0.0, 1.0, 1.0, self.aniso],
            cam_r: (view.basis[0] * (view.tan_half * self.rig.cam.aspect)).as_vec3().extend(0.0).to_array(),
            cam_u: (view.basis[1] * view.tan_half).as_vec3().extend(0.0).to_array(),
            cam_f: view.basis[2].as_vec3().extend(view.distance as f32).to_array(),
            fog: [1.0 / 70_000.0, 0.0, 0.0, 0.0],
        };

        let mut n = 0u64;
        let stride = std::mem::size_of::<Patch>() as u64;
        let mut t1 = t0;
        if let Some(w) = self.world.as_mut() {
            let sel = w.ground.select(&view, &self.cfg);
            let images = w.pager.want(&sel, view.px_per_rad);
            w.wanted.clear();
            for (name, list) in [("h", &sel.wanted), ("ortho", &images)] {
                for id in list.iter() {
                    let key = pack::tile_key(name, id.z, id.x, id.y);
                    if let Some(file) = w.names.get(&key) {
                        w.wanted.push(format!("{key} {file}"));
                    }
                }
            }
            if w.pager.dirty {
                w.pager.dirty = false;
                let side = w.pager.table_side();
                for (k, level) in w.pager.table().iter().enumerate() {
                    let s = side >> k;
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: &w.table, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                        bytemuck::cast_slice(level),
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * 4), rows_per_image: Some(s) },
                        wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 },
                    );
                }
            }
            t1 = now();

            n = sel.patches.len() as u64;
            if n > self.instance_cap {
                self.instance_cap = n.next_power_of_two();
                self.instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("patches"),
                    size: self.instance_cap * stride,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            self.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice::<Patch, u8>(&sel.patches));

            let gi = &w.ground.index;
            let pi = &w.pager.index;
            g.eye[3] = sel.range0;
            g.hq = [gi.zmin, gi.step, self.cfg.morph_start, self.cfg.z_scale];
            g.misc[0] = gi.z_hi as f32;
            g.img = [pi.z_lo as f32, (pi.z_hi - pi.z_lo + 1) as f32, w.pager.table_side() as f32, self.aniso];
            self.stats[4] = sel.visited as f64;
            self.stats[5] = sel.culled as f64;
            self.stats[6] = w.ground.resident() as f64;
            self.stats[7] = w.pager.resident() as f64;
            self.stats[8] = w.wanted.len() as f64;
            self.stats[9] = sel.range0 as f64;
        }
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.surface.configure(&self.device, &self.config);
                self.dirty = true;
                return Ok(self.stats.to_vec());
            }
        };
        let color = frame.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(w), true) = (self.world.as_ref(), n > 0) {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &w.bind, &[]);
                pass.set_vertex_buffer(0, self.grid_vb.slice(..));
                pass.set_vertex_buffer(1, self.instances.slice(..n * stride));
                pass.set_index_buffer(self.grid_ib.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..self.grid_indices, 0, 0..n as u32);
            }
            pass.set_pipeline(&self.sky);
            pass.set_bind_group(0, &self.sky_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        self.queue.present(frame);

        self.stats[0] = n as f64;
        self.stats[1] = n as f64 * self.grid_indices as f64 / 3.0;
        self.stats[2] = t1 - t0;
        self.stats[3] = now() - t0;
        self.stats[11] = 1.0;
        Ok(self.stats.to_vec())
    }

    /// Resolves when the GPU has finished the work submitted so far.
    pub fn gpu_idle(&self) -> js_sys::Promise {
        let queue = self.queue.clone();
        js_sys::Promise::new(&mut move |resolve, _reject| {
            queue.on_submitted_work_done(move || {
                let _ = resolve.call0(&JsValue::NULL);
            });
        })
    }
}

fn make_depth(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The one mesh: `q * q` quads with vertices at integer grid positions, and a
/// skirt — every edge vertex again, flagged, to be hung below the edge.
fn make_grid(device: &wgpu::Device, queue: &wgpu::Queue, q: u32) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let n = q + 1;
    let mut v: Vec<f32> = Vec::with_capacity(((n * n + 4 * n) * 3) as usize);
    for j in 0..n {
        for i in 0..n {
            v.extend_from_slice(&[i as f32, j as f32, 0.0]);
        }
    }
    let mut ix: Vec<u16> = Vec::with_capacity((q * q * 6 + 4 * q * 6) as usize);
    for j in 0..q {
        for i in 0..q {
            let a = (j * n + i) as u16;
            let b = a + 1;
            let c = a + n as u16;
            let d = c + 1;
            // split along the diagonal that keeps the morph symmetric
            if (i + j) % 2 == 0 {
                ix.extend_from_slice(&[a, b, d, a, d, c]);
            } else {
                ix.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
    }
    // the four edges: south, north, west, east
    let edges: [Box<dyn Fn(u32) -> (u32, u32)>; 4] = [Box::new(|k| (k, 0)), Box::new(move |k| (k, q)), Box::new(|k| (0, k)), Box::new(move |k| (q, k))];
    for edge in edges.iter() {
        let base = (v.len() / 3) as u16;
        for k in 0..n {
            let (i, j) = edge(k);
            v.extend_from_slice(&[i as f32, j as f32, 1.0]);
        }
        for k in 0..q {
            let (i0, j0) = edge(k);
            let (i1, j1) = edge(k + 1);
            let (a, b) = ((j0 * n + i0) as u16, (j1 * n + i1) as u16);
            let (sa, sb) = (base + k as u16, base + k as u16 + 1);
            ix.extend_from_slice(&[a, b, sb, a, sb, sa]);
        }
    }
    let vb = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("grid vb"),
        size: (v.len() * 4) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&vb, 0, bytemuck::cast_slice(&v));
    let ib = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("grid ib"),
        size: (ix.len() * 2) as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&ib, 0, bytemuck::cast_slice(&ix));
    (vb, ib, ix.len() as u32)
}

fn now() -> f64 {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))
        .ok()
        .and_then(|p| p.dyn_into::<web_sys::Performance>().ok())
        .map(|p| p.now())
        .unwrap_or(0.0)
}
