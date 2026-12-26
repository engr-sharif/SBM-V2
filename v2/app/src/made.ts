// What has been made, as a list to manage.
//
// The list under "Measurements" is where a person lives while they work, so
// it is a small tree and not a table: folders first, by name, each with what
// is in it; then what is loose. A row is a feature — its kind as a small
// picture in the colour it is drawn in, its name, what it measures — and how
// it is KEPT, which is the engine's: a colour of its own, hidden, locked, the
// folder it is in. Every change here is one edit of the work store (one step
// of undo, in the session) made through the engine; nothing is kept here but
// what is being looked at: which rows are chosen, which folders are shut.
//
// A row's eye and lock are quiet until the pointer is on the row, and are
// always there when they say something (hidden, locked). A row chosen (click;
// Ctrl or Shift for several; a long press on a touch screen) brings a bar
// under the list that acts on all of them. Kinds are put away and brought
// back above the list, as a layer's classes are anywhere else in the panel:
// that is the view's, like a layer's switch, and not an edit.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Tools, Made } from "./tools.ts";
import { type Class, colourOf, tinted, remember as keepClasses } from "./classes.ts";

/** The layer that holds what the user has made (the engine's own). */
const WORK = "mywork/features";
const STORE = "sbv2.made.v1";

/** A feature's own colour is one of these: few, far apart, and each light enough to read over the
 *  orthophoto's greens and browns with the dark edge every line is drawn with. */
export const PALETTE: readonly [string, string][] = [["#FF5A4F", "Red"], ["#FF9F43", "Orange"], ["#B8F04A", "Lime"], ["#3FE0D0", "Teal"], ["#4DA3FF", "Blue"], ["#B58CFF", "Violet"], ["#FF6BD6", "Pink"], ["#FFFFFF", "White"]];

/** What a row of the tree is: a folder, or a feature (with its place in the store, which is its feature number on the view). */
export type Row =
  | { key: string; folder: string; ids: number[]; open: boolean; hidden: boolean; locked: boolean }
  | { key: string; made: Made; i: number; inside: boolean };

/** Names as a person sorts them: Lot 2 before Lot 10, and without regard to case (the store's own order of folders). */
export const byName = (a: string, b: string): number => a.localeCompare(b, "en", { numeric: true, sensitivity: "base" }) || (a < b ? -1 : a > b ? 1 : 0);

/** The rows as they are listed: the folders by name — each followed by what is in it, unless it is shut — then
 *  what is loose, in the order it was made. `empty` are folders made here that nothing is in yet. */
export function rowsOf(made: Made[], shut: ReadonlySet<string>, empty: readonly string[] = []): Row[] {
  const names = [...new Set([...made.flatMap(m => (m.folder ? [m.folder] : [])), ...empty])].sort(byName);
  const out: Row[] = [];
  for (const folder of names) {
    const inside = made.map((m, i) => ({ m, i })).filter(x => x.m.folder === folder);
    const open = !shut.has(folder);
    out.push({ key: `f:${folder}`, folder, ids: inside.map(x => x.m.id), open, hidden: inside.length > 0 && inside.every(x => x.m.hidden), locked: inside.length > 0 && inside.every(x => x.m.locked) });
    if (open) for (const x of inside) out.push({ key: `m:${x.m.id}`, made: x.m, i: x.i, inside: true });
  }
  made.forEach((m, i) => { if (!m.folder) out.push({ key: `m:${m.id}`, made: m, i, inside: false }); });
  return out;
}

/** What a row says a feature measures: what is written beside it on the view, less its own name (a fence, a
 *  run and words are written there with their names, and the row has the name already). A point says nothing. */
export function valueOf(m: Pick<Made, "name" | "text" | "kind">): string {
  if (m.kind === "point" || m.kind === "photo" || m.text === m.name) return "";
  return m.text.startsWith(`${m.name} · `) ? m.text.slice(m.name.length + 3) : m.text;
}

/** The keys from one row to another, both of them and everything between, in the order listed. */
export function between(keys: readonly string[], a: string, b: string): string[] {
  const [i, j] = [keys.indexOf(a), keys.indexOf(b)];
  if (i < 0 || j < 0) return j >= 0 ? [b] : [];
  return keys.slice(Math.min(i, j), Math.max(i, j) + 1);
}

/** The name a new folder gets: "Folder 3" after the highest there is. */
export function nextFolder(names: readonly string[]): string {
  const n = names.reduce((m, f) => { const k = /^Folder (\d+)$/.exec(f); return k ? Math.max(m, Number(k[1])) : m; }, 0);
  return `Folder ${n + 1}`;
}

/** The features a set of rows stands for: a feature row is itself, a folder row everything in it. */
export function idsOf(rows: readonly Row[], keys: readonly string[]): number[] {
  const out = new Set<number>();
  for (const r of rows) {
    if (!keys.includes(r.key)) continue;
    if ("made" in r) out.add(r.made.id); else r.ids.forEach(id => out.add(id));
  }
  return [...out];
}

/** How a feature is kept, in words for the head of its card: "area · locked · hidden · in Borrow study". */
export function keptWords(m: Pick<Made, "kind" | "hidden" | "locked" | "folder">): string {
  return [m.kind, m.locked ? "locked" : "", m.hidden ? "hidden" : "", m.folder ? `in ${m.folder}` : ""].filter(Boolean).join(" · ");
}

const ICON = (d: string, extra = "") => `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"${extra}>${d}</svg>`;
const EYE = ICON(`<path d="M1.5 8s2.4-4.4 6.5-4.4S14.5 8 14.5 8s-2.4 4.4-6.5 4.4S1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="1.9"/>`);
const EYE_OFF = ICON(`<path d="M3.2 5.6C2.1 6.7 1.5 8 1.5 8s2.4 4.4 6.5 4.4c.9 0 1.7-.2 2.4-.5M6.3 3.8c.5-.1 1.1-.2 1.7-.2 4.1 0 6.5 4.4 6.5 4.4s-.6 1.2-1.8 2.3M2.5 2.5l11 11"/>`);
const LOCK = ICON(`<rect x="3.5" y="7.2" width="9" height="6.3" rx="1.5"/><path d="M5.5 7.2V5.3a2.5 2.5 0 0 1 5 0v1.9"/>`);
const UNLOCK = ICON(`<rect x="3.5" y="7.2" width="9" height="6.3" rx="1.5"/><path d="M5.5 7.2V5.3a2.5 2.5 0 0 1 4.7-1.2"/>`);
const FOLDER = ICON(`<path d="M1.6 4.6a1 1 0 0 1 1-1h3l1.4 1.5h6.4a1 1 0 0 1 1 1v5.8a1 1 0 0 1-1 1H2.6a1 1 0 0 1-1-1Z"/>`);
const TRASH = ICON(`<path d="M2.8 4.5h10.4M6.4 4.5V3h3.2v1.5M4.3 4.5l.6 8.5h6.2l.6-8.5"/>`);

/** A kind as a small picture, in the colour it is drawn in: by its place among the layer's classes
 *  (a distance, an area, a point, a raindrop's run, a fence, a dimension, words, a redline, a photograph). */
export function glyph(cls: number, colour: string): string {
  const s = `fill="none" stroke="${colour}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"`;
  const body = [
    `<path d="M2.8 12.2 13.2 3.8" ${s}/>`,
    `<path d="M3 4.6 12.6 3l.9 8.6L4.4 13Z" fill="${colour}" fill-opacity="0.28" stroke="${colour}" stroke-width="1.5" stroke-linejoin="round"/>`,
    `<circle cx="8" cy="8" r="3.3" fill="${colour}" stroke="#10161a" stroke-width="1"/>`,
    `<path d="M8 2.4c2.3 3 3.6 4.9 3.6 6.9a3.6 3.6 0 0 1-7.2 0c0-2 1.3-3.9 3.6-6.9Z" fill="${colour}" fill-opacity="0.85" stroke="none"/>`,
    `<path d="M2 8h12" ${s} stroke-dasharray="3.2 2.2"/>`,
    `<path d="M3 4.5v7M13 4.5v7M3 8h10" ${s} stroke-width="1.4"/>`,
    `<path d="M4 4h8M8 4v8.4" ${s}/>`,
    `<path d="M2 10.5c1.8-6.5 3 3.5 5-1.5s3 3 7-3.5" ${s}/>`,
    `<rect x="2.5" y="4.4" width="11" height="8.2" rx="1.6" ${s} stroke-width="1.4"/><circle cx="8" cy="8.5" r="2" ${s} stroke-width="1.4"/>`,
  ][cls] ?? `<circle cx="8" cy="8" r="3" fill="${colour}"/>`;
  return `<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">${body}</svg>`;
}

/** The layer's row as the panel has it: what the kinds are, which are put away, and the colours they were given. */
type Layer = { label: string; classes: Class[]; away: number[]; tints: [number, string][] };
type Hooks = {
  /** Go to a feature (its place in the store) and open its card. */
  open(i: number): void;
  /** Put the card away: what it was about has gone, or is no longer where it was in the list. */
  shut(): void;
};
export type MadeList = {
  /** The list as it now is, to put under the layer's row: the same element every time. */
  render(layer: Layer): HTMLElement;
};

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};
/** A button that is a small picture: what it does is its title and its name. */
const icon = (cls: string, svg: string, title: string): HTMLButtonElement => {
  const b = el("button", cls);
  b.type = "button";
  b.innerHTML = svg;
  b.title = title;
  b.setAttribute("aria-label", title);
  return b;
};

export function attachMade(engine: Engine, tools: Tools, kick: () => void, hooks: Hooks): MadeList {
  const root = el("div", "madebox");
  let layer: Layer = { label: "Measurements", classes: [], away: [], tints: [] };
  /** The features chosen (their ids); the row the keyboard is on, and the one a Shift-click runs from. */
  let chosen = new Set<number>();
  let cursor: string | null = null, anchor: string | null = null;
  /** The folders that are shut (kept between visits), and those made here that nothing is in yet. */
  const shut = new Set<string>();
  let empty: string[] = [];
  /** The row whose name is being typed, and what has been typed; the strip that is open under a row or under the bar. */
  let naming: { key: string; value: string; fresh?: boolean } | null = null;
  let strip: { key: string; what: "colour" | "folder" } | null = null;
  /** Clear all has been pressed once and is being asked about. */
  let asking = false;
  /** The keyboard is in the list (it comes back to it when the panel is drawn again). */
  let focused = false;
  /** The rows as last drawn, and the list itself. */
  let rows: Row[] = [];
  let list: HTMLUListElement | null = null;
  /** When a long press last chose a row (the click that ends the press is not another choice). */
  let longAt = -1e9;
  /** A screen that is touched: a row is not dragged there (a long press chooses it), and the bar's folder button moves it. */
  const touched = matchMedia("(pointer: coarse)");

  try { for (const f of (JSON.parse(localStorage.getItem(STORE) ?? "{}") as { shut?: unknown }).shut as string[] ?? []) if (typeof f === "string") shut.add(f); } catch { /* nothing kept: every folder is open */ }
  const keepShut = () => { try { localStorage.setItem(STORE, JSON.stringify({ shut: [...shut] })); } catch { /* not kept */ } };

  const ids = (list: Iterable<number>) => new Float64Array([...list]);
  /** An edit was made (or was not: `n` is how many features it changed): the work is saved and everything follows. */
  const did = (n: number): number => { if (n) tools.touched(); else draw(); return n; };
  const madeNow = () => tools.made();
  /** The colour a kind is drawn in, and the colour a feature is: its own, or its kind's. */
  const kindColour = (cls: number): string => colourOf(tinted(layer.classes[cls] ?? { name: "" }, layer.tints.find(t => t[0] === cls)?.[1]));
  const colourNow = (m: Made): string => m.colour ?? kindColour(m.class);

  // ---- what is done to features

  const hide = (which: number[], on: boolean) => did(engine.work_set_hidden(ids(which), on));
  const lock = (which: number[], on: boolean) => did(engine.work_set_locked(ids(which), on));
  const colour = (which: number[], hex: string) => { strip = null; did(engine.work_set_colour(ids(which), hex)); };
  const moveTo = (which: number[], folder: string): number => {
    strip = null;
    const n = engine.work_set_folder(ids(which), folder);
    if (n) { empty = empty.filter(f => f !== folder); shut.delete(folder); keepShut(); }
    return did(n);
  };
  /** Delete features: the locked stay, and are named. */
  const remove = (which: number[]) => {
    const made = madeNow().filter(m => which.includes(m.id));
    if (!made.length) return;
    const locked = made.filter(m => m.locked);
    const free = made.filter(m => !m.locked).map(m => m.id);
    const n = free.length === 1 ? Number(engine.work_remove(free[0]!)) : free.length ? engine.work_remove_many(ids(free), "features") : 0;
    const kept = locked.length === 1 ? `${locked[0]!.name} is locked: unlock it to delete it.` : locked.length ? `${locked.length} are locked: unlock them to delete them.` : "";
    if (kept) tools.say(n ? `${n} deleted · ${kept}` : kept, 4500);
    if (n) { hooks.shut(); chosen = new Set(locked.map(m => m.id)); }
    did(n);
  };
  const rename = (key: string, name: string) => {
    naming = null;
    const to = name.trim(), r = rows.find(x => x.key === key);
    if (!r || !to) { draw(); return; }
    if ("made" in r) { if (to !== r.made.name) tools.rename(r.made.id, to); else draw(); return; }
    if (to === r.folder) { draw(); return; }
    // a folder nothing is in yet is only here; one with something in it is the store's
    if (empty.includes(r.folder)) { empty = empty.map(f => (f === r.folder ? to : f)); cursor = `f:${to}`; draw(); return; }
    const was = shut.delete(r.folder);
    if (was) shut.add(to);
    keepShut();
    cursor = `f:${to}`;
    did(engine.work_folder(r.folder, "rename", to));
  };
  /** The name a folder made now would have. */
  const newFolder = (): string => nextFolder([...madeNow().flatMap(m => (m.folder ? [m.folder] : [])), ...empty]);

  // ---- the kinds, put away and brought back (the view's, as a layer's classes are)

  const setKind = (cls: number, on: boolean) => {
    engine.set_class(WORK, cls, on, layer.tints.find(t => t[0] === cls)?.[1] ?? "");
    const now = (JSON.parse(engine.layers()) as { layers: (Layer & { id: string })[] }).layers.find(l => l.id === WORK);
    if (now) { layer = now; keepClasses(now); }
    kick();
    draw();
  };

  // ---- choosing

  const choose = (r: Row, e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) => {
    const keys = rows.map(x => x.key);
    if (e.shiftKey && anchor && keys.includes(anchor)) chosen = new Set(idsOf(rows, between(keys, anchor, r.key)));
    else if (e.ctrlKey || e.metaKey) {
      const mine = idsOf(rows, [r.key]);
      const all = mine.length > 0 && mine.every(id => chosen.has(id));
      for (const id of mine) if (all) chosen.delete(id); else chosen.add(id);
      anchor = r.key;
    } else { chosen = new Set(idsOf(rows, [r.key])); anchor = r.key; }
    cursor = r.key;
  };

  // ---- drawing

  /** The colours to choose from; `now` is the one they have (null: their kind's; undefined: not all the same),
   *  and `kind` the colour their kind is drawn in, when it is one colour. */
  const palette = (which: number[], now: string | null | undefined, kind?: string): HTMLElement => {
    const box = el("div", "mstrip pal");
    box.setAttribute("role", "group");
    box.setAttribute("aria-label", "Colour");
    const own = el("button", "asdrawn");
    own.type = "button";
    if (kind) { const d = el("i", "chip"); d.style.setProperty("--c", kind); own.append(d); }
    own.append("as drawn");
    own.title = "The colour its kind is drawn in";
    own.setAttribute("aria-pressed", String(now === null));
    own.onclick = () => colour(which, "");
    box.append(own);
    for (const [hex, name] of PALETTE) {
      const b = el("button", "chip");
      b.type = "button";
      b.style.setProperty("--c", hex);
      b.title = name;
      b.setAttribute("aria-label", name);
      b.dataset["colour"] = hex;
      b.setAttribute("aria-pressed", String(now?.toUpperCase() === hex));
      b.onclick = () => colour(which, hex);
      box.append(b);
    }
    return box;
  };
  const folders = (which: number[], made: Made[]): HTMLElement => {
    const box = el("div", "mstrip fold");
    box.setAttribute("role", "group");
    box.setAttribute("aria-label", "Move to a folder");
    const mine = made.filter(m => which.includes(m.id));
    const names = [...new Set([...made.flatMap(m => (m.folder ? [m.folder] : [])), ...empty])].sort(byName);
    for (const f of names) {
      const b = el("button", "", f);
      b.type = "button";
      b.disabled = mine.every(m => m.folder === f);
      b.onclick = () => moveTo(which, f);
      box.append(b);
    }
    const fresh = el("button", "new", "New folder");
    fresh.type = "button";
    fresh.onclick = () => {
      const name = newFolder();
      // the folder is made with them in it, and its name is ready to be typed over
      if (moveTo(which, name)) { cursor = `f:${name}`; naming = { key: `f:${name}`, value: name, fresh: true }; draw(); }
    };
    box.append(fresh);
    if (mine.some(m => m.folder)) {
      const out = el("button", "none", "No folder");
      out.type = "button";
      out.onclick = () => {
        strip = null;
        // every feature of one folder, and nothing else: the folder is taken away, said as that
        const from = mine[0]!.folder, whole = from && mine.every(m => m.folder === from) && made.filter(m => m.folder === from).length === mine.length;
        did(whole ? engine.work_folder(from, "ungroup", "") : engine.work_set_folder(ids(which), ""));
      };
      box.append(out);
    }
    return box;
  };

  /** The field a name is typed in, in place of the name. */
  const nameField = (key: string): HTMLInputElement => {
    const inp = el("input", "rn");
    inp.type = "text";
    inp.value = naming!.value;
    inp.spellcheck = false;
    inp.setAttribute("aria-label", "Name");
    inp.oninput = () => { if (naming) naming.value = inp.value; };
    inp.onkeydown = e => {
      if (e.key === "Enter") { e.preventDefault(); rename(key, inp.value); list?.focus({ preventScroll: true }); }
      else if (e.key === "Escape") { e.preventDefault(); naming = null; draw(); list?.focus({ preventScroll: true }); }
      e.stopPropagation();
    };
    // (a name left by clicking elsewhere is kept, as a name typed into a file's row is)
    inp.onblur = () => { if (naming?.key === key && inp.isConnected) rename(key, inp.value); };
    inp.onclick = e => e.stopPropagation();
    inp.ondblclick = e => e.stopPropagation();
    return inp;
  };

  /** Where a drag would put what is dragged: the folder of the row under it ("" for a loose one). */
  let dropOn: string | null = null;
  const dragged = (e: DragEvent): number[] => (e.dataTransfer?.getData("text/x-sbmm-made") ?? "").split(",").map(Number).filter(n => Number.isFinite(n) && n > 0);
  const markDrop = (folder: string | null) => {
    if (dropOn === folder) return;
    dropOn = folder;
    for (const li of list?.children ?? []) (li as HTMLElement).classList.toggle("drop", folder !== null && ((li as HTMLElement).dataset["folder"] ?? "") === folder && folder !== "");
    list?.classList.toggle("dropout", folder === "");
  };
  const droppable = (li: HTMLElement, folder: string) => {
    li.ondragover = e => { if (!e.dataTransfer?.types.includes("text/x-sbmm-made")) return; e.preventDefault(); e.stopPropagation(); e.dataTransfer.dropEffect = "move"; markDrop(folder); };
    li.ondrop = e => {
      const which = dragged(e);
      if (!which.length) return;
      e.preventDefault(); e.stopPropagation();
      markDrop(null);
      moveTo(which, folder);
    };
  };

  function draw(): void {
    const made = madeNow();
    // what has gone is not chosen, and a folder with something in it is the store's
    const here = new Set(made.map(m => m.id));
    chosen = new Set([...chosen].filter(id => here.has(id)));
    empty = empty.filter(f => !made.some(m => m.folder === f));
    rows = rowsOf(made, shut, empty);
    if (cursor && !rows.some(r => r.key === cursor)) cursor = null;
    if (naming && !rows.some(r => r.key === naming!.key)) naming = null;
    if (strip && strip.key !== "bar" && !rows.some(r => r.key === strip!.key)) strip = null;
    if (strip?.key === "bar" && !chosen.size) strip = null;
    if (!made.length) asking = false;
    const parts: HTMLElement[] = [];

    // the kinds there are, each a switch: shown, or put away
    const kinds = [...new Set(made.map(m => m.class))].sort((a, b) => a - b);
    if (kinds.length > 1 || kinds.some(k => layer.away.includes(k))) {
      const key = el("div", "kinds");
      key.setAttribute("role", "group");
      key.setAttribute("aria-label", "Kinds on the view");
      for (const k of kinds) {
        const c = layer.classes[k], off = layer.away.includes(k), n = made.filter(m => m.class === k).length;
        const b = el("button");
        b.type = "button";
        const name = c?.name || "kind";
        // (its picture is the one its rows have; its name is said when it is pointed at)
        b.innerHTML = glyph(k, kindColour(k));
        b.append(el("em", "", String(n)));
        b.setAttribute("aria-pressed", String(!off));
        b.dataset["kind"] = name;
        b.title = `${name} · ${n} · ${off ? "off the view" : "on the view"}`;
        b.setAttribute("aria-label", `${name}, ${n}, ${off ? "off the view" : "on the view"}`);
        b.onclick = () => setKind(k, off);
        key.append(b);
      }
      parts.push(key);
    }

    const ul = el("ul", "made tree");
    ul.tabIndex = 0;
    ul.setAttribute("role", "tree");
    ul.setAttribute("aria-label", "What has been made");
    ul.setAttribute("aria-multiselectable", "true");
    for (const r of rows) {
      const li = el("li");
      li.setAttribute("role", "treeitem");
      li.dataset["key"] = r.key;
      if (r.key === cursor) li.classList.add("cur");
      if ("made" in r) {
        const m = r.made;
        li.dataset["id"] = String(m.id);
        li.dataset["folder"] = m.folder ?? "";
        if (r.inside) li.classList.add("in");
        if (m.hidden) li.classList.add("hid");
        if (layer.away.includes(m.class)) li.classList.add("away");
        li.setAttribute("aria-selected", String(chosen.has(m.id)));
        const dot = icon("dot", glyph(m.class, colourNow(m)), m.colour ? "Colour: its own" : "Colour: as drawn");
        dot.setAttribute("aria-expanded", String(strip?.key === r.key));
        dot.onclick = e => { e.stopPropagation(); strip = strip?.key === r.key ? null : { key: r.key, what: "colour" }; cursor = r.key; draw(); };
        const name = naming?.key === r.key ? nameField(r.key) : el("span", "", m.name);
        const value = el("em", "", valueOf(m));
        const eye = icon("eye q" + (m.hidden ? " set" : ""), m.hidden ? EYE_OFF : EYE, m.hidden ? `Show ${m.name}` : `Hide ${m.name}`);
        eye.setAttribute("aria-pressed", String(!m.hidden));
        eye.onclick = e => { e.stopPropagation(); hide([m.id], !m.hidden); };
        const lk = icon("lock q" + (m.locked ? " set" : ""), m.locked ? LOCK : UNLOCK, m.locked ? `Unlock ${m.name}` : `Lock ${m.name}`);
        lk.setAttribute("aria-pressed", String(m.locked));
        lk.onclick = e => { e.stopPropagation(); lock([m.id], !m.locked); };
        li.append(dot, name, value, eye, lk);
        li.title = [m.name, m.hidden ? "hidden" : "", m.locked ? "locked" : "", layer.away.includes(m.class) ? `every ${layer.classes[m.class]?.name ?? "one of its kind"} is off the view` : ""].filter(Boolean).join(" · ");
        li.onclick = e => {
          // (the click a long press ends with has been answered already)
          if (performance.now() - longAt < 800) return;
          ul.focus({ preventScroll: true });
          const plain = !e.shiftKey && !e.ctrlKey && !e.metaKey;
          choose(r, e);
          draw();
          if (plain) hooks.open(r.i);
        };
        li.ondblclick = () => { naming = { key: r.key, value: m.name, fresh: true }; draw(); };
        // a long press, on a screen with no Ctrl to hold, puts it among the chosen or takes it out
        let press = 0;
        li.onpointerdown = e => { if (e.pointerType !== "touch") return; press = window.setTimeout(() => { longAt = performance.now(); choose(r, { shiftKey: false, ctrlKey: true, metaKey: false }); draw(); }, 500); };
        li.onpointerup = li.onpointerleave = li.onpointercancel = () => clearTimeout(press);
        // dragged into a folder — with everything else chosen, if it is one of the chosen
        li.draggable = naming?.key !== r.key && !touched.matches;
        li.ondragstart = e => {
          const which = chosen.has(m.id) ? [...chosen] : [m.id];
          e.dataTransfer?.setData("text/x-sbmm-made", which.join(","));
          e.dataTransfer?.setData("text/plain", which.length === 1 ? m.name : `${which.length} features`);
          if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
        };
        li.ondragend = () => markDrop(null);
        droppable(li, m.folder ?? "");
      } else {
        li.classList.add("folder");
        li.dataset["folder"] = r.folder;
        li.setAttribute("aria-expanded", String(r.open));
        const all = r.ids.length > 0 && r.ids.every(id => chosen.has(id));
        li.setAttribute("aria-selected", String(all));
        const tw = icon("tw", `<i class="chev"></i>`, r.open ? `Shut ${r.folder}` : `Open ${r.folder}`);
        tw.onclick = e => { e.stopPropagation(); if (r.open) shut.add(r.folder); else shut.delete(r.folder); keepShut(); cursor = r.key; draw(); };
        const pic = el("i", "fd");
        pic.innerHTML = FOLDER;
        const name = naming?.key === r.key ? nameField(r.key) : el("span", "", r.folder);
        li.append(tw, pic, name, el("em", "n", String(r.ids.length)));
        if (r.ids.length) {
          const eye = icon("eye q" + (r.hidden ? " set" : ""), r.hidden ? EYE_OFF : EYE, r.hidden ? `Show everything in ${r.folder}` : `Hide everything in ${r.folder}`);
          eye.setAttribute("aria-pressed", String(!r.hidden));
          eye.onclick = e => { e.stopPropagation(); did(engine.work_folder(r.folder, r.hidden ? "show" : "hide", "")); };
          const lk = icon("lock q" + (r.locked ? " set" : ""), r.locked ? LOCK : UNLOCK, r.locked ? `Unlock everything in ${r.folder}` : `Lock everything in ${r.folder}`);
          lk.setAttribute("aria-pressed", String(r.locked));
          lk.onclick = e => { e.stopPropagation(); did(engine.work_folder(r.folder, r.locked ? "unlock" : "lock", "")); };
          li.append(eye, lk);
        } else {
          // nothing is in it yet: it is only here, and can be put away again
          const x = icon("gone", "×", `Take the empty folder ${r.folder} away`);
          x.onclick = e => { e.stopPropagation(); empty = empty.filter(f => f !== r.folder); draw(); };
          li.append(x);
        }
        li.onclick = e => { ul.focus({ preventScroll: true }); choose(r, e); draw(); };
        li.ondblclick = () => { naming = { key: r.key, value: r.folder, fresh: true }; draw(); };
        droppable(li, r.folder);
      }
      ul.append(li);
      if (strip?.key === r.key && "made" in r) ul.append(wrapStrip(palette([r.made.id], r.made.colour, kindColour(r.made.class)), r.inside));
    }
    // dropped on the list itself, clear of any row: out of its folder
    ul.ondragover = e => { if (!e.dataTransfer?.types.includes("text/x-sbmm-made")) return; e.preventDefault(); e.dataTransfer.dropEffect = "move"; markDrop(""); };
    ul.ondragleave = e => { if (!ul.contains(e.relatedTarget as Node | null)) markDrop(null); };
    ul.ondrop = e => { const which = dragged(e); if (!which.length) return; e.preventDefault(); markDrop(null); moveTo(which, ""); };
    ul.onkeydown = keys;
    list = ul;
    parts.push(ul);

    // what is chosen, and what is done to all of it
    if (chosen.size) {
      const mine = made.filter(m => chosen.has(m.id)), which = mine.map(m => m.id);
      const bar = el("div", "mbar");
      bar.setAttribute("role", "toolbar");
      bar.setAttribute("aria-label", "The chosen features");
      const allHidden = mine.every(m => m.hidden), allLocked = mine.every(m => m.locked);
      const eye = icon("eye", allHidden ? EYE_OFF : EYE, allHidden ? "Show them" : "Hide them");
      eye.onclick = () => hide(which, !allHidden);
      const lk = icon("lock", allLocked ? LOCK : UNLOCK, allLocked ? "Unlock them" : "Lock them");
      lk.onclick = () => lock(which, !allLocked);
      const col = icon("col", `<i class="chip"></i>`, "Colour");
      // the colour they have, if it is one colour of their own: null when each is as its kind is drawn, undefined when they differ
      const one = mine.every(m => m.colour === mine[0]!.colour) ? mine[0]!.colour : undefined;
      if (one) col.style.setProperty("--c", one);
      col.setAttribute("aria-expanded", String(strip?.key === "bar" && strip.what === "colour"));
      col.onclick = () => { strip = strip?.key === "bar" && strip.what === "colour" ? null : { key: "bar", what: "colour" }; draw(); };
      const fold = icon("fold", FOLDER, "Move to a folder");
      fold.setAttribute("aria-expanded", String(strip?.key === "bar" && strip.what === "folder"));
      fold.onclick = () => { strip = strip?.key === "bar" && strip.what === "folder" ? null : { key: "bar", what: "folder" }; draw(); };
      const del = icon("del", TRASH, mine.length === 1 ? `Delete ${mine[0]!.name}` : `Delete these ${mine.length}`);
      del.onclick = () => remove(which);
      const none = icon("none", "×", "Choose nothing");
      none.onclick = () => { chosen.clear(); strip = null; draw(); };
      bar.append(el("b", "", mine.length === 1 ? "1 chosen" : `${mine.length} chosen`), eye, lk, col, fold, del, none);
      // the bar and what it opens are one tray, held at the foot of the panel while the list is longer than the panel
      const tray = el("div", "mtray");
      tray.append(bar);
      // ("as drawn" shows the colour that is, when everything chosen is drawn in one)
      const drawn = new Set(mine.map(m => kindColour(m.class)));
      if (strip?.key === "bar") tray.append(strip.what === "colour" ? palette(which, one, drawn.size === 1 ? [...drawn][0] : undefined) : folders(which, made));
      parts.push(tray);
    }

    // the list's own two verbs: a folder to put things in, and all of it away
    const foot = el("div", "mfoot");
    if (asking) {
      const locked = made.filter(m => m.locked).length;
      foot.append(el("span", "ask", `Clear all ${made.length}${locked ? ` (${locked} locked)` : ""}? Undo brings them back.`));
      const yes = el("button", "yes", "Clear");
      yes.type = "button";
      yes.onclick = () => {
        asking = false;
        const n = engine.work_clear();
        if (n) { hooks.shut(); chosen.clear(); tools.say(`Cleared ${n}. Undo brings them back.`, 4000); }
        did(n);
      };
      const no = el("button", "", "Keep");
      no.type = "button";
      no.onclick = () => { asking = false; draw(); };
      foot.append(yes, no);
    } else {
      const add = el("button", "", "New folder");
      add.type = "button";
      add.title = "A folder to put features in";
      add.onclick = () => { const name = newFolder(); empty.push(name); cursor = `f:${name}`; naming = { key: `f:${name}`, value: name, fresh: true }; draw(); };
      const clear = el("button", "clear", "Clear all");
      clear.type = "button";
      clear.title = "Take away everything that has been made (one undo brings it all back)";
      clear.onclick = () => { asking = true; draw(); };
      foot.append(add, clear);
    }
    parts.push(foot);

    root.replaceChildren(...parts);
    // the keyboard stays where it was: in the name being typed (all of it chosen the first time, to be typed over), or on the list
    const field = root.querySelector<HTMLInputElement>("input.rn");
    if (field && naming && root.isConnected) {
      field.focus({ preventScroll: true });
      if (naming.fresh) field.select(); else field.setSelectionRange(field.value.length, field.value.length);
      naming.fresh = false;
    } else if (focused && root.isConnected) ul.focus({ preventScroll: true });
  }
  /** A strip under a row, set in as far as the row is. */
  function wrapStrip(inner: HTMLElement, inside: boolean): HTMLElement {
    const li = el("li", "under" + (inside ? " in" : ""));
    li.setAttribute("role", "none");
    li.append(inner);
    return li;
  }

  // ---- the keyboard, with the list in hand

  function keys(e: KeyboardEvent): void {
    if (e.target !== list || e.altKey) return;
    const at = rows.findIndex(r => r.key === cursor), r = rows[at];
    const go = (to: number) => {
      const next = rows[Math.min(rows.length - 1, Math.max(0, to))];
      if (!next) return;
      // (Shift runs the choice on from where it began; without it the row gone to is the one chosen)
      choose(next, { shiftKey: e.shiftKey, ctrlKey: false, metaKey: false });
      draw();
      root.querySelector<HTMLElement>("li.cur")?.scrollIntoView({ block: "nearest" });
    };
    const mod = e.ctrlKey || e.metaKey;
    const which = (): number[] => (chosen.size ? [...chosen] : r ? idsOf(rows, [r.key]) : []);
    if (mod && e.key.toLowerCase() === "a") { chosen = new Set(madeNow().map(m => m.id)); draw(); }
    else if (mod) return;
    else if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at < 0 ? rows.length - 1 : at - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(rows.length - 1);
    else if (e.key === "ArrowLeft" && r) {
      // a folder is shut; a feature in one goes to its folder
      if (!("made" in r) && r.open) { shut.add(r.folder); keepShut(); draw(); }
      else if ("made" in r && r.made.folder) go(rows.findIndex(x => x.key === `f:${r.made.folder}`));
    }
    else if (e.key === "ArrowRight" && r && !("made" in r)) { if (!r.open) { shut.delete(r.folder); keepShut(); draw(); } else go(at + 1); }
    else if (e.key === " ") {
      // the eye: of the chosen, or of the row the keyboard is on
      const mine = madeNow().filter(m => which().includes(m.id));
      if (mine.length) hide(mine.map(m => m.id), !mine.every(m => m.hidden));
    }
    else if (e.key === "Delete" || e.key === "Backspace") {
      if (r && !("made" in r) && !r.ids.length) { empty = empty.filter(f => f !== r.folder); draw(); }
      else remove(which());
    }
    else if (e.key === "F2" && r) { naming = { key: r.key, value: "made" in r ? r.made.name : r.folder, fresh: true }; draw(); }
    else if (e.key === "Enter" && r && "made" in r) hooks.open(r.i);
    else if (e.key === "Escape" && (chosen.size || strip || asking)) { chosen.clear(); strip = null; asking = false; draw(); }
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  // Esc anywhere in it lets go of what is chosen and shuts what is open
  root.addEventListener("keydown", e => {
    if (e.key !== "Escape" || e.defaultPrevented || !(chosen.size || strip || asking)) return;
    chosen.clear(); strip = null; asking = false;
    e.preventDefault(); e.stopPropagation();
    draw();
    list?.focus({ preventScroll: true });
  });
  // The keyboard is in the list until it goes somewhere else: to something outside it, or with a press outside it.
  // (A list drawn again loses the keyboard without anything having taken it — that is not leaving, and it is given back.)
  root.addEventListener("focusin", () => { focused = true; });
  root.addEventListener("focusout", e => { if (e.relatedTarget instanceof Node && !root.contains(e.relatedTarget)) focused = false; });
  document.addEventListener("pointerdown", e => { if (!(e.target instanceof Node && root.contains(e.target))) focused = false; }, true);

  return {
    render(l) {
      layer = l;
      draw();
      // (put back in the page by the panel after this returns: the keyboard goes back to where it was)
      if (focused || naming) queueMicrotask(() => {
        if (!root.isConnected || root.contains(document.activeElement)) return;
        const field = root.querySelector<HTMLInputElement>("input.rn");
        if (field && naming) { field.focus({ preventScroll: true }); if (naming.fresh) field.select(); naming.fresh = false; }
        else if (focused) list?.focus({ preventScroll: true });
      });
      return root;
    },
  };
}
