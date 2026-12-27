# How the app looks and is laid out

Written before the second interface was built, and kept in step with it. Anything new on the page follows this.

## What was wrong with the first one

- 117 layers in one list, under headings that say **where the data came from** (Site framework, Investigations). Nobody looks for the groundwater under "Investigations". The groundwater map was row 105; the earlier photographs were an icon with no word on it.
- The list had a 320-px window in the bottom-left corner, under a stack of settings that are changed once a month.
- Ten separate floating pieces, each placed by hand, over each other at some sizes.
- Every one of them blurred the live view behind it, on every frame.

## The idea

**A question first, then its layers.** Down the left, a rail of eight topics in plain words. One topic is open at a time, in one panel the height of the window. What is on is said in one other place, always the same.

```
┌────┬────────────┬───────────────────────────────────────────┐
│ ▲  │ Water    × │  ⌕ Find anything      ── tools ──     ↶ ↷ │
│    │            │                                     ┌─────┐│
│Expl│ Groundwater│                                     │card ││
│Map │  ▣ map     │                                     │     ││
│Site│  ▢ wells   │              the view               └─────┘│
│Watr│ Ponds, lake│                                        N   │
│Sub │ Storm drain│                                        3D  │
│Dsgn│ …          │ ┌On the map┐                           ＋－│
│Hist│            │ └──────────┘   ── what is playing ──       │
│Work│            │  scale · E N z                             │
└────┴────────────┴───────────────────────────────────────────┘
```

| topic | the question | holds |
|---|---|---|
| **Explore** | where do I start | places to start (each a view, its layers and its panel in one press), tours, saved views |
| **Map** | what am I looking at | the photograph or a reading of the lidar, contours, names, trees and structures, light and weather |
| **Site** | whose, and what is where | decision units, waste piles, areas, lots and parcels, what EA mapped, the 2026 survey |
| **Water** | where does the water go | groundwater map, wells, ponds and overtopping, storm drains, drainage, design storm |
| **Subsurface** | what is under it | borings and pits, metals by depth, bottom of waste, TEM, the ground cut open |
| **Design** | what will be built | pit cap, excavation and staging, drawing sheets, EA's CAD |
| **History** | what was here | the photographs, 1958 to now, and two compared |
| **My work** | what have I made | measurements, files, exports |

Rules that keep it simple:

1. **A row says what it shows, not where it came from.** The source is in its tooltip and in ⓘ.
2. **Three levels, no more**: topic → group (folds) → row. A row that is on opens its own legend and controls in place.
3. A topic opens on its **leading group**; the rest are folded with a line saying what is in them and how many are on.
4. **On the map** (over the scale) lists what is on, with its legend. × takes it off; its name opens the topic it lives in.
5. **One search** (Ctrl+K, /): layers, places, tools, things to do, coordinates; by the words people use ("aerial", "groundwater", "old photos").
6. One panel at the left, one card at the right, one bar at the foot. Opening another replaces the one there.
7. Pressing the open topic, or `[`, folds the panel: only the rail is left.
8. Nothing scrolls inside something that scrolls. A wheel over a panel never moves the view.

## The look

A survey instrument at night. The site is the light in the room; the page is the dark metal round it.

| token | value | for |
|---|---|---|
| `--void` | `#05080a` | behind everything; the login |
| `--ink` | `#0a0f12` | rail, panel, card (opaque: **no blur behind anything**) |
| `--ink-2` | `#10171b` | a thing raised on it |
| `--ink-3` | `#18222700` → `#182227` | under the pointer, pressed |
| `--line`, `--line-2` | `rgb(173 216 224 / .11)`, `/ .22` | hairlines |
| `--text`, `--dim`, `--faint` | `#e6eff1`, `#8fa3aa`, `#647880` | three weights of words; `--faint` never for words that must be read |
| `--lidar` | `#5fe0d3` | what can be pressed, what is on |
| `--cinnabar` | `#ff5436` | the mark, the scan line, over a level, delete |
| `--sulphur` | `#f3d35b` | time, the sun, a highlight |

The three colours are the site's: the lidar that measured it, cinnabar (the mercury ore), and the sulphur the bank is named for. One of them at a time; most of the page has none.

- **Type**, all carried with the app (`src/fonts/`): *Archivo* (variable width) for the mark, titles and rail; *Inter* for words; *JetBrains Mono* for every number, tabular.
  Sizes: 11 · 12.5 · 14 · 18 · 28. Nothing under 11.
- **Space**: steps of 4. Rows 32 px (40 under a finger). Corners 6 (controls), 10 (panels).
- **Motion**: state 140 ms; a panel 260 ms `cubic-bezier(.2,.8,.2,1)`; `transform` and `opacity` only. None under *reduce motion*.
- **Icons**: 20-px box, 1.6 stroke, round ends, and always with a word in the rail.
- Focus is a 2-px `--lidar` ring. Words on a colour pass 4.5 : 1.

## The login

The first thing seen, and the one page with no work to do on it: the site itself, scanned into being by a line of light, point by point, from its own lidar; the password is the only thing asked. Unlocked, the camera goes down through the points and the app is there. It starts before anything else has loaded, never makes the load slower, and says in one line how the load is going.
