//! sbmm-web — the engine as the browser sees it.
//!
//! One `Engine` owns one canvas (an `HTMLCanvasElement` or an `OffscreenCanvas`,
//! so it can live in a worker) and draws the scene with wgpu: WebGPU where the
//! browser has it, WebGL2 where it does not. The same shaders run on both.

use bytemuck::{Pod, Zeroable};
use sbmm_core::camera::Camera;
use sbmm_core::glam::{DVec3, Vec3};
use sbmm_core::height::{HeightPyramid, MinMaxTree};
use sbmm_core::lod::{self, LodConfig, Patch};
use wasm_bindgen::prelude::*;

const MAX_LEVELS: usize = 12;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [f32; 16],
    eye: [f32; 4],
    grid: [f32; 4],
    zq: [f32; 4],
    sun: [f32; 4],
    misc: [f32; 4],
    drape: [f32; 4],
    lvl: [[u32; 4]; MAX_LEVELS],
}

struct Terrain {
    pyramid: HeightPyramid,
    tree: MinMaxTree,
    bind: wgpu::BindGroup,
    lvl: [[u32; 4]; MAX_LEVELS],
    /// south-west corner and size of the draped image, world ft
    drape: Option<[f64; 4]>,
    heights: wgpu::Texture,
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
    globals: wgpu::Buffer,
    grid_vb: wgpu::Buffer,
    grid_ib: wgpu::Buffer,
    grid_indices: u32,
    instances: wgpu::Buffer,
    instance_cap: u64,
    sampler: wgpu::Sampler,
    blank: wgpu::TextureView,

    terrain: Option<Terrain>,
    camera: Camera,
    cfg: LodConfig,
    z_scale: f32,
    lod_tint: bool,
    sun: Vec3,
    stats: [f64; 8],
}

fn js_err<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}

#[wasm_bindgen]
impl Engine {
    /// Create an engine on a canvas. `force_gl` skips WebGPU even where it exists.
    pub async fn create(canvas: JsValue, width: u32, height: u32, force_gl: bool) -> Result<Engine, JsValue> {
        console_error_panic_hook::set_once();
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
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("sbmm"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
                ..Default::default()
            })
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

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("terrain"),
            source: wgpu::ShaderSource::Wgsl(include_str!("terrain.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![1 => Uint32x4],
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

        let cfg = LodConfig::default();
        let (grid_vb, grid_ib, grid_indices) = make_grid(&device, &queue, cfg.leaf / 2);
        let instance_cap = 4096u64;
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("patches"),
            size: instance_cap * 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ortho"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let blank_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("blank"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let blank = blank_tex.create_view(&Default::default());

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
            globals,
            grid_vb,
            grid_ib,
            grid_indices,
            instances,
            instance_cap,
            sampler,
            blank,
            terrain: None,
            camera: Camera {
                target: DVec3::ZERO,
                azimuth: 0.0,
                elevation: 0.7,
                range: 3000.0,
                fov_y: 0.96,
                aspect: width as f64 / height.max(1) as f64,
                viewport_h: height as f64,
            },
            cfg,
            z_scale: 1.0,
            lod_tint: false,
            sun: Vec3::new(0.0, -0.84, 0.54).normalize(),
            stats: [0.0; 8],
        })
    }

    pub fn backend(&self) -> String {
        format!("{} · {}", self.backend, self.adapter_name)
    }

    /// The ground: `w * h` quantised nodes, row 0 = SOUTH.
    #[allow(clippy::too_many_arguments)]
    pub fn set_heights(&mut self, x0: f64, y0: f64, cell: f64, zmin: f32, step: f32, w: u32, h: u32, data: &[u16]) -> Result<(), JsValue> {
        let t0 = now();
        let pyramid = HeightPyramid::build(x0, y0, cell, zmin, step, w, h, data.to_vec(), self.cfg.levels + 1);
        let tree = MinMaxTree::build(&pyramid, self.cfg.leaf, self.cfg.levels);

        // every level in one atlas: level 0 on the left, the rest stacked beside it
        let w1 = pyramid.levels.get(1).map(|l| l.w).unwrap_or(0);
        let (aw, ah) = (w + w1, h + 16);
        let max = self.device.limits().max_texture_dimension_2d;
        if aw > max || ah > max {
            return Err(JsValue::from_str(&format!("height atlas {aw}x{ah} exceeds this device's {max}")));
        }
        let heights = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("heights"),
            size: wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut lvl = [[0u32; 4]; MAX_LEVELS];
        let mut y = 0u32;
        for (k, l) in pyramid.levels.iter().enumerate().take(MAX_LEVELS) {
            let (ox, oy) = if k == 0 { (0, 0) } else { (w, y) };
            if k > 0 {
                y += l.h;
            }
            lvl[k] = [ox, oy, l.w, l.h];
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &heights, mip_level: 0, origin: wgpu::Origin3d { x: ox, y: oy, z: 0 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&l.data),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.w * 2), rows_per_image: Some(l.h) },
                wgpu::Extent3d { width: l.w, height: l.h, depth_or_array_layers: 1 },
            );
        }
        let bind = self.bind(&heights, &self.blank);
        let (zlo, zhi) = pyramid.range();
        self.camera.target = DVec3::new(x0 + w as f64 * cell * 0.5, y0 + h as f64 * cell * 0.5, ((zlo + zhi) * 0.5) as f64);
        self.terrain = Some(Terrain { pyramid, tree, bind, lvl, drape: None, heights });
        self.stats[6] = now() - t0;
        Ok(())
    }

    /// Drape a picture over the ground. `source` is an `ImageBitmap`.
    pub fn set_drape(&mut self, source: web_sys::ImageBitmap, x0: f64, y0: f64, w_ft: f64, h_ft: f64) -> Result<(), JsValue> {
        let (w, h) = (source.width(), source.height());
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("drape"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
                color_space: wgpu::PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let view = tex.create_view(&Default::default());
        if let Some(t) = self.terrain.as_mut() {
            t.drape = Some([x0, y0, w_ft, h_ft]);
        }
        let bind = self.terrain.as_ref().map(|t| self.bind(&t.heights, &view));
        if let (Some(t), Some(b)) = (self.terrain.as_mut(), bind) {
            t.bind = b;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_camera(&mut self, tx: f64, ty: f64, tz: f64, azimuth: f64, elevation: f64, range: f64) {
        self.camera.target = DVec3::new(tx, ty, tz);
        self.camera.azimuth = azimuth;
        self.camera.elevation = elevation;
        self.camera.range = range;
    }

    /// The orbit target, so a page can start from where the ground is.
    pub fn target(&self) -> Vec<f64> {
        vec![self.camera.target.x, self.camera.target.y, self.camera.target.z]
    }

    pub fn set_options(&mut self, pixel_error: f32, z_scale: f32, lod_tint: bool) {
        self.cfg.pixel_error = pixel_error;
        self.z_scale = z_scale;
        self.cfg.z_scale = z_scale;
        self.lod_tint = lod_tint;
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = make_depth(&self.device, self.config.width, self.config.height);
        self.camera.aspect = self.config.width as f64 / self.config.height as f64;
        self.camera.viewport_h = self.config.height as f64;
    }

    /// Draw one frame. Returns
    /// `[patches, triangles, select ms, frame cpu ms, visited, culled, build ms, range0]`.
    pub fn frame(&mut self) -> Result<Vec<f64>, JsValue> {
        let t0 = now();
        let Some(t) = self.terrain.as_ref() else {
            return Ok(self.stats.to_vec());
        };
        let origin = DVec3::new(t.pyramid.x0, t.pyramid.y0, 0.0);
        let mut cam = self.camera;
        cam.target.z *= self.z_scale as f64;
        let view = cam.view(origin);
        let sel = lod::select(&t.pyramid, &t.tree, &view, &self.cfg);
        let t1 = now();

        let n = sel.patches.len() as u64;
        if n > self.instance_cap {
            self.instance_cap = n.next_power_of_two();
            self.instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("patches"),
                size: self.instance_cap * 16,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice::<Patch, u8>(&sel.patches));

        let top = (self.cfg.levels - 1).min(t.tree.levels.len() as u32 - 1);
        let d = t.drape.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let g = Globals {
            view_proj: view.view_proj.to_cols_array(),
            eye: [view.eye_rel.x, view.eye_rel.y, view.eye_rel.z, sel.range0],
            grid: [(t.pyramid.x0 - origin.x) as f32, (t.pyramid.y0 - origin.y) as f32, t.pyramid.cell as f32, self.z_scale],
            zq: [t.pyramid.zmin - origin.z as f32, t.pyramid.step, self.cfg.morph_start, (self.cfg.leaf / 2) as f32],
            sun: [self.sun.x, self.sun.y, self.sun.z, 0.42],
            misc: [top as f32, if self.srgb_target { 0.0 } else { 1.0 }, self.lod_tint as u32 as f32, t.drape.is_some() as u32 as f32],
            drape: [(d[0] - origin.x) as f32, (d[1] - origin.y) as f32, (1.0 / d[2]) as f32, (1.0 / d[3]) as f32],
            lvl: t.lvl,
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                self.surface.configure(&self.device, &self.config);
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
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.035, g: 0.05, b: 0.065, a: 1.0 }), store: wgpu::StoreOp::Store },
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &t.bind, &[]);
            pass.set_vertex_buffer(0, self.grid_vb.slice(..));
            pass.set_vertex_buffer(1, self.instances.slice(..n * 16));
            pass.set_index_buffer(self.grid_ib.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..self.grid_indices, 0, 0..n as u32);
        }
        self.queue.submit([enc.finish()]);
        self.queue.present(frame);

        let q = (self.cfg.leaf / 2) as f64;
        self.stats = [n as f64, n as f64 * q * q * 2.0, t1 - t0, now() - t0, sel.visited as f64, sel.culled as f64, self.stats[6], sel.range0 as f64];
        Ok(self.stats.to_vec())
    }
}

#[wasm_bindgen]
impl Engine {
    /// Resolves when the GPU has finished the work submitted so far — the honest
    /// end of a frame, for measuring.
    pub fn gpu_idle(&self) -> js_sys::Promise {
        let queue = self.queue.clone();
        js_sys::Promise::new(&mut move |resolve, _reject| {
            queue.on_submitted_work_done(move || {
                let _ = resolve.call0(&JsValue::NULL);
            });
        })
    }
}

impl Engine {
    fn bind(&self, heights: &wgpu::Texture, ortho: &wgpu::TextureView) -> wgpu::BindGroup {
        let hv = heights.create_view(&Default::default());
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&hv) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(ortho) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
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

/// The one mesh: `q * q` quads, vertices at integer grid positions.
fn make_grid(device: &wgpu::Device, queue: &wgpu::Queue, q: u32) -> (wgpu::Buffer, wgpu::Buffer, u32) {
    let n = q + 1;
    let mut v: Vec<f32> = Vec::with_capacity((n * n * 2) as usize);
    for j in 0..n {
        for i in 0..n {
            v.push(i as f32);
            v.push(j as f32);
        }
    }
    let mut ix: Vec<u16> = Vec::with_capacity((q * q * 6) as usize);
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
