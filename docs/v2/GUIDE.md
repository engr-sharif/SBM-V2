# SBMM Site Explorer V2 — user's guide

Where each thing is and what its numbers are. **?** beside the app's name lists the keys; so does the table at the end.

## Opening it

Two builds, one app.

- **Hosted** (https://engr-sharif.github.io/SBM-V2/): served over the web; the data streams in as the view needs it.
- **Portable** (`v2/app/dist/portable`): double-click `index.html`. Nothing is fetched.
- **How it runs on your computer**: **?** → *This computer* says the graphics card and how many pictures a second the view was drawn at while it last moved; **Copy the numbers** puts them on the clipboard to paste into a message.
- **Offline copy** (hosted only): **?** → *Offline copy* → **Keep an offline copy**, about 170 MB. It then opens with no signal; **Update the copy** appears when the build has changed, **Remove** lets it go.
- **Password**: the current app's. An unlock lasts 30 days; 5 minutes without input locks it.

`?gl` in the address forces WebGL2; `` ` `` shows frame times.

## The page

Everything is under a header at the top; press one and its panel opens at the left. Press it again, or **L**, to put the panel away.

| header | holds |
|---|---|
| *the mark* | **Start**: the four big investigations, tours, sets of layers, saved views |
| **History** | the aerial photographs, 1958 to now, one at a time or two side by side |
| **Water levels** | the groundwater map round by round, the wells and what is in their water |
| **TEM** | the 2026 geophysics: slices, conductive zones, base of waste, soundings |
| **Borings** | logs and test pits, metals down every hole, the bottom of the waste, soil results |
| **Map** | what the ground wears, contours, names, trees and buildings, light and weather |
| **Drainage** | ponds and when they spill, storm drains, where the water goes, the design storm |
| **Areas** | decision units, waste piles, named areas, lots, what EA mapped, the 2026 survey |
| **Design** | the Northwest Pit cap, the residential excavation, the drawing sheets, EA's CAD |
| **My work** | what you have measured and drawn, files in and out |

The first time, the view comes down to the site as it stands, looking over the lake to Mount Konocti, with the names of its areas and the monitoring wells on it (**3** for straight down, **H** for all of it). Everything else is a press away. **On the map**, over the scale bar, lists what is on with its legend: **×** takes one off, its name opens the header it lives under, **Opening map** goes back to how it began.

The four big headers show their data as they are pressed, and take it away again when you go to another, unless you have changed something meanwhile.

## Find or do anything

**Ctrl+K**, **/**, or *Find anything* at the top. Type a command (its AutoCAD short name works: `DI`, `AA`, `O`, `ZE`), a layer to switch it, a boring, a well or a lot to go to it, or a coordinate. `fence 9 10 11` cuts the section through SB-9, SB-10 and SB-11. With a card open, what can be done to that thing is there too: `O` offsets the line it is of.

## Moving about

The view, and the buttons at its right edge. Plan and 3D are one camera.

- Drag pans, the wheel or a double-click zooms about the pointer, right-drag or Shift-drag turns and tilts about where the drag began.
- **3** (or the button under the compass) switches plan and 3D; **N** puts north up; **H** or **Home** shows the whole site; arrows move a third of the view.
- On glass: one finger moves, two zoom and turn.
- The view is where you left it at the next visit. **Start** has the standard views (**1** top · **2** north · **4** east · **Shift+3** south · **5** west · **6** isometric), up to twelve views saved by name, **Fly round** (once about the target; any key or press stops it) and **Picture** (the view as a PNG).
- A pair of numbers in the find box is a place: State Plane feet, or latitude and longitude. Enter goes there.

The status line gives E, N and ground elevation under the pointer, and says *USGS 3DEP* beyond the survey.

**What the ground wears** heads **Map**: **Photo**, **Relief**, **Slope** (0–45°+), **Facing** (the bearing it falls towards) or **Elevation** (NAVD88). **G** steps through them. Slope and facing read at the pointer. **Contours** (**C**) go over any of them at an interval that follows the zoom, shown beside the box; they are for looking at. **Wind and moving water** animates runs and flow paths, and stirs trees and grass while the view is in use. **Grass and stones close up** is what covers the ground a few hundred feet from the eye and nearer: drawn for the look of the place, none of it surveyed.

**The sun** (**Map** → *Light and weather*): as photographed until it is moved; moved, hills, trees and buildings cast their shadows for that hour. *As photographed* puts it back.

**The hour** is under the dome: a date and a time put the sun where it stands over the site that day, with sunrise and sunset marked; ▶ plays the day in twenty seconds. **Clear / A few / Overcast / Rain** is the sky, for the look of it: none of it is in a plan view, and none of it changes a colour that means a value. A storm being watched rains by itself, as hard as it did at that hour.

A view that has come to rest sharpens over a moment. On a slow machine a moving view is drawn coarser, and in full once it stops.

*Link*, under Start, copies an address that opens on what you are looking at: the view, the layers on it, the ground and the open card. What you have made does not travel with it; send that as a session file.

## On foot, tours and video

- **On foot** (**V**, the figure by the view's buttons, or *Stand here* on a card): down to eye level, 5.6 ft over the lidar. **W A S D** or the arrows walk, **Shift** runs, a drag looks round, the wheel sets the pace, **Space** and **Q** / **E** rise and sink. The line at the foot gives the ground's elevation, the bearing and the pace, and says what stopped you: water, a steep face, a building, the survey's edge. Esc goes back to the view you came from. On a phone: a stick under the left thumb, another finger to look. (Somebody is usually at work on the point over the Herman Impoundment. Wave.)
- **Tours** (under Start): *The site in a minute*, *Water, from the ponds to the lake* and *On foot* are built in. Make your own from your saved views, with how long each is held and what is said there. Space holds it, ← and → step, its line goes to any moment, a hand on the view takes over. Your tours go with the session file.
- **Save video**, on a tour, or **Video** under Start for the view turning once: 1080p or 720p, 30 pictures a second, MP4 where the browser can. Each picture waits for its ground, so the film is smooth however slow the machine; a long one takes a while.

## The site through time

**History** at the top, or **Y**: every photograph in the panel with its day and whose it is, and a strip of years at the foot of the view. Twelve earlier aerial photographs, 1958 to 2022, lie on the same ground; drag along the strip and one passes into the next. **Two side by side** puts two on the view with a line to pull across; **Left** and **Right** beside a year say which. What is shown is always said, in saved pictures too. Close the strip and the ground wears the survey's photograph again. How closely each lies on the ground was measured and is said beside its name (within 3.5 to 15.5 ft): a smaller shift than that is the photograph's own and no change of the ground.

## Layers

Every layer is a row under one of the headers, in a group that folds.

- Tick a row to show it; its tooltip says where the data came from.
- **⋯** on a row that is on: opacity, **Zoom to**, and **Table** where it has attributes.
- The find box finds a layer, a place in any layer (on or off) or one of EA's CAD layer names (`V-STRM`). A place found turns its layer on, flies to it and opens its card.
- **Sets of layers**, under Start: seven of them, and your own under a name. None touches *My work*. **Back**, in *On the map*, undoes one.
- **Only this** (in ⋯): the rest of its group off; Shift, the rest of the project.
- Drag a row, or **Alt+↑ / Alt+↓** on it, to order the rows under a heading: the top row is then drawn over the rest. **As shipped** undoes that.
- *On the map* marks each scale at the pointer; its heading folds it.
- **Trees** (in ⋯): a least height, the count by form, and the table as CSV.
- A CAD layer's legend is buttons, one a class: click hides or shows, Shift-click shows it alone, Alt-click recolours, **as drawn** resets. A hidden class is not drawn, named, picked or snapped to.
- A grid of values shows its scale under the row, marked at the pointer's value.
- **Table** opens in a drawer: sort by a column, *Narrow by a word*, **CSV** in the order shown; a row goes to its feature.

## What something is

A hover names it; a click opens its card, and the feature is outlined in white. **Zoom to** frames it, **×** or Esc closes, *also here* lists the rest under the click.

- **A boring** leads with its log: the native contact as logged, the strata reading, bedrock, groundwater, depth, crews, then the strip. **Log as CSV** gives all the hole's tables in one file.
- **Lab results** on boring, test-pit and sample cards: over the ROD in red, over the PMB in amber, a non-detect as its detection limit with its qualifier.
- **Log sheet**: *Scale* 1 in = 5, 10 or 20 ft; *By* depth or elevation; **CSV**; **Print** (Letter pages of 43 ft at 1 in = 5 ft, drawn 7.5 in wide). **Compare** sets the hole beside its three nearest on one elevation datum, contacts joined; *add a hole…* and **×** change the set (2–6).
- **Fences, power poles and wires** stand where EA drew them when tilted (*Base*: *Fences*, *Power poles and wires*). A wire is there only where the lidar saw one; its card says so. How tall a fence is is typical, not surveyed.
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

- A click within a few pixels of what is drawn lands on it, and the line says which: a named point, a vertex, an *intersection*, a *midpoint*, the *perpendicular* from the last point, or the nearest point *on* a line. Hold **Alt** for the ground itself.
- Hold **Shift** to keep the next point on a bearing, every 15° (*held to 45° · 131.7 ft*).
- Type a point instead of clicking it — start with a digit, `@`, `-` or `.`: `6371500, 2128900` (E, N) · `39.0057, -122.6627` · `@150,75` (from the last point) · `@150<45` (150 ft at 45° counter-clockwise from east) · `80` (80 ft along the line to the pointer). Enter places it.
- **Backspace** takes back a point; **Esc** puts the tool down; Ctrl+Z / Ctrl+Y undo and redo, one step an edit.
- What you make is listed under My work. A card gives plan and ground length, rise and grade, area, perimeter, low and high ground; a distance's card charts the ground along it.
- On the card: **Edit shape** (drag a point; double-click the line to add one, a point to remove it), **Rename**, **Delete**, **Change text**, and **Move**, **Copy**, **Rotate** (or type an angle), **Mirror** (original kept), **Offset** (or type a distance), **Explode**, **Join**.

**The list of what was made** (*Measurements*): the eye hides, the lock keeps from change, the row's picture sets its colour; double-click or F2 renames; Ctrl and Shift choose several and the bar under the list acts on them; drag onto a folder to file. Space, Delete and the arrows work it from the keyboard. *Clear all* is one undo.

## Earthworks

From an area's card, or the Trace tool.

- **Trace** (**B**): click the ground; the shape found is kept as your own. **S** cycles *a pile's edge*, *the contour round a place*, *a toe or crest*.
- **Volume** (any area): above and below across its edge, on the finest grid covering it — Pile 1 (Fig 2) about 278 cu yd fill, −48 net. **Base** changes what it is measured against: the perimeter TIN (the default), a best-fit plane, the lowest rim point, a fixed elevation, or by name a pad you kept, one of EA's surfaces or the cap design (once any of it is on); ground below the base is the cut. **Range** gives low, best and high as the traced edge moves 1 and 3 ft in and out, with the lidar's tenth of a foot (Pile 1: 160 – 380 cu yd), and the five bases beside it. A row says when part of an area is off the survey, or is water. **Cut/fill map** lays the ground less the base on the view, red below, blue above.
- **Stands** (any area): every patch of canopy 6 ft or taller and over 500 sq ft inside it, each kept as an area with its canopy area and heights; one undo takes them all back. The canopy model covers the mine area only. On EA's excavation bottom it adds the cut: Lot 13's limit, "850 cu yd over 22,848 sq ft".
- **Pad**: level at the mean ground round the edge — or falling, *Falls* a % *towards* a bearing — 3:1 slopes to daylight; cut, fill, net, disturbed ground, the daylight line and contours drawn. Change *Pad at* or *Slopes*; **Balance** finds cut = fill; **Keep daylight line** makes an area of each. Kept with your own areas. A 200-ft square at E 6,371,300, N 2,129,000 (SW corner) pads at 1,382.71 ft, cutting about 2,100 and filling 2,300 cu yd; balanced at 1,382.55 ft.
- **Sections** (a distance's card): *Against* chooses what is drawn under the ground (the design there, a pad, an EA surface, the cap). A drawer, a drawing a station (0+00 on). *Every* 10–200 ft, *Wide* 50–400 ft. Over the excavation bottom each shows the design and the cut, with the average-end-area volume in the head beside the corridor's own, cell by cell. **CSV**, a row an offset.
- **Excavation — cut against the lidar** (*Design areas*): 7,556.1 yd³ of cut; each of EA's fifteen limits gives its own beside EA's area × depth. The surface is the ground less the sheets' depth, not an EA TIN.
- **EA's surveys against the lidar**: two layers that check one survey against the other (EA's site TIN stands 0.01 ± 0.16 ft from the lidar); no volume is given.
- **Northwest Pit cap** (**Design**; a concept): the cap's surface, its contours, its limit, drainage and perimeter notes, and **Cap fill depth** read at the pointer. *Design* beside the heading (or `CAP` in the box) opens its numbers and words, switches between r8 and r7, and opens a newer design file in their place. Filled to the survey's ground it is 315,382 cu yd for r8 against the file's 315,389.

## Water

All on the January 2024 lidar.

- **Raindrop** (**R**): click; the run is kept with its ground line, pipes and ponds. **S** takes the storm drains in or out. A drop in the Herman Impoundment fills it to 1,341.5 ft and leaves by the south barrel: 812.2 ft of pipe to the outfall. Drains out, it fills to the rim, 1,343.8 ft, and goes over.
- **A broken conduit**: **Take as broken** on its card; raindrops avoid it (south barrel broken, the water takes the north). **Take as working** undoes it.
- **Catchment** (a raindrop's card): the ground draining through the drop, as an area.
- **Overtopping** (the card of any water body, or of an area of your own): the levels in order, a slider raising the water, and the stage–storage chart under it (**CSV**). Frog Pond leaves by its culvert at 1,415.74 ft, under its rim at 1,416.04; Green Pond by its outlet at 1,394.50. **Clear water** takes the analysis and every raindrop run away as one edit. Herman: surveyed 1,336.45 ft; pipes 1,341.55 (+5.10 ft, 109.2 ac-ft); sandbag crest 1,343.54; rim 1,343.84 (160.7 ac-ft). The rim band reads in ft above the rim's low point. **Trace the discharge** follows the first way out — for Herman both 24-in barrels, 812.2 ft of pipe; **Rim overflow, what if** traces the rim route as if the conduit did not carry it.
- **Drainage map** (*Drainage (lidar + storm drains)*): of every drain working. With drains out or a conduit broken it says so and offers **Work it out for …** (about 10 s; 4-ft grid on a phone); **Put the pack's own back** restores it.
- **Design storm**: **Results** beside *Design storm* opens a drawer. Pick a storm, or **A storm of one's own…** (depth, hours, Type IA / Type I / uniform, soils as mapped / all C / all D) and **Run**. **Compare**, **CSV**. 25-year 24-hour: 6.4 in over 978.49 ac, CN 82.2, 356.69 ac-ft, site peak 1,034.8 cfs; the impoundment rises 1.59 ft to 1,338.04 and stays under its pipes; Frog Pond leaves through its culvert, whose size is not surveyed (about 44 in would carry it). Site peak by rain shape: Type IA 1,034.8, Type I 1,630.6, nested 1,001.6 cfs. Depths are marked *provisional*.
- **Watch it happen**: a bar at the foot of the view with a play button and its own chart to pull along by hand. **Watch it fill** on an overtopping card (or *Watch — the impoundment fills* in the find box) raises the water from its surveyed level past its pipes to its rim, along the volume added, so it slows as the water spreads. **Watch** in the design storm's drawer runs that storm by the clock: the rain, the runoff, the streams swelling and each pond at its routed level. **Watch it built** on the Northwest Pit cap's card fills the pit in level lifts, then lays the cap's own layers, with the cubic yards as they go: level lifts are an assumed order of work, not the design's. Closing it puts the view back as it was. *Space* plays and pauses, *Esc* closes.
- **Pipe capacity** (a conduit's card): Manning flowing full where size, material and a slope are known, else what is missing. Two of 27 today — the impoundment's mains, 29 cfs each, provisional (lidar ground both ends).

## Borings and the fence

The **Fence** tool (**F**).

1. Click along the borings (a click snaps to a hole), Enter. Or type `9 sb10 SB-11`, Enter: hole to hole in that order, those holes only.
2. The section opens in a drawer: **Swath** 25–400 ft (150 default), **Heights** 1×/2×/5×, **3D** (stands it in the ground, beside it cut open), **TEM** (the model behind the columns), **CSV**, **DXF** (X station, Y elevation, ft).

Through SB-9, SB-10, SB-11: stations 0 / 463.70 / 869.19 ft, 5 class bands, 9 units matched. The current app's fences open as fences.

**In 3D** every hole of a layer that is on stands in the ground as a column: waste, native, bedrock by the logged contacts (or a metal: *What is in the ground*), a gold collar at the native contact, blue at the water. Faint through the ground, solid in a cut. A click says what the hole is at that depth.

## What is in the ground

**Borings** at the top.

- **Logged**, or a metal (**Hg**, **As**, **Sb**, **Tl**, more): every hole's column shows it by depth, on a scale about its ROD level. Over the level is broad and glows; a non-detect is thin and hollow. The pointer reads the sample; the card marks it among all its metals.
- The 2025 borings and pits, EA's mine-area soil (2022–23), the NE Borrow Area and the northwest pile (EPA, 2009) are switched there.
- **See through the ground**, or **Cut the ground open** under the view. **Results**: every sample as a table, with CSV. `SB-24 mercury` in the find box goes to it.
- **Bottom of waste**: a surface under the ground, kriged from 111 places. About 3.5 million cu yd over 190 acres; a place left out is missed by ±8.8 ft. An area's **Volume** can be taken against it (*In the ground*). Planning-level.

## The water under the site

**Water levels** at the top.

- **Monitoring wells**: each a pipe with its screen and the water in it. A well's card has its water through time, any analyte, its Stiff and Piper diagrams, tables and CSV. *Since 2021* shows recent rounds alone; the line joins one season, spring unless you change it. **Cut** opens the ground at the well.
- **Groundwater map**: a surface through the shallow wells, 62 rounds from 2000 to 2025. **Elevation** colours it by how high the water stands above sea level, which is what says where it flows; **Depth** by how far down from the ground it is. The contours follow the one chosen, are closer the nearer you look (from every 50 ft to every half foot; the bar says how far apart), and are named along the lines wherever the view is. **Flow** draws the ways the water goes down it: orange from HI, blue from elsewhere, brighter where they end in Clear Lake.
- **At the pointer** (a tap, on a phone): the water's elevation, how far down it is, the ground, which way it flows and how steeply, how close it is usually known, and the nearest well it rests on. Over HI or the lake, their level.
- **The bar** says the exact level of **HI** (the Herman Impoundment) and of **Clear Lake** on the round, how far HI stands over the lake, and how far the wells by the shore do. Point along the chart for any day's levels; HI's are the day's own or the nearest reading within 45 days, with its date. Drag it, or turn the wheel over the bar, to go from round to round; the arrow keys and **Play** do the same. HI and Clear Lake open their cards; **Details** says which wells the surface is through, which are left out and why, and its error, with a CSV and a GIS grid; **?** says what the words are.
- **Clear Lake** (under the map's row, or in the find box): the USGS gauge at Lakeport every day since 1913; each well within 500 ft of the shore against the lake on the day it was read; how often the lake stands over a level, all year and October to December; CSV of each.
- **HI**: its level since 2000, by hand and by both loggers, over the lake's and under the discharge pipes; conductance, water temperature, and the weather station's rain. **Add readings** takes a date and an elevation a line, pasted from a sheet (staff readings with the elevation of the staff's zero): they are kept in the browser and the groundwater map is worked out with them.
- **Surface water samples**: runoff and the ponds, the same card. Every water of the site on one Piper diagram: *Piper* in the find box.

## TEM

**TEM** at the top.

- **Soundings**: each card leads with its measured model.
- **Slice at a depth**: on, it grids the 1,032 soundings (kriging, 20 ft). **Depth** or **Elevation** and a slider; *Blend between layers*; the gridding method; **Cut the ground open** (*under the view*, **Here**); **Grid**; **VTK**.
- **Resistivity — an interval, or the top of the conductor**: **An interval** (geometric mean, along or across the layers, conductance, anisotropy) or **Top of the conductor** (depth, elevation or thickness, first below or above a resistivity).
- **Base of waste** and **Conductive zones**: each with its settings and the sentence saying what it found.
- **Probe**: click a TEM map where nothing else is: *TEM at this point*, the model over the nearest sounding. **Pin** keeps it as a point of your own carrying its depth; two or more pins **Compare** on one chart.
- **Against the borings** (under the slice): the model read down each 2025 boring inside the survey by its logged classes. 13 holes: waste 16.6 Ω·m, native 9.56, bedrock 17.2 at the median; waste above 13.8 Ω·m at 70 % balanced accuracy, against 79 % by depth alone. Interpreted, planning-level.
- **Grid**: a zip of ESRI ASCII grid, EPSG:6418 `.prj` and readme. **VTK**: the whole model.

## Drawing sheets

Under *Sheets (draped)*. A ticked row lies on the ground. **⤢** lays it out flat: the list has all twenty; **−**, **+**, **Fit**, **Wide** (the view's width), wheel, pinch, drag; **On the ground** goes to the plan. With a tool in hand a click on a plan is a click on the ground, drawn back over the sheet; a title block refuses.

## Files

At the foot of My work.

- **Save**: a session (`.sbmm2.json`). Work is also kept in the browser between visits.
- **Open…** (or drop on the view), one edit: a session — this app's or the current app's `.sbmm.json`; a DXF, R12 or 2000, in State Plane feet; a CSV of points.
- Export: **GeoJSON** (WGS84), **State Plane** (EPSG:6418), **CSV**, **DXF** (R12; layers `SBMM-DIM`, `SBMM-TEXT`, `REDLINE`); **Table**; **Report** (the view, a section a feature, the TEM layers on, the planning-level caveat).
- **Table as a layer…**: a CSV as one layer of your own — name, coordinate columns, id, elevation and *Colour by* are guessed and can be changed; it has a row, a legend, a table and a card a point.
- **Contours…**: any interval and base, over the view or one of your areas, as one layer. Refused past 4 million cells: take a smaller area or a wider interval.
- **Export** on any layer's **⋯**: GeoJSON (State Plane or WGS84) or DXF.
- **Photograph**: placed by its GPS tag, else the device (with *Where I am* on), else the view; the card says which. Not in the GeoJSON.
- **Where I am** (right edge): the device position and its circle.

What you make is kept in this browser as you make it, photographs too. *File*, **Earlier…** lists the versions kept, to go back to. **Not saved** beside undo means the browser has no room: click it for a session file. Two tabs show the same work.

## On a phone

The headers are along the foot; one opens a sheet, and a card is a sheet too, with the view in sight above it. The tools are one row that scrolls; undo and redo stay at its end. Two fingers zoom and turn; **3D** tilts.

- **Placing a point**: a tap. Held still, a finger raises a magnifier; slide to the place and lift. A second finger drops it.
- **Cancel / Undo point / Done** stand under the thumb while something is being drawn.
- **A finger held** with no tool: what it is on, or the ground's own card there (*Keep as a point*).
- **A pencil** places where its tip is; the palm is ignored.

## What the numbers are

- NAD83(2011) California State Plane Zone 2, US survey feet (EPSG:6418); elevations NAVD88; longitude and latitude by the projection itself, exact.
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
| 1 · 2 · 4 · Shift+3 · 5 · 6 | top · north · east · south · west · isometric |
| Ctrl+K, / · L | find · the panel in or out |
| G · C | ground · contours |
| D A P R F B M T | distance, area, point, raindrop, fence, trace, dimension, text |
| S | drains in or out · next shape |
| Enter, double-click · Backspace | finish · last point back |
| Alt · Shift | no snapping · hold a bearing, every 15° |
| 0–9 · @ · - · . | type the next point |
| Esc | tool down, card closed |
| Ctrl+Z · Ctrl+Y | undo · redo |
| V | on foot, and back |
| Y | the site through time |
| ? · `` ` `` | keys · frame numbers |

## Not covered here

The padlock by the **?** locks at once; the **?** panel sets the idle limit.

- Not built (the plan's "not yet"): D-infinity; runoff depth map; storm report sheet; EA's other three surfaces; a surface of one's own; TEM sections alone.
