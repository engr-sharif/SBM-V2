// Earthworks on a shape of the user's: a pad graded on an area, and
// cross-sections along a line.
//
// The worker works both out (the current app's kernels, built the way it
// builds them); this is what is shown of them. A pad: its numbers on the
// area's card, with its elevation, its side slopes and its fall to change and a
// button that finds the elevation at which cut and fill balance (which moves it
// bodily: the fall stays), and on the view the line
// where its slopes meet the ground and the contours of the graded surface.
// Sections: a drawer across the foot of the view with a small drawing a
// station, all at one vertical scale, and on the view the line each was cut on;
// under the ground in them, the design the pack has there, or a pad or a surface
// of EA's asked for by name (against.ts).
//
// What is drawn and written here is made by the pure functions at the top,
// which node tests; the rest is the page.

import { DRAWER } from "./table.ts";
import { passing } from "./died.ts";
import { tried, tryAgain, whyOf } from "./load.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Compute } from "./compute.ts";
import { typingIn } from "./typing.ts";
import { askOf, boxOf, choices, fillChoices, capNow, padsNow, rose, type Listed } from "./against.ts";

type XY = [number, number];
export type Pad = {
  rows: [string, string][]; note: string; z: number; cut_yd3: number; fill_yd3: number; net_yd3: number;
  rim: { lo: number; hi: number; mean: number }; balanced: boolean;
  /** Every line where the slopes meet the ground, the longest first: a pad half in cut and half in fill, or on broken ground, has more than one. */
  daylight: XY[][]; disturbed_ft2: number; contours: { pts: XY[]; level: number }[]; cell: number;
};
export type Station = { sta: number; x: number; y: number; nx: number; ny: number; ground: (number | null)[]; design?: (number | null)[]; cut_ft2?: number; fill_ft2?: number };
export type Sections = {
  rows: [string, string][]; note: string; stations: Station[]; offsets: number; off_step: number; half: number; total: number; interval: number;
  against: string | null; /** What stands above it and below it, in words: cut and fill to a design, above and below another survey. */ words?: [string, string] | null; cut_yd3: number | null; fill_yd3: number | null;
};
/** What is planned on a feature, as the store keeps it. */
export type PadPlan = { z: number; ratio: number; grade_pct: number; grade_dir: number };
export type SectionsPlan = { interval: number; width: number; /** What is drawn under the ground: nothing said, the design the pack has there; `none`; or a choice by name (against.ts). */ against?: string | null };
/** Lines and places for the engine to draw: not features, nothing kept. */
export type Notes = { lines: { pts: XY[]; name: string }[]; marks: { x: number; y: number; name: string }[] };

const ft1 = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** A station as a surveyor writes it: 150 ft along is 1+50. */
export function staLabel(s: number): string {
  const f = Math.round(Math.abs(s));
  return `${s < 0 ? "-" : ""}${Math.floor(f / 100)}+${String(f % 100).padStart(2, "0")}`;
}

/** A pad on the view: the daylight line named for the pad, and the graded
 *  surface's contours, every fifth one named with its level. */
export function padNotes(p: Pad, every = 5, fall = 0): Notes {
  const lines = p.daylight.filter(l => l.length >= 2).map((pts, i) => ({ pts, name: i === 0 ? `daylight · pad at ${ft1(p.z)} ft${fall ? `, falling ${fall} %` : ""}` : "" }));
  // a level is a whole number of feet when the contours are a foot apart; named where it is a multiple of `every`
  for (const c of p.contours) {
    if (c.pts.length < 2) continue;
    const whole = Math.abs(c.level - Math.round(c.level)) < 1e-6 && Math.round(c.level) % every === 0;
    lines.push({ pts: c.pts, name: whole ? `${Math.round(c.level).toLocaleString("en-US")}` : "" });
  }
  return { lines, marks: [] };
}

/** Sections on the view: the line each was cut on, named with its station. */
export function stationNotes(s: Sections): Notes {
  return {
    lines: s.stations.map(st => ({
      pts: [[st.x - st.nx * s.half, st.y - st.ny * s.half], [st.x + st.nx * s.half, st.y + st.ny * s.half]] as XY[],
      name: staLabel(st.sta),
    })),
    marks: [],
  };
}

/** The lowest and highest of a station's profiles; null if it has no ground at all. */
function span(st: Station): [number, number] | null {
  let lo = Infinity, hi = -Infinity;
  for (const v of [...st.ground, ...(st.design ?? [])]) if (v !== null) { lo = Math.min(lo, v); hi = Math.max(hi, v); }
  return lo <= hi ? [lo, hi] : null;
}

/** The height every station's drawing covers, feet: the tallest station's own
 *  range and a little air, so one foot is the same height in each of them. */
export function commonRange(s: Sections): number {
  let most = 0;
  for (const st of s.stations) { const r = span(st); if (r) most = Math.max(most, r[1] - r[0]); }
  return Math.max(4, Math.ceil(most * 1.15 + 1));
}

export const PLOT = { w: 264, h: 150, left: 40, right: 8, top: 20, bottom: 18 };

/** One station's drawing: the ground across it, the design under it where
 *  there is one, the cut between them shaded (and the fill, the other way),
 *  elevations up its left edge and offsets along its foot. `range` is the
 *  height it covers (`commonRange`), centred on the station's own middle. */
export function stationSvg(st: Station, s: Sections, range: number): string {
  const { w, h, left, right, top, bottom } = PLOT;
  const r = span(st);
  const head = `<svg xmlns="http://www.w3.org/2000/svg" class="xs" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" data-sta="${st.sta}">`;
  const title = `<text x="${left}" y="13" class="sta">${staLabel(st.sta)}</text>`;
  if (!r) return `${head}${title}<text x="${w / 2}" y="${h / 2}" text-anchor="middle" class="none">no ground here</text></svg>`;
  const mid = (r[0] + r[1]) / 2, zlo = mid - range / 2;
  const [pw, ph] = [w - left - right, h - top - bottom];
  const X = (i: number) => left + (i / (s.offsets - 1)) * pw;
  const Y = (z: number) => top + ph - ((z - zlo) / range) * ph;
  const f = (v: number) => v.toFixed(1);
  // a profile as the runs of it that have ground
  const path = (v: (number | null)[]) => {
    let d = "", pen = false;
    v.forEach((z, i) => { if (z === null) { pen = false; return; } d += `${pen ? "L" : "M"}${f(X(i))} ${f(Y(z))}`; pen = true; });
    return d;
  };
  let shade = "";
  if (st.design) {
    // between the two, a strip an offset wide: cut where the ground is above the design, fill where it is under
    let cut = "", fill = "";
    for (let i = 0; i + 1 < s.offsets; i++) {
      const [g1, g2, d1, d2] = [st.ground[i], st.ground[i + 1], st.design[i], st.design[i + 1]];
      if (g1 == null || g2 == null || d1 == null || d2 == null) continue;
      const quad = `M${f(X(i))} ${f(Y(g1))}L${f(X(i + 1))} ${f(Y(g2))}L${f(X(i + 1))} ${f(Y(d2))}L${f(X(i))} ${f(Y(d1))}Z`;
      if (g1 + g2 >= d1 + d2) cut += quad; else fill += quad;
    }
    shade = (cut ? `<path class="cut" d="${cut}"/>` : "") + (fill ? `<path class="fill" d="${fill}"/>` : "");
  }
  // elevations: three ticks at whole steps of the range
  const step = [1, 2, 5, 10, 20, 50, 100].find(t => range / t <= 4) ?? 200;
  let ticks = "";
  for (let z = Math.ceil(zlo / step) * step; z <= zlo + range; z += step) {
    ticks += `<line class="grid" x1="${left}" x2="${w - right}" y1="${f(Y(z))}" y2="${f(Y(z))}"/><text x="${left - 4}" y="${f(Y(z) + 3)}" text-anchor="end" class="tick">${z.toLocaleString("en-US")}</text>`;
  }
  const foot = [[0, `-${s.half}`], [(s.offsets - 1) / 2, "0"], [s.offsets - 1, `${s.half}`]] as const;
  const offs = foot.map(([i, t], k) => `<text x="${f(X(i))}" y="${h - 5}" text-anchor="${["start", "middle", "end"][k]}" class="tick">${t}</text>`).join("");
  const centre = `<line class="mid" x1="${f(X((s.offsets - 1) / 2))}" x2="${f(X((s.offsets - 1) / 2))}" y1="${top}" y2="${top + ph}"/>`;
  const [over, under] = s.words ?? ["cut", "fill"];
  const areas = st.cut_ft2 !== undefined
    ? `<text x="${w - right}" y="13" text-anchor="end" class="area">${st.cut_ft2 >= 0.05 ? `${over} ${ft1(st.cut_ft2)}` : ""}${st.cut_ft2 >= 0.05 && (st.fill_ft2 ?? 0) >= 0.05 ? " · " : ""}${(st.fill_ft2 ?? 0) >= 0.05 ? `${under} ${ft1(st.fill_ft2!)}` : ""}${st.cut_ft2 >= 0.05 || (st.fill_ft2 ?? 0) >= 0.05 ? " sq ft" : ""}</text>`
    : "";
  return `${head}${ticks}${centre}${shade}${st.design ? `<path class="design" d="${path(st.design)}"/>` : ""}<path class="ground" d="${path(st.ground)}"/>${title}${areas}${offs}</svg>`;
}

/** The sections as a table: a row an offset of a station. What the ground is drawn against is named in its column's
 *  heading: a design, or another survey of the same ground. */
export function sectionsCsv(s: Sections): string {
  const has = s.stations.some(st => st.design);
  let out = `station,station_ft,offset_ft,easting_ft,northing_ft,ground_ft${has ? (s.words?.[0] === "above" ? ",survey_ft" : ",design_ft") : ""}\n`;
  const n = (v: number | null | undefined) => (v == null ? "" : v.toFixed(2));
  for (const st of s.stations) {
    for (let i = 0; i < s.offsets; i++) {
      const off = -s.half + i * s.off_step;
      out += `${staLabel(st.sta)},${st.sta.toFixed(2)},${off.toFixed(1)},${(st.x + st.nx * off).toFixed(2)},${(st.y + st.ny * off).toFixed(2)},${n(st.ground[i])}${has ? `,${n(st.design?.[i])}` : ""}\n`;
    }
  }
  return out;
}

// ---------------------------------------------------------------- the page

export type Earth = {
  /** Put the Pad button on an area's card. `ring` is the area; `id` its feature's, when it is the user's own (the pad is then kept on it). */
  pad(ring: () => XY[], id: number | null, plan: PadPlan | undefined, acts: HTMLElement, table: HTMLElement, live: () => boolean): /** Whether this is the pad the card is showing: one changed from elsewhere (an undo) is not. */ { holds(p: PadPlan | undefined): boolean };
  /** Put the Sections button on a line's card. */
  sections(line: XY[], id: number, name: string, plan: SectionsPlan | undefined, acts: HTMLElement): void;
  /** Open the sections of a line (the drawer). */
  open(line: XY[], id: number, name: string, plan?: SectionsPlan): Promise<void>;
  /** Something the user has made changed: sections against a pad follow it, or say that it is gone. */
  follow(): void;
  /** The card has gone: what it drew on the view goes with it. */
  cardGone(): void;
  said(): { open: boolean; stations: number; against: string | null; interval: number; width: number; /** The daylight lines of the pad last worked out. */ daylight: number };
};

const INTERVALS = [10, 25, 50, 100, 200], WIDTHS = [50, 100, 200, 400];
const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export function attachEarth(engine: Engine, compute: Compute, kick: () => void, hooks: { changed(): void; say(text: string, ms?: number): void; keep(name: string, pts: XY[], closed: boolean): number; /** The surfaces the pack lists. */ surfaces(): Promise<Listed[] | null> }): Earth {
  const save = (name: string, text: string, type: string) => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([text], { type }));
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  // ---- the pad, on a card
  let padOn = false, padLines = 0;
  const draw = (owner: string, n: Notes | null) => { engine.set_notes(owner, n && n.lines.length ? JSON.stringify(n) : ""); kick(); };
  const pad: Earth["pad"] = (ring, id, plan, acts, table, live) => {
    const b = el("button", "", "Pad");
    b.title = "A pad graded on this area, level or falling: what it cuts and fills, and where its side slopes meet the ground";
    acts.append(b);
    const form = el("div", "pad");
    form.innerHTML =
      `<label>Pad at <input class="z" type="number" step="0.1" inputmode="decimal"> ft</label>` +
      `<label>Slopes <input class="r" type="number" step="0.5" min="0.25" max="20" inputmode="decimal">:1</label>` +
      `<label title="How much it falls across, per cent: 0 is level">Falls <input class="g" type="number" step="0.5" min="0" max="50" inputmode="decimal"> %</label>` +
      `<label class="to" title="The bearing it falls towards, degrees clockwise from north">towards <input class="b" type="number" step="5" inputmode="decimal">° <span class="rose"></span></label>` +
      `<button class="bal" title="Find the elevation at which what is cut is what is filled">Balance</button>` +
      `<button class="dl" title="Keep the line where the slopes meet the ground as an area of your own (every one, where there is more than one)">Keep daylight line</button>`;
    const [zin, rin] = [form.querySelector<HTMLInputElement>(".z")!, form.querySelector<HTMLInputElement>(".r")!];
    const [gin, bin] = [form.querySelector<HTMLInputElement>(".g")!, form.querySelector<HTMLInputElement>(".b")!];
    const toward = form.querySelector<HTMLElement>(".to")!, wind = form.querySelector<HTMLElement>(".rose")!;
    /** The fall as it is set: a bearing goes once round and no further. */
    const fall = () => ({ grade_pct: Math.abs(Number(gin.value)) || 0, grade_dir: ((((Number(bin.value) || 0) + (Number(gin.value) < 0 ? 180 : 0)) % 360) + 360) % 360 });
    const showFall = () => { const f = fall(); toward.hidden = !f.grade_pct; wind.textContent = rose(f.grade_dir); };
    const [bal, dl] = [form.querySelector<HTMLButtonElement>(".bal")!, form.querySelector<HTMLButtonElement>(".dl")!];
    const note = el("p", "note");
    const mine: HTMLElement[] = [];
    let last: Pad | null = null, turn = 0;
    const run = async (balance: boolean) => {
      const mineTurn = ++turn;
      const ask: Record<string, unknown> = { kind: "pad", ring: ring(), ratio: Number(rin.value) || 3, contours: 1, balance };
      if (!balance && zin.value.trim() !== "" && Number.isFinite(Number(zin.value))) ask["z"] = Number(zin.value);
      const tilt = fall();
      if (tilt.grade_pct) Object.assign(ask, tilt);
      bal.disabled = true;
      note.textContent = balance ? "Balancing…" : "Working it out…";
      let r: Pad | null = null, why = "";
      let again = false;
      try { r = await compute.run<Pad>(ask); } catch (e) { why = whyOf(e); again = passing(e); }
      if (mineTurn !== turn || !live()) return;
      bal.disabled = false;
      for (const e of mine.splice(0)) e.remove();
      if (!r) { note.replaceChildren(again ? tryAgain("No pad", why, () => run(balance)) : why); return; }
      last = r;
      zin.value = r.z.toFixed(2);
      for (const [k, v] of r.rows) { const [dt, dd] = [el("dt", "", k), el("dd", "", v)]; mine.push(dt, dd); table.append(dt, dd); }
      note.textContent = r.note;
      padOn = true;
      padLines = r.daylight.filter(l => l.length >= 3).length;
      draw("pad", padNotes(r, 5, tilt.grade_pct));
      // on the user's own area the pad is kept with it: the next visit opens on the same pad
      if (id !== null) {
        const kept: PadPlan = { z: r.z, ratio: Number(rin.value) || 3, grade_pct: tilt.grade_pct, grade_dir: tilt.grade_pct ? tilt.grade_dir : 0 };
        if (engine.work_plan(id, JSON.stringify({ pad: kept }))) { plan = kept; hooks.changed(); }
      }
    };
    const begin = () => {
      b.remove();
      rin.value = String(plan?.ratio ?? 3);
      zin.value = plan ? plan.z.toFixed(2) : "";
      gin.value = String(plan?.grade_pct ?? 0);
      bin.value = String(plan?.grade_dir ?? 0);
      showFall();
      table.after(form, note);
      void run(false);
    };
    b.onclick = begin;
    zin.onchange = rin.onchange = () => void run(false);
    gin.onchange = bin.onchange = () => {
      const f = fall();
      if (gin.value !== "" && Number(gin.value) < 0) { gin.value = String(f.grade_pct); bin.value = String(f.grade_dir); }
      showFall();
      // a level pad has no bearing: turning one changes nothing
      if (f.grade_pct || plan?.grade_pct) void run(false);
    };
    bal.onclick = () => void run(true);
    dl.onclick = () => {
      const rings = (last?.daylight ?? []).filter(r => r.length >= 3);
      if (!rings.length) { hooks.say("No daylight line to keep."); return; }
      if (rings.length === 1) { if (hooks.keep("Pad daylight", rings[0]!, true)) hooks.say("Kept as an area of your own."); return; }
      // several are one edit: one undo takes them all away again
      const from = (JSON.parse(engine.work()) as { name: string }[]).reduce((m, f) => { const k = /^Pad daylight (\d+)$/.exec(f.name); return k ? Math.max(m, Number(k[1])) : m; }, 0);
      const n = engine.work_add_areas(JSON.stringify(rings.map((pts, i) => ({ name: `Pad daylight ${from + i + 1}`, pts }))), "daylight lines");
      if (n) { kick(); hooks.changed(); hooks.say(`${n} kept as areas of your own.`); }
    };
    // a pad already planned on it is shown at once
    if (plan) begin();
    return { holds: p => (!p || !plan ? !p === !plan : Math.abs(p.z - plan.z) < 0.006 && p.ratio === plan.ratio && p.grade_pct === plan.grade_pct && p.grade_dir === plan.grade_dir) };
  };

  // ---- sections, in a drawer
  const box = el("aside", "glass");
  box.id = "xsec";
  box.hidden = true;
  box.setAttribute("aria-label", "Cross-sections along a line");
  box.innerHTML =
    `<header><b></b><span class="what"></span>` +
    `<label>Every <select class="iv" title="How far apart the sections stand, feet"></select></label>` +
    `<label>Wide <select class="wd" title="How wide each section is, feet"></select></label>` +
    `<label>Against <select class="ag" title="What is drawn under the ground: a design, or another survey of it"><option value="">the design there</option><option value="none">the ground alone</option></select></label>` +
    `<button class="csv" title="Every section's ground (and what it is against), a row an offset">CSV</button>` +
    `<button class="close" aria-label="Close">×</button></header><div class="draw"></div><p class="note"></p>`;
  document.body.append(box);
  const [bname, what] = [box.querySelector<HTMLElement>("b")!, box.querySelector<HTMLElement>(".what")!];
  const [iv, wd] = [box.querySelector<HTMLSelectElement>(".iv")!, box.querySelector<HTMLSelectElement>(".wd")!];
  const ag = box.querySelector<HTMLSelectElement>(".ag")!;
  const [body, foot] = [box.querySelector<HTMLElement>(".draw")!, box.querySelector<HTMLElement>(".note")!];
  for (const v of INTERVALS) iv.append(new Option(`${v} ft`, String(v)));
  for (const v of WIDTHS) wd.append(new Option(`${v} ft`, String(v)));
  let cur: { line: XY[]; id: number; name: string } | null = null;
  let got: Sections | null = null, xturn = 0;
  /** What there is to choose from here, and what the sections shown were asked against (a pad as it was then). */
  let ea: Listed[] | null = [], listed = false, asked = "";
  const offer = () => { if (cur) { const b = boxOf(cur.line), w = Number(wd.value) / 2; fillChoices(ag, choices(padsNow(engine), ea, [b[0] - w, b[1] - w, b[2] + w, b[3] + w], capNow(engine))); } };
  /** What is asked against, as the worker takes it: nothing said, `none`, or a choice by name — null when that is a pad that is gone. */
  const against = (): unknown => (ag.value === "" ? undefined : ag.value === "none" ? "none" : askOf(ag.value, padsNow(engine), capNow(engine)));
  const close = () => { box.hidden = true; document.body.classList.remove("xsected"); cur = null; got = null; xturn++; draw("xsec", null); engine.mark(NaN, NaN); };
  const cut = async () => {
    if (!cur) return;
    const mineTurn = ++xturn, at = cur;
    const [interval, width] = [Number(iv.value), Number(wd.value)];
    what.textContent = "cutting…";
    let r: Sections | null = null, why = "";
    const to = against();
    asked = JSON.stringify(to ?? null);
    try { r = await compute.run<Sections>({ kind: "sections", align: at.line, interval, width, ...(to ? { against: to } : {}) }); } catch (e) { why = whyOf(e); if (passing(e) && mineTurn === xturn) { got = null; what.textContent = ""; foot.textContent = ""; draw("xsec", null); body.replaceChildren(tryAgain("No sections", why, cut)); return; } }
    if (mineTurn !== xturn) return;
    got = r;
    if (!r) { what.textContent = why; body.replaceChildren(); foot.textContent = ""; draw("xsec", null); return; }
    what.textContent = r.rows.map(([k, v]) => (k === "Stations" || k === "Each" ? v : `${k.charAt(0).toLowerCase()}${k.slice(1)}: ${v}`)).join(" · ");
    foot.textContent = r.note;
    const range = commonRange(r);
    body.innerHTML = r.stations.map(st => stationSvg(st, r, range)).join("");
    draw("xsec", stationNotes(r));
    // the settings stay with the line
    if (engine.work_plan(at.id, JSON.stringify({ sections: { interval, width, against: ag.value || null } }))) hooks.changed();
  };
  const open: Earth["open"] = async (line, id, name, was) => {
    // (as the line has them now: its card may have been drawn before they were changed, or an undo since)
    const plan = (JSON.parse(engine.work()) as { id: number; sections?: SectionsPlan }[]).find(m => m.id === id)?.sections ?? was;
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "xsec" }));
    cur = { line, id, name };
    bname.textContent = name;
    const near = (list: number[], v: number) => list.reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a));
    iv.value = String(near(INTERVALS, plan?.interval ?? 50));
    wd.value = String(near(WIDTHS, plan?.width ?? 200));
    // (what it is against is kept by name: it has to be on the list to be chosen, and the list is the pack's to give)
    ag.value = "";
    offer();
    box.hidden = false;
    document.body.classList.add("xsected");
    const kept = plan?.against ?? "";
    if (!listed) {
      const mineTurn = xturn;
      // (a pack with none is not one whose list did not come)
      const list = await tried(hooks.surfaces());
      if (cur?.id !== id || mineTurn !== xturn) return;
      listed = !list.why;
      ea = list.why ? null : list.v ?? [];
      offer();
    }
    choose(kept);
    await cut();
  };
  /** Choose what the sections are against; what is not on the list — a pad that is gone, a surface that is not here — is said, and the ground is drawn alone. */
  const choose = (v: string) => {
    ag.value = v;
    if (ag.selectedIndex >= 0) return;
    ag.value = "none";
    hooks.say(v.startsWith("pad:") ? "The pad these sections were against is gone: the ground alone." : "The surface these sections were against is not here: the ground alone.", 5000);
  };
  /** The list made again. False where what was chosen is no longer on it (and is then said, and put away). */
  const offered = (): boolean => {
    const was = ag.value;
    offer();
    if (ag.selectedIndex >= 0) return true;
    choose(was);
    return false;
  };
  const follow = () => {
    if (box.hidden || !cur) return;
    const was = ag.value;
    if (!offered()) { void cut(); return; }
    if (was.startsWith("pad:") && JSON.stringify(against() ?? null) !== asked) void cut();
  };
  iv.onchange = wd.onchange = ag.onchange = () => { offered(); void cut(); };
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "xsec" && !box.hidden) close(); });
  box.querySelector<HTMLButtonElement>(".close")!.onclick = close;
  box.querySelector<HTMLButtonElement>(".csv")!.onclick = () => { if (got && cur) save(`${cur.name.replace(/[^\w.-]+/g, "_")}_sections.csv`, sectionsCsv(got), "text/csv"); };
  // a section under the pointer is marked where it crosses the line
  body.addEventListener("pointermove", e => {
    const svg = (e.target as Element).closest<SVGElement>("svg.xs");
    const st = svg && got?.stations.find(s => String(s.sta) === svg.dataset["sta"]);
    if (st) { engine.mark(st.x, st.y); kick(); }
  });
  body.addEventListener("pointerleave", () => { engine.mark(NaN, NaN); kick(); });
  addEventListener("keydown", e => { if (e.key === "Escape" && !box.hidden && !typingIn(e)) close(); });

  return {
    pad,
    sections(line, id, name, plan, acts) {
      const b = el("button", "", "Sections");
      b.title = "Cross-sections along this line, across the foot of the view";
      b.onclick = () => void open(line, id, name, plan);
      acts.append(b);
    },
    open,
    follow,
    cardGone() { if (padOn) { padOn = false; draw("pad", null); } },
    said: () => ({ open: !box.hidden, stations: got?.stations.length ?? 0, against: got?.against ?? null, interval: Number(iv.value), width: Number(wd.value), daylight: padLines }),
  };
}
