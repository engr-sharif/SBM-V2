//! Earlier photographs on the ground (`past.wgsl`): the store their tiles are kept in on the
//! graphics card, and which two are on the view.
//!
//! None of it is made until a year is asked for: until then the shader is bound to a store
//! and a table of one pixel each, and reads neither.

use bytemuck::{Pod, Zeroable};
use sbmm_core::pack::Manifest;
use sbmm_core::past::{Album, PX};
use sbmm_core::terrain::{Selection, TileId};

/// How many tiles are kept: two years over a view of a large screen, and the ones on the way there and back.
const LAYERS: u32 = 70;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    how: [f32; 4],
    lay: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
}

/// What is on the view: two pictures (`None`: the survey's own), and how they share it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Shown {
    pub a: Option<usize>,
    pub b: Option<usize>,
    /// The second one's share, 0 to 1, where there is no line.
    pub share: f32,
    /// The line down the view, 0 to 1 across it: `a` on its left, `b` on its right.
    pub line: Option<f32>,
}

impl Shown {
    fn years(&self) -> Vec<usize> {
        let mut v: Vec<usize> = [self.a.filter(|_| self.line.is_some() || self.share < 1.0), self.b.filter(|_| self.line.is_some() || self.share > 0.0)].into_iter().flatten().collect();
        v.dedup();
        v
    }
    /// Is anything but the survey's own photograph on the view?
    pub fn any(&self) -> bool {
        !self.years().is_empty()
    }
}

pub struct Past {
    pub layout: wgpu::BindGroupLayout,
    pub bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    pub album: Option<Album>,
    store: Option<(wgpu::Texture, wgpu::Texture)>,
    /// What was asked for, and what is on the view: the last asked for whose pictures were here.
    asked: Shown,
    pub shown: Shown,
}

impl Past {
    pub fn new(device: &wgpu::Device, sampler: &wgpu::Sampler) -> Past {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let tex = |sample_type, view_dimension| wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("past"),
            entries: &[
                entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
                entry(1, tex(wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2Array)),
                entry(2, tex(wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2)),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("past"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // (two layers of nothing: WebGL2 makes a picture of one layer a thing of another kind, which cannot be bound here)
        let (pictures, table) = (pictures(device, 1, 2), table(device, 1, 1));
        let bind = bind(device, &layout, &uniform, sampler, &pictures, &table);
        Past { layout, bind, uniform, sampler: sampler.clone(), album: None, store: None, asked: Shown::default(), shown: Shown::default() }
    }

    pub fn set_manifest(&mut self, m: &Manifest, max_layers: u32) {
        self.album = Album::from_manifest(m, crate::array_layers(LAYERS, max_layers));
        self.store = None;
        self.asked = Shown::default();
        self.shown = Shown::default();
    }

    /// Ask for two pictures by their names in the pack (`""`: the survey's own). False for a name it has not.
    pub fn ask(&mut self, a: &str, b: &str, share: f32, line: Option<f32>) -> bool {
        let find = |n: &str| if n.is_empty() { Some(None) } else { self.album.as_ref().and_then(|al| al.find(n)).map(Some) };
        let (Some(a), Some(b)) = (find(a), find(b)) else { return false };
        self.asked = Shown { a, b, share: share.clamp(0.0, 1.0), line: line.map(|v| v.clamp(0.0, 1.0)) };
        self.settle();
        true
    }

    /// How much of the view an earlier photograph has: 1 with a line down it and one on either side.
    pub fn share(&self) -> f32 {
        let s = &self.shown;
        match (s.a.is_some(), s.b.is_some(), s.line.is_some()) {
            (true, true, _) => 1.0,
            (a, b, true) => (a || b) as u32 as f32,
            (true, false, false) => 1.0 - s.share,
            (false, true, false) => s.share,
            _ => 0.0,
        }
    }

    /// Show what was asked for, once the whole site of each picture of it is in: until then the view
    /// keeps what it has, and says so (`names`), rather than show a year with nothing of it there.
    fn settle(&mut self) {
        let here = |k: &usize| self.album.as_ref().is_some_and(|al| al.ready(*k));
        if self.asked.years().iter().all(here) {
            self.shown = self.asked;
        } else if self.asked.line.is_some() && self.shown.line.is_some() {
            // (the line itself does not wait)
            self.shown.line = self.asked.line;
        }
    }

    /// What is shown and what is still awaited, by name, JSON.
    pub fn names(&self) -> String {
        let name = |k: Option<usize>| k.and_then(|k| self.album.as_ref().map(|a| a.name(k).to_string())).unwrap_or_default();
        let say = |s: &Shown| serde_json::json!({ "a": name(s.a), "b": name(s.b), "share": s.share, "line": s.line });
        serde_json::json!({ "shown": say(&self.shown), "waiting": self.shown != self.asked, "tiles": self.album.as_ref().map_or(0, |a| a.pager.resident()) }).to_string()
    }

    /// A tile has arrived. False when it is not one of these, or there is no room for it this frame.
    pub fn put(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, name: &str, id: TileId, source: &web_sys::ImageBitmap) -> bool {
        let Some(al) = self.album.as_mut() else { return false };
        let Some(k) = al.find(name) else { return false };
        if source.width() != PX || source.height() != PX {
            return false;
        }
        if self.store.is_none() {
            let (side, levels) = (al.pager.table_side(), (al.pager.index.z_hi - al.pager.index.z_lo + 1) as u32);
            let (p, t) = (pictures(device, PX, crate::array_layers(LAYERS, device.limits().max_texture_array_layers)), table(device, side, levels));
            self.bind = bind(device, &self.layout, &self.uniform, &self.sampler, &p, &t);
            self.store = Some((p, t));
        }
        let Some(layer) = al.insert(k, id) else { return false };
        let (pictures, _) = self.store.as_ref().unwrap();
        queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source.clone()), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo { texture: pictures, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false },
            wgpu::Extent3d { width: PX, height: PX, depth_or_array_layers: 1 },
        );
        self.settle();
        true
    }

    /// Before a frame: what the ground in view would use of the pictures on it (and of those asked
    /// for), by name, most wanted first; the table and the numbers the shader reads go up.
    pub fn prepare(&mut self, queue: &wgpu::Queue, sel: &Selection, px_per_rad: f64, aniso: f32) -> Vec<(String, TileId)> {
        let Some(al) = self.album.as_mut() else { return Vec::new() };
        let mut years = self.asked.years();
        years.extend(self.shown.years());
        years.sort_unstable();
        years.dedup();
        if years.is_empty() {
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&Uniform::zeroed()));
            return Vec::new();
        }
        let want = al.want(&years, sel, px_per_rad, aniso);
        let side = al.pager.table_side();
        if let Some((_, table)) = self.store.as_ref().filter(|_| al.pager.dirty) {
            al.pager.dirty = false;
            for (k, level) in al.pager.table().iter().enumerate() {
                let px = side >> k;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: table, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    bytemuck::cast_slice(level),
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(px * 4), rows_per_image: Some(px) },
                    wgpu::Extent3d { width: px, height: px, depth_or_array_layers: 1 },
                );
            }
        }
        let s = &self.shown;
        let at = |k: Option<usize>| k.map_or([0.0; 4], |k| { let c = al.corner(k); [c[0], c[1], 1.0, 0.0] });
        let u = Uniform {
            how: [s.any() as u32 as f32, s.share, s.line.unwrap_or(-1.0), side as f32],
            lay: [al.pager.index.z_lo as f32, (al.top - al.pager.index.z_lo + 1) as f32, 1.0 / PX as f32, 0.0],
            a: at(s.a),
            b: at(s.b),
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        want.into_iter().map(|(k, id)| (al.name(k).to_string(), id)).collect()
    }
}

fn pictures(device: &wgpu::Device, px: u32, layers: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("earlier photographs"),
        size: wgpu::Extent3d { width: px, height: px, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

fn table(device: &wgpu::Device, side: u32, levels: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("their page table"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, uniform: &wgpu::Buffer, sampler: &wgpu::Sampler, pictures: &wgpu::Texture, table: &wgpu::Texture) -> wgpu::BindGroup {
    let view = |t: &wgpu::Texture, d| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(d), ..Default::default() });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("past"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view(pictures, wgpu::TextureViewDimension::D2Array)) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view(table, wgpu::TextureViewDimension::D2)) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}
