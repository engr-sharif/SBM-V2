// The layers: the panel that lists them, the chip that names what the pointer
// is on, and the card that says what it is.
//
// Everything here is read from the engine: the catalog declares each layer
// once, and the panel, the chip and the card are three views of it.

import { STAND, type StandAt } from "./walk.ts";
import { asked as linkAsks } from "./link.ts";
import { OUTS, sendOut } from "./sendout.ts";
import { logCsv, type Hole } from "./borelog.ts";
import { logCard } from "./logcard.ts";
import { assaysOf } from "./logassay.ts";
import type { Section } from "./section.ts";
import type { LogSheet } from "./logsheet.ts";
import type { Earth } from "./earth.ts";
import { askOf, boxOf, byName as isByName, choices, fillChoices, capNow, padsNow, type Listed } from "./against.ts";
import type { Sheets } from "./sheets.ts";
import { DRAIN_LAYERS, type DrainLive } from "./drainlive.ts";
import { reportHtml, printDoc } from "./report.ts";
import { pastSaid, signPast } from "./past.ts";
import { attachTable, type Table } from "./table.ts";
import { holeHtml, metalAsked, METAL_NAMES, readWord, sampleHtml, soilHtml, wordSaid, type HoleMetals, type MetalsTable, type SampleMetals, type SoilTable } from "./metals.ts";
import { attachUnderground, BODY, metalSaid, type MetalAt, type Underground } from "./underground.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { profileChart } from "./profile.ts";
import type { Tools, Made } from "./tools.ts";
import { STYLES } from "./labels.ts";
import { READ, exactly, sig2, type Reading } from "./hud.ts";
import { PRESS, TAP_MS, pointerOf, slop } from "./gesture.ts";
import { STORM } from "./storm.ts";
import { cursorAt, stageChart, stageCsv, type StageMark } from "./stagechart.ts";
import { coordRow } from "./goto.ts";
import type { Compute } from "./compute.ts";
import { attachTem, MAP, probeChart, SEEP, SLICE, soundingAt, soundingChart, WASTE, type Models, type Probe, type Tem } from "./tem.ts";
import { calCsv, calTable, compareChart, compareCsv, nextPinName, pinOf, pinSession, PIN_INKS, type Cal, type PinProfile } from "./temcal.ts";

import { type Class, tinted, colourOf, matches, remember as keepClasses, restore as classesAsLeft } from "./classes.ts";
import { typingIn } from "./typing.ts";
import type { Version } from "./keep.ts";
import { attachMade, keptWords } from "./made.ts";
import { attachDatasets, type Datasets } from "./dataset.ts";
import { exportRow } from "./layerout.ts";
import { attachContours, type Contours } from "./contours.ts";
import { listOf, tried, tryAgain, whyOf } from "./load.ts";
import { passing } from "./died.ts";
import { attachCap, CAP_DEPTH, CAP_LAYER, type Cap } from "./cap.ts";
import { Kept, settle } from "./settle.ts";
import { attachPresets, type Presets } from "./presets.ts";
import { attachOrder, heading } from "./roworder.ts";
import { LayerRow, type RowDeps } from "./layerrow.ts";
import { attachLegend } from "./legendcard.ts";
import { attachTrees, rowSaid, type TreeInventory } from "./treeinv.ts";
import { attachGwater, type Gwater, TABLE as WATER_TABLE, WELLS } from "./gwater.ts";
type Layer = { id: string; group: string; sub: string | null; label: string; on: boolean; opacity: number; loaded: boolean; features: number | null; provenance: string | null; props: string | null; classes: Class[]; /** The classes put away, and those given another colour (`[class, "#rrggbb"]`). */ away: number[]; tints: [number, string][]; /** A layer that is a picture on the ground (a drawing sheet): has it arrived? `null` for one that is not. */ picture: boolean | null; /** A layer that is the trees: how many, -1 until their table has arrived; `null` for one that is not. */ trees: number | null; /** A layer that is a design's surface: -1 until the design's file has arrived; `null` for one that is not. */ sheet: number | null; /** A layer of things built that stand on the ground (the buildings in triangles, the fences in posts, the poles one by one): -1 until they have arrived; `null` for one that is not. */ solids: number | null; /** The key prefix under which the layer's features have their boring logs; `null` for a layer that has none. */ logs: string | null; /** The key of the table of laboratory results the layer's features are looked up in by name; `null` for a layer that has none. */ metals: string | null; /** A layer that is numbers on a grid: its scale, and whether the grid has arrived; `null` for one that is not. */ values: Scale | null; /** The key of a table the layer's features are the rows of (the TEM soundings' measured models); `null` for a layer that has none. */ model: string | null; /** How many of the layer's features stand in the ground as columns (-1 until they have arrived); `null` for a layer that has none. */ columns: number | null; /** The analysis that works the layer out when it is switched on; `null` for a layer that is in the pack. */ worked: string | null; /** What the pack declares: on (1 or 0), and how strongly. */ usual: [number, number] };
type Scale = { arrived: boolean; lo: number; hi: number; log: boolean; unit: string; stops: { at: number; color: string }[]; /** For a layer of kinds: what each is called (its classes then say the same, and are its legend). */ names: string[] };
type Tree = { groups: { id: string; label: string }[]; layers: Layer[] };
type Found = { layer: string; label: string; feature: number; /** One of the user's own: which, whatever its place in the list has become. */ id?: number; name: string; px: number | null; inside: boolean; props: string | null; /** A tree the pointer is on: what its table holds of it. */ tree?: { x: number; y: number; ground_ft: number; height_ft: number; crown_ft: number; form: string }; /** A building the pointer is on: what its mesh says of it. */ building?: { x: number; y: number; ground_ft: number; height_ft: number; eave_ft: number; area_ft2: number }; /** A fence, where the pointer meets it, and how long EA drew that line of it (and how much stands). */ fence?: { x: number; y: number; ground_ft: number; height_ft: number; length_ft: number; stood_ft: number }; /** A power pole, and which lidar its height is from (none: a common one). */ pole?: { x: number; y: number; ground_ft: number; height_ft: number; from: "site" | "usgs" | null }; /** A wire from pole to pole, where the pointer meets it: as the lidar saw it. */ wire?: { x: number; y: number; ground_ft: number | null; elev_ft: number; span_ft: number; sag_ft: number; seen: number; off_ft: number; band_ft: number }; /** A hole pointed at down its column: how far down the hole the pointer is, and what the hole is there. */ column?: { x: number; y: number; ground_ft: number; depth_ft: number; at_ft: number; class: string; word: string; colour: string }; /** And, while the columns show a metal, the sample the pointer is on (null: they show what was logged). */ metal?: MetalAt | null };

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

/** The engine's own layer an analysis's water is drawn on: its rim band is that layer's grid. */
const BAND = "mywork/water";

/** How far along a scale a value is, 0 to 1 (the engine's own rule: `Values::along`). */
const along = (s: Scale, v: number) => Math.min(1, Math.max(0, s.log ? Math.log(Math.max(v, s.lo) / s.lo) / Math.log(s.hi / s.lo) : (v - s.lo) / (s.hi - s.lo)));

/** A layer of values' scale: its colours from one end to the other, the values along it, and a mark the pointer moves. */
function scaleOf(id: string, s: Scale): HTMLElement {
  const box = el("div", "scale");
  box.dataset.layer = id;
  const bar = el("div", "bar");
  // a scale that runs two ways from a middle (two colours at one place) is drawn as strongly as it is laid on
  // the ground, fading to the middle; any other in its colours alone
  const twoWay = s.stops.some((p, k) => k > 0 && p.at === s.stops[k - 1]!.at);
  bar.style.background = `linear-gradient(to right, ${s.stops.map(p => `${twoWay ? p.color : p.color.slice(0, 7)} ${(along(s, p.at) * 100).toFixed(1)}%`).join(", ")})`;
  const mark = el("i", "mark");
  mark.hidden = true;
  bar.append(mark);
  // the values named along it: each power of ten of a log scale, five even steps of any other
  const ticks = el("div", "ticks");
  const at: number[] = [];
  if (s.log) {
    for (let d = Math.ceil(Math.log10(s.lo) - 1e-9); d <= Math.log10(s.hi) + 1e-9; d++) at.push(10 ** d);
    // a scale of a decade or so has too few of those to be read by: 1, 2 and 5 of each power as well
    if (at.length < 3) {
      at.length = 0;
      for (let d = Math.floor(Math.log10(s.lo)); d <= Math.log10(s.hi); d++) for (const m of [1, 2, 5]) if (m * 10 ** d >= s.lo * (1 - 1e-9) && m * 10 ** d <= s.hi * (1 + 1e-9)) at.push(m * 10 ** d);
    }
  }
  else for (let k = 0; k <= 4; k++) at.push(s.lo + ((s.hi - s.lo) * k) / 4);
  // an even scale's values are said to the place its steps differ in (an elevation is not rounded to two figures)
  const step = (s.hi - s.lo) / 4;
  const places = step >= 1 ? 0 : step >= 0.1 ? 1 : 2;
  for (const v of at) {
    const t = el("span", "", !s.log ? v.toLocaleString("en-US", { maximumFractionDigits: places }) : v >= 1000 ? `${sig2.format(v / 1000)}k` : sig2.format(v));
    t.style.left = `${(along(s, v) * 100).toFixed(1)}%`;
    ticks.append(t);
  }
  box.append(bar, ticks, el("div", "unit", s.unit));
  return box;
}

/** A small picture of how a class is drawn. */
function swatch(c: Class): string {
  const s = c.stroke, p = c.point;
  // a class that is only names: a letter set the way its names are
  if (!s && !p && !c.fill) {
    const t = STYLES[c.naming?.style ?? ""] ?? STYLES[""]!;
    return `<svg viewBox="0 0 20 20" width="18" height="18"><text x="10" y="14.5" text-anchor="middle" font-size="12" font-weight="600"${t.font.startsWith("italic") ? ` font-style="italic"` : ""} fill="${t.fill}">A</text></svg>`;
  }
  if (p) {
    const o = p.outline ?? "#10161a";
    const shape = p.shape === "square" || p.shape === "boring" ? `<rect x="5" y="5" width="10" height="10"` : p.shape === "triangle" ? `<path d="M10 4 16 15H4Z"` : p.shape === "diamond" ? `<path d="M10 3 17 10 10 17 3 10Z"` : `<circle cx="10" cy="10" r="5.5"`;
    const hollow = p.shape === "ring" || p.shape === "boring";
    return `<svg viewBox="0 0 20 20" width="18" height="18">${shape} fill="${hollow ? "none" : p.color}" stroke="${hollow ? p.color : o}" stroke-width="${hollow ? 2 : 1.3}"/></svg>`;
  }
  const dash = s?.dash ? ` stroke-dasharray="${s.dash.join(" ")}"` : "";
  const fill = c.fill ? `<rect x="2" y="4" width="16" height="12" rx="2" fill="${c.fill}"/>` : "";
  const line = s ? (c.fill ? `<rect x="2" y="4" width="16" height="12" rx="2" fill="none" stroke="${s.color}" stroke-width="${Math.min(s.width, 2.5)}"${dash}/>` : `<path d="M2 14 8 7 12 12 18 5" fill="none" stroke="${s.color}" stroke-width="${Math.min(s.width, 2.5)}"${dash} stroke-linecap="round" stroke-linejoin="round"/>`) : "";
  return `<svg viewBox="0 0 20 20" width="18" height="18">${fill}${line}</svg>`;
}

/** The layer that holds what the user has made (the engine's own). */
const WORK = "mywork/features";

/** A class as its legend says it: a kind the network's builder keys by its drafting abbreviation is said in words. */
const CLASS_WORDS: Record<string, string> = { fes: "flared end section", grate: "grate inlet" };
const classSaid = (name: string): string => CLASS_WORDS[name] ?? name;

/** A fact the engine gives no name continues the one above it on a card; as a column of a table it is named for what
 *  it holds: an area's second line is its square feet, a run's is the pipes it went through. */
export const columnOf = (label: string, above: string | undefined): string =>
  label || (above === "Area" ? "Area in sq ft" : above === "In pipes" ? "Through" : above ? `${above}, more` : "More");

/** A run's pipes by the storm network's own names. A run says its pipes by their ids, spaced ("herman pipe s →
 *  herman main s"); `names` has each conduit's name in the storm layers, which is the structure at each of its ends
 *  ("A → B"). A chain of pipes is then the structures the water passes, each said once. */
export function pipesSaid(value: string, names: ReadonlyMap<string, string>): string {
  const parts = value.split(" → ");
  if (parts.every(p2 => names.has(p2))) {
    const chain: string[] = [];
    for (const p2 of parts) for (const end of names.get(p2)!.split(" → ")) if (chain[chain.length - 1] !== end) chain.push(end);
    return chain.join(" → ");
  }
  // a pond's row names the one pipe that drains it: the structure it leaves by
  const m = / · drained by (.+)$/.exec(value);
  return m && names.has(m[1]!) ? `${value.slice(0, m.index)} · drained by ${names.get(m[1]!)!.split(" → ")[0]}` : value;
}

/** A length the way the engine says one: to the tenth of a foot under a thousand feet, to the foot from there. */
const feetSaid = (ft: number): string => `${ft < 1000 ? ft.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 }) : Math.round(ft).toLocaleString("en-US")} ft`;

/** Units a property's key carries in its name: said after the number on a card. */
const UNITS: [RegExp, string][] = [[/_ft2$/, "sq ft"], [/_sf$/, "sq ft"], [/_yd3$/, "cu yd"], [/_ft$/, "ft"], [/_in$/, "in"], [/_ac$/, "ac"], [/_cfs$/, "cfs"], [/_pct$/, "%"]];
/** What the storm network keeps of a conduit or a structure for its own working: not shown on its card. */
const PLUMBING = new Set(["id", "from", "to", "next", "status", "cad_handles", "handles", "outfall"]);

/** A place that can be gone to by its name: what it is called, what it is of, and where it is kept. */
export type Known = { name: string; of: string; layer: string; i: number };

export function attachLayers(canvas: HTMLCanvasElement, engine: Engine, stream: Stream, compute: Compute, kick: () => void, tools: Tools, named: () => void, section: Section, logsheet: LogSheet, earth: Earth, sheets: Sheets, drains: DrainLive): { render(): void; /** What has been made is not what it was: the card that is open follows what it is of, or goes with it (`ground`: the finest ground under it has come in). */ follow(ground?: boolean): void; table: Table; tem: Tem; report(): string; datasets: Datasets; contours: Contours; presets: Presets; trees: TreeInventory; underground: Underground; /** The wells' water, the water table and what the water is (gwater.ts). */ gwater: Gwater; cap: Cap; /** The cap design's own card. */ showCap(): void; known(): Promise<Known[]>; visit(k: Known): void; opened(): { layer: string; name: string } | null; openAsked(o: { layer: string; name: string }): Promise<void>; layer(id: string, on: boolean): void; print(): void } {
  const panel = document.getElementById("layers")!;
  const phone = matchMedia("(max-width: 600px)");
  const body = panel.querySelector<HTMLElement>(".body")!;
  const toggle = document.getElementById("layersBtn")!;
  const open: Record<string, boolean> = {};
  /** The layer whose strip of controls is open, and the text being searched for. */
  let detail: string | null = null;
  /** The versions of the work that can be gone back to, while they are listed. */
  let earlier: Version[] | null = null;
  let query = "";

  // what was on, and how strongly, is remembered between visits
  const STORE = "sbv2.layers.v1";
  let restored = false;
  const remember = () => {
    const tree = JSON.parse(engine.layers()) as Tree;
    try { localStorage.setItem(STORE, JSON.stringify(Object.fromEntries(tree.layers.map(l => [l.id, [l.on ? 1 : 0, Math.round(l.opacity * 100) / 100]])))); } catch { /* a full or private store: the layers still work */ }
  };
  const restore = (tree: Tree) => {
    restored = true;
    let was: Record<string, [number, number]> = {};
    // (whatever is stored: a record that is no record of layers is none)
    try { const got = JSON.parse(localStorage.getItem(STORE) ?? "{}") as unknown; if (got && typeof got === "object") was = got as typeof was; } catch { return; }
    // a link says which layers are on, for this visit; what the user has made is not the link's to put away
    const link = linkAsks(location.search).on;
    for (const l of tree.layers) {
      if (link && !l.id.startsWith("mywork/")) { if (l.on !== link.has(l.id)) engine.set_layer(l.id, link.has(l.id), l.opacity); continue; }
      const w = was[l.id];
      if (Array.isArray(w) && (!!w[0] !== l.on || w[1] !== l.opacity)) engine.set_layer(l.id, !!w[0], Math.min(1, Math.max(0.05, Number(w[1]) || 1)));
    }
    kick();
  };

  // a layer that is worked out when it is switched on: the TEM slice
  const tem = attachTem(canvas, engine, compute, kick, () => render());
  tem.onCal = c => void showCal(c);
  // the layers of one's own: a table brought in as one layer, contours worked out (dataset.ts, contours.ts)
  const contours = attachContours(canvas, engine, compute, tools, kick);
  const datasets = attachDatasets(engine, stream, tools, kick, () => contours.open());
  // the Northwest Pit cap, a concept design read from one file (cap.ts): the one in use at the last visit is in place before the layers are first listed
  const cap = attachCap(engine, stream, compute, tools, kick, {
    switched: () => { remember(); render(); },
    render: () => render(),
    show: only => { if (!only || (!card.hidden && card.dataset["cap"] !== undefined)) showCap(); },
    gone: () => { if (cardOf.startsWith(CAP_LAYER)) card.hidden = true; if (table.shown()?.startsWith(CAP_LAYER)) table.close(); },
  });
  cap.restore();
  // the wells with their water in them, the water table through them, and what their water is (gwater.ts)
  const gwater = attachGwater(engine, stream, compute, kick, {
    card: document.getElementById("card")!, fresh: () => freshCard(), live: turn => turn === showing, head: (what, sub) => headOf(what, sub), save: (name, text, type) => saveText(name, text, type), say: tools.say,
    visit: name => { const l = layersOf().find(x => x.id.startsWith(WELLS)); const i = l ? (JSON.parse(engine.feature_names(l.id)) as string[]).indexOf(name) : -1; if (l && i >= 0) goTo({ layer: l.id, i, name }, l); },
    render: () => render(), named, off: id => layer(id, false),
  });

  const find = el("div", "find");
  const q = el("input");
  q.type = "search";
  q.placeholder = "Find a layer or a place";
  q.setAttribute("aria-label", "Find a layer or a place");
  q.spellcheck = false;
  q.oninput = () => { query = q.value.trim().toLowerCase(); noPlaces = ""; render(); };
  q.onkeydown = e => {
    // Esc clears what is typed, and with nothing typed gives the keyboard back to the view; so does going to a place
    if (e.key === "Escape") { if (q.value) { q.value = ""; query = ""; render(); } else q.blur(); e.stopPropagation(); }
    else if (e.key === "Enter") { const to = body.querySelector<HTMLButtonElement>(".place"); if (to) { to.click(); q.blur(); } }
  };
  find.append(q);
  panel.insertBefore(find, body);

  // the places that can be found: every named feature of every layer, from one small chunk
  // fetched the first time something is searched for — so a well can be found in a layer that
  // has never been switched on
  let places: { layer: string; i: number; name: string; low: string }[] | null = null;
  /** Why the places could not be read, when they could not. */
  let noPlaces = "";
  let asking: Promise<void> | null = null;
  const learnPlaces = (): Promise<void> => {
    if (places || noPlaces) return Promise.resolve();
    return (asking ??= tried(stream.json<Record<string, string[]>>("names")).then(got => {
      asking = null;
      if (!got.v) { noPlaces = got.why; if (noPlaces) render(); return; }
      places = Object.entries(got.v).flatMap(([layer, names]) => names.map((name, i) => ({ layer, i, name, low: name.toLowerCase() })).filter(p => p.name));
      render();
    }));
  };
  /** The storm network's own names for its conduits, by what a run calls them (a conduit's id, spaced): each one's
   *  name in the storm layers. Read once, from the two chunks a search and a conduit's card already read. */
  let pipeNames: Map<string, string> | null = null;
  let pipesAsked: Promise<void> | null = null;
  const learnPipes = (): Promise<void> => (pipesAsked ??= (async () => {
    const by = (await stream.json<Record<string, string[]>>("names")) ?? {};
    const out = new Map<string, string>();
    for (const l of (JSON.parse(engine.layers()) as Tree).layers) {
      if (!/^framework\/storm_(cad|inferred)$/.test(l.id) || !l.props) continue;
      const rows = (await stream.json<Record<string, unknown>[]>(l.props)) ?? [];
      rows.forEach((r, i) => { const [id, name] = [r["id"], by[l.id]?.[i]]; if (typeof id === "string" && name) out.set(id.replace(/_/g, " "), name); });
    }
    pipeNames = out;
    // the table of what was made, if it is open, says its runs' pipes by their names now
    if (out.size && table.shown() === WORK) render();
    // (names that did not come are asked for again the next time a run is shown; until then its pipes go by their ids)
  })().catch(() => { pipesAsked = null; }));
  /** A made feature's rows as they are shown: a run's pipes by the network's names once those are here, and the row
   *  that lists them named. */
  const rowsOf = (m: Made): [string, string][] => {
    if (m.kind !== "raindrop") return m.rows;
    if (!pipeNames) void learnPipes();
    return m.rows.map(([k, v], i) => [columnOf(k, m.rows[i - 1]?.[0]), pipeNames ? pipesSaid(v, pipeNames) : v] as [string, string]);
  };
  /** Go to a place: its layer on, the view on it, its card open. */
  // a row of a layer's table goes to its feature, as a place found by name does
  /** What has been made as rows of a table: each feature's name and kind, then what it measures and carries, a column a thing. */
  const madeRows = (): Record<string, unknown>[] => tools.made().map(m => {
    const row: Record<string, unknown> = { name: m.name, kind: m.kind };
    // (a thing said twice of one feature — two ponds on a run — is numbered, so neither is lost)
    rowsOf(m).forEach(([k0, v], i, all) => { const k = columnOf(k0, all[i - 1]?.[0]); let key = k, n = 2; while (key in row) key = `${k} ${n++}`; row[key] = v; });
    return row;
  });
  const table: Table = attachTable(engine, stream, kick, (layer, _label, feature, name) => {
    const l = (JSON.parse(engine.layers()) as Tree).layers.find(x => x.id === layer);
    if (l) goTo({ layer, i: feature, name }, l);
  });
  const goTo = (p: { layer: string; i: number; name: string }, l: Layer, stay = false) => {
    // on a phone the panel is over the place being gone to: it steps aside
    if (phone.matches && !panel.hidden) toggle.click();
    engine.set_layer(p.layer, true, l.opacity);
    kick();
    if (!stay) remember();
    const arrive = (tries: number) => {
      const here = stay ? !!(JSON.parse(engine.layers()) as Tree).layers.find(x => x.id === p.layer)?.loaded : engine.fly_to_layer(p.layer, p.i);
      if (!here) { if (tries > 0) setTimeout(() => arrive(tries - 1), 150); else tools.say(`${l.label.replace(/\s*\(\d+\)$/, "")} has not loaded yet.`, 4200); return; }
      kick();
      render();
      void show([{ layer: p.layer, label: l.label, feature: p.i, name: p.name, px: 0, inside: false, props: l.props }]);
    };
    arrive(100);
  };

  // what has been made, as a tree to manage (made.ts): a row goes to its feature and opens its card
  const madeList = attachMade(engine, tools, kick, {
    open: i => { const m = tools.made()[i]; if (!m) return; if (engine.fly_to_layer(WORK, i)) kick(); void show([{ layer: WORK, label: "Measurements", feature: i, name: m.name, px: 0, inside: false, props: null }]); },
    shut: () => { card.hidden = true; },
  });

  // the panel's own working parts: sets of layers and the way back (presets.ts), the order of the rows under a
  // heading (roworder.ts), a row (layerrow.ts), the trees as an inventory (treeinv.ts), and the legend on the view
  const layersNow = () => (JSON.parse(engine.layers()) as Tree).layers;
  const setLayer = (id: string, on: boolean, opacity: number) => { engine.set_layer(id, on, opacity); kick(); };
  const presets = attachPresets(panel, { rows: layersNow, set: setLayer, done: () => { remember(); render(); }, say: tools.say });
  const order = attachOrder(engine, kick);
  const trees = attachTrees(engine, kick, () => render(), tools.say);
  // what is in the ground: what the holes' columns show, the ground seen through or cut open, the bottom of the waste (underground.ts)
  const underground = attachUnderground({ engine, stream, canvas, table, kick, say: tools.say, rows: () => layersNow(), setLayer, remember, render: () => render(), temCut: () => tem.setting().cut && !!layersNow().find(l => l.id === SLICE)?.on });
  const legend = attachLegend({ lead: () => underground.legend(), swatch, scale: (id, v) => scaleOf(id, v as Scale), word: classSaid });
  const said = el("p", "sr");
  said.setAttribute("role", "status");
  panel.append(said);
  const rowDeps: RowDeps = {
    order, swatch, set: setLayer, remember, render: () => render(),
    zoom: id => { if (engine.fly_to_layer(id, -1)) kick(); },
    table: l => { if (l.props) void table.open(l.id, l.label, l.props); },
    sheet: id => void sheets.open(id),
    alone: (id, all) => presets.alone(id, all),
    said: text => { said.textContent = text; },
  };
  /** What is on the page of the panel, by name, so that it is changed and not built again (settle.ts). */
  const rows = new Map<string, LayerRow>(), kept = new Kept();
  const sections = new Map<string, { sec: HTMLElement; head: HTMLButtonElement; name: HTMLElement; count: HTMLElement }>();
  const sectionOf = (g: { id: string; label: string }) => {
    let s = sections.get(g.id);
    if (!s) {
      const head = el("button", "group"), name = el("span"), count = el("em");
      head.append(el("span", "chev"), name, count);
      head.onclick = () => { open[g.id] = head.getAttribute("aria-expanded") !== "true"; render(); };
      s = { sec: el("section"), head, name, count };
      sections.set(g.id, s);
    }
    return s;
  };

  /** Whether the classes have been put as they were left (once, when the layers are first known). */
  let classesBack = false;
  const render = () => {
    datasets.sync();
    let tree = JSON.parse(engine.layers()) as Tree;
    // the table of what was made, if that is what is open, follows it — whether or not its row is in sight in the panel
    if (table.shown() === WORK) table.rows(WORK, tree.layers.find(l => l.id === WORK)?.label ?? "My work", madeRows());
    if (!classesBack && tree.layers.length) {
      classesBack = true;
      if (classesAsLeft(engine, tree.layers)) { tree = JSON.parse(engine.layers()) as Tree; kick(); }
    }
    if (!restored && tree.layers.length) { restore(tree); tree = JSON.parse(engine.layers()) as Tree; }
    toggle.hidden = tree.layers.length === 0;
    const onCount = tree.layers.filter(l => l.on).length;
    toggle.querySelector("b")!.textContent = String(onCount);
    const slice = tree.layers.find(l => l.id === SLICE);
    const isOn = (id: string) => !!tree.layers.find(l => l.id === id)?.on;
    cap.sync(isOn, id => !!tree.layers.find(l => l.id === id)?.values);
    gwater.sync(isOn(WATER_TABLE), tree.layers.some(l => l.on && l.id.startsWith(WELLS)));
    if (slice) tem.sync(slice.on, isOn(MAP), isOn(WASTE), isOn(SEEP));
    underground.sync(tree.layers);
    presets.render(tree.layers);
    legend.render(tree.layers);
    /** What the panel shows, in order: put in place at the end, touching only what has changed. */
    const parts: Element[] = [];
    const words = query.split(/\s+/).filter(Boolean);
    let shown = 0;
    if (words.length) {
      // a coordinate typed here is a place too, and the first one offered (goto.ts)
      const at = coordRow(q.value, engine, kick);
      if (at) { parts.push(kept.keep("at", at.textContent ?? "", at)); shown++; }
      void learnPlaces();
      // names that begin with what was typed first, then names that hold it; a dozen at most
      const called = (ws: string[]) => { const whole = ws.join(" "); return (places ?? []).filter(p => ws.every(w => p.low.includes(w))).sort((a, b) => Number(b.low.startsWith(whole)) - Number(a.low.startsWith(whole)) || a.name.length - b.name.length || a.name.localeCompare(b.name, "en", { numeric: true })); };
      const hits = called(words).slice(0, 12);
      // a hole and a metal ("SB-24 mercury"): the hole, its column showing that metal
      const ask = metalAsked(words), tested = new Set(tree.layers.filter(l => l.metals && l.columns !== null).map(l => l.id));
      const holes = ask ? called(ask.rest).filter(p => tested.has(p.layer)).slice(0, 6) : [];
      if (ask && holes.length) {
        const sec = el("section", "places");
        sec.append(el("h4", "", `${METAL_NAMES[ask.metal]![0]!.toUpperCase()}${METAL_NAMES[ask.metal]!.slice(1)} by depth`));
        for (const p of holes) {
          const l = tree.layers.find(x => x.id === p.layer)!;
          const b = el("button", "place");
          b.append(el("span", "", `${p.name} · ${METAL_NAMES[ask.metal]}`), el("em", "", l.label.replace(/\s*\(\d+\)$/, "")));
          b.onclick = () => { engine.set_layer(p.layer, true, l.opacity); underground.set({ metal: ask.metal }); goTo(p, l); };
          sec.append(b);
        }
        parts.push(kept.keep("metal", JSON.stringify([ask.metal, holes.map(p => [p.layer, p.i])]), sec));
        shown += holes.length;
      }
      if (hits.length) {
        const sec = el("section", "places");
        sec.append(el("h4", "", "Places"));
        for (const p of hits) {
          const l = tree.layers.find(x => x.id === p.layer);
          if (!l) continue;
          const b = el("button", "place");
          b.append(el("span", "", p.name), el("em", "", l.label.replace(/\s*\(\d+\)$/, "")));
          b.onclick = () => goTo(p, l);
          sec.append(b);
        }
        parts.push(kept.keep("places", JSON.stringify(hits.map(p => [p.layer, p.i, tree.layers.find(l => l.id === p.layer)?.opacity])), sec));
        shown += hits.length;
      }
      if (noPlaces && !places) { body.append(tryAgain("The places did not load", noPlaces, () => { noPlaces = ""; return learnPlaces(); })); shown++; }
    }
    // under each heading, the rows as they have been ordered (roworder.ts), the engine told whether or not its group is
    // open; what the user has made stays where it is, over everything
    const heads = new Map<string, { shipped: string[]; listed: string[] }>();
    for (const l of tree.layers) if (l.id !== WORK) { const h = heading(l), u = heads.get(h) ?? { shipped: [], listed: [] }; u.shipped.push(l.id); heads.set(h, u); }
    const place = new Map<string, number>();
    for (const [h, u] of heads) { u.listed = order.list(h, u.shipped); u.listed.forEach((id, i) => place.set(id, i)); }
    const seat = (l: Layer) => place.get(l.id) ?? 1e6;
    for (const g of tree.groups) {
      const all = tree.layers.filter(l => l.group === g.id);
      const mine = words.length ? all.filter(l => matches(l, g.label, words)) : all;
      if (!mine.length) continue;
      shown += mine.length;
      const S = sectionOf(g), inside: Element[] = [S.head];
      const sec = { append: (...e: Element[]) => { inside.push(...e); } };
      // (a group something of which is on stands open, and stays so: the last switch in it put off does not shut it under the hand)
      if (open[g.id] === undefined && all.some(l => l.on)) open[g.id] = true;
      const isOpen = words.length > 0 || !!open[g.id];
      const count = `${all.filter(l => l.on).length}/${all.length}`;
      S.head.setAttribute("aria-expanded", String(isOpen));
      if (S.name.textContent !== g.label) S.name.textContent = g.label;
      if (S.count.textContent !== count) { S.count.textContent = count; S.head.setAttribute("aria-label", `${g.label}, ${count.replace("/", " of ")} on`); }
      if (isOpen) {
        let sub: string | null = null;
        // a sub-heading is said once: the layers under one stand together, where the heading first comes (the catalog
        // lists a layer worked out later — the cut to the excavation — after the group's other headings)
        const first = new Map<string | null, number>();
        for (const l of mine) if (!first.has(l.sub)) first.set(l.sub, first.size);
        const toldOrder = new Set<string>();
        for (const l of [...mine].sort((a, b) => first.get(a.sub)! - first.get(b.sub)! || seat(a) - seat(b))) {
          if (l.sub !== sub) {
            sub = l.sub;
            if (sub) {
              const h = el("h4", "", sub);
              // the design storm's numbers are not a layer: they open across the foot of the view
              if (l.id === "framework/cover") {
                const open = el("button", "", "Results");
                open.title = "Runoff, peaks, hydrographs and the ponds, for each storm";
                open.onclick = () => document.dispatchEvent(new CustomEvent(STORM));
                h.append(open);
              }
              // the cap's own numbers and words, and which design it is
              if (l.id.startsWith(CAP_LAYER)) {
                const open = el("button", "", "Design");
                open.dataset["act"] = "cap";
                open.title = "The cap design in use: its numbers, its parameters, the notes round its edge, and the other designs · a concept";
                open.onclick = () => showCap();
                h.append(open);
              }
              sec.append(kept.keep(`h:${g.id}|${sub}`, "", h));
              // the drainage map is the pack's, of every drain working: when the drains are taken to be otherwise it says
              // so, and is worked out again for them when asked
              if ((DRAIN_LAYERS as readonly string[]).includes(l.id)) {
                const line = drains.line();
                if (line.text) {
                  const p = el("p", "live", line.text);
                  if (line.ask) {
                    const go = el("button", "", line.ask);
                    go.title = "The drainage map, where the water goes and the flow paths, for the storm drains as raindrops now take them (about ten seconds)";
                    go.onclick = async () => { const why = await drains.run(); if (why) tools.say(why, 6000); };
                    p.append(" ", go);
                  }
                  sec.append(kept.keep(`live:${sub}`, `${line.text}|${line.ask ?? ""}`, p));
                }
              }
            }
          }
          // a heading whose rows have been ordered says that the list is what is on top, and gives the shipped order back
          const H = heading(l), among = heads.get(H);
          if (order.set(H) && among && !toldOrder.has(H)) {
            toldOrder.add(H);
            const p = el("p", "order", "The top row is drawn over the rest");
            const asWas = el("button", "", "As shipped");
            asWas.title = "The rows as they came, and drawn as they came";
            asWas.onclick = () => { order.asShipped(H); render(); };
            p.append(" ", asWas);
            sec.append(kept.keep(`order:${H}`, "", p));
          }
          let row = rows.get(l.id);
          if (!row) rows.set(l.id, (row = new LayerRow(l, rowDeps, id => { detail = detail === id ? null : id; render(); })));
          const waiting = l.on && (!l.loaded || l.picture === false || l.values?.arrived === false || l.trees === -1 || l.solids === -1 || l.sheet === -1 || (!!l.worked && !l.values && !(l.id === SLICE && tem.why()) && !(l.id === WATER_TABLE && !gwater.waiting()) && !(l.id === CAP_DEPTH && cap.why()) && !(l.id === MAP && tem.map.why()) && !(l.id === WASTE && tem.waste.why()) && !(l.id === SEEP && tem.seep.why())));
          const stand = l.trees !== null && l.trees >= 0 ? trees.stand() : null;
          // (worked out: not counted; a mesh, a picture, a grid: no count worth a number)
          const counted = l.worked ? "" : l.trees !== null ? (stand ? rowSaid(stand) : "") : l.solids === null && l.sheet === null && l.features !== null && l.picture === null && l.values === null ? String(l.features) : "";
          row.update(l, { waiting, count: counted, open: l.on && detail === l.id, among: !words.length && among && l.id !== WORK && l.trees === null && l.solids === null && l.sheet === null ? among.shipped : null }, among?.listed ?? []);
          sec.append(row.el);
          if (l.on && detail === l.id) {
            sec.append(row.strip, row.reach);
            if (l.trees !== null) sec.append(trees.controls());
            // a layer of one's own is drawn as it is set here; any layer leaves as a file (layerout.ts)
            const ctl = datasets.controls(l.id);
            if (ctl) sec.append(kept.keep(`own:${l.id}`, ctl.outerHTML + [...ctl.querySelectorAll<HTMLInputElement | HTMLSelectElement>("input, select")].map(i => `${i.value}|${i instanceof HTMLInputElement && i.checked}`).join(), ctl));
            if (l.id !== WORK && l.trees === null) sec.append(kept.keep(`out:${l.id}`, `${l.label}|${!!l.values}|${l.props}`, exportRow(engine, stream, kick, tools.say, l, id => cap.grid(id) ?? tem.grid(id))));
          }
          // what the user has made is listed under its layer
          if (l.id === WORK) {
            const made = tools.made();
            if (!made.length) sec.append(kept.keep("made:none", "", el("p", "hint", "Nothing yet: measure with Distance, Area or Point.")));
            if (made.length) {
              sec.append(madeList.render(l));
              // out of the app: the same features, for a GIS, for CAD's neighbours, for a spreadsheet
              const out = el("div", "out");
              out.append(el("span", "", "Export"));
              for (const [what, label, , , tip] of OUTS) {
                const b = el("button", "", label);
                b.title = tip;
                b.onclick = async () => { b.disabled = true; await sendOut(engine, kick, tools.say, what); b.disabled = false; };
                out.append(b);
              }
              // and as a table here: a row a feature, with what it measures and what it carries (a CSV's own columns)
              const tab = el("button", "", "Table");
              tab.title = "What has been made as a table: sorted by any column, narrowed by a word; a row goes to its feature";
              tab.onclick = () => table.rows(WORK, l.label, madeRows());
              out.append(tab);
              const rep = el("button", "", "Report");
              rep.title = "A sheet to print of what has been made: the view as it stands, and each feature with what it measures";
              rep.onclick = () => printDoc(reportDoc());
              out.append(rep);
              sec.append(kept.keep("made:out", l.label, out));
            }
            // the work as a file: kept, and opened again here or from the current app (.sbmm.json)
            const file = el("div", "out file");
            file.append(el("span", "", "File"));
            if (made.length) {
              const keep = el("button", "", "Save");
              keep.title = "Keep what is here as a session file";
              keep.onclick = () => tools.saveFile();
              file.append(keep);
            }
            const pick = el("input");
            pick.type = "file";
            pick.accept = ".json,.dxf,.csv,application/json,text/csv";
            pick.hidden = true;
            pick.onchange = () => { const f = pick.files?.[0]; if (f) void f.text().then(t => tools.open(t, f.name)); pick.value = ""; };
            const open = el("button", "", "Open…");
            open.title = "Add a file's features to what is here: a session (this app's, or the current app's .sbmm.json), a DXF drawing in State Plane feet, or a CSV table of points. A file dropped on the view is opened too.";
            open.onclick = () => pick.click();
            file.append(open, pick);
            // the work as it was: the versions the browser has kept of it
            const back = el("button", "", "Earlier…");
            back.title = "Versions of this work kept in this browser, to go back to";
            back.setAttribute("aria-expanded", String(earlier !== null));
            back.onclick = () => { if (earlier) { earlier = null; render(); return; } void tools.versions().then(v => { earlier = v; render(); }); };
            file.append(back);
            sec.append(kept.keep("made:file", `${!!made.length}|${earlier !== null}`, file));
            if (earlier) {
              const list = el("div", "earlier");
              if (!earlier.length) list.append(el("span", "", "No earlier version kept yet."));
              for (const v of earlier) {
                const b = el("button", "", `${new Date(v.at).toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })} · ${v.n} thing${v.n === 1 ? "" : "s"}`);
                b.onclick = () => { earlier = null; void tools.goBack(v.at); };
                list.append(b);
              }
              sec.append(kept.keep("made:earlier", earlier.map(v => v.at).join(), list));
            }
            sec.append(kept.keep("made:own", "", datasets.row()));
            continue;
          }
          // a layer with several classes shows what each one is
          // — each a button where the classes are the layer's own geometry: one is put away or brought back with a
          // click, shown alone with Shift, given another colour with Alt. A layer found by a class's name shows its
          // classes though it is off, the ones that were typed lit.
          const found = words.length > 0 && l.classes.some(c => c.name && words.some(w => c.name.toLowerCase().includes(w) || classSaid(c.name).includes(w)));
          if ((l.on || found) && l.classes.length > 1) {
            const key = el("div", "key");
            key.dataset.layer = l.id;
            const own = !l.values && l.picture === null && l.id !== WORK;
            const set = (i: number, on: boolean, hex: string) => engine.set_class(l.id, i, on, hex);
            const done = () => { keepClasses(JSON.parse(engine.layers()).layers.find((x: Layer) => x.id === l.id)); kick(); render(); };
            l.classes.forEach((c, i) => {
              const hex = l.tints.find(t => t[0] === i)?.[1], off = l.away.includes(i);
              if (!own) {
                const k = el("span");
                k.innerHTML = swatch(c);
                k.append(classSaid(c.name) || "—");
                key.append(k);
                return;
              }
              const k = el("button");
              k.innerHTML = swatch(tinted(c, hex));
              k.append(classSaid(c.name) || "—");
              k.setAttribute("aria-pressed", String(!off));
              k.title = `${off ? "Put away" : "Drawn"} · click: ${off ? "bring back" : "put away"} · Shift-click: only this · Alt-click: another colour`;
              if (found && c.name && words.some(w => c.name.toLowerCase().includes(w) || classSaid(c.name).includes(w))) k.classList.add("hit");
              k.onclick = e => {
                e.preventDefault();
                if (e.altKey) {
                  // the browser's own colour picker, started on the colour the class is in
                  const pick = el("input") as HTMLInputElement;
                  pick.type = "color";
                  pick.value = hex ?? colourOf(c);
                  pick.oninput = () => { set(i, true, pick.value); keepClasses({ ...l, away: l.away.filter(a => a !== i), tints: [...l.tints.filter(t => t[0] !== i), [i, pick.value]] }); k.innerHTML = swatch(tinted(c, pick.value)); k.append(classSaid(c.name) || "—"); kick(); };
                  pick.onchange = () => render();
                  pick.click();
                  return;
                }
                if (e.shiftKey) {
                  // only this one — or, when it already is the only one, all of them again
                  const alone = !off && l.classes.every((_, j) => j === i || l.away.includes(j));
                  l.classes.forEach((_, j) => set(j, alone || j === i, l.tints.find(t => t[0] === j)?.[1] ?? ""));
                } else set(i, off, hex ?? "");
                done();
              };
              key.append(k);
            });
            if (own && (l.away.length || l.tints.length)) {
              const all = el("button", "all", "as drawn");
              all.title = "Every class back, in its own colour";
              all.onclick = () => { l.classes.forEach((_, j) => set(j, true, "")); done(); };
              key.append(all);
            }
            sec.append(kept.keep(`key:${l.id}`, JSON.stringify([l.classes, l.away, l.tints, own, found && words]), key));
          }
          // a layer of values shows its scale, and on it what the pointer is over
          if (l.on && l.values && !l.values.names.length) sec.append(kept.keep(`scale:${l.id}`, JSON.stringify(l.values), scaleOf(l.id, l.values)));
          // and one that is worked out has what it is worked out by under it: where the slice is cut
          if (l.on && l.id === SLICE) sec.append(tem.controls());
          if (l.on && l.id === MAP) sec.append(tem.map.controls());
          if (l.on && l.id === WASTE) sec.append(tem.waste.controls());
          if (l.on && l.id === SEEP) sec.append(tem.seep.controls());
          if (l.on && l.id === BODY) sec.append(underground.body());
          if (l.on && l.id === WATER_TABLE) { const c = gwater.controls(); sec.append(kept.keep("gw:table", c.textContent ?? "", c)); }
          if (l.on && l.id.startsWith(WELLS)) { const c = gwater.wellsLine(); sec.append(kept.keep("gw:wells", c.textContent ?? "", c)); }
        }
      }
      settle(S.sec, inside);
      parts.push(S.sec);
    }
    if (!shown && words.length) parts.push(kept.keep("none", "", el("p", "none", "No layer matches.")));
    settle(body, parts);
    kept.sweep();
  };
  stream.onLayers = render;
  toggle.onclick = () => { panel.hidden = !panel.hidden; toggle.setAttribute("aria-pressed", String(!panel.hidden)); };
  // on a phone the panel would cover the view it is about: it starts closed, one tap away
  if (phone.matches) { panel.hidden = true; toggle.setAttribute("aria-pressed", "false"); }
  panel.querySelector<HTMLElement>(".close")!.onclick = () => toggle.click();
  addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || typingIn(e)) return;
    if (e.key === "l" || e.key === "L") toggle.click();
    else if (e.key === "/") { if (panel.hidden) toggle.click(); q.focus(); q.select(); e.preventDefault(); }
  });
  render();

  // ---- what a layer of values says under the pointer, marked on its scale ------
  document.addEventListener(READ, e => {
    const said = (e as CustomEvent<Reading[]>).detail;
    // (the panel's scales and the legend card's are one kind of thing, and are marked together)
    const every = (what: string) => [panel, legend.el].flatMap(p => [...p.querySelectorAll<HTMLElement>(what)]);
    for (const box of every(".scale")) {
      const r = said.find(v => v.layer === box.dataset.layer);
      const mark = box.querySelector<HTMLElement>(".mark")!;
      mark.hidden = !r;
      if (r) mark.style.left = `${(r.along * 100).toFixed(1)}%`;
    }
    // a layer of kinds: the kind under the pointer is the one lit in its legend
    for (const key of every(".key[data-layer]")) {
      const r = said.find(v => v.layer === key.dataset.layer && v.name !== null);
      [...key.children].forEach((k, i) => k.classList.toggle("at", !!r && i === r.value - 1));
    }
  });

  // ---- what the pointer is on -------------------------------------------------
  const tip = document.getElementById("tip")!;
  const card = document.getElementById("card")!;
  /** What a card said of the TEM for whoever reads it (the suite): gone with the card it was said on. */
  const forget = () => { gwater.gone(); for (const k of ["temcal", "pins", "pinValue", "cap", "fill"]) delete card.dataset[k]; };
  let at: [number, number] | null = null;
  let asked = false;
  let down: { x: number; y: number; t: number; /** The farthest it has been from where it was pressed, px. */ far: number } | null = null;
  const local = (e: PointerEvent): [number, number] => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  /** Where something that stands on the ground is — a tree, a building, a fence, a pole, a wire; undefined for what lies on it. */
  const standing = (f: Found) => f.tree ?? f.building ?? f.fence ?? f.pole ?? f.wire;
  const under = (x: number, y: number) => JSON.parse(engine.pick_features(x, y)) as Found[];
  // the mark goes when the card does, however the card went
  new MutationObserver(() => { if (!card.hidden) return; engine.unmark_down(); if (engine.marked().some(n => n > 0)) engine.unmark(); kick(); }).observe(card, { attributes: true, attributeFilter: ["hidden"] });
  const hover = () => {
    asked = false;
    const f = at && !down ? under(at[0], at[1])[0] : undefined;
    // a polygon the pointer is only inside is named on a click, not on every move across it
    underground.at(f?.metal ?? null);
    if (!f || f.px === null || !at) { tip.hidden = true; canvas.classList.remove("over"); return; }
    tip.hidden = false;
    // (down a hole's column that shows a metal, it is the sample there that is being pointed at)
    tip.replaceChildren(el("b", "", f.name || f.label), el("span", "", f.metal ? metalSaid(f.metal) : f.name ? f.label : ""));
    tip.style.transform = `translate(${Math.round(at[0] + 14)}px, ${Math.round(at[1] + 16)}px)`;
    canvas.classList.add("over");
  };
  canvas.addEventListener("pointermove", e => {
    at = local(e);
    if (down) down.far = Math.max(down.far, Math.hypot(at[0] - down.x, at[1] - down.y));
    // with a tool in hand the pointer is the tool's: the sketch follows it, and nothing is named under it
    if (tools.active()) { if (!down) tools.move(at[0], at[1]); tip.hidden = true; canvas.classList.remove("over"); return; }
    if (!asked) { asked = true; requestAnimationFrame(hover); }
  });
  canvas.addEventListener("dblclick", e => { if (tools.active()) { tools.finish(); e.preventDefault(); } });
  canvas.addEventListener("pointerleave", () => { at = null; tip.hidden = true; });
  canvas.addEventListener("pointerdown", e => { const [x, y] = local(e); down = e.button === 0 ? { x, y, t: e.timeStamp, far: 0 } : null; tip.hidden = true; });
  // a press that was taken away (a finger's hold is the magnifier's: touch.ts) is not a click when it lifts
  canvas.addEventListener("pointercancel", () => { down = null; });
  canvas.addEventListener("pointerup", e => {
    const d = down;
    down = null;
    if (!d) return;
    const [x, y] = local(e);
    // A click is a press that went nowhere: not a drag, nor one brought back to where it began. How long a
    // button is held says nothing — a careful click is a slow one, and it places its point all the same; a
    // finger resting on the glass with no tool in hand is not asking what is under it, by the events' own clock.
    // (how far is "nowhere" is the pointer's own: a fingertip rolls as it lifts)
    if (Math.max(d.far, Math.hypot(x - d.x, y - d.y)) > slop(pointerOf(e.pointerType))) return;
    if (e.pointerType === "touch" && !tools.active() && e.timeStamp - d.t > TAP_MS) return;
    if (tools.active()) { tools.click(x, y); return; }
    const found = under(x, y);
    // the cap, where the pointer meets it: what it is there, unless a point or a line of something is what was clicked
    capAt = Array.from(engine.cap_under(x, y));
    if (capAt[5] === 1 && !found.some(f => f.px !== null || f.layer.startsWith(CAP_LAYER))) { capHere(capAt, found.filter(f => !standing(f))); return; }
    // a click on a TEM map where nothing else is: what the model says down that point
    // (a tree is under every pointer where trees stand: it does not stand in the reading's way)
    const p = found.some(f => !standing(f)) ? [] : Array.from(engine.pick(x, y));
    if (p.length && tem.reads(p[0]!, p[1]!)) void probeAt(p[0]!, p[1]!);
    else void show(found);
  });

  const propsOf = async (key: string | null, i: number): Promise<Record<string, unknown> | null> => (key ? (await stream.json<Record<string, unknown>[]>(key))?.[i] ?? null : null);
  // A card of something made is of THAT thing, and not of its place in the list, which is another's as soon as one
  // above it is deleted: it carries the id, and where the thing is and what shape it has are looked up when wanted.
  /** Where it is in the list now; −1 when it is gone. */
  const placeOf = (f: Found): number => (f.id === undefined ? f.feature : tools.made().findIndex(m => m.id === f.id));
  /** Its outline, as it is now. */
  const ringNow = (f: Found): [number, number][] => {
    const i = placeOf(f), flat = i < 0 ? new Float64Array() : engine.ring(f.layer, i);
    return Array.from({ length: flat.length / 2 }, (_, k) => [flat[k * 2]!, flat[k * 2 + 1]!]);
  };
  /** What the open card is of, as it was drawn from it, and how to draw it again. */
  let subject: { f: Found; sig: string; pad: { holds(p: Made["pad"]): boolean } | null; /** Its volume, where it is taken against a pad: worked out again when the pad is another. */ vol?: () => void; again: () => void } | null = null;
  /** What of a made thing a card is drawn from, that somebody can change (not what the ground under it reads, which sharpens by itself; a pad is the card's own to change, and is asked of it). */
  const sigOf = (m: Made, f: Found): string => JSON.stringify([m.kind, m.name, m.at, m.pts, (m as { fence?: unknown }).fence, m.kind === "point" ? "" : m.text, m.kind === "text" ? m.rows : "", m.kind === "area" ? ringNow(f) : ""]);
  const follow = (ground = false) => {
    const s = subject;
    if (!s || card.hidden) return;
    // the finest ground under it has come: what it measures is said again
    if (ground && s.f.id !== undefined && tools.made()[placeOf(s.f)]) { s.again(); return; }
    if (s.f.id === undefined) { if (!(JSON.parse(engine.layers()) as Tree).layers.some(l => l.id === s.f.layer)) card.hidden = true; else s.vol?.(); return; }
    const i = placeOf(s.f), m = tools.made()[i];
    if (!m) { card.hidden = true; return; }
    if (sigOf(m, s.f) !== s.sig || (s.pad && !s.pad.holds(m.pad))) { s.again(); return; }
    if (i !== s.f.feature) { s.f.feature = i; engine.mark_feature(s.f.layer, i); kick(); }
    s.vol?.();
  };
  const fmt = (v: unknown): string => (typeof v === "number" ? (Number.isInteger(v) ? v.toLocaleString("en-US") : v.toLocaleString("en-US", { maximumFractionDigits: 2 })) : v === null || v === undefined ? "—" : typeof v === "object" ? JSON.stringify(v) : String(v));
  /** An area's volume as the worker answers it: the rows for the base asked for, what that base was, and — when asked — the range and the cut/fill map. */
  type VolBase = "tin" | "plane" | "lowest" | "fixed" | "design";
  type Volume = { rows: [string, string][]; note: string; fill_yd3: number; cut_yd3: number; base: { mode: VolBase; label: string; z: number | null }; range: { said: string; row: [string, string]; rows: [string, string][]; note: string; low_yd3: number; best_yd3: number; high_yd3: number; bases: { said: string; row: [string, string]; rows: [string, string][]; note: string } | null } | null; map: { values: Scale & { rect: number[]; size: number[] }; cells: string } | null };
  /** The area whose volume the open card is showing, or is working out: a card drawn again — its ground has sharpened,
   *  its shape or its name has changed — asks for it again, and does not drop what was asked. */
  let volOf = "";
  /** The base each area's volume was last asked against, for the visit (js/tools.js keeps it on the feature); a design
   *  is `with`: a pad or a surface by name (against.ts). */
  const volBases = new Map<string, { base: VolBase; z: number | null; with?: string }>();
  /** The cut/fill map on the view: it shares the analyses' own layer with an overtopping's rim band, the
   *  one asked for last holding it; `lost` is told when the band takes it. */
  let cutFill: { lost: () => void } | null = null;
  const cutFillOff = () => {
    if (!cutFill) return;
    cutFill.lost();
    cutFill = null;
    engine.clear_grid(BAND);
    kick();
  };
  // the map goes when the card does
  new MutationObserver(() => { if (card.hidden) cutFillOff(); }).observe(card, { attributes: true, attributeFilter: ["hidden"] });
  /** The button that works out an area's volume, and where its answer goes. The survey's own
   *  nodes under the area are fetched if they are not here: the engine says "wait" until they are.
   *  Once answered, the base can be changed (js/tools.js's four terrain bases), the range across the
   *  five bases asked for, and the cut/fill map laid on the view. */
  const volumeOf = (f: Found, acts: HTMLElement, table: HTMLElement, turn: number, again: boolean) => {
    if (!engine.is_area(f.layer, f.feature)) return;
    const b = el("button", "", "Volume");
    b.title = "The ground standing above, and lying below, the surface across its own edge; and, where it lies on a design surface, the cut to it";
    const note = el("p", "note");
    const key = `${f.layer}#${f.id ?? f.feature}`;
    const choice = (): { base: VolBase; z: number | null; with?: string } => volBases.get(key) ?? { base: "tin", z: null };
    /** What the volume shown was asked against by name, as it was then. */
    let against = "";
    const job = (more: Record<string, unknown> = {}) => {
      const c = choice(), to = c.base === "design" ? askOf(c.with ?? "", padsNow(engine), capNow(engine)) : null;
      against = to ? JSON.stringify(to) : "";
      return { kind: "volume", ring: ringNow(f), base: c.base, ...(c.base === "fixed" ? { z: c.z } : {}), ...(to ? { against: to } : {}), ...more };
    };
    /** The last refusal was not of what was asked, but of something that did not come. */
    let passed = false;
    const ask = async (more: Record<string, unknown> = {}): Promise<Volume | string> => {
      passed = false;
      try { return await compute.run<Volume>(job(more)); } catch (e) { passed = passing(e); return whyOf(e); }
    };
    // the rows of the base in hand, put in place of the last base's
    let mine: HTMLElement[] = [];
    const say = (r: Volume | string, again: () => unknown) => {
      for (const e of mine) e.remove();
      mine = [];
      if (typeof r === "string") { note.replaceChildren(passed ? tryAgain("No volume", r, again) : `No volume: ${r}.`); return; }
      for (const [k, v] of r.rows) { const dt = el("dt", "", k), dd = el("dd", "", v); table.append(dt, dd); mine.push(dt, dd); }
      note.textContent = r.note;
    };
    // the controls: the base, the range, the map
    const ctl = el("div", "vol");
    const pick = el("select");
    pick.setAttribute("aria-label", "Base surface");
    for (const [v, t] of [["tin", "perimeter TIN (memo)"], ["plane", "best-fit plane"], ["lowest", "lowest rim point"], ["fixed", "fixed elevation…"]] as const) {
      const o = el("option", "", t);
      o.value = v;
      pick.append(o);
    }
    const zBox = el("label", "z");
    const z = el("input");
    z.type = "number";
    z.step = "0.5";
    z.setAttribute("aria-label", "Base elevation, ft NAVD88");
    zBox.append(z, el("span", "", "ft NAVD88"));
    const rangeB = el("button", "", "Range");
    rangeB.title = "What the volume may be out by: its edge moved in and out, and the lidar's own height; and, beside it, the five base surfaces";
    const mapBox = el("label", "map");
    const mapOn = el("input");
    mapOn.type = "checkbox";
    mapBox.append(mapOn, el("span", "", "Cut/fill map"));
    const baseLbl = el("label", "base");
    baseLbl.append(el("span", "", "Base"), pick);
    ctl.append(baseLbl, zBox, rangeB, mapBox);
    const ranged = el("div", "vrange");
    const legend = el("div", "vlegend");
    // after the four, the pads that are kept and the surfaces of EA's that reach this area
    let ea: Listed[] | null = [];
    const offer = () => fillChoices(pick, choices(padsNow(engine), ea, boxOf(ringNow(f)), capNow(engine)));
    const sync = () => { const c = choice(); offer(); pick.value = c.with && c.base === "design" ? c.with : c.base; zBox.hidden = c.base !== "fixed"; if (c.z !== null) z.value = String(c.z); };
    /** The list of EA's surfaces, asked for when the bases are first offered. */
    const surfaces = async () => {
      const l = await tried(stream.json<Listed[]>("g/surfaces"));
      ea = l.why ? null : l.v ?? [];
      if (turn !== showing) return;
      sync();
      // (its shape has changed since, and the surface it was against does not reach it: the edge's own, and that said)
      if (pick.selectedIndex < 0 && !l.why) { volBases.delete(key); sync(); tools.say("The surface this volume was against does not reach the area: against its own edge.", 5000); void redo(); }
    };
    // the map, from an answer that carries one: on the analyses' layer, with its scale on the card
    const lay = (r: Volume) => {
      if (!r.map || !mapOn.checked) return;
      const bytes = Uint8Array.from(atob(r.map.cells), c => c.charCodeAt(0));
      engine.put_grid_exact(BAND, JSON.stringify(r.map.values), new Float32Array(bytes.buffer));
      banded = null;
      cutFill = { lost: () => { mapOn.checked = false; legend.replaceChildren(); } };
      legend.replaceChildren(scaleOf(BAND, { ...r.map.values, arrived: true, names: [] }));
      kick();
    };
    let busy = 0;
    const redo = async () => {
      const asked = ++busy;
      pick.disabled = true;
      const r = await ask(mapOn.checked ? { map: true } : {});
      if (turn !== showing || asked !== busy) return;
      pick.disabled = false;
      say(r, redo);
      if (typeof r === "string") { if (mapOn.checked) { cutFillOff(); mapOn.checked = false; } return; }
      lay(r);
    };
    pick.onchange = () => {
      const base = isByName(pick.value) ? "design" : (pick.value as VolBase);
      volBases.set(key, { base, ...(base === "design" ? { with: pick.value } : {}), z: base === "fixed" ? (Number.isFinite(z.valueAsNumber) ? z.valueAsNumber : null) : choice().z });
      zBox.hidden = base !== "fixed";
      // a fixed base waits for its elevation
      if (base === "fixed" && !Number.isFinite(z.valueAsNumber)) { z.focus(); return; }
      void redo();
    };
    z.onchange = () => {
      if (!Number.isFinite(z.valueAsNumber)) return;
      volBases.set(key, { base: "fixed", z: z.valueAsNumber });
      void redo();
    };
    rangeB.onclick = async () => {
      rangeB.disabled = true;
      rangeB.textContent = "Range…";
      const r = await ask({ range: true });
      if (turn !== showing) return;
      rangeB.textContent = "Range";
      rangeB.disabled = false;
      if (typeof r === "string" || !r.range) { ranged.replaceChildren(el("p", "note", `No range: ${typeof r === "string" ? r : "nothing integrated"}.`)); return; }
      const g = r.range;
      const dl = el("dl");
      dl.append(el("dt", "", g.row[0]), el("dd", "", g.row[1]));
      for (const [k, v] of g.rows) dl.append(el("dt", "", k), el("dd", "", v));
      ranged.replaceChildren(el("p", "rhead", g.said), dl, el("p", "note", g.note));
      // the choice of base is another question, and is answered beside it: folded, for whoever asks
      if (g.bases) {
        const more = el("details", "bases"), list = el("dl");
        for (const [k, v] of [g.bases.row, ...g.bases.rows]) list.append(el("dt", "", k), el("dd", "", v));
        more.append(el("summary", "", g.bases.said), list, el("p", "note", g.bases.note));
        ranged.append(more);
      }
    };
    mapOn.onchange = async () => {
      if (!mapOn.checked) { cutFillOff(); return; }
      mapOn.disabled = true;
      const r = await ask({ map: true });
      mapOn.disabled = false;
      if (turn !== showing || !mapOn.checked) return;
      if (typeof r === "string") { mapOn.checked = false; legend.replaceChildren(el("p", "note", `No map: ${r}.`)); return; }
      lay(r);
    };
    b.onclick = async () => {
      b.disabled = true;
      b.textContent = "Working it out…";
      volOf = key;
      // (asked last against a pad that has gone since: against its own edge)
      const had = choice().with;
      if (had && !askOf(had, padsNow(engine), capNow(engine))) volBases.delete(key);
      // a job for the worker: the survey's own nodes under the area, fetched for it
      const r = await ask();
      if (turn !== showing) return;
      if (passed) { b.disabled = false; b.textContent = "Volume"; } else b.remove();
      say(r, () => { b.click(); });
      table.after(note);
      if (typeof r === "string" && choice().base === "tin") return;
      sync();
      void surfaces();
      note.after(ctl, legend, ranged);
      if (subject?.f === f) subject.vol = lookAgain;
    };
    /** Something made has changed: the pads offered are those there are now, and a volume against one that has moved is
     *  worked out again; against one that is gone, it is the edge's own again, and that is said. */
    const lookAgain = () => {
      const c = choice();
      offer();
      if (c.base !== "design" || !c.with?.startsWith("pad:")) return;
      const to = askOf(c.with, padsNow(engine), capNow(engine));
      if (to && JSON.stringify(to) === against) return;
      if (!to) { volBases.delete(key); sync(); tools.say(`${c.with?.startsWith("pad:") ? "The pad this volume was against is gone" : "What this volume was against is not here now"}: against its own edge again.`, 5000); }
      void redo();
    };
    acts.append(b);
    if (again && volOf === key) b.click(); else if (!again) volOf = "";
  };

  /** The sheet of what has been made: the view as it stands, and each feature with its card's rows. */
  const reportDoc = (): string => {
    // the view as a picture: drawn now, read in the same breath, with whose it is written in its corner
    let figure = "";
    try {
      engine.finish(performance.now(), 4);
      const c = el("canvas");
      const k = Math.min(1, 1600 / canvas.width);
      c.width = Math.round(canvas.width * k);
      c.height = Math.round(canvas.height * k);
      const g = c.getContext("2d")!;
      g.drawImage(canvas, 0, 0, c.width, c.height);
      g.font = "600 13px system-ui, sans-serif";
      g.textAlign = "right";
      g.fillStyle = "rgba(0,0,0,0.55)";
      g.fillText("Mo Sharif - Jacobs 2026", c.width - 9, c.height - 9);
      g.fillStyle = "rgba(255,255,255,0.8)";
      g.fillText("Mo Sharif - Jacobs 2026", c.width - 10, c.height - 10);
      signPast(g, c.width, c.height, 1);
      figure = c.toDataURL("image/jpeg", 0.88);
    } catch { /* a view that cannot be read is left off the sheet */ }
    const cam = engine.camera();
    const items = tools.made().map(m => ({ name: m.name, kind: m.kind, rows: rowsOf(m), ...(m.kind === "photo" ? { img: engine.work_photo(m.id) } : {}) }));
    // and what the TEM's layers on the view say: the slice as it is cut, a map derived from it, the two interpretations
    const on = new Set((JSON.parse(engine.layers()) as Tree).layers.filter(l => l.on).map(l => l.id));
    const says: { name: string; kind: string; rows: [string, string][] }[] = [];
    const [sl, mp, ws, sp] = [tem.shown(), tem.map.shown(), tem.waste.shown(), tem.seep.shown()];
    if (on.has(SLICE) && sl) says.push({ name: "Resistivity slice", kind: "tem", rows: [["Cut", sl.said], ...sl.rows, ["Note", sl.note]] });
    if (on.has(MAP) && mp) says.push({ name: mp.title, kind: "tem", rows: [["Says", mp.said], ...mp.rows, ["Note", mp.note]] });
    if (on.has(WASTE) && ws) says.push({ name: "Base of waste", kind: "tem", rows: [["Says", ws.said], ...ws.rows, ["Note", ws.note]] });
    if (on.has(SEEP) && sp) says.push({ name: "Conductive zones", kind: "tem", rows: [["Says", sp.said], ...sp.rows, ["Note", sp.note]] });
    const design = cap.says();
    if (design) says.push(design);
    says.push(...underground.says());
    return reportHtml({
      title: "SBMM Site Explorer — work", date: new Date().toISOString().slice(0, 10), by: "Mohammad Sharif", figure,
      caption: `The view at E ${Math.round(cam[0]!).toLocaleString("en-US")}, N ${Math.round(cam[1]!).toLocaleString("en-US")} · State Plane feet${pastSaid() ? ` · ${pastSaid()}` : ""}`,
      items, says,
    });
  };

  /** What every storm conduit can carry flowing full: asked of the worker once. */
  type Pipes = { conduits: { id: string; label: string; capacity_cfs: number | null; unknown: string | null; provisional: boolean; rows: [string, string][] }[]; known: number; total: number; said: string; note: string };
  let piped: Promise<Pipes> | null = null;
  const pipes = () => (piped ??= compute.run<Pipes>({ kind: "pipes", broken: [] }).catch((e: unknown) => { piped = null; throw e; }));

  /** The button that grades a pad on an area; on one of the user's own, the pad is kept with it. */
  const padOf = (f: Found, acts: HTMLElement, table: HTMLElement, turn: number, m?: Made) => {
    if (!engine.is_area(f.layer, f.feature)) return;
    const pad = earth.pad(() => ringNow(f), m?.id ?? null, m?.pad, acts, table, () => turn === showing && !card.hidden);
    if (m && subject) subject.pad = pad;
  };
  /** On an area's card: the canopy stands inside it, each kept as an area of the user's own. */
  const standsOf = (f: Found, acts: HTMLElement) => {
    if (!engine.is_area(f.layer, f.feature)) return;
    const b = el("button", "", "Stands");
    b.dataset["act"] = "stands";
    b.title = "The canopy stands inside this area: every patch of canopy 6 ft or taller and over 500 sq ft, each an area of your own · the canopy model covers the mine area only";
    b.onclick = () => { b.disabled = true; b.textContent = "Tracing…"; void tools.standsIn(ringNow(f)).then(() => { b.disabled = false; b.textContent = "Stands"; }); };
    acts.append(b);
  };
  // what a pad drew on the view goes when the card does
  new MutationObserver(() => { if (card.hidden) earth.cardGone(); }).observe(card, { attributes: true, attributeFilter: ["hidden"] });

  /** An overtopping analysis as the worker answers it. */
  type Stage = { level: number; area_ft2: number; storage_ft3: number; extra: boolean; via: string | null; rings: number[][][] };
  type Overtop = { rows: [string, string][]; note: string; stage: Stage[]; marks: { kind: string; level: number; x: number; y: number; name: string; id?: string; barrels?: number; through?: string }[]; /** The levels the survey measured there, for the chart. */ levels: { level: number; name: string }[]; z0: number; rim: number | null; conduit: { stage_level: number } | null; /** The rim band as a grid the engine takes: how far above the rim's low point each flooded cell near it is. */ band: { values: unknown; grid: string } | null };
  const n1 = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  const n2 = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  /** The water of the analysis on the view, at one row of its table; `null` takes it away. */
  let staged = false;
  /** The analysis whose rim band is on the view (it does not change with the level: it is where the water gets out). */
  let banded: Overtop | null = null;
  const stageOn = (r: Overtop | null, row?: Stage) => {
    if (!r && !staged) return;
    staged = !!(r && row);
    const on = staged ? r : null;
    if (on !== banded) {
      banded = on;
      if (cutFill && on) { cutFill.lost(); cutFill = null; }
      if (on?.band) engine.put_grid(BAND, JSON.stringify(on.band.values), Uint8Array.from(atob(on.band.grid), c => c.charCodeAt(0)));
      else engine.clear_grid(BAND);
    }
    engine.set_stage(r && row ? JSON.stringify({ rings: row.rings, label: `${n2(row.level)} ft`, marks: r.marks.map(m => ({ x: m.x, y: m.y, name: `${m.name} · ${n2(m.level)} ft` })) }) : "");
    named();
    kick();
  };
  // and goes when the card that asked for it does
  new MutationObserver(() => { if (card.hidden) stageOn(null); }).observe(card, { attributes: true, attributeFilter: ["hidden"] });
  /** The button that works out what it takes for a body of water to overtop, and where its
   *  answer goes: the levels in the order the rising water meets them, and a slider that
   *  raises the water on the view through the table's rows. */
  const overtopOf = (f: Found, acts: HTMLElement, table: HTMLElement, turn: number, m?: Made) => {
    // a water body EA mapped, or an area of one's own: its ring is where the water stands
    if (!(/\/gis_water$/.test(f.layer) || (f.layer === WORK && m?.kind === "area")) || !engine.is_area(f.layer, f.feature)) return;
    const water = m?.name ?? (f.name || "Water");
    const b = el("button", "", "Overtopping");
    b.title = "How far the water can rise, and where it leaves first: the storm drains, the surveyed pipes, the rim";
    const note = el("p", "note");
    b.onclick = async () => {
      b.disabled = true;
      b.textContent = "Working it out…";
      const ring = ringNow(f);
      let r: Overtop | null = null;
      let why = "", again = false;
      try { r = await compute.run<Overtop>({ kind: "overtop", ring, ...tools.water() }); } catch (e) { why = whyOf(e); again = passing(e); }
      if (turn !== showing) return;
      if (!r && again) { b.disabled = false; b.textContent = "Overtopping"; note.replaceChildren(tryAgain("No overtopping analysis", why, () => { b.click(); })); table.after(note); return; }
      b.remove();
      if (!r) { note.textContent = `No overtopping analysis: ${why}.`; table.after(note); return; }
      const got = r;
      for (const [k, v] of got.rows) table.append(el("dt", "", k), el("dd", "", v));
      note.textContent = got.note;
      // the water raised through the table: it opens at the first way out
      const first = got.conduit?.stage_level ?? got.rim ?? got.z0;
      const range = el("input");
      range.type = "range";
      range.min = "0";
      range.max = String(got.stage.length - 1);
      range.value = String(Math.max(0, got.stage.findIndex(s => s.level >= first - 1e-6)));
      range.setAttribute("aria-label", "Water level");
      const said = el("output");
      const paint = () => {
        const s = got.stage[Number(range.value)]!;
        const state = got.rim !== null && s.level >= got.rim - 1e-6 ? "over the rim" : s.via ? `leaving through ${s.via}` : got.conduit && s.level > got.conduit.stage_level ? "above the first way out" : `${n2((got.conduit?.stage_level ?? got.rim ?? s.level) - s.level)} ft to go`;
        said.textContent = `${n2(s.level)} ft · ${n1(s.area_ft2 / 43560)} ac · ${n1(s.storage_ft3 / 43560)} ac-ft · ${state}`;
        stageOn(got, s);
      };
      range.oninput = paint;
      const fill = el("button", "", "Watch it fill");
      fill.title = "The water rising on the view from where it stands to its first way out and its rim";
      fill.onclick = () => document.dispatchEvent(new CustomEvent("sbv2:watch", { detail: { what: "fill", ring, name: water } }));
      acts.append(fill);
      const lift = el("div", "stage");
      lift.append(range, said);
      // the stage table as a chart: storage and area against the level, the ways out and the surveyed levels marked,
      // and the slider's level a cursor on it
      const marks: StageMark[] = [
        ...got.marks.filter(k => k.kind === "conduit" || k.kind === "rim").map(k => ({ level: k.level, kind: k.kind as "conduit" | "rim", name: k.kind === "rim" ? "rim" : (k.barrels ?? 1) > 1 ? `${k.barrels} pipes` : k.name })),
        ...(got.levels ?? []).map(l => ({ level: l.level, kind: "survey" as const, name: l.name === "sandbag crest" ? "crest" : l.name === "pipe inverts" ? "inverts" : l.name })),
      ];
      const chart = el("figure", "stagechart");
      chart.innerHTML = stageChart(got.stage, marks, water);
      const cursor = chart.querySelector<SVGGElement>(".c");
      const csv = el("button", "", "CSV");
      csv.title = "The stage table as CSV";
      csv.onclick = () => {
        const a = el("a");
        // the table names each level in full: the first discharge, the rim spill, what the survey measured
        const named: StageMark[] = [
          ...got.marks.filter(k => k.kind === "conduit").map(k => ({ level: k.level, kind: "conduit" as const, name: `first discharge · ${k.through ?? k.name}` })),
          ...got.marks.filter(k => k.kind === "rim").map(k => ({ level: k.level, kind: "rim" as const, name: "rim spill" })),
          ...(got.levels ?? []).map(l => ({ level: l.level, kind: "survey" as const, name: `${l.name} · surveyed Aug 2026` })),
        ];
        a.href = URL.createObjectURL(new Blob([stageCsv(got.stage, named, water, got.note)], { type: "text/csv" }));
        a.download = `${water.replace(/[^\w.-]+/g, "_")}_stage_storage.csv`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 2000);
      };
      if (chart.innerHTML) chart.append(csv);
      const place = (s: Stage) => {
        const at = cursorAt(got.stage, s);
        if (!cursor || !at) return;
        cursor.setAttribute("visibility", "visible");
        cursor.querySelector("line")!.setAttribute("x1", at.x.toFixed(1));
        cursor.querySelector("line")!.setAttribute("x2", at.x.toFixed(1));
        cursor.querySelector("circle")!.setAttribute("cx", at.x.toFixed(1));
        cursor.querySelector("circle")!.setAttribute("cy", at.y.toFixed(1));
        chart.dataset["level"] = s.level.toFixed(2);
      };
      range.addEventListener("input", () => place(got.stage[Number(range.value)]!));
      table.after(lift, chart, note);
      paint();
      place(got.stage[Number(range.value)]!);
      // where the first discharge goes from there: a drop set down at the way out, kept as a raindrop
      const out = got.marks.find(m => m.kind === "conduit");
      if (out) {
        const go = el("button", "", "Trace the discharge");
        // where the water leaves through parallel barrels the route is the conduit chain, every barrel in its own line
        const barrels = (out.barrels ?? 1) > 1 && out.id;
        go.title = `Where the water leaving ${barrels ? out.through ?? out.name : `through ${out.name}`} goes: down the pipes, and on from where they let it out`;
        go.onclick = async () => {
          go.disabled = true;
          const id = barrels ? await tools.dischargeFrom(out.id!, `${water} discharge`) : await tools.dropAt(out.x, out.y);
          if (turn !== showing) return;
          go.textContent = id ? "Traced" : "No route";
        };
        acts.append(go);
      }
      // and where it would go over the rim, if the drains did not carry it: a what-if, kept as a raindrop that
      // is not let fall back into the water it left
      const rim = got.marks.find(m => m.kind === "rim");
      if (rim) {
        const over = el("button", "", out ? "Rim overflow, what if" : "Trace the overflow");
        over.title = out ? `Where the water would go over the rim at ${n2(rim.level)} ft if ${out.through ?? out.name} did not carry it: a what-if` : `Where the water goes over the rim at ${n2(rim.level)} ft`;
        over.onclick = async () => {
          over.disabled = true;
          const id = await tools.dropAt(rim.x, rim.y, { block: ring, name: `${water} rim overflow${out ? " · what-if" : ""}` });
          if (turn !== showing) return;
          over.textContent = id ? "Traced" : "No route";
        };
        acts.append(over);
      }
      // the analysis and every route traced, taken away together: one undo brings the routes back
      const clear = el("button", "", "Clear water");
      clear.dataset["act"] = "clearwater";
      clear.title = "Close this analysis and take away every raindrop run with it, as one undo";
      clear.onclick = () => {
        const n = tools.clearRuns();
        card.hidden = true;
        tools.say(n ? `${n === 1 ? "One water route" : `${n} water routes`} cleared with the analysis.` : "Analysis closed: no water routes to clear.");
      };
      acts.append(clear);
    };
    acts.append(b);
  };

  /** What was logged down a hole, where the feature's layer has logs and this feature has one. */
  const logFor = async (f: Found): Promise<Hole | null> => {
    const prefix = (JSON.parse(engine.layers()) as Tree).layers.find(l => l.id === f.layer)?.logs;
    return prefix && f.name ? stream.json<Hole>(prefix + f.name) : null;
  };
  /** The laboratory's metals for a feature, where its layer has a table and the feature is in it: the table's own markup. */
  const metalsFor = async (f: Found): Promise<string> => {
    const key = (JSON.parse(engine.layers()) as Tree).layers.find(l => l.id === f.layer)?.metals;
    if (!key || !f.name) return "";
    const t = await stream.json<MetalsTable<HoleMetals | SampleMetals> | SoilTable>(key);
    const r = t?.records[f.name];
    if (!t || !r) return "";
    if (Array.isArray(r)) return soilHtml(f.name, r, t as SoilTable, f.column?.at_ft);
    return "intervals" in r ? holeHtml(f.name, r, t.levels as MetalsTable<HoleMetals>["levels"]) : sampleHtml(f.name, r, t.levels as MetalsTable<SampleMetals>["levels"]);
  };
  /** The model measured at a sounding, where the feature's layer is the rows of a table of them. */
  const modelFor = async (f: Found): Promise<Models | null> => {
    const key = (JSON.parse(engine.layers()) as Tree).layers.find(l => l.id === f.layer)?.model;
    return key ? stream.json<Models>(key) : null;
  };
  /** A boring's log leads its card: the contacts as logged, then the strip. Its tables leave as CSV. */
  const logOn = (h: Hole, acts: HTMLElement, table: HTMLElement, f: Found) => {
    const mine = showing, on = logCard(h, ft => { if (ft === null || mine !== showing) engine.unmark_down(); else engine.mark_down(h.x, h.y, ft); kick(); });
    table.before(on.box);
    on.box.append(table);
    if (!acts.parentNode) on.box.after(acts);
    // the laboratory's columns come when its table does; the log does not wait for them
    const lab = (JSON.parse(engine.layers()) as Tree).layers.find(l => l.id === f.layer)?.metals;
    if (lab) void stream.json<SoilTable | MetalsTable<HoleMetals>>(lab).then(t => { if (mine === showing) { const a = assaysOf(t, h.id); if (a.length) on.put(a); } }, () => { /* the card says so where its results would be */ });
    // opened from a place down the hole's column, it is read there
    if (f.column) on.cursor.go(f.column.at_ft);
    // the strip is the quick look; the sheet is the log at a scale, with every stratum in words
    const prefix = (JSON.parse(engine.layers()) as Tree).layers.find(l => l.id === f.layer)?.logs;
    if (prefix) {
      const sheet = el("button", "", "Log sheet");
      sheet.title = "The log at a scale — one inch to five feet — with every stratum described, and beside its neighbours on one datum";
      sheet.onclick = () => void logsheet.open(f.layer, prefix, h.id);
      acts.append(sheet);
    }
    const b = el("button", "", "Log as CSV");
    b.title = "The strata, the drives, the readings, the lab values, the notes and the water record of this hole, as one table";
    b.onclick = () => {
      const a = el("a");
      a.href = URL.createObjectURL(new Blob([logCsv(h)], { type: "text/csv" }));
      a.download = `${h.id}_log.csv`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    };
    acts.append(b);
    card.classList.add("haslog");
  };

  /** What the cap is where the view was last clicked (`Engine.cap_under`). */
  let capAt: number[] = [];
  /** The layer the open card is about (none: a card that is no feature's). */
  let cardOf = "";
  const capRows = (to: HTMLElement) => { for (const [k, v] of cap.here(capAt)) to.append(el("dt", "", k), el("dd", "", v)); };
  /** The cap at a place of it: its card. `inside`: what that place is within, each a button to its own card. */
  function capHere(at: number[], inside: Found[]): void {
    freshCard();
    cardOf = CAP_LAYER;
    engine.mark_place(at[0]!, at[1]!);
    kick();
    card.append(headOf("Top of the cap", `E ${Math.round(at[0]!).toLocaleString("en-US")}  N ${Math.round(at[1]!).toLocaleString("en-US")}`));
    const dl = el("dl"), acts = el("div", "acts");
    capRows(dl);
    const b = el("button", "", "Design");
    b.title = "The cap design in use: its numbers and its words";
    b.onclick = () => showCap();
    acts.append(b);
    card.append(dl, acts, el("p", "note", cap.line()));
    if (inside.length) {
      const foot = el("footer");
      foot.append(el("span", "", "inside"));
      inside.forEach((o, i) => { const q = el("button", "", o.name || o.label); q.onclick = () => void show(inside, i); foot.append(q); });
      card.append(foot);
    }
  }
  /** The cap design in use: its card. */
  function showCap(): void {
    const turn = freshCard();
    if (engine.marked().some(n => n > 0)) { engine.unmark(); kick(); }
    card.dataset["cap"] = "";
    card.append(headOf("Northwest Pit cap", "Concept"));
    cap.card(card, () => turn === showing && !card.hidden);
  }

  /** A text the page made, handed over as a file. */
  const saveText = (name: string, text: string | Uint8Array, type = "text/csv") => {
    const a = el("a");
    a.href = URL.createObjectURL(new Blob([text as BlobPart], { type }));
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  /** The card's head: what it is, a line under it, and the close. */
  const headOf = (what: string, sub: string) => {
    const head = el("header");
    head.append(el("b", "", what), el("span", "", sub));
    const close = el("button", "close", "×");
    close.onclick = () => { card.hidden = true; };
    head.append(close);
    return head;
  };
  /** A card that is no feature's: the view's mark and any analysis's water go. */
  const freshCard = (): number => {
    const turn = ++showing;
    subject = null;
    forget();
    stageOn(null);
    earth.cardGone();
    cardOf = "";
    card.classList.remove("haslog");
    card.hidden = false;
    card.replaceChildren();
    return turn;
  };

  /** The model against the 2025 borings: its card. */
  async function showCal(c: Cal | string | HTMLElement): Promise<void> {
    freshCard();
    if (engine.marked().some(n => n > 0)) { engine.unmark(); kick(); }
    card.append(headOf("TEM against the borings", "2025 borings · TEM2Go soundings, May 2026"));
    const table = el("dl");
    card.append(table);
    if (c instanceof HTMLElement) { table.append(c); return; }
    if (typeof c === "string") { table.append(el("dt", "", "No answer"), el("dd", "", c)); tools.say(`No calibration: ${c}.`); return; }
    card.dataset["temcal"] = String(c.holes.length);
    const said = el("p", "said", c.said);
    card.insertBefore(said, table);
    for (const [k, v] of c.rows) table.append(el("dt", "", k), el("dd", "", v));
    const holes = el("div", "holes");
    holes.innerHTML = calTable(c);
    table.after(holes);
    const note = el("p", "note", c.note);
    holes.after(note);
    const acts = el("div", "acts");
    const csv = el("button", "", "CSV");
    csv.title = "Boring by boring, the classes pooled and the threshold, as a table";
    csv.onclick = () => saveText(`tem_against_borings_${c.model.method}.csv`, calCsv(c));
    acts.append(csv);
    note.after(acts);
  }

  /** The user's own points that are kept TEM probes, with where each was read. */
  const pins = () => tools.made().map((m, i) => ({ m, i, at: m.kind === "point" ? pinOf(m.rows) : null })).filter(p => p.at !== null) as { m: Made; i: number; at: { depth: number; elev: number | null } }[];
  /** Keep the probe that is open: a point of the user's own carrying the depth it was read at. One edit. */
  const pinProbe = (p: Probe) => {
    const name = nextPinName(tools.made().map(m => m.name));
    const said = JSON.parse(engine.work_open(pinSession(p.x, p.y, name, p.depth_ft, p.ground_ft - p.depth_ft))) as { took?: number; why?: string };
    if (!said.took) { tools.say(`Not pinned: ${said.why ?? "the point could not be kept"}.`); return; }
    tools.touched();
    const made = tools.made();
    const i = made.length - 1;
    tools.say(`Pinned as ${name}.`);
    void show([{ layer: WORK, label: "Measurements", feature: i, name: made[i]!.name, px: 0, inside: false, props: null }]);
  };
  /** Every pin's model down its point, on one chart: its card. */
  async function comparePins(): Promise<void> {
    const turn = freshCard();
    if (engine.marked().some(n => n > 0)) { engine.unmark(); kick(); }
    card.append(headOf("TEM pins", "the model down each pinned point"));
    const table = el("dl");
    card.append(table);
    const all = pins();
    if (all.length < 2) { table.append(el("dt", "", "Pins"), el("dd", "", `${all.length} pinned: two or more are compared`)); return; }
    table.append(el("dt", "", "Reading"), el("dd", "", "…"));
    const asked = await tried(Promise.all(all.map(q => tem.probe(q.m.at[0], q.m.at[1], { depth: q.at.depth }))));
    if (turn !== showing) return;
    table.replaceChildren();
    const read = asked.v;
    if (!read) { table.append(tryAgain("No reading", asked.why, comparePins)); return; }
    const got: PinProfile[] = [];
    read.forEach((p, k) => {
      const q = all[k]!;
      if (typeof p === "string") { table.append(el("dt", "", q.m.name), el("dd", "", p)); return; }
      got.push({ name: q.m.name, ink: PIN_INKS[got.length % PIN_INKS.length]!, depth_ft: p.depth_ft, value: p.value, top_ft: p.profile.top_ft, bot_ft: p.profile.bot_ft, model: p.profile.model, x: p.x, y: p.y, ground_ft: p.ground_ft, near: { id: p.near.id, dist_ft: p.near.dist_ft } });
    });
    card.dataset["pins"] = String(got.length);
    if (!got.length) return;
    const fig = el("figure", "sounding compare");
    fig.innerHTML = compareChart(got, 300, 220);
    card.insertBefore(fig, table);
    for (const g of got) {
      const dt = el("dt");
      const sw = el("i", "sw");
      sw.style.background = g.ink;
      dt.append(sw, g.name);
      table.append(dt, el("dd", "", `${g.value === null ? "—" : `${g.value >= 100 ? g.value.toFixed(0) : g.value >= 10 ? g.value.toFixed(1) : g.value.toFixed(2)} Ω·m`} · ${g.depth_ft.toFixed(g.depth_ft % 1 ? 1 : 0)} ft down · ${g.near.id} ${Math.round(g.near.dist_ft)} ft away`));
    }
    table.after(el("p", "note", "the model as it stands now, each at the depth its pin was read · interpolated · interpreted, planning-level"));
    const acts = el("div", "acts");
    const csv = el("button", "", "CSV");
    csv.title = "Every pin's model down its point, layer by layer, as a table";
    csv.onclick = () => saveText("tem_pins.csv", compareCsv(got));
    acts.append(csv);
    card.append(acts);
  }

  /** What the TEM model says down a point: its card. `at` reads it at a depth of its own (a pin's), not the slice's; `pinned` says it is a pin's already. */
  async function probeAt(x: number, y: number, at?: { depth: number }, pinned?: string): Promise<void> {
    const turn = ++showing;
    subject = null;
    forget();
    stageOn(null);
    card.classList.remove("haslog");
    card.hidden = false;
    // the point that is read is marked on the view
    engine.mark_place(x, y);
    kick();
    card.replaceChildren();
    const head = el("header");
    head.append(el("b", "", pinned ?? "TEM at this point"), el("span", "", `E ${Math.round(x).toLocaleString("en-US")}  N ${Math.round(y).toLocaleString("en-US")}`));
    const close = el("button", "close", "×");
    close.onclick = () => { card.hidden = true; };
    head.append(close);
    const table = el("dl");
    table.append(el("dt", "", "Reading"), el("dd", "", "…"));
    card.append(head, table);
    const asked = await tried(tem.probe(x, y, at)), p = asked.v;
    if (turn !== showing) return;
    table.replaceChildren();
    if (!p) { table.append(tryAgain("No reading", asked.why, () => probeAt(x, y, at, pinned))); return; }
    if (typeof p === "string") { table.append(el("dt", "", "No reading"), el("dd", "", p)); return; }
    const fig = el("figure", "sounding");
    fig.innerHTML = probeChart(p, 300, 190);
    card.insertBefore(fig, table);
    for (const [k, v] of p.rows) table.append(el("dt", "", k), el("dd", "", v));
    const note = el("p", "note", p.note);
    table.after(note);
    // the sounding it is read beside is a click away
    const acts = el("div", "acts");
    const go = el("button", "", p.near.id);
    go.title = "The nearest sounding's own card";
    go.onclick = () => { const l = (JSON.parse(engine.layers()) as Tree).layers.find(q => q.model); if (l) goTo({ layer: l.id, i: p.near.feature, name: p.near.id }, l); };
    acts.append(go);
    // the probe can be kept: a point of the user's own that carries the depth it was read at
    if (!pinned) {
      const keep = el("button", "", "Pin");
      keep.title = "Keep this probe as a point of your own, at this depth: its card reads the model there as it stands";
      keep.disabled = p.value === null;
      keep.onclick = () => pinProbe(p);
      acts.prepend(keep);
    }
    card.insertBefore(acts, table.nextSibling);
  }

  /** The way down to what a card is about, to stand there (walk.ts). */
  const standBtn = (where: () => StandAt): HTMLButtonElement => {
    const b = el("button", "stand", "Stand here");
    b.title = "Down to eye level, beside it";
    b.onclick = () => { document.dispatchEvent(new CustomEvent<StandAt>(STAND, { detail: where() })); };
    return b;
  };
  /** The ground at a place on the view: its card. What a finger held on bare ground asks (a mouse reads the same
   *  at the foot of the view as it moves). `also`: what that place is inside, each a button to its own card. */
  function groundAt(x: number, y: number, also: Found[] = []): boolean {
    const p = engine.pick(x, y);
    if (!p.length) return false;
    const [gx, gy, z, own, slope = NaN, facing = NaN] = p as unknown as [number, number, number, number, number, number];
    ++showing;
    subject = null;
    stageOn(null);
    cutFillOff();
    earth.cardGone();
    card.classList.remove("haslog");
    card.hidden = false;
    engine.mark_place(gx, gy);
    card.replaceChildren();
    const n = (v: number, d = 0) => v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
    const head = el("header");
    head.append(el("b", "", "Ground"), el("span", "", `E ${n(gx)}  N ${n(gy)}`));
    const close = el("button", "close", "×");
    close.onclick = () => { card.hidden = true; };
    head.append(close);
    const table = el("dl");
    const row = (k: string, v: string) => table.append(el("dt", "", k), el("dd", "", v));
    row("Elevation", `${n(z, 1)} ft`);
    if (!isNaN(slope)) {
      row("Slope", `${n(slope, 1)}° · ${n(Math.tan((slope * Math.PI) / 180) * 100)} %`);
      row("Faces", slope < 1 ? "level" : `${["N", "NE", "E", "SE", "S", "SW", "W", "NW"][Math.round(facing / 45) % 8]} ${n(facing)}°`);
    }
    // what every layer of values that is on says there, as the foot of the view says it under a mouse
    for (const v of (JSON.parse(engine.values_at(gx, gy) || "[]") as Reading[])) row(v.label, v.name !== null ? v.name : v.exact ? `${exactly(v.value)} ${v.unit}` : `${v.along <= 0 ? "≤" : v.along >= 1 ? "≥" : "≈"} ${sig2.format(v.value)} ${v.unit}`);
    capAt = Array.from(engine.cap_at(gx, gy));
    if (capAt.length) { capAt = [gx, gy, ...capAt, 0]; if (engine.cap_under(x, y).length) for (const [k, v] of cap.here(capAt)) row(k, v); }
    row("Ground from", own ? "the lidar survey" : "USGS 3DEP");
    const acts = el("div", "acts");
    const keep = el("button", "", "Keep as a point");
    keep.title = "A point of one's own at this place";
    keep.onclick = () => {
      const id = engine.work_add("point", new Float64Array([gx, gy]), "Point");
      if (id) { tools.touched(); tools.onMade(id); }
    };
    acts.append(keep, standBtn(() => ({ x: gx, y: gy })));
    card.append(head, table, acts);
    if (also.length) {
      const foot = el("footer");
      foot.append(el("span", "", "inside"));
      also.forEach((o, i) => { const b = el("button", "", o.name || o.label); b.onclick = () => void show(also, i); foot.append(b); });
      card.append(foot);
    }
    // the card may have opened over the very place: the view moves it into what the card leaves in sight
    const [c, v] = [card.getBoundingClientRect(), canvas.getBoundingClientRect()];
    if (x + v.left >= c.left && x + v.left <= c.right && y + v.top >= c.top && y + v.top <= c.bottom) {
      const to = c.width > v.width * 0.7 ? [x, (c.top - v.top) / 2] : [(c.left - v.left) / 2, y];
      const g = engine.pick(to[0]!, to[1]!), cam = engine.camera();
      if (g.length) engine.fly(cam[0]! + gx - g[0]!, cam[1]! + gy - g[1]!, NaN, NaN, NaN, 0.3);
    }
    kick();
    return true;
  }
  // A finger held still on the view with no tool in hand (touch.ts) asks what is exactly there: something of
  // the user's own, or a point or a line the finger is on, opens its card; anywhere else it is the ground's.
  document.addEventListener(PRESS, e => {
    const { x, y } = (e as CustomEvent<{ x: number; y: number }>).detail;
    const found = under(x, y).filter(f => !standing(f));
    const on = found.findIndex(f => f.layer === WORK);
    if (on >= 0 || found[0]?.px != null) void show(found, Math.max(0, on));
    else if (!groundAt(x, y, found)) tools.say("No ground there.");
  });

  let showing = 0;
  /** `again`: the same card, drawn again because what it is of has changed — the view is left where it is. */
  async function show(found: Found[], which = 0, again = false): Promise<void> {
    const f = found[which];
    const turn = ++showing;
    subject = null;
    // (what is found is found by its place in the list: from here on it is known by its id)
    for (const o of found) if (o.layer === WORK && o.id === undefined) { const m = tools.made()[o.feature]; if (m) o.id = m.id; }
    if (f?.id !== undefined) f.feature = placeOf(f);
    forget();
    // the water of an analysis belongs to the card that asked for it
    stageOn(null);
    cutFillOff();
    earth.cardGone();
    cardOf = f?.layer ?? "";
    if (!f || f.feature < 0) { card.hidden = true; return; }
    card.hidden = false;
    // what the card is about is marked on the view: its own shape, or — for what stands — its place
    const at = standing(f);
    if (at) engine.mark_place(at.x, at.y); else engine.mark_feature(f.layer, f.feature);
    kick();
    // what the card is about stays in sight: where the card is a sheet across the view, the view moves it clear
    if (!again && engine.keep_in_sight(f.layer, f.feature)) kick();
    card.classList.remove("haslog");
    card.replaceChildren();
    const head = el("header");
    const made = f.layer === WORK ? tools.made()[f.feature] : undefined;
    if (!at) subject = { f, sig: made ? sigOf(made, f) : "", pad: null, again: () => void show(found, which, true) };
    head.append(el("b", "", made ? made.name : f.name || f.label), el("span", "", made ? keptWords(made) : f.label));
    const go = el("button", "go", "Zoom to");
    go.onclick = () => {
      // (a tree has no outline to frame: the view goes to where it stands)
      if (f.tree) { engine.fly(f.tree.x, f.tree.y, NaN, NaN, Math.max(120, f.tree.height_ft * 4), NaN); kick(); }
      else if (f.building) { engine.fly(f.building.x, f.building.y, NaN, NaN, Math.max(150, Math.sqrt(f.building.area_ft2) * 4), NaN); kick(); }
      else if (at) { engine.fly(at.x, at.y, NaN, NaN, f.pole || f.wire ? 150 : 110, NaN); kick(); }
      else if (engine.fly_to_layer(f.layer, placeOf(f))) kick();
    };
    const x = el("button", "close", "×");
    x.onclick = () => { card.hidden = true; };
    head.append(go, standBtn(() => (at ? { x: at.x, y: at.y, off: f.building ? Math.sqrt(f.building.area_ft2) * 0.7 + 25 : Math.max(18, (f.tree?.height_ft ?? 0) * 0.9) } : { layer: f.layer, feature: placeOf(f) })), x);
    card.append(head);
    const table = el("dl");
    card.append(table);
    if (found.length > 1) {
      const also = el("footer");
      also.append(el("span", "", "also here"));
      found.forEach((o, i) => {
        // (one that has since been deleted is no longer here)
        if (i === which || placeOf(o) < 0) return;
        const b = el("button", "", o.name || o.label);
        b.onclick = () => void show(found, i);
        also.append(b);
      });
      card.append(also);
    }
    if (f.layer === WORK) {
      const m = tools.made()[f.feature];
      if (!m) { card.hidden = true; return; }
      const mine = rowsOf(m).map(([k, v]) => [el("dt", "", k), el("dd", "", v)] as const);
      table.append(...mine.flat());
      // (a run's pipes are said by the network's own names as soon as those are read)
      if (m.kind === "raindrop" && !pipeNames) void learnPipes().then(() => { if (turn === showing && pipeNames?.size) rowsOf(m).forEach(([, v], i) => { mine[i]![1].textContent = v; }); });
      // a kept TEM probe: what the model says there now, at the depth it was read
      const pin = m.kind === "point" ? pinOf(m.rows) : null;
      if (pin) {
        const now = el("dl", "pin");
        now.append(el("dt", "", "TEM now"), el("dd", "", "…"));
        card.insertBefore(now, table);
        const readPin = (): Promise<void> => tried(tem.probe(m.at[0], m.at[1], { depth: pin.depth })).then(({ v: p, why }) => {
          if (turn !== showing) return;
          now.replaceChildren();
          if (!p) { now.append(tryAgain("TEM now", why, readPin)); return; }
          if (typeof p === "string") { now.append(el("dt", "", "TEM now"), el("dd", "", p)); return; }
          // the slice's row is this pin's own depth here
          for (const [k, v] of p.rows) if (k !== "Down the point") now.append(el("dt", "", k === "At the slice" ? "TEM now" : k), el("dd", "", v));
          card.dataset["pinValue"] = p.value === null ? "" : String(p.value);
        });
        void readPin();
      }
      const chart = m.kind === "distance" ? profileChart(engine, m.id, kick) : null;
      if (chart) card.insertBefore(chart, table);
      // a photograph's card is its picture first
      if (m.kind === "photo") {
        const pic = el("img", "photo");
        pic.alt = m.name;
        pic.src = engine.work_photo(m.id);
        card.insertBefore(pic, table);
      }
      const acts = el("div", "acts");
      const ren = el("button", "", "Rename");
      ren.onclick = () => { const name = prompt("Name", m.name); if (name) tools.rename(m.id, name); };
      const del = el("button", "del", "Delete");
      del.onclick = () => { tools.remove(m.id); card.hidden = true; };
      const ed = el("button", "", "Edit shape");
      ed.onclick = () => { tools.edit(m.id); card.hidden = true; };
      // a raindrop's run is what its trace found: it is not reshaped by hand
      if (m.kind === "raindrop") acts.append(ren, del); else acts.append(ed, ren, del);
      if (pin) {
        const prof = el("button", "", "Profile");
        prof.title = "The model down this point, over what the nearest sounding measured";
        // (the profile is of the pin as much as its card is: it goes with it, and gives way to its card when it is changed)
        prof.onclick = () => { void probeAt(m.at[0], m.at[1], { depth: pin.depth }, m.name); subject = { f, sig: sigOf(m, f), pad: null, again: () => void show([f], 0, true) }; };
        acts.prepend(prof);
        const n = pins().length;
        if (n >= 2) {
          const cmp = el("button", "", `Compare ${n} pins`);
          cmp.title = "Every pin's model down its point, on one chart";
          cmp.onclick = () => void comparePins();
          acts.prepend(cmp);
        }
      }
      // a raindrop: the ground that drains through where it set down, kept as an area
      if (m.kind === "raindrop") {
        const c = el("button", "", "Catchment");
        c.title = "The ground that drains through where this drop set down, as an area of your own";
        c.onclick = () => { c.disabled = true; c.textContent = "Reading…"; void tools.catchmentAt(m.at[0], m.at[1]).then(id => { if (!id) { c.disabled = false; c.textContent = "Catchment"; } }); };
        acts.prepend(c);
      }
      // words are changed as words, a dimension's line is set as a number
      if (m.kind === "text") {
        const w = el("button", "", "Change text");
        w.onclick = () => { const words = prompt("Text", m.rows[0]?.[1] ?? m.name); if (words?.trim()) tools.setText(m.id, words); };
        acts.prepend(w);
      }
      // what can be done to it: moved, copied, turned, mirrored, offset, taken apart, joined
      // (a raindrop's run is what its trace found: a copy or a mirror image of it is a run no water took)
      const can = m.kind === "raindrop" ? [] : m.can ?? [];
      if (can.length) {
        const mod = el("div", "acts modify");
        const WORDS: [string, string, string][] = [
          ["move", "Move", "Move it: a base point, then where it goes"],
          ["copy", "Copy", "A copy of it: a base point, then where the copy goes"],
          ["rotate", "Rotate", "Turn it about a point"],
          ["mirror", "Mirror", "Its mirror image across a line of two points (this one is kept)"],
          ["offset", "Offset", "A copy of it a distance to one side"],
          ["explode", "Explode", "Take it apart into its edges, each a line"],
          ["join", "Join", "Join it with the lines whose ends meet its ends"],
        ];
        for (const [what, label, tip] of WORDS) {
          if (!can.includes(what)) continue;
          const b = el("button", "", label);
          b.title = tip;
          b.dataset["op"] = what;
          b.onclick = () => { card.hidden = true; tools.op(what, m.id); };
          mod.append(b);
        }
        card.append(mod);
      }
      // a fence: its section is across the foot of the view, and what it found is here
      if (m.kind === "fence") {
        const sec = el("button", "", "Section");
        sec.title = "The section along this fence, across the foot of the view";
        sec.onclick = () => void section.open(m.id);
        acts.prepend(sec);
        // (a card drawn again leaves the drawer as it is: open, or put away)
        if (!again) void section.open(m.id);
        const fill = (): Promise<void> => tried(section.rows(m.id)).then(({ v: rows, why }) => {
          if (turn !== showing) return;
          table.querySelector(".failed")?.remove();
          if (!rows) { table.append(tryAgain("No section", why, fill)); return; }
          for (const [k, v, tip] of rows) {
            const dd = el("dd", "", v);
            if (tip) dd.title = tip;
            table.append(el("dt", "", k), dd);
          }
        });
        void fill();
      }
      volumeOf(f, acts, table, turn, again);
      if (m.kind === "area") padOf(f, acts, table, turn, m);
      if (m.kind === "area") standsOf(f, acts);
      if (m.kind === "area") overtopOf(f, acts, table, turn, m);
      if (m.kind === "distance" && m.pts) earth.sections(m.pts, m.id, m.name, m.sections, acts);
      card.insertBefore(acts, table.nextSibling);
      return;
    }
    // a tree: what the lidar's canopy says of it
    if (f.tree) {
      const t = f.tree, ft = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
      const rows: [string, string][] = [
        ["Height", `${ft(t.height_ft)} ft`],
        ["Crown", `${Math.round(t.crown_ft)} ft across`],
        ["Form", t.form.toLowerCase()],
        ["Ground", `${ft(t.ground_ft)} ft`],
        ["Easting", Math.round(t.x).toLocaleString("en-US")],
        ["Northing", Math.round(t.y).toLocaleString("en-US")],
      ];
      for (const [k, v] of rows) table.append(el("dt", "", k), el("dd", "", v));
      table.after(el("p", "note", "from the lidar's canopy · form is the crown's shape, not a species"));
      return;
    }
    // a building: EA's footprint, the lidar's height
    if (f.building) {
      const b = f.building, ft = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
      const rows: [string, string][] = [
        ["Height", `about ${Math.round(b.height_ft)} ft · lidar`],
        ["Footprint", `${Math.round(b.area_ft2).toLocaleString("en-US")} sq ft`],
        ["Ground", `${ft(b.ground_ft)} ft`],
        ["Easting", Math.round(b.x).toLocaleString("en-US")],
        ["Northing", Math.round(b.y).toLocaleString("en-US")],
      ];
      // (a tree over a roof reads as the tree, and a roof the lidar missed as nothing: the eave is drawn within what a building's is)
      if (Math.abs(b.eave_ft - b.height_ft) > 0.05) rows.splice(1, 0, ["Drawn", `${ft(b.eave_ft)} ft to the eave`]);
      for (const [k, v] of rows) table.append(el("dt", "", k), el("dd", "", v));
      table.after(el("p", "note", "footprint from EA's CAD · height is the lidar's canopy inside it · roof shape not surveyed"));
      return;
    }
    // a wire between two poles: EA drew none, and the lidar saw this one
    if (f.wire) {
      const w = f.wire, ft = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
      const rows: [string, string][] = [
        ...(w.ground_ft === null ? [] : [["Over the ground here", `${Math.round(w.elev_ft - w.ground_ft)} ft`] as [string, string]]),
        ["Elevation here", `${ft(w.elev_ft)} ft`],
        ["Pole to pole", `${Math.round(w.span_ft).toLocaleString("en-US")} ft`],
        ["Sag", `${ft(w.sag_ft)} ft`],
        ["Seen over", `${Math.round(w.seen * 100)} % of the span`],
      ];
      for (const [k, v] of rows) table.append(el("dt", "", k), el("dd", "", v));
      const note = el("p", "note", w.band_ft >= 4 ? "seen by the site lidar, January 2024 · not in EA's CAD · the two outer wires of the band it saw; how many hang between is not known" : "seen by the site lidar, January 2024 · not in EA's CAD");
      note.title = `The lidar's tops lie within ${w.off_ft.toFixed(2)} ft (rms) of one sag, in a band about ${Math.round(w.band_ft)} ft wide`;
      table.after(note);
      return;
    }
    // a fence or a power pole: where it is is EA's; how tall a fence is drawn is only what one usually is, and a pole where no lidar says
    if (f.fence || f.pole) {
      const g = (f.fence ?? f.pole)!, ft = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
      const rows: [string, string][] = [
        ["Height", `${f.fence ? ft(g.height_ft) : Math.round(g.height_ft)} ft · ${f.pole?.from ? "lidar" : "typical"}`],
        ["Ground", `${ft(g.ground_ft)} ft`],
        ["Easting", Math.round(g.x).toLocaleString("en-US")],
        ["Northing", Math.round(g.y).toLocaleString("en-US")],
      ];
      if (f.fence) rows.splice(1, 0, ["This line", `${Math.round(f.fence.length_ft).toLocaleString("en-US")} ft`]);
      for (const [k, v] of rows) table.append(el("dt", "", k), el("dd", "", v));
      table.after(el("p", "note", f.fence ? "line from EA's CAD · height, posts and wire typical, not surveyed" : `position from EA's CAD · ${f.pole!.from ? `height from ${f.pole!.from === "site" ? "the site lidar, January 2024" : "the USGS lidar"} · crossarm typical` : "height and crossarm typical, not surveyed"}`));
      return;
    }
    // a hole pointed at down its column: how far down it the pointer is, and what the hole is there
    if (f.column) {
      const c = f.column, what = el("dd", "downhole");
      const sw = el("i");
      sw.style.background = c.colour;
      what.append(sw, c.word);
      table.append(el("dt", "", `At ${c.at_ft.toFixed(c.at_ft < 100 ? 1 : 0)} ft`), what);
      // and, while the columns show a metal, the sample there
      if (f.metal) {
        const dd = el("dd", "downhole"), i = el("i"), twin = readWord(f.metal.duplicate ?? undefined);
        i.style.background = f.metal.colour;
        dd.append(i, metalSaid(f.metal) + (twin ? ` · field duplicate ${wordSaid(twin)}` : ""));
        if (f.metal.sample) dd.title = f.metal.sample;
        table.append(el("dt", "", "Laboratory"), dd);
      }
    }
    const acts = el("div", "acts");
    volumeOf(f, acts, table, turn, again);
    padOf(f, acts, table, turn);
    standsOf(f, acts);
    overtopOf(f, acts, table, turn);
    if (acts.childElementCount) card.insertBefore(acts, table.nextSibling);
    // (each by itself: what came is shown, and what did not is said and can be asked for again)
    const got = await Promise.all([tried(logFor(f)), tried(metalsFor(f)), tried(propsOf(f.props, f.feature)), tried(modelFor(f))] as const);
    if (turn !== showing) return;
    const [log, lab, p, model] = [got[0].v, got[1].v, got[2].v, got[3].v];
    const lost = ["its log", "its laboratory results", "its attributes", "its measured model"].filter((_, i) => got[i]!.why);
    if (lost.length) card.insertBefore(tryAgain(listOf(lost).replace(/^i/, "I") + " did not load", got.find(g => g.why)!.why, () => show(found, which, true)), table);
    // a sounding's card leads with what was measured there: its model, resistivity by depth
    if (model && model.id[f.feature] === f.name) {
      const mark = tem.depthUnder(model.z[f.feature]!);
      const fig = el("figure", "sounding");
      fig.innerHTML = soundingChart(model, f.feature, 300, 190, mark);
      card.insertBefore(fig, table);
      const here = mark === null ? null : soundingAt(model, f.feature, mark, tem.setting().blend);
      if (mark !== null && here !== null) table.append(el("dt", "", "At the slice"), el("dd", "", `${here >= 100 ? here.toFixed(0) : here >= 10 ? here.toFixed(1) : here.toFixed(2)} Ω·m measured here, ${mark.toFixed(0)} ft down`));
    }
    // an area whose own row says nothing of its size (a decision unit is a name and an outline) says it from its
    // outline: what the outline encloses, and how long it is
    if (engine.is_area(f.layer, f.feature) && !Object.keys(p ?? {}).some(k => /area|acre|_ac$|_ft2$|perimeter/i.test(k))) {
      const flat = engine.ring(f.layer, f.feature);
      let a2 = 0, around = 0;
      for (let i = 0, n = flat.length / 2; i < n; i++) {
        const j = (i + 1) % n, [x0, y0, x1, y1] = [flat[i * 2]!, flat[i * 2 + 1]!, flat[j * 2]!, flat[j * 2 + 1]!];
        a2 += x0 * y1 - x1 * y0;
        around += Math.hypot(x1 - x0, y1 - y0);
      }
      const sqft = Math.abs(a2) / 2;
      if (sqft > 0) table.append(el("dt", "", "Area (outline)"), el("dd", "", `${(sqft / 43560).toFixed(3)} ac · ${Math.round(sqft).toLocaleString("en-US")} sq ft`), el("dt", "", "Perimeter"), el("dd", "", feetSaid(around)));
    }
    // the log is the record; the dataset's row, which was made from it, folds away under it
    let rows: HTMLElement[] | null = null;
    if (log) {
      logOn(log, acts, table, f);
      // the report's own table says another native contact at four holes: the logger's remark is the one used, and that is said
      const other = p?.["Native contact, Table 4-1 (ft)"];
      if (typeof other === "number") {
        const dd = [...card.querySelectorAll("dt")].find(t => /^native contact/i.test(t.textContent ?? ""))?.nextElementSibling as HTMLElement | null;
        if (dd) { dd.title = `The logger's own remark on the log. Table 4-1 of the investigation's report says ${other} ft.`; dd.append(el("small", "", ` · Table 4-1 says ${other} ft`)); }
      }
      if (!acts.parentNode) card.insertBefore(acts, table.nextSibling);
      rows = [];
    }
    // what the laboratory found: after the log, before the dataset's row
    if (lab) {
      const dd = el("dd", "metals");
      dd.innerHTML = lab;
      table.append(dd);
    }
    // a well, or a water that was sampled: its water through time and what is in it lead; the dataset's row folds away
    const site = gwater.of(f.layer, f.name);
    if (site && (await gwater.fill(site, table, turn, !f.layer.startsWith("invest/"))) && f.layer.startsWith("invest/")) rows ??= [];
    if (turn !== showing) return;
    // a feature of the cap: what the cap is where it was clicked, and whose it is
    if (f.layer.startsWith(CAP_LAYER)) {
      capRows(table);
      card.append(el("p", "note", cap.line()));
    }
    if (!p) return;
    // a storm conduit can be taken as broken: a raindrop then does not go through it
    if (/^framework\/storm_(cad|inferred)$/.test(f.layer) && typeof p["id"] === "string") {
      const id = p["id"];
      const b = el("button");
      const said = el("dd");
      const paint = () => {
        const broken = tools.water().broken.includes(id);
        b.textContent = broken ? "Take as working" : "Take as broken";
        said.textContent = broken ? "taken as broken: not used" : "taken to work";
      };
      b.onclick = () => { tools.setBroken(id, !tools.water().broken.includes(id)); paint(); };
      paint();
      table.append(el("dt", "", "For a raindrop"), said);
      // how it lies in the ground, and which of that was measured
      const lies = engine.pipe(id);
      if (lies) {
        const q = JSON.parse(lies) as { size_ft: number; size_known: boolean; depth_known: boolean; from_ft: number; to_ft: number; cover_ft: number };
        table.append(el("dt", "", "Invert, in to out"), el("dd", "", `${n2(q.from_ft)} to ${n2(q.to_ft)} ft${q.depth_known ? "" : " · not surveyed"}`));
        if (!q.depth_known || !q.size_known) table.append(el("dt", "", "Drawn in 3D"), el("dd", "", [q.depth_known ? "" : `under ${q.cover_ft} ft of cover, falling all the way`, q.size_known ? "" : `${Math.round(q.size_ft * 12)} in across`].filter(Boolean).join(" · ") + ", assumed"));
      }
      // what it can carry flowing full, or what is not yet surveyed that would say
      const carries = (): Promise<void> => pipes().then(all => {
        const c = all.conduits.find(c => c.id === id);
        if (turn !== showing) return;
        table.querySelector(".failed")?.remove();
        if (!c) return;
        for (const [k, v] of c.rows) table.append(el("dt", "", k), el("dd", c.unknown && k === "Flows full at" ? "pending" : "", v));
        const note = el("p", "note", all.note);
        table.after(note);
      }, (e: unknown) => {
        if (turn !== showing || !passing(e)) return;
        table.querySelector(".failed")?.remove();
        table.append(tryAgain("What it can carry was not worked out", whyOf(e), carries));
      });
      void carries();
      acts.append(b);
      if (!acts.parentNode) card.insertBefore(acts, table.nextSibling);
    }
    const plumbing = /^framework\/storm_/.test(f.layer);
    for (const [k, v] of Object.entries(p)) {
      if (v === null || v === "" || k.startsWith("_") || (Array.isArray(v) && !v.length)) continue;
      // the network's own bookkeeping — which node, which handle, what the builder assumed — is not what a conduit is
      if (plumbing && PLUMBING.has(k)) continue;
      // a unit carried in a key's name is said after the number, not in the label ("length ft" · 16.5 → "length" · 16.5 ft)
      const unit = typeof v === "number" ? UNITS.find(u => u[0].test(k)) : undefined;
      // a latitude or a longitude is read to the sixth place (four inches), not to the second
      const pair = [el("dt", "", (unit ? k.replace(unit[0], "") : k).replace(/_/g, " ")), el("dd", "", typeof v === "number" && /^(lat|lon)/i.test(k) ? v.toFixed(6) : unit ? `${fmt(v)} ${unit[1]}` : fmt(v))];
      rows?.push(...pair);
      table.append(...pair);
    }
    if (rows?.length) {
      const fold = el("dt", "fold");
      const b = el("button");
      const set = (open: boolean) => {
        b.textContent = `${open ? "Hide" : "Show"} the dataset's row · ${rows.length / 2} values`;
        b.setAttribute("aria-expanded", String(open));
        for (const r of rows) r.hidden = !open;
      };
      b.onclick = () => set(b.getAttribute("aria-expanded") !== "true");
      fold.append(b);
      rows[0]!.before(fold);
      set(false);
    }
  }
  // a run that has landed shows what it found
  tools.onMade = id => {
    const made = tools.made();
    const i = made.findIndex(m => m.id === id);
    if (i >= 0) void show([{ layer: WORK, label: "Measurements", feature: i, name: made[i]!.name, px: 0, inside: false, props: null }]);
  };
  addEventListener("keydown", e => { if (e.key === "Escape") card.hidden = true; });
  // a card that goes away takes its mark on the ground with it
  new MutationObserver(() => { if (card.hidden || !card.querySelector(".profile")) { engine.mark(NaN, NaN); kick(); } }).observe(card, { attributes: true, attributeFilter: ["hidden"], childList: true });
  /** Every named place of the site and what the user has made, for a search outside this panel; and going to one. */
  const known = async (): Promise<Known[]> => {
    noPlaces = "";
    await learnPlaces();
    const by = new Map((JSON.parse(engine.layers()) as Tree).layers.map(l => [l.id, l]));
    return [
      ...tools.made().map((m, i) => ({ name: m.name, of: "yours", layer: WORK, i })),
      ...(places ?? []).flatMap(p => { const l = by.get(p.layer); return l ? [{ name: p.name, of: l.label.replace(/\s*\(\d+\)$/, ""), layer: p.layer, i: p.i }] : []; }),
    ];
  };
  /** The project's own thing whose card is open, for a link to it. */
  const opened = (): { layer: string; name: string } | null => (!card.hidden && subject && subject.f.id === undefined && subject.f.name && !subject.f.layer.startsWith("mywork/") ? { layer: subject.f.layer, name: subject.f.name } : null);
  /** Open the card a link asks for, leaving the view where the link has it. */
  const openAsked = async (o: { layer: string; name: string }) => {
    const k = (await known()).find(p => p.layer === o.layer && p.name === o.name), l = layersOf().find(x => x.id === o.layer);
    if (k && l) goTo({ layer: k.layer, i: k.i, name: k.name }, l, true);
  };
  const layersOf = () => (JSON.parse(engine.layers()) as Tree).layers;
  const visit = (k: Known) => { const l = (JSON.parse(engine.layers()) as Tree).layers.find(x => x.id === k.layer); if (l) goTo({ layer: k.layer, i: k.i, name: k.name }, l); };
  const layer = (id: string, on: boolean) => { const l = (JSON.parse(engine.layers()) as Tree).layers.find(x => x.id === id); if (!l) return; engine.set_layer(id, on, l.opacity); kick(); remember(); render(); };
  return { render, follow, table, tem, gwater, report: reportDoc, datasets, contours, presets, trees, underground, cap, showCap, known, visit, layer, opened, openAsked, print: () => printDoc(reportDoc()) };
}
