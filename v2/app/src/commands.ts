// Everything the page can do, by name (palette.ts): each does what its button or its key does.
//
// The short names are the ones the current app's command line and AutoCAD give
// the same thing (js/cmdline.js), so a hand that types DI, O or ZE need not learn others.

import { METAL_NAMES, metalAsked } from "./metals.ts";
import { groupsOf, seatOf, TOPICS, topicOf } from "./topics.ts";
import type { Shell } from "./shell.ts";
import type { Underground } from "./underground.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Command } from "./palette.ts";
import type { Past } from "./past.ts";
import type { Ground, Wear } from "./ground.ts";
import type { Known } from "./layers.ts";
import type { StormDrawer } from "./storm.ts";
import type { Tools } from "./tools.ts";
import type { Views } from "./views.ts";
import type { Walk } from "./walk.ts";
import { OUTS, sendOut } from "./sendout.ts";

type Layer = { id: string; group: string; sub: string | null; label: string; on: boolean; metals: string | null; columns: number | null; classes: { name: string }[] };
type Hooks = {
  engine: Engine; shell: Shell; tools: Tools; views: Views; walk: Walk; ground: Ground; past: Past; storm: StormDrawer; kick(): void;
  link?: (() => Promise<void>) | undefined; lock(): void; keys(): void; locate(): void; photo(): void;
  panel: { crew: { command(): Command }; known(): Promise<Known[]>; whyNoPlaces(): string; visit(k: Known): void; visitFor(k: Known, metal: string): void; showRow(id: string, words?: string[]): void; layer(id: string, on: boolean): void; print(): void; showCap(): void; presets: { sets(): { name: string; says: string; own: boolean }[]; apply(name: string): boolean; back(): boolean; usual(): void }; cap: { any(): boolean }; gwater: { piper(at?: string): Promise<void>; water(name: string): Promise<void> }; datasets: { open(text: string, file: string): void }; contours: { open(): void }; underground: Pick<Underground, "set" | "setting" | "results"> };
};

/** What the open card's buttons are to a hand that knows AutoCAD. */
const CARD: Record<string, [string[], string]> = {
  Offset: [["O"], "parallel copy"], Move: [["M"], ""], Copy: [["CO", "CP"], ""], Rotate: [["RO"], "turn"], Mirror: [["MI"], ""], Explode: [["X"], "take apart"], Join: [["J"], ""],
  Delete: [["E", "DEL", "ERASE"], "remove"], Rename: [["REN"], "name"], "Edit shape": [["PE", "PEDIT"], "vertex grips points"], "Zoom to": [["ZO"], ""],
  Volume: [["VOL"], "cut fill cubic yards base"], Pad: [["PAD", "GRADING"], "graded design balance"], Stands: [["STANDS"], "canopy trees clearing"], Sections: [["XS", "SEC"], "cross-sections stations"],
};
const OPS = ["Offset", "Move", "Copy", "Rotate", "Mirror", "Explode", "Join", "Volume", "Pad", "Sections"];

const press = (sel: string) => document.querySelector<HTMLButtonElement>(sel)?.click();

/** The impoundment's card, and its levels worked out on it. */
export function overtop(panel: Pick<Hooks["panel"], "known" | "visit">): void {
  const card = document.getElementById("card")!;
  void panel.known().then(all => {
    const k = all.find(p => p.name === "Herman Impoundment");
    if (!k) return;
    panel.visit(k);
    const press2 = (tries: number) => { const b = [...card.querySelectorAll<HTMLButtonElement>(".acts button")].find(x => x.textContent === "Overtopping" && !card.hidden); if (b) b.click(); else if (tries) setTimeout(() => press2(tries - 1), 200); };
    setTimeout(() => press2(60), 200);
  });
}

export function commandsOf(h: Hooks): Command[] {
  const out: Command[] = [];
  const tool = (what: string, name: string, short: string[], key: string, words = "", more: Partial<Command> = {}) =>
    out.push({ id: `tool:${what}`, name, short, key, words, of: "Tool", lift: 3, run: () => press(`#tools [data-tool="${what}"]`), ...more });

  // what the open card can do to the thing it is of
  const card = document.getElementById("card")!;
  const has = new Set<string>();
  if (!card.hidden) {
    const of = card.querySelector("header b")?.textContent ?? "";
    for (const b of card.querySelectorAll<HTMLButtonElement>("header .go, .acts button, footer button")) {
      const label = b.textContent?.trim() ?? "";
      if (!label || b.disabled || !b.offsetParent || has.has(label)) continue;
      has.add(label);
      const [short, words] = CARD[label] ?? [[], ""];
      out.push({ id: `card:${label}`, name: label, short, words: `${words} ${of}`, of, lift: 8, run: () => { if (b.isConnected) b.click(); } });
    }
  }
  for (const label of OPS) if (!has.has(label)) {
    const [short, words] = CARD[label]!;
    out.push({ id: `pick:${label}`, name: label, short, words, of: label === "Volume" || label === "Pad" ? "an area's card" : label === "Sections" ? "a line's card" : "on what you have made", run: () => h.tools.say(`${label} is on the card of ${label === "Volume" || label === "Pad" ? "an area" : label === "Sections" ? "a line" : "what you have made"}: pick one first.`, 4200) });
  }

  tool("distance", "Distance", ["DI", "DIST", "L", "PL", "LINE"], "D", "measure length polyline profile");
  tool("area", "Area", ["AA", "AREA", "POLY"], "A", "measure polygon acres volume");
  tool("point", "Point", ["ID", "PO", "SPOT"], "P", "elevation spot marker");
  tool("raindrop", "Raindrop", ["DROP", "FLOW"], "R", "water runs downhill drainage path");
  tool("fence", "Fence", ["FENCE", "GEOSECTION"], "F", "section through borings subsurface fence diagram", { takes: "borings", run: rest => { if (rest) h.tools.fenceThrough(rest); else press('#tools [data-tool="fence"]'); } });
  tool("boundary", "Trace a boundary", ["WAND", "CB", "TOE"], "B", "pile edge contour toe crest smart");
  tool("dimension", "Dimension", ["DIM", "DAL"], "M", "annotate");
  tool("text", "Text", ["DT", "MT", "TEXT"], "T", "label annotate note");
  tool("redline", "Redline", ["INK", "MARKUP", "REVCLOUD"], "", "freehand sketch pencil");
  out.push(h.panel.crew.command());
  out.push({ id: "photo", name: "Photograph", words: "picture camera gps field", of: "Tool", run: h.photo });
  out.push({ id: "undo", name: "Undo", short: ["U"], key: "Ctrl+Z", of: "Edit", run: () => press("#undo") }, { id: "redo", name: "Redo", key: "Ctrl+Y", of: "Edit", run: () => press("#redo") });

  // the analyses
  const an = (id: string, name: string, short: string[], words: string, run: () => void, on?: boolean) => out.push({ id, name, short, words, of: "Analysis", lift: 2, run, ...(on === undefined ? {} : { on }) });
  const layers = (JSON.parse(h.engine.layers()) as { groups: { id: string; label: string }[]; layers: Layer[] });
  an("storm", "Design storm", ["RAIN", "RUNOFF"], "rainfall hydrology peak flow ponds curve number 25-year", () => void h.storm.open());
  an("overtop", "Overtopping — Herman Impoundment", ["OVERTOP", "SPILL"], "freeboard water level stage storage pond how full before it spills", () => overtop(h.panel));
  const see = (id: string, name: string, words: string, what: string) => an(id, name, [], `watch animation play movie ${words}`, () => document.dispatchEvent(new CustomEvent("sbv2:watch", { detail: { what } })));
  see("watch:fill", "Watch — the impoundment fills", "herman overtopping water level rising spill", "fill");
  see("watch:storm", "Watch — a storm over the site", "rain runoff ponds hydrograph", "storm");
  if (h.panel.cap.any()) see("watch:cap", "Watch — the Northwest Pit filled and capped", "lifts construction sequence fill volume nw pit", "cap");
  if (h.panel.cap.any()) an("cap", "Northwest Pit cap — the design", ["CAP"], "nw pit cover fill concept r8 r7 parameters volume", () => h.panel.showCap());
  if (layers.layers.some(l => l.id === "invest/water_table")) {
    an("watertable", "Water table through time", ["GW", "WT"], "groundwater wells levels hydrograph potentiometric surface rounds play", () => h.panel.layer("invest/water_table", true));
    an("lake", "Clear Lake — its level, and the wells beside it", ["LAKE", "USGS"], "clear lake usgs 11450000 gauge stage water level since 1913 shore flows groundwater", () => void h.panel.gwater.water("Clear Lake"));
    an("impoundment", "Herman Impoundment — its level since 2000", ["HI", "STAGE"], "herman impoundment stage gauge logger transducer conductance temperature rain readings add water level", () => void h.panel.gwater.water("Herman Impoundment"));
    an("piper", "Water types — Piper and Stiff", ["PIPER", "STIFF"], "groundwater chemistry major ions diagram wells", () => void h.panel.gwater.piper());
  }
  an("contours", "Contours at an interval", ["CONTOUR"], "custom elevation lines layer", () => h.panel.contours.open());

  // the view
  const view = (id: string, name: string, key: string, words = "", short: string[] = []) => out.push({ id: `view:${id}`, name, key, words: `view ${words}`, short, of: "View", run: () => void h.views.standard(id) });
  out.push({ id: "view:home", name: "Zoom to the whole site", short: ["ZE", "Z", "ZA"], key: "H", words: "extents home view fit", of: "View", lift: 1, run: () => press("#home") });
  view("top", "Top: plan, north up", "1", "2D map straight down", ["PLAN"]);
  view("iso", "Isometric", "6", "3D south-west", ["ISO"]);
  view("n", "Looking north", "2"); view("e", "Looking east", "4"); view("s", "Looking south", "Shift+3"); view("w", "Looking west", "5");
  out.push({ id: "view:tilt", name: "Plan or 3D", key: "3", words: "view tilt", of: "View", run: () => press("#tilt") });
  out.push({ id: "view:round", name: "Fly around", words: "turn orbit view tour", of: "View", on: h.views.turning(), run: () => void h.views.round() });
  out.push({ id: "view:walk", name: h.walk.on() ? "Stop walking" : "Stand on the site and walk", short: ["WALK"], key: "V", words: "view on foot first person eye level street ground stroll drone", of: "View", on: h.walk.on(), lift: 1, run: () => { if (h.walk.on()) h.walk.stop(); else h.walk.start(); } });
  for (const t of h.views.tours.list()) out.push({ id: `tour:${t.name}`, name: t.name, words: "tour play fly presentation views", of: "Tour", run: () => void h.views.tours.play(t.name) });
  out.push({ id: "view:film", name: h.views.tours.active() ? "Save the tour as a video" : "Save the view turning once as a video", words: "record film movie mp4 webm video export tour", of: "View", run: () => void h.views.tours.record() });
  out.push({ id: "view:locate", name: "Where I am", words: "position gps location device field", of: "View", run: h.locate });
  if (h.link) out.push({ id: "view:link", name: "Copy a link to this view", words: "share send url address", of: "View", run: () => void h.link!() });
  for (const v of h.views.list()) out.push({ id: `saved:${v.name}`, name: v.name, words: "saved view", of: "Saved view", run: () => void h.views.go(v.name) });

  // what the ground wears
  const g = h.ground.said();
  const WEARS: [Wear, string, string][] = [["photo", "Photograph", "orthophoto aerial imagery satellite"], ["relief", "Relief", "hillshade lidar shaded"], ["slope", "Slope", "steepness grade degrees"], ["aspect", "Facing", "aspect direction"], ["elevation", "Elevation", "height tint hypsometric"]];
  for (const [w, name, words] of WEARS) out.push({ id: `wear:${w}`, name: `Ground: ${name.toLowerCase()}`, words, of: "Ground", on: g.wear === w, run: () => h.ground.set(w, h.ground.said().contours) });
  out.push({ id: "wear:contours", name: "Contours on the ground", key: "C", words: "elevation lines", of: "Ground", on: g.contours, run: () => { const s = h.ground.said(); h.ground.set(s.wear, !s.contours); } });

  if (h.past.any()) {
    out.push({ id: "past", name: "The site through time", short: ["TIME", "YEARS", "HISTORY"], key: "Y", words: "earlier historic aerial photographs 1958 past years naip compare swipe", of: "Ground", lift: 1, on: h.past.isOpen(), run: () => h.past.toggle() });
    out.push({ id: "past:compare", name: "Compare two photographs", short: ["SWIPE"], words: "past years split line then and now before after", of: "Ground", run: () => void h.past.open().then(ok => { if (ok) h.past.compare(true); }) });
  }
  // what is in the ground: what the holes' columns show, and the ground seen through
  const u = h.panel.underground.setting();
  for (const [sym, name] of [["", "as logged"], ...["Hg", "As", "Sb", "Tl", "Pb"].map(k => [k, METAL_NAMES[k]!])] as [string, string][]) out.push({ id: `under:${sym || "logged"}`, name: `Underground: ${name}`, words: "holes borings pits columns soil metals laboratory depth", of: "Underground", on: u.metal === sym, run: () => h.panel.underground.set({ metal: sym }) });
  out.push({ id: "under:see", name: "See through the ground", words: "underground x-ray transparent holes waste", of: "Underground", on: u.see, run: () => h.panel.underground.set({ see: !u.see }) });
  out.push({ id: "under:results", name: "Soil results by depth, as a table", words: "metals laboratory samples csv export borings pits", of: "Underground", run: () => void h.panel.underground.results() });

  // files
  const file = (id: string, name: string, words: string, run: () => void, short: string[] = []) => out.push({ id: `file:${id}`, name, words, short, of: "File", run });
  file("save", "Save what is here as a file", "session keep backup", () => h.tools.saveFile(), ["SAVE", "QSAVE"]);
  const choose = (accept: string, then: (text: string, name: string) => void) => () => {
    const pick = document.createElement("input");
    pick.type = "file";
    pick.accept = accept;
    pick.onchange = () => { const f = pick.files?.[0]; if (f) void f.text().then(t => then(t, f.name)); };
    pick.click();
  };
  file("open", "Open a file", "session dxf csv import load bring in", choose(".json,.dxf,.csv,application/json,text/csv", (t, name) => h.tools.open(t, name)), ["OPEN", "IMPORT"]);
  file("table", "Bring in a table as a layer", "csv dataset points import coordinates", choose(".csv,.txt,text/csv", (t, name) => h.panel.datasets.open(t, name)));
  file("report", "Report", "print pdf sheet", () => h.panel.print(), ["RPT", "PLOT", "PRINT"]);
  for (const [what, label, , , tip] of OUTS) file(`out-${what}`, `Export ${label}`, `${tip} save out`, () => void sendOut(h.engine, h.kick, h.tools.say, what).then(did => { if (!did) h.tools.say("Nothing has been made yet to export."); }));

  // the app
  const app = (id: string, name: string, words: string, run: () => void, key = "", short: string[] = []) => out.push({ id: `app:${id}`, name, words, short, of: "App", run, ...(key ? { key } : {}) });
  app("layers", "Layers", "panel legend", () => press("#layersBtn"), "L", ["LA"]);
  app("keys", "Keys, gestures and settings", "help shortcuts offline idle lock", h.keys, "?", ["HELP"]);
  app("lock", "Lock", "password sign out", h.lock, "", ["LOCK"]);

  // sets of layers
  for (const s of h.panel.presets.sets()) out.push({ id: `set:${s.name}`, name: s.name, words: `preset layers show ${s.says}`, of: s.own ? "Your preset" : "Preset", lift: 1, run: () => { h.panel.presets.apply(s.name); } });
  out.push({ id: "set:usual", name: "Back to the usual layers", words: "preset reset default layers", of: "Preset", run: () => h.panel.presets.usual() });

  // the headers
  for (const t of TOPICS) out.push({ id: `head:${t.id}`, name: t.label, words: `open panel ${t.says} ${t.id === "history" ? "historical photographs aerial old compare" : ""}`, of: "Header", lift: 2, run: () => h.shell.go(t.id) });

  // every layer, switched here; switched on, it is brought into sight in its panel
  for (const l of layers.layers) {
    if (l.id.startsWith("mywork/")) continue;
    const at = seatOf(l), group = groupsOf(at.topic).find(g => g.id === at.group)?.label ?? "";
    out.push({ id: `layer:${l.id}`, name: at.name, words: `layer ${at.words} ${at.says} ${l.label} ${l.sub ?? ""} ${group}`, of: `${topicOf(at.topic).label} · ${group}`, on: l.on, lift: 1, run: () => {
      h.panel.layer(l.id, !l.on);
      if (!l.on && innerWidth > 700) h.panel.showRow(l.id);
      h.tools.say(`${at.name} ${l.on ? "off" : "on"}`, 1600);
    } });
  }
  return out;
}

/** Everything named, as rows to go to; and when the names did not come, a row that says so. */
export function placesOf(known: Known[], h: Pick<Hooks, "panel">): Command[] {
  const why = h.panel.whyNoPlaces();
  return [
    ...(why ? [{ id: "pick:noplaces", name: "The places did not load", words: "place boring well lot", of: why, lift: 9, run: () => {} } as Command] : []),
    ...known.map(k => ({ id: `place:${k.layer}|${k.i}`, name: k.name, of: k.of, words: k.of, run: () => h.panel.visit(k) })),
  ];
}

/** What a rule finds and a name would not: a hole and a metal ("SB-24 mercury": the hole, its column showing that metal),
 *  and a class of a drawing's layer by EA's own name for it ("V-STRM"). `known`: the places, once they are here. */
export function moreOf(h: Pick<Hooks, "engine" | "panel">, known: () => Known[]): (typed: string) => Command[] {
  return typed => {
    const words = typed.toLowerCase().split(/\s+/).filter(Boolean), out: Command[] = [];
    const list = (JSON.parse(h.engine.layers()) as { layers: Layer[] }).layers;
    const ask = metalAsked(words);
    if (ask) {
      const tested = new Set(list.filter(l => l.metals && l.columns !== null).map(l => l.id)), whole = ask.rest.join(" ");
      const hits = known().filter(k => tested.has(k.layer) && ask.rest.every(w => k.name.toLowerCase().includes(w)))
        .sort((a, b) => Number(b.name.toLowerCase().startsWith(whole)) - Number(a.name.toLowerCase().startsWith(whole)) || a.name.length - b.name.length || a.name.localeCompare(b.name, "en", { numeric: true }));
      for (const k of hits.slice(0, 5)) out.push({ id: `pick:metal:${k.name}`, name: `${k.name} · ${METAL_NAMES[ask.metal]} by depth`, of: k.of, run: () => h.panel.visitFor(k, ask.metal) });
    }
    if (typed.trim().length >= 3) for (const l of list) for (const c of l.classes ?? []) {
      if (out.length > 7) break;
      if (c.name && /[A-Z]-[A-Z]/.test(c.name) && words.every(w => c.name.toLowerCase().includes(w))) out.push({ id: `pick:class:${c.name}`, name: c.name, of: `in ${seatOf(l).name}`, run: () => h.panel.showRow(l.id, words) });
    }
    return out;
  };
}

/** What the box offers before anything has been done with it. */
export const START = ["layer:invest/water_table", "past:compare", "layer:invest/tem_slice", "under:Hg", "overtop", "storm", "view:walk", "tool:distance", "tool:fence", "file:open", "app:keys"];
