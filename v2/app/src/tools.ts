// The tools: distance, area, point and the raindrop, and what the user has made with them.
//
// The engine holds the work and the tool in hand and works out every number;
// this is the bar, the keys, the line that says what the tool has measured so
// far, and the session (what was made is kept between visits). A tool takes
// CLICKS only: a drag still moves the view, so the view can be moved in the
// middle of a sketch, in plan or in 3D.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Compute } from "./compute.ts";

export type Made = {
  id: number; kind: string; name: string; text: string; rows: [string, string][]; can?: string[]; at: [number, number];
  /** A plain line's own points. */
  pts?: [number, number][];
  /** What is planned on it: a pad on an area, sections along a line. */
  pad?: { z: number; ratio: number; grade_pct: number; grade_dir: number };
  sections?: { interval: number; width: number };
};
/** A shape the worker read off the ground: what to keep, and what to say of it. */
type Shape = { pts: [number, number][]; closed: boolean; name: string; said: string; warn: string | null };
export type Tools = {
  /** Say a line to the user, for a moment (the one place such lines are said). */
  say(text: string, ms?: number): void;
  /** Cut a fence differently: its swath and its exaggeration. One edit. */
  setFence(id: number, swath_ft: number, ve: number): void;
  /** A tool is in hand: clicks on the view are its. */
  active(): boolean;
  click(x: number, y: number): void;
  move(x: number, y: number): void;
  finish(): void;
  made(): Made[];
  remove(id: number): void;
  rename(id: number, name: string): void;
  /** What has been made, as a file to keep. */
  session(): string;
  /** Open a file's features into what is here (this app's session, or the current app's). Says what it did. */
  open(text: string, name: string): boolean;
  /** Change a feature's shape: its points become handles to drag. */
  edit(id: number): void;
  /** Do something to a feature: move, copy, rotate, mirror or offset it (the points are clicked on the view), or explode or join it (at once). */
  op(what: string, id: number): void;
  /** Change a text's words, or a dimension's stand-off (feet). */
  setText(id: number, words: string): void;
  setDim(id: number, off: number): void;
  /** A feature's shape is being changed: a click on the view is not a pick. */
  editing(): boolean;
  /** What a raindrop takes the storm drains to be: all of them working or not, and the conduits taken as broken. */
  water(): { storm: boolean; broken: string[] };
  setBroken(id: string, broken: boolean): void;
  /** Set a drop of water down at a place on the ground (world feet) and keep where it goes: its id, or 0.
   *  `block` is a body of water it is not to fall back into; `name` what the run is called. */
  dropAt(x: number, y: number, opts?: { block?: number[][]; name?: string }): Promise<number>;
  /** A click, and a pointer's move, at a place on the ground (world feet) rather than on the view: a drawing sheet laid out flat. */
  clickWorld(x: number, y: number, reach: number): void;
  moveWorld(x: number, y: number, reach: number): void;
  /** A fence through the borings named ("SB-9 SB-10 SB-11", or "9 10 11"), in that order: its id, or 0. */
  fenceThrough(names: string): number;
  /** Keep a shape worked out elsewhere as the user's own (an area, or a line), named and numbered: its id, or 0. */
  keep(name: string, pts: [number, number][], closed: boolean): number;
  /** What the user has made was changed from outside the tools: it is saved and shown again. */
  touched(): void;
  /** Keep the ground that drains through a place (world feet) as an area: its id, or 0. */
  catchmentAt(x: number, y: number): Promise<number>;
  /** Trace the canopy stands inside an area (its ring, world feet) and keep each as an area of the user's own,
   *  all of them one edit: how many were kept, 0 when the worker refused (the refusal is said). */
  standsIn(ring: [number, number][]): Promise<number>;
  /** Called when a tool has made a feature by itself (a raindrop's run has landed). */
  onMade: (id: number) => void;
};

const STORE = "sbv2.work.v1";
const WATER = "sbv2.water.v1";
const HINT: Record<string, string> = {
  distance: "click to add a point · double-click or Enter to finish · Esc to stop",
  area: "click round the area · double-click or Enter to finish · Esc to stop",
  point: "click a place · Esc to stop",
  edit: "drag a point · double-click the line to add one, a point to remove it · Esc when done",
  raindrop: "click where the water sets down · Esc to stop",
  fence: "click along the borings (a click snaps to one) · double-click or Enter to cut the section · Esc to stop",
  dimension: "click its two points, then where its line stands · Esc to stop",
  text: "type the words · click where they go · Esc to stop",
  redline: "draw with the pointer held down · Esc to stop",
  move: "click a base point, then where it goes · Esc to stop",
  copy: "click a base point, then where the copy goes · Esc to stop",
  rotate: "click the centre, then a direction — or type the angle · Esc to stop",
  mirror: "click two points of the mirror line · Esc to stop",
  offset: "click the side — or type the distance first · Esc to stop",
  boundary: "click on the ground · S for another kind of shape · Esc to stop",
};
/** The tools that are not sketches: nothing for Enter or a double-click to finish. */
const NO_FINISH = new Set(["dimension", "text", "redline", "move", "copy", "rotate", "mirror", "offset"]);
/** What is typed for a tool in the line at the foot of the view, and how it is asked for. */
const TYPED: Record<string, string> = { text: "the words", rotate: "angle, degrees", offset: "distance, ft", fence: "or holes: SB-9 SB-10 SB-11" };

/** A boring as it is typed, as it is named: 9, sb9, SB-9 and sb-6a are SB-9, SB-9, SB-9 and SB-6A. */
export function holeName(typed: string): string {
  const t = typed.trim().toUpperCase().replace(/\s+/g, "");
  if (/^\d+[A-Z]?$/.test(t)) return `SB-${t}`;
  const m = /^SB-?(\d+[A-Z]?)$/.exec(t);
  return m ? `SB-${m[1]}` : t;
}
/** The raindrop is the page's own tool: a click is a job for the worker, not a point of a sketch. */
const RAINDROP = "raindrop";
/** So is the trace: a click asks the worker for a shape read off the ground there. */
const BOUNDARY = "boundary";
/** The shapes it reads, and what each is called in the tool's line. */
const SHAPES: [string, string][] = [["pile", "a pile's edge"], ["contour", "the contour round a place"], ["toe", "a toe or crest"]];

/** `changed` is called whenever what the user has made is different. */
export function attachTools(canvas: HTMLCanvasElement, engine: Engine, compute: Compute, kick: () => void, changed: () => void): Tools {
  const bar = document.getElementById("tools")!;
  const mode = document.getElementById("mode")!;
  const toastEl = document.getElementById("toast")!;
  const [undoBtn, redoBtn] = [document.getElementById("undo") as HTMLButtonElement, document.getElementById("redo") as HTMLButtonElement];
  let tool = "";
  /** The feature an operation in hand is being done to. */
  let opOf = 0;
  /** Which shape the trace reads (an index into SHAPES), and how many are being read. */
  let shape = 0, reading = 0;
  const typed = document.getElementById("typed") as HTMLInputElement;
  /** Raindrops being traced. */
  let tracing = 0;
  // what a raindrop assumes of the storm drains: remembered between visits
  const water = { storm: true, broken: [] as string[] };
  try {
    const w = JSON.parse(localStorage.getItem(WATER) ?? "null") as { storm?: unknown; broken?: unknown } | null;
    if (w) { water.storm = w.storm !== false; water.broken = Array.isArray(w.broken) ? w.broken.filter(x => typeof x === "string") : []; }
  } catch { /* an unreadable preference is the default */ }
  // (and said aloud: the drainage map under the layers says whether it is still the map of the drains as they now are)
  const keepWater = () => { try { localStorage.setItem(WATER, JSON.stringify(water)); } catch { /* not kept */ } document.dispatchEvent(new CustomEvent("sbv2:water")); };
  const drains = () => !water.storm ? "storm drains left out" : water.broken.length ? `storm drains taken to work, ${water.broken.length} broken` : "storm drains taken to work";

  let toastTimer = 0;
  const toast = (text: string, ms = 2200) => {
    toastEl.textContent = text;
    toastEl.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => { toastEl.hidden = true; }, ms);
  };

  /** The line at the foot of the view, from the engine's account of the tool in hand. */
  const say = () => {
    type Said = { kind: string; points: number; text: string; detail: string; snap?: string | null };
    const s = tool === RAINDROP || tracing
      ? { kind: RAINDROP, points: 0, text: tracing ? "tracing…" : "", detail: `lidar ground · ${drains()}` } as Said
      : tool === BOUNDARY || reading
        ? { kind: BOUNDARY, points: 0, text: reading ? "reading the ground…" : "", detail: SHAPES[shape]![1] } as Said
        : JSON.parse(engine.tool_state()) as Said | null;
    mode.hidden = !s;
    if (!s) return;
    const [b, v, d, hint] = mode.children as unknown as HTMLElement[];
    b!.textContent = s.kind;
    v!.textContent = s.text;
    // a vertex the pointer has snapped to is named: the point will be exactly on it
    d!.textContent = s.snap ? `on ${s.snap}` : s.detail;
    d!.classList.toggle("snap", !!s.snap);
    // with the raindrop in hand, the line's own words are the switch for the drains
    d!.classList.toggle("switch", s.kind === RAINDROP || s.kind === BOUNDARY);
    d!.title = s.kind === RAINDROP ? "Click to take the storm drains to work, or to leave them out (S)" : s.kind === BOUNDARY ? "Click for another kind of shape (S)" : "";
    hint!.textContent = HINT[s.kind] ?? "";
    // a tool that takes something typed has a place to type it
    const ask = TYPED[s.kind];
    if (typed.hidden === !!ask) {
      typed.hidden = !ask;
      typed.value = "";
      if (ask) { typed.placeholder = ask; if (s.kind === "text") typed.focus(); }
    }
  };
  // what is typed goes to the tool as it is typed: the words of a text, an angle, a distance
  typed.oninput = () => {
    if (tool === "text") engine.tool_words(typed.value);
    else if (opOf && (tool === "rotate" || tool === "offset")) {
      const v = typed.value.trim() === "" ? NaN : Number(typed.value);
      engine.op(tool, opOf, Number.isFinite(v) ? v : NaN);
    }
    say();
    kick();
  };
  /** A fence through the borings named, in the order named: each is found on the layers that have logs. */
  const fenceThrough = (names: string): number => {
    const want = names.split(/[\s,;]+/).filter(Boolean).map(holeName);
    if (want.length < 2) { toast("A fence runs through two borings or more."); return 0; }
    type L = { id: string; logs?: string | null };
    const found = new Map<string, [number, number]>();
    for (const l of (JSON.parse(engine.layers()) as { layers: L[] }).layers.filter(l => l.logs)) {
      const ids = JSON.parse(engine.feature_names(l.id) || "[]") as string[], at = engine.feature_points(l.id);
      ids.forEach((id, i) => { const [x, y] = [at[i * 2], at[i * 2 + 1]]; if (x !== undefined && y !== undefined && Number.isFinite(x) && Number.isFinite(y) && !found.has(id.toUpperCase())) found.set(id.toUpperCase(), [x, y]); });
    }
    const lost = want.filter(w => !found.has(w));
    if (lost.length) { toast(`No boring called ${lost.join(", ")} on the view: is its layer switched on?`, 5000); return 0; }
    const id = engine.work_add_fence(new Float64Array(want.flatMap(w => found.get(w)!)), want, "");
    if (!id) { toast("Those borings do not make a line."); return 0; }
    tool = ""; engine.tool("");
    after();
    api.onMade(id);
    return id;
  };
  typed.onkeydown = e => {
    if (e.key === "Enter" && tool === "fence" && typed.value.trim()) { fenceThrough(typed.value); typed.blur(); e.preventDefault(); }
    else if (e.key === "Enter") { typed.blur(); e.preventDefault(); }
    else if (e.key === "Escape") { typed.blur(); take(tool); e.preventDefault(); }
    e.stopPropagation();
  };
  const buttons = () => {
    for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-tool]")) b.setAttribute("aria-pressed", String(b.dataset["tool"] === tool));
    const [u, r] = engine.work_history();
    undoBtn.disabled = !u;
    redoBtn.disabled = !r;
    canvas.classList.toggle("tool", tool !== "" || engine.editing() >= 0);
    document.body.classList.toggle("tooled", tool !== "");
  };
  const save = () => { try { localStorage.setItem(STORE, engine.work_json()); } catch { /* a full or private store: the work is still on the view */ } };
  const after = () => { save(); buttons(); say(); changed(); kick(); };

  // a file opened ADDS to what is here, as one edit; what this app does not keep yet is said, not dropped in silence
  const open = (text: string, name: string): boolean => {
    let r: { took?: number; left?: [string, number][]; why?: string };
    // a drawing is read as a drawing; anything else as a session
    const drawing = /\.dxf$/i.test(name) || /^\s*0\s*\r?\n\s*SECTION\b/.test(text);
    const table = /\.(csv|txt)$/i.test(name);
    try { r = JSON.parse(drawing ? engine.work_open_dxf(text, name) : table ? engine.work_open_csv(text, name) : engine.work_open(text)) as typeof r; } catch { r = { why: "not a session file" }; }
    const left = (r.left ?? []).map(([what, n]) => `${n} ${what}`).join(", ");
    if (r.why || !r.took) {
      toast(r.why ? `${name}: ${r.why}` : left ? `${name}: nothing this app keeps yet (${left})` : `${name}: no features in it`, 5000);
      return false;
    }
    after();
    toast(`Opened ${r.took} from ${name}` + (left ? ` · left: ${left}` : ""), left ? 6000 : 2600);
    return true;
  };
  // a file dropped on the view is opened
  window.addEventListener("dragover", e => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); });
  window.addEventListener("drop", e => {
    const f = e.dataTransfer?.files[0];
    if (!f) return;
    e.preventDefault();
    void f.text().then(t => open(t, f.name));
  });

  const take = (kind: string) => {
    // taking up a tool, or putting one down, also stops a shape being changed
    opOf = 0;
    if (kind === RAINDROP || kind === BOUNDARY) {
      engine.tool("");
      tool = tool === kind ? "" : kind;
    } else tool = engine.tool(kind === tool ? "" : kind) ? kind : "";
    buttons();
    say();
    kick();
  };
  /** Set a drop of water down at a place on the view and keep where it goes. */
  const drop = async (x: number, y: number) => {
    const g = engine.pick(x, y);
    if (!g.length) { toast("No ground there."); return; }
    await dropAt(g[0]!, g[1]!, true);
  };
  /** The same from a place on the ground (world feet). `show` opens the run's card when it lands. */
  const dropAt = async (wx: number, wy: number, show: boolean, opts: { block?: number[][]; name?: string } = {}): Promise<number> => {
    const g = [wx, wy];
    tracing++;
    say();
    let landed = 0;
    try {
      const run = await compute.run<{ pts: [number, number][]; flow: { length_ft: number; pipe_ft: number } }>({ kind: "drop", x: g[0], y: g[1], storm: water.storm, broken: water.broken, ...(opts.block ? { block: opts.block } : {}) });
      const id = engine.work_add_flow(JSON.stringify(opts.name ? { ...run, name: opts.name } : run));
      if (id) {
        landed = id;
        const ft = (v: number) => `${Math.round(v).toLocaleString("en-US")} ft`;
        toast(run.flow.pipe_ft > 0 ? `${ft(run.flow.length_ft)} over the ground, ${ft(run.flow.pipe_ft)} in pipes` : `${ft(run.flow.length_ft)} over the ground`);
      }
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      toast(why.charAt(0).toUpperCase() + why.slice(1));
    }
    tracing--;
    after();
    if (landed && show) api.onMade(landed);
    return landed;
  };
  /** Keep a shape the worker read off the ground as the user's own, and say what was found. */
  const keep = (s: Shape): number => {
    const id = engine.work_add(s.closed ? "area" : "distance", new Float64Array(s.pts.flat()), s.name);
    if (id) toast(s.warn ? `${s.said} · ${s.warn}` : s.said, s.warn ? 7000 : 3200);
    return id;
  };
  /** Ask the worker for a shape at a place on the ground; `show` opens its card when it lands. */
  const read = async (job: Record<string, unknown>, show: boolean): Promise<number> => {
    reading++;
    say();
    let id = 0;
    try { id = keep(await compute.run<Shape>(job)); }
    catch (e) { toast(e instanceof Error ? e.message : String(e), 6000); }
    reading--;
    after();
    if (id && show) api.onMade(id);
    return id;
  };
  /** Canopy stands as the worker answers them. */
  type Stand = { pts: [number, number][]; area_ft2: number; area_ac: number; ring_area_ft2: number; canopy_mean_ft: number; canopy_max_ft: number };
  /** Trace the stands inside an area and keep them, one edit for all of them (js/smartbound.js runStands). */
  const standsIn = async (ring: [number, number][]): Promise<number> => {
    reading++;
    say();
    let n = 0;
    try {
      const r = await compute.run<{ stands: Stand[]; said: string }>({ kind: "stands", ring });
      // numbered on from the stands already kept, so a second area's are not the first's names again
      const from = (JSON.parse(engine.work()) as { name: string }[]).reduce((m, f) => { const k = /^Stand (\d+)$/.exec(f.name); return k ? Math.max(m, Number(k[1])) : m; }, 0);
      const items = r.stands.map((s, i) => ({
        name: `Stand ${from + i + 1}`, pts: s.pts,
        attrs: [["Canopy area (sq ft)", s.area_ft2], ["Canopy area (ac)", s.area_ac], ["Ring area (sq ft)", s.ring_area_ft2], ["Mean canopy height (ft)", s.canopy_mean_ft], ["Tallest canopy (ft)", s.canopy_max_ft]],
      }));
      n = engine.work_add_areas(JSON.stringify(items), "canopy stands");
      toast(r.said, 4000);
    } catch (e) { toast(e instanceof Error ? e.message : String(e), 6000); }
    reading--;
    after();
    return n;
  };
  const trace = (x: number, y: number) => {
    const g = engine.pick(x, y);
    if (!g.length) { toast("No ground there."); return; }
    void read({ kind: "boundary", how: SHAPES[shape]![0], x: g[0], y: g[1] }, true);
  };
  const nextShape = () => { shape = (shape + 1) % SHAPES.length; say(); };
  const flipDrains = () => { water.storm = !water.storm; keepWater(); say(); toast(water.storm ? "Raindrops go through the storm drains." : "Raindrops run over the ground only."); };
  (mode.children[2] as HTMLElement).onclick = () => { if (tool === RAINDROP) flipDrains(); else if (tool === BOUNDARY) nextShape(); };
  const finish = () => {
    if (!tool || tool === RAINDROP || tool === BOUNDARY || NO_FINISH.has(tool)) return;
    const id = engine.tool_finish();
    if (id < 0) { toast(tool === "area" ? "An area needs three points." : tool === "fence" ? "A fence needs two points." : "A distance needs two points."); return; }
    const fence = tool === "fence";
    // a fence is drawn once and then looked at: the tool is put down, and what was made is shown
    if (fence) { tool = ""; engine.tool(""); }
    after();
    if (fence) api.onMade(id);
  };
  const undo = () => {
    // with a sketch in hand, undo takes back its last point
    if (tool && engine.tool_back()) { say(); kick(); return; }
    const what = engine.work_undo();
    if (what) { toast(`Undid: ${what}`); after(); }
  };
  const redo = () => {
    const what = engine.work_redo();
    if (what) { toast(`Redid: ${what}`); after(); }
  };

  for (const b of bar.querySelectorAll<HTMLButtonElement>("[data-tool]")) b.onclick = () => take(b.dataset["tool"]!);
  undoBtn.onclick = undo;
  redoBtn.onclick = redo;
  addEventListener("keydown", e => {
    if ((e.target as HTMLElement).matches?.("input, textarea, [contenteditable]")) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === "z") { (e.shiftKey ? redo : undo)(); e.preventDefault(); }
    else if (mod && k === "y") { redo(); e.preventDefault(); }
    else if (mod || e.altKey) return;
    else if (k === "d") take("distance");
    else if (k === "a") take("area");
    else if (k === "p") take("point");
    else if (k === "r") take(RAINDROP);
    else if (k === "f") take("fence");
    else if (k === "m") take("dimension");
    else if (k === "t") { take("text"); e.preventDefault(); }
    else if (k === "b") take(BOUNDARY);
    else if (k === "s" && tool === RAINDROP) flipDrains();
    else if (k === "s" && tool === BOUNDARY) nextShape();
    else if (engine.editing() >= 0 && (k === "escape" || k === "enter")) { engine.edit(-1); buttons(); say(); kick(); e.stopPropagation(); }
    else if (!tool) return;
    else if (k === "escape") { take(tool); e.stopPropagation(); }
    else if (k === "enter") finish();
    else if (k === "backspace" && tool !== RAINDROP && tool !== BOUNDARY) { if (engine.tool_back()) { say(); kick(); } e.preventDefault(); }
  }, true);

  // Alt held: aim at the ground itself, not at the nearest vertex
  addEventListener("keydown", e => { if (e.key === "Alt") engine.set_snap(false); });
  addEventListener("keyup", e => { if (e.key === "Alt") engine.set_snap(true); });
  addEventListener("blur", () => engine.set_snap(true));

  // A shape being changed: a press on one of its points takes hold of it, ahead of the hand that
  // moves the view (these listen first, and stop the event when they have used it).
  const local = (e: MouseEvent): [number, number] => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  let held = -1;
  canvas.addEventListener("pointerdown", e => {
    if (e.button !== 0 || engine.editing() < 0 || !engine.edit_grab(...local(e))) return;
    held = e.pointerId;
    canvas.setPointerCapture(e.pointerId);
    e.stopImmediatePropagation();
  }, true);
  canvas.addEventListener("pointermove", e => {
    if (e.pointerId !== held) return;
    engine.edit_drag(...local(e));
    say();
    kick();
    e.stopImmediatePropagation();
  }, true);
  const letGo = (e: PointerEvent) => {
    if (e.pointerId !== held) return;
    held = -1;
    if (engine.edit_drop()) after(); else { say(); kick(); }
    e.stopImmediatePropagation();
  };
  canvas.addEventListener("pointerup", letGo, true);
  canvas.addEventListener("pointercancel", letGo, true);
  canvas.addEventListener("dblclick", e => {
    if (engine.editing() < 0) return;
    if (engine.edit_double(...local(e))) after();
    e.stopImmediatePropagation();
    e.preventDefault();
  }, true);

  // A redline is drawn with the pointer held down: with that tool in hand a press begins a
  // stroke, ahead of the hand that moves the view, and letting go keeps it.
  let inking = -1;
  canvas.addEventListener("pointerdown", e => {
    if (e.button !== 0 || tool !== "redline" || !engine.ink_start(...local(e))) return;
    inking = e.pointerId;
    canvas.setPointerCapture(e.pointerId);
    kick();
    e.stopImmediatePropagation();
  }, true);
  canvas.addEventListener("pointermove", e => {
    if (e.pointerId !== inking) return;
    // every place the pointer was since the last frame, not only the last: a quick stroke is a curve
    for (const c of e.getCoalescedEvents?.().length ? e.getCoalescedEvents() : [e]) engine.ink_to(...local(c));
    kick();
    e.stopImmediatePropagation();
  }, true);
  const inked = (e: PointerEvent) => {
    if (e.pointerId !== inking) return;
    inking = -1;
    if (engine.ink_end() > 0) after(); else kick();
    e.stopImmediatePropagation();
  };
  canvas.addEventListener("pointerup", inked, true);
  canvas.addEventListener("pointercancel", inked, true);
  // (the click that ends a stroke is not a pick, and not a point)
  canvas.addEventListener("click", e => { if (tool === "redline") e.stopImmediatePropagation(); }, true);

  // what was made on an earlier visit
  try {
    const was = localStorage.getItem(STORE);
    if (was) engine.work_load(was);
  } catch { /* a session that cannot be read is not loaded */ }
  buttons();

  const api: Tools = {
    say: toast,
    setFence(id, swath, ve) { if (engine.work_set_fence(id, swath, ve)) after(); },
    water: () => ({ storm: water.storm, broken: [...water.broken] }),
    setBroken(id, broken) {
      water.broken = water.broken.filter(x => x !== id);
      if (broken) water.broken.push(id);
      keepWater();
      say();
    },
    onMade: () => {},
    active: () => tool !== "" || engine.editing() >= 0,
    editing: () => engine.editing() >= 0,
    edit(id) { tool = ""; opOf = 0; engine.edit(id); buttons(); say(); kick(); },
    op(what, id) {
      if (what === "explode" || what === "join") {
        const n = what === "explode" ? engine.work_explode(id) : engine.work_join(id);
        if (what === "explode") toast(n ? `Taken apart into ${n} lines.` : "Nothing to take apart.");
        else toast(n > 1 ? `${n} lines joined into one.` : n === 1 ? "No other line ends where this one does." : "Not a line to join.");
        if (n > (what === "join" ? 1 : 0)) after();
        return;
      }
      const ok = engine.op(what, id, NaN);
      tool = ok ? what : "";
      opOf = ok ? id : 0;
      if (!ok) toast(`That cannot be ${what === "copy" ? "copied" : what === "offset" ? "offset" : what + "d"}.`);
      buttons(); say(); kick();
    },
    setText(id, words) { if (engine.work_set_text(id, words)) after(); },
    setDim(id, off) { if (engine.work_set_dim(id, off)) after(); },
    click(x, y) {
      if (engine.editing() >= 0) return;
      if (tool === RAINDROP) { void drop(x, y); return; }
      if (tool === BOUNDARY) { trace(x, y); return; }
      if (tool === "text" && !typed.value.trim()) { toast("Type the words first."); typed.focus(); return; }
      const was = opOf;
      const r = engine.tool_click(x, y);
      if (r < 0) toast("No ground there.");
      else if (r > 0) {
        // an operation is done once: its tool is put down, and what it left is shown
        if (was) { tool = ""; opOf = 0; }
        if (tool === "text") { typed.value = ""; engine.tool_words(""); typed.focus(); }
        after();
        if (was) api.onMade(r);
      }
      else { say(); kick(); }
    },
    move(x, y) { if (engine.editing() >= 0 || tool === RAINDROP || tool === BOUNDARY) return; engine.tool_move(x, y); say(); kick(); },
    finish() { if (engine.editing() < 0) finish(); },
    made: () => JSON.parse(engine.work()) as Made[],
    remove(id) { if (engine.work_remove(id)) after(); },
    rename(id, name) { if (engine.work_rename(id, name)) after(); },
    session: () => engine.work_session(),
    dropAt: (x, y, opts) => dropAt(x, y, false, opts),
    catchmentAt: (x, y) => read({ kind: "catchment", x, y }, true),
    standsIn,
    keep(name, pts, closed) { const id = engine.work_add(closed ? "area" : "distance", new Float64Array(pts.flat()), name); if (id) after(); return id; },
    touched: () => after(),
    fenceThrough,
    clickWorld(x, y, reach) {
      if (engine.editing() >= 0) return;
      if (tool === RAINDROP) { void dropAt(x, y, true); return; }
      if (tool === BOUNDARY) { void read({ kind: "boundary", how: SHAPES[shape]![0], x, y }, true); return; }
      if (tool === "redline") { toast("A redline is drawn on the view."); return; }
      if (tool === "text" && !typed.value.trim()) { toast("Type the words first."); typed.focus(); return; }
      const was = opOf;
      const r = engine.tool_click_world(x, y, reach);
      if (r > 0) {
        if (was) { tool = ""; opOf = 0; }
        if (tool === "text") { typed.value = ""; engine.tool_words(""); }
        after();
        if (was) api.onMade(r);
      } else { say(); kick(); }
    },
    moveWorld(x, y, reach) { if (engine.editing() >= 0 || tool === RAINDROP || tool === BOUNDARY) return; engine.tool_move_world(x, y, reach); say(); kick(); },
    open,
  };
  return api;
}
