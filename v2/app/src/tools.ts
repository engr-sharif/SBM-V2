// The tools: distance, area, point and the raindrop, and what the user has made with them.
//
// The engine holds the work and the tool in hand and works out every number;
// this is the bar, the keys, the line that says what the tool has measured so
// far, and the session (what was made is kept between visits). A tool takes
// CLICKS only: a drag still moves the view, so the view can be moved in the
// middle of a sketch, in plan or in 3D.

import { takeCarried, withCarried } from "./carry.ts";
import { CAP_FILE } from "./cap.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Compute } from "./compute.ts";
import { parseTyped, tooFar, type Typed } from "./typed.ts";
import { typingIn } from "./typing.ts";
import { database, keeper, type Small, type Version } from "./keep.ts";

export type Made = {
  id: number; kind: string; name: string; text: string; rows: [string, string][]; can?: string[]; at: [number, number];
  /** A plain line's own points. */
  pts?: [number, number][];
  /** What is planned on it: a pad on an area, sections along a line. */
  pad?: { z: number; ratio: number; grade_pct: number; grade_dir: number };
  sections?: { interval: number; width: number; against?: string | null };
  /** How it is kept: a colour of its own (`#RRGGBB`; null: its kind's), hidden (kept, and not on the view),
   *  locked (not reshaped, moved or deleted), the folder it is in (null: loose), and its kind's place among
   *  the layer's classes. */
  colour: string | null; hidden: boolean; locked: boolean; folder: string | null; class: number;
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
  /** Take back the last point of the sketch in hand (Backspace). False when there was none. */
  back(): boolean;
  /** Put down whatever is in hand, a shape being changed included (Esc). */
  stop(): void;
  made(): Made[];
  remove(id: number): void;
  rename(id: number, name: string): void;
  /** What has been made, as a file to keep. */
  /** What is here as a session file, handed to the browser to save. */
  saveFile(): void;
  /** The versions of the work that can be gone back to, newest first; and putting one in place of what is here (undone like anything else). */
  versions(): Promise<Version[]>;
  goBack(at: number): Promise<boolean>;
  /** Whether what is made is being kept, and when it was last written. */
  kept(): { state: string; at: number };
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
  /** Keep where a body of water's first discharge goes: down the conduit chain from conduit `id`, every parallel
   *  barrel beside it, and on from where the pipes let it out, named `name`. Its id, or 0 (the refusal is said). */
  dischargeFrom(id: string, name: string): Promise<number>;
  /** Take away every raindrop run as one edit (one undo puts them all back): how many went. */
  clearRuns(): number;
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
const SKETCH = "sbv2.sketch.v1";
/** The tools whose shape is drawn a point at a time and is worth having back. */
const KEPT_SKETCH = new Set(["distance", "area", "fence"]);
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

/** The tools whose next point can be typed in instead of clicked (typed.ts), and how that is asked for. */
const POINTS = new Set(["distance", "area", "point", "fence", "dimension", "move", "copy", "mirror"]);
const POINT_ASK = "E,N · @dx,dy · @d<a · distance";

/** How long since, in words. */
export function ago(ms: number): string {
  const min = Math.round(ms / 60000);
  if (min < 1) return "a moment ago";
  if (min < 60) return `${min} min ago`;
  const h = Math.round(min / 60);
  if (h < 36) return `${h} h ago`;
  return `${Math.round(h / 24)} days ago`;
}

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

/** Whether the gate stands in front of the app. */
const gateUp = (): boolean => document.getElementById("gate")?.hidden === false;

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
  /** A point is being typed in: the line it is typed in is shown for a tool that has none of its own. */
  let typing = false;
  /** What the typed line reads as so far, said in the tool's line while it is typed. */
  let reads = "";
  /** Where the pointer last was on the view (null: not over it), whether a button is down, and whether Shift is. */
  let ptr: [number, number] | null = null, pressed = false, shift = false;
  /** The way the pointer lies from the last point placed, as the pointer left it: what a bare distance goes along. */
  let dir: [number, number] | null = null;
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

  /** A shape being drawn is remembered for as long as the tab is: a reload has it in hand again. */
  const keepSketch = () => {
    try {
      const pts = KEPT_SKETCH.has(tool) ? Array.from(engine.tool_placed()) : [];
      if (pts.length >= 2) sessionStorage.setItem(SKETCH, JSON.stringify({ tool, pts, at: Date.now() }));
      else if (sessionStorage.getItem(SKETCH)) sessionStorage.removeItem(SKETCH);
    } catch { /* not remembered */ }
  };

  /** The line at the foot of the view, from the engine's account of the tool in hand. */
  const say = () => {
    keepSketch();
    // (whatever else draws the sketch — a sheet laid out flat — hears that it may have changed)
    document.dispatchEvent(new Event("sbv2:tool"));
    type Said = { kind: string; points: number; text: string; detail: string; snap?: string | null; held?: string | null };
    const s = tool === RAINDROP || tracing
      ? { kind: RAINDROP, points: 0, text: tracing ? "tracing…" : "", detail: `lidar ground · ${drains()}` } as Said
      : tool === BOUNDARY || reading
        ? { kind: BOUNDARY, points: 0, text: reading ? "reading the ground…" : "", detail: SHAPES[shape]![1] } as Said
        : JSON.parse(engine.tool_state()) as Said | null;
    mode.hidden = !s;
    if (!s) return;
    const [b, v, d, hint] = mode.children as unknown as HTMLElement[];
    // (the tool is Trace on the bar and in the keys: the line says the same)
    b!.textContent = s.kind === BOUNDARY ? "trace" : s.kind;
    v!.textContent = s.text;
    // what the pointer has snapped to is said, by its kind and whose it is: the point will be exactly there.
    // A point being typed in is read back as it is typed; a pointer held to a bearing says the bearing.
    d!.textContent = reads || s.snap || (s.held ? `held to ${s.held}` : s.detail);
    d!.classList.toggle("snap", !reads && !!s.snap);
    // with the raindrop in hand, the line's own words are the switch for the drains
    d!.classList.toggle("switch", s.kind === RAINDROP || s.kind === BOUNDARY);
    d!.title = s.kind === RAINDROP ? "Click to take the storm drains to work, or to leave them out (S)" : s.kind === BOUNDARY ? "Click for another kind of shape (S)" : "";
    hint!.textContent = HINT[s.kind] ?? "";
    // a tool that takes something typed has a place to type it
    const ask = TYPED[s.kind] ?? (typing && POINTS.has(s.kind) ? POINT_ASK : undefined);
    if (typed.hidden === !!ask) {
      typed.hidden = !ask;
      typed.value = "";
      if (ask) { typed.placeholder = ask; if (s.kind === "text") typed.focus(); }
    }
  };
  /** The way the pointer now lies from the last point placed. */
  const aimed = () => {
    const a = engine.tool_anchor();
    const [dx, dy] = a.length >= 4 ? [a[2]! - a[0]!, a[3]! - a[1]!] : [0, 0], l = Math.hypot(dx, dy);
    dir = l > 1e-6 ? [dx / l, dy / l] : null;
  };
  /** Aim the tool again where the pointer already is: Shift went down or came up, or a point went in from the typed line. */
  const reaim = (): boolean => {
    if (!ptr || pressed || !tool || tool === RAINDROP || tool === BOUNDARY || engine.editing() >= 0) return false;
    engine.tool_move(ptr[0], ptr[1]);
    aimed();
    return true;
  };
  /** What is typed, read as a point (typed.ts) — or null where it is not to be read as one: a tool that takes no
   *  typed points, or the fence's line holding the names of borings (two small numbers are holes, not a place). */
  const typedPoint = (text: string): Typed | null => {
    if (!POINTS.has(tool) || !text.trim()) return null;
    const a = engine.tool_anchor(), cam = engine.camera();
    let p = parseTyped(text, { from: a.length >= 2 ? [a[0]!, a[1]!] : null, dir, toPlane: (lon, lat) => engine.to_plane(lon, lat) });
    const far = p.ok && (p.how === "absolute" || p.how === "lonlat") ? tooFar(p, [cam[0]!, cam[1]!], text) : "";
    if (tool === "fence" && !/[@<]/.test(text) && (!p.ok || far)) return null;
    if (far) p = { ok: false, why: far };
    return p;
  };
  /** Put the typed line away again, for a tool that has none of its own. */
  const stopTyping = () => {
    if (typing || reads) typed.value = "";
    typing = false;
    reads = "";
    if (document.activeElement === typed) typed.blur();
  };
  /** A key that begins a number was pressed with a tool in hand: it begins the typed line. */
  const startTyping = (key: string) => {
    if (POINTS.has(tool) && !TYPED[tool]) typing = true;
    say();
    typed.value = key;
    typed.focus();
    typed.setSelectionRange(key.length, key.length);
    typed.oninput?.(new Event("input"));
  };
  /** Enter on a point typed in: it is placed exactly there — no snap, no bearing — or refused in words, and the line is left to be put right. */
  const placeTyped = (p: Typed) => {
    if (!p.ok) { toast(p.why, 5000); return; }
    typed.value = "";
    stopTyping();
    api.clickWorld(p.x, p.y, 0);
    // the pointer is where it was: the sketch runs on from the new point to it
    reaim();
    say();
    kick();
  };
  // what is typed goes to the tool as it is typed: the words of a text, an angle, a distance, a point
  typed.oninput = () => {
    if (tool === "text") engine.tool_words(typed.value);
    else if (opOf && (tool === "rotate" || tool === "offset")) {
      const v = typed.value.trim() === "" ? NaN : Number(typed.value);
      engine.op(tool, opOf, Number.isFinite(v) ? v : NaN);
    } else {
      // a point: read back as it is typed, and the sketch drawn to where Enter would put it
      const p = typedPoint(typed.value);
      reads = !p ? "" : p.ok ? `→ ${p.said}` : "not a point yet";
      if (p?.ok) engine.tool_move_world(p.x, p.y, 0);
    }
    say();
    kick();
  };
  // (a typed line left with a click elsewhere is put away with what was in it)
  typed.onblur = () => { if (typing || reads) { stopTyping(); say(); } };
  /** A fence through the borings named, in the order named: each is found on the layers that have logs. */
  const fenceThrough = (names: string): number => {
    const want = names.split(/[\s,;]+/).filter(Boolean).map(holeName);
    if (want.length < 2) { toast("A fence runs through two borings or more."); return 0; }
    type L = { id: string; on: boolean; logs?: string | null };
    const logged = () => (JSON.parse(engine.layers()) as { layers: L[] }).layers.filter(l => l.logs);
    const look = () => {
      const found = new Map<string, [number, number]>();
      for (const l of logged()) {
        const ids = JSON.parse(engine.feature_names(l.id) || "[]") as string[], at = engine.feature_points(l.id);
        ids.forEach((id, i) => { const [x, y] = [at[i * 2], at[i * 2 + 1]]; if (x !== undefined && y !== undefined && Number.isFinite(x) && Number.isFinite(y) && !found.has(id.toUpperCase())) found.set(id.toUpperCase(), [x, y]); });
      }
      return found;
    };
    const make = (found: Map<string, [number, number]>): number => {
      const lost = want.filter(w => !found.has(w));
      if (lost.length) { toast(`No boring called ${lost.join(", ")}.`, 5000); return 0; }
      const at = want.map(w => found.get(w)!);
      const id = engine.work_add_fence(new Float64Array(at.flat()), want, "");
      if (!id) { toast("Those borings do not make a line."); return 0; }
      tool = ""; engine.tool("");
      // the fence is brought into the view: it may run under a panel, or lie somewhere else altogether
      const [x0, x1, y0, y1] = [Math.min(...at.map(p => p[0])), Math.max(...at.map(p => p[0])), Math.min(...at.map(p => p[1])), Math.max(...at.map(p => p[1]))];
      engine.fly((x0 + x1) / 2, (y0 + y1) / 2, NaN, NaN, Math.max(300, Math.hypot(x1 - x0, y1 - y0) * 1.5), NaN);
      after();
      api.onMade(id);
      return id;
    };
    const found = look();
    // a boring's layer that is off has not been fetched: it is switched on, and the fence is made when its holes are here
    const off = logged().filter(l => !l.on);
    if (want.some(w => !found.has(w)) && off.length) {
      for (const l of off) engine.set_layer(l.id, true, 1);
      after();
      toast("Fetching the borings…", 8000);
      const began = performance.now();
      const wait = () => {
        const now = look();
        if (want.every(w => now.has(w)) || performance.now() - began > 8000) make(now); else setTimeout(wait, 150);
      };
      setTimeout(wait, 150);
      return 0;
    }
    return make(found);
  };
  typed.onkeydown = e => {
    const p = e.key === "Enter" ? typedPoint(typed.value) : null;
    if (p) { placeTyped(p); e.preventDefault(); }
    else if (e.key === "Enter" && tool === "fence" && typed.value.trim()) { fenceThrough(typed.value); typed.blur(); e.preventDefault(); }
    else if (e.key === "Enter") { typed.blur(); e.preventDefault(); }
    // Esc on a point being typed puts the typed line away and keeps the tool; on a tool's own line, the tool goes down
    else if (e.key === "Escape" && (typing || reads)) { stopTyping(); reaim(); say(); kick(); e.preventDefault(); }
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
  // ---- what is made is written down as it is made (keep.ts)
  const small: Small = {
    get: () => { const text = localStorage.getItem(STORE); return text ? { text, at: Number(localStorage.getItem(`${STORE}.at`)) || 1 } : null; },
    put: k => { localStorage.setItem(STORE, k.text); localStorage.setItem(`${STORE}.at`, String(k.at)); },
    drop: () => { localStorage.removeItem(STORE); localStorage.removeItem(`${STORE}.at`); },
  };
  // said beside undo for as long as it is so: a write that failed is work that will not be there tomorrow
  const unkept = document.createElement("button");
  unkept.id = "unkept";
  unkept.hidden = true;
  unkept.textContent = "Not saved";
  unkept.title = "The browser has no room to keep what is made here. Save it as a session file";
  unkept.onclick = () => saveFile();
  redoBtn.after(unkept);
  const saveFile = () => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([withCarried(engine.work_session())], { type: "application/json" }));
    a.download = `sbmm_v2_${new Date().toISOString().slice(0, 10)}.sbmm2.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  /** Another version of the work in place of what is here: another tab's, or the one the database had. */
  const swap = (text: string) => {
    if (engine.editing() >= 0) engine.edit(-1);
    try { engine.work_load(text); } catch { return; }
    newer(); buttons(); say(); changed(); kick();
  };
  let saidUnread = 0;
  /** What a newer version of the app made is kept, not shown: said, the once. */
  const newer = () => {
    const n = engine.work_unread();
    if (n > saidUnread) toast(`${n === 1 ? "One thing" : `${n} things`} here ${n === 1 ? "was" : "were"} made by a newer version of this app: kept, and not shown.`, 7000);
    saidUnread = n;
  };
  const kept = keeper({
    shelf: database(),
    small,
    channel: typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel("sbv2.work"),
    said: (s, why) => {
      if (s === "failed" && unkept.hidden) toast("What is made here is not being kept: the browser has no room for it. Save it as a session file.", 8000);
      unkept.hidden = s !== "failed";
      if (why) console.warn("the work was not kept", why);
    },
    other: swap,
  });
  addEventListener("beforeunload", e => { if (kept.state === "failed" && (JSON.parse(engine.work()) as unknown[]).length) e.preventDefault(); });
  const save = () => kept.save(engine.work_json());
  const after = () => { save(); buttons(); say(); changed(); kick(); };
  /** A locked feature refuses, in words: what it is called, and what would have been done to it. False if it is not locked. */
  const lockedSays = (id: number, to: string): boolean => {
    const m = (JSON.parse(engine.work()) as Made[]).find(f => f.id === id);
    if (!m?.locked) return false;
    toast(`${m.name} is locked: unlock it to ${to}.`, 4000);
    return true;
  };

  // a file opened ADDS to what is here, as one edit; what this app does not keep yet is said, not dropped in silence
  const open = (text: string, name: string): boolean => {
    // a cap design is not work to add: it goes to whoever keeps the design in use (cap.ts), a bad one included — it is refused there, in words
    if (engine.cap_is(text)) { document.dispatchEvent(new CustomEvent(CAP_FILE, { detail: { text, name } })); return true; }
    let r: { took?: number; left?: [string, number][]; why?: string };
    // a drawing is read as a drawing; anything else as a session
    const drawing = /\.dxf$/i.test(name) || /^\s*0\s*\r?\n\s*SECTION\b/.test(text);
    const table = /\.(csv|txt)$/i.test(name);
    try { r = JSON.parse(drawing ? engine.work_open_dxf(text, name) : table ? engine.work_open_csv(text, name) : engine.work_open(text)) as typeof r; } catch { r = { why: "not a session file" }; }
    // (the views and the tours a session was saved with come with it)
    const also = drawing || table ? "" : takeCarried(text);
    const left = (r.left ?? []).map(([what, n]) => `${n} ${what}`).join(", ");
    if (also && !r.took) { toast(`Opened ${also} from ${name}`, 3200); return true; }
    if (r.why || !r.took) {
      toast(r.why ? `${name}: ${r.why}` : left ? `${name}: nothing this app keeps yet (${left})` : `${name}: no features in it`, 5000);
      return false;
    }
    after();
    toast(`Opened ${r.took}${also ? `, ${also}` : ""} from ${name}` + (left ? ` · left: ${left}` : ""), left ? 6000 : 2600);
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
    typing = false; reads = ""; dir = null;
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
  /** The same for a body of water's first discharge: the worker lays out the conduit chain and runs on from its end. */
  const dischargeFrom = async (id: string, name: string): Promise<number> => {
    tracing++;
    say();
    let landed = 0;
    try {
      const run = await compute.run<{ pts: [number, number][]; flow: { length_ft: number; pipe_ft: number }; chain: { words: string } }>({ kind: "discharge", id, broken: water.broken });
      landed = engine.work_add_flow(JSON.stringify({ ...run, name }));
      const ft = (v: number) => `${Math.round(v).toLocaleString("en-US")} ft`;
      if (landed) toast(`${run.chain.words.replace(/^./, c => c.toUpperCase())}: ${ft(run.flow.pipe_ft)} in pipes, ${ft(run.flow.length_ft)} over the ground after`);
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      toast(why.charAt(0).toUpperCase() + why.slice(1));
    }
    tracing--;
    after();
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
    if (tool && engine.tool_back()) { aimed(); say(); kick(); return; }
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
    // (this listener is ahead of the gate's own: behind a gate that is up, a key is nobody's)
    if (typingIn(e) || gateUp()) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === "z") { (e.shiftKey ? redo : undo)(); e.preventDefault(); }
    else if (mod && k === "y") { redo(); e.preventDefault(); }
    else if (mod || e.altKey) return;
    // a key that begins a number, with a tool in hand that takes one: it is typed in the tool's line.
    // (So with such a tool in hand these are not the view's keys: 3 does not tilt it and - does not zoom out.)
    else if (/^[0-9.@-]$/.test(e.key) && engine.editing() < 0 && (POINTS.has(tool) || ((tool === "rotate" || tool === "offset") && e.key !== "@"))) { startTyping(e.key); e.preventDefault(); e.stopPropagation(); }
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
    else if (k === "backspace" && tool !== RAINDROP && tool !== BOUNDARY) { if (engine.tool_back()) { aimed(); say(); kick(); } e.preventDefault(); }
  }, true);

  // Alt held: aim at the ground itself, not at the nearest vertex
  addEventListener("keydown", e => { if (e.key === "Alt") engine.set_snap(false); });
  addEventListener("keyup", e => { if (e.key === "Alt") engine.set_snap(true); });
  addEventListener("blur", () => engine.set_snap(true));

  // Shift held: the next point is held to a bearing from the last (the engine's `set_ortho`). It is read
  // from the pointer's own events — while it moves with no button down, and on the click that places the
  // point — so a Shift-DRAG is still the hand that turns the view (input.ts), and nothing is held then.
  // These listen first: the tool is aimed after them, by the listeners that move and click it.
  const hold = (on: boolean) => { if (on !== shift) { shift = on; engine.set_ortho(on); } };
  let stood: [number, number] | null = null;
  const seen = (e: PointerEvent) => {
    const r = canvas.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    // a browser says the pointer moved when it is the page that did (a line opening under it to be typed in): the hand is
    // still, and what the sketch was left on stays
    if (tool && e.isTrusted && e.type === "pointermove" && e.pointerType === "mouse" && stood && stood[0] === x && stood[1] === y && !e.buttons && !pressed && !e.shiftKey) { ptr = [x, y]; e.stopImmediatePropagation(); return; }
    ptr = stood = [x, y]; pressed = e.type === "pointerup" ? false : e.buttons !== 0; hold(e.shiftKey);
  };
  for (const type of ["pointermove", "pointerdown", "pointerup"] as const) canvas.addEventListener(type, seen, true);
  canvas.addEventListener("pointerleave", () => { ptr = null; });
  // The key itself, with the pointer still: pressed, the sketch goes to the bearing at once. Let go, the
  // sketch stays where it is until the pointer moves — so a distance typed next goes along the bearing
  // (a number cannot be typed with Shift down). Shift pressed in a typed line is an @ or a <: it holds nothing.
  const shifted = (e: KeyboardEvent) => {
    if (e.key !== "Shift") return;
    const down = e.type === "keydown";
    if (gateUp() || (down && typingIn(e))) return;
    hold(down);
    if (down && !e.repeat && reaim()) { say(); kick(); }
  };
  addEventListener("keydown", shifted);
  addEventListener("keyup", shifted);
  addEventListener("blur", () => hold(false));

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
  let shown = "";
  try {
    const was = small.get();
    if (was) { engine.work_load(was.text); shown = was.text; newer(); }
  } catch {
    // (a text that is not one is put by, not written over: it is somebody's work)
    try { const was = small.get(); if (was) localStorage.setItem(`${STORE}.bad`, was.text); } catch { /* nor can it be read */ }
  }
  // the database has the same, or more: work too large for the small store is only there
  void kept.first.then(k => {
    if (!k || k.text === shown) return;
    const mine = engine.work_json();
    const made = mine !== shown && (JSON.parse(engine.work()) as unknown[]).length > 0 ? mine : "";
    swap(k.text);
    // (what was made in the moment before it was read is added to it)
    if (made && !shown) { engine.work_open(made); after(); }
  });
  buttons();
  // a shape that was being drawn when the page went is in hand again
  try {
    const s = JSON.parse(sessionStorage.getItem(SKETCH) ?? "null") as { tool: string; pts: number[]; at: number } | null;
    if (s && KEPT_SKETCH.has(s.tool) && Date.now() - s.at < 3600_000 && s.pts.length >= 2 && s.pts.every(Number.isFinite)) {
      take(s.tool);
      for (let i = 0; i + 1 < s.pts.length; i += 2) engine.tool_click_world(s.pts[i]!, s.pts[i + 1]!, 0);
      say();
      toast(`The ${s.tool} you were drawing is still in hand: ${s.pts.length / 2} point${s.pts.length > 2 ? "s" : ""}.`, 5000);
    }
  } catch { /* nothing was being drawn */ }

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
    edit(id) { tool = ""; opOf = 0; if (!engine.edit(id)) lockedSays(id, "change its shape"); buttons(); say(); kick(); },
    op(what, id) {
      if (what === "explode" || what === "join") {
        if (lockedSays(id, what === "explode" ? "take it apart" : "join it")) return;
        const n = what === "explode" ? engine.work_explode(id) : engine.work_join(id);
        if (what === "explode") toast(n ? `Taken apart into ${n} lines.` : "Nothing to take apart.");
        else toast(n > 1 ? `${n} lines joined into one.` : n === 1 ? "No other line ends where this one does." : "Not a line to join.");
        if (n > (what === "join" ? 1 : 0)) after();
        return;
      }
      const ok = engine.op(what, id, NaN);
      tool = ok ? what : "";
      opOf = ok ? id : 0;
      if (!ok && !lockedSays(id, `${what} it`)) toast(`That cannot be ${what === "copy" ? "copied" : what === "offset" ? "offset" : what + "d"}.`);
      buttons(); say(); kick();
    },
    setText(id, words) { if (engine.work_set_text(id, words)) after(); else lockedSays(id, "change its words"); },
    setDim(id, off) { if (engine.work_set_dim(id, off)) after(); else lockedSays(id, "move its line"); },
    click(x, y) {
      if (engine.editing() >= 0) return;
      if (tool === RAINDROP) { void drop(x, y); return; }
      if (tool === BOUNDARY) { trace(x, y); return; }
      if (tool === "text" && !typed.value.trim()) { toast("Type the words first."); typed.focus(); return; }
      const was = opOf;
      const r = engine.tool_click(x, y);
      aimed();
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
    move(x, y) { if (engine.editing() >= 0 || tool === RAINDROP || tool === BOUNDARY) return; engine.tool_move(x, y); aimed(); say(); kick(); },
    finish() { if (engine.editing() < 0) finish(); },
    back() { const took = !!tool && tool !== RAINDROP && tool !== BOUNDARY && engine.tool_back(); if (took) { say(); kick(); } return took; },
    stop() { if (engine.editing() >= 0) { engine.edit(-1); buttons(); say(); kick(); } else if (tool) take(tool); },
    made: () => JSON.parse(engine.work()) as Made[],
    remove(id) { if (engine.work_remove(id)) after(); else lockedSays(id, "delete it"); },
    rename(id, name) { if (engine.work_rename(id, name)) after(); },
    session: () => withCarried(engine.work_session()),
    saveFile,
    versions: () => kept.versions(),
    kept: () => ({ state: kept.state, at: kept.at }),
    async goBack(at) {
      const text = await kept.version(at);
      if (!text) { toast("That version cannot be read."); return false; }
      const here = (JSON.parse(engine.work()) as unknown[]).length;
      if (here) engine.work_clear();
      const r = JSON.parse(engine.work_open(text)) as { took?: number };
      after();
      toast(`${r.took ?? 0} thing${r.took === 1 ? "" : "s"} as they were ${ago(Date.now() - at)}${here ? " · undo twice for what was here" : ""}`, 5000);
      return true;
    },
    dropAt: (x, y, opts) => dropAt(x, y, false, opts),
    dischargeFrom,
    clearRuns() {
      const ids = (JSON.parse(engine.work()) as Made[]).filter(m => m.kind === "raindrop").map(m => m.id);
      const n = ids.length ? engine.work_remove_many(new Float64Array(ids), ids.length === 1 ? "water route" : "water routes") : 0;
      if (n) after();
      return n;
    },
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
      aimed();
      if (r > 0) {
        if (was) { tool = ""; opOf = 0; }
        if (tool === "text") { typed.value = ""; engine.tool_words(""); }
        after();
        if (was) api.onMade(r);
      } else { say(); kick(); }
    },
    moveWorld(x, y, reach) { if (engine.editing() >= 0 || tool === RAINDROP || tool === BOUNDARY) return; engine.tool_move_world(x, y, reach); aimed(); say(); kick(); },
    open,
  };
  return api;
}
