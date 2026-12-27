// The view, kept and gone back to: where it was at the last visit, the views
// saved under a name, the standard ones a drawing board has, a turn about the
// target, and the view as a picture. All of it is under Start, in the panel.
//
// What is believed of a kept view is decided in viewstore.ts (pure, tested in
// node); this file is the page around it. Everything moves through the rig the
// engine already has (`fly`): nothing here is a second camera.

import type { Engine } from "./pkg/sbmm_web.js";
import { signPast } from "./past.ts";
import type { Stream } from "./stream.ts";
import { type Tours, attachTours } from "./tours.ts";
import { added } from "./tourstore.ts";
import { carry } from "./carry.ts";
import { type Named, type Pose, type Site, LOW_DEG, MOST, STAND_FT, STANDARD, nextName, readPose, readViews, record, same, turned, urlPose, viewsOf, withView, writeViews, PLAN_DEG, NAME_MAX } from "./viewstore.ts";

const VIEW = "sbv2.view.v1";
const VIEWS = "sbv2.views.v1";
/** The kept view is written no more often than this, and this long after the view last moved. */
const WRITE_MS = 900;
/** Once round, in seconds; and the tilt a plan view is brought to first (the rig's own 3D tilt), in degrees. */
const ROUND_S = 24;
const ROUND_TILT = 37.8;
const MARK = "Mo Sharif - Jacobs 2026";
/** The standard views' keys, by where the key is and not what it types: 3 is plan-or-3D already, so south is Shift+3. */
const KEYS: Record<string, string> = { Digit1: "top", Digit2: "n", Digit4: "e", Digit5: "w", Digit6: "iso" };

const store = {
  get(k: string): string | null { try { return localStorage.getItem(k); } catch { return null; } },
  set(k: string, v: string): void { try { localStorage.setItem(k, v); } catch { /* a full or private store: the view is still where it is */ } },
  del(k: string): void { try { localStorage.removeItem(k); } catch { /* nothing to forget */ } },
};

export type Views = {
  /** A frame was drawn: the view may have moved. */
  frame(): void;
  /** How the opening view was chosen: named in the address, kept from the last visit, or neither (the whole site). */
  readonly opened: "url" | "kept" | "";
  /** Down to where a first visit begins, from above it: done as the gate opens. Nothing for a view that was asked for or kept. */
  arrive(): void;
  list(): Named[];
  /** Keep the view under a name (none: the next "View n"). Answers "" or why not. */
  save(name?: string): string;
  go(name: string): boolean;
  remove(name: string): boolean;
  /** One of the standard views, by its id (`top`, `n`, `e`, `s`, `w`, `iso`). */
  standard(id: string): boolean;
  /** Start the turn about the target, or stop it. True if it is now turning. */
  round(): boolean;
  turning(): boolean;
  /** The view as it stands, as a PNG (a data URL), its corner signed; "" if it cannot be read. */
  picture(): string;
  /** The view as it stands, a place stood on included: what is kept of it under a name, and what a link says. */
  pose(): Pose;
  tours: Tours;
};

/** Where a first visit draws back to, and where it waits: where the login's scene comes down. */
const ARRIVAL: Pose = { x: 6371950, y: 2128200, az: 246, el: 15, range: 3900 }, CLOSE: Pose = { x: 6371950, y: 2128200, az: 246, el: 15, range: 2400 };

/** Whose a picture is, in its corner: `k` is its pixels to one of the page's. */
export function sign(g: CanvasRenderingContext2D, w: number, h: number, k: number): void {
  g.font = `600 ${Math.round(13 * k)}px system-ui, sans-serif`;
  g.textAlign = "right";
  g.fillStyle = "rgba(0,0,0,0.55)";
  g.fillText(MARK, w - 9 * k, h - 9 * k);
  g.fillStyle = "rgba(255,255,255,0.8)";
  g.fillText(MARK, w - 10 * k, h - 10 * k);
  // (and which photograph the ground wears, where it is not the survey's own)
  signPast(g, w, h, k);
}

export function attachViews(canvas: HTMLCanvasElement, engine: Engine, kick: () => void, o: { stream: Stream; hold(on: boolean): void; busy(): boolean; lead(e: HTMLElement): void; site: number[] | null; url: string | null; say(text: string, ms?: number): void; link?: (() => Promise<void>) | undefined; /** Whether the machine can draw the site standing as it is opened: a first visit then arrives over the lake, not on a map. */ stands: boolean }): Views {
  const seen = (): Pose => { const [x = 0, y = 0, , az = 0, el = 90, range = 1] = engine.camera(); return { x, y, az, el, range }; };
  /** On foot, the view is the place one stands on and where one looks; from up in the air, the ground looked at from there. */
  const pose = (): Pose => {
    const w = engine.walk();
    if (w[0] !== 2) {
      // (a tour held at eye level is stood there too, though nobody has got down from it)
      const p = seen(), r = Math.PI / 180, ahead = p.range * Math.cos(p.el * r);
      return p.el >= LOW_DEG ? p : { x: p.x - Math.sin(p.az * r) * ahead, y: p.y - Math.cos(p.az * r) * ahead, az: p.az, el: p.el, range: STAND_FT, stand: true };
    }
    const [, z = 0, az = 0, el = 0, , , up = 0, , x = 0, y = 0] = w;
    const p = up > 8 && el > LOW_DEG ? engine.pick(canvas.clientWidth / 2, canvas.clientHeight / 2) : [];
    if (p.length) return { x: p[0]!, y: p[1]!, az, el, range: Math.hypot(p[0]! - x, p[1]! - y, z + up - p[2]!) };
    return { x, y, az, el, range: STAND_FT, stand: true };
  };
  // the engine opens on the whole site: that pose is "home", and the measure of what a view of this site is
  const home = seen();
  const box = (o.site && o.site.length === 4 && o.site.every(Number.isFinite) ? o.site : [home.x - home.range, home.y - home.range, home.x + home.range, home.y + home.range]) as Site["box"];
  const site: Site = { box, far: home.range };

  // ---- the view remembered: put back at once, with no flight, before the page's loop has drawn a frame of this visit
  let opened: Views["opened"] = "";
  const named = urlPose(o.url, site);
  const was = named === "home" ? null : named ?? readPose(store.get(VIEW), site);
  if (named) opened = "url";
  else if (was) opened = "kept";
  if (was?.stand) engine.walk_start(was.x, was.y, was.az, was.el, 0);
  else if (was) engine.fly(was.x, was.y, was.az, was.el, was.range, 0);
  // a first visit arrives from the east, as the gate's own scene looks: the mine and its impoundment, Clear Lake, Mount Konocti
  const first = o.url === "arrive" || (!named && !was && o.stands);
  const over = (from: Pose): Pose => {
    const panel = document.getElementById("layers"), [, , , , , now = 1, ftPx = 1] = engine.camera(), a = (from.az * Math.PI) / 180;
    const aside = (!panel || panel.hidden || innerWidth <= 700 ? 0 : panel.offsetWidth / 2) * (ftPx / now) * from.range;
    return { ...from, x: from.x - Math.cos(a) * aside, y: from.y + Math.sin(a) * aside };
  };
  const arrive = (seconds: number) => {
    const p = over(ARRIVAL);
    engine.fly(p.x, p.y, p.az, p.el, p.range, seconds);
    kick();
  };
  let above = first;
  // (the panel is no part of it: the gate's own scene comes down to exactly here — login.scene.ts LANDING, which a check
  // holds it to — so what fades in under the last of its points is the same hills in the same place)
  if (first) engine.fly(CLOSE.x, CLOSE.y, CLOSE.az, CLOSE.el, CLOSE.range, 0);
  /** The view as the store was last brought up to date with (as it is written: a record's own rounding is all that counts as the same view). */
  let last = JSON.stringify(record(seen()));
  let timer = 0;
  const keep = () => {
    timer = 0;
    // (a place stood on is a visit and not where the view is: what is remembered is the view it was gone to from; nor is a tour)
    if (above || engine.walk().length || tours.active() || tours.recording()) return;
    const now = seen(), text = JSON.stringify(record(now));
    if (text === last) return;
    last = text;
    // what a visit opens on anyway is kept as no record at all
    if (same(now, o.stands ? over(ARRIVAL) : home)) store.del(VIEW);
    else store.set(VIEW, text);
  };
  const frame = () => { if (!timer) timer = window.setTimeout(keep, WRITE_MS); };
  // a page closed within that second still leaves where it was
  addEventListener("pagehide", () => { if (timer) { clearTimeout(timer); keep(); } });

  // ---- the turn about the target
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  let turn: { raf: number; t0: number; az: number; el0: number; el1: number } | null = null;
  const halt = (e: Event) => {
    // its own button stops it by being pressed: the press must not stop it first and the click start it again
    if (roundBtn.contains(e.target as Node) && (e.type !== "keydown" || (e as KeyboardEvent).key === "Enter" || (e as KeyboardEvent).key === " ")) return;
    stopRound();
  };
  const stopRound = () => {
    if (!turn) return;
    cancelAnimationFrame(turn.raf);
    turn = null;
    for (const t of ["pointerdown", "wheel", "keydown"]) removeEventListener(t, halt, true);
    roundBtn.setAttribute("aria-pressed", "false");
  };
  const round = (): boolean => {
    if (turn) { stopRound(); return false; }
    if (calm.matches) { o.say("Reduced motion is on: the view is not turned.", 3200); return false; }
    if (engine.walk().length) engine.walk_stop(0);
    const p = seen();
    turn = { raf: 0, t0: performance.now(), az: p.az, el0: p.el, el1: p.el > PLAN_DEG ? ROUND_TILT : p.el };
    const step = (now: number) => {
      if (!turn) return;
      const s = (now - turn.t0) / 1000;
      // a plan view tilts as the turn begins: straight down, a turn shows nothing a compass does not
      const k = Math.min(1, s / 1.6), tilt = turn.el0 + (turn.el1 - turn.el0) * k * k * (3 - 2 * k);
      engine.fly(NaN, NaN, turn.az + 360 * turned(s / ROUND_S), tilt, NaN, 0);
      kick();
      if (s >= ROUND_S) { stopRound(); return; }
      turn.raf = requestAnimationFrame(step);
    };
    // any hand on the view ends it: a pointer, the wheel, a key
    for (const t of ["pointerdown", "wheel", "keydown"]) addEventListener(t, halt, { capture: true, passive: true });
    roundBtn.setAttribute("aria-pressed", "true");
    turn.raf = requestAnimationFrame(step);
    return true;
  };

  // ---- the views with a name
  const list = (): Named[] => readViews(store.get(VIEWS), site);
  const put = (l: Named[]) => { if (l.length) store.set(VIEWS, writeViews(l)); else store.del(VIEWS); paint(); };
  const flyTo = (p: Pose) => {
    stopRound();
    const secs = calm.matches ? 0 : NaN;
    if (p.stand) { const why = engine.walk_start(p.x, p.y, p.az, p.el, secs); if (why) o.say(why, 3600); } else engine.fly(p.x, p.y, p.az, p.el, p.range, secs);
    kick();
  };
  const save = (name?: string): string => {
    const l = list();
    const r = withView(l, name?.trim() ? name : nextName(l), pose());
    if (r.why) { o.say(r.why, 3600); return r.why; }
    put(r.list);
    return "";
  };
  const go = (name: string): boolean => { const v = list().find(x => x.name === name); if (v) flyTo(v); return !!v; };
  const remove = (name: string): boolean => { const l = list(); const rest = l.filter(v => v.name !== name); if (rest.length === l.length) return false; put(rest); return true; };
  const standard = (id: string): boolean => {
    const v = STANDARD.find(s => s.id === id);
    if (!v) return false;
    stopRound();
    engine.fly(NaN, NaN, v.az, v.el, NaN, NaN);
    kick();
    return true;
  };

  // ---- the view as a picture: drawn now and read in the same task, signed in its corner as the report's figure is
  const drawn = (): HTMLCanvasElement | null => {
    try {
      engine.finish(performance.now(), 4);
      const c = document.createElement("canvas");
      c.width = canvas.width;
      c.height = canvas.height;
      const g = c.getContext("2d")!;
      g.drawImage(canvas, 0, 0);
      const k = canvas.width / Math.max(1, canvas.clientWidth);
      sign(g, c.width, c.height, k);
      return c;
    } catch { return null; }
  };
  const picture = (): string => { try { return drawn()?.toDataURL("image/png") ?? ""; } catch { return ""; } };
  const savePicture = () => {
    const c = drawn();
    if (!c) { o.say("The view could not be read as a picture.", 3600); return; }
    const p = pose();
    c.toBlob(blob => {
      if (!blob) { o.say("The view could not be read as a picture.", 3600); return; }
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = `sbmm_view_${new Date().toISOString().slice(0, 10)}_E${Math.round(p.x)}_N${Math.round(p.y)}.png`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    }, "image/png");
  };

  // ---- the views' part of the panel that begins things (Start)
  const el = document.createElement("section");
  el.id = "views";
  el.setAttribute("aria-label", "Views");
  const head = (text: string) => { const h = document.createElement("h3"); h.textContent = text; return h; };
  const std = document.createElement("div");
  std.className = "std";
  for (const v of STANDARD) {
    const b = document.createElement("button");
    b.dataset["view"] = v.id;
    b.textContent = v.label;
    const key = v.id === "s" ? "Shift+3" : Object.entries(KEYS).find(([, id]) => id === v.id)?.[0].slice(-1);
    b.title = `${v.title} (${key})`;
    b.onclick = () => standard(v.id);
    std.append(b);
  }
  const saved = document.createElement("div");
  saved.className = "saved";
  const form = document.createElement("form");
  const nameIn = document.createElement("input");
  nameIn.type = "text";
  nameIn.maxLength = NAME_MAX;
  nameIn.spellcheck = false;
  nameIn.autocomplete = "off";
  nameIn.setAttribute("aria-label", "A name for this view");
  const saveBtn = document.createElement("button");
  saveBtn.type = "submit";
  saveBtn.textContent = "Save";
  saveBtn.title = "Keep the view as it is under this name";
  form.append(nameIn, saveBtn);
  form.onsubmit = e => { e.preventDefault(); if (!save(nameIn.value)) nameIn.value = ""; };
  const acts = document.createElement("div");
  acts.className = "acts";
  const roundBtn = document.createElement("button");
  roundBtn.id = "flyRound";
  roundBtn.textContent = "Fly round";
  roundBtn.title = "Turn the view once about its target; any key or press stops it";
  roundBtn.setAttribute("aria-pressed", "false");
  roundBtn.onclick = () => void round();
  const pngBtn = document.createElement("button");
  pngBtn.id = "viewPng";
  pngBtn.textContent = "Picture";
  pngBtn.title = "Save the view as it stands as a PNG";
  pngBtn.onclick = savePicture;
  const filmBtn = document.createElement("button");
  filmBtn.id = "viewFilm";
  filmBtn.textContent = "Video";
  filmBtn.title = "Save the view turning once as a video file";
  filmBtn.onclick = () => { stopRound(); tours.stop(); void tours.record(); };
  acts.append(roundBtn, pngBtn, filmBtn);
  if (o.link) {
    const linkBtn = document.createElement("button");
    linkBtn.id = "viewLink";
    linkBtn.textContent = "Link";
    linkBtn.title = "Copy a link to what is on the view: where it looks from, the layers on it, the ground, and the open card";
    linkBtn.onclick = () => void o.link!();
    acts.append(linkBtn);
  }
  const made = document.createElement("div");
  made.className = "tours";
  el.append(head("Tours"), made, head("Saved views"), saved, form, head("This view"), acts, std);
  o.lead(el);
  const tours = attachTours(canvas, engine, o.stream, kick, { site, home, say: o.say, views: () => list(), pose, nextName: () => nextName(list()), sign, hold: o.hold, into: made, shut: () => {}, busy: o.busy });
  // the views go with the work in a session file, and come back out of one beside those that are here
  carry("views", {
    out: () => { const l = list(); return l.length ? JSON.parse(writeViews(l)) as unknown : undefined; },
    take: v => {
      const r = added(list(), viewsOf(v, site), MOST, n => writeViews([n]));
      if (r.took) put(r.list);
      return r.took ? `${r.took} saved view${r.took > 1 ? "s" : ""}` : "";
    },
  });

  function paint(): void {
    const l = list();
    saved.replaceChildren();
    if (!l.length) { const p = document.createElement("p"); p.textContent = "None saved."; saved.append(p); }
    for (const v of l) {
      const row = document.createElement("div");
      const g = document.createElement("button");
      g.className = "go";
      g.textContent = v.name;
      g.title = `E ${Math.round(v.x).toLocaleString("en-US")} N ${Math.round(v.y).toLocaleString("en-US")} · ${v.stand ? `on foot, looking ${Math.round(v.az)}°` : v.el > PLAN_DEG ? "plan" : `looking ${Math.round(v.az)}°, ${Math.round(v.el)}° down`}${v.stand ? "" : ` · from ${Math.round(v.range).toLocaleString("en-US")} ft`}`;
      g.onclick = () => go(v.name);
      const x = document.createElement("button");
      x.className = "x";
      x.textContent = "×";
      x.title = "Remove this view";
      x.setAttribute("aria-label", `Remove ${v.name}`);
      x.onclick = () => remove(v.name);
      row.append(g, x);
      saved.append(row);
    }
    nameIn.placeholder = nextName(l);
    tours.paint();
  }
  paint();

  // (on the document, where the gate's own listener is ahead of this one: a key behind the gate is never heard)
  document.addEventListener("keydown", e => {
    if (e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement).matches?.("input, textarea, select, [contenteditable]")) return;
    const id = e.code === "Digit3" ? (e.shiftKey ? "s" : "") : e.shiftKey ? "" : KEYS[e.code] ?? "";
    if (!id) return;
    standard(id);
    // (Shift+3 types "3" on some keyboards: it is south here, and must not also be plan-or-3D)
    e.preventDefault();
    e.stopPropagation();
  }, true);

  return { frame: () => { frame(); tours.frame(); }, pose, tours, arrive: () => { if (above) { above = false; arrive(calm.matches ? 0 : 3.6); } }, get opened() { return opened; }, list, save, go, remove, standard, round, turning: () => turn !== null, picture };
}
