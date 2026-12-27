// A boring's log as a sheet: the window that shows it at a scale.
//
// The card has the whole hole in one look. The sheet is the log as it is read:
// one inch to five feet (or ten, or twenty, or whatever the wheel has made it),
// the core, every stratum in the logger's words, and each thing that was
// measured on an axis of its own (logdraw.ts), the columns' names held still
// above while the log goes by under them. Down its left side is the whole hole,
// small, with what is in sight of it marked. Across its foot is everything the
// log says at the depth being pointed at, and that depth is marked on the hole
// in the ground.
//
// The scale is changed about the pointer: Ctrl and the wheel, or two fingers,
// and the depth under them stays under them.
//
// Compare stands two to six holes on ONE elevation datum, the highest ground at
// the top, with the horizons joined across: two logs read side by side at
// their own zeros say nothing about which contact is which.
//
// Nothing here is kept: a log is a chunk of the pack fetched when its hole is
// asked for, and the drawings are made from it each time.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { fmt, logCsv, type Hole } from "./borelog.ts";
import { assaysOf } from "./logassay.ts";
import { compareSvg, core, CORE_DEFS, drawLog, horizons, scaleSaid, type Assay, type Drawn } from "./logdraw.ts";
import { attachCursor, sayAt } from "./logview.ts";
import type { HoleMetals, MetalsTable, SoilTable } from "./metals.ts";
import { printHtml } from "./logprint.ts";
import { listOf, tried, tryAgain } from "./load.ts";

/** Feet to an inch a sheet can be drawn at (96 px to the inch). */
export const SCALES = [5, 10, 20] as const;
/** The most holes compared at once, and the fewest. */
export const MOST = 6;
/** The narrowest a sheet is drawn: a phone's; under this the window scrolls across it. */
const NARROWEST = 330;

const whole = (v: number): string => Math.round(v).toLocaleString("en-US");

/** The holes nearest one, itself first: what Compare opens on. */
export function nearest(of: string, all: { id: string; x: number; y: number }[], n: number): string[] {
  const me = all.find(h => h.id === of);
  if (!me) return [];
  return [...all].sort((a, b) => Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y)).slice(0, n).map(h => h.id);
}

export type LogSheet = {
  /** Open a hole's log; `prefix` is the pack key its layer's logs are under, `layer` the layer it is a feature of. */
  open(layer: string, prefix: string, id: string): Promise<void>;
  close(): void;
  /** What is shown, for a test: the hole, the view, the scale and the holes compared. */
  said(): { open: boolean; hole: string; view: "log" | "compare"; ft_per_in: number; datum: "depth" | "elev"; compared: string[]; /** The depth being pointed at. */ cursor: number | null };
  /** The open hole's printed sheet, as the document the Print button prints ("" with none open). */
  printed(): string;
};

/** The least and the most feet to an inch the wheel takes a sheet to. */
const NEAR = 1.5, FAR = 40;

export function attachLogSheet(engine: Engine, stream: Stream, kick: () => void): LogSheet {
  const el = document.createElement("aside");
  el.id = "logsheet";
  el.className = "glass";
  el.hidden = true;
  el.setAttribute("aria-label", "Boring log");
  el.innerHTML =
    `<header><b></b><span class="what"></span>`
    + `<span class="tabs" role="tablist"><button data-v="log" role="tab">Log</button><button data-v="compare" role="tab" title="Two to six holes on one elevation datum">Compare</button></span>`
    + `<span class="zoom"><button class="out" aria-label="Smaller" title="Smaller (Ctrl and the wheel, about the pointer)">−</button><select class="sc" aria-label="Scale" title="Feet of hole to an inch of sheet"></select><button class="in" aria-label="Larger" title="Larger (Ctrl and the wheel, about the pointer)">+</button></span>`
    + `<select class="dm" aria-label="Which ruler leads" title="Read by depth below ground, or by elevation"><option value="depth">by depth</option><option value="elev">by elevation</option></select>`
    + `<button class="csv" title="The strata, the drives, the readings, the lab values, the notes and the water record of this hole, as one table">CSV</button>`
    + `<button class="print" title="This hole's log as a printed sheet at one inch to five feet, on Letter pages (Print, or save as PDF)">Print</button>`
    + `<button class="close" aria-label="Close">×</button></header>`
    + `<p class="lead"></p><div class="pick"></div><div class="mid"><div class="over" aria-hidden="true"></div><div class="main"><div class="heads"></div><div class="body"></div></div></div><div class="reader" aria-live="polite"></div>`;
  document.body.append(el);
  const q = <T extends HTMLElement>(s: string) => el.querySelector<T>(s)!;
  const [name, what, leadP, pick, heads, body, over, read] = [q("b"), q(".what"), q(".lead"), q(".pick"), q(".heads"), q(".body"), q(".over"), q(".reader")];
  const [sc, dm] = [q<HTMLSelectElement>(".sc"), q<HTMLSelectElement>(".dm")];
  const paper = document.createElement("div");
  paper.className = "paper";

  /** `cmpFt` is the scale a comparison is drawn at, feet to an inch; 0 is fitted to the window. */
  let st: { layer: string; prefix: string; hole: Hole; assays: Assay[]; view: "log" | "compare"; ft: number; cmpFt: number; datum: "depth" | "elev"; cmp: string[]; turn: number } | null = null;
  let drawn: Drawn | null = null;
  /** The scales offered: a log's are the sheet's, and the one the wheel left it at; a comparison is also fitted to the window, at whatever scale that is. */
  const offer = (fit: boolean, value: number) => {
    const all: number[] = [...SCALES];
    if (value && !all.includes(value)) all.push(value);
    sc.replaceChildren(...(fit ? [new Option("to fit", "0")] : []), ...all.sort((a, b) => a - b).map(v => new Option(`1 in = ${scaleSaid(v)} ft`, String(v))));
    sc.value = String(value);
  };
  offer(false, SCALES[0]);
  /** Every hole of the layer and where it is: what Compare chooses from. */
  const places = (layer: string): { id: string; x: number; y: number }[] => {
    const names = JSON.parse(engine.feature_names(layer)) as string[], xy = engine.feature_points(layer);
    return names.map((id, i) => ({ id, x: xy[i * 2]!, y: xy[i * 2 + 1]! })).filter(p => Number.isFinite(p.x));
  };

  // ---- the depth cursor
  const cursor = attachCursor(paper, {
    drawn: () => (st?.view === "log" ? drawn : null), hole: () => st?.hole ?? null,
    tell: ft => {
      read.classList.toggle("on", ft !== null);
      if (ft === null || !st) { idle(); engine.unmark_down(); } else { sayAt(read, st.hole, ft, st.assays); engine.mark_down(st.hole.x, st.hole.y, ft); }
      kick();
    },
    show: y => { const top = y + paper.offsetTop - body.scrollTop; if (top < 40) body.scrollTop += top - 40; else if (top > body.clientHeight - 40) body.scrollTop += top - body.clientHeight + 40; },
  });
  /** What the foot says while nothing is pointed at: who drilled the hole and who logged it. */
  const idle = () => {
    const h = st?.hole;
    read.replaceChildren();
    if (!h || st!.view !== "log") return;
    const m = h.methods[0], p = document.createElement("p");
    p.className = "who";
    p.textContent = [`Drilled ${h.date_start}${h.date_end && h.date_end !== h.date_start ? ` to ${h.date_end}` : ""}, ${h.method_words.toLowerCase()}`, h.logger ? `logged by ${h.logger}${h.checked_by ? `, checked by ${h.checked_by}` : ""}` : "", [m?.driller, m?.contractor, m?.equipment].filter(Boolean).join(", ")].filter(Boolean).join(" · ");
    read.append(p);
  };

  // ---- the whole hole, small, and what is in sight of it
  let small = { h: 0, ppf: 1 };
  const paintOver = () => {
    if (!st || over.offsetParent === null) return;
    const h = st.hole, depth = h.depth || 1, H = over.clientHeight;
    small = { h: H, ppf: (H - 16) / depth };
    const y = (ft: number) => 8 + ft * small.ppf;
    const lines = horizons(h).filter(z => z.key !== "strata").map(z => `<path class="${z.key}" d="M3 ${y(z.ft).toFixed(1)}h28"/>`).join("");
    over.innerHTML = `<svg width="34" height="${H}" viewBox="0 0 34 ${H}"><defs>${CORE_DEFS}</defs>${core(h, { x: 12, w: 14, yOf: y, fine: true }).g}${lines}<rect class="seen" x="1" width="32" rx="3"/></svg>`;
    paintSeen();
  };
  const paintSeen = () => {
    const r = over.querySelector(".seen");
    if (!r || !drawn) return;
    const top = drawn.ftOf(body.scrollTop - paper.offsetTop), foot = drawn.ftOf(body.scrollTop - paper.offsetTop + body.clientHeight);
    const [a, b] = [Math.max(0, top), Math.min(drawn.bot, foot)];
    r.setAttribute("y", (8 + a * small.ppf - 2).toFixed(1));
    r.setAttribute("height", Math.max(8, (b - a) * small.ppf + 4).toFixed(1));
    r.setAttribute("visibility", a <= 0 && b >= drawn.bot ? "hidden" : "visible");
  };
  const goOver = (e: PointerEvent) => { if (!drawn || !(e.buttons & 1)) return; const r = over.getBoundingClientRect(); body.scrollTop = drawn.yOf((e.clientY - r.top - 8) / small.ppf) + paper.offsetTop - body.clientHeight / 2; };
  over.addEventListener("pointerdown", e => { over.setPointerCapture(e.pointerId); goOver(e); });
  over.addEventListener("pointermove", goOver);

  // ---- the log
  const wideNow = () => Math.max(NARROWEST, Math.floor(body.clientWidth - 24));
  const paintLog = () => {
    const s = st!;
    drawn = drawLog(s.hole, { w: wideNow(), ppf: 96 / s.ft, datum: s.datum, assays: s.assays, heads: false });
    what.textContent = `boring log · 1 in = ${scaleSaid(s.ft)} ft`;
    heads.innerHTML = drawn.heading;
    paper.style.width = `${drawn.w}px`;
    paper.querySelector("svg.sheet")?.remove();
    paper.insertAdjacentHTML("afterbegin", drawn.svg);
    if (paper.parentNode !== body) body.replaceChildren(paper);
    heads.scrollLeft = body.scrollLeft;
    cursor.redraw();
  };
  /** To another scale, the depth `y` px down the window staying where it is. */
  const scaleTo = (ft: number, y = body.clientHeight / 2) => {
    if (!st || !drawn || st.view !== "log") return;
    const held = drawn.ftOf(body.scrollTop - paper.offsetTop + y);
    st.ft = Math.max(NEAR, Math.min(FAR, ft));
    paintLog();
    body.scrollTop = drawn.yOf(held) + paper.offsetTop - y;
    paintSeen();
  };
  let glide = 0, goal = 0;
  /** The wheel asks for a scale, and the drawing goes there in a few frames. */
  const glideTo = (ft: number, y: number) => {
    goal = Math.max(NEAR, Math.min(FAR, ft));
    cancelAnimationFrame(glide);
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const step = () => {
      if (!st) return;
      const at = st.ft, next = still || Math.abs(Math.log(goal / at)) < 0.004 ? goal : at * Math.pow(goal / at, 0.38);
      scaleTo(next, y);
      if (next !== goal) glide = requestAnimationFrame(step); else offer(false, Math.round(st.ft * 100) / 100);
    };
    step();
  };
  body.addEventListener("wheel", e => {
    if (!(e.ctrlKey || e.metaKey) || st?.view !== "log") return;
    e.preventDefault();
    const now = goal && glide ? goal : st.ft;
    glideTo(now * Math.exp(Math.max(-60, Math.min(60, e.deltaY)) * 0.004), e.clientY - body.getBoundingClientRect().top);
  }, { passive: false });
  // two fingers on the sheet are its scale; one goes up and down it
  let pinch: { d: number; ft: number } | null = null;
  const apart = (t: TouchList) => Math.hypot(t[0]!.clientX - t[1]!.clientX, t[0]!.clientY - t[1]!.clientY);
  body.addEventListener("touchstart", e => { if (e.touches.length === 2 && st?.view === "log") pinch = { d: apart(e.touches), ft: st.ft }; }, { passive: true });
  body.addEventListener("touchmove", e => { if (!pinch || e.touches.length !== 2) return; e.preventDefault(); scaleTo(pinch.ft * pinch.d / Math.max(20, apart(e.touches)), (e.touches[0]!.clientY + e.touches[1]!.clientY) / 2 - body.getBoundingClientRect().top); }, { passive: false });
  body.addEventListener("touchend", e => { if (pinch && e.touches.length < 2) { pinch = null; if (st) offer(false, Math.round(st.ft * 100) / 100); } });
  const nudge = (k: number) => { if (!st) return; if (st.view === "log") glideTo((goal && glide ? goal : st.ft) * k, body.clientHeight / 2); else { st.cmpFt = Math.max(NEAR, Math.min(FAR, (st.cmpFt || shownFt) * k)); void paint(); } };
  let shownFt: number = SCALES[1];
  q<HTMLButtonElement>(".zoom .in").onclick = () => nudge(1 / 1.4);
  q<HTMLButtonElement>(".zoom .out").onclick = () => nudge(1.4);

  /** What the hole says at the top of its sheet: each horizon in its own colour, and what of the log does not agree. */
  const paintLead = (h: Hole) => {
    leadP.replaceChildren();
    const put = (cls: string, k: string, v: string, more = "") => { const e = document.createElement("span"); e.className = `f ${cls}`; e.append(`${k} `, Object.assign(document.createElement("b"), { textContent: v }), more ? ` ${more}` : ""); leadP.append(e); };
    const all = horizons(h), c = h.contacts;
    put("native", "native contact", c.native_contact == null ? "not stated" : `${fmt(c.native_contact, 1)} ft`, c.native_contact == null ? "" : all.find(z => z.key === "native")?.note ?? "");
    const s = all.find(z => z.key === "strata");
    if (s) put("strata", "waste ends", `${fmt(s.ft, 1)} ft`, "by the strata");
    put("rock", "bedrock", c.bedrock_top == null ? "not reached" : `${fmt(c.bedrock_top, 1)} ft`);
    const w = all.find(z => z.key === "water");
    put("water", "groundwater", w ? `${fmt(w.ft, 1)} ft` : h.water ? "not met" : "not recorded", w && h.water?.perched ? "perched" : "");
    put("foot", "drilled to", `${fmt(h.depth, 1)} ft`);
    if (h.elev != null) put("ground", "ground", `${fmt(h.elev, 1)} ft`);
    if (c.flags.length) { const e = document.createElement("span"); e.className = "f flag"; e.textContent = c.flags.join(" · "); leadP.append(e); }
  };

  const paint = async (): Promise<void> => {
    const s = st;
    if (!s) return;
    const turn = ++s.turn;
    name.textContent = s.hole.id;
    for (const b of el.querySelectorAll<HTMLButtonElement>(".tabs button")) b.setAttribute("aria-selected", String(b.dataset["v"] === s.view));
    el.dataset["view"] = s.view;
    dm.hidden = s.view !== "log";
    offer(s.view === "compare", s.view === "compare" ? s.cmpFt : s.ft);
    if (s.view === "log") {
      paintLead(s.hole);
      pick.replaceChildren();
      paintLog();
      idle();
      paintOver();
      return;
    }
    // compare: this hole and those chosen with it
    cursor.go(null);
    drawn = null;
    read.replaceChildren();
    const all = places(s.layer);
    if (s.cmp.length < 2) s.cmp = nearest(s.hole.id, all, Math.min(4, all.length));
    const got = await Promise.all(s.cmp.map(id => tried(stream.json<Hole>(s.prefix + id))));
    if (turn !== s.turn || s !== st) return;
    const holes = got.map(g => g.v).filter((h): h is Hole => !!h);
    const lost = s.cmp.filter((_, i) => got[i]!.why), why = got.find(g => g.why)?.why ?? "";
    what.textContent = `${holes.length} holes on one elevation datum`;
    leadP.replaceChildren();
    heads.replaceChildren();
    // the holes compared, each taken away with its ×; and one more by name
    pick.replaceChildren();
    for (const h of holes) {
      const chip = document.createElement("span");
      chip.className = "chip";
      chip.textContent = h.id;
      const x = document.createElement("button");
      x.textContent = "×";
      x.title = `Take ${h.id} out`;
      x.setAttribute("aria-label", x.title);
      x.disabled = holes.length <= 2;
      x.onclick = () => { s.cmp = s.cmp.filter(id => id !== h.id); void paint(); };
      chip.append(x);
      pick.append(chip);
    }
    // a hole asked for whose log did not come is said, not left out of the row as if it had not been asked for
    if (lost.length) pick.append(tryAgain(`${listOf(lost)}: ${lost.length === 1 ? "its log" : "their logs"} did not load`, why, () => paint()));
    if (holes.length < MOST) {
      const add = document.createElement("select");
      add.title = `Stand another hole beside them (${MOST} at most)`;
      add.setAttribute("aria-label", "Add a hole");
      add.append(new Option("add a hole…", ""));
      const me = all.find(p => p.id === s.hole.id);
      const rest = all.filter(p => !s.cmp.includes(p.id)).sort((a, b) => (me ? Math.hypot(a.x - me.x, a.y - me.y) - Math.hypot(b.x - me.x, b.y - me.y) : a.id.localeCompare(b.id)));
      for (const p of rest) add.append(new Option(me ? `${p.id} · ${whole(Math.hypot(p.x - me.x, p.y - me.y))} ft` : p.id, p.id));
      add.onchange = () => { if (add.value) { s.cmp.push(add.value); void paint(); } };
      pick.append(add);
    }
    if (holes.length < 2) { body.textContent = "Compare stands two to six logs on one elevation datum."; return; }
    // fitted to the window (no larger than the sheet's largest scale), or at the scale chosen and scrolled; either
    // way the scale said — here, in the list and in the drawing's own foot — is the scale it is drawn at
    const wide = body.clientWidth - 24;
    const c = s.cmpFt ? compareSvg(holes, { ppf: 96 / s.cmpFt, wide }) : compareSvg(holes, { ppf: 96 / SCALES[0], room: Math.max(260, body.clientHeight - 14), wide });
    body.innerHTML = c.svg;
    shownFt = c.ft_per_in;
    what.textContent = `${holes.length} holes on one elevation datum · 1 in = ${scaleSaid(c.ft_per_in)} ft`;
    if (!s.cmpFt) sc.options[0]!.textContent = `to fit · 1 in = ${scaleSaid(c.ft_per_in)} ft`;
    // a hole's name opens its own log
    for (const t of body.querySelectorAll<SVGTextElement>("text.who")) {
      const go = () => { const h = holes.find(x => x.id === t.dataset["hole"]); if (h) void turnTo(h); };
      t.addEventListener("click", go);
      t.addEventListener("keydown", e => { if (e.key === "Enter") go(); });
    }
  };

  /** What the laboratory found in a hole, where its layer has a table; it is not waited for. */
  const labFor = (s: NonNullable<typeof st>) => {
    const h = s.hole, key = (JSON.parse(engine.layers()) as { layers: { id: string; metals?: string | null }[] }).layers.find(l => l.id === s.layer)?.metals;
    if (key) void tried(stream.json<SoilTable | MetalsTable<HoleMetals>>(key)).then(g => { if (st !== s || s.hole !== h || !g.v) return; const a = assaysOf(g.v, h.id); if (!a.length) return; s.assays = a; if (s.view === "log") { const y = body.scrollTop; paintLog(); body.scrollTop = y; } });
  };
  const turnTo = async (h: Hole) => { if (!st) return; cursor.go(null); st.hole = h; st.assays = []; st.view = "log"; body.scrollTop = 0; await paint(); labFor(st); };

  /** Each asking for a log: one that comes after another was asked for, or after the sheet was put away, opens nothing. */
  let opening = 0;
  const api: LogSheet = {
    async open(layer, prefix, id) {
      const mine = ++opening;
      const got = await tried(stream.json<Hole>(prefix + id)), h = got.v;
      if (mine !== opening) return;
      cursor.go(null);
      if (!h) {
        // the sheet opens all the same, to say what it could not and to ask again
        st = null;
        drawn = null;
        el.hidden = false;
        document.body.classList.add("logsheeted");
        name.textContent = id;
        what.textContent = "boring log";
        for (const e of [leadP, pick, heads, over, read]) e.replaceChildren();
        body.replaceChildren(got.why ? tryAgain("The log did not load", got.why, () => api.open(layer, prefix, id)) : "This hole has no log.");
        return;
      }
      st = { layer, prefix, hole: h, assays: [], view: "log", ft: st?.ft ?? SCALES[0], cmpFt: st?.cmpFt ?? 0, datum: st?.datum ?? "depth", cmp: [], turn: 0 };
      dm.value = st.datum;
      el.hidden = false;
      document.body.classList.add("logsheeted");
      body.scrollTop = 0;
      await paint();
      labFor(st);
      kick();
    },
    close() {
      opening++;
      if (el.hidden) return;
      cursor.go(null);
      cancelAnimationFrame(glide);
      el.hidden = true;
      document.body.classList.remove("logsheeted");
      st = null;
      drawn = null;
      kick();
    },
    printed: () => sheetDoc(),
    said: () => ({ open: !el.hidden, hole: st?.hole.id ?? "", view: st?.view ?? "log", ft_per_in: st?.ft ?? SCALES[0], datum: st?.datum ?? "depth", compared: st?.view === "compare" ? [...st.cmp] : [], cursor: cursor.at() }),
  };

  q<HTMLButtonElement>(".close").onclick = () => api.close();
  for (const b of el.querySelectorAll<HTMLButtonElement>(".tabs button")) b.onclick = () => { if (st) { st.view = b.dataset["v"] === "compare" ? "compare" : "log"; body.scrollTop = 0; void paint(); } };
  sc.onchange = () => { if (!st) return; if (st.view === "compare") { st.cmpFt = Number(sc.value) || 0; void paint(); } else { cancelAnimationFrame(glide); glide = 0; scaleTo(Number(sc.value) || SCALES[0], 0); offer(false, st.ft); } };
  dm.onchange = () => { if (st) { st.datum = dm.value === "elev" ? "elev" : "depth"; void paint(); } };
  q<HTMLButtonElement>(".csv").onclick = () => {
    if (!st) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([logCsv(st.hole)], { type: "text/csv" }));
    a.download = `${st.hole.id}_log.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  /** The open hole's log as a document to print: the current app's sheet, page for page. */
  const sheetDoc = (): string => {
    if (!st) return "";
    const lidar = (id: string) => { const z = id === st!.hole.id ? engine.ground_at(st!.hole.x, st!.hole.y) : NaN; return Number.isFinite(z) ? z : undefined; };
    return printHtml([st.hole], { lidar, assays: id => (id === st!.hole.id ? st!.assays : []) });
  };
  q<HTMLButtonElement>(".print").onclick = () => {
    const doc = sheetDoc();
    if (!doc) return;
    // printed from a frame of its own: no window to be blocked, and the page behind is not what prints
    const frame = document.createElement("iframe");
    frame.setAttribute("aria-hidden", "true");
    frame.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden";
    frame.onload = () => {
      const w = frame.contentWindow;
      if (!w) return;
      w.onafterprint = () => frame.remove();
      w.focus();
      w.print();
      // a browser that tells nothing of the print being done: the frame goes with the next sheet, or the page
      setTimeout(() => frame.remove(), 120_000);
    };
    frame.srcdoc = doc;
    document.body.append(frame);
  };
  // the names follow the log sideways, and what is in sight is marked on the small one; the sheet is drawn again when
  // the window's own size changes
  body.addEventListener("scroll", () => { heads.scrollLeft = body.scrollLeft; paintSeen(); });
  let [wide, high] = [0, 0];
  new ResizeObserver(() => { const [w, h] = [body.clientWidth, body.clientHeight]; if (!el.hidden && (Math.abs(w - wide) > 8 || Math.abs(h - high) > 8)) { [wide, high] = [w, h]; void paint(); } }).observe(body);
  // Escape closes the front-most thing, and this is in front while it is open
  document.addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && !(e.target instanceof HTMLInputElement)) { api.close(); e.stopPropagation(); } }, true);
  return api;
}
