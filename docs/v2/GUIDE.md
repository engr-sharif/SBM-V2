# SBMM Site Explorer V2 — user's guide

Where each thing is and what its numbers are. **?** beside the app's name lists the keys; so does the table at the end.

## Opening it

Two builds, one app.

- **Hosted** (`v2/app/dist/hosted`): served over the web; the data streams in as the view needs it.
- **Portable** (`v2/app/dist/portable`): double-click `index.html`. Nothing is fetched.
- **Offline copy** (hosted only): **?** → *Offline copy* → **Keep an offline copy**, about 135 MB. It then opens with no signal; **Update the copy** appears when the build has changed, **Remove** lets it go.
- **Password**: the current app's. An unlock lasts 30 days; 5 minutes without input locks it.

`?gl` in the address forces WebGL2; `` ` `` shows frame times.

## Moving about

The view, and the buttons at its right edge. Plan and 3D are one camera.

- Drag pans, the wheel or a double-click zooms about the pointer, right-drag or Shift-drag turns and tilts about where the drag began.
- **3** (or the button under the compass) switches plan and 3D; **N** puts north up; **H** or **Home** shows the whole site; arrows move a third of the view.
- On glass: one finger moves, two zoom and turn.

The status line gives E, N and ground elevation under the pointer, and says *USGS 3DEP* beyond the survey.

**What the ground wears** is the row at the top of the Layers panel: **Photo**, **Relief**, **Slope** (0–45°+), **Facing** (the bearing it falls towards) or **Elevation** (NAVD88). **G** steps through them. Slope and facing read at the pointer. **Contours** (**C**) go over any of them at an interval that follows the zoom, shown beside the box; they are for looking at. **Moving water** animates runs and flow paths.

**The sun** is the dome below: drag the dot, or arrow keys with it focused. **As photographed** returns it to south, 33° up — the photograph's own light.

## Layers

**Layers** (**L**) opens the panel; the button counts what is on.

| group | holds |
|---|---|
| Base | trees, buildings, place names, survey contours |
| Site framework | decision units, waste piles, storm drainage, the drainage map, design storm |
| Residential design (EA 2025) | EA's GIS, *EA CAD (native)*, *Sheets (draped)* |
| Investigations | samples, Aug 2026 survey, site areas, *Geophysics — TEM 2026*, *Datasets* |
| My work | what you have made |

- Tick a row to show it; its tooltip says where the data came from.
- **⋯** on a row that is on: opacity, **Zoom to**, and **Table** where it has attributes.
- **/** finds a layer, a place in any layer (on or off) or one of EA's CAD layer names (`V-STRM`). A place found turns its layer on, flies to it and opens its card.
- A CAD layer's legend is buttons, one a class: click hides or shows, Shift-click shows it alone, Alt-click recolours, **as drawn** resets. A hidden class is not drawn, named, picked or snapped to.
- A grid of values shows its scale under the row, marked at the pointer's value.
- **Table** opens in a drawer: sort by a column, *Narrow by a word*, **CSV** in the order shown; a row goes to its feature.

## What something is

A hover names it; a click opens its card, and the feature is outlined in white. **Zoom to** frames it, **×** or Esc closes, *also here* lists the rest under the click.

- **A boring** leads with its log: the native contact as logged, the strata reading, bedrock, groundwater, depth, crews, then the strip. **Log as CSV** gives all the hole's tables in one file.
- **Lab results** on boring, test-pit and sample cards: over the ROD in red, over the PMB in amber, a non-detect as its detection limit with its qualifier.
- **Log sheet**: *Scale* 1 in = 5, 10 or 20 ft; *By* depth or elevation; **CSV**; **Print** (Letter pages of 43 ft at 1 in = 5 ft, drawn 7.5 in wide). **Compare** sets the hole beside its three nearest on one elevation datum, contacts joined; *add a hole…* and **×** change the set (2–6).
- **Trees and buildings** answer when tilted: height and crown (form is the crown's shape, not a species); "about N ft · lidar" and the footprint.

## Measuring and drafting

The bar at the top. A tool takes clicks; a drag still moves the view. The line at the foot says what is measured and what comes next.

| tool | key | |
|---|---|---|
| Distance · Area | D · A | click points; Enter or double-click finishes |
| Point | P | click a place |
| Raindrop · Fence · Trace | R · F · B | below |
| Dimension | M | two points, then where its line stands |
| Text | T | type the words, then click |
| Redline | — | draw with the button held |

- A click within a few pixels of a vertex lands on it (*on …*); hold **Alt** for the ground itself. **Backspace** takes back a point; **Esc** puts the tool down; Ctrl+Z / Ctrl+Y undo and redo, one step an edit.
- What you make is listed under My work. A card gives plan and ground length, rise and grade, area, perimeter, low and high ground; a distance's card charts the ground along it.
- On the card: **Edit shape** (drag a point; double-click the line to add one, a point to remove it), **Rename**, **Delete**, **Change text**, and **Move**, **Copy**, **Rotate** (or type an angle), **Mirror** (original kept), **Offset** (or type a distance), **Explode**, **Join**.

## Earthworks

From an area's card, or the Trace tool.

- **Trace** (**B**): click the ground; the shape found is kept as your own. **S** cycles *a pile's edge*, *the contour round a place*, *a toe or crest*.
- **Volume** (any area): above and below across its edge, on the finest grid covering it — Pile 1 (Fig 2) about 278 cu yd fill, −48 net. On EA's excavation bottom it adds the cut: Lot 13's limit, "850 cu yd over 22,848 sq ft".
- **Pad**: level at the mean ground round the edge, 3:1 slopes to daylight; cut, fill, net, disturbed ground, the daylight line and contours drawn. Change *Pad at* or *Slopes*; **Balance** finds cut = fill; **Keep daylight line** makes it an area. Kept with your own areas. A 200-ft square at E 6,371,300, N 2,129,000 (SW corner) pads at 1,382.71 ft, cutting about 2,100 and filling 2,300 cu yd; balanced at 1,382.55 ft.
- **Sections** (a distance's card): a drawer, a drawing a station (0+00 on). *Every* 10–200 ft, *Wide* 50–400 ft. Over the excavation bottom each shows the design and the cut, with the average-end-area volume in the head. **CSV**, a row an offset.
- **Excavation — cut against the lidar** (*Design areas*): 7,556.1 yd³ of cut; each of EA's fifteen limits gives its own beside EA's area × depth. The surface is the ground less the sheets' depth, not an EA TIN.

## Water

All on the January 2024 lidar.

- **Raindrop** (**R**): click; the run is kept with its ground line, pipes and ponds. **S** takes the storm drains in or out. A drop in the Herman Impoundment fills it to 1,341.5 ft and leaves by the south barrel: 812.2 ft of pipe to the outfall. Drains out, it fills to the rim, 1,343.8 ft, and goes over.
- **A broken conduit**: **Take as broken** on its card; raindrops avoid it (south barrel broken, the water takes the north). **Take as working** undoes it.
- **Catchment** (a raindrop's card): the ground draining through the drop, as an area.
- **Overtopping** (a water body's card, e.g. Herman Impoundment): the levels in order, and a slider raising the water. Herman: surveyed 1,336.45 ft; pipes 1,341.55 (+5.10 ft, 109.2 ac-ft); sandbag crest 1,343.54; rim 1,343.84 (160.7 ac-ft). The rim band reads in ft above the rim's low point. **Trace the discharge** follows the first way out; **Rim overflow, what if** traces the rim route as if the conduit did not carry it.
- **Drainage map** (*Drainage (lidar + storm drains)*): of every drain working. With drains out or a conduit broken it says so and offers **Work it out for …** (about 10 s; 4-ft grid on a phone); **Put the pack's own back** restores it.
- **Design storm**: **Results** beside *Design storm* opens a drawer. Pick a storm, or **A storm of one's own…** (depth, hours, Type IA / Type I / uniform, soils as mapped / all C / all D) and **Run**. **Compare**, **CSV**. 25-year 24-hour: 6.4 in over 978.49 ac, CN 82.2, 356.69 ac-ft, site peak 1,034.8 cfs; the impoundment rises 0.82 ft to 1,337.27 and stays under its pipes. Depths are marked *provisional*.
- **Pipe capacity** (a conduit's card): Manning flowing full where size, material and a slope are known, else what is missing. Two of 27 today — the impoundment's mains, 29 cfs each, provisional (lidar ground both ends).

## Borings and the fence

The **Fence** tool (**F**).

1. Click along the borings (a click snaps to a hole), Enter. Or type `9 sb10 SB-11`, Enter: hole to hole in that order, those holes only.
2. The section opens in a drawer: **Swath** 25–400 ft (150 default), **Heights** 1×/2×/5×, **3D** (stands it in the ground, beside it cut open), **TEM** (the model behind the columns), **CSV**, **DXF** (X station, Y elevation, ft).

Through SB-9, SB-10, SB-11: stations 0 / 463.70 / 869.19 ft, 5 class bands, 9 units matched. The current app's fences open as fences.

## TEM

*Geophysics — TEM 2026*, in Investigations.

- **TEM soundings**: each card leads with its measured model.
- **Resistivity — a slice at a depth**: on, it grids the 1,032 soundings (kriging, 20 ft). **Depth** or **Elevation** and a slider; *Blend between layers*; the gridding method; **Cut the ground open** (*under the view*, **Here**); **Grid**; **VTK**.
- **Resistivity — an interval, or the top of the conductor**: **An interval** (geometric mean, along or across the layers, conductance, anisotropy) or **Top of the conductor** (depth, elevation or thickness, first below or above a resistivity).
- **Base of waste** and **Conductive zones**: each with its settings and the sentence saying what it found.
- **Probe**: click a TEM map where nothing else is: *TEM at this point*, the model over the nearest sounding.
- **Grid**: a zip of ESRI ASCII grid, EPSG:6418 `.prj` and readme. **VTK**: the whole model.

## Drawing sheets

Under *Sheets (draped)*. A ticked row lies on the ground. **⤢** lays it out flat: the list has all twenty; **−**, **+**, **Fit**, wheel, pinch, drag; **On the ground** goes to the plan. With a tool in hand a click on a plan is a click on the ground, drawn back over the sheet; a title block refuses.

## Files

At the foot of My work.

- **Save**: a session (`.sbmm2.json`). Work is also kept in the browser between visits.
- **Open…** (or drop on the view), one edit: a session — this app's or the current app's `.sbmm.json`; a DXF, R12 or 2000, in State Plane feet; a CSV of points.
- Export: **GeoJSON** (WGS84), **State Plane** (EPSG:6418), **CSV**, **DXF** (R12; layers `SBMM-DIM`, `SBMM-TEXT`, `REDLINE`); **Table**; **Report** (the view, a section a feature, the TEM layers on, the planning-level caveat).
- **Photograph**: placed by its GPS tag, else the device (with *Where I am* on), else the view; the card says which. Not in the GeoJSON.
- **Where I am** (right edge): the device position and its circle.

## On a phone

The panel starts closed, a card is a sheet across the bottom, and the view keeps the feature above it.

## What the numbers are

- NAD83(2011) California State Plane Zone 2, US survey feet (EPSG:6418); elevations NAVD88; WGS84 through the site's affine, about a foot.
- Ground: the January 2024 bare-earth lidar; beyond it, USGS 3DEP.
- Volumes are planning-level.
- *Provisional*: the design storm's depths (until the Atlas 14 export) and capacities resting on lidar ground.
- Surveyed (Aug 2026): the impoundment's water level, its two pipe inverts, the sandbag crest. No other storm invert. A roof's shape is not surveyed.
- A value off a grid is two figures with ≈; a worked-out number is stated.

## Keys

| key | does |
|---|---|
| right-drag, Shift-drag | turn and tilt |
| + · − · arrows | zoom · a third of the view |
| N · 3 · H, Home | north up · plan or 3D · whole site |
| / · L | find · layers |
| G · C | ground · contours |
| D A P R F B M T | distance, area, point, raindrop, fence, trace, dimension, text |
| S | drains in or out · next shape |
| Enter, double-click · Backspace | finish · last point back |
| Alt | no snapping, held |
| Esc | tool down, card closed |
| Ctrl+Z · Ctrl+Y | undo · redo |
| ? · `` ` `` | keys · frame numbers |

## Not covered here

- The hosted address: not in the sources.
- Locking by hand or changing the idle time: no V2 control.
- Not built (the plan's "not yet"): tree shadows; fences and poles in 3D; D-infinity; runoff depth map; storm report sheet; EA's other three surfaces; a surface of one's own; TEM sections alone; an imported CSV as its own layer.
