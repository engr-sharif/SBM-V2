# SBMM Site Explorer V2 — the plan

Written 2026-11-30, after measuring the current app (`BASELINE.md`), taking its
inventory (`INVENTORY.md`) and proving the new engine on the real site (§3).
This is the contract for the rewrite. It is updated in place as phases land.

## 1. What holds the current app back

The app works and is correct; three things in how it is built cap how fast and
how good it can get. None of them is a bug to fix. They are the design.

1. **Two renderers.** The map is Leaflet on a 2D canvas; the 3D view is three.js.
   Everything exists twice: two pick engines, two label engines, two drape
   systems, two style systems, a parity test to keep them in step. A layer is
   re-draped on the CPU every time the 3D scene is rebuilt (4,000–6,000
   polylines, up to 913,000 ground samples).
2. **Data is parsed, not streamed.** Every payload is base64 text inside a
   script. A first visit downloads **84 MB** before anything is on screen, and
   the app holds **410 MB** of memory after boot.
3. **One thread, and logic only a browser can test.** Drawing, layout, parsing
   and tile building share the main thread. Because the logic lives in browser
   code, proving a change takes a browser: the full test matrix is two hours.

## 2. What V2 is

**One engine, written in Rust, that draws the map and the 3D view as the same
scene — and a thin TypeScript shell around it.**

| | current | V2 |
|---|---|---|
| language | 63,000 lines of plain JavaScript, no types, no modules | **Rust** for the engine and every compute kernel (compiled to WebAssembly; the same code also runs natively for tests and tools). **WGSL** shaders. **TypeScript** (strict) for the interface |
| graphics | Leaflet canvas + three.js r160 (WebGL2) | **wgpu**: WebGPU where the browser has it, WebGL2 where it does not, from one set of shaders; chosen at start by a self-test |
| 2D and 3D | two programs kept in step | **one scene, one camera.** The map is the 3D scene seen from above; going from plan to 3D is a camera move |
| ground | a mesh built per tile on the CPU, 1.5–2.7 million triangles | **one grid mesh, drawn once**; the GPU displaces it from the survey's own 16-bit heights. Level of detail is continuous (no pop, no seam), ~200,000 triangles |
| layers | objects rebuilt and re-draped when anything changes | **data resident on the GPU**, draped by the shader. Switching a layer is a flag |
| data | base64 in scripts, all at boot | **a binary pack streamed by need**; first frame from about 2 MB |
| threads | one | the engine draws in its own worker where the browser allows; compute in a pool; the page thread only runs the interface |
| picking, labels | one implementation per view | **one each**: a spatial index and a label engine in Rust |
| tests | 32,000 lines of browser harness, 2 h | rules proven **natively in milliseconds** (`cargo test`); a small browser suite for what only a browser can show |

### What does not change

These are carried over as written, and each gets a test before its feature is
called ported:

- every published number: Pile 1 at **278.4 yd³**, EA's printed areas, the water
  and drainage references. A kernel is ported only when the same golden passes;
- the coordinate system, the DEM stack order, "analysis and display read the
  same heights";
- the password gate, the watermark burned into every export, session files
  from v2 to v8 loading, the voice rules;
- the cultural-resources data stays protected — here by leaving it out. The
  current app carries it behind an acknowledgement; V2's pack carries none of
  it (the builder refuses it, `--verify` and the suite say so), which is a
  decision, not a gap: it comes back only by the project lead's word;
- **double-click still works.** The data pack has two transports: HTTP for the
  hosted and installed app, and script files for a folder opened from disk;
- no analytics, no CDNs, no network calls from the app.

One thing of the current app's is deliberately not carried: its command
line. Every capability behind its 82 commands is to be reached from the view,
a card or the layers panel — a tool's key, a button where the thing is, the
find box for a layer, a place or a coordinate — and typed input survives where
typing is the point (a coordinate, a distance and bearing, hole names).

## 3. The proof (done), and the streamed engine (phase 1, in progress)

Before committing the plan to Rust and WebGPU, the riskiest part was built:
`v2/` holds a Rust workspace whose engine draws the real site with the
photograph on it. It first loaded the grid whole; it now **streams**: the page
downloads a 0.43 MB boot bundle, draws, and fetches the rest by need.

![the site in the country around it, WebGL2](img/engine_country_webgl2.png)

![plan view: the same scene from above, WebGPU](img/engine_plan_country_webgpu.png)

Same machine, same software renderer, 1440 × 900:

| | current app | V2 engine |
|---|---|---|
| download before the first frame | 84.2 MB | **0.43 MB** |
| first frame after the page opens | 6.6 s | **0.19 s** (WebGPU), 0.67 s (WebGL2) |
| whole test session (three views, both zooms) | 84.2 MB | 7.7–8.3 MB, 454–484 files |
| draw calls for the ground | one per tile (9–30) | **1** |
| triangles | 840,000 (std) – 2,690,000 (high) | 203,000 (site) – 584,000 (low over the mine) |
| frame, site overview | 1,008 ms (std) – 3,299 ms (high) | **171 ms** (WebGL2), 227 ms (WebGPU) |
| frame, low over the mine | — | 327 ms (WebGL2), 410 ms (WebGPU) |
| frame, plan view at 0.5 ft/px | Leaflet (a different renderer) | 247 ms (WebGL2), 299 ms (WebGPU) |
| engine CPU per settled frame | tens of ms of JavaScript | **0.1–0.6 ms** |
| works on WebGPU and WebGL2 | WebGL2 only | both, verified by reading pixels back |

What is in it:

- **the pack** (`sbmm-pack`, `sbmm-core/src/pack.rs`): heights as the survey's
  16-bit integers in 257 × 257 tiles (predicted, byte-split, deflated: 16.5 MB
  for every level of all three grids), the photographs as JPEG tiles (15.3 MB),
  a manifest, and two transports written from one build — `http/*.bin` and
  `file/*.js`. Every decoded height is checked against the source grids: 0
  mismatches;
- **the ground** (`sbmm-core/src/terrain.rs`): continuous level of detail over
  whatever tiles are resident; it refines only into tiles it holds and asks for
  the ones it lacks, so the picture is always whole and sharpens as data lands;
- **the photograph** (`sbmm-core/src/pages.rs`): a page table on the GPU says,
  for every spot, which loaded picture is the finest; the shader looks it up
  per pixel. The plan view and the 3D view are the same lookup;
- **the light**: per pixel from the survey's own heights, and the photograph
  shown as photographed — multiplied by (light now) ÷ (light then), exactly 1
  until the sun is moved.

26 native tests cover the rules (the patches tile the ground exactly once,
neighbours differ by at most one level, streaming converges, eviction never
takes what a frame is using, the codec round-trips and refuses damaged data).

Since then (same phase):

- **the app** (`v2/app`): a strict-TypeScript page around the engine, built
  twice from one source — hosted (ES modules, the pack over HTTP) and
  **portable**, a folder that opens by double-clicking `index.html`: one classic
  script, the engine and every chunk of the pack as script files, nothing
  fetched;
- **the camera** (`sbmm-core/src/rig.rs`): one rule — the ground under the
  pointer stays under the pointer. Drag pans, the wheel zooms about the cursor,
  a right-drag orbits about the point it began on, with inertia and eased
  flights that always settle. The lens follows the tilt: straight down it is a
  two-degree lens, a true map; tilting opens it to perspective. Plan and 3D are
  one camera, and an idle view draws no frame;
- **the country around the survey**: public USGS 3DEP elevation and NAIP 2022
  imagery out to 12 miles, on the app's own lattice (`tools/world`; it agrees
  with the survey to a median of -0.09 ft over 665,962 shared nodes). It is a
  second ground that tucks itself under the survey wherever the survey has
  ground, Clear Lake is drawn as water, and the reading under the pointer says
  when it is public data and not the survey;
- sky, haze with distance, skirts under patch edges, heights kept on the CPU so
  the pick needs no read-back.

- **layers (phase 2, begun)**: a layer is declared once, in a catalog, and that
  one declaration is the map layer, the 3D layer, the legend, the names and the
  pick. Fifty-seven of the current app's read-only layers are converted and
  verified against their sources (decision units, waste piles, the storm
  network, EA's design and boundary GIS, EA's native CAD in its 21 groups, the
  2026 survey, site areas, samples, the datasets, the survey contours).
  Nothing is draped vertex by vertex: a segment is one instance, and each
  pixel it covers finds the point of ground it shows and asks how far that
  point is from the line — so a line lies exactly on the ground at every level
  of detail, is hidden by a hill in front of it, and is a pixel wide at any
  distance. Switching a layer is a flag.
  - *Only what is in view is drawn.* A layer's instances are arranged once by
    place, in cells with a box around each; a frame draws the runs the view
    can see. A layer of thousands of segments is also kept reduced at 1 to 32
    ft, and the coarsest set whose error is under three quarters of a pixel is
    the one drawn. EA's CAD contours are 444,000 segments: a close view of
    them draws about 8,000, the whole site about 60,000.
  - *And only what is in view is laid on the ground.* An instance is made once
    from the layer's geometry and laid on the ground afterwards: a cell the
    first time it is in view, and again when the ground under it has changed,
    for at most four milliseconds a frame. So a layer of half a million
    segments costs one sort when it arrives (0.1 s here, where laying all of
    it at once was 0.6 s — and 0.6 s again every time the ground sharpened).
  - *Names.* Placement and collision are in the engine, the same in plan and
    in 3D: the more important name is kept, a point's name steps round its
    neighbours, nothing is placed under a panel, and a name behind a hill is
    not shown. The page draws the text (a browser sets type well) into one
    picture a layer; the engine draws quads from it on whole pixels. The
    current app prints none of these names on the map.
  - *The page* has the layer panel (find a layer by name, opacity, zoom to,
    legends; what was on is remembered), a chip naming what the pointer is on,
    and a card with the feature's attributes, fetched when asked for, that
    flies to the feature;
- **work (phase 3, begun)**: the store of what the user makes changes only
  through four edits, each of which knows its own inverse, so undo and redo are
  a property of the store and not something a tool implements. Distance, area
  and point are the first tools on it. A feature's numbers are not stored:
  they are worked out from its points and the ground when asked for (plan
  length, the same path walked over the ground, rise and grade, area,
  perimeter, lowest and highest ground). The user's features and the sketch in
  hand are two layers of the engine's own — draped, named and picked by the
  same code as every other — so drawing is the same in plan and in 3D, and a
  drag still moves the view in the middle of a sketch. A point aimed within a
  few pixels of a vertex of anything drawn lands exactly on it (Alt held: on
  the ground itself). A feature's shape is changed by dragging its points,
  and a double-click adds or removes one — each one edit to undo. A line's
  card charts the ground along it. The work goes out as GeoJSON (WGS84 and
  State Plane) in the shape the current app reads, and as a table; and a
  place is found by name in any layer, on or off;
- **kernels (phase 4, begun)**: the current app's Rust kernels — volume,
  contours, the fill, the flow path with its conduits, the drainage map, the
  simplifier — are a library of the workspace (`sbmm-kernels`): moved, not
  rewritten, no unsafe code, and run beside the JavaScript reference on the
  same jobs with every value identical. The first one is wired in: any area —
  a pile, a decision unit, one the user draws — has its volume on its card,
  worked out in the worker on ONE of the survey's grids (the finest covering
  the footprint) from that grid's own nodes, fetched for it. **The golden
  number holds: Pile 1 (Fig 2) is 278.470 cu yd of fill and -48.409 net from
  the pack's tiles, the kernels' answer over the whole rasters to the last
  figure** (278.4 / -48.1 in the current app; 278.5 / -48.3 in the running
  app, whose outline is the pack's, kept to 1/128 ft);
- **places and notes are names and nothing else**: a class of a layer may
  draw no geometry at all and only write. The lake, the impoundment, the
  ponds, the operable units and the stockpiles are named in their own type
  styles, each once the thing it names is forty pixels across on the view
  (a point in the pack carries how big the thing it stands for is), and the
  1,668 text entities of EA's CAD — contour elevations, lot areas, road
  names — are written where EA wrote them from two feet to the pixel and
  closer. Such a name is picked by the name itself, end to end; nothing
  snaps to it; a search that goes to one frames the thing by its size;
- **analyses run in a worker, on the survey's own nodes**: a job is stepped
  (`sbmm-compute`) — each step goes as far as the tiles in hand allow and
  says what files it needs — in a worker started from a Blob, the one way
  that works from a folder on disk too; the page hands it the pack files it
  asks for. What it reads is each survey grid exactly as surveyed: beside
  the tiles the view draws, the pack carries each grid's OWN tiles where the
  two differ (the 1-ft surveys' holes; the 2-ft survey under the 1-ft ones,
  which is its own product), and the builder reads all three grids back
  through that path and holds them against the rasters: 39.4 million nodes,
  none differ;
- **the raindrop**: where water set down at a point goes — the current
  app's kernel and its chaining of windows, moved to Rust and the same to
  the last bit of every path point on 21 runs against the app itself; the
  storm network in the pack with its rims and the two pipe mouths the lidar
  never saw worked out when the pack is built (25.6 and 27.1 ft, as the
  app finds them). A run is kept as a feature: its line over the ground in
  stretches, the pipes it goes through drawn as EA drew them, the ponds it
  fills, one edit to undo. **A drop in the Herman Impoundment fills it to
  1,341.5 ft and leaves through the south barrel and its line: 812.2 ft of
  pipe to the outfall**, the current app's number, from tiles streamed for
  it (138 files, 5 MB, the first time). The drains can be left out (the
  run then fills the impoundment to its rim, 1,343.8 ft, and goes over
  it) and any conduit taken as broken from its card (the south barrel
  broken, the water takes the north one); a run's card opens when it lands;
- **the gate**: the current app's password gate, key for key (a browser
  unlocked there is unlocked here).

![layers on the ground, tilted, WebGL2](img/layers_3d_webgl2.png)

![names in plan: decision units, site areas, wells and borings](img/names_plan_webgl2.png)

![a distance, an area and a point, measured in plan and seen in 3D](img/measure_3d_webgl2.png)

![EA's notes, road names and contour elevations over the lots](img/notes_plan_webgl2.png)

![a raindrop in the Herman Impoundment: the pond it fills, and the pipe it leaves by](img/raindrop_webgl2.png)

Measured by `v2/app/test/run.mjs` (real pointer events; WebGPU, WebGL2 and the
portable folder over `file://`): first frame from a **1.10 MB** bundle; a
whole session of zooming, tilting, orbiting and switching layers streams about
6.5 MB (it was 12: imagery is now asked for at the level the shader will
sample, so ground seen at a low angle no longer fetches tiles it cannot use). On the software renderer a low tilted view to the horizon is 636,000
triangles and about 0.6 s with no layers. A layer costs the software renderer
about 20 microseconds a segment in view — half in its vertex stage, half in
rasterising — so the two default layers add a tenth of a second and the
survey's 30,000 contour segments, all in view at once, add 0.7 s. A GPU does
that work in well under a millisecond; the numbers that matter are the ones
from a real one, and the diagnostics line is there to collect them.

**What blocks the page's thread, measured** (every call into the engine timed
over a session with all 58 vector layers on): a height tile goes in in 1 ms and a
picture in 0.01; the frame's own work is 1.6 ms with the default layers. The
two things that were ever long are a layer's geometry going in (0.1 s for the
biggest, EA's contours: 445,000 edges) and its linework being reduced to a new
level (0.06 to 0.1 s). A late frame is only seen while something moves, so the
rule is that **neither happens in a frame of a gesture**: both wait for the
view to rest (or for 1.5 s of unbroken movement, so a layer cannot wait for
ever), and the suite switches the biggest layer on as a flight begins and
requires that no frame of the flight carries it. The pick index is one run of
numbers built in two passes (it was a list per grid cell and a second copy of
every edge: 21 MB for that one layer). With that, moving the whole engine to a
worker buys nothing that can be measured here, and would cost every call from
the page its answer in the same task; it stays in the plan (§2) for when a
real GPU's numbers say the page's thread is what limits a frame.

**What the ground wears.** The photograph, or a reading of the lidar itself:
relief, slope (0–45°, the current app's scale), the way the ground faces, and
elevation — with contours over any of them. None of it is a raster that is
computed, stored or streamed: the terrain shader works each out per pixel from
the height tiles it is already drawing, so a change is the next frame, the sun
relights it, and it is there at every zoom from the whole site to a foot a
pixel. (The current app computes each as a job, per grid, and keeps the
picture.) The slope and the facing are the gradient at the lattice's nodes,
mixed between a cell's four corners, so the colour does not show the cells it
was read from; a colour that means a value takes the relief lightly, and level
ground is exactly the legend's colour. The facing is the bearing the ground
FALLS towards, and ground within a degree of level has none. Contours are a
pixel wide whatever the slope, every fifth heavier, at an interval that
follows the zoom (six pixels of ground, up to the next of 1, 2, 5, 10 …), and
thin out where they would run together. They are for looking at; the contours
that go into a drawing are the kernel's, as before. The pointer reads the
slope (degrees and per cent) or the facing while the ground wears it, from the
finest ground in memory. Measured on the software renderer the photograph's
frame is unchanged and a reading costs about a third more (sixteen more
height lookups a pixel).

**Drawing sheets on the ground.** A layer may carry a PICTURE: EA's fourteen
registered plan sheets are each one, laid over the rectangle its registration
gives it (the plan was turned north up when it was registered, so a sheet
drafted on a turned grid arrives as a turned plan in a transparent frame). The
pack holds the registered PNG byte for byte — `--verify` reads each back
against `data/design/` and its rectangle against `data/design_ea.json` — under
a key of its own (`i/sheet_c_103`), fetched when its row is first switched on
(0.3 to 3.3 MB a sheet; none in the boot bundle). It is draped the way every
layer is: a box through the survey's height, each pixel asking where in the
rectangle the ground it shows is, so the sheet lies on the ground in plan and
in 3D at every level of detail and a hill in front hides it. Pictures are
drawn under all linework, wherever their layer is listed. The layer's own
geometry is the sheet's footprint, so the sheet is found by name, flown to and
picked like any layer. Seen from far off it is filtered between smaller copies
of itself that the page makes when it arrives; its colour is multiplied by its
alpha there too, in the numbers, because a bitmap the browser calls
premultiplied is one WebGL2 will not take and WebGPU would quietly undo. In
the current app a sheet is two things — an image overlay on the map, and a
separate drape mesh in 3D with its own switch that a preset could silently
turn off (v25); here it is one layer with one switch.

**Trees.** The current app's table of 24,310 trees (both lidar surveys: where
each stands, its height, the radius of its crown, a form, the photograph's
colour) goes into the pack as one chunk of 340 kB with ONE thing added by the
builder: the ground each tree stands on, read from the survey's own grids, so
the view stands a tree up without asking the ground for anything (12 trees
have no surveyed ground under them and are left out; `--verify` reads every
tree back against the table and its ground against the grids, to 0.02 ft).
A tree is one instance of one of twelve small meshes — three forms at four
levels of detail, generated — in a buffer written once,
in the order of 512-ft cells of ground; a frame picks a level for each cell in
view by its distance and draws that cell's trees of each form: a few hundred
small draws and nothing uploaded. The colour is the current app's one rule,
ported to the bit (its hash is past what a JavaScript number holds exactly,
and is worked the same way). They are drawn in the ground's pass against its
depth, so a hill hides a tree and a tree hides a boundary behind it; in a plan
view the photograph already shows every tree, so they fade in as the view
tilts and none is drawn straight down. A tree is pointed at as it stands: the
pointer's ray against each crown as an upright ellipsoid, the nearest one in
front of the ground (24,298 of them, a fraction of a millisecond), offered
after whatever lies on the ground there and never named on a mere hover —
where trees stand they are under every pointer. Its card says what the
lidar's canopy says: height, crown, form (the crown's shape, not a species),
the ground it stands on. Not yet: shadows.

**Buildings.** The 73 footprints EA drew as a building's or a shed's outline
stand as solids: each from 1.5 ft under its lowest ground to an eave at the
lidar's height for it (the current app's rule and its clamps: 7.5 to 22 ft,
6.5 to 10 for a shed), a gable along the long side of a plain four-cornered
footprint and a flat roof otherwise, under the photograph's own roof colour.
EA's structures layer holds 30 more that have no walls — sidewalks (one is
four acres), concrete slabs, decks, roof overhangs — and those are left on
the ground: the current app stands all 103 up, behind a row that is off. The
builder makes the mesh in one chunk and `--verify` builds it again from the
source and reads it back; the view draws it in one call beside the trees, against the
same depth, fading in with the same tilt. What is measured is the footprint,
the height and the colour; the roof's shape is not, and its pitch is a common
one. The mesh says which of its triangles are which building (and each one's
height as the lidar read it, its eave as drawn, its footprint and ground), so
a building is pointed at like a tree — the ray against its own triangles —
and its card says "about N ft · lidar" with the number as it was read, beside
the eave it is drawn to where the two differ. Where a tree and a building are
both under the pointer the nearer is offered first. Not yet: fences, poles.

**The drainage map is in the pack.** The current app works it out in the
browser the first time its row is ticked: 5 to 10 s over 21.6 M cells and half
a gigabyte. The builder has the same rasters and the same kernel natively, so
it runs the job once at build time (twice: again with the outfalls left apart,
for where-the-water-goes; 8 s in all) and ships the answer as four ordinary
layers — catchments by outlet, by first capture (60 ponds, 5 inlets), the
longest flow paths, and the four classes of where the water goes — that draw
the moment their row is switched on. `--verify` runs the job again from the
pack's own storm chunk and holds it to the recorded numbers: 403.03 / 293.45 /
282.01 ac by outlet, 403.03 / 84.14 / 197.87 / 293.45 ac by class, the three
named ponds at their levels through their conduits, no loop and no flat.
Recomputing it when a conduit is taken as broken is the worker's, later.

**Overtopping.** The kernel is in the library, to the bit (20 runs against the
JavaScript and its own host code, 1.6 million values, none different). It is a
job of the worker like the raindrop: one window of the survey's own nodes from
the pack's tiles an attempt, a wider one when the water runs to the window's
edge; the answer equals the whole-raster analysis value for value for the
impoundment (drains working and left out), Frog Pond and Green Pond. What the
August-2026 survey measured at the impoundment (the water level, the two
discharge pipes' inverts, the sandbag crest) travels in the pack beside the
storm network, reduced as the current app reduces it. On the page it is a
button on a water body's card: the levels in the order the rising water meets
them (1,336.45 surveyed; the pipes at 1,341.55, +5.10 ft, 109.2 ac-ft; the
sandbag crest at 1,343.54; the rim at 1,343.84, 160.7 ac-ft), and a slider
that raises the water on the view through the 44 rows of the stage table with
each way out marked, and a button that sets a raindrop down at the first way
out and keeps its route. The rim band is on the view with it (below); the rim's
own overflow route is a what-if on the same card (further on).

**Water that moves.** A line's stroke can say it is water moving, and how
fast: the shader then runs the line's own pattern the way its points run —
beads of light down a raindrop's run, its dashed legs marching through the
pipes, and the dashes of the drainage map's longest flow paths, which the
kernel traces from the furthest cell down to the outlet. It is one number in
the catalog and a clock in the frame's globals: nothing is uploaded and no
geometry is made, where the current app keeps a particle buffer per route.
The view asks for a frame every other refresh only while such a line is
drawn and *Wind and moving water* is on; it is off where the renderer is software or
the system asks for less motion, and then each is the still line it was, to
the pixel. With it off, or nothing to move, a view at rest draws nothing.

**Close to the ground.** A photograph runs out a few hundred feet up; under
that the ground used to be a blur painted on a hill. Three things take over,
and none of them is surveyed, offered under the pointer, or in a plan view.
*What it is made of*: seven pictures that tile — grass lying, crumbs of earth,
broken rock, asphalt, leaves, and two broad ones, clumps and humps — made from
numbers in the page's worker the first time the ground is looked at closely
(`sbmm-core/src/fabric.rs`, `fabric.wgsl`). They are shapes and no colour: how
each speck leans and how light it is against those round it, so the sun of now
rakes across them and the photograph keeps its own colour. Each is taken less its
own average over a pixel of the photograph, so nothing is put in that a photograph
of this ground could contradict and the ground is no lighter for it; what is finer
than a pixel of the view is averaged away before it is read. Which one a place has
is the land cover's, wandering across the edge between two. *What grows*: grass,
weeds and small stones, planted on lattices fixed to the world in three rings
about the eye out to 330 ft (`sbmm-core/src/meadow.rs`, `meadow.wgsl`). An
instance is a cell and everything about it is worked out in the vertex shader
from the cell's own number — what grows there, how tall, which way it leans —
in the photograph's own colour at its root, so a hillside of it is the
photograph's hillside with a nap; all that is uploaded is a map of the ground
round the eye, and of that only the strip the eye has moved into. A blade or a
stone that would be a pixel or two sinks into the ground before it is: that was
the speckle on a hillside a couple of hundred feet off. Lines and
symbols are laid over the grass as over the ground. *Trees from beside them*:
a fourth level of detail with a forked trunk, limbs, and masses of leaf with
sky between; every crown is pushed about by waves of its own, so no two are
alike, and leaves a few feet from the eye are let through when it stands in
one. A wind stirs trees and grass while the view is in use and dies down
nine seconds after: a view left alone is drawn to its last sample and rests.
The shapes are designed in a native previewer and every shader is read,
checked and translated to WebGL2 natively before a browser sees it.

**The sun.** A small dome in the layers panel is the sky seen from above,
north up, with the sun as a dot to drag (or to turn and raise with the arrow
keys): the photograph is relit from the lidar, the relief and the solids are
lit, and the sky follows. It starts where the sun was when the photograph was
taken — the south, 33 degrees up, which is the one light the photograph's own
shadows agree with — and *As photographed* puts it back to the pixel.

**A phone.** The same page: the layers panel starts closed and opens over the
whole view down to the tools; a card is a sheet across the bottom; rows and
switches are sized for a finger. A place that is gone to is framed in the
part of the view a sheet leaves in sight — the engine knows where the page's
panels are, and frames again when a sheet comes or goes, until a hand moves
the view. `test/phone.mjs` drives the hosted build on a phone's screen with
taps, one finger and two: it is up after 1.13 MB of the pack (the current
app's first view needs 84), the page cannot be scrolled out from under its
own chrome, and the panel, the card and a boring's log fit the screen.

**Where you are.** A button beside the view's own asks the device for its
position and draws it on the ground: a dot inside the circle it could be
anywhere in, through the site's affine both ways (a foot on the site). The
first fix brings the view to it; a position miles from the surveyed ground is
said in words and the view stays. Nothing is made up: no device, a refusal or
no answer is a line of words, and the dot is there only while there is a fix.

**Boring logs.** What was logged down each of the 44 holes of the 2025
investigation travels as a chunk of its own (13 kB at most), fetched when the
hole is asked about; `--verify` reads each back as the source's own record.
The card leads with the log — the native contact as the logger wrote it, the
strata reading beside it, bedrock, groundwater, depth, who drilled and who
logged — then the strip log, and the hole's tables leave as one CSV; the
dataset's row, which was made from the log, folds away under it. The strip,
the rows and the CSV are a module of the page with no page in it, tested in
node against the current app's own module for every hole: the CSV and the
rows are identical, the strip element for element except where the current
app prints one text over another — there the later one is left to the
shape's tooltip, which is the rule the current app's log window already
follows.

**The log as a sheet.** The strip on a card is the quick look; *Log sheet*
on the same card opens the log as it is read: one inch to five feet (or ten,
or twenty), the graphic log, every stratum described in words, the drives,
the readings, the lab values and the remarks each in a column of its own, by
depth or by elevation, the column headings held still above while the log
scrolls under them. The drawing is the current app's sheet tier of its
column renderer, ported and held to it element for element for all 44 holes
at three widths (the optional columns drop from the right as the window
narrows; the description is never dropped). *Compare* stands the hole beside
its three nearest — or any two to six chosen — on ONE elevation datum, the
highest ground at the top, with the native contact, the top of bedrock and
the water level joined between neighbours that both met them and the
distance between two neighbours said under them; a neighbour's name opens
its own log. The card it was opened from waits under the sheet, and what it
is about stays marked on the view. It prints (further on).

![a boring's log as a sheet at one inch to five feet](img/log_sheet.png)

![four holes on one elevation datum, their horizons joined](img/log_compare.png)

**Lab metals.** What the laboratory found travels as two tables — by hole (77:
the 2025 borings' and test pits' intervals) and by sample location (140, the
validated suites) — each with the screening levels it is read against, fetched
when a feature of a layer that has one is asked about. `--verify` holds each to
its source and requires every record to be within reach of a feature. The card
shows the current app's own table: an interval a row, over the ROD in red and
over the PMB in amber, a non-detect as its detection limit with its qualifier,
and what a location exceeds by the laboratory table's own lists. The markup is
a module tested against the current app's for all 217 records, to the
character.

**The fence, as a module.** The section through the borings along a line —
which holes are on it and at what station, the ground along it, the class
bands from the logged contacts, the units matched by family and the
pinch-outs, the drawing, its CSV and its section-coordinate DXF — is a module
with no page in it, with the column renderer it draws each hole by. In node it
is held to the current app's own for eleven fences at three widths: the
projections, the ground, the correlation, the rows, the CSV and the DXF
exactly, the drawing element for element (18,828 of them) except where the
current app prints one text over another, which it does 70 times; there the
later text goes to its line's tooltip.

**A layer's table.** Any layer with attributes opens as a table in the same
drawer: a row a feature, sorted by any column (numbers by size, words by the
alphabet with the numbers in them, so SB-9 comes before SB-10), narrowed by
words, out as CSV in the order shown. A row goes to its feature — its layer on,
the view on it above the drawer, its card open. The 44 borings with their two
contact statements side by side are one click away; so are the 140 sample
results. Drawers take turns: the table and a fence's section share the foot of
the view.

**The fence, on the view.** *Fence* is a tool like Distance: a line is drawn
along the borings (a click near a hole snaps to it, so a fence can be drawn
through them) and kept as a feature of its own kind — the line, and how its
section is cut: a swath either side and an exaggeration, each change one edit.
Nothing else is kept. When it is looked at, the borings within the swath are
found from the layer that has logs (which comes on), their logs are fetched a
hole a chunk, the ground along the line is the view's own, and the module
draws the section into a drawer across the foot of the view; the engine frames
the fence in the part of the view above the drawer, since a drawer is a sheet
across it. The card says what the section found; the section leaves as CSV
and as a section-coordinate DXF; the line and its swath go out with the rest
of the work (GeoJSON, DXF, the table) and are kept in a session, and the
current app's fences open as fences. Drawn through SB-9, SB-10 and SB-11 it
answers the recorded numbers: stations 0 / 463.70 / 869.19 ft, 5 class bands
over 2 spans, 9 units matched. A fence through holes named in words, the
section standing in the 3D view and the TEM behind it are further on.

**Streams, and the area that drains through the ground.** The drainage map
says where every square foot goes; flow accumulation says how much ground
drains through it. The kernel is in the library to the bit (D8 and D-infinity,
the whole site at 4 ft and 2 ft, with the storm network and without: 426,401
values against the JavaScript, none different; 2 ft in 3.7 s against 5.9 s),
and the pack ships its answer under the drainage map's heading: the *streams*
— flow lines with five acres or more above them, a class a Strahler order,
each drawn from its head down so its water runs when water is let to move —
and the *area itself* as numbers on a grid, 4 ft a cell on a log scale of
acres (below).
A stream is a channel on the ground: where a link crosses a pond of the
drainage map (a depression that fills before it spills) the kernel's line is
the flood's own shortcut to the pour point, not a channel, and it is not
drawn — 101 of the 108 links have ground under them, 2.5 of the 12.1 miles
are across ponds. The verify runs the job again and holds the recorded
numbers (84.09 ac through the impoundment's two barrels, 197.82 ac the
largest, 12.10 mi to order 4) and the identity that makes the two maps one
analysis: summed by the drainage map's own label, every outlet's exits are
that outlet's catchment, to the square foot. Not yet: D-infinity as a choice,
the design storm that reads this raster.

**Numbers on a grid.** A layer may be VALUES: a grid over the ground whose
cells are steps of a declared scale (a byte a cell: none, or one of 255 steps
from the scale's low end to its high end, evenly or evenly in the logarithm),
with the colours along the scale and the unit. The engine paints it — and
paints each smaller size it will be seen at from the GREATEST of the four
cells a cell stands for, so a channel a cell wide is still a cell wide from
across the site, where a mean would have lost it at the first halving — and
keeps the steps, so the ground under the pointer can be asked what the layer
says there: the status line reads "≈ 200 ac upstream", and the layer's own
scale in the panel (its colours, its decades, its unit) carries a mark at that
value. A step is a 254th of the scale, so a reading is good to two figures
and says "about"; at either end of the scale it says "this or beyond"; a
number someone will quote is on a feature's row. Flow accumulation is the
first such layer (half a megabyte for 5.4 million cells). On a pond of the
drainage map every cell reads the pond's value — what passes through it —
where the kernel's own raster is a fan of stripes along the flood's forest.
A grid need not come from the pack: an analysis's answer is handed to the
engine at run time, as steps or as the numbers themselves (which the pointer
then reads between the cells' middles), and drawn and read the same way. The
overtopping analysis's RIM BAND is the first — every flooded cell within 3 ft
of the rim's low point, red where the water gets out, 29 kB as it travels for
the impoundment — and because what matters in it is its LOW values, its
smaller sizes keep the least of their cells, not the greatest. Which size of a
picture is read now comes from how far the ground is, not from how the
picture's place changes between neighbouring pixels: at the edge of a tree in
front of the ground that change is a jump, the size it picked was a few
pixels standing for the whole picture, and for a grid those are a solid
colour — every tree was outlined in it. The TEM slice arrives the same way
(below), and the excavation's isopach is one baked into the pack; the runoff
depth is the same kind of thing and will be.

**The design storm.** How much water, over the drainage map's own catchments.
The kernel is in the library to the bit, with the level-pool routing of a pond
beside it (502,277 values against the JavaScript — the site for three storms,
the sixty first-capture catchments, the ponds routed, the corners — none
different; `exp`, `log` and `pow` are V8's own routines, because the
platform's differ from them in the last bit on one argument in eleven). The
builder then runs what the current app runs in the browser, the way it builds
it: every storm its dialog offers (2-, 10-, 25- and 100-year 24-hour, and the
25-year 1-hour), over the outlets and the first captures, with the D8
accumulation raster for TR-55's channel test and NRCS Type IA; each pond EA
names is routed through its own stage table — the overtopping analysis of its
water's outline, with the August-2026 survey where it applies — and the
volume is split over where the water goes. It ships as one chunk (200 kB:
the numbers, and each hydrograph thinned to the greatest of its steps so its
peak is kept) and the verify holds the recorded numbers: 6.4 in over 978.49 ac
at CN 82.2 is 356.69 ac-ft; Tc 54.6 / 6.5 / 27.8 min and peaks 438.9 / 427.7 /
392.7 cfs, 1,034.8 for the site; the impoundment rises 1.59 ft to 1,338.04 and
stays under its pipes, Frog Pond leaves through its culvert at 1,415.74 and
Green Pond, which its water reaches, through its outlet at 1,394.50. On the page it is a drawer across the foot of the view: a storm
picked, the site in three numbers, the catchments, the ponds and what became
of each in words, where the water goes, the hydrographs as one chart, CSV.
The land cover the curve numbers are read off is a layer of KINDS — the same
grid of steps as an amount's, each step a kind with its name and colour, and
halved for distance by the kind most of its cells are (a road or a roof wins
a tie over the grass beside it) — so the pointer reads "Mine waste · CN 94"
and the legend lights the kind it is on. The depths are provisional until the
Atlas 14 export replaces them, and the drawer says so. A storm of one's own
is run in the worker (further on). Not yet: a cover drawn over; the runoff
depth as a map; a report sheet.

**The keys, to look up.** A *?* beside the name opens what the keys and the
gestures do — one panel, put away by a press anywhere else.

**The TEM geophysics.** The contractor's 1,032 soundings — each an inverted
model of the ground's resistivity in 20 layers to 394 ft — are in the pack as
they were measured: a point a sounding, and the models themselves as one chunk
(`g/tem`, 155 kB). A sounding's card leads with its own model, resistivity by
depth, a step a layer. The four kernels that work from them are in the library
to the bit (`tem`, `temmap`, `temwaste`, `temseep`: 977,201 values against the
JavaScript, none different — every method of gridding, the derived maps, the
base of waste and the conductive route as the current app builds their jobs).
The first of them on the page is the SLICE: the ground's resistivity at one
depth, or at one elevation. Its layer is declared by the pack and has nothing
in it (`worked: "tem"`); switching it on is what asks. The worker fetches the
soundings, grids them once — kriging on a 20-ft grid, the contractor's own
settings with their lengths in feet, 3,305 nodes within 60 ft of a sounding —
and KEEPS the grid, so every slice after the first is a pass over a layer or
two: the depth slider is answered in a few milliseconds, with no file and no
gridding. The slice comes back as numbers and is handed to the engine like the
rim band: drawn on the ground in the colours of a resistivity (4 to 48 Ω·m,
the 2nd and 98th percentile of every measured value, along a logarithm), read
under the pointer between its nodes, marked on its scale. A depth between two
layers' middles reads part of each, as the current app blends them; a level
slice reads each node at the model's own ground less the elevation, and holds
nothing above the ground. Where a sounding stands the slice says what the
sounding measured, to 0.03 in the logarithm at the middle of the 1,032. A
number that was worked out is said under the pointer as itself ("9.27 Ω·m"),
not as a step of a scale ("≈ 9.3").

![the TEM slice 30 ft below ground, the soundings over it, WebGPU](img/tem_slice_webgpu.png)

A second layer is the maps a slice cannot be, DERIVED from the same kept grid
by the `temmap` kernel: an INTERVAL — the layers between two depths, or two
elevations, as one value a node: their geometric mean, the resistivity along
the layers and across them, the conductance in siemens, the anisotropy — and
THE TOP OF THE CONDUCTOR, how far down the model first goes below a
resistivity, its elevation there, how thick it is. Each is on the scale the
current app gives it (a resistivity on the slice's own colours, value for
value; a conductance on the same colours turned round, so conductive is the
same end; a depth bright where it is shallow), with the sentence that says
what it found, and the recorded numbers hold: the top 30 ft is 14.9 Ω·m at
the median and 0.64 S, anisotropy 1.04; ground below 10 Ω·m lies under 3,186
of the 3,305 nodes, its top 23.7 ft down and 26.8 ft thick at the median, 947
of them at the surface. The map follows the slice's own way of gridding, and
a map that cannot be made (nothing below 0.01 Ω·m) says so in words.

**The ground cut open.** A slice draped on the surface says what is under the
ground; it does not show it there. So the ground can be cut open to the slice:
a rectangle of the survey's surface is lowered — by the slice's depth, or to
its elevation — and wears the model where it now is. Its floor is the slice at
its own depth; its sides, which are the cells that span the rectangle's edge,
are the model down through the ground, ruled every 50 ft; soil where the model
does not reach. Trees and roofs that stood there go with the ground, and what
is draped on the ground is not draped in the cut.

![the ground cut open 150 ft to the TEM model, WebGPU](img/tem_cut_webgpu.png)

It is done where a frame is made, not where a model is. The worker hands the
engine the gridded model once, as a BLOCK — 128 slices by depth, each cell a
step of the slice's own scale, 0.7 MB — and the engine keeps it as a block of
colour on the GPU (a 3D texture). The cut itself is two numbers in the
frame's globals: the ground's vertex shader lowers what is inside the
rectangle, its fragment shader looks the block up at (east, north, feet
lowered). So deepening the cut, or moving it, asks for nothing and works
nothing out: the slider moves and the next frame is the cut at that depth.
And it stays UNDER THE MIDDLE OF THE VIEW as the view is moved (unless it is
let go, when it stays where it was): pan across the survey and the ground
opens where the view looks, its sides a section through the model wherever
they now stand.
Straight down on a sounding the floor's pixel is the scale's own colour for
the slice's value there (62, 192, 183 drawn for 58, 194, 187 at 30 ft), on
both renderers.

**What the TEM says about the waste and the water.** Two more layers are read
against more than the model: the pack carries, beside the soundings, the
native contact each 2025 boring logged, EA's water bodies and the
impoundment's surveyed water level (`g/tem_ref`, read back whole by the
verify). *The base of waste* is those contacts kriged over the survey
footprint less open water, with the depth of the TEM's steepest drop in
resistivity as a drift only where it cuts the leave-one-out error by a tenth
— and here it does not: ±12.4 ft from the borings alone, ±12.2 with the TEM,
±12.8 for the holes' plain average, r = 0.45 over 13 holes; the layer's own
sentence says so. *The conductive zones* are the harmonic-mean resistivity of
a band of elevations under the impoundment's water, what of it is conductive,
and the least-resistive way through it from the impoundment to the lake: 0 to
100 ft under the water, conductive below 6.32 Ω·m, the way 951 ft long and
10.0 Ω·m at its worst point, no zone joining the two waters; a threshold set
by hand above that joins them. Both are the current app's kernels and its
recorded numbers. What each found is seen where it is: the way as a line with
its worst point marked, the five borings the base-of-waste map proposes
(where it is least sure) as places — notes an analysis hands the engine
under its own name, which stand beside another's and go with their layer.

![the conductive zones and the least-resistive way from the impoundment to the lake](img/tem_zones_webgl2.png)

**Down one point.** A click on any of the TEM's maps, where nothing else is
under the pointer, opens what the model says down that point: its value at
the slice, the model layer by layer as a chart over what the NEAREST SOUNDING
measured (interpolated, over measured), the slice's depth ruled across both,
the model's own ground, and the nearest boring's logged contact where one is
within 150 ft. The sounding it is read beside is a click away.

**Out of the app.** Each of these maps leaves as a grid for a GIS: one zip of
an ESRI ASCII grid (its nodes cell centres, its first row the north row),
the projection that says where it lies (EPSG:6418 as ESRI writes it) and a
readme that says what it is — an .asc can carry neither, and two downloads
from one click are what a browser blocks. The zip is written on the page,
stored, with no library; a test parses it back and holds its checksums
against node's own.

The model as a VTK block, the TEM behind a fence's section and its place on
the report sheet are further on. Not yet: sections that are no fence's.

**The model against the borings, and probes that are kept.** Under the slice,
*Against the borings* reads the gridded model every foot down each 2025 boring
inside the survey, through the classes its logged contacts set (waste to the
native contact, native to the top of bedrock, bedrock to the bottom of the
hole). It reports the median per hole and class, the pooled median and
quartiles per class, and the one resistivity that best tells waste from native
by balanced accuracy, either way round. It is the current app's `calibrate()`
moved into the worker, held to that code to the bit: 13 holes; waste 16.6 Ω·m
(quartiles 9.9–22.4), native 9.56 (6.68–13.1), bedrock 17.2 (11.0–29.4); waste
above 13.8 Ω·m at 70 %, printed beside the 79 % that depth alone scores (waste is
what lies on top) — with a row a boring and a CSV. Interpreted,
planning-level, and it says so. A probe opened by a click on a TEM map can be
*pinned*: it becomes an ordinary point of the user's own carrying the depth it
was read at, so it is in sessions, the exports and undo with nothing new (a
current-app session's pins open as pins). Its card reads the model there as
it stands now. Two or more pins compare on one chart, each pin's model down
its point in its own colour, with a CSV.

**The excavation against the lidar.** EA's residential excavation bottom less
the ground under it, worked out when the pack is built by the current app's
isopach kernel, ported and held to the JavaScript's own numbers over the same
job: 204,014.18 ft³ of cut (7,556.1 yd³), no fill, 203,975 of 642,710 cells
changed, 13,021 left out at the raster's own edge, and the picture's checksum
at two display budgets. The volumes are summed at the surface's 1-ft cell;
the picture is every second cell, cut red and fill blue either side of no
change, which is not drawn — a difference within the two rasters' height
steps (and, where the ground is a coarser grid than the surface, twice its
slope times the cell it cannot resolve) is none. The layer's features are
EA's fifteen limits of excavation, each with the cut inside it by the same
kernel with the limit as its ring, beside EA's own area times the depth: they
agree to 0.3 % but for three limits where part of the polygon is not compared
at all — no ground under it in the shipped grids, or the surface's own edge
(Lot 25: 3,183 of 3,310 ft², 117.9 yd³ against 122.6) — and together they
hold the whole cut. The surface is the ground less the depth
the sheets call for, not an EA TIN — the layer says so.

**The cut inside an area of one's own.** The surface travels in the pack as
its own chunk (`g/surf_res_excbottom`, listed in `g/surfaces`: the raster's
steps, deflated as differences along each row — 1,426 × 4,199 heights, read
back step for step), so the same comparison can be asked inside any ring. An
area's *Volume* — a drawn area's, or any polygon's on the view — answers as it
did (the ground against the surface across its own edge) and, where the area
lies on a design surface, adds the cut to it: the isopach kernel in the
worker, the ring as its limit, over every grid of the survey finest first.
Lot 13's limit asked this way is the pack's own row for it to the last
figure (846.4 yd³ over 22,848 ft², said as "850 cu yd over 22,848 sq ft");
half of it is half of it. An area away from every surface is answered as
before, and the surface's heights are fetched only when an area first lies
on it.

![The excavation against the lidar](img/isopach_webgpu.png)

**What a card is about is marked.** With a card open, the view shows what it
is about: the feature's own shape again in white over its own colour — a
polygon's rings, a line, a ring round a point — or, for what stands (a tree,
a building) and for a point the TEM is read at, a ring at its place. One
thing is marked at a time, in the engine's own overlay (so no layer row
switches it off), and the mark goes when the card does, however the card
went.

**What a card is about stays in sight.** A sheet across the view (a card on a
phone, a drawer anywhere) covers part of it. When a card opens for something
the sheet now covers, the view moves it — up or down only, at the scale it
had — into the part still showing; with nothing across the view, or for
something whose middle is not on the view at all, nothing moves.

**The shaders, as a WebGPU browser takes them.** The suite runs on WebGL2,
where the shaders reach the browser translated; a WebGPU browser reads them
as they are written and is stricter (a derivative taken inside a branch that
depends on a varying is refused), and a page whose shaders it refuses goes on
working on WebGL2, so nothing else would say. A short check
(`v2/app/test/webgpu.mjs`, in CI) opens the built app on WebGPU's software
adapter and holds that it is on WebGPU, that nothing was refused, and that
the ground is drawn closed and cut open. It was written after the cut's
shader was refused exactly so, and it fails on that shader.

**Drafting.** A dimension is its two points and how far its line stands off
them (a third click says where; the length is written at its middle and is
the engine's, like every number). Text is words at a point: typed in the
tool's line, set down with a click, changed from its card. A redline is drawn
with the pointer held down — with that tool in hand a press is a stroke, not
the hand that moves the view — and is kept with no more points than its shape
needs. What has been made can be moved, copied, turned (by pointing, or by an
angle typed), mirrored across two points (the original is kept), offset (by
a distance typed, to the side clicked, or through the point clicked; a ring
pushed in past its middle is refused, not kept inside out), taken apart into
its edges, and joined with the lines whose ends meet its ends. Each is one
edit: one step to undo, said in its own words ("explode Area 2"). The
operation in hand is drawn as it would be left before the click that makes
it. A raindrop's run is where the water went and is only ever copied, as a
plain line. The geometry is `sbmm_core::draft`, the current app's own rules
(the mitre that is cut square past ten times the distance); the store keeps
a dimension, words and a stroke as what they are (`Note`), the session and
the current app's session files carry them both ways, and they leave on
layers of their own — `SBMM-DIM`, `SBMM-TEXT`, and `REDLINE`, one layer so
the redlines can be frozen together.

**Shapes read off the ground.** With the Trace tool a click asks the worker
for a shape there, and what comes back is the user's own, like anything they
drew: a pile's edge (the memo's top-hat residual grown from the click, with
the current app's 35-ft opening, 18-ft pre-smooth and 0.30 rim slope), the
closed contour round a place (a quarter foot above the ground clicked), or
the line where the slope breaks (S turns to the next kind). A raindrop's card
has *Catchment*: the ground that drains through where the drop set down, as
an area. Each is one kernel of the current app over one window of one grid;
the worker's answers are held to the harness's recorded numbers
(`tests/pack.rs`: 0.2248 ac for Pile 3 part 1, the impoundment's 20.36 ac at
1,336.83 ft, 154.1 ft of toe, the swale's 3,046 cells).

**A pad on an area.** Any area's card has *Pad*: a level pad graded on it at
the mean of the ground round its edge, its 3:1 side slopes run out to where
they meet the ground — what it cuts, what it fills, the net to haul off or
bring in, and all the ground it changes, its daylight lines drawn
on the view with the graded surface's contours (every fifth one named). The
elevation and the slopes are changed in the card; *Balance* finds the
elevation at which cut is fill (the current app's bisection on a coarsened
raster, confirmed on the fine one); *Keep daylight line* makes it an area.
On one of the user's own areas the pad is kept with it (`Note::Pad`), in the
session too, and the current app's design surfaces open as their footprint
with the pad planned on it.

**Sections along a line.** A distance's card has *Sections*: a drawer across
the foot of the view with a drawing a station (0+00, 0+50, …), all at one
vertical scale, the line each was cut on drawn and named on the view, the
station under the pointer marked. Where a design surface of the pack lies
under the swath — the residential excavation bottom — each drawing carries
it under the ground with the cut shaded between them, the end areas written,
and the volume by average end area in the drawer's head, less the two
rasters' tolerance as the isopach has it. How far apart and how wide are
changed in the drawer and kept with the line (`Note::Sections`); the current
app's sections open as their line with their spacing. CSV: a row an offset.

**Files in.** *Open…* (and a file dropped on the view) takes a session, a
DXF drawing, or a CSV of points; each is one edit. A drawing is read as the
current app reads one (`sbmm_core::dxfin`: releases 12 and 2000, lines,
polylines, arcs and circles, points, text; a drawing not in State Plane feet
is refused in the reader's own words, not placed wrongly). A table's columns
are guessed as the current app guesses them (`sbmm_core::csvin`: by name,
then by the size of the numbers; latitude and longitude go through the
site's affine), each row with a place becomes a point named by its id and
carrying the row's other columns onto its card, into the session and out
with the GeoJSON; a table whose columns do not say, or none of whose points
is on the site, is refused. Both readers are held to the JavaScript value by
value (45 drawings, 96 tables). An imported table is points of the user's
own, not a layer of its own with a switch: known, and the next step.

**The log, printed.** The log sheet's *Print* prints the current app's sheet
— Letter pages of 43 ft at one inch to five feet, the header block and the
column headings again on every page, the drawing 7.5 in wide so the scale
printed is the scale stated — from a frame of its own. `logprint.ts` is
character for character the current app's document for all 44 holes (79
pages). Two more ports wait for their place on the page: the EXIF reader a
photograph is placed by (`exif.ts`) and the TEM model as a VTK file
(`temvtk.ts`, byte for byte).

**A photograph kept where it was taken.** The camera button takes pictures
(the camera itself, on a phone) and keeps each as a point with its picture:
placed by the picture's own GPS tag through the site's affine, else where the
device is (if it is being followed), else where the view is looking — and its
card says which of the three, because they are not equally sure, with when
the picture says it was taken. The picture is kept upright and no larger than
1,600 pixels on its long side, in the session (which grows with it); it
leaves in GeoJSON as where and when, without the picture. The current app's
photographs open with theirs. The EXIF reader is the current app's, value
for value over 97 hand-made files and 4,000 spoiled ones.

**A sheet of the work.** *Report*, beside the exports, prints what has been
made: the view as it stands (drawn then, with whose it is in its corner), and
a section a feature with its card's rows — a photograph with its picture —
on Letter pages, the planning-level caveat once at the foot. The numbers are
the cards' own; nothing is worked out for the sheet.

**A fence through borings named.** With the fence tool in hand, the holes are
typed in its line — `9 sb10 SB-11` — and the fence runs hole to hole in that
order, taking those holes and no others (the current app's `FENCE SB-9 SB-10
SB-11`). A name that is not on the view is said, not skipped.

**What a storm pipe can carry.** A conduit's card says what it carries
flowing full — Manning's equation — where its size, its material and a slope
of one kind are known, and where one is not, which: of the 27 conduits two
have all three today (the impoundment's two mains, 29 cfs each, lidar ground
at both ends and so provisional), and every other says what is not yet
surveyed. A surveyed invert against lidar ground is no slope. The job is the
current app's (`js/pipes.js` `jobFor` and the `hydraulics` kernel); the pack
now carries each conduit's material beside its size. No design flow is put
through the pipes here, so there is no grade line.

**The TEM model as a file.** *VTK*, beside the slice's grid, writes the whole
gridded model as a legacy-ASCII VTK structured grid — a point a node and
layer at the layer's mid-depth under the model's own ground, double
precision because an easting is 6.37 million feet — byte for byte the
current app's file.

**A drawing sheet laid out flat.** The pack carries all twenty sheets of the
set whole, as they were plotted (`s/full_<sheet>`, with one list, `g/sheets`,
of each sheet's size and how a pixel of it is a place on the ground: one
affine for the page — plans are drafted turned — or one a plan where a sheet
draws the same ground twice; a sheet of details or notes has none). ⤢ on a
plan's layer row, or the panel's own list, lays a sheet out square to the
screen: the wheel or a pinch zooms about the pointer, a drag moves it, and the
part in view is drawn into a canvas the panel's size (a twelve-megapixel
picture scaled as an element is more than a browser will composite close in).
With a tool in hand a click on a plan is that tool's click on the ground,
snapped to a vertex as on the view, so what is made is an ordinary feature —
on the view at once and drawn back over the sheet, on each plan of a sheet
that has several. A click on a title block of such a sheet, or anywhere on a
sheet that lies nowhere, is refused in words. *On the ground* takes the view
to where the plan lies.

**The rim's overflow as a what-if.** Where a conduit carries the water out
below the rim, the overtopping card offers *Rim overflow, what if*: a raindrop
from the rim's low point which is not let fall back into the water it left
(the drop job takes the water body's ring as ground it may not enter), kept as
a feature named for what it assumes.

**Holes standing in the ground.** A boring, a test pit or a well that has a
depth stands in the ground as a column: 180 holes of five layers in one chunk of
19 kB (where each is, the ground there, how deep it went, its bands). A hole with
a log is mine waste to the native contact the logger wrote down, native soil to
the top of bedrock, bedrock to its foot: the rule a section's class bands are
drawn by. A 2025 test pit is its mercury against the ROD and PMB levels, the
worst of the samples that cover a depth; any other hole is one band, "not
logged". `--verify` reads the chunk back against its sources by other code at
every quarter foot of every hole, 33,725 depths. A column is a twelve-sided prism
a band, with a wider collar at the native contact and at the water level: one
mesh, one buffer written when a row is switched or a section stands, never when
the view moves; never thinner than 2.4 ft on the ground nor three pixels on the
screen. It is drawn twice: with the ground, against its depth, so it is solid
exactly where the ground is cut open; and with the layers, faint, where the
ground hides it, so a hole is seen through the ground once the view is tilted.
A pointer on it names the hole and says what the hole is at that depth. While a
section stands, the holes on its wall are not columns: a hole is drawn once.

**Legible drawings.** A section's plot is held to the current app element for
element; its words are not. A hole's heading sits over its collar where there is
room and otherwise as a one-line flag beside a leader, staggered so that no two
texts meet, and every hole is named at every width. Nothing in the section or in
Compare is under 10 px. The drawing is three pieces (plot, station axis, keys)
and the drawer pins the axis at its foot, so a tall section scrolls under its
stations rather than being shrunk off the scale it states. The TEM behind it has
its own colour bar; the standing wall is drawn on an earth-coloured face. The
card's strip log states its horizons in the right gutter, and Compare prints the
scale it is drawn at. The list of what was made says a thing's name once, with
what it measures beside it; a traced run's card offers no geometry edits and
names its pipes in the network's words. Legends say kinds in words.

**A finger and a pencil.** What a hand needs is decided event by event, from the
event's own pointer type and clock (`gesture.ts`, pure; `touch.ts`, in front of
the view's other listeners). The body carries `touch` while the hand is a finger
and every touch rule in the stylesheet hangs on it: every control is 40 px to a
finger, what a hover reveals is always shown, and on a phone the tools are one
scrolling row with undo and redo pinned, the view's buttons stand in the top
corner, and cards and drawers stop short of them. There is no + and − there (two
fingers zoom), and what is read gets the room. Where there is little height (a phone, a
tablet on its side, a laptop) the panel folds how the ground is lit and what is
under it into two buttons of one line. With a tool in hand, a finger
held still for 350 ms raises a magnifier above itself (the frame just drawn,
enlarged 2.5 times, a crosshair on the point) and the point is placed where the
finger lifts, snapped as a click would be; a second finger drops the placement
and the two pinch. While there is something to finish, a bar under the thumb says
Cancel / Undo point / Done. With no tool, a finger held for half a second opens
what it is on, or the ground's own card there. The engine's pixel tolerances are
multiplied by the pointer's bluntness. A touch while a pencil is down, or 150 ms
after, is the palm. A tap's late click never reaches a card that rose under the
finger. Not yet: pressure as width on a redline, a magnifier on the flat sheet.

**What has been made, managed where it is listed.** The list under Measurements is
a small tree: folders first, each with a count, an eye and a lock; then what is
loose. A row is a feature (its kind as a small picture in the colour it is drawn
in, its name, what it measures), and how it is kept is the store's: a colour of its
own, hidden, locked, the folder it is in. Each change is one edit said in its own
words ("hide Area 3", "move 3 to Borrow study"), for however many features it is
made on, and is in the session; the current app's colour, visibility, lock and
group open as these. A hidden feature is not drawn, named, picked or snapped to; a
locked one is drawn and picked and refuses, in the store itself, to be reshaped,
moved, taken apart or deleted, in a sentence that names it. A colour rides on each
of the feature's instances beside its class. Rows are chosen with a click, Ctrl or
Shift (a long press under a finger) and a bar under the list acts on all of them;
names are typed in place; the arrows, Space, Delete and F2 work the list from the
keyboard. A kind is put away above the list as a layer's class is, which is the
view's doing and not an edit. *Clear all* asks once and is one undo. GeoJSON
carries `colour`, `folder` and `hidden`; a drawing leaves hidden features out and
gives a coloured one AutoCAD's nearest colour index.

**What is made is kept.** The work is written as it is made in the browser's own
database (`keep.ts`), which has room for a field day's photographs, and in the
small store beside it while it is small enough, which survives a tab closed in the
same breath; the one written last is the work. The versions before a clearing, and
one every few minutes, are kept (twenty) and listed under *File*, *Earlier…*; going
back to one is undone like anything else. A write that fails is said beside undo
for as long as it is so, with the session file as the way out. Two tabs are two
views of one work: a tab reads again what another has written. A feature this
version cannot read (a newer one made it) is kept as it was written, said, and
written back; it costs nothing else. A shape being drawn when the page went is in
hand again. On the way in from a file, what is not taken is counted in words: a
volume's own base, a pad battered inwards, a row of a table whose place is off the
site. A drawing's bends (a polyline's bulges) are drawn as the arcs they are.

**Tables as layers, layers as files, contours at any interval.** A CSV can
also come in as ONE layer of the user's own. A dialog shows how its columns
were guessed (easting and northing or latitude and longitude, the id, an
elevation) with the first rows, lets each be changed, and states every refusal
in words. The layer gets one symbol and colour, a column to name points by and
a column to colour them by: numbers on a ramp of five equal steps, words as
kinds, each with its legend. It has its own row under My work, its own table,
a card a row with every column, and pick and snap. It is kept by the work
store, so bringing it in, restyling it and taking it away are one edit each,
and it travels in the session under `layers`; the current app's sessions open
their `datasets` as such layers. Any layer's row offers *Export*: GeoJSON in
State Plane feet or WGS84 through the site's affine, and a release-12 drawing
with a CAD layer a class (`sbmm_core::layerout`, sharing the work's own
envelope). A layer not yet here is fetched first; one of the TEM's leaves as
the grid it already has. Contours at any interval and base are the worker's
`contours` job: the current app's kernel over one window of the finest survey
grid that holds the view or one of the user's areas, held line for line to the
kernel over the same ground as a grid of its own; past 4 million cells or
200,000 points they are refused in words. They are one layer of the user's
own, every fifth level named, and leave as a drawing with each line at its
elevation. Not yet: the accumulation, the isopach and the runoff as grids.

**The view, kept.** Where the view is — its target, the bearing looked along,
the tilt, the range, plan or 3D — is written to the browser within a second of
its coming to rest and put back at the next visit, at once and with no flight.
A record is believed only when every number in it is finite and it is a view
of this site: its target within 4,000 ft of the surveyed box, its range
between the rig's nearest and four times the whole-site range. Anything else
is no record and the visit opens on the whole site, which is itself kept as no
record at all. A view named in the address (`?view=x,y,bearing,tilt,range`, or
`view=home`) wins. One button beside the view's own opens the rest, on a phone
as on a desk: the standard views (top; looking north, east, south and west at
26° down; the south-west isometric — on 1, 2, 4, Shift+3, 5 and 6, since 3 is
plan-or-3D), up to twelve views saved by name (a thirteenth is refused in
words; none is dropped to make room), *Fly round* — once about the target in
24 s, stopped by any key, press or wheel, not begun under reduced motion — and
*Picture*, the view as a PNG at the canvas's own size with whose it is in its
corner. A pair of numbers typed in the find box is a place: State Plane feet
in either order, or a latitude and longitude through the site's affine. It is
offered first and gone to with nothing dropped there; a pair off the surveyed
ground is said to be. A padlock by the "?" puts the gate up at once, the "?"
panel chooses the idle limit under the key the current app shares, and a line
counts the last thirty seconds down. The gate itself is unchanged, and a key
pressed behind a gate that is up reaches no tool.
`test/viewstore.test.mjs` and `test/goto.test.mjs` hold the reading of a
record and of a coordinate; one block of the suite holds the rest.

**Overtopping for any water, and its chart.** The analysis is on the card of
every water body EA mapped and of every area of the user's own: the ring is
where the water stands, and the August-2026 survey's facts go only where its
water-level shot lies inside it. Frog Pond leaves through its culvert at
1,415.74 ft, under its rim at 1,416.04; Green Pond through its outlet at
1,394.50, under its rim at 1,399.14. A ring drawn as EA's polygon is the same
analysis; one off the survey is refused in words. Under the slider is the
stage–storage chart: storage and area against the level, the ways out and the
surveyed levels as rules, the slider's level a cursor; its table leaves as
CSV. Where the water leaves through parallel barrels the card says so
("through the two 24-in pipes"), and the discharge is the conduit chain
itself, laid out by the worker from the network (`discharge.rs`, the current
app's `pipeChainRoute`): the spine, each barrel beside it in its own drawn
line, then ordinary descent from where the pipes let the water out. The pipe
length is the spine's alone (812.2 ft for the impoundment). *Clear water*
closes the analysis and takes away every raindrop run as one edit, which one
undo brings back. Not yet: a raindrop set down in the impoundment says nothing
of the second barrel on its card, and a chain run's fall is taken over its
length on the ground alone.

**Drawing exactly.** A point aimed within a few pixels of what is drawn and
on lands on it: a point that stands for something (a well, a boring, a
structure, a point of one's own), a vertex, where two lines cross, the middle
of an edge, the foot of the perpendicular from the sketch's last point, or —
last — the nearest point of a line. Of those in reach the kind decides, in
that order, which is the current app's; between two of a kind, the nearer. The
tool's line says which, by kind and by whose it is ("midpoint of Distance 2",
"intersection of Lot 25 and Distance 3"), and the mark on the view has a shape
for each. A class put away, a place that is only a name and the sketch itself
offer nothing; with Alt held nothing does. With Shift held the next point is
held to the nearest of the bearings fifteen degrees apart from the last — the
current app's polar step; east, north and the 45s are among them, and square
is exact to the last bit — said as a bearing and a distance. A snap in reach
is taken first, and a Shift-drag is still the hand that turns the view. A
point can be typed instead of clicked: a key that begins a number opens the
tool's line, which reads an easting and a northing, a latitude and a longitude
(through the site's affine), `@dx,dy` from the last point, `@d<a` (a distance
and an angle counter-clockwise from east, the current app's rule), or a bare
distance along the line to the pointer. It is placed exactly there, with no
snap. What cannot be read, has no last point to be measured from, or is
nowhere near the site is refused in words and nothing is made. The geometry
is `sbmm_core::snap`, held by arithmetic; the reading is `app/src/typed.ts`,
held in node; the suite types a line to 150.0 ft at 45 degrees and lands on a
midpoint and a crossing to the hundredth of a foot.

**What a walk through the app found.** Someone who had not built it walked
the app with a camera, and what they tripped on was put right. The view's keys
are single letters, so a key is left to whatever is being typed in — but only
to that (`typing.ts`): a tick box or a button last pressed takes no letters,
so ticking a layer no longer makes every key go dead; a list chosen from with
the pointer gives the keyboard back; the search box leaves it on Enter and on
a second Esc. The top band is the tools' and the tool's line: a card and a
sheet laid out flat open under it, level with the layers, and the tool's
reading is the last thing its line cuts short. With a drawer at the foot the
layers panel scrolls as one under its name; with a section standing, the
panel and the card have their height back. The ways out of what was made wrap
inside the panel. A sheet laid out flat draws the sketch in hand as it is
placed, finishes it on a double-click as the view does, and can have the
view's width (*Wide*). A storm of one's own takes any hours, and the storm it
replaces is set back until it is answered. A fence typed by its borings
switches their layer on if it is off, and the view goes to it. A card says a
unit after its number, not in the label, and leaves out the storm network's
own bookkeeping; a layer row's tooltip is its whole name. When the browser
takes the graphics away the view says so, with the way on (a reload: what was
made is kept as it is made) — it used to go black and say nothing.

**A volume against a chosen base.** An area's volume is taken against one of
the current app's four bases: the perimeter TIN (the memo method, still the
default and the golden number), a best-fit plane through its edge, its lowest
rim point, or a level elevation typed in. The card names the base and restates
its rows; the base chosen is kept for the visit. Ground below the base is the
current app's "cut", so a level base above all the ground is all cut and none
standing. *Range* asks once for what moves the answer: the volume with its edge
moved 1 and 3 ft in and out, and the lidar's tenth of a foot over it; the five
bases the current app's range runs are folded beside it. The
*Cut/fill map* is the ground less the base cell by cell, red below and blue
above on a scale symmetric to the deeper end, read under the pointer in feet;
it is on the view only while its card is open and its box ticked, on the layer
an overtopping's rim band uses (the one asked for last holds it). Pile 1 and
Lot 13 agree with the current app on every base to the last
figure (`support/volume_ref.mjs` runs the current app's own functions).

**Answers put right.** Where an independent check found the current app's own
answer wrong, the kernel stays its port and the correction is round it. A routed
pond catches all the ground whose water meets it before any other routed pond
(small depressions taken as full), and what leaves it runs on down the ground to
the next: in the 25-year storm the impoundment takes 33.05 ac-ft off 84.09 ac and
stands at 1,338.04 ft (the current app: 16.93 off 37.90, 1,337.27), and Frog
Pond's water reaches Green Pond, which leaves through its outlet. Each pond whose
conduit carries water says what size would carry it, and the site's peak is given
for Type IA, Type I and a storm nested from the table's own depths. A pad's raster
grows until its slopes have met the ground; a small or narrow area is counted
whole; sections close at the line's end beside the corridor's own volume; and an
area partly off the survey, partly water, or crossing itself says so in one form
of words.

**Canopy stands.** Any area's card has *Stands*: every patch of canopy 6 ft
or taller inside it, closed by a one-cell disc and larger than 500 sq ft,
each kept as an area named "Stand N" (numbered on from the stands already
kept) with its canopy area, ring area, mean and tallest canopy on its card and
in the exports — all of them one edit, so one undo takes them back. The canopy
height model is the pack's `a/canopy` chunk (the steps of `data/chm.png` in a
design surface's format, 5.1 MB), fetched the first time the job asks and
never in the boot bundle; `--verify` reads it back node for node. It covers
the mine-area window only, and an area off it is refused in those words. The
window, the settings and the rounding are the current app's `runStands`;
`tests/pack.rs` holds the job to it ring for ring over three areas
(`support/stands_ref.mjs`), to the bit. A session opened again keeps what was
found of each feature (it used to drop it).

**The TEM behind a fence.** Where the pack has the TEM model a section's
drawer has *TEM*: the gridded model (the worker's `temgrid`, asked once for
each way of gridding) is read down the fence's own ground and painted behind
the columns in the drawing's station and elevation frame, on the slice's
scale — the current app's `gridValue` and section painter ported and held to
them value for value and pixel for pixel (`temsection.ts`). Standing, the wall
carries it: the resistivity section in its trench with each boring's column
at its hole. Which fences have it is remembered for the visit.

**What has been made as a table.** *Table*, beside the exports: a row a
feature with what it measures and what it carries — a CSV's own columns among
the columns — sorted, narrowed and saved like any layer's table; a row goes
to its feature, and the table follows what is made.

The report sheet also carries what the TEM's layers on the view say — the
slice as it is cut, a map derived from it, the base of waste and the
conductive zones, each with what it found — ahead of what was made.

**The offline copy.** The hosted app can be kept on the device: *Keep an
offline copy*, at the foot of the "?" panel, fetches the page's own files
(the build lists them in `shell.json`, with a stamp of what they are) and
every chunk of the pack (the page names them: it has the index) — about
135 MB — saying how far it has got. The page does the keeping; the service
worker (`public/sw.js`) only answers requests, and until a copy is kept it
answers none. With one kept, a chunk is answered from the copy first — chunks
are named by their content, so a kept one is right for ever and a newer build
fetches only what changed — and everything else from the network first, the
copy when there is none, so a deployed change wins the moment it can be
reached. The page's own files are kept as one set and replaced as one set
(fetched beside the old, then swapped), never one at a time out of passing
traffic: a copy is always one build's files. A copy of an older build says
so, and how many chunks have changed; *Remove* lets it go. The caches are
named for where the app is served from, so two deployments on one host each
have their own. The folder that opens from disk has none of this: it is
already on the disk.

**A layer's classes, one at a time.** A layer of the CAD is a group of EA's
own layers, a class each, and its legend is those classes. Each is a button:
a click puts the class away or brings it back, Shift-click shows it alone,
Alt-click gives it another colour, *as drawn* undoes all of it. A class put
away keeps its place in the layer and is neither drawn, named, picked nor
snapped to (the engine's style table and its pick both know). The search box
finds a layer by the name of one of its classes — `V-STRM`, `C-TOPO-MAJR` —
and shows that layer's classes, the ones typed lit, though it is off. What is
chosen is remembered by the class's name, so it holds across a pack built
again. This is the current app's layer manager, without a dialog of its own.

**A fence standing in the ground.** *3D*, on a section's drawer, stands the
section where it was cut: a wall along the fence's line from the ground down
to the section's datum, with the section's own drawing on it — the page draws
it for the wall and hands the engine the picture with where a station and an
elevation are on it, so each boring's column stands at its hole — and the
ground beside it cut open down to the datum so that it is seen. The cut is
the one the TEM model is seen through, given a frame of its own: a rectangle
along the fence, not the grid (one more row of the frame's globals, which
trees and roofs read too). The trench is on whichever side the eye is, each
frame, and reaches a few feet past the line on the other so the ragged edge a
cut across the ground's mesh has is behind the wall. The drawer steps aside
while it stands; lying down again, or the drawer closed, the ground is whole.
The trench and the TEM's cut are each kept in their own right: with a section
standing the trench is the cut that is drawn, and when it lies down again a
TEM cut that was open is open still.

**A storm of one's own, and storms side by side.** The pack bakes the five
storms the dialog offers; any other is run when asked. The storm run moved
from the pack's builder into `sbmm-compute` (the builder calls it, and writes
every byte it wrote before), with what a run needs beyond the storm itself —
the label rasters, the cover, the catchments and their flow paths, the
accumulation under them, the ponds' stage tables — as one chunk,
`a/runoff_setup` (0.74 MB). The worker's `storm` job reads it once and
answers in the shape of a baked storm: each of the five, asked for, is the
pack's own entry value for value. The drawer's list ends in *A storm of one's
own…*: a depth, a duration, how the rain falls in time and the soil group —
the assumptions the current app's dialog lets one change, and no others.
*Compare* sets every storm, baked or one's own, side by side: what runs off,
the peak, and how high each pond comes and what becomes of it.

**The drainage map for the drains as they are taken to be.** The pack's map
is of every storm drain working. With the drains switched out, or a conduit
taken as broken — which a raindrop already honours — the map says it is no
longer the map of the drains as they are, and is worked out again when asked:
the worker's `drainage` job, the pack's own builder moved into `sbmm-compute`
(with every drain working its four layers are the pack's, byte for byte), over
the site grid read from the pack's tiles and EA's water from a small set-up
chunk. The four layers take the pack's place — declaration, geometry and
attributes, in the forms the pack carries them (`Engine::replace_layer`, and
the stream answers for the attributes) — and the pack's own are put back when
every drain works again. Ten seconds of a worker at the survey's 2 ft; a phone
works at 4.

About 360 native tests cover the rules. Known and not yet done: the photograph is
sharpened at grazing angles only on a real GPU.

**How a frame is drawn, moving and at rest.** The scene goes to a picture of its
own and from there to the glass (`post.wgsl`). *Silhouettes are smoothed, and
nothing else is*: an edge is found by the ground's distance (over one surface the
inverse of distance changes evenly from pixel to pixel, across an edge it jumps),
so the photograph and the linework, which filter themselves, pass through as they
were drawn; names are drawn afterwards, on the glass. *A view at rest is drawn
again*, sixteen times on a GPU, each a part of a pixel over from the last, and
averaged in light; the first picture is the one the movement ended on, so it comes
into focus and then nothing is drawn at all. *A view in movement keeps what its last
frames had* (`follow` in `post.wgsl`): each frame is a part of a pixel over from the
one before, and what those had of a place is found where the place was on the glass
then, from the ground's distance and the two cameras; a colour that is none of those
there now is brought to one that is. Leaves, stones and the photograph hold still
while the view goes by, and as it comes to rest the one goes over into the other by
degrees. *A slow machine is given fewer pixels while it moves* (1, .8, .64, .5 each
way, by the pace of its own frames, `still.rs`) and every one of them at rest — but
not for a frame that was late because the page was busy, not where fewer were no
quicker, and a step that was tried back to no use is tried less and less often; where
it settled is where the next visit begins. A renderer in software draws a view at
rest once and has none of this.

*No frame waits for another's work.* The table that finds the photograph's pages is
kept up a tile at a time (working all of it out for each tile that arrived was the
longest thing a moving frame ever did); files are asked for a few a frame and layers
go in when the view has been at rest for a sixth of a second; the ground the view
will want in half a second is asked for after what it wants now; what stands is drawn
before the ground and the ground nearest first, so what they hide is never worked out.
A page of the photograph is asked for with the two levels over it: a slope that falls
away from the eye is sampled there, and without them it was the coarsest there is, a
smear between sharp ground on either side.

**Light.** With the sun where the photograph has it the photograph is shown as it
is, its own shadows in it. Moved, the ground is lit again and *shadows are cast*:
the hills' from a sweep of the whole survey's heights away from the sun
(`relief.rs`: two reads a node whatever a shadow's length, about 16 ms for the
site on every step of the dial, so a hill outside the view shades what is in it),
with how much of the sky each place sees off the same grid; those of trees and
buildings from a depth map drawn from the sun, kept until the view leaves it. The
country's light is even from cell to cell. Trees are *in leaf*: a dark crown in a
shell of leaf clusters, each a small card cut from one picture made at start-up
from numbers; a renderer in software draws the plain shapes. Still water has the
sky in it: ten bodies EA mapped, each at the lidar's own flat return (the pack
carries outline and level), the shore where the ground rises through that level,
the photograph's colour under it. It mirrors the site too: a ray off the water is
walked over a map of the survey's 16-ft ground and the crowns that stand on it,
and what it meets is seen in the photograph's own colour, the hill first and the
tree on it. The wind lies on it in patches, ruffled here and still there; the
ground a foot over it is damp; and Clear Lake is greener towards the shore. Nearer than the photograph was taken from, it is
read by a cubic rather than a straight line; where one level of it gives way to
the next the two are mixed.

**When the graphics go.** A context lost, a device lost, or a trap in the engine
starts the page again by itself, once; the view and what was made are where they
were. A second within two minutes is said instead.

**Where a longitude and a latitude are.** By the State Plane projection itself
(`plane.rs`: a Lambert conformal conic on GRS 80, PROJ's answers to a
ten-thousandth of a foot, both ways), wherever one is typed, read out of a
photograph or a table, given by a device or written to a file. The current app's
straight-line fit is up to 0.9 ft out at the survey's corners.

**Measured on the finest ground, wherever the eye is.** A view from far off holds
coarse tiles, and what a card or a file said of a line's grade used to depend on
that. The finest tiles under everything that has been made are now asked for after
what the view wants and kept beside it (`Underfoot`); a card says its measures
again when the last has come, and a file waits for them. At the survey's edge a
coarser level is not asked to bridge the gap; outside it the ground is the public
terrain's, and the card and the file say so.

**When the network fails.** Everything the page fetches is loading, here, or
failed, and one module (`load.ts`) says which. A file is given time by its size and
its answer is looked at; a failure is never kept, and what stands in its place says
why in plain words with Try again. A layer that did not come is asked for again by
itself with the view at rest, and one line at the foot of the page says what is
missing, that the connection is gone, or that a newer version is out, with Reload.
A hole whose log did not load stands on a fence as that, with nothing joined across
it, in the drawing, the CSV and the DXF. A card is of the thing it was opened on,
by its id: it follows an undo, an edit or a new name, and closes when its thing is
gone. A start that fails says whether it was the network, the graphics or the app,
and can be made with the default settings. The offline copy answers when the
network is silent for four seconds, and is never half of one build and half of
another. The idle lock counts every tab, and the password works on a plain http
address.

**Every surface, and a pad, as something to measure against.** The pack carries all four
surfaces recovered from EA's files, each its own chunk, read back node for node. One is
a design to dig to: the residential excavation bottom, 7,556 yd³ of cut. Two are EA's
own surveys of the existing ground; less the lidar they are a check and not a quantity,
so their layers say how far the two surveys stand apart (+0.01 ± 0.16 ft over 191 acres
for the site's TIN, +0.16 ± 0.27 ft for the borrow area) and give no volume. The fourth,
the finished grade, is the existing ground by EA's notes: nothing to draw, and a base
like the rest. A pad can fall — a grade, and the bearing it falls towards — with the
same slopes and the same Balance, which moves it bodily; six pads at the mean of their
rim and balanced are the current app's to the last figure. An area's volume is taken
against the four bases read off its own edge, or by name against any pad kept, any of
EA's surfaces or the Northwest Pit cap's design; sections along a line draw any of them
and keep the choice with the line. Every such comparison is the isopach kernel's, with
its tolerance. A pad is worked out at the very places it is compared at, so a volume
over all it disturbs is the pad's own cut and fill (2,055 and 2,341 cu yd against 2,056
and 2,342), and Lot 13 against the finished grade is nothing, where the current app's
volume finds 1.7 and 1.8 cu yd of difference in the interpolation. What is measured
against a pad follows it.

**The layers panel as a tool.** The panel changes in place: a row, a group and a strip
are made once and told what has changed, so the keyboard stays on the switch it
pressed and a slider in the hand stays that slider while chunks land. Beside its name,
*Presets*: seven that come with the app — the site as it stands, mine waste, the
residential design, water, investigations, geophysics, just the photograph — and one's
own, kept under a name; each is a rule for which of the project's layers are on, and
none touches what the user has made. A row's "⋯" has *Only this* (its group's others
off; with Shift, the project's). Whatever switches many layers at once is a step with a
*Back*, good while the switches stand as it left them; and when what is shown is not
the usual, one line says how, with the way back to it. The rows under a heading can be
ordered — dragged, or Alt+↑ and Alt+↓ — and from then on the top row is drawn over the
rest and is the one a click finds (`order_layers`: the layers named share out the places
they hold); *As shipped* gives the first order back. Over the scale bar a small legend
has the layers that are on and have something to say, made of the panel's own symbols
and scales and marked by the same reading at the pointer; the view goes on under it.
The trees are an inventory: a least height (the trees are laid out tallest first in each
cell, so it only ends each draw sooner), the count by form, and the table as CSV with
each tree's number in the current app, its ground and the survey that found it.

**The Northwest Pit cap.** The concept cap is read from one design file (schema 2;
schema 1 still loads), and its rows, colours, words, numbers, perimeter notes and
surface all come from it. r8 is in use to begin with, r7 is one press away, and a
newer file can be opened in their place: it is checked whole before anything changes,
refused in words when it is wrong, and kept on the device until the built-in design is
asked for again. The layers stand under *Northwest Pit cap* in Site framework, all off
to begin with, and are fetched when first needed (`d/…` chunks, checked by `--verify`
against `data/`). The top of the cap is a see-through surface drawn in the ground's
pass (`sheet.wgsl`), lit like the ground and hidden by the ground in front of it, with
its contours at their own elevations on it. The depth of the fill is a layer of values
worked out by the worker (`capfill`). The volume is worked out on every 2-ft node
inside the limit and comes to 315,382 CY against the file's 315,389 for r8, and
316,705 against 316,714 for r7. The isopach kernel, which leaves out a raster's edge
cells, gives 314,871 and 316,288; the card shows both. It is a concept, and the card
and every export say so.

**Find or do anything.** Ctrl+K, or the glass beside the layers' button: a command
by its name, by the short name AutoCAD and the current app's command line give it, or
by what an engineer would call it (`rank.ts`); a layer, switched there; anything named,
gone to, however its name is typed ("sb9" is SB-9, and SB-09, another hole, is offered
under it); a coordinate; borings after "fence"; and what the open card can do to the
thing it is of. What was done last is offered first. No row has a rule of its own: each
does what its button or its key does (`commands.ts`).

**A link to what is on the view** (`link.ts`). The views panel and the box copy an
address that says where the view looks from, the layers on it, what the ground wears
and whose card is open, written so that a person can read it. A page opened on one
shows just that and leaves what the visitor's own page remembers alone; what the
sender has made is not in it.

**The hour, and the sky it has.** Beside the dome a date and an hour put the sun where
it stands over the site (`sun.rs`: the usual low-precision solar position, within a
tenth of a degree of an ephemeris, Pacific time with its two Sundays), with sunrise and
sunset marked on the slider and the day to be played in twenty seconds. There is one
sun: moved on the dome it belongs to no hour, and *As photographed* is the picture it
always was. Moved, the sky is the hour's own (`air.rs`): its colours by the sun's
height from noon to night, the warm band on the sun's side and the pink opposite, the
disc and its glow, stars; and the light is tinted with it, warm from the sun and cool
from the sky, on what is a picture and never on a colour that means a value. Clouds are
a choice — clear, a few, overcast — walked a few steps a pixel through one picture made
from numbers, seen in the water too, their shadows on the ground if asked for. At first
light the air is thicker and mist lies on the lake. None of it is in a plan view, which
is a map. A renderer in software starts with a clear sky.

**Rain** (`rain.rs`) is the fourth sky, and comes by itself with a storm being watched,
as hard as it fell at that hour against its hardest: the sky closes over, the photograph
goes dark with wet, distance is lost sooner, water shows rings from near, and streaks
fall on six cylinders round the eye, each hidden by what stands nearer than it. No
depth is read off it.

**Water that stands is a level, not a mesh** (`ponds.rs`). A pixel of ground under the
level of the body it is in is wet; so the shader is told a level for each body and, on
an 8-ft lattice, the places it may reach. Raising it is another number.

**The storm pipes lie in the ground** (`pipes.rs`, chunk `c/pipes`): each along the line
it is drawn or surveyed on, at its surveyed invert where there is one and three feet
under the ground where there is not, which its card says. The ground hides them and they
are seen faintly through it; water runs in the ones a storm or a full pond is using.

**Watch it happen** (`watch.ts`, `scenes.ts`): the impoundment brought up to its pipes
and its rim, a design storm by the clock, the Northwest Pit filled and capped lift by
lift. A scene is a pure function of how far along it is, made from what the analyses had
already answered, so it can be dragged backwards and a number read off it at any moment
is the analysis's own.

**The site through time** (`past.ts`, `tools/past`): twelve earlier aerial photographs,
1958 to 2022, laid on the same ground from public archives, passing one into the next
along a strip or held side by side. What is shown is always said, on the view and in any
picture taken of it; nothing of them is fetched until the strip is opened.

**Fences and poles stand** (`standing.rs`) where EA has them. How tall they are is not
surveyed: a fence has a common height, a pole the one the lidar has of it (66 of 86) or
the common 34 ft, and each card says which. A thing thinner than a pixel is drawn as the
share of the pixel it covers, so a chain-link fence is there from afar and does not
crawl. Every list of them is kept by blocks of ground 400 ft on a side, and a frame draws
the runs of the blocks that are in view and near enough to be made out (`standing::runs`).
**Wires, and trees that were none.** EA drew no conductors, but the site's lidar
of January 2024 saw them: in its canopy model the way between two poles is a ridge a few
feet wide on one sag. A wire is drawn only where the model's tops lie on such a sag from
pole to pole: 16 spans, 3,609 ft, at the heights measured. `--verify` looks for the same
along every way moved 15, 20 and 25 ft aside and wants nothing. The tree table had taken
53 poles and 77 pieces of wire for trees; they are left out of V2's pack, which has
24,168 trees and says so.

**Roads** have their own grain from beside them: asphalt with its stones, thin cracks and
an edge where EA drew one; gravel with loose stones and ruts that run its way. An 8-ft
map made from EA's edges says which way each road runs. Nothing the photograph could show
is added, a road is no lighter or darker for it, and it is gone in plan and from far. The
ground at the foot of a wall is softly darker.

**What is in the ground.** The 2025 investigation's soil results, EA's mine-area soil
(2022–23) and EPA's northwest pile (2009) are here by depth, every metal with its own
digits and qualifier (`tools/build_pdi.py` → `data/pdi/`; `--check` holds them to the
laboratory tables, `--verify` holds the pack to them). The holes' columns show what was
logged, or a metal on a scale about its ROD level; the ground is seen through or cut
open; search, card, table, CSV and report read the same table. The bottom of the waste
is kriged from 111 places with the ground's height over its surroundings as drift:
±8.8 ft at a point left out against ±11.5 ft for the plain average, about 3.5 million
cubic yards over 190 acres, planning-level, and a base for an area's volume. Other
people's land is kept out by an allow-list of names and by position. Still to come:
paste pH, acid-base and XRF by depth; positions for the 1991–2001 waste-rock samples.

**The water under the site.** The wells stand in the ground as pipes with their screens
and the water in them on a date, and a water table runs through the shallow ones, kriged
round by round (62 rounds, 2000 to 2025) in the worker. A bar moves the date or plays it.
The table is held to the impoundment, the pit and Clear Lake where a gauge or survey gives
their level, drawn only within the wells' hull plus 200 ft, and fades away from wells; its
leave-one-out error is on the round's card. A well's card has its hydrograph, its chemistry
from 2000 compared season with season, and its Stiff and Piper; every water of the site is
on one Piper in a drawer. Runoff and pond samples are a layer with the same card. Source:
`data/v2/`, made and checked by `tools/build_gwater.py`. Open: a survey of the Northwest
Pit's staff; coordinates of the acid drainage pond.

**The two waters it lies between.** Clear Lake is the USGS record at Lakeport, daily since
1913, on USGS's own surveyed zero, 1,320.74 ft NAVD88 ±0.16 (`tools/build_lake.py`; run it
again to bring it up to date). The impoundment is its hydrologist's record, 2000 to
October 2026 (`tools/build_impoundment.py` says what is left out and why): by hand, EA's
transducer, and the logger set to the level surveyed on 17 August 2026. EPA's copies of
both, used before, are not: its lake stood 0.30 ft high and ended in 2015, its impoundment
was on the old datum, 2.8 to 2.9 ft low. What they say together: the shallow wells within
500 ft of the shore stood over the lake at 85 % of 940 readings, level with it at 15 and
under it at 1; the impoundment stands about 12 ft over it, 712 ft away; on every round but one some
of the water that leaves the impoundment ends in the lake down the table's own slope
(`gwater.rs`, `flow`). The table's slope is a direction and not a rate: no conductivity is
in it. The logger's own rain gauge catches a quarter of what the weather station does and
is not used. The impoundment's highest since 2000 is 1.2 ft under the discharge pipes.

**Contours that are read, and a reading at the pointer.** The table's lattice is drawn
through a cubic, so its contours are smooth at any zoom, of the elevation or of the depth
whichever colours it, at an interval that goes with the scale (`wells.rs`, `interval`). They
are named by the engine from what is in the view, each name turned along its line, kept
apart from its own line's others and from the wells' names (`Pair::marks`, `labels.rs`).
`water_under` answers for the table where the pointer is on it, in 3D as in plan. How well a
place is known goes by how far the nearest used well is, from every well of every round left
out in turn: nine in ten within 1.4 ft with a well inside 100 ft, 1.7 inside 200, 6.5 inside
400, 38 beyond.

**On foot, tours and film.** V, the figure by the view's buttons, Ctrl+K or *Stand here* on
a card goes down to eye level, 5.6 ft over the lidar, and Esc goes back. Walking keeps to
the surveyed ground: still water, steep faces, buildings and the survey's edge stop it, and
the line on the glass says which, with the ground's elevation, the bearing and the pace. A
tour is an ordered list of saved views with a dwell and a caption, flown as one continuous
path that clears the ground (`walk.rs`, `tour.rs`, `stand.rs`). Three are built in; one's
own are kept beside the views and in session files. *Save video* draws a tour, or a view
turning once, picture by picture at 30 a second, encodes it with WebCodecs into an MP4 or
WebM written by the page (`video.ts`, `mux.ts`), or records it as it plays where there is
no encoder, and signs every picture as the saved pictures are. At rest nothing is drawn,
and under reduced motion flights are jumps.

**The ground's shader has only what the view asks for** (`ground.rs`). A renderer in
software works out both sides of every branch, so what is off cost as much as what is on:
the ground's shader is made with its parts (close-up ground, sky, earlier years, rain,
cast shadows, cuts, values) in or out by switches, one pipeline to each set that is used.
With that and the blocks above, the site with all of this on it costs a tenth to a fifth
more a frame than it did with none of it.

**Every shader is checked before a browser sees it** (`sbmm-core/tests/shaders.rs`): each
module the engine makes is put together as it puts it, read, checked and turned into what
WebGL2 is given, and no fragment may read more than the sixteen textures WebGL2 promises.

**Against the current app, on every push.** `v2/identity.sh` runs the current app's
own modules under node on the jobs its cards run (fifteen references), then the same
jobs in Rust, and compares value by value: volumes, contours, sections, pads, wand
and toe, stands, trees, drops, overtopping, accumulation, the drainage map, the
storm, pipes, the TEM and its interpretations, and tables and drawings as they are
read. A change on either side that moves a number fails, naming it. CI runs it
whenever V2, the current app's code or the data change.

### The second interface

The first page listed 117 layers in one column, by where the data came from,
in a window 320 px high. What the site's team looks for first — the earlier
photographs, the water levels, the TEM model — was the hardest to find. The
page was laid out again from the question asked: headers across the top (the
four big investigations first), one panel at the left the height of the
window, one card that lists what is on, one search. The rules and the look are
`DESIGN.md`; where every layer lives is one table, `app/src/topics.ts`, held
by its own test: a layer has exactly one place, and one nobody has placed is
listed under *Other*, never lost.

A first visit has the site as it stands, the names of its areas and its wells,
and no work on it: decision units, piles and the design are a press away. Where
the machine has a graphics card it arrives in 3D, looking over the mine to the lake and Mount Konocti.

The pictures in the panel are the app's own views, taken from it by
`app/tools/shots.mjs`; take them again when what they show changes.

## 4. The scoreboard

"10× faster" is these rows. Baselines are measured (`BASELINE.md`, software
renderer, 4 cores); targets are what each phase is held to.

| | baseline | target | by phase |
|---|---|---|---|
| download before the first frame (hosted, first visit) | 84.2 MB | ≤ 3 MB | 1 |
| boot to first interaction | 6.6 s | ≤ 0.7 s | 1–2 |
| memory after boot | 410 MB | ≤ 120 MB | 1–2 |
| frame, every layer on (software renderer) | 4,676 ms | ≤ 300 ms | 2 |
| frame on a real GPU | not measurable here | 120 fps at 1440p, no frame over 16 ms while moving | 2, on the RTX machine |
| switching a layer | 44–680 ms | under one frame | 2 |
| longest main-thread block while moving | 179 ms (tasks of 5–9 s on software GL) | ≤ 4 ms | 1 |
| drainage map, 2 ft | 5.8 s | instant for the shipped defaults (baked); ≤ 1.5 s recomputed | 4 |
| proving a change (quick loop) | 129 s, plus 2 h of browser matrix | ≤ 20 s natively, ≤ 15 min of browser | 0–4 |

## 5. Phases

Each phase ends with something that runs and a row of the scoreboard measured.
The current app stays at the repository root, untouched and passing, as the
reference until the cut-over; V2 grows under `v2/`.

**0 — Foundations.** *Done:* baseline, inventory, toolchain, the engine proof.

**1 — The engine.** The data pack (format, the Rust builder that makes it from
`data/`, both transports); paged streaming of heights, photographs and shade;
the camera rig with inertia; the sky and the "as photographed" light carried
over from the current app; a frame scheduler that spends a fixed budget per
frame on uploads so nothing hitches; hosting in a worker; the backend
self-test. *Exit:* the terrain view matches the current app's fidelity check
(brightness 1.00 of the photograph) at 10× the frame rate, first frame from
≤ 3 MB.

**2 — Layers.** Lines, points, polygons, labels and rasters as GPU-resident,
shader-draped layers; the spatial index and the pick; selection; the readout
and legend registry; the layer tree. Then every read-only project layer (the
23 data modules: decision units, piles, EA's GIS and CAD, storm network,
samples, datasets, trees, built features, site areas; the cultural layers are
left out by decision, above). *Exit:* every
layer row of the current app draws in V2, in plan and in 3D, from one
declaration.

**3 — Work.** The feature store with undo and redo, sessions (v2–v8 load),
snapping, drawing, measuring, the modify tools, sheets and sheet marking,
exports (GeoJSON, DXF, CSV), reports. *Done:* the store with undo and redo,
distance / area / point / raindrop, snapping, reshaping, GeoJSON (WGS84 and
State Plane), CSV and DXF R12 out, and session files: this app's own, and the
current app's `.sbmm.json` opened INTO what is here as one edit — a line, a
profile and a redline as lines, an area and a volume as areas, a spot as a
point, a raindrop's run as it was traced, a fence as a fence; what V2 does not
keep yet (dimensions, text, design surfaces, sections, photographs) is counted
and said, never dropped in silence.

**4 — Kernels.** All 23 compute kinds in Rust, and all 23 are: volume,
isopach, contours, flowpath, catchment, overtop, drainage, accum, runoff,
hydraulics (with the host's job as `js/pipes.js` builds it), the four TEM
kinds, the design pad and its balance, the cross-sections, the four smart
boundaries (pile wand, contour snap, toe/crest, canopy stands), tree
detection and the four analysis rasters. Each is held to the JavaScript two
ways: the current harness's own numbers at its own tolerances, and an
identity run against a reference the JavaScript writes
(`tests/support/*_ref.mjs`), in which nothing differs in any of them — down
to `Math.cos`, which is V8's own and is ported, because the platform's
differs in the last bit for one argument in fifty and a sloped pad is made
of them. Each
proven natively against its golden; SIMD and threads where the browser allows;
the shipped analyses baked at build time.

**5 — The suites.** Water, storm, drainage and runoff; borings, logs and the
fence; the TEM suite; EA design and the cap design; field mode, touch, the
offline copy.

**6 — The wow.** A continuous plan-to-3D transition; real terrain and imagery
beyond the survey from public sources (USGS 3DEP lidar, NAIP); the lidar point
cloud itself as a layer; water that visibly flows along the computed paths;
time of day; saved camera paths.

**7 — Cut-over.** V2 moves to the root, the current app is archived, CI and the
handover file are rewritten.

Order of work inside a phase is by what the next thing needs; the port ledger in
`INVENTORY.md` is the checklist (90 modules, 23 kernels, the layer rows).

## 6. Decisions taken, and the ones that are yours

Taken (say so if any is wrong):

1. **Rust + WebGPU/WebGL2 + TypeScript**, as above.
2. **The 144 MB single HTML file is replaced by a folder** you unzip and
   double-click, plus the hosted/installed app. One file cannot stream; a folder
   can, and still needs no server.
3. **Oldest browser supported: anything with WebGL2** (2017 onward). WebGPU is
   used where present.
4. **The current app is frozen** except for fixes; new features go to V2.

Yours, not blocking: **how it runs on your own machine.** Frame time on a real
graphics card cannot be measured where this is built (it has none): `?` then
*Copy the numbers* gives them.
