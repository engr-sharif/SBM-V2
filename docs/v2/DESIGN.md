# How the app looks and is laid out

Written before the second interface was built, and kept in step with it. Anything new on the page follows this.

## What was wrong with the first one

- 117 layers in one list, under headings that say **where the data came from** (Site framework, Investigations). Nobody looks for the groundwater under "Investigations". The groundwater map was row 105; the earlier photographs were an icon with no word on it.
- The list had a 320-px window in the bottom-left corner, under a stack of settings that are changed once a month.
- Ten separate floating pieces, each placed by hand, over each other at some sizes.
- Every one of them blurred the live view behind it, on every frame.

## The idea

**The site first, then the big investigations, one press each.** It is a twin of the site: whoever opens it sees the ground as it stands, with the wells and the names of places on it and nothing else. Across the top are the things there are to look at, in plain words, the four big bodies of data first. One is open at a time, in one panel at the left the height of the window.

```
┌──────────────────────────────────────────────────────────────────────────┐
│ ▲ SBMM │ History  Water levels  TEM  Borings │ Map Drainage Areas Design │ My work   ⌕  ? │
├────────────┬─────────────────────────────────────────────────────────────┤
│ Water      │                 ── tools ──                        ┌───────┐ │
│ levels     │                                                    │ card  │ │
│            │                                                    └───────┘ │
│ ▣ map      │                      the view                             N  │
│ ▣ wells    │                                                          3D  │
│ …          │ ┌On the map┐                                            + −  │
│            │ └──────────┘        ── what is playing ──                     │
│            │  scale · E N z                                                │
└────────────┴─────────────────────────────────────────────────────────────┘
```

| header | the question | holds |
|---|---|---|
| *the mark* → **Start** | where do I begin | the big four as pictures, then places to start, tours, saved views |
| **History** | what was here | the aerial photographs, 1958 to now, and two compared |
| **Water levels** | where is the groundwater | the water table through time, the wells, what is in the water |
| **TEM** | what does the ground conduct | the 2026 model: slices, intervals, conductive zones, soundings |
| **Borings** | what is in the ground | logs and pits, metals by depth, bottom of waste, sections |
| **Map** | what am I looking at | photograph or a reading of the lidar, contours, names, trees and structures, light and weather |
| **Drainage** | where does the rain go | ponds and overtopping, storm drains, catchments, design storm |
| **Areas** | whose, and what is where | decision units, waste piles, lots and parcels, what EA mapped, the 2026 survey |
| **Design** | what will be built | pit cap, excavation, drawing sheets, EA's CAD |
| **My work** | what have I made | measurements, files, exports |

**The first view** is not a map: as the gate opens the camera comes down over the mine and its impoundment, looking west over Clear Lake to Mount Konocti, trees standing: the view the gate's own scene has in points. (On a machine with no graphics card it opens straight down on the whole site, which it can draw.) After that a visit opens where the last one ended.

**On arrival**: the photograph, trees, buildings, fences and poles; the names of places and of the site's areas; the monitoring wells. No decision units, no piles, no lines: those are work, and a press away.

Rules that keep it simple:

1. **A row says what it shows, not where it came from.** The source is in its tooltip and in ⓘ.
2. **Three levels, no more**: header → group (folds) → row. A row that is on opens its own legend and controls in place.
3. A header opens on its **leading group**; the rest are folded with a line saying what is in them and how many are on.
4. **On the map** (over the scale) lists what is on, with its legend. × takes it off; its name opens the header it lives under.
5. **One search** (Ctrl+K, /): layers, places, tools, things to do, coordinates; by the words people use ("aerial", "groundwater", "old photos").
6. One panel at the left, one card at the right, one bar at the foot. Opening another replaces the one there.
7. Pressing the open header, or `L`, folds the panel away.
8. Nothing scrolls inside something that scrolls. A wheel over a panel never moves the view.

## The look

A survey instrument at night. The site is the light in the room; the page is the dark metal round it.

| token | value | for |
|---|---|---|
| `--void` | `#05080a` | behind everything; the login |
| `--ink` | `#0a0f12` | bar, panel, card (opaque: **no blur behind anything**) |
| `--ink-2` | `#10171b` | a thing raised on it |
| `--ink-3` | `#18222700` → `#182227` | under the pointer, pressed |
| `--line`, `--line-2` | `rgb(173 216 224 / .11)`, `/ .22` | hairlines |
| `--text`, `--dim`, `--faint` | `#e6eff1`, `#8fa3aa`, `#647880` | three weights of words; `--faint` never for words that must be read |
| `--lidar` | `#5fe0d3` | what can be pressed, what is on |
| `--cinnabar` | `#ff5436` | the mark, the scan line, over a level, delete |
| `--sulphur` | `#f3d35b` | time, the sun, a highlight |

The three colours are the site's: the lidar that measured it, cinnabar (the mercury ore), and the sulphur the bank is named for. One of them at a time; most of the page has none.

- **Type**, all carried with the app (`src/fonts/`): *Archivo* (variable width) for the mark, titles and headers; *Inter* for words; *JetBrains Mono* for every number, tabular.
  Sizes: 11 · 12.5 · 14 · 18 · 28. Nothing under 11.
- **Space**: steps of 4. Rows 32 px (40 under a finger). Corners 6 (controls), 10 (panels).
- **Motion**: state 140 ms; a panel 260 ms `cubic-bezier(.2,.8,.2,1)`; `transform` and `opacity` only. None under *reduce motion*.
- **Icons**: 20-px box, 1.6 stroke, round ends.
- Focus is a 2-px `--lidar` ring. Words on a colour pass 4.5 : 1.

## The login

The first thing seen, and the one page with no work to do on it: the site itself, scanned into being by a line of light, point by point, from its own lidar; the password is the only thing asked. Unlocked, the camera goes down through the points and the app is there. It starts before anything else has loaded, never makes the load slower, and says in one line how the load is going.
