//! sbmm-web — the engine as the browser sees it.
//!
//! One `Engine` owns one canvas (an `HTMLCanvasElement` or an `OffscreenCanvas`,
//! so it can live in a worker) and draws the scene with wgpu: WebGPU where the
//! browser has it, WebGL2 where it does not. The same shaders run on both.

mod analysis;
mod cap;
mod columns;
mod crew;
mod pipes;
mod ground;
mod gwater;
mod layers;
mod own;
mod past;
mod light;
mod meadow;
mod post;
mod rain;
mod sheet;
mod solids;
mod standing;
mod stand;
mod strip;
mod trees;
mod underground;
mod work;

use bytemuck::{Pod, Zeroable};
use sbmm_core::air::{Air, Clouds};
use sbmm_core::camera::Camera;
use sbmm_core::catalog::Catalog;
use sbmm_core::fabric;
use sbmm_core::glam::{DVec2, DVec3, Vec3};
use sbmm_core::rig::{Pose, Rig, Surface};
use sbmm_core::terrain::Scaled;
use sbmm_core::pack::{self, HeightTile, Manifest, NODES};
use sbmm_core::pages::ImagePager;
use sbmm_core::terrain::{Underfoot, Ground, LodConfig, Patch, TileId, TileIndex, PATCH_QUADS};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const GROUND_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// The pack keys of what is built and stands on the ground.
const BUILDINGS: &str = "s/buildings";
const FENCES: &str = "s/fences";
const POLES: &str = "s/poles";
/// Layers of the two array textures: how many tiles are resident at once.
const HEIGHT_LAYERS: u32 = 224;
const IMAGE_LAYERS: u32 = 256;
/// The boot bundle carries every tile at or above this level; they are never evicted.
const PIN_Z: i32 = 4;
/// The same three numbers for the country around the survey.
const AROUND_HEIGHT_LAYERS: u32 = 96;
const AROUND_IMAGE_LAYERS: u32 = 160;
const AROUND_PIN_Z: i32 = 8;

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
    solid: [f32; 4],
    wear: [f32; 4],
    cut: [f32; 4],
    cut2: [f32; 4],
    vol: [f32; 4],
    jit: [f32; 4],
    full: [f32; 4],
    lit: [f32; 4],
    cast: [f32; 4],
    sun_proj: [f32; 16],
    turn: [f32; 4],
    mir: [f32; 4],
    heaven: [f32; 4],
    zenith: [f32; 4],
    horizon: [f32; 4],
    glow: [f32; 4],
    beam: [f32; 4],
    shade: [f32; 4],
    mist: [f32; 4],
    rain: [f32; 4],
}

/// The ground cut open: a rectangle of it lowered by a depth, or to an elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cut {
    /// Feet, x0, y0, x1, y1, in the cut's own frame: counted from `pivot`, x along `axis`.
    rect: [f64; 4],
    /// World feet: the point the rectangle is counted from.
    pivot: [f64; 2],
    /// A unit vector: the rectangle's x. `[1, 0]` for a cut that lies with the grid; a fence's own run for a cut along one.
    axis: [f64; 2],
    /// Lowered TO an elevation (`value`), not BY a depth.
    level: bool,
    value: f64,
}

/// The model under the ground, as a block of colour on the GPU: where it lies and how deep it reaches.
struct Volume {
    rect: [f64; 4],
    deep: f64,
    size: [u32; 3],
}

/// What the ground can wear: the photograph, or a reading of the lidar itself
/// worked out in the shader from the same heights that are drawn.
const WEARS: [&str; 5] = ["photo", "relief", "slope", "aspect", "elevation"];

/// The wind. It blows while the view is being moved about in and for a little after, and dies down: a view left alone
/// comes to rest, is drawn to its last sample, and asks for nothing more.
#[derive(Clone, Copy, Default)]
struct Wind {
    /// Whether it blows at all.
    on: bool,
    /// How hard now, 0 to 1.
    force: f64,
    /// When the view was last moved, ms.
    stirred: f64,
}

impl Wind {
    /// How long after the view was last moved it goes on blowing, and how long it takes to rise or die, ms.
    const LINGERS: f64 = 9000.0;
    const EASES: f64 = 1800.0;

    /// A frame at `t`, `dt` ms after the last. `felt`: there is something in view near enough to be seen moving.
    fn blow(&mut self, t: f64, dt: f64, moving: bool, felt: bool) {
        if moving {
            self.stirred = t;
        }
        let up = self.on && felt && t - self.stirred < Self::LINGERS;
        self.force = (self.force + dt / Self::EASES * if up { 1.0 } else { -1.0 }).clamp(0.0, if self.on && felt { 1.0 } else { 0.0 });
    }
}

/// Before any ground has arrived.
struct NoGround;
impl Surface for NoGround {
    fn height(&self, _: f64, _: f64) -> Option<f64> {
        None
    }
}

/// What the shader is told about one ground (`Source` in source.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SourceUniform {
    hq: [f32; 4],
    img: [f32; 4],
    org: [f32; 4],
    pools: [f32; 16],
    mids: [f32; 32],
    pool: [f32; 4],
    cov: [f32; 4],
    land: [f32; 4],
    roads: [f32; 4],
}

/// One streamed ground and its picture: the survey, or the country around it.
struct Source {
    /// The pack's names for its heights and its imagery (`"h"`, `"ortho"`).
    heights_name: String,
    images_name: String,
    /// True for the country around the survey: it sits under the survey and has open water.
    around: bool,
    water: f32,
    ground: Ground,
    /// The finest of it under what the user has made, whatever is on the view.
    under: Underfoot,
    pager: ImagePager,
    heights: wgpu::Texture,
    images: wgpu::Texture,
    table: wgpu::Texture,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    instance_cap: u64,
    /// Patches to draw this frame, and the levels they are of (bit `z`).
    count: u64,
    levels: u32,
}

/// Everything streamed. The survey is always `sources[0]`.
struct World {
    origin: DVec3,
    sources: Vec<Source>,
    /// Which body of still water each node is in or beside.
    ponds: wgpu::Texture,
    /// What the ground is (the land cover's kinds) and the rectangle it is known over, once it has come: it is asked for
    /// when the eye is close enough for it to matter, to what grows there and to the ground's own grain.
    land: (wgpu::Texture, Option<([f64; 4], [u32; 2])>),
    /// Which way the roads run and where the map of it begins, once it has come: asked for when the land cover is.
    roads: (wgpu::Texture, Option<[f64; 2]>),
    /// Where the survey has ground, for the country to tuck under.
    cover: wgpu::Texture,
    cover_at: Option<([f64; 2], [f64; 2])>,
    /// The site's still water: the level each body of it stands at, and the map of where it may be (`ponds`).
    still: sbmm_core::ponds::Still,
    cover_map: Option<sbmm_core::terrain::Coverage>,
    /// chunk key -> file name
    names: HashMap<String, String>,
    /// what the last frame asked for, most wanted first: `"<key> <name>"`
    wanted: Vec<String>,
    /// The box that holds every surveyed node, world feet.
    extent: Option<[f64; 4]>,
}

/// The land cover's layer, and its grid in the pack.
const COVER_LAYER: &str = "framework/cover";
const COVER_CHUNK: &str = "r/cover";
/// Which way the roads run (`sbmm_core::roads`).
const ROADS_CHUNK: &str = "r/roads";

/// The storm pipes' chunk, and the layers they are of.
const PIPES_CHUNK: &str = "c/pipes";
const PIPES: [&str; 2] = ["framework/storm_cad", "framework/storm_inferred"];

/// The level whose nodes make the coverage map: 16-ft cells, and in the boot bundle.
const COVER_Z: i32 = 4;
/// Cells over which the country sinks under the survey's edge.
const COVER_RAMP: u32 = 5;

/// Every resident ground as the rig sees it: the survey where it has ground, the country elsewhere.
struct Lands<'a>(&'a [Source], f32);
impl Surface for Lands<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        self.0.iter().find_map(|s| Scaled(&s.ground, self.1).height(x, y))
    }
}

/// The ground as what has been made is measured on it: the finest there is
/// under it (`Underfoot`), or, until that has come, as the view has it.
struct Sure<'a>(&'a [Source]);
impl Sure<'_> {
    /// The elevation there, and whether it is the country's rather than the survey's.
    fn at(&self, x: f64, y: f64) -> Option<(f64, bool)> {
        self.0.iter().find_map(|s| {
            let h = s.under.height_at(&s.ground.index, x, y).unwrap_or_else(|()| s.ground.height_at(x, y));
            h.map(|h| (h as f64, s.around))
        })
    }
}
impl Surface for Sure<'_> {
    fn height(&self, x: f64, y: f64) -> Option<f64> {
        self.at(x, y).map(|h| h.0)
    }
    fn surveyed(&self, x: f64, y: f64) -> bool {
        self.at(x, y).is_none_or(|h| !h.1)
    }
}

#[wasm_bindgen]
pub struct Engine {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    /// Feet along the view to the ground at each pixel (`GROUND_DEPTH`), for the layers to read.
    reach: wgpu::TextureView,
    layers: layers::Layers,
    /// What the user has made, and the tool in hand.
    work: sbmm_core::work::Store,
    tool: Option<work::Tool>,
    marker: Option<[f64; 2]>,
    /// Where the device says it is (world feet), and how far off that may be, feet.
    here: Option<([f64; 2], f64)>,
    /// A feature whose shape is being changed; whether aiming snaps to vertices; the vertex snapped to, and whose.
    editing: Option<work::Editing>,
    /// The water of an analysis at the level being looked at (`set_stage`).
    stage: Option<work::Stage>,
    /// What analyses found, shown where it is, by whose it is (`set_notes`).
    notes: std::collections::BTreeMap<String, work::Notes>,
    /// What a card is about, marked on the view: its lines and its places.
    subject: Option<(Vec<Vec<[f64; 2]>>, Vec<[f64; 2]>)>,
    /// Whether water moves on the view (`set_flow`).
    flow: bool,
    /// The place the view was last asked to frame (`fly_to_layer`), until the
    /// hand moves the view: it is framed again when a sheet comes over it or goes.
    framed: Option<(String, i32)>,
    /// The feature whose card is open (`keep_in_sight`), until the hand moves
    /// the view: if a sheet comes over it, the view moves it clear.
    sighted: Option<(String, i32)>,
    snap: bool,
    snapped: Option<[f64; 2]>,
    snap_name: Option<String>,
    /// What kind of place was snapped to (it says something only while `snapped` does).
    snap_kind: sbmm_core::snap::Kind,
    /// Whether the pointer is held to a bearing from the last point placed (`set_ortho`).
    ortho: bool,
    /// How blunt the pointer is (`set_finger`): 1 for a mouse or a pen's tip, more for a fingertip.
    finger: f64,
    /// Counts every change to the resident heights: what a draped layer was draped on.
    backend: String,
    adapter_name: String,
    srgb_target: bool,

    pipeline: ground::Ground,
    layout: wgpu::BindGroupLayout,
    sky: wgpu::RenderPipeline,
    sky_bind: wgpu::BindGroup,
    /// The model under the ground (a 1 x 1 x 1 block of nothing until one is handed over), and the cut that shows it.
    volume_layout: wgpu::BindGroupLayout,
    volume_bind: wgpu::BindGroup,
    volume: Option<Volume>,
    cut: Option<Cut>,
    globals: wgpu::Buffer,
    grid_vb: wgpu::Buffer,
    grid_ib: wgpu::Buffer,
    grid_indices: u32,
    sampler: wgpu::Sampler,
    /// What ground of each kind is made of (`fabric.wgsl`), and which of the pictures have come (a bit each).
    fabric: (wgpu::Texture, wgpu::Sampler, u32),

    world: Option<World>,
    rig: Rig,
    /// Where "the whole site" is: the middle of the survey and the range that fits it.
    home: Option<(DVec3, f64)>,
    /// Where the whole site was last framed: while the view is still there, a panel coming or going frames it again.
    at_home: Option<(f64, f64, f64)>,
    moving: bool,
    /// When the movement in hand began, ms (`frame`'s clock).
    moving_since: f64,
    /// When it last moved, ms.
    moved_at: f64,
    /// Drawing-buffer pixels per pointer pixel.
    scale: f64,
    /// When the last frame was drawn, milliseconds on the caller's clock.
    last: f64,
    /// Something changed that a frame has not shown yet.
    dirty: bool,
    cfg: LodConfig,
    lod_tint: bool,
    imagery: bool,
    /// The trees, standing on the ground.
    forest: trees::Forest,
    /// The buildings.
    built: solids::Built,
    /// The fences; the power poles and their wires.
    upright: standing::Standing,
    /// Two engineers, for the fun of it.
    crew: crew::Crew,
    tree_table: Option<(Vec<u8>, Option<String>)>,
    /// Grass and stones close to the eye; and the wind that moves them and the trees.
    meadow: meadow::Meadow,
    wind: Wind,
    /// A section standing in the ground, when one does; and its trench: the cut
    /// beside it, with how long it runs and how far it reaches, feet. The trench
    /// is not the TEM's cut (`cut`): each is set and cleared by its own owner,
    /// and while a section stands its trench is the one the ground shows.
    strip: strip::Strip,
    trench: Option<(Cut, [f64; 2])>,
    /// The holes that have a depth, standing in the ground as columns.
    holes: columns::Holes,
    /// The storm pipes, lying in it.
    mains: pipes::Mains,
    streaks: rain::Rain,
    /// How hard it rains, 0 to 1, as a storm being watched asks for.
    storm: f32,
    /// What lies under the ground, and the ground seen through.
    under: underground::Under,
    /// The wells with the water in them, and the water table through them.
    water: gwater::Water,
    /// The Northwest Pit cap: the design in use, and its surface over the ground.
    cap: cap::Cap,
    /// The last pass: the scene's edges, and a view at rest gathered from several of it.
    post: post::Post,
    /// The light where it is not the photograph's.
    light: light::Light,
    /// How many times the view as it is has been drawn since anything about it changed (0: the last frame was
    /// one of a movement), and how many times a view at rest is drawn in all.
    still: u32,
    stills: u32,
    /// Where the last frame was seen from (clip from the pack's origin), and which of a movement's frames it was: each
    /// is a part of a pixel over from the one before it (`post.rs`).
    seen: Option<sbmm_core::glam::DMat4>,
    beat: u32,
    /// The camera of the last frame of a movement, and how many frames it is since the way it is going was looked down.
    came: Option<(Camera, u32)>,
    /// How much of the view's pixels the last frame was drawn with, each way: 1, but for a machine that cannot
    /// keep a movement smooth at that; and the reckoning that decides it.
    part: f32,
    pace: sbmm_core::still::Pace,
    /// How long the page was at work on the frame before this one, ms (`set_busy`).
    busy: f64,
    /// The earlier photographs of the site, and which of them the ground wears.
    past: past::Past,
    /// Whether what stands today is drawn over an earlier photograph.
    past_stands: bool,
    /// What the ground wears (an index into `WEARS`), and whether contours are drawn on it.
    wear: u32,
    contours: bool,
    /// Lowest and highest surveyed ground, feet: what the elevation colours run between.
    elev: [f32; 2],
    /// Switches for finding faults: bit 0 = the country is not tucked under the survey; bit 3 = the ground's shader is made
    /// without what is not on the view, as for a renderer in software, however finely it is asked to draw (the same
    /// picture, in a fraction of the time it takes one: for looking at what a graphics card is given, without one).
    debug: u32,
    /// Longest-to-shortest footprint the photograph is filtered over: 1 = off.
    aniso: f32,
    /// towards the sun now, and in the photograph
    sun: Vec3,
    sun0: Vec3,
    /// towards the sun in the sky: `sun`, but for the last degrees over the horizon and under it, where `sun` stays up
    heaven: Vec3,
    clouds: Clouds,
    /// whether clouds lay shadows on the ground, once the sun is moved
    cloud_shadows: bool,
    stats: [f64; 21],
}

fn js_err<E: std::fmt::Display>(e: E) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Unit vector towards a sun at a compass azimuth and an elevation, degrees.
impl Engine {
    /// How much of the trees is drawn, 0 to 1: none in a plan view (the
    /// photograph shows every tree from above already), all of them once the
    /// view is tilted a quarter of the way over.
    fn tree_fade(&self) -> f32 {
        // (today's do not stand on an earlier photograph, unless they are asked to)
        if self.past_stands || self.past.share() < 0.5 { self.tilted() } else { 0.0 }
    }

    /// How far the view is tilted, as what stands comes in by it: 0 in plan, 1 from 17 degrees off it.
    fn tilted(&self) -> f32 {
        let el = self.rig.cam.elevation.to_degrees();
        let t = ((87.0 - el) / 14.0).clamp(0.0, 1.0) as f32;
        t * t * (3.0 - 2.0 * t)
    }

    /// What casts a shadow, as one number: the shadows are drawn again when it is another.
    fn casting(&self) -> usize {
        let on = |key| self.layers.solid(key).is_some_and(|t| t.2);
        let (posts, poles) = self.upright.count();
        let of = |key, n: Option<usize>| if on(key) { n.unwrap_or(0) } else { 0 };
        (if self.under.through > 0.0 { 0 } else { self.forest.shown() * 2 }) + self.built.count().unwrap_or(0) + of(FENCES, posts) * 100_003 + of(POLES, poles) * 1_000_003
    }

    /// Trees that do not stand in what is shown: inside the limit of a cap whose surface is shown there are none, for it
    /// is cleared before anything is placed. The table is laid out again when that changes, and not otherwise.
    fn trees_that_stand(&mut self) {
        let cap = self.layers.sheet().is_some_and(|s| s.2).then(|| self.cap.cleared()).flatten();
        let want = cap.as_ref().map(|c| c.0.clone());
        let Some((bytes, out)) = self.tree_table.as_mut().filter(|t| t.1 != want) else { return };
        let Some(w) = self.world.as_ref() else { return };
        let origin = [w.origin.x, w.origin.y];
        let less = cap.and_then(|c| {
            let mut t = sbmm_core::trees::Trees::from_bytes(bytes).ok()?;
            t.list.retain(|t| !sbmm_core::ponds::inside(std::slice::from_ref(&c.1), t.x, t.y));
            t.to_bytes(origin).ok()
        });
        *out = want;
        // (what was read once reads again: were it not to, the table stays as it is)
        let _ = self.forest.put(&self.device, &self.queue, less.as_deref().unwrap_or(bytes), origin);
    }

    /// Is the light another than the photograph's, on a ground that wears the photograph? Then shadows are cast:
    /// the photograph's own are where its own sun put them, and any other ground is a reading, not a picture.
    fn relit(&self) -> bool {
        self.wear == 0 && (self.sun - self.sun0).length() > 1e-4
    }

    /// The ground's shadows for the sun as it is: over the survey's 16-ft nodes, which are always in memory, and
    /// over its 8-ft ones as soon as they are.
    fn light_ground(&mut self) {
        let Some(w) = self.world.as_ref() else { return };
        for z in [COVER_Z - 1, COVER_Z] {
            if self.light.has(z) {
                break;
            }
            if let (Some(r), Some(coarse)) = (w.sources[0].ground.relief(z), w.sources[0].ground.relief(COVER_Z)) {
                self.light.put(r, &coarse, z);
                break;
            }
        }
        self.light.sweep(&self.device, &self.queue, self.sun.to_array());
    }

    /// The contour interval for this view, feet.
    fn interval(&self) -> f64 {
        sbmm_core::terrain::contour_interval(self.rig.cam.ft_per_px() * self.scale)
    }

    /// The elevations the colours run between: the survey's own range, out to round numbers.
    fn elev_range(&self) -> [f32; 2] {
        if self.elev[0] > self.elev[1] {
            return [1300.0, 2300.0];
        }
        [(self.elev[0] / 20.0).floor() * 20.0, (self.elev[1] / 20.0).ceil() * 20.0]
    }
}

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
        let reach = make_reach(&device, config.width, config.height);
        let mut post = post::Post::new(&device, &adapter, format);
        post.resize(&device, config.width, config.height, &reach);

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
                tex(2, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2Array, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                tex(4, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex(6, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex(7, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::FRAGMENT),
                tex(8, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex(9, wgpu::TextureSampleType::Uint, wgpu::TextureViewDimension::D2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                tex(10, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D2Array, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry { binding: 11, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        // the model under the ground: a block of colour, in a group of its own so that one arriving re-binds nothing else
        let volume_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume"),
            entries: &[
                tex(0, wgpu::TextureSampleType::Float { filterable: true }, wgpu::TextureViewDimension::D3, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let volume_bind = volume_group(&device, &queue, &volume_layout, [1, 1, 1], &[0, 0, 0, 0]);
        let light = light::Light::new(&device, &queue);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        // (made in the page's worker and handed over when the ground is first looked at close to: `put_fabric`)
        let fabric = (
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("fabric"),
                size: wgpu::Extent3d { width: fabric::SIDE as u32, height: fabric::SIDE as u32, depth_or_array_layers: fabric::NAMES.len() as u32 },
                mip_level_count: fabric::SIZES as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("fabric"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 4,
                ..Default::default()
            }),
            0,
        );
        let past = past::Past::new(&device, &sampler);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("terrain"), bind_group_layouts: &[Some(&layout), Some(&light.layout), Some(&volume_layout), Some(&past.layout)], immediate_size: 0 });
        let pipeline = ground::Ground::new(pl, format);

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("sky"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("clouds.wgsl"), include_str!("sky.wgsl")).into()) });
        let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sky"), bind_group_layouts: &[Some(&sky_layout), Some(&light.layout)], immediate_size: 0 });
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
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: GROUND_DEPTH, blend: None, write_mask: wgpu::ColorWrites::ALL })],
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
        let layers = layers::Layers::new(&device, &queue, format);
        let forest = trees::Forest::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &globals, &light.layout);
        let built = solids::Built::new(&device, format, GROUND_DEPTH, DEPTH, &globals, &light.layout);
        let upright = standing::Standing::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &globals, &light.layout, &reach);
        let crew = crew::Crew::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &globals, &light.layout, &reach);
        let meadow = meadow::Meadow::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &layout, &light.layout);
        let strip = strip::Strip::new(&device, format, GROUND_DEPTH, DEPTH);
        let cap = cap::Cap::new(sheet::Sheet::new(&device, format, GROUND_DEPTH, DEPTH, &globals, &light.layout));
        let under = underground::Under::new(&device, format, GROUND_DEPTH, DEPTH, &globals, &reach);
        let holes = columns::Holes::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &globals, &reach, &under.uniform);
        let mains = pipes::Mains::new(&device, format, GROUND_DEPTH, DEPTH, &globals, &reach);
        let streaks = rain::Rain::new(&device, format, &globals, &reach);
        let water = gwater::Water::new(&device, &queue, format, GROUND_DEPTH, DEPTH, &globals, &reach);
        Ok(Engine {
            reach,
            layers,
            forest,
            built,
            upright,
            crew,
            meadow,
            wind: Wind::default(),
            strip,
            trench: None,
            holes,
            mains,
            streaks,
            tree_table: None,
            storm: 0.0,
            under,
            water,
            cap,
            post,
            light,
            still: 0,
            stills: 16,
            seen: None,
            beat: 0,
            came: None,
            busy: 0.0,
            part: 1.0,
            pace: sbmm_core::still::Pace::default(),
            work: Default::default(),
            tool: None,
            marker: None,
            here: None,
            editing: None,
            stage: None,
            notes: Default::default(),
            subject: None,
            flow: false,
            framed: None,
            sighted: None,
            snap: true,
            snapped: None,
            snap_name: None,
            snap_kind: sbmm_core::snap::Kind::End,
            ortho: false,
            finger: 1.0,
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
            volume_layout,
            volume_bind,
            volume: None,
            cut: None,
            globals,
            grid_vb,
            grid_ib,
            grid_indices,
            sampler,
            fabric,
            world: None,
            rig: {
                let cam = Camera { target: DVec3::ZERO, azimuth: 0.0, elevation: std::f64::consts::FRAC_PI_2, range: 9000.0, aspect: css_w / css_h.max(1.0), viewport_h: css_h * scale };
                Rig::new(cam, DVec2::new(css_w, css_h))
            },
            home: None,
            at_home: None,
            moving: false,
            moving_since: 0.0,
            moved_at: -1.0e9,
            scale,
            last: -1.0,
            dirty: true,
            cfg: LodConfig::default(),
            lod_tint: false,
            past,
            past_stands: false,
            wear: 0,
            contours: false,
            elev: [f32::MAX, f32::MIN],
            imagery: true,
            debug: 0,
            aniso: 1.0,
            // the photograph was taken at a late-January midday: sun due south, 33 degrees up
            sun: sun_dir(180.0, 33.0),
            sun0: sun_dir(180.0, 33.0),
            heaven: sun_dir(180.0, 33.0),
            clouds: Clouds::Clear,
            cloud_shadows: false,
            stats: [0.0; 21],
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
        let mut names = HashMap::new();
        for (name, layer) in &m.layers {
            for (&z, lv) in &layer.levels {
                for t in &lv.tiles {
                    names.insert(pack::tile_key(name, z, t.0, t.1), t.3.clone());
                }
            }
        }
        for (key, (_, name)) in &m.chunks {
            names.insert(key.clone(), name.clone());
        }
        let origin = DVec3::new(m.origin[0], m.origin[1], 0.0);

        // the coverage map: one byte per 16-ft node over the survey's tiles of that level
        let hi = TileIndex::from_manifest(&m, "h").ok_or_else(|| JsValue::from_str("the pack has no height layer"))?;
        let cz: Vec<TileId> = hi.tiles_at(COVER_Z).collect();
        let span = |f: fn(&TileId) -> u32| (cz.iter().map(f).max().unwrap_or(0) - cz.iter().map(f).min().unwrap_or(0) + 1) * pack::TILE + 1;
        let cover = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("coverage"),
            size: wgpu::Extent3d { width: span(|t| t.x), height: span(|t| t.y), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // the still water: which body each 8-ft node is in or beside
        let still = sbmm_core::ponds::Still::new(&m.pools, m.extent, m.origin);
        let ponds = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("still water"),
            size: wgpu::Extent3d { width: still.w as u32, height: still.h as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        meadow::write(&self.queue, &ponds, &still.of, still.w as u32, still.h as u32, 1);

        // no land cover until it comes: one cell that is nothing
        let land = meadow::grid(&self.device, "land cover", 1, 1, wgpu::TextureFormat::R8Uint);
        meadow::write(&self.queue, &land, &[0], 1, 1, 1);
        let roads = meadow::grid(&self.device, "roads", 1, 1, wgpu::TextureFormat::Rgba8Uint);
        meadow::write(&self.queue, &roads, &[0; 4], 1, 1, 4);

        let mut sources = Vec::new();
        for (heights_name, images_name, around, hl, il, pin) in [("h", "ortho", false, HEIGHT_LAYERS, IMAGE_LAYERS, PIN_Z), ("w", "world", true, AROUND_HEIGHT_LAYERS, AROUND_IMAGE_LAYERS, AROUND_PIN_Z)] {
            let (Some(hi), Some(ii)) = (TileIndex::from_manifest(&m, heights_name), TileIndex::from_manifest(&m, images_name)) else {
                if around {
                    continue; // a pack without the country around the survey is still a pack
                }
                return Err(JsValue::from_str("the pack has no survey layers"));
            };
            let water = m.layers[heights_name].water.unwrap_or(-1.0e9);
            sources.push(self.make_source(heights_name, images_name, around, water, hi, ii, hl, il, pin, &cover, &ponds, [&land, &roads]));
        }

        // open on the whole survey, in plan; the camera may go as far as the ground does
        if let Some(e) = m.extent {
            let fit = ((e[3] - e[1]) / 2.0).max((e[2] - e[0]) / 2.0 / self.rig.cam.aspect) / (sbmm_core::camera::FOV_OPEN * 0.5).tan();
            self.rig.cam.target = DVec3::new((e[0] + e[2]) * 0.5, (e[1] + e[3]) * 0.5, 0.0);
            self.rig.cam.range = fit * 1.04;
            self.home = Some((self.rig.cam.target, self.rig.cam.range));
            self.at_home = Some((self.rig.cam.target.x, self.rig.cam.target.y, self.rig.cam.range));
            self.rig.bounds = e;
        }
        if let Some(a) = sources.iter().find(|s| s.around) {
            let (o, top) = (a.ground.index.origin, a.ground.index.z_hi);
            let side = (2.0f64).powi(top) * pack::TILE as f64;
            let n = |f: fn(&TileId) -> u32| a.ground.index.tiles_at(top).map(|t| f(&t)).max().unwrap_or(0) as f64 + 1.0;
            self.rig.bounds = [o[0], o[1], o[0] + n(|t| t.x) * side, o[1] + n(|t| t.y) * side];
        }
        self.past.set_manifest(&m, self.device.limits().max_texture_array_layers);
        self.dirty = true;
        self.world = Some(World { origin, sources, ponds, land: (land, None), roads: (roads, None), cover, cover_at: None, still, cover_map: None, names, wanted: Vec::new(), extent: m.extent });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn make_source(&self, heights_name: &str, images_name: &str, around: bool, water: f32, hi: TileIndex, ii: TileIndex, height_layers: u32, image_layers: u32, pin: i32, cover: &wgpu::Texture, ponds: &wgpu::Texture, land: [&wgpu::Texture; 2]) -> Source {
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
        let (height_layers, image_layers) = (array_layers(height_layers, max), array_layers(image_layers, max));
        let heights = array("heights", wgpu::TextureFormat::R16Uint, NODES, height_layers, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let images = array(
            "images",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            pack::TILE,
            image_layers,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let pager = ImagePager::new(ii, image_layers, pin);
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
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("source"),
            size: std::mem::size_of::<SourceUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = self.bind_source(&heights, &images, &table, &uniform, cover, ponds, land);
        let instance_cap = 1024u64;
        let instances = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("patches"),
            size: instance_cap * std::mem::size_of::<Patch>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Source {
            heights_name: heights_name.into(),
            images_name: images_name.into(),
            around,
            water,
            ground: Ground::new(hi, height_layers, pin),
            under: Underfoot::default(),
            pager,
            heights,
            images,
            table,
            uniform,
            bind,
            instances,
            instance_cap,
            count: 0,
            levels: 0,
        }
    }

    /// One ground's bindings (`source.wgsl`).
    #[allow(clippy::too_many_arguments)]
    fn bind_source(&self, heights: &wgpu::Texture, images: &wgpu::Texture, table: &wgpu::Texture, uniform: &wgpu::Buffer, cover: &wgpu::Texture, ponds: &wgpu::Texture, land: [&wgpu::Texture; 2]) -> wgpu::BindGroup {
        let view = |t: &wgpu::Texture, d| t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(d), ..Default::default() });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view(heights, wgpu::TextureViewDimension::D2Array)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view(images, wgpu::TextureViewDimension::D2Array)) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&view(table, wgpu::TextureViewDimension::D2)) },
                wgpu::BindGroupEntry { binding: 5, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&view(cover, wgpu::TextureViewDimension::D2)) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&view(ponds, wgpu::TextureViewDimension::D2)) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&view(land[0], wgpu::TextureViewDimension::D2)) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&view(land[1], wgpu::TextureViewDimension::D2)) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&view(&self.fabric.0, wgpu::TextureViewDimension::D2Array)) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&self.fabric.1) },
            ],
        })
    }

    /// The land cover has come: a kind a cell, the north row first, over `rect` (world feet).
    fn put_land(&mut self, rect: [f64; 4], size: [u32; 2], steps: &[u8]) {
        let most = self.device.limits().max_texture_dimension_2d;
        let Some(mut w) = self.world.take() else { return };
        if size[0] <= most && size[1] <= most && steps.len() == (size[0] * size[1]) as usize {
            let t = meadow::grid(&self.device, "land cover", size[0], size[1], wgpu::TextureFormat::R8Uint);
            meadow::write(&self.queue, &t, steps, size[0], size[1], 1);
            w.land = (t, Some((rect, size)));
            for s in w.sources.iter_mut() {
                s.bind = self.bind_source(&s.heights, &s.images, &s.table, &s.uniform, &w.cover, &w.ponds, [&w.land.0, &w.roads.0]);
            }
        }
        self.world = Some(w);
    }

    /// Which of the pictures of what the ground is made of are wanted now and have not come (`put_fabric`): none until
    /// the ground is looked at from near enough to wear them, by a renderer that has the time.
    pub fn fabric_wanted(&self) -> Vec<u32> {
        if self.aniso <= 1.5 || self.rig.cam.range > 1500.0 || self.wear != 0 {
            return Vec::new();
        }
        (0..fabric::NAMES.len() as u32).filter(|k| self.fabric.2 >> k & 1 == 0).collect()
    }

    /// One of them, as `fabric::bytes` makes it. False for what is no such picture.
    pub fn put_fabric(&mut self, which: u32, bytes: &[u8]) -> bool {
        let sizes = (0..fabric::SIZES).map(|k| fabric::SIDE >> k);
        if which as usize >= fabric::NAMES.len() || bytes.len() != sizes.clone().map(|s| s * s * 4).sum::<usize>() {
            return false;
        }
        let mut at = 0;
        for (k, side) in sizes.enumerate() {
            let n = side * side * 4;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.fabric.0, mip_level: k as u32, origin: wgpu::Origin3d { x: 0, y: 0, z: which }, aspect: wgpu::TextureAspect::All },
                &bytes[at..at + n],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side as u32 * 4), rows_per_image: Some(side as u32) },
                wgpu::Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 },
            );
            at += n;
        }
        self.fabric.2 |= 1 << which;
        self.dirty = true;
        true
    }

    /// Which way the roads run has come.
    fn put_roads(&mut self, bytes: &[u8]) -> Result<(), String> {
        let r = sbmm_core::roads::Roads::from_bytes(bytes).map_err(|e| format!("roads: {e}"))?;
        let most = self.device.limits().max_texture_dimension_2d;
        let Some(mut w) = self.world.take() else { return Ok(()) };
        // (a renderer with no room for the map has the ground without it: what is asked for once is not asked for again)
        w.roads.1 = Some(r.at);
        if r.w as u32 <= most && r.h as u32 <= most && r.w * r.h > 0 {
            let t = meadow::grid(&self.device, "roads", r.w as u32, r.h as u32, wgpu::TextureFormat::Rgba8Uint);
            meadow::write(&self.queue, &t, bytemuck::cast_slice(&r.nodes), r.w as u32, r.h as u32, 4);
            w.roads.0 = t;
            for s in w.sources.iter_mut() {
                s.bind = self.bind_source(&s.heights, &s.images, &s.table, &s.uniform, &w.cover, &w.ponds, [&w.land.0, &w.roads.0]);
            }
        }
        self.world = Some(w);
        Ok(())
    }

    /// A height chunk of layer `name` has arrived. False when there is no room for it this frame.
    pub fn put_height(&mut self, name: &str, bytes: &[u8]) -> Result<bool, JsValue> {
        let Some(s) = self.world.as_mut().and_then(|w| w.sources.iter_mut().find(|s| s.heights_name == name)) else { return Ok(false) };
        let t = HeightTile::from_bytes(bytes).map_err(js_err)?;
        let (needed, last) = (s.under.needs(TileId { z: t.z, x: t.x, y: t.y }), s.under.put(&t));
        let Some(layer) = s.ground.insert(&t) else {
            // (no room for it on the view this frame; what was made has it all the same)
            if last {
                self.sync_work();
            }
            return Ok(needed);
        };
        self.dirty = true;
        // the survey's range of ground, from its coarsest level (which is all in at the start)
        if !s.around && t.z == s.ground.index.z_hi {
            for v in t.data.iter().filter(|v| **v != 0) {
                let z = t.zmin + (*v as f32 - 1.0) * t.step;
                self.elev = [self.elev[0].min(z), self.elev[1].max(z)];
            }
        }
        // what is laid on the ground there is laid again when next in view (a cell's apron either side)
        let span = sbmm_core::pack::TILE as f64 * (2.0f64).powi(t.z);
        let o = s.ground.index.origin;
        let apron = span / 64.0;
        if !s.around {
            self.meadow.ground_changed([o[0] + t.x as f64 * span, o[1] + t.y as f64 * span, o[0] + (t.x + 1) as f64 * span, o[1] + (t.y + 1) as f64 * span]);
        }
        self.layers.ground_changed([o[0] + t.x as f64 * span - apron, o[1] + t.y as f64 * span - apron, o[0] + (t.x + 1) as f64 * span + apron, o[1] + (t.y + 1) as f64 * span + apron]);
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &s.heights, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: layer }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&t.data),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(NODES * 2), rows_per_image: Some(NODES) },
            wgpu::Extent3d { width: NODES, height: NODES, depth_or_array_layers: 1 },
        );
        // the last of the ground under what was made: its measures are said again from it
        if last {
            self.sync_work();
        }
        Ok(true)
    }

    /// An image chunk of layer `name` has arrived, already decoded by the browser.
    pub fn put_image(&mut self, name: &str, z: i32, x: u32, y: u32, source: web_sys::ImageBitmap) -> bool {
        if self.past.put(&self.device, &self.queue, name, TileId { z, x, y }, &source) {
            self.dirty = true;
            return true;
        }
        let Some(s) = self.world.as_mut().and_then(|w| w.sources.iter_mut().find(|s| s.images_name == name)) else { return false };
        let Some(layer) = s.pager.insert(TileId { z, x, y }) else { return false };
        self.dirty = true;
        self.queue.copy_external_image_to_texture(
            &wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::ImageBitmap(source), origin: wgpu::Origin2d::ZERO, flip_y: false },
            wgpu::CopyExternalImageDestInfo {
                texture: &s.images,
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

    /// A chunk that is not a tile has arrived: the catalog, or a layer's geometry.
    pub fn put_chunk(&mut self, key: &str, bytes: &[u8]) -> Result<bool, JsValue> {
        let Some(w) = self.world.as_ref() else { return Ok(false) };
        self.dirty = true;
        if key == "catalog" {
            let mut c = Catalog::from_json(std::str::from_utf8(bytes).map_err(js_err)?).map_err(js_err)?;
            let designs = std::mem::take(&mut c.designs);
            self.layers.set_catalog(&self.device, &self.queue, &self.globals, &self.reach, c, [w.origin.x, w.origin.y]);
            self.cap_catalog(designs);
            self.sync_work();
            return Ok(true);
        }
        if key.starts_with("d/") {
            return self.cap_file(key, bytes).map_err(js_err);
        }
        if key == FENCES || key == POLES {
            let put = if key == FENCES { self.upright.put_fences(&self.device, &self.queue, bytes, [w.origin.x, w.origin.y]) } else { self.upright.put_poles(&self.device, &self.queue, bytes, [w.origin.x, w.origin.y]) };
            put.map_err(js_err)?;
            self.dirty = true;
            return Ok(true);
        }
        if self.layers.solid(BUILDINGS).is_some_and(|t| t.1 == key) {
            self.built.put(&self.device, &self.queue, bytes, [w.origin.x, w.origin.y]).map_err(js_err)?;
            self.upright.put_feet(&self.device, &self.queue, &self.built.feet([w.origin.x, w.origin.y]));
            return Ok(true);
        }
        if self.layers.trees().is_some_and(|t| t.1 == key) {
            self.forest.put(&self.device, &self.queue, bytes, [w.origin.x, w.origin.y]).map_err(js_err)?;
            self.tree_table = Some((bytes.to_vec(), None));
            self.trees_that_stand();
            return Ok(true);
        }
        if key == PIPES_CHUNK {
            self.mains.put(&self.device, &self.queue, bytes, [w.origin.x, w.origin.y]).map_err(js_err)?;
            return Ok(true);
        }
        if self.layers.columns().is_some_and(|c| c.0 == key) {
            let lab = |id: &str| self.layers.find(id).and_then(|i| self.layers.list[i].decl.metals.clone());
            self.holes.put(&self.device, bytes, lab).map_err(js_err)?;
            return Ok(true);
        }
        // what the laboratory found down the holes, for their columns; and the surface under the ground
        if key.starts_with("m/") {
            self.holes.put_lab(key, bytes).map_err(js_err)?;
            return Ok(true);
        }
        if self.layers.under().is_some_and(|u| u.1 == key) {
            self.under.put(bytes).map_err(js_err)?;
            return Ok(true);
        }
        if key == ROADS_CHUNK {
            self.put_roads(bytes).map_err(js_err)?;
            return Ok(true);
        }
        if key == COVER_CHUNK && w.land.1.is_none() {
            // (what grows close to the eye goes by the land cover; its layer, if that is on, takes the same grid)
            if let Some(v) = self.layers.find(COVER_LAYER).and_then(|i| self.layers.list[i].decl.values.clone()) {
                let (size, steps) = sbmm_core::catalog::Values::decode(bytes).map_err(js_err)?;
                if size == v.size {
                    self.put_land(v.rect, size, &steps);
                }
            }
            if !self.layers.wanted().any(|k| k == key) {
                return Ok(true);
            }
        }
        if key.starts_with("r/") {
            return self.layers.put_values(&self.device, &self.queue, &self.globals, &self.reach, key, bytes).map_err(js_err);
        }
        self.layers.put(&self.device, key, bytes).map_err(js_err)
    }

    /// Hand a layer a grid that was worked out on the page — an analysis's
    /// answer — to be drawn and read like any layer of values. `values` is
    /// the grid's declaration (`catalog::Values` as JSON: its rectangle, size,
    /// scale and colours; its `chunk` is empty). `grid` is the cells as they
    /// travel in a pack (`Values::encode`: steps of the scale). False if no
    /// layer of that name can take one.
    pub fn put_grid(&mut self, id: &str, values: &str, grid: &[u8]) -> Result<bool, JsValue> {
        let v: sbmm_core::catalog::Values = serde_json::from_str(values).map_err(js_err)?;
        let (size, steps) = sbmm_core::catalog::Values::decode(grid).map_err(js_err)?;
        if size != v.size {
            return Err(js_err(format!("{id}: {} x {} cells, declared {} x {}", size[0], size[1], v.size[0], v.size[1])));
        }
        self.dirty = true;
        self.layers.put_grid(&self.device, &self.queue, &self.globals, &self.reach, id, v, steps, None).map_err(js_err)
    }

    /// The same, with the cells as numbers (the north row first; NaN where
    /// there is none): they are painted as steps of the scale, and the
    /// numbers themselves are what the pointer reads.
    pub fn put_grid_exact(&mut self, id: &str, values: &str, cells: &[f32]) -> Result<bool, JsValue> {
        let v: sbmm_core::catalog::Values = serde_json::from_str(values).map_err(js_err)?;
        let steps = cells.iter().map(|c| v.step_of(*c as f64)).collect();
        self.dirty = true;
        // (the cap's surface wears the depth of its fill: handed over again, it is put on again)
        if id == sbmm_core::capdesign::DEPTH {
            self.cap.sheet.worn = false;
        }
        self.layers.put_grid(&self.device, &self.queue, &self.globals, &self.reach, id, v, steps, Some(cells.to_vec())).map_err(js_err)
    }

    /// Hand the engine a model of what is under the ground, to show where the
    /// ground is cut open: a block of values on a scale. `values` declares it in
    /// plan, as a layer's grid is declared (its rectangle, its size, its scale
    /// and colours); `steps` is `layers` slices of that grid from the ground
    /// down, evenly, to `deep_ft` below it — each a step of the scale a cell,
    /// the north row first, 0 where the model does not reach.
    pub fn put_volume(&mut self, values: &str, layers: u32, deep_ft: f64, steps: &[u8]) -> Result<(), JsValue> {
        let mut v: sbmm_core::catalog::Values = serde_json::from_str(values).map_err(js_err)?;
        v.check().map_err(js_err)?;
        let (w, h) = (v.size[0] as usize, v.size[1] as usize);
        let max = self.device.limits().max_texture_dimension_3d as usize;
        if layers == 0 || !(deep_ft > 0.0) || steps.len() != w * h * layers as usize || w.max(h).max(layers as usize) > max {
            return Err(js_err(format!("a model of {w} x {h} x {layers} cells in {} values, to {deep_ft} ft", steps.len())));
        }
        // in the cut the model is the ground's own colour, not a wash over a photograph: it is painted solid
        for s in &mut v.stops {
            if s.color.len() == 9 {
                s.color.replace_range(7.., "FF");
            }
        }
        let mut rgba = Vec::with_capacity(steps.len() * 4);
        for slice in steps.chunks_exact(w * h) {
            rgba.extend_from_slice(&v.paint(slice));
        }
        self.volume_bind = volume_group(&self.device, &self.queue, &self.volume_layout, [v.size[0], v.size[1], layers], &rgba);
        self.volume = Some(Volume { rect: v.rect, deep: deep_ft, size: [v.size[0], v.size[1], layers] });
        self.dirty = true;
        Ok(())
    }

    /// Cut the ground open over a rectangle (world feet): lowered BY `value`
    /// feet, or — `level` — TO the elevation `value`. What is under it is the
    /// model handed over by `put_volume`, and soil where there is none. A
    /// rectangle with no area, or a depth that is not above zero, is refused.
    pub fn set_cut(&mut self, x0: f64, y0: f64, x1: f64, y1: f64, level: bool, value: f64) -> bool {
        if !(x1 > x0 && y1 > y0) || !value.is_finite() || (!level && !(value > 0.0)) {
            return false;
        }
        let cut = Cut { rect: [0.0, 0.0, x1 - x0, y1 - y0], pivot: [x0, y0], axis: [1.0, 0.0], level, value };
        if self.cut != Some(cut) {
            self.cut = Some(cut);
            self.dirty = true;
        }
        true
    }

    /// Stand a section in the ground: a wall along `line` (world feet, x y
    /// pairs) from the ground down to the elevation `z_bot`, with `picture` on
    /// it — the picture's `u` is `u0` at the line's start and `u1` at its end,
    /// its `v` is `v_top` at the elevation `z_top` and `v_bot` at `z_bot` —
    /// and the ground beside it, on the side the eye is, cut open down to
    /// `z_bot` for `reach` feet so that the wall is seen. (The trench is a
    /// rectangle along the line's first point to its last: a line with bends
    /// stands a little inside or outside it.) It takes the place of any other
    /// cut. False for a line of no length, or scales that say nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn set_strip(&mut self, picture: web_sys::ImageBitmap, line: &[f64], u0: f32, u1: f32, z_top: f64, v_top: f32, z_bot: f64, v_bot: f32, reach: f64) -> bool {
        let Some(w) = self.world.as_ref() else { return false };
        let pts: Vec<[f64; 2]> = line.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        let (Some(a), Some(b)) = (pts.first().copied(), pts.last().copied()) else { return false };
        let run = (b[0] - a[0]).hypot(b[1] - a[1]);
        if pts.len() < 2 || !(run > 1.0) || !(z_top > z_bot) || !(reach > 0.0) || pts.iter().flatten().any(|v| !v.is_finite()) {
            return false;
        }
        // the ground along the line every ten feet, as the view has it now
        let lands = Lands(&w.sources, 1.0);
        let mut along: Vec<[f64; 3]> = Vec::new();
        for s in pts.windows(2) {
            let len = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
            let n = (len / 10.0).ceil().max(1.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                let (x, y) = (s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t);
                along.push([x, y, lands.height(x, y).unwrap_or(f64::NAN)]);
            }
        }
        along.push([b[0], b[1], lands.height(b[0], b[1]).unwrap_or(f64::NAN)]);
        let corners = strip::corners(&along, [w.origin.x, w.origin.y], strip::Scale { u: [u0, u1], z: [z_top, z_bot], v: [v_top, v_bot] });
        if !self.strip.put(&self.device, &self.queue, &self.globals, &corners, picture) {
            return false;
        }
        self.trench = Some((Cut { rect: [0.0; 4], pivot: a, axis: [(b[0] - a[0]) / run, (b[1] - a[1]) / run], level: true, value: z_bot }, [run, reach]));
        self.face_trench();
        self.dirty = true;
        true
    }

    /// The trench beside a standing section is on the eye's side of its line —
    /// whichever that now is: the wall is seen from where it is looked at. It
    /// reaches a few feet past the line on the other side too, so that the
    /// ragged edge the ground's own mesh gives a cut that lies across it is
    /// behind the wall, not in front.
    fn face_trench(&mut self) {
        let eye = self.rig.cam.eye();
        let Some((c, [run, reach])) = self.trench.as_mut().map(|t| (&mut t.0, t.1)) else { return };
        let left = c.axis[0] * (eye.y - c.pivot[1]) - c.axis[1] * (eye.x - c.pivot[0]) >= 0.0;
        let (back, pad) = (6.0, 15.0);
        c.rect = if left { [-pad, -back, run + pad, reach] } else { [-pad, -reach, run + pad, back] };
    }

    /// Take the standing section away and close its trench. False if none stood.
    pub fn clear_strip(&mut self) -> bool {
        let stood = self.strip.clear();
        if stood || self.trench.is_some() {
            self.trench = None;
            self.dirty = true;
        }
        // the holes its wall drew have their columns again
        self.holes.set_away(&[]);
        self.water.set_away(&[]);
        stood
    }

    /// The holes a standing section draws on its wall, by where they are
    /// (`x, y` pairs, world feet). A hole is drawn once: while the section
    /// stands those are on its wall, at their stations, and their columns are
    /// not drawn; every other hole keeps its column. False if no section stands.
    pub fn set_strip_holes(&mut self, xy: &[f64]) -> bool {
        if self.strip.count().is_none() {
            return false;
        }
        self.holes.set_away(xy);
        self.water.set_away(xy);
        self.dirty = true;
        true
    }

    /// The holes standing in the ground as columns: `{"arrived", "holes": how
    /// many the pack has, "layers": {layer: how many of them are its},
    /// "drawn": how many are drawn now, "prisms": in how many prisms (a band
    /// each, and the collars), "away": how many a standing section has taken
    /// onto its wall, "ghost": whether what the ground hides of them is drawn
    /// over it (the view is tilted)}`.
    pub fn columns(&self) -> String {
        let (drawn, prisms, away) = self.holes.count();
        let layers: serde_json::Map<String, serde_json::Value> = self.holes.table().map(|c| c.layers.iter().enumerate().map(|(i, l)| (l.clone(), serde_json::json!(c.holes.iter().filter(|h| h.layer as usize == i).count()))).collect()).unwrap_or_default();
        serde_json::json!({ "arrived": self.holes.table().is_some(), "holes": self.holes.table().map_or(0, |c| c.holes.len()), "layers": layers, "drawn": drawn, "prisms": prisms, "away": away, "ghost": self.holes.ghosted && prisms > 0 }).to_string()
    }

    /// What the holes' columns show: a metal the laboratory found, by its symbol
    /// (`"Hg"`), or — an empty word — what was logged down each. False if none
    /// of the tables that are here has that metal.
    pub fn set_metal(&mut self, metal: &str) -> bool {
        self.dirty = true;
        self.holes.set_metal(Some(metal).filter(|m| !m.is_empty()))
    }

    /// Whether the ground is seen through while something in it is looked at
    /// (a metal down the holes, the bottom of the waste); and whether a layer
    /// that has a surface under the ground is drawn there, or laid on the ground.
    pub fn set_under(&mut self, see: bool, sunk: bool) {
        self.dirty |= (see, sunk) != (self.under.see, self.under.sunk);
        (self.under.see, self.under.sunk) = (see, sunk);
    }

    /// What is under the ground as it is shown: `{"metal": its symbol or null,
    /// "scale": {"level", "lo", "hi", "under", "over"} once its tables are
    /// here, "count": the samples of it in the holes that are on, "waiting":
    /// whether a table is still on its way, "see", "sunk", "through": how much
    /// of the ground the last frame let through, "surface": how much of the
    /// surface under it that frame drew, "triangles"}`.
    pub fn underground(&self) -> String {
        let s = self.holes.scale(|id| self.layers.drawn(id));
        serde_json::json!({
            "metal": self.holes.metal(), "scale": s.map(|s| s.0), "count": s.map(|s| s.1), "waiting": !self.holes.lacking(|id| self.layers.drawn(id)).is_empty(),
            "see": self.under.see, "sunk": self.under.sunk, "through": self.under.through, "surface": self.under.drawn, "triangles": self.under.triangles(),
        }).to_string()
    }

    /// Where a pointer (pointer pixels) meets the surface under the ground, if
    /// that is drawn there: `[x, y, elevation]`; nothing where it does not, or
    /// where the ground hides it and is not seen through.
    pub fn under_at(&self, x: f64, y: f64) -> Vec<f64> {
        let (o, d) = self.rig.cam.ray(DVec2::new(x, y), self.rig.size());
        let zs = self.cfg.z_scale as f64;
        self.under.hit(o, d.normalize(), zs).map_or(Vec::new(), |p| vec![p.x, p.y, p.z / zs])
    }

    /// Where a point of the world is on the view: `[x, y]` in pointer pixels
    /// (`z` an elevation, feet), then 1 when it is in front of the eye.
    pub fn screen_of(&self, x: f64, y: f64, z: f64) -> Vec<f64> {
        let (at, front) = self.rig.cam.project(DVec3::new(x, y, z * self.cfg.z_scale as f64), self.rig.size());
        vec![at.x, at.y, front as u32 as f64]
    }

    /// The standing section: how many corners its wall has, 0 when none stands.
    pub fn strip(&self) -> u32 {
        self.strip.count().unwrap_or(0)
    }

    /// A storm conduit as it is drawn in the ground, by its id: `{"size_ft", "size_known", "depth_known", "from_ft",
    /// "to_ft": the inverts at its ends, "cover_ft"}`; "" for one that is not (or before the pipes have arrived).
    pub fn pipe(&self, id: &str) -> String {
        self.mains.table().and_then(|t| t.pipes.iter().find(|p| p.id == id)).map_or(String::new(), |p| {
            let low = |q: Option<&[f64; 3]>| q.map(|q| q[2] - p.size_ft / 2.0);
            serde_json::json!({ "size_ft": p.size_ft, "size_known": p.size_known, "depth_known": p.depth_known, "from_ft": low(p.pts.first()), "to_ft": low(p.pts.last()), "cover_ft": sbmm_core::pipes::COVER, "next": p.next.map(|k| self.mains.table().map(|t| t.pipes[k].id.clone())) }).to_string()
        })
    }

    /// Water running in the storm pipes: `{"<conduit>": how full, 0 to 1, …}`; nothing, or `{}`, and they are dry.
    pub fn run_pipes(&mut self, json: &str) -> bool {
        let list: Vec<(String, f32)> = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(json).unwrap_or_default().into_iter().filter_map(|(k, v)| Some((k, v.as_f64()? as f32))).collect();
        self.dirty = true;
        self.mains.run(&list)
    }

    /// The site's still water as the survey found it: `[{"name", "level", "ring": [[x, y], …], "at": [x, y]}, …]`
    /// (`at` = the place in it furthest from its shore).
    pub fn still_water(&self) -> String {
        let list: Vec<serde_json::Value> = self.world.as_ref().map(|w| w.still.bodies().map(|(p, at)| serde_json::json!({ "name": p.name, "level": p.level, "ring": p.ring, "at": at })).collect()).unwrap_or_default();
        serde_json::Value::Array(list).to_string()
    }

    /// Stand water at another level than the survey found it at: `[{"at": [x, y], "level", "rings": [[[x, y], …], …]}, …]`,
    /// each a body of water by a place in it, the level, and how far it reaches at the most it will be raised to (so that
    /// one level after another is only a number); an empty list, or nothing, puts all of it back. False if it cannot be read.
    pub fn raise_water(&mut self, json: &str) -> bool {
        let xy = |p: &serde_json::Value| Some([p[0].as_f64()?, p[1].as_f64()?]);
        let list = if json.trim().is_empty() { serde_json::json!([]) } else { serde_json::from_str(json).unwrap_or_default() };
        let (Some(list), Some(w)) = (list.as_array(), self.world.as_mut()) else { return false };
        let to: Option<Vec<sbmm_core::ponds::Raised>> = list
            .iter()
            .map(|r| Some(sbmm_core::ponds::Raised { at: xy(&r["at"])?, level: r["level"].as_f64()?, rings: r["rings"].as_array()?.iter().map(|q| q.as_array().into_iter().flatten().filter_map(xy).collect()).collect() }))
            .collect();
        let Some(to) = to else { return false };
        if w.still.raise(to) {
            meadow::write(&self.queue, &w.ponds, &w.still.of, w.still.w as u32, w.still.h as u32, 1);
        }
        self.dirty = true;
        true
    }

    /// Close the ground again. False if it was not cut.
    pub fn clear_cut(&mut self) -> bool {
        self.dirty |= self.cut.is_some();
        self.cut.take().is_some()
    }

    /// The cut and the model under it: `{"cut": {"rect", "level", "value"} | null,
    /// "volume": {"rect", "size", "deep_ft"} | null}`.
    pub fn cut(&self) -> String {
        serde_json::json!({
            "cut": self.cut.map(|c| serde_json::json!({ "rect": [c.pivot[0] + c.rect[0], c.pivot[1] + c.rect[1], c.pivot[0] + c.rect[2], c.pivot[1] + c.rect[3]], "level": c.level, "value": c.value })),
            // a standing section's trench: its rectangle in its own frame (x along `axis` from `pivot`)
            "trench": self.trench.map(|(c, _)| serde_json::json!({ "rect": c.rect, "level": c.level, "value": c.value, "axis": c.axis, "pivot": c.pivot })),
            "volume": self.volume.as_ref().map(|v| serde_json::json!({ "rect": v.rect, "size": v.size, "deep_ft": v.deep })),
        })
        .to_string()
    }

    /// Take a layer's worked-out grid away. False if it had none.
    pub fn clear_grid(&mut self, id: &str) -> bool {
        self.dirty = true;
        self.layers.clear_grid(id)
    }

    /// What the layers of values that are on say at a point of the ground
    /// (world feet): `[{"layer": id, "label", "value": number, "unit", "along":
    /// how far along the layer's scale, 0 to 1, "name": what kind of thing,
    /// for a layer of kinds, "exact": whether the value is the number itself}]`, or nothing at all where none says
    /// anything. A value is its step's — good to a 254th of the layer's scale, and at either end of it "this or
    /// beyond" — unless the layer was handed numbers (an analysis's answer): then it is read between them.
    pub fn values_at(&self, x: f64, y: f64) -> String {
        let found = self.layers.values_at(x, y);
        // the water under it, while the table is drawn: said in words, since it is two numbers
        let water = self.water_at(x, y);
        let water = (water.len() == 4).then(|| {
            let deep = water[3] - water[0];
            let said = if deep.is_nan() || deep > 0.05 { format!("water {:.1} ft down, at {:.1} ft", deep, water[0]) } else { format!("water at the ground, {:.1} ft", water[0]) };
            serde_json::json!({ "layer": gwater::TABLE, "label": "Water table", "value": water[0], "unit": "ft", "along": 0.5, "exact": true, "name": said })
        });
        if found.is_empty() && water.is_none() {
            return String::new();
        }
        let one = |(i, v, exact): (usize, f64, bool)| {
            let d = &self.layers.list[i].decl;
            let s = d.values.as_ref().expect("found by its values");
            serde_json::json!({ "layer": d.id, "label": d.label, "value": v, "unit": s.unit, "along": s.along(v), "exact": exact, "name": s.name_of(v as u8).filter(|_| s.kinds()) })
        };
        serde_json::Value::Array(found.into_iter().map(one).chain(water).collect()).to_string()
    }

    /// How far the trees' levels of detail reach, as a share of what a GPU is
    /// given (1): less on a renderer that counts triangles.
    pub fn set_tree_detail(&mut self, detail: f64) {
        self.forest.detail = detail.clamp(0.1, 4.0);
        self.dirty = true;
    }

    /// Show only the trees of a least height, feet (0: every tree): the others are not drawn, cast nothing and are
    /// not picked. Kept for a table that has not arrived.
    pub fn set_tree_least(&mut self, ft: f32) {
        self.forest.set_least(ft);
        self.dirty = true;
    }

    /// The trees shown, counted: `{"least": ft, "trees": of how many, "tallest": ft, "shown": [broadleaf, conifer,
    /// brush]}`; empty until their table has arrived.
    pub fn tree_stand(&self) -> String {
        let Some(list) = self.forest.list() else { return String::new() };
        let tallest = list.iter().map(|t| t.h).fold(0.0f32, f32::max);
        serde_json::json!({ "least": self.forest.least(), "trees": list.len(), "tallest": (tallest as f64 * 10.0).round() / 10.0, "shown": sbmm_core::trees::by_form(list, self.forest.least()) }).to_string()
    }

    /// The trees shown as a table (CSV); empty until their table has arrived.
    pub fn tree_csv(&self) -> String {
        self.forest.list().map_or(String::new(), |l| sbmm_core::trees::csv(l, self.forest.least()))
    }

    /// Whether water moves: a raindrop's run carries beads of light downhill,
    /// and its legs through the pipes march. Off, each is the line it is.
    pub fn set_flow(&mut self, on: bool) {
        self.flow = on;
        self.crew.moves = on;
        self.dirty = true;
    }

    /// Have the next frame drawn though nothing has changed. A picture of the
    /// view is read off the canvas in the breath after a frame, and an idle
    /// view draws none.
    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// Whether the view goes on changing by itself: water moves and some of it
    /// is drawn. The page then asks for a frame at the animation's own pace;
    /// with nothing to move, a view at rest draws nothing.
    pub fn flowing(&self) -> bool {
        (self.flow && (self.layers.flows() || self.raining() > 0.0 || (self.layers.drawn(gwater::TABLE) && self.water.flows()))) || self.mains.running() || self.crew.acting()
    }

    /// A layer's picture has arrived (a drawing sheet, key `i/…`), decoded by
    /// the browser: an array of ImageBitmaps, the picture and each smaller copy
    /// of it, largest first. False if no layer wanted it.
    pub fn put_picture(&mut self, key: &str, levels: js_sys::Array) -> bool {
        let levels: Vec<web_sys::ImageBitmap> = levels.iter().filter_map(|v| v.dyn_into().ok()).collect();
        self.dirty = true;
        self.layers.put_picture(&self.device, &self.queue, &self.globals, &self.reach, key, levels)
    }

    /// The names of a layer's features as a JSON array, in feature order; `[]`
    /// until its geometry has arrived.
    pub fn feature_names(&self, id: &str) -> String {
        let names = self.layers.find(id).and_then(|i| self.layers.feature_names(i)).unwrap_or_default();
        serde_json::to_string(&names).unwrap_or_else(|_| "[]".into())
    }

    /// Where a layer's point features are: `[x, y]` a feature, flat, in feature
    /// order (NaN for one that is not a point); empty until its geometry has arrived.
    pub fn feature_points(&self, id: &str) -> Vec<f64> {
        self.layers.find(id).and_then(|i| self.layers.feature_points(i)).unwrap_or_default()
    }

    /// The layers whose names want drawing: loaded, named, and with no picture
    /// of their names yet (the engine's own unlisted layers among them).
    pub fn unnamed(&self) -> Vec<String> {
        (0..self.layers.list.len()).filter(|&i| self.layers.label_texts(i).is_some()).map(|i| self.layers.list[i].decl.id.clone()).collect()
    }

    /// The names a layer wants drawn and has no picture of yet, as a JSON array
    /// of `[name, style]` (empty when there is nothing to do; the styles are
    /// `catalog::Naming`'s). The page draws them and answers with
    /// `put_label_atlas`.
    pub fn label_texts(&self, id: &str) -> String {
        let texts = self.layers.find(id).and_then(|i| self.layers.label_texts(i)).unwrap_or(&[]);
        serde_json::to_string(texts).unwrap_or_else(|_| "[]".into())
    }

    /// Where the page's own panels are over the view: `[x, y, width, height]`
    /// each, CSS pixels. No name is placed under one.
    pub fn set_obstacles(&mut self, rects: &[f32]) {
        let was = sbmm_core::rig::free_band(self.rig.size(), &self.layers.blocked);
        let across = sbmm_core::rig::free_span(self.rig.size(), &self.layers.blocked);
        self.layers.blocked = rects.chunks_exact(4).map(|r| [r[0], r[1], r[0] + r[2], r[1] + r[3]]).collect();
        self.dirty = true;
        // the whole site, where it was last framed: again, in what there is of the view now
        if (across != sbmm_core::rig::free_span(self.rig.size(), &self.layers.blocked) || was != sbmm_core::rig::free_band(self.rig.size(), &self.layers.blocked)) && !self.rig.on_foot() && !self.rig.is_carried() {
            let c = &self.rig.cam;
            if self.at_home.is_some_and(|h| (c.target.x - h.0).abs() < 1.0 && (c.target.y - h.1).abs() < 1.0 && (c.range - h.2).abs() < 1.0 && self.rig.is_plan()) {
                self.go_home(Some(0.0));
                return;
            }
        }
        // a sheet has come over the place being looked at, or gone: the place is framed in what can be seen
        if sbmm_core::rig::free_band(self.rig.size(), &self.layers.blocked) != was {
            if let Some((id, feature)) = self.framed.clone() {
                self.frame_place(&id, feature);
            } else if let Some((id, feature)) = self.sighted.clone() {
                self.bring_in_sight(&id, feature);
            }
        }
    }

    /// The names on the last drawn frame: `[{layer, name, box}]`, the box as
    /// `[centre x, centre y, width, height]` in CSS pixels.
    pub fn labels(&self) -> String {
        self.layers.labels_json()
    }

    /// The picture of a layer's names: `rects` is `[x, y, w, h]` per name, in
    /// the picture's pixels and in the order `label_texts` gave the names;
    /// `scale` is how many of those pixels make a CSS pixel.
    pub fn put_label_atlas(&mut self, id: &str, picture: web_sys::ImageBitmap, rects: &[f32], scale: f32) {
        if let Some(i) = self.layers.find(id) {
            self.layers.put_label_atlas(&self.device, &self.queue, &self.globals, i, picture, rects, scale);
            self.dirty = true;
        }
    }

    /// Draw some layers over one another in an order of the user's: the one over the rest first. They share out the
    /// places they hold among them and no other layer moves; where two overlap, the one drawn over is the one picked.
    /// (Pictures lie under all linework and symbols stand over it, as they always do: the order is among like and like.)
    /// False if that is how they are drawn already.
    pub fn order_layers(&mut self, top_down: Vec<String>) -> bool {
        let done = self.layers.order(&top_down);
        self.dirty |= done;
        done
    }

    /// The layer tree as JSON: `{groups: [{id, label}], layers: [{id, group, sub,
    /// label, on, opacity, loaded, features, classes: [{name, stroke, fill, point}],
    /// picture, trees}]}`. `picture` is whether a layer's picture has arrived (null
    /// for a layer with none); `values` a layer of values' scale (`lo`, `hi`, `log`,
    /// `unit`, `stops`) and whether its grid has `arrived`; `trees` how many trees a layer of trees has (-1
    /// until their table has arrived; null for any other layer); `solids` the same
    /// for a layer of things built (the buildings in triangles, the fences in
    /// posts, the power poles one by one); `logs` the key
    /// prefix under which a layer's features have their boring logs; `metals`
    /// the key of the table its features' laboratory results are in; `usual`
    /// what the pack declares it as, `[on (1 or 0), opacity]`.
    pub fn layers(&self) -> String {
        // listed in the catalog's order, whatever order they are drawn in
        let mut listed: Vec<(usize, &layers::Layer)> = self.layers.list.iter().enumerate().filter(|(_, l)| !layers::unlisted(&l.decl.id)).collect();
        listed.sort_by_key(|(_, l)| l.seat);
        let layers: Vec<serde_json::Value> = listed
            .into_iter()
            .map(|(i, l)| {
                serde_json::json!({
                    "id": l.decl.id, "group": l.decl.group, "sub": l.decl.sub, "label": l.decl.label,
                    "on": l.on, "opacity": (l.opacity as f64 * 1000.0).round() / 1000.0, "loaded": self.layers.loaded(i).is_some(), "features": self.layers.loaded(i),
                    "provenance": l.decl.provenance, "props": l.decl.props, "picture": self.layers.pictured(i), "model": l.decl.model, "worked": l.decl.worked, "values": l.decl.values.as_ref().map(|v| serde_json::json!({ "arrived": self.layers.valued(i) == Some(true), "lo": v.lo, "hi": v.hi, "log": v.log, "unit": v.unit, "stops": v.stops, "names": v.names })), "trees": l.decl.trees.as_ref().map(|_| self.forest.count().map_or(-1, |n| n as i64)),
                    "solids": l.decl.solids.as_deref().map(|key| {
                        let (posts, poles) = self.upright.count();
                        let n = if key == FENCES { posts } else if key == POLES { poles } else { self.built.count() };
                        n.map_or(-1, |n| n as i64)
                    }),
                    "logs": l.decl.logs,
                    "metals": l.decl.metals,
                    "sheet": l.decl.sheet.as_ref().map(|_| self.cap.lacking().map_or(1, |_| -1)),
                    "columns": l.decl.columns.as_ref().map(|_| self.holes.table().map_or(-1, |c| c.holes.iter().filter(|h| c.layers[h.layer as usize] == l.decl.id).count() as i64)),
                    "classes": l.decl.classes,
                    "away": (0..l.decl.classes.len().min(16)).filter(|c| l.away >> c & 1 == 1).collect::<Vec<_>>(),
                    "tints": l.tints,
                    "usual": [l.decl.on as u8 as f64, (l.decl.opacity.unwrap_or(1.0) as f64 * 1000.0).round() / 1000.0],
                })
            })
            .collect();
        serde_json::json!({ "groups": self.layers.groups, "layers": layers }).to_string()
    }

    /// Switch a layer on or off and set its opacity (0..1). False if there is no such layer.
    pub fn set_layer(&mut self, id: &str, on: bool, opacity: f32) -> bool {
        let Some(i) = self.layers.find(id) else { return false };
        self.layers.set(&self.queue, i, on, opacity.clamp(0.0, 1.0));
        self.trees_that_stand();
        // the runs' pipes and ponds go with the runs
        if let Some(w) = self.layers.find(layers::WATER).filter(|_| id == layers::WORK) {
            self.layers.set(&self.queue, w, on, opacity.clamp(0.0, 1.0));
        }
        self.dirty = true;
        true
    }

    /// A layer of the pack worked out again (the drainage map, for storm
    /// drains in another state) takes the pack's place: `decl` is the layer's
    /// declaration as the catalog has one, `geom` its geometry as a `v/…`
    /// chunk. `own` says it was worked out here (the pack's chunk of that key,
    /// should it arrive later, is then not taken); false puts the pack's own back.
    /// False if there is no layer of that name.
    pub fn replace_layer(&mut self, decl: &str, geom: &[u8], own: bool) -> Result<bool, JsValue> {
        let decl: sbmm_core::catalog::LayerDecl = serde_json::from_str(decl).map_err(js_err)?;
        let done = self.layers.replace(&self.device, &self.queue, decl, geom, own).map_err(js_err)?;
        self.dirty |= done;
        Ok(done)
    }

    /// Put one class of a layer away (`on` false: it is not drawn, named or
    /// picked) or bring it back, and draw it in another colour (`"#rrggbb"`) or
    /// its own (`""`). False if there is no such layer or class.
    pub fn set_class(&mut self, id: &str, class: u32, on: bool, colour: &str) -> bool {
        let Some(i) = self.layers.find(id) else { return false };
        let done = self.layers.set_class(&self.queue, i, class as usize, on, (!colour.is_empty()).then_some(colour));
        self.dirty |= done;
        // a kind of the user's own features put away takes what stands beside it — a run's ponds, a fence's swath — with it
        if done && id == layers::WORK {
            self.sync_work();
        }
        done
    }

    /// What is under a pixel, in the layers that are on: JSON `[{layer, label,
    /// feature, name, px, inside, props}]`, nearest linework first, then what the
    /// point is only inside. Empty over the sky.
    pub fn pick_features(&self, x: f64, y: f64) -> String {
        let Some(w) = self.world.as_ref() else { return "[]".into() };
        let cam = &self.rig.cam;
        let (o, d) = cam.ray(DVec2::new(x, y), self.rig.size());
        let ground = Lands(&w.sources, self.cfg.z_scale).raycast(o, d);
        let mut out: Vec<serde_json::Value> = Vec::new();
        if let Some(p) = ground {
            // feet across one pointer pixel where the ray lands
            let depth = (p - o).dot(cam.basis()[2]);
            let ft_px = depth * 2.0 * (cam.fov_y() * 0.5).tan() / self.rig.size().y;
            let up = self.cap_hit(o, d, ground).map(|p| [p.x, p.y]);
            let found = self.layers.pick(p.x, p.y, ft_px * 7.0 * self.finger, cam.ft_per_px() * self.scale, [x as f32, y as f32], up);
            out.extend(found.iter().map(|f| {
                let l = &self.layers.list[f.layer].decl;
                // `px` is how far the pointer is from the feature's linework, or null when it is only inside it
                let px = f.distance.is_finite().then(|| f.distance / ft_px);
                serde_json::json!({ "layer": l.id, "label": l.label, "feature": f.feature, "name": f.label, "px": px, "inside": f.inside, "props": l.props })
            }));
        }
        // what STANDS in front of that ground, while it is shown: a building, a tree — the nearer
        // first. After everything on the ground, and only ever "inside": where trees stand they
        // are under every pointer, and a hover names none of them.
        let far = ground.map_or(f64::INFINITY, |p| (p - o).length());
        let (dn, zs) = (d.normalize(), self.cfg.z_scale as f64);
        let (ro, rd) = ([o.x, o.y, o.z], [dn.x, dn.y, dn.z]);
        let mut standing: Vec<(f64, serde_json::Value)> = Vec::new();
        if let Some((layer, _, true)) = self.layers.solid(BUILDINGS) {
            if let Some((i, at, t)) = self.built.pick(ro, rd, zs, far) {
                let l = &self.layers.list[layer].decl;
                standing.push((at, serde_json::json!({
                    "layer": l.id, "label": l.label, "feature": i, "name": t.label, "px": null, "inside": true, "props": null,
                    "building": { "x": t.at[0], "y": t.at[1], "ground_ft": t.ground_ft, "height_ft": t.height_ft, "eave_ft": t.eave_ft, "area_ft2": t.area_ft2 },
                })));
            }
        }
        if let Some((layer, _, true)) = self.layers.trees().filter(|_| self.tree_fade() > 0.0 && self.under.through == 0.0) {
            if let Some((i, at, t)) = self.forest.pick(ro, rd, zs, far) {
                let l = &self.layers.list[layer].decl;
                let form = sbmm_core::trees::form_name(t.form);
                standing.push((at, serde_json::json!({
                    "layer": l.id, "label": l.label, "feature": i, "name": format!("{form} · {} ft", (t.h as f64).round()), "px": null, "inside": true, "props": null,
                    "tree": { "x": t.x, "y": t.y, "ground_ft": t.z, "height_ft": t.h, "crown_ft": t.r * 2.0, "form": form },
                })));
            }
        }
        // (a pole is thin: a few pixels beside it is on it)
        let px = 2.0 * (cam.fov_y() * 0.5).tan() / self.rig.size().y;
        if let Some((layer, _, true)) = self.layers.solid(POLES) {
            if let Some((what, at, all)) = self.upright.pick_pole(ro, rd, zs, far, px * 4.0 * self.finger) {
                use sbmm_core::standing::{Hung, FROM_SITE_LIDAR, FROM_USGS_LIDAR};
                let l = &self.layers.list[layer].decl;
                standing.push((at, match what {
                    Hung::Pole(i) => {
                        let p = &all.list[i];
                        let from = match p.from { FROM_SITE_LIDAR => Some("site"), FROM_USGS_LIDAR => Some("usgs"), _ => None };
                        serde_json::json!({
                            "layer": l.id, "label": l.label, "feature": i, "name": "Power pole", "px": null, "inside": true, "props": null,
                            "pole": { "x": p.p[0], "y": p.p[1], "ground_ft": p.p[2], "height_ft": p.h, "from": from },
                        })
                    }
                    Hung::Wire(i, along) => {
                        let (q, p) = (&all.wires[i], all.wires[i].at(along));
                        let ends = q.poles.map(|k| all.list[k as usize].p);
                        serde_json::json!({
                            "layer": l.id, "label": l.label, "feature": all.list.len() + i, "name": "Wire", "px": null, "inside": true, "props": null,
                            "wire": { "x": p[0], "y": p[1], "ground_ft": Sure(&w.sources).height(p[0], p[1]), "elev_ft": p[2], "span_ft": (ends[1][0] - ends[0][0]).hypot(ends[1][1] - ends[0][1]), "sag_ft": q.down, "seen": q.seen, "off_ft": q.rms, "band_ft": q.band },
                        })
                    }
                }));
            }
        }
        standing.sort_by(|a, b| a.0.total_cmp(&b.0));
        // a fence is seen through: what stands behind it is offered before it
        if let Some((layer, _, true)) = self.layers.solid(FENCES) {
            if let Some((m, line)) = self.upright.pick_fence(ro, rd, zs, far) {
                let l = &self.layers.list[layer].decl;
                standing.push((m.at, serde_json::json!({
                    "layer": l.id, "label": l.label, "feature": m.line, "name": "Fence", "px": null, "inside": true, "props": null,
                    "fence": { "x": m.p[0], "y": m.p[1], "ground_ft": m.p[2], "height_ft": sbmm_core::standing::FENCE_FT, "length_ft": line.drawn_ft, "stood_ft": line.stood_ft },
                })));
            }
        }
        // a hole's COLUMN, once the view is tilted. It is seen through the ground, and through a tree or a roof
        // in front of it, so none of them hides it from the pointer either. It is its hole — the feature its
        // symbol on the ground is — with how far down the hole the pointer is, and what the hole is there;
        // and being a thin thing pointed at on purpose, it is offered like linework: by how near the pointer is.
        if self.tree_fade() > 0.0 {
            let fwd = cam.basis()[2];
            let px_ft = 2.0 * (cam.fov_y() * 0.5).tan() / self.rig.size().y;
            if let Some((hit, h, layer)) = self.holes.pick(ro, rd, [fwd.x, fwd.y, fwd.z], zs, px_ft, COLUMN_REACH_PX, f64::INFINITY) {
                if let Some(l) = self.layers.find(layer).map(|i| &self.layers.list[i].decl) {
                    let (key, word, rgb) = sbmm_core::columns::CLASSES[hit.class as usize];
                    // while the columns show a metal: the sample there, as the laboratory wrote it
                    let metal = self.holes.said(h, hit.depth).map(|s| serde_json::json!({
                        "metal": self.holes.metal(), "word": s.word, "duplicate": s.duplicate, "over": s.over, "colour": format!("#{:02X}{:02X}{:02X}", s.rgb[0], s.rgb[1], s.rgb[2]),
                        "under": matches!(s.read, Some(sbmm_core::metals::Read::Under(_))), "top": s.sample.map(|q| q.0), "base": s.sample.map(|q| q.1), "sample": s.sample.map(|q| q.2.as_str()),
                    }));
                    let entry = serde_json::json!({
                        "layer": l.id, "label": l.label, "feature": h.feature, "name": h.name, "px": hit.px, "inside": false, "props": l.props, "metal": metal,
                        "column": { "x": h.x, "y": h.y, "ground_ft": h.z, "depth_ft": h.depth, "at_ft": hit.depth, "class": key, "word": word, "colour": format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]) },
                    });
                    // (its symbol, if that was under the pointer too, is the same thing: said once)
                    out.retain(|f| !(f["layer"] == l.id.as_str() && f["feature"] == h.feature));
                    let at = out.iter().position(|f| f["px"].as_f64().is_none_or(|px| px > hit.px)).unwrap_or(out.len());
                    out.insert(at, entry);
                }
            }
            // a well, as the pipe it is: the same offer, in its own words
            if let Some((w, at_ft, px, word, colour)) = self.water.pick(ro, rd, [fwd.x, fwd.y, fwd.z], zs, px_ft, COLUMN_REACH_PX) {
                if let Some(l) = self.layers.list.iter().map(|l| &l.decl).find(|l| l.id.starts_with(gwater::WELLS)) {
                    let entry = serde_json::json!({
                        "layer": l.id, "label": l.label, "feature": w.feature, "name": w.name, "px": px, "inside": false, "props": l.props,
                        "column": { "x": w.x, "y": w.y, "ground_ft": w.ground, "depth_ft": w.foot().map(|f| w.ground - f), "at_ft": at_ft, "class": "well", "word": word, "colour": colour },
                    });
                    out.retain(|f| !(f["layer"] == l.id.as_str() && f["feature"] == w.feature));
                    let at = out.iter().position(|f| f["px"].as_f64().is_none_or(|q| q > px)).unwrap_or(out.len());
                    out.insert(at, entry);
                }
            }
        }
        out.extend(standing.into_iter().map(|s| s.1));
        serde_json::Value::Array(out).to_string()
    }

    /// Is this a moment for heavy work — a layer's geometry going in, linework
    /// reduced to a new level? The view is at rest, or has been moving so long
    /// that waiting for it is the worse choice. A late frame is only seen when
    /// something is moving, so that is when none may be late.
    pub fn calm(&self) -> bool {
        // (a wheel turned a notch at a time, a drag put down and taken up again: between two of those it is not at rest)
        (!self.moving && self.last - self.moved_at > REST_MS) || (self.moving && self.last - self.moving_since > PATIENCE_MS)
    }

    /// Whether it has been at rest for a moment: for what can wait as long as it takes, which is anything nobody asked for by name.
    pub fn resting(&self) -> bool {
        !self.moving && self.last - self.moved_at > REST_MS
    }

    /// The file a chunk is kept under, for the page to fetch one the engine does not ask for (attributes).
    pub fn chunk_name(&self, key: &str) -> Option<String> {
        self.world.as_ref().and_then(|w| w.names.get(key).cloned())
    }

    /// Every file the pack is kept in, once each: what an offline copy has to hold.
    pub fn chunk_files(&self) -> Vec<String> {
        let mut all: Vec<String> = self.world.iter().flat_map(|w| w.names.values().cloned()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// For each ground: `[patches, height tiles, image tiles, levels drawn as a bit mask]`.
    pub fn sources(&self) -> Vec<f64> {
        let mut out = Vec::new();
        for s in self.world.iter().flat_map(|w| w.sources.iter()) {
            out.extend_from_slice(&[s.count as f64, s.ground.resident() as f64, s.pager.resident() as f64, s.levels as f64]);
        }
        out
    }

    /// What the last frame asked for, most wanted first: `"<key> <file name>"`.
    pub fn wanted(&self) -> Vec<String> {
        self.world.as_ref().map(|w| w.wanted.clone()).unwrap_or_default()
    }

    // ---- the camera -------------------------------------------------------

    fn with_ground<R>(&mut self, f: impl FnOnce(&mut Rig, &dyn Surface) -> R) -> R {
        self.dirty = true;
        match self.world.as_ref() {
            Some(w) => f(&mut self.rig, &stand::Treads(w, self.cfg.z_scale, &self.built)),
            None => f(&mut self.rig, &NoGround),
        }
    }

    /// A pointer gesture, in pointer pixels and milliseconds on the event's own clock.
    /// `kind`: 0 grab the ground, 1 drag it, 2 let go, 3 begin an orbit, 4 orbit.
    pub fn pointer(&mut self, kind: u32, x: f64, y: f64, t_ms: f64) {
        let (p, t) = (DVec2::new(x, y), t_ms / 1000.0);
        self.framed = None;
        self.sighted = None;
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
        self.framed = None;
        self.sighted = None;
        self.with_ground(|rig, s| rig.zoom(DVec2::new(x, y), amount, s));
    }

    /// Two fingers: `begin` when they land, then their midpoint, spread and angle as they move.
    pub fn pinch(&mut self, begin: bool, x: f64, y: f64, spread: f64, angle: f64) {
        self.framed = None;
        self.sighted = None;
        self.with_ground(|rig, s| if begin { rig.pinch_begin(DVec2::new(x, y), spread, angle, s) } else { rig.pinch_move(DVec2::new(x, y), spread, angle) });
    }

    /// Fly to a pose. Any part given as NaN stays as it is; angles in degrees;
    /// `seconds` NaN lets the rig choose, 0 is at once.
    pub fn fly(&mut self, x: f64, y: f64, azimuth: f64, elevation: f64, range: f64, seconds: f64) {
        let some = |v: f64| (!v.is_nan()).then_some(v);
        self.framed = None;
        self.sighted = None;
        let target = (!x.is_nan() && !y.is_nan()).then(|| DVec3::new(x, y, self.rig.cam.target.z));
        let pose = Pose { target, azimuth: some(azimuth).map(f64::to_radians), elevation: some(elevation).map(f64::to_radians), range: some(range) };
        self.rig.fly_to(pose, some(seconds));
        self.dirty = true;
    }

    /// A diagnostic: the photograph under a point of the ground, per source —
    /// for each level of its pyramid, whether the pack has a tile there (`1`),
    /// and whether it is in memory (`2`), finest level first.
    pub fn image_at(&self, x: f64, y: f64) -> String {
        let mut out = Vec::new();
        for s in self.world.iter().flat_map(|w| &w.sources) {
            let ix = &s.pager.index;
            let mut levels = Vec::new();
            for z in ix.z_lo..=ix.z_hi {
                let t = 256.0 * (2.0f64).powi(z);
                let (dx, dy) = (x - ix.origin[0], y - ix.origin[1]);
                let state = if dx < 0.0 || dy < 0.0 {
                    0
                } else {
                    let id = sbmm_core::terrain::TileId { z, x: (dx / t) as u32, y: (dy / t) as u32 };
                    ix.has(id) as u32 + 2 * s.pager.is_resident(id) as u32
                };
                levels.push(format!("{z}:{state}"));
            }
            out.push(format!("{} [{}]", s.heights_name, levels.join(" ")));
        }
        out.join(" | ")
    }

    /// Fly to where a layer is, or one of its features (`feature` < 0: the whole
    /// layer), keeping the view's direction. False if the layer's geometry has
    /// not arrived.
    pub fn fly_to_layer(&mut self, id: &str, feature: i32) -> bool {
        let found = self.frame_place(id, feature);
        self.framed = found.then(|| (id.to_string(), feature));
        found
    }

    /// A feature is being looked at (its card is open): keep it in sight. If a
    /// sheet across the view is over it — the card itself, on a phone — or
    /// comes over it, the view moves, at the scale it has, to put it in the
    /// middle of what the sheet leaves. A feature already in sight is left
    /// where it is. Until the hand moves the view.
    pub fn keep_in_sight(&mut self, id: &str, feature: i32) -> bool {
        self.sighted = Some((id.to_string(), feature));
        self.bring_in_sight(id, feature)
    }

    /// True if the view was moved.
    fn bring_in_sight(&mut self, id: &str, feature: i32) -> bool {
        // a place the view is flying to frame is on its way into sight already
        if self.framed.is_some() || self.rig.on_foot() || self.rig.is_carried() {
            return false;
        }
        let Some(b) = self.layers.find(id).and_then(|i| self.layers.extent(i, (feature >= 0).then_some(feature as u32))) else { return false };
        let size = self.rig.size();
        let band = sbmm_core::rig::free_band(size, &self.layers.blocked);
        let at = DVec2::new((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        let Some(z) = self.world.as_ref().and_then(|w| Lands(&w.sources, self.cfg.z_scale).height(at.x, at.y)) else { return false };
        let (on, front) = self.rig.cam.project(DVec3::new(at.x, at.y, z), size);
        // nothing lies across the view, or the thing's middle is not on the view at all (a lake, a boundary,
        // a contour clicked at its edge): no sheet has covered it, and the view is left alone
        if (band[0] <= 0.0 && band[1] >= size.y) || !front || on.x < 0.0 || on.x > size.x || on.y < 0.0 || on.y > size.y {
            return false;
        }
        // in sight: within the band, a finger's width clear of its edges
        if on.y >= band[0] + 24.0 && on.y <= band[1] - 24.0 {
            return false;
        }
        // up or down only: it stays as far across the view as it was
        let ft_px = self.rig.cam.ft_per_px() * self.scale;
        let az = self.rig.cam.azimuth;
        let across = DVec2::new(az.cos(), -az.sin()) * ((on.x - size.x * 0.5) * ft_px);
        let look = sbmm_core::rig::look_for(at, (band[0] + band[1]) * 0.5 - size.y * 0.5, ft_px, az, self.rig.cam.elevation) - across;
        let zl = self.world.as_ref().and_then(|w| Lands(&w.sources, self.cfg.z_scale).height(look.x, look.y)).unwrap_or(self.rig.cam.target.z);
        self.rig.fly_to(Pose { target: Some(DVec3::new(look.x, look.y, zl)), azimuth: None, elevation: None, range: None }, None);
        self.dirty = true;
        true
    }

    /// The flight of `fly_to_layer`: the place in the middle of what can be
    /// seen of the view — where a sheet lies across the view (a card on a
    /// phone), the part clear of it.
    fn frame_place(&mut self, id: &str, feature: i32) -> bool {
        // (one of the user's own that is hidden has nothing on the view to frame: it is where its points are)
        let hidden = || (id == layers::WORK && feature >= 0).then(|| self.work.features().get(feature as usize)).flatten().filter(|f| f.hidden).map(|f| f.pts.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]));
        let Some(b) = self.layers.find(id).and_then(|i| self.layers.extent(i, (feature >= 0).then_some(feature as u32))).or_else(hidden).or_else(|| self.cap_extent(id)) else { return false };
        let size = self.rig.size();
        let band = sbmm_core::rig::free_band(size, &self.layers.blocked);
        let span = sbmm_core::rig::free_span(size, &self.layers.blocked);
        let (mut w, mut h) = (b[2] - b[0], b[3] - b[1]);
        // tilted, the box is seen from some side: give its diagonal room both ways
        if !self.rig.is_plan() {
            w = w.hypot(h);
            h = w;
        }
        // the box in the middle three fifths of what can be seen; a single point at a working scale
        let ft_px = (w / ((span[1] - span[0]) * 0.6)).max(h / ((band[1] - band[0]) * 0.6)).max(0.35);
        let range = self.rig.cam.range * ft_px / (self.rig.cam.ft_per_px() * self.scale);
        let at = DVec2::new((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
        let look = sbmm_core::rig::look_for(at, (band[0] + band[1]) * 0.5 - size.y * 0.5, ft_px, self.rig.cam.azimuth, self.rig.cam.elevation) - self.aside(span, self.rig.cam.azimuth, ft_px);
        let z = self.world.as_ref().and_then(|w| Lands(&w.sources, self.cfg.z_scale).height(look.x, look.y)).unwrap_or(self.rig.cam.target.z);
        self.rig.fly_to(Pose { target: Some(DVec3::new(look.x, look.y, z)), azimuth: None, elevation: None, range: Some(range) }, None);
        self.dirty = true;
        true
    }

    /// How far to the right of what is looked at the middle of the view is, in feet of ground, so that it stands in the
    /// middle of `span` (what the panel leaves of the view's width).
    fn aside(&self, span: [f64; 2], azimuth: f64, ft_px: f64) -> DVec2 {
        DVec2::new(azimuth.cos(), -azimuth.sin()) * (((span[0] + span[1]) - self.rig.size().x) * 0.5 * ft_px)
    }

    /// Fly to the whole site, in plan, north up.
    pub fn home(&mut self) {
        self.framed = None;
        self.sighted = None;
        self.go_home(None);
    }

    /// The whole site in the middle of what the page's panels leave of the view.
    fn go_home(&mut self, seconds: Option<f64>) {
        let Some((t, r)) = self.home else { return };
        let (size, blocked) = (self.rig.size(), &self.layers.blocked);
        let (span, band) = (sbmm_core::rig::free_span(size, blocked), sbmm_core::rig::free_band(size, blocked));
        // (as far off as it takes: the pose is one that fills the view's lesser side)
        let r = r * (size.x.min(size.y) / (span[1] - span[0]).min(band[1] - band[0])).clamp(1.0, 1.6);
        let ft_px = self.rig.cam.ft_per_px() * self.scale * r / self.rig.cam.range;
        let at = sbmm_core::rig::look_for(DVec2::new(t.x, t.y), (band[0] + band[1]) * 0.5 - size.y * 0.5, ft_px, 0.0, std::f64::consts::FRAC_PI_2) - self.aside(span, 0.0, ft_px);
        self.rig.fly_to(Pose { target: Some(DVec3::new(at.x, at.y, t.z)), azimuth: Some(0.0), elevation: Some(std::f64::consts::FRAC_PI_2), range: Some(r) }, seconds);
        self.at_home = Some((at.x, at.y, r));
        self.dirty = true;
    }

    /// Straight down with north up, or back to a tilted view.
    pub fn set_plan(&mut self, plan: bool) {
        self.framed = None;
        self.sighted = None;
        self.rig.set_plan(plan);
        self.dirty = true;
    }

    /// `[x, y, z, azimuth deg, elevation deg, range, feet per pointer pixel at the target]`.
    pub fn camera(&self) -> Vec<f64> {
        let c = &self.rig.cam;
        vec![c.target.x, c.target.y, c.target.z / self.cfg.z_scale as f64, c.azimuth.to_degrees().rem_euclid(360.0), c.elevation.to_degrees(), c.range, c.ft_per_px() * self.scale]
    }

    /// The ground under a pixel: `[x, y, elevation, 1 if it is the survey's own
    /// ground, slope, facing]`, or empty over the sky. The slope is degrees from
    /// level and the facing the compass bearing the ground falls towards, both
    /// NaN where the ground has no neighbours to read them from.
    pub fn pick(&self, x: f64, y: f64) -> Vec<f64> {
        let Some(w) = self.world.as_ref() else { return Vec::new() };
        let (o, d) = self.rig.cam.ray(DVec2::new(x, y), self.rig.size());
        match Lands(&w.sources, self.cfg.z_scale).raycast(o, d) {
            Some(p) => {
                let own = w.sources[0].ground.height_at(p.x, p.y).is_some();
                // over the survey's own nodes, two feet either side; over the country's, its own spacing
                let s = w.sources.iter().find(|s| s.ground.height_at(p.x, p.y).is_some());
                let read = s.and_then(|s| sbmm_core::terrain::slope_facing(|x, y| s.ground.height_at(x, y).map(f64::from), p.x, p.y, if own { 2.0 } else { 32.0 }));
                let (slope, facing) = read.unwrap_or((f64::NAN, f64::NAN));
                vec![p.x, p.y, p.z / self.cfg.z_scale as f64, own as u32 as f64, slope, facing]
            }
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

    /// What the ground wears — `"photo"`, `"relief"`, `"slope"`, `"aspect"` or
    /// `"elevation"` — and whether contours are drawn on it. False for a name
    /// that is none of them.
    pub fn set_ground(&mut self, wear: &str, contours: bool) -> bool {
        let Some(i) = WEARS.iter().position(|w| *w == wear) else { return false };
        self.wear = i as u32;
        self.contours = contours;
        self.dirty = true;
        true
    }

    /// Lay an earlier photograph on the ground in place of the survey's own: two of them, by their names in the
    /// pack (`""`: the survey's), the second showing by `share` (0 to 1) — or, with `line` from 0 to 1, the one on
    /// the left of a line down the view and the other on its right (`line` under 0: no line). `stands`: whether
    /// today's trees and buildings are drawn over it. The view keeps what it has until the whole site of what is
    /// asked for is here. False for a name the pack has not.
    pub fn set_past(&mut self, a: &str, b: &str, share: f32, line: f32, stands: bool) -> bool {
        self.dirty = true;
        self.past_stands = stands;
        self.past.ask(a, b, share, (line >= 0.0).then_some(line))
    }

    /// Which photographs the ground wears, JSON: `{"shown": {"a", "b", "share", "line"}, "waiting": whether
    /// another was asked for whose pictures are not here yet, "tiles": how many are in memory}`.
    pub fn past(&self) -> String {
        self.past.names()
    }

    /// The ground as it is drawn now, JSON: `{wear, contours, interval, lo, hi}`
    /// — the contour interval in feet for this view, and the elevations the
    /// elevation colours run between.
    pub fn ground(&self) -> String {
        let [lo, hi] = self.elev_range();
        serde_json::json!({ "wear": WEARS[self.wear as usize], "contours": self.contours, "interval": self.interval(), "lo": lo, "hi": hi }).to_string()
    }

    /// How many times a view at rest is drawn, each a part of a pixel over from the last, and averaged: 16 on a
    /// GPU, which has nothing else to do then; 1 (once, as it came to rest) on a renderer that has no time to spare.
    pub fn set_stills(&mut self, n: u32) {
        self.stills = if self.post.can_gather() { n.clamp(1, 64) } else { 1 };
        self.still = 0;
        self.dirty = true;
    }

    /// How long the page was at work on the last frame, all of it, ms: a frame that is late for that is not one the
    /// graphics were too slow for, and fewer pixels would not help it.
    pub fn set_busy(&mut self, ms: f64) {
        self.busy = ms;
    }

    /// The part of its pixels a movement was last found to need on this machine, as a step (`quality`'s "step"): where
    /// the next visit begins, rather than finding it out again.
    pub fn set_pace(&mut self, step: u32) {
        self.pace = sbmm_core::still::Pace::at(step as usize);
    }

    /// Which of the two engineers is under a pixel (0, 1), or -1.
    pub fn crew_under(&self, x: f64, y: f64) -> i32 {
        let Some(w) = self.world.as_ref() else { return -1 };
        let cam = &self.rig.cam;
        let (o, d) = cam.ray(DVec2::new(x, y), self.rig.size());
        let d = d.normalize();
        let far = Lands(&w.sources, self.cfg.z_scale).raycast(o, d).map_or(f64::INFINITY, |p| (p - o).length());
        let away = (DVec2::from(sbmm_core::crew::AT) - o.truncate()).length().max(1.0);
        let px = away * 2.0 * (cam.fov_y() * 0.5).tan() / self.rig.size().y;
        self.crew.pick(o - w.origin, d, far, px * 3.0 * self.finger).map_or(-1, |i| i as i32)
    }

    /// Over the hat of one of them on the view, `[x, y]` in CSS pixels; empty while there is nothing of them to see.
    pub fn crew_over(&self, who: u32) -> Vec<f64> {
        let (Some(w), Some(p)) = (self.world.as_ref(), self.crew.over(who as usize)) else { return Vec::new() };
        let (at, ahead) = self.rig.cam.project(p + w.origin, self.rig.size());
        if ahead { vec![at.x, at.y] } else { Vec::new() }
    }

    /// Hello: they turn to the eye and wave.
    pub fn crew_wave(&mut self) {
        self.crew.wave(self.rig.cam.eye());
        self.dirty = true;
    }

    /// How it is with them, JSON; and `at` a time of theirs, seconds, when there is one to be (for a picture of it).
    pub fn crew_said(&mut self, at: Option<f64>) -> String {
        if let Some(t) = at {
            self.crew.set_clock(t);
            self.dirty = true;
        }
        self.crew.said().to_string()
    }

    /// Whether trees are drawn in leaf, or as plain shapes.
    pub fn set_leaves(&mut self, on: bool) {
        self.forest.leaves = on;
        self.dirty = true;
    }

    /// Whether grass, weeds and stones are drawn on the ground close to the eye, and whether the wind blows. Both are
    /// for the look of the place: neither is surveyed, and neither is in a plan view.
    pub fn set_life(&mut self, grass: bool, wind: bool) {
        self.meadow.on = grass;
        self.wind.on = wind;
        self.dirty = true;
    }

    /// Whether the wind is moving something on the view: the page then asks for frames at the animation's pace.
    pub fn breezing(&self) -> bool {
        self.wind.force > 0.0
    }

    /// Whether trees and buildings cast shadows once the sun is moved.
    pub fn set_shadows(&mut self, on: bool) {
        self.light.things_cast = on;
        self.dirty = true;
    }

    /// How the last frame was drawn, JSON: `{"still": times the view at rest has been drawn, "stills": of how
    /// many, "part": of the view's pixels each way, "step": which step of those a movement is at, "shadows": whether any are laid, "ms": a moving frame's time,
    /// "grown": the cells of ground close to the eye asked for grass or a stone, "wind": how hard it blows, 0 to 1}`.
    pub fn quality(&self) -> String {
        serde_json::json!({ "still": self.still, "stills": self.stills, "part": self.part, "step": self.pace.step(), "shadows": self.relit(), "ms": self.pace.ms, "grown": self.meadow.drawn, "wind": self.wind.force }).to_string()
    }

    /// Draw the view as it stands to the last sample of it, now: for a picture that is read in the same breath.
    /// At least `least` samples, whatever a view at rest is given here.
    pub fn finish(&mut self, t_ms: f64, least: u32) -> Result<(), JsValue> {
        let was = self.stills;
        if self.post.can_gather() {
            self.stills = self.stills.max(least);
        }
        self.dirty = true;
        for _ in 0..=self.stills {
            self.frame(t_ms)?;
            if self.still >= self.stills {
                break;
            }
        }
        self.stills = was;
        Ok(())
    }

    pub fn set_debug(&mut self, bits: u32) {
        self.debug = bits;
        self.dirty = true;
    }

    /// Anisotropic filtering of the photograph, 1 (off) to 8. Nearly free on a
    /// GPU; on a software renderer it costs more than the rest of the frame.
    pub fn set_anisotropy(&mut self, ratio: f32) {
        self.aniso = ratio.clamp(1.0, 8.0);
        self.dirty = true;
    }

    /// Where the sun is, compass azimuth and elevation in degrees: under the horizon once it has set. What it lights
    /// is lit from no lower than 4 degrees, where a shadow already crosses the site; the sky has it where it is.
    pub fn set_sun(&mut self, azimuth: f32, elevation: f32) {
        self.sun = sun_dir(azimuth, elevation.clamp(4.0, 90.0));
        self.heaven = sun_dir(azimuth, elevation.clamp(-90.0, 90.0));
        self.dirty = true;
    }

    /// Where the sun is: `[azimuth, elevation]` in degrees, then 1 when that is
    /// where it was when the photograph was taken.
    pub fn sun(&self) -> Vec<f32> {
        let az = self.heaven.x.atan2(self.heaven.y).to_degrees().rem_euclid(360.0);
        vec![az, self.heaven.z.clamp(-1.0, 1.0).asin().to_degrees(), ((self.sun - self.sun0).length() < 1e-4) as u32 as f32]
    }

    /// Where the sun is over the site at a date, `minutes` after midnight by the site's clock: `[azimuth, elevation]`, degrees.
    pub fn sun_at(year: i32, month: u32, day: u32, minutes: f64) -> Vec<f64> {
        sbmm_core::sun::at(year, month, day, minutes).to_vec()
    }

    /// When it rises, stands highest and sets on a date: minutes after midnight by the site's clock.
    pub fn sun_day(year: i32, month: u32, day: u32) -> Vec<f64> {
        sbmm_core::sun::day(year, month, day).to_vec()
    }

    /// How hard it rains, 0 to 1: a storm being watched (0 = it does not). The sky closes over, the air thickens, the
    /// photograph goes dark with wet; never in a plan view, and never on a colour that means a value.
    pub fn set_rain(&mut self, hard: f64) {
        let hard = if hard.is_finite() { hard.clamp(0.0, 1.0) as f32 } else { 0.0 };
        if hard > 0.0 {
            self.light.cloud(&self.device, &self.queue);
        }
        self.dirty |= hard != self.storm;
        self.storm = hard;
    }
    fn raining(&self) -> f32 {
        self.storm.max(if self.clouds == Clouds::Rain { 0.55 } else { 0.0 })
    }

    /// The sky's clouds — `clear`, `few` or `overcast` — and whether a fair day's lay shadows on the ground (never on
    /// the photograph in its own light). A plan view has no sky and is the same under all of them. False for no such sky.
    pub fn set_clouds(&mut self, sky: &str, shadows: bool) -> bool {
        let Some(c) = Clouds::named(sky) else { return false };
        self.clouds = c;
        self.cloud_shadows = shadows;
        if c != Clouds::Clear {
            self.light.cloud(&self.device, &self.queue);
        }
        self.dirty = true;
        true
    }

    /// The sky there is: `clear`, `few` or `overcast`.
    pub fn clouds(&self) -> String {
        self.clouds.name().into()
    }

    pub fn resize(&mut self, css_w: f64, css_h: f64, scale: f64) {
        self.scale = scale;
        self.config.width = ((css_w * scale).round() as u32).max(1);
        self.config.height = ((css_h * scale).round() as u32).max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = make_depth(&self.device, self.config.width, self.config.height);
        self.reach = make_reach(&self.device, self.config.width, self.config.height);
        self.layers.rebind(&self.device, &self.globals, &self.reach);
        self.under.rebind(&self.device, &self.globals, &self.reach);
        self.holes.rebind(&self.device, &self.globals, &self.reach, &self.under.uniform);
        self.upright.rebind(&self.device, &self.globals, &self.reach);
        self.crew.rebind(&self.device, &self.globals, &self.reach);
        self.mains.rebind(&self.device, &self.globals, &self.reach);
        self.streaks.rebind(&self.device, &self.globals, &self.reach);
        self.water.rebind(&self.device, &self.globals, &self.reach);
        self.post.resize(&self.device, self.config.width, self.config.height, &self.reach);
        self.rig.resize(DVec2::new(css_w, css_h), scale);
        self.dirty = true;
    }

    /// Advance to `t_ms` and draw if anything changed. Returns `[patches,
    /// triangles, select ms, frame cpu ms, visited, culled, height tiles
    /// resident, image tiles resident, wanted, range0, moving, drew]`, and
    /// further on what stands: `[16]` trees and `[17]` their triangles, `[18]`
    /// holes drawn as columns and `[19]` their triangles. An idle
    /// engine (`moving` 0, nothing new) draws nothing and costs nothing.
    pub fn frame(&mut self, t_ms: f64) -> Result<Vec<f64>, JsValue> {
        let t0 = now();
        // a frame after a rest is the first of a movement, not one that took the whole rest
        let dt = if self.last < 0.0 { 0.0 } else if self.moving { (t_ms - self.last) / 1000.0 } else { ((t_ms - self.last) / 1000.0).min(1.0 / 60.0) };
        self.last = t_ms;
        let moving = match self.world.as_ref() {
            Some(w) => self.rig.update(dt, &stand::Treads(w, self.cfg.z_scale, &self.built)),
            None => self.rig.update(dt, &NoGround),
        };
        if moving && !self.moving {
            self.moving_since = t_ms;
        }
        if moving {
            self.moved_at = t_ms;
        }
        self.moving = moving;
        self.face_trench();
        self.stats[10] = moving as u32 as f64;
        self.stats[11] = 0.0;
        // how far the eye is over the ground under it, and how much of what grows close to it is drawn: on the
        // photograph, tilted, near enough, and never over contours (which are read off the ground itself)
        let eye = self.rig.cam.eye();
        let up = self.world.as_ref().and_then(|w| Scaled(&w.sources[0].ground, self.cfg.z_scale).height(eye.x, eye.y)).map_or(f64::MAX, |h| eye.z - h);
        let life = if self.meadow.on && self.wear == 0 && self.imagery && !self.contours && up < sbmm_core::meadow::REACH { self.tree_fade() } else { 0.0 };
        self.wind.blow(t_ms, dt * 1000.0, moving, life > 0.0 || (self.tree_fade() > 0.0 && self.rig.cam.range < 2500.0 && self.forest.shown() > 0));
        let zs = self.cfg.z_scale;
        let bench = |w: &Option<World>, x: f64, y: f64| w.as_ref().and_then(|w| w.sources[0].ground.height_at(sbmm_core::crew::AT[0] + x, sbmm_core::crew::AT[1] + y)).map_or(sbmm_core::crew::GROUND_FT, f64::from) * zs as f64;
        self.crew.look(t_ms, &self.rig.cam, self.rig.size(), &|x, y| bench(&self.world, x, y));
        let flowing = self.flowing() || self.breezing();
        self.stats[20] = 0.0;
        // a view that nothing has changed is drawn again only until it has been drawn enough times
        let same = !moving && !self.dirty && !flowing;
        if same && self.still >= self.stills {
            return Ok(self.stats.to_vec());
        }
        self.dirty = false;
        self.still = if same { self.still + 1 } else if moving || flowing { 0 } else { 1 };
        self.pace.frame(moving, dt * 1000.0, std::mem::take(&mut self.busy));
        // (at rest, always every pixel; a slow machine draws fewer of them while it moves)
        self.part = if moving { self.pace.part() } else { 1.0 };
        let sharp = self.still > 0;

        let origin = self.world.as_ref().map(|w| w.origin).unwrap_or(self.rig.cam.target);
        let view = self.rig.cam.view(origin);
        // the cut the ground shows: a standing section's trench while one stands, else the TEM's
        let shown = self.trench.map(|t| t.0).or(self.cut);
        let relit = self.relit();
        let openness = relit || self.wear == 1;
        if openness {
            self.light_ground();
        }
        // what water mirrors, once there is water seen across: the ground's coarse nodes are always in memory
        if self.aniso > 1.5 && self.tree_fade() > 0.0 {
            let trees = self.forest.list().filter(|_| self.layers.trees().is_some_and(|t| t.2)).unwrap_or(&[]);
            if !self.light.mirrored(trees.len()) {
                if let Some(r) = self.world.as_ref().and_then(|w| w.sources[0].ground.relief(COVER_Z)) {
                    self.light.put_mirror(&self.device, &self.queue, &r, trees);
                }
            }
        }
        // the piece of ground what stands on it casts over: as much of it as is in view, about its middle
        let fade = self.tree_fade();
        let standing = relit && self.light.things_cast && fade > 0.0;
        let fit = sbmm_core::still::Fit::of((self.rig.cam.target - origin).as_vec3(), (self.rig.cam.range * 0.9) as f32, self.sun, self.casting());
        // a view at rest is drawn several times, each a part of a pixel over
        let (w, h) = (self.config.width as f32 * self.part, self.config.height as f32 * self.part);
        // (and so is one in movement, where the last pictures can be laid under it)
        let follows = self.still == 0 && self.stills > 1 && self.post.can_gather();
        self.beat = if follows { self.beat % 8 + 1 } else { 0 };
        let sample = if follows { self.beat + 1 } else { self.still };
        let off = sbmm_core::still::offset(sample);
        let jit = [2.0 * off[0] / w, 2.0 * off[1] / h];
        let shifted = sbmm_core::glam::Mat4::from_translation(Vec3::new(jit[0], jit[1], 0.0)) * view.view_proj;
        // the hour's own light and sky, and the clouds in it: none of them in a plan view, which is a map
        // (rain comes out of a sky that has closed over, whatever sky was chosen)
        let rain = self.raining() * fade;
        let shut = ((self.raining() / 0.22).min(1.0) * fade).powf(0.7);
        let cover = if self.clouds == Clouds::Overcast { fade } else { shut };
        let few = if self.clouds == Clouds::Few { fade - shut } else { 0.0 };
        let air = Air::of(self.heaven, self.sun0, cover);
        let low = |a: f32, b: f32| ((self.heaven.z - b) / (a - b)).clamp(0.0, 1.0);
        // what the ground's shader is made with: all of it on a graphics card, what is on the view in software (ground.rs)
        let parts = if self.aniso > 1.5 && self.debug & 8 == 0 {
            ground::ALL
        } else {
            let on = [self.aniso > 1.5, few > 0.0 || cover > 0.0, self.past.shown.any(), rain > 0.0, standing, shown.is_some(), self.wear != 0 || self.contours];
            on.iter().enumerate().fold(0, |b, (k, on)| b | (*on as u8) << k)
        };
        self.pipeline.ready(&self.device, parts);
        let g = Globals {
            view_proj: shifted.to_cols_array(),
            eye: [view.eye_rel.x, view.eye_rel.y, view.eye_rel.z, 0.0],
            hq: [(self.wind.force * self.wind.force * (3.0 - 2.0 * self.wind.force)) as f32, 0.02, self.cfg.morph_start, self.cfg.z_scale],
            sun: [self.sun.x, self.sun.y, self.sun.z, 0.38],
            sun0: [self.sun0.x, self.sun0.y, self.sun0.z, 1.0],
            misc: [self.scale as f32 * self.part, if self.srgb_target { 0.0 } else { 1.0 }, self.lod_tint as u32 as f32, self.imagery as u32 as f32],
            img: [0.0, 1.0, 1.0, self.aniso],
            cam_r: (view.basis[0] * (view.tan_half * self.rig.cam.aspect)).as_vec3().extend(1.0).to_array(),
            cam_u: (view.basis[1] * view.tan_half).as_vec3().extend(0.0).to_array(),
            cam_f: view.basis[2].as_vec3().extend(view.distance as f32).to_array(),
            fog: [(1.0 + (air.haze - 1.0) * fade + 3.2 * rain) / 70_000.0, view.near as f32, w, h],
            solid: [self.tilted(), if (self.flow || self.mains.running()) && flowing { (t_ms / 1000.0).rem_euclid(layers::FLOW_WRAP_S) as f32 } else { -1.0 }, (t_ms / 1000.0).rem_euclid(layers::FLOW_WRAP_S) as f32, life],
            wear: [self.wear as f32, if self.contours { self.interval() as f32 } else { 0.0 }, self.elev_range()[0], self.elev_range()[1]],
            cut: shown.map_or([0.0; 4], |c| c.rect.map(|v| v as f32)),
            cut2: shown.map_or([0.0; 4], |c| [c.value as f32, if c.level { 2.0 } else { 1.0 }, self.volume.as_ref().map_or(1.0, |v| v.deep as f32), 0.0]),
            vol: self.volume.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |v| [(v.rect[0] - origin.x) as f32, (v.rect[1] - origin.y) as f32, (v.rect[2] - origin.x) as f32, (v.rect[3] - origin.y) as f32]),
            jit: [jit[0], jit[1], sample as f32, if self.still > 1 { 0.0 } else if follows { 0.2 } else { 1.0 }],
            full: [self.config.width as f32, self.config.height as f32, self.scale as f32, if openness { 1.0 } else { 0.0 }],
            lit: if openness { self.light.place([origin.x, origin.y]) } else { [0.0; 4] },
            cast: [if relit { 1.0 - 0.8 * cover } else { 0.0 }, if standing { fade * (1.0 - 0.8 * cover) } else { 0.0 }, 1.0 / 2048.0, fit.foot() * 1.2],
            sun_proj: fit.proj().to_cols_array(),
            turn: shown.map_or([1.0, 0.0, 0.0, 0.0], |c| [c.axis[0] as f32, c.axis[1] as f32, (c.pivot[0] - origin.x) as f32, (c.pivot[1] - origin.y) as f32]),
            // (a renderer in software has no time to walk a ray at every pixel of a lake)
            mir: if self.aniso > 1.5 && self.imagery { self.light.mirror_place([origin.x, origin.y]) } else { [0.0; 4] },
            heaven: self.heaven.extend(air.moved.max(cover)).to_array(),
            zenith: air.zenith.extend(few).to_array(),
            horizon: air.horizon.extend(cover).to_array(),
            glow: air.glow.extend(if self.cloud_shadows && relit { few * 0.62 * low(0.16, 0.05) } else { 0.0 }).to_array(),
            beam: air.beam.extend((1.0 - cover) * low(0.02, 0.20) * low(-0.05, -0.14)).to_array(),
            shade: air.shade.extend((1.0 - cover) * low(-0.22, -0.10)).to_array(),
            // (on the lake: far under everything where there is none, and so nowhere)
            mist: [air.mist * fade * 7.0e-4, self.world.as_ref().map_or(-1.0e9, |w| w.sources.iter().fold(-1.0e9, |l: f32, s| l.max(s.water))) * self.cfg.z_scale, 1.0 / (55.0 * self.cfg.z_scale), 0.0],
            rain: [(rain * 1.1).sqrt() * 0.8, if self.flow && flowing { (t_ms / 1000.0).rem_euclid(layers::FLOW_WRAP_S) as f32 } else { 0.7 }, shut, if rain > 0.0 { fade } else { 0.0 }],
        };

        let stride = std::mem::size_of::<Patch>() as u64;
        let mut t1 = t0;
        let (mut n, mut wanted_h, mut wanted_i, mut wanted_p) = (0u64, Vec::new(), Vec::new(), Vec::new());
        // where the view will be in a moment, going as it goes: what it will want there is asked for after what it wants
        // here, so that ground coming into view is there when it comes. Looked at now and then: it takes a part of a frame
        let ahead = match (self.came.take(), moving && dt > 0.0 && dt < 0.2) {
            (Some((was, since)), true) => {
                let next = was.ahead(&self.rig.cam, AHEAD_S / dt).filter(|_| since >= AHEAD_EVERY);
                self.came = Some((self.rig.cam, if next.is_some() { 0 } else { since + 1 }));
                next.map(|c| c.view(origin))
            }
            (None, true) => { self.came = Some((self.rig.cam, 0)); None }
            _ => None,
        };
        let mut then: Vec<(String, TileId)> = Vec::new();
        self.stats[4..10].fill(0.0);
        if let Some(w) = self.world.as_mut() {
            // the coverage map, as soon as the survey's tiles for it are in
            if w.cover_at.is_none() {
                if let Some(c) = w.sources[0].ground.coverage(COVER_Z, COVER_RAMP) {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: &w.cover, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                        &c.data,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(c.w), rows_per_image: Some(c.h) },
                        wgpu::Extent3d { width: c.w, height: c.h, depth_or_array_layers: 1 },
                    );
                    // texel centres sit on the nodes: the map spans half a cell beyond them
                    let size = [c.w as f64 * c.cell, c.h as f64 * c.cell];
                    w.cover_at = Some(([c.origin[0] - 0.5 * c.cell, c.origin[1] - 0.5 * c.cell], size));
                    w.cover_map = Some(c);
                }
            }
            let water = w.still.told();
            let made = (self.fabric.2 == (1 << fabric::NAMES.len()) - 1) as u32 as f32;
            for s in w.sources.iter_mut() {
                // (before the view itself is: what that uses is then what was used last, and is kept)
                if let Some(next) = ahead.as_ref().filter(|_| !s.around) {
                    let sel = s.ground.select(next, &self.cfg);
                    let images = s.pager.want(&sel, next.px_per_rad, self.aniso);
                    then.extend(sel.wanted.iter().take(12).map(|t| (s.heights_name.clone(), *t)));
                    then.extend(images.iter().take(24).map(|t| (s.images_name.clone(), *t)));
                }
                // the country is the backdrop: twice as coarse on screen, and not drawn where the survey hides it
                let sel = if s.around {
                    let cfg = LodConfig { pixel_error: self.cfg.pixel_error * 2.0, ..self.cfg.clone() };
                    s.ground.select_under(&view, &cfg, w.cover_map.as_ref().filter(|_| self.debug & 1 == 0))
                } else {
                    s.ground.select(&view, &self.cfg)
                };
                let images = s.pager.want(&sel, view.px_per_rad, self.aniso);
                if !s.around {
                    wanted_p = self.past.prepare(&self.queue, &sel, view.px_per_rad, self.aniso);
                }
                wanted_h.push((s.heights_name.clone(), sel.wanted.clone()));
                wanted_i.push((s.images_name.clone(), images));
                send_table(&self.queue, &s.table, &mut s.pager);
                s.count = sel.patches.len() as u64;
                s.levels = sel.patches.iter().fold(0, |m, p| m | 1 << p.level);
                if s.count > s.instance_cap {
                    s.instance_cap = s.count.next_power_of_two();
                    s.instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("patches"),
                        size: s.instance_cap * stride,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                }
                // the nearest first: what they hide is then never worked out
                let mut order: Vec<(f32, Patch)> = sel.drawn.iter().map(|d| d.1).zip(sel.patches.iter().copied()).collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0));
                let patches: Vec<Patch> = order.into_iter().map(|p| p.1).collect();
                self.queue.write_buffer(&s.instances, 0, bytemuck::cast_slice::<Patch, u8>(&patches));

                let (gi, pi) = (&s.ground.index, &s.pager.index);
                let rel = |p: [f64; 2]| [(p[0] - w.origin.x) as f32, (p[1] - w.origin.y) as f32];
                let org = rel(gi.origin);
                // the survey itself is never tucked under anything: a zero-sized map covers nothing
                let cov = match (s.around && self.debug & 1 == 0, w.cover_at) {
                    (true, Some((at, size))) => { let a = rel(at); [a[0], a[1], (1.0 / size[0]) as f32, (1.0 / size[1]) as f32] }
                    _ => [0.0; 4],
                };
                let u = SourceUniform {
                    hq: [gi.zmin, gi.step, gi.z_hi as f32, s.around as u32 as f32],
                    img: [pi.z_lo as f32, (pi.z_hi - pi.z_lo + 1) as f32, s.pager.table_side() as f32, sel.range0],
                    org: [org[0], org[1], s.water, 0.0],
                    pools: water.levels,
                    mids: water.mids,
                    pool: if s.around { [0.0; 4] } else { water.map },
                    cov,
                    land: w.land.1.filter(|_| !s.around).map_or([0.0; 4], |(r, n)| {
                        let a = rel([r[0], r[3]]);
                        [a[0], a[1], (n[0] as f64 / (r[2] - r[0])) as f32, (n[1] as f64 / (r[3] - r[1])) as f32]
                    }),
                    roads: w.roads.1.filter(|_| !s.around).map_or([0.0; 4], |at| { let a = rel(at); [a[0], a[1], (1.0 / sbmm_core::roads::CELL_FT) as f32, made] }),
                };
                self.queue.write_buffer(&s.uniform, 0, bytemuck::bytes_of(&u));

                n += s.count;
                self.stats[4] += sel.visited as f64;
                self.stats[5] += sel.culled as f64;
                self.stats[6] += s.ground.resident() as f64;
                self.stats[7] += s.pager.resident() as f64;
                self.stats[9] = sel.range0 as f64;
            }
            // heights before pictures, the survey before the country
            w.wanted.clear();
            // a moved sun's shadows are cast over the survey's 8-ft nodes: all of them, wherever the view is
            if openness && !self.light.has(COVER_Z - 1) {
                let g = &mut w.sources[0].ground;
                let ids: Vec<TileId> = g.index.tiles_at(COVER_Z - 1).collect();
                for id in ids {
                    if g.is_resident(id) {
                        g.hold(id);
                    } else if let Some(file) = w.names.get(&pack::tile_key("h", id.z, id.x, id.y)) {
                        w.wanted.push(format!("{} {file}", pack::tile_key("h", id.z, id.x, id.y)));
                    }
                }
            }
            for key in self.layers.wanted() {
                if let Some(file) = w.names.get(key) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            // a design's file, once its surface is on (its other layers ask for it as their geometry)
            if let Some(key) = self.cap.lacking().filter(|_| self.layers.sheet().is_some_and(|s| s.2)) {
                if let Some(file) = w.names.get(key) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            // the buildings' mesh, the fences and the poles, each once its layer is on
            let (posts, poles) = self.upright.count();
            for (key, here) in [(BUILDINGS, self.built.count().is_some()), (FENCES, posts.is_some()), (POLES, poles.is_some())] {
                if let Some(file) = w.names.get(key).filter(|_| !here && self.layers.solid(key).is_some_and(|t| t.2)) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            // the land cover, once the eye is close enough to the ground for something to grow there; and which way the roads run
            if self.wear == 0 && (life > 0.0 || (self.aniso > 1.5 && self.rig.cam.range < 1500.0 && self.rig.cam.elevation < 1.4)) {
                for (key, here) in [(COVER_CHUNK, w.land.1.is_some()), (ROADS_CHUNK, w.roads.1.is_some())] {
                    if let Some(file) = w.names.get(key).filter(|_| !here) {
                        w.wanted.push(format!("{key} {file}"));
                    }
                }
            }
            // the trees' table, once their layer is on
            if let Some((_, key, true)) = self.layers.trees().filter(|_| self.forest.count().is_none()) {
                if let Some(file) = w.names.get(key) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            // the storm pipes, once the view is tilted with one of their layers on
            if self.mains.table().is_none() && self.rig.cam.elevation < 1.45 && PIPES.iter().any(|l| self.layers.drawn(l)) {
                if let Some(file) = w.names.get(PIPES_CHUNK) {
                    w.wanted.push(format!("{PIPES_CHUNK} {file}"));
                }
            }
            // the holes' columns, once a layer that has them is on
            if let Some((key, true)) = self.layers.columns().filter(|_| self.holes.table().is_none()) {
                if let Some(file) = w.names.get(key) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            // the laboratory's tables, once the columns show a metal; the surface under the ground, once its layer is on
            let sunk = self.layers.under().filter(|u| u.2 && !self.under.arrived()).map(|u| u.1);
            for key in self.holes.lacking(|id| self.layers.drawn(id)).into_iter().chain(sunk) {
                if let Some(file) = w.names.get(key) {
                    w.wanted.push(format!("{key} {file}"));
                }
            }
            for (name, list) in wanted_h.iter().chain(wanted_i.iter()) {
                for id in list {
                    let key = pack::tile_key(name, id.z, id.x, id.y);
                    if let Some(file) = w.names.get(&key) {
                        w.wanted.push(format!("{key} {file}"));
                    }
                }
            }
            // an earlier photograph asked for: what it wears is the reason the ground is looked at, so its pieces come
            // before the survey's own, and after the ground itself
            let at = w.wanted.iter().position(|k| k.starts_with("ortho/") || k.starts_with("world/")).unwrap_or(w.wanted.len());
            let asked: Vec<String> = wanted_p.iter().filter_map(|(name, id)| { let key = pack::tile_key(name, id.z, id.x, id.y); w.names.get(&key).map(|f| format!("{key} {f}")) }).collect();
            w.wanted.splice(at..at, asked);
            // what will be wanted in a moment
            for (name, id) in &then {
                let key = pack::tile_key(name, id.z, id.x, id.y);
                if let Some(file) = w.names.get(&key) {
                    let ask = format!("{key} {file}");
                    if !w.wanted.contains(&ask) {
                        w.wanted.push(ask);
                    }
                }
            }
            // last, the finest ground under what has been made: what is measured does not wait on where the eye is
            for s in &w.sources {
                for id in s.under.missing() {
                    let key = pack::tile_key(&s.heights_name, id.z, id.x, id.y);
                    if let Some(file) = w.names.get(&key) {
                        let ask = format!("{key} {file}");
                        if !w.wanted.contains(&ask) {
                            w.wanted.push(ask);
                        }
                    }
                }
            }
            self.stats[8] = w.wanted.len() as f64;
            t1 = now();
        }
        // what each layer draws this frame: the cells in view, laid on the ground where they need it,
        // for a few milliseconds a frame (what is left is owed a frame)
        self.cap_dress();
        self.trees_that_stand();
        let ft_px = self.rig.cam.ft_per_px() * self.scale;
        // three quarters of a pixel of ground, which no eye finds in a line a pixel wide; in a
        // tilted view the ground nearest the eye is about twice as fine as the target's
        let detail = ft_px * if self.rig.cam.elevation < 1.45 { 0.375 } else { 0.75 };
        let mut owed = false;
        if let Some(w) = self.world.as_ref() {
            let t = now();
            let fade = self.tree_fade();
            let on = |key| fade > 0.0 && self.layers.solid(key).is_some_and(|t| t.2);
            self.built.shown = on(BUILDINGS);
            self.upright.poles_shown = on(POLES);
            self.upright.fences_shown = on(FENCES);
            self.upright.feet_shown = self.built.shown;
            self.upright.prepare(&view, self.cfg.z_scale, h);
            // (a fence that stands is not drawn a second time as a line at its own foot)
            let fenced = self.upright.fences_shown && fade >= 1.0 && self.upright.count().0.is_some();
            self.layers.stood = fenced.then(|| self.layers.find("design/gis_fence")).flatten();
            // the holes' columns: those of the layers that are on; what the ground hides of them is drawn
            // over it once the view is tilted (straight down, a hole is a dot under its own symbol)
            // (the wells are no plain columns once the page has handed them over: they stand as pipes, with their water)
            let pipes = self.water.has_wells();
            let (holes, prisms) = self.holes.prepare(&self.device, &self.queue, [w.origin.x, w.origin.y], |id| self.layers.drawn(id) && !(pipes && id.starts_with(gwater::WELLS)));
            let table = self.layers.find(gwater::TABLE).map_or(0.0, |i| if self.layers.list[i].on { self.layers.list[i].opacity } else { 0.0 });
            self.water.walled = self.strip.count().is_some();
            let (stand, tubes) = self.water.prepare(&self.queue, [w.origin.x, w.origin.y], self.layers.list.iter().any(|l| l.on && l.opacity > 0.0 && l.decl.id.starts_with(gwater::WELLS)), table, fade, ft_px);
            self.holes.ghosted = self.tilted() > 0.0 && prisms > 0;
            let tilt = self.tilted();
            let laid = self.mains.prepare(&self.queue, |l| self.layers.find(l).filter(|_| tilt > 0.0 && self.layers.drawn(l)).map(|_| layers::linear([79, 163, 247, 255])));
            self.mains.ghosted = laid > 0;
            self.stats[18] = (holes + stand) as f64;
            self.stats[19] = ((prisms + tubes) * self.holes.faces()) as f64;
            // the surface under the ground: in plan its colours lie on the ground, and as the view tilts they are on it
            let mut sunk = 0.0;
            if let Some((i, on)) = self.layers.under().map(|u| (u.0, u.2)) {
                if on && self.under.sunk && !self.under.ready() {
                    if let Some((v, steps)) = self.layers.steps(i) {
                        let lut = v.colours();
                        let over = |x: f64, y: f64| {
                            let s = v.step_at(steps, x, y).filter(|s| *s != 0)?;
                            let [r, g, b, _] = lut[s as usize];
                            Some((v.value_of(s)?, [r, g, b, 255]))
                        };
                        self.under.dress(&self.device, &self.queue, [w.origin.x, w.origin.y], over);
                    }
                }
                sunk = if on && self.under.sunk && self.under.ready() { fade } else { 0.0 };
                let opacity = self.layers.list[i].opacity;
                self.layers.lay(&self.queue, i, 1.0 - sunk);
                sunk *= opacity.sqrt();
            }
            // and while what is IN the ground is looked at, the ground is seen through
            let looking = sunk > 0.0 || (holes > 0 && self.holes.metal().is_some());
            self.under.set(&self.queue, if looking && self.under.see { fade } else { 0.0 }, sunk);
            // the trees in view, each cell of them at the level of detail its distance calls for; none while the
            // ground is seen through: they stand between the eye and what is being looked at
            let shown = fade > 0.0 && self.under.through == 0.0 && self.layers.trees().is_some_and(|t| t.2);
            let (stood, faces) = self.forest.prepare(&view, self.cfg.z_scale, shown);
            self.stats[16] = stood as f64;
            self.stats[17] = faces as f64;
            let ground = &w.sources[0].ground;
            let grown = life > 0.0 && w.land.1.is_some() && self.under.through == 0.0;
            self.meadow.prepare(&self.queue, &view, self.cfg.z_scale, if grown { up } else { f64::MAX }, |x, y| ground.height_at(x, y));
            let (drawn, laid, more) = self.layers.prepare(&self.device, &self.queue, &view, self.cfg.z_scale, ft_px, detail, &Lands(&w.sources, 1.0), &|| now() - t > LAY_MS, self.calm());
            self.stats[13] = drawn as f64;
            self.stats[14] = now() - t;
            self.stats[15] = laid as f64;
            owed = more;
        }
        if owed {
            // not everything in view was ready: the page is told the view is not at rest
            self.dirty = true;
            self.stats[10] = 1.0;
        }
        self.stats[20] = (!flowing && self.still < self.stills) as u32 as f64;
        // this frame's names
        if let Some(n) = self.water.line_names() {
            self.layers.line_names = n;
        }
        self.stats[12] = match self.world.as_ref() {
            Some(w) => self.layers.place_labels(&self.device, &self.queue, &self.rig.cam, self.rig.size(), self.rig.cam.ft_per_px() * self.scale, self.cfg.z_scale, &Lands(&w.sources, self.cfg.z_scale)) as f64,
            None => 0.0,
        };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        // (their lamps are lit as the sun goes)
        let dark = self.heaven.extend(air.moved.max(cover)).w * ((0.10 - self.heaven.z) / 0.16).clamp(0.0, 1.0);
        self.crew.prepare(&self.queue, origin, &|x, y| bench(&self.world, x, y), self.raining() > 0.0, dark, self.sun);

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
        if standing {
            if let Some(map) = self.light.draw_for(&self.device, fit) {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("from the sun"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: map, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                if self.under.through == 0.0 && self.layers.trees().is_some_and(|t| t.2) {
                    self.forest.cast(&mut pass, [fit.mid[0], fit.mid[1]], fit.half, [origin.x, origin.y]);
                }
                if self.layers.solid(BUILDINGS).is_some_and(|t| t.2) {
                    self.built.cast(&mut pass);
                }
                self.upright.cast(&mut pass);
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.post.scene(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                }), Some(wgpu::RenderPassColorAttachment {
                    view: &self.reach,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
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
            pass.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
            pass.set_bind_group(1, &self.light.bind, &[]);
            pass.set_bind_group(3, &self.past.bind, &[]);
            // what stands on the ground goes in before it: a tree costs a pixel next to nothing and the ground a great deal,
            // and of the ground behind a wood none is then worked out
            self.forest.draw(&mut pass);
            self.built.draw(&mut pass);
            self.upright.draw(&mut pass);
            pass.set_bind_group(1, &self.light.bind, &[]);
            self.crew.draw(&mut pass);
            pass.set_bind_group(1, &self.light.bind, &[]);
            pass.set_bind_group(3, &self.past.bind, &[]);
            if let Some(w) = self.world.as_ref() {
                pass.set_pipeline(self.pipeline.with(parts));
                pass.set_bind_group(2, &self.volume_bind, &[]);
                pass.set_vertex_buffer(0, self.grid_vb.slice(..));
                pass.set_index_buffer(self.grid_ib.slice(..), wgpu::IndexFormat::Uint16);
                let order: Vec<&Source> = if self.debug & 4 != 0 { w.sources.iter().rev().collect() } else { w.sources.iter().collect() };
                for s in order.into_iter().filter(|s| s.count > 0 && (self.debug & 2 == 0 || s.around)) {
                    pass.set_bind_group(0, &s.bind, &[]);
                    pass.set_vertex_buffer(1, s.instances.slice(..s.count * stride));
                    pass.draw_indexed(0..self.grid_indices, 0, 0..s.count as u32);
                }
            }
            // what grows on it, against its own depth
            if let Some(w) = self.world.as_ref() {
                self.meadow.draw(&mut pass, &w.sources[0].bind);
            }
            self.cap.sheet.draw(&mut pass);
            self.under.draw(&mut pass);
            self.strip.draw(&mut pass);
            self.holes.draw(&mut pass);
            self.mains.draw(&mut pass);
            self.water.draw(&mut pass);
            pass.set_pipeline(&self.sky);
            pass.set_bind_group(0, &self.sky_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            // the layers, over the picture and reading the depth the ground left
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("layers"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: self.post.scene(), depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
            // what the ground hides of a hole's column: over a picture that lies on the ground (a sheet, a
            // grid of values: the hole is seen through it as through the ground), under everything else
            self.under.draw_veil(&mut pass);
            self.layers.draw(&mut pass, ft_px, |pass| {
                self.under.draw_ghost(pass);
                self.water.draw_ghost(pass);
            });
            self.crew.draw_shade(&mut pass, &self.light.bind);
            // the wire of a fence, and what stands but is thinner than a pixel can show
            self.upright.draw_over(&mut pass, &self.light.bind);
            if self.raining() > 0.0 && self.tree_fade() > 0.0 {
                self.streaks.draw(&mut pass);
            }
        }
        // where each place on this glass was on the last one's
        let clip = view.view_proj.as_dmat4();
        let follow = follows.then(|| {
            let wide = view.tan_half * self.rig.cam.aspect;
            let ray = sbmm_core::glam::DMat4::from_cols((view.basis[0] * wide).extend(0.0), (view.basis[1] * view.tan_half).extend(0.0), view.basis[2].extend(0.0), (view.eye - origin).extend(1.0));
            post::Follow { back: (self.seen.unwrap_or(clip) * ray).as_mat4().to_cols_array(), off: [jit[0] * 0.5, -jit[1] * 0.5], share: if moving { 0.14 } else { 0.09 } }
        });
        self.seen = Some(clip);
        self.post.draw(&self.queue, &mut enc, &color, if sharp && self.stills > 1 { self.still } else { 0 }, self.part, !self.srgb_target, follow);
        // The rest goes on the glass itself, over everything and at its own size: the holes' columns, the wells and the mains
        // where they are seen through the ground, the symbols, and the names. The scene is shifted a part of a pixel from
        // frame to frame and laid over the frames before it (post.wgsl), which is what a hillside of leaves needs and what a
        // thin pipe is ruined by: found again at the ground's distance it pales as the view moves, and drawn afresh in every
        // shifted frame it twinkles. These have soft edges of their own, and are the same moving and at rest.
        if self.holes.ghosted || self.mains.ghosted || self.water.ghosted() || self.layers.has_points(ft_px) {
            self.queue.submit([enc.finish()]);
            enc = self.device.create_command_encoder(&Default::default());
            let mut on = g;
            on.view_proj = view.view_proj.to_cols_array();
            on.misc[0] = self.scale as f32;
            on.cam_r[3] = self.part;
            on.fog[2] = self.config.width as f32;
            on.fog[3] = self.config.height as f32;
            on.jit = [0.0, 0.0, 1.0, 1.0];
            self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&on));
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("names"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &color, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.mains.draw_ghost(&mut pass);
            self.water.draw_glass(&mut pass);
            self.holes.draw_ghost(&mut pass);
            self.layers.draw_points(&mut pass, ft_px);
            self.layers.draw_labels(&mut pass);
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

    /// Call `f` with why, if the browser takes the graphics away. Nothing this engine made can be drawn after that.
    pub fn on_lost(&self, f: js_sys::Function) {
        self.device.set_device_lost_callback(move |reason, why| {
            // (an engine let go of on purpose is not one that was lost)
            if !matches!(reason, wgpu::DeviceLostReason::Destroyed) {
                let _ = f.call1(&JsValue::NULL, &JsValue::from_str(&why));
            }
        });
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

/// Give the GPU's page table what it lacks of a pager's.
fn send_table(queue: &wgpu::Queue, table: &wgpu::Texture, pager: &mut ImagePager) {
    let side = pager.table_side();
    for p in pager.changes() {
        let px = side >> p.k;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: table, mip_level: p.k, origin: wgpu::Origin3d { x: p.x, y: p.y, z: 0 }, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(pager.level(p.k)),
            wgpu::TexelCopyBufferLayout { offset: (p.y * px + p.x) as u64 * 4, bytes_per_row: Some(px * 4), rows_per_image: Some(p.h) },
            wgpu::Extent3d { width: p.w, height: p.h, depth_or_array_layers: 1 },
        );
    }
}

fn make_reach(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("ground depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: GROUND_DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// How many layers to give a square array texture. NEVER a multiple of six:
/// the WebGL backend takes a square array of 6n layers for a cube-map array,
/// which WebGL2 does not have, and every use of the texture then fails with
/// nothing but a console warning (the ground simply is not drawn).
fn array_layers(want: u32, max: u32) -> u32 {
    let n = want.min(max).max(1);
    if n % 6 == 0 {
        n - 1
    } else {
        n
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

/// How near a hole's column a pointer must come to be on it, pointer pixels.
const COLUMN_REACH_PX: f64 = 6.0;
/// Milliseconds a frame may spend laying layer instances on the ground.
const LAY_MS: f64 = 4.0;
/// A view that has been moving this long without a rest is given its heavy
/// work anyway: a layer must not wait for ever on a hand that never stops.
const PATIENCE_MS: f64 = 1500.0;
/// How far ahead of itself a moving view asks for its ground, seconds, and every how many of its frames.
const AHEAD_S: f64 = 0.45;
const AHEAD_EVERY: u32 = 6;
/// And one that has not moved for this long is at rest.
const REST_MS: f64 = 160.0;

fn now() -> f64 {
    js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("performance"))
        .ok()
        .and_then(|p| p.dyn_into::<web_sys::Performance>().ok())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// A block of colour as the ground's shader takes it: `size` cells across, up and down, premultiplied RGBA.
fn volume_group(device: &wgpu::Device, queue: &wgpu::Queue, layout: &wgpu::BindGroupLayout, size: [u32; 3], rgba: &[u8]) -> wgpu::BindGroup {
    let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2] };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("volume"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * 4), rows_per_image: Some(size[1]) },
        extent,
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("volume"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("volume"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D3), ..Default::default() })) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    })
}
