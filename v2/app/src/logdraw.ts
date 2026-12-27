// One hole, drawn: the core that came out of it, a ruler either side, and what
// was measured down it, each on an axis of its own.
//
// There is ONE drawing, at two sizes. The sheet has every column a log sheet
// has and each stratum in the logger's words; the card has the same core, the
// same rulers and the same marks, and lets the words and the lesser columns
// go. Compare and a fence's section stand the same core (`core`) at a place of
// their own. The printed page is the sheet on white paper.
//
// How it reads, and what that asks of the drawing:
//   * the core leads. It is the one light thing; its pattern is the USCS
//     symbol and its tint is whose it is (ink.ts);
//   * what was measured is one quiet colour. Colour is kept for what is over a
//     level or under a threshold, and for the three horizons;
//   * a horizon is a line right across with its depth on one ruler and its
//     elevation on the other. The logger's own native contact leads; the base
//     of waste by the strata, where it is another, is drawn beside it, broken,
//     and nothing here says which is right;
//   * a stratum's words stand by its top, and where they cannot, a leader runs
//     to them. No word is set on another: every text is placed, and one with
//     nowhere to go is left out (it is in what the depth cursor reads, and in
//     the CSV).
//
// The rows of a log overlap: a stratum 10 to 60 ft with "medium stiff" from 15
// to 19 written as a row of its own. A row that names no soil of its own is a
// CHANGE in the unit it lies in, a tick on the core and a line of words; only
// a row that names one is a unit. Where a row has no USCS symbol in its own
// column, the symbol the logger wrote for its legend or in its description is
// the one drawn. Nothing is named here that the log does not name.
//
// It is PURE: a hole in, SVG text and plain data out. Colours and faces are
// attributes, never classes, because a drawing is also made into a picture.

import { classColor, classWord, differs, famOf, fmt, uscsSymbol, type Cls, type Hole, type Stratum } from "./borelog.ts";
import { boxOf, coreOf, esc, groundIn, meet, MONO, NIGHT, r1, SANS, seedOf, widthOf, wrap, type Box, type Face, type Ink, type Run } from "./ink.ts";

const clamp = (v: number, a: number, b: number): number => (v < a ? a : v > b ? b : v);
const whole = (v: number): string => Math.round(v).toLocaleString("en-US");
/** The least any word of a drawing is set at, px. */
export const SMALL = 11;
const WORDS = 12.5;

// ---- the hole as units ---------------------------------------------------------

/** A stretch of one soil: `i` is its row in the log. A `gap` is a stretch nobody described. */
export type Unit = { top: number; base: number; sym: string; fam: string; cls: Cls; i: number };
const SYM = /^[A-Z]{2}([-/][A-Z]{2})?$/;
/** The USCS symbol a row was given: in its own column, for its legend, or in its description ("CLAYEY SAND (SC), …"). */
export function symbolOf(s: Stratum): string {
  const own = uscsSymbol(s.uscs);
  if (own !== "—") return own;
  const l = String(s.legend ?? "").trim().toUpperCase();
  if (SYM.test(l)) return l;
  return /\(([A-Z]{2}(?:[-/][A-Z]{2})?)\)/.exec(s.desc || "")?.[1] ?? "";
}
const isRock = (s: Stratum): boolean => s.cls === "bedrock" ? !symbolOf(s) : /^(BEDROCK|ROCK|SANDSTONE)$/i.test(String(s.legend || s.uscs || ""));
/** Whether a row names a soil or a rock of its own. */
export const names = (s: Stratum): boolean => !!symbolOf(s) || (isRock(s) && (/^(bedrock|rock)$/i.test(String(s.uscs || "")) || !!s.legend || /ROCK|STONE|SHALE/.test(s.desc || "")));

const unitsOf = new WeakMap<Hole, Unit[]>();
/** The hole from top to foot as stretches that do not overlap: at each depth, the soil of the innermost row that names
 *  one, and the class the log's own profile has there (a change inside a unit can be where the waste ends). */
export function units(h: Hole): Unit[] {
  const had = unitsOf.get(h);
  if (had) return had;
  const rows = h.strata.map((s, i) => ({ s, i, own: names(s) })).filter(r => r.s.base > r.s.top && (r.own || r.s.primary));
  const cuts = [...new Set([...rows.flatMap(r => [r.s.top, r.s.base]), ...h.profile.flatMap(b => [b.top, b.base])])].sort((a, b) => a - b);
  const out: Unit[] = [];
  for (let k = 0; k + 1 < cuts.length; k++) {
    const [a, b] = [cuts[k]!, cuts[k + 1]!];
    const over = rows.filter(r => r.s.top <= a + 1e-9 && r.s.base >= b - 1e-9);
    if (!over.length) continue;
    // (a row that names nothing speaks only where no row that does is)
    const best = over.reduce((p, q) => (p.own !== q.own ? (q.own ? q : p) : q.s.top > p.s.top || (q.s.top === p.s.top && q.s.base < p.s.base) ? q : p));
    const cls = h.profile.find(q => q.top <= a + 1e-9 && q.base >= b - 1e-9)?.cls ?? best.s.cls ?? "unknown";
    const last = out[out.length - 1];
    if (last && last.i === best.i && last.cls === cls && Math.abs(last.base - a) < 1e-9) { last.base = b; continue; }
    const sym = symbolOf(best.s);
    out.push({ top: a, base: b, sym, fam: famOf({ ...best.s, uscs: sym || best.s.uscs }), cls, i: best.i });
  }
  unitsOf.set(h, out);
  return out;
}
/** Which grains a symbol has: a well graded sand or gravel (SW, GW) is of all sizes. */
const howOf = (u: Unit, h: Hole): { graded: boolean; sandstone: boolean } => ({ graded: /^[SG]W/.test(u.sym), sandstone: /SANDSTONE/i.test(`${h.strata[u.i]!.legend} ${h.strata[u.i]!.desc}`) });

/** A line across a hole that its log states. */
export type Horizon = { key: "native" | "strata" | "rock" | "water"; ft: number; word: string; note: string; said: string };
/** What a log states of a hole's horizons, by depth; each once. */
export function horizons(h: Hole): Horizon[] {
  const c = h.contacts, w = h.water, out: Horizon[] = [];
  if (c.native_contact != null) out.push({ key: "native", ft: c.native_contact, word: "Native", note: c.source === "remark" ? "logger's remark" : "from the strata", said: "Native contact" });
  if (c.waste_base_strata != null && differs(c.waste_base_strata, c.native_contact)) out.push({ key: "strata", ft: c.waste_base_strata, word: "Strata", note: "by the strata", said: "Waste ends" });
  if (c.bedrock_top != null) out.push({ key: "rock", ft: c.bedrock_top, word: "Rock", note: "", said: "Bedrock" });
  if (w && w.encountered && w.depth != null) out.push({ key: "water", ft: w.depth, word: "Water", note: [w.perched ? "perched" : "", (w.event ?? "").toLowerCase()].filter(Boolean).join(", "), said: "Groundwater" });
  return out.sort((a, b) => a.ft - b.ft);
}
const horizonInk = (k: Horizon["key"], T: Ink): string => (k === "native" ? T.contact : k === "rock" ? T.rock : k === "water" ? T.water : T.dim);

// ---- the laboratory's metals, as a column takes them --------------------------------

/** A metal down a hole: each sample's stretch, its value (a non-detect's is its limit), and as it was written. */
export type Assay = { sym: string; name: string; unit: string; rod?: number; pmb?: number; samples: { top: number; base: number; v: number; under: boolean; said: string }[] };

// ---- the columns ---------------------------------------------------------------------

export type Col = { key: string; x0: number; x1: number; title: string; lo: number; hi: number; log: boolean; ticks: [number, string, ("" | "over" | "mid")?][]; assay?: Assay };
export type Layout = {
  w: number; card: boolean;
  /** Whether the right ruler has its numbers. */
  elev: boolean;
  /** The two rulers: where their ticks end on the drawing's side. */
  left: number; right: number;
  method: [number, number] | null; core: [number, number]; words: [number, number] | null; sym: [number, number] | null;
  /** The drives: the sampler's box, then the axis N is read on, then its number's room. */
  spt: Col & { box: number; room: number }; blows: [number, number] | null;
  cols: Col[];
};
const PH: Pick<Col, "lo" | "hi" | "log" | "ticks" | "title"> = { lo: 1, hi: 10, log: false, title: "pH", ticks: [[4, "4", "over"], [7, "7"]] };
/** The acid-generating threshold drawn on the pH axis: under it is this mine's waste. */
export const PH_ACID = 4;
const N_MAX = 50;

const power = (v: number): string => (v >= 1000 ? `${v / 1000}k` : String(v));
function assayCol(a: Assay, x0: number, x1: number, card: boolean): Col {
  const vs = [...a.samples.map(s => s.v), a.rod ?? 1, a.pmb ?? 1].filter(v => v > 0);
  const lo = 10 ** Math.floor(Math.log10(Math.min(...vs) * 0.85)), hi = Math.max(lo * 100, 10 ** Math.ceil(Math.log10(Math.max(...vs)) - 1e-9));
  const ticks: Col["ticks"] = [];
  if (a.rod !== undefined) ticks.push([a.rod, String(a.rod), "over"]);
  if (!card) for (let p = lo; p <= hi * 1.001; p *= 10) ticks.push([p, power(+p.toPrecision(1))]);
  return { key: a.sym, x0, x1, title: card ? a.sym : `${a.sym}, ${a.unit}`, lo, hi, log: true, ticks, assay: a };
}
/** Where everything goes, for a width (`byElev`: the elevation's ruler leads, and its numbers are longer). A sheet is laid out from both ends — the ruler and the core at the left, the
 *  measurements in from the right — and the words take what is left; the lesser columns come in as there is room. */
export function layout(w: number, card: boolean, assays: Assay[], has: { pen: boolean; index: boolean; ph: boolean } = { pen: true, index: true, ph: true }, byElev = false): Layout {
  const spt = (x0: number, x1: number, box: number, room: number): Layout["spt"] => ({ key: "N", x0, x1, title: card ? "N" : "N, blows/ft", lo: 0, hi: N_MAX, log: false, ticks: card ? [[0, "0"], [50, "50"]] : w >= 760 ? [[0, "0"], [10, "10"], [30, "30"], [50, "50"]] : [[0, "0"], [50, "50"]], box, room });
  if (card) {
    const right = w - 42, core: [number, number] = [50, 50 + Math.round(clamp(w * 0.16, 50, 76))], sym: [number, number] = [core[1] + 7, core[1] + 41];
    // the axes share what is between the symbols and the right ruler
    const x = sym[1] + 6, room = right - 10 - x, hg = assays[0];
    const more = [...(has.ph ? ["pH"] : []), ...(hg ? ["hg"] : [])], GAP = 15, NUM = 27;
    // (N's own number stands after it, in the first 27 px of what follows)
    const each = more.length ? (room - 9 - NUM - more.length * GAP + 6) / (more.length + 1.15) : 0, nEnd = x + 9 + (more.length ? Math.round(each * 1.15) : Math.min(120, room - 9 - NUM));
    let c0 = nEnd + NUM - 6 + GAP;
    const cols: Col[] = more.map(k => { const c: Col = k === "pH" ? { key: "pH", x0: c0, x1: c0 + each, ...PH, ticks: [[4, "4", "over"]] } : assayCol(hg!, c0, c0 + each, true); c0 += each + GAP; return c; });
    return { w, card, elev: true, left: 41, right, method: null, core, words: null, sym, spt: spt(x + 9, nEnd, 5, 27), blows: null, cols };
  }
  // on a phone the drawing gives up what a finger can ask for: the second ruler, the pH, the lab
  if (w < 520) {
    const left = byElev ? 53 : 41, n1 = w - 40, n0 = n1 - 38, core: [number, number] = [left + 9, left + 55];
    return { w, card, elev: false, left, right: w - 2, method: null, core, words: [core[1] + 14, n0 - 24], sym: null, spt: { ...spt(n0, n1, 7, 38), title: "N", ticks: [[0, "0"], [50, "50"]] }, blows: null, cols: [] };
  }
  const left = byElev ? 57 : 46, right = w - 57, wideOf = w >= 760;
  const method: [number, number] | null = wideOf ? [left + 8, left + 22] : null;
  const c0 = (method ? method[1] : left) + 10, core: [number, number] = [c0, c0 + (wideOf ? 84 : 64)];
  let x = right - 14;
  const cols: Col[] = [];
  const GUT = 22, LEAST = w >= 1000 ? 350 : wideOf ? 262 : w >= 700 ? (assays[0] ? 212 : 262) : 190;
  const sptW = wideOf ? 84 : 60, sptAll = 14 + sptW + 40, phW = wideOf ? 64 : 48;
  let room = x - (core[1] + 16) - LEAST - (sptAll + 18) - (has.ph ? phW + GUT : 0);
  const want: { key: string; w: number }[] = [
    ...(assays[0] ? [{ key: "a0", w: wideOf ? 84 : 66 }] : []), ...(has.pen ? [{ key: "pp", w: 52 }] : []), ...(has.index ? [{ key: "ix", w: 88 }] : []),
    ...(assays[1] ? [{ key: "a1", w: 84 }] : []), { key: "blows", w: 60 },
  ];
  const got = new Set<string>();
  for (const q of want) if (room >= q.w + GUT) { got.add(q.key); room -= q.w + GUT; }
  const put = (width: number): [number, number] => { const b: [number, number] = [x - width, x]; x -= width + GUT; return b; };
  if (got.has("a1")) { const [a, b] = put(84); cols.unshift(assayCol(assays[1]!, a, b, false)); }
  if (got.has("a0")) { const [a, b] = put(wideOf ? 84 : 66); cols.unshift(assayCol(assays[0]!, a, b, false)); }
  if (has.ph) { const [a, b] = put(phW); cols.unshift({ key: "pH", x0: a, x1: b, ...PH }); }
  if (got.has("ix")) { const [a, b] = put(88); cols.unshift({ key: "index", x0: a, x1: b, title: "Water, limits, %", lo: 0, hi: 100, log: false, ticks: [[0, "0"], [50, "50"], [100, "100"]] }); }
  if (got.has("pp")) { const [a, b] = put(52); cols.unshift({ key: "pp", x0: a, x1: b, title: "PP, tsf", lo: 0, hi: 4.5, log: false, ticks: [[0, "0"], [2, "2"], [4, "4"]] }); }
  const blows = got.has("blows") ? put(60) : null;
  x -= 40 - GUT + 22;
  const n1 = x, n0 = n1 - sptW;
  return { w, card, elev: true, left, right, method, core, words: [core[1] + 20, n0 - 14 - 22], sym: null, spt: spt(n0, n1, 8, 38), blows, cols };
}
/** Where a value is on a column's axis; off its end, at its end. */
export function xOn(c: Col, v: number): number {
  const f = c.log ? (Math.log10(Math.max(v, c.lo)) - Math.log10(c.lo)) / (Math.log10(c.hi) - Math.log10(c.lo)) : (v - c.lo) / (c.hi - c.lo);
  return c.x0 + clamp(f, 0, 1) * (c.x1 - c.x0);
}

// ---- the core ---------------------------------------------------------------------------

/** The shading that makes a flat strip a core: put once in a drawing's own <defs>. */
export const CORE_DEFS = `<linearGradient id="lgcore" x1="0" x2="1" y1="0" y2="0"><stop offset="0" stop-color="#1A1410" stop-opacity=".34"/><stop offset=".16" stop-color="#1A1410" stop-opacity=".07"/><stop offset=".38" stop-color="#FFF" stop-opacity=".16"/><stop offset=".62" stop-color="#1A1410" stop-opacity="0"/><stop offset="1" stop-color="#1A1410" stop-opacity=".4"/></linearGradient>`;
export type CoreOpts = { x: number; w: number; yOf(ft: number): number; top?: number; bot?: number; ink?: Ink; /** Flat, as it is printed. */ flat?: boolean; /** Its USCS symbols on it, where it has the room. */ symbols?: boolean; /** Depths a line crosses it at, where no symbol is set. */ clear?: number[]; fine?: boolean };
/** The core of a hole: each unit on its paper, the line between two, the ticks of what changes inside one, and the spine of whose it is at its side. */
export function core(h: Hole, o: CoreOpts): { g: string; texts: Text[] } {
  const depth = h.depth || h.strata_base || 1, T = o.ink ?? NIGHT;
  const top = Math.max(0, o.top ?? 0), bot = Math.min(depth, o.bot ?? depth), { x, w, yOf } = o;
  const p: string[] = [], texts: Text[] = [];
  const us = units(h).filter(u => u.base > top + 1e-6 && u.top < bot - 1e-6);
  // a stretch with nothing said of it is an empty box, not a soil
  p.push(`<rect class="cgap" x="${r1(x)}" y="${r1(yOf(top))}" width="${r1(w)}" height="${r1(yOf(bot) - yOf(top))}" fill="none" stroke="${T.rule2}" stroke-width=".8" stroke-dasharray="2 3"/>`);
  let last = -1e9;
  us.forEach((u, k) => {
    const [a, b] = [Math.max(top, u.top), Math.min(bot, u.base)], y = yOf(a), hh = yOf(b) - y, s = h.strata[u.i]!;
    p.push(`<g class="unit" data-i="${u.i}" data-top="${u.top}" data-base="${u.base}" data-fam="${u.fam}" data-cls="${u.cls}" data-sym="${esc(u.sym)}">`
      + groundIn(u.fam, u.cls, { x, y, w, h: hh, seed: seedOf(h.id) + u.i * 7919 }, { ...howOf(u, h), fine: !!o.fine })
      + `<title>${esc(`${fmt(u.top, 1)}–${fmt(u.base, 1)} ft  ${u.sym || (u.fam.startsWith("rock") ? "rock" : "no symbol given")}  ${s.desc || s.name || ""}`)}</title></g>`);
    const next = us[k + 1];
    if (next && b < bot - 1e-6) p.push(`<path class="between" d="M${r1(x)} ${r1(yOf(b))}h${r1(w)}" stroke="${coreOf(u.cls).ink}" stroke-width="${next.cls !== u.cls ? 1.6 : 0.9}" fill="none"/>`);
    // its symbol on it, the pattern kept clear of the letters by a halo of its own paper
    if (o.symbols && u.sym && hh > 15 && !(o.clear ?? []).some(f => Math.abs(yOf(f) - y - hh / 2) < 10) && y + hh / 2 - last > 14 && widthOf(u.sym, SMALL, "mono") < w - 4) {
      const ty = y + hh / 2 + 4;
      last = y + hh / 2;
      texts.push({ x: x + w / 2, y: ty, s: u.sym, size: SMALL, face: "mono", anchor: "middle" });
      p.push(`<text x="${r1(x + w / 2)}" y="${r1(ty)}" text-anchor="middle" font-size="${SMALL}" font-weight="700" fill="${coreOf(u.cls).ink}" stroke="${coreOf(u.cls).paper}" stroke-width="4" stroke-linejoin="round" paint-order="stroke">${esc(u.sym)}</text>`);
    }
  });
  // what changes inside a unit
  h.strata.forEach((s, i) => {
    if (names(s) || s.top <= top + 1e-6 || s.top >= bot - 1e-6 || us.some(u => u.i === i)) return;
    p.push(`<path class="change" data-i="${i}" d="M${r1(x + w)} ${r1(yOf(s.top))}h-${r1(w * 0.2)}" stroke="#23180F" stroke-width="1.1" stroke-opacity=".75" fill="none"><title>${esc(`${fmt(s.top, 1)} ft  ${s.desc || s.name || ""}`)}</title></path>`);
  });
  if (!o.flat) p.push(`<rect x="${r1(x)}" y="${r1(yOf(top))}" width="${r1(w)}" height="${r1(yOf(bot) - yOf(top))}" fill="url(#lgcore)" pointer-events="none"/>`);
  else p.push(`<rect x="${r1(x)}" y="${r1(yOf(top))}" width="${r1(w)}" height="${r1(yOf(bot) - yOf(top))}" fill="none" stroke="#22303A" stroke-width=".9"/>`);
  // whose each stretch is, as the log is read: waste, native, rock
  for (const b of h.profile) {
    const [a, c] = [Math.max(top, b.top), Math.min(bot, b.base)];
    if (c - a > 1e-6) p.push(`<rect class="spine" data-cls="${b.cls}" x="${r1(x - 5)}" y="${r1(yOf(a))}" width="3" height="${r1(Math.max(0.6, yOf(c) - yOf(a) - (c < bot - 1e-6 ? 1 : 0)))}" fill="${classColor(b.cls)}"><title>${esc(`${classWord(b.cls)} ${fmt(b.top, 1)}–${fmt(b.base, 1)} ft`)}</title></rect>`);
  }
  return { g: p.join(""), texts };
}

// ---- the drawing ---------------------------------------------------------------------------

export type Text = { x: number; y: number; s: string; size: number; face: Face; anchor?: "start" | "middle" | "end" };
export type LogOpts = {
  w: number; ppf: number; card?: boolean; ink?: Ink; flat?: boolean;
  /** Which of the two rulers leads and is read in round numbers. */
  datum?: "depth" | "elev";
  top?: number; bot?: number;
  assays?: Assay[];
  /** The columns' names and axes over the drawing; or kept apart (`heading`), so that they stay while it scrolls. */
  heads?: boolean;
};
export type Drawn = {
  svg: string; w: number; h: number; ppf: number; at: Layout; top: number; bot: number;
  yOf(ft: number): number; ftOf(y: number): number;
  /** The names over the columns, as a drawing of its own. */
  heading: string;
  /** What was left out for want of room: how many blocks of words, and how many were cut short. */
  left: number; cut: number;
};
export const HEAD_H = 36;
const svgOf = (cls: string, w: number, h: number, body: string, label = ""): string =>
  `<svg class="${cls}" viewBox="0 0 ${r1(w)} ${r1(h)}" width="${r1(w)}" height="${r1(h)}" xmlns="http://www.w3.org/2000/svg"${label ? ` role="img" aria-label="${esc(label)}"` : ` aria-hidden="true"`}><g font-family="${MONO.replace(/"/g, "'")}" font-size="${SMALL}">${body}</g></svg>`;

/** A step for a ruler's numbers: the least that keeps them `apart` px from each other. */
export const stepFor = (ppf: number, apart: number): number => [1, 2, 5, 10, 20, 25, 50, 100].find(s => s * ppf >= apart) ?? 200;

/** Things on a line that would each stand at a place of its own, moved no further than they must so that none is on
 *  another (the sum of the squares of the moves is the least there is; a heavy one hardly moves). */
export function settle(want: number[], size: number[], weight: number[], lo: number, hi: number, gap: number): number[] {
  const off: number[] = [];
  let sum = 0;
  size.forEach((s, i) => { off[i] = sum; sum += s + gap; });
  const pools: { v: number; w: number; n: number }[] = [];
  want.forEach((d, i) => {
    pools.push({ v: d - off[i]!, w: weight[i]!, n: 1 });
    while (pools.length > 1 && pools[pools.length - 2]!.v > pools[pools.length - 1]!.v) {
      const b = pools.pop()!, a = pools[pools.length - 1]!;
      a.v = (a.v * a.w + b.v * b.w) / (a.w + b.w); a.w += b.w; a.n += b.n;
    }
  });
  const top = hi - sum + gap;
  const out: number[] = [];
  for (const q of pools) for (let k = 0; k < q.n; k++) out.push(clamp(q.v, lo, Math.max(lo, top)) + off[out.length]!);
  return out;
}

/** A hole's log, drawn. */
export function drawLog(h: Hole, o: LogOpts): Drawn {
  const T = o.ink ?? NIGHT, card = !!o.card, depth = h.depth || h.strata_base || 1, elev = h.elev;
  const byElev = o.datum === "elev" && elev != null;
  const top = Math.max(0, o.top ?? 0), bot = Math.min(depth, o.bot ?? depth), ppf = o.ppf, last = bot >= depth - 1e-6;
  const assays = o.assays ?? [];
  const L = layout(o.w, card, assays, { pen: h.pen.length > 0, index: h.tests.some(t => /^(LL|WC|Fines)$/.test(t.key)), ph: h.tests.some(t => t.key === "pH") }, byElev);
  const heads = o.heads ?? card;
  // (a printed page is 43 ft and no more than a page: its names are set closer)
  const HH = o.flat ? 27 : HEAD_H, [row1, row2] = o.flat ? [10, 22] : [12, 29], PADT = o.flat ? 30 : heads ? HEAD_H + (card ? 6 : 12) : 14, PADB = o.flat ? 10 : last ? 20 : 8;
  const yOf = (ft: number) => PADT + (ft - top) * ppf, ftOf = (y: number) => top + (y - PADT) / ppf;
  const H = Math.ceil(PADT + (bot - top) * ppf + PADB), [y0, y1] = [yOf(top), yOf(bot)];
  const p: string[] = [];
  const kept: Box[] = [];
  const line = (x1: number, ya: number, x2: number, yb: number, col: string, w = 1, more = ""): void => { p.push(`<path d="M${r1(x1)} ${r1(ya)}L${r1(x2)} ${r1(yb)}" stroke="${col}" stroke-width="${w}" fill="none"${more}/>`); };
  const textOf = (t: Text, col: string, more = ""): string => `<text x="${r1(t.x)}" y="${r1(t.y)}" fill="${col}"${t.size !== SMALL ? ` font-size="${t.size}"` : ""}${t.face === "mono" ? "" : ` font-family="${SANS}"`}${t.face === "bold" ? ` font-weight="600"` : ""}${t.anchor && t.anchor !== "start" ? ` text-anchor="${t.anchor}"` : ""}${more}>${esc(t.s)}</text>`;
  /** Set a text, unless it would be on one that is set. */
  const say = (t: Text, col: string, more = "", slack = 0): boolean => {
    const b = boxOf(t.x, t.y, t.s, t.size, t.face, t.anchor);
    if (kept.some(k => meet(k, { ...b, y0: b.y0 - slack, y1: b.y1 + slack }))) return false;
    kept.push(b);
    p.push(textOf(t, col, more));
    return true;
  };
  const inside = (ft: number) => ft >= top - 1e-6 && ft <= bot + 1e-6;
  // (what was driven or read a few inches past where the hole is said to end is drawn there, in the foot's own room)
  const below = (ft: number) => ft >= top - 1e-6 && (last || ft <= bot + 1e-6), yAt = (ft: number) => Math.min(yOf(ft), y1 + PADB - 5);

  // ---- the axes, under everything: a line where each begins, a fainter one at each number of it
  const plots: Col[] = [L.spt, ...L.cols];
  for (const c of plots) {
    if (c.key === "pH") p.push(`<rect class="acid" x="${r1(c.x0)}" y="${r1(y0)}" width="${r1(xOn(c, PH_ACID) - c.x0)}" height="${r1(y1 - y0)}" fill="${T.over}" fill-opacity=".09"/>`);
    line(c.x0, y0, c.x0, y1, T.rule2, 1);
    for (const [v, , tone] of c.ticks) if (v > c.lo) line(xOn(c, v), y0, xOn(c, v), y1, tone ? (tone === "over" ? T.over : T.mid) : T.rule, 1, tone ? ` stroke-opacity=".8" stroke-dasharray="3 3" class="lv" data-v="${v}"` : "");
    if (c.assay?.pmb !== undefined && c.assay.pmb !== c.assay.rod) line(xOn(c, c.assay.pmb), y0, xOn(c, c.assay.pmb), y1, T.mid, 1, ` stroke-opacity=".7" stroke-dasharray="1.5 3" class="lv" data-v="${c.assay.pmb}"`);
  }

  // ---- the horizons: the line of each is under what was measured, and stops at the words, which keep a row for its name
  const hz = horizons(h).filter(q => inside(q.ft));
  for (const q of hz) {
    const y = yOf(q.ft), col = horizonInk(q.key, T), dash = q.key === "strata" ? ` stroke-dasharray="4 3"` : "";
    const from = L.words ? L.words[1] + 8 : L.core[1];
    line(from, y, L.right, y, col, 1, ` stroke-opacity="${q.key === "native" ? 0.6 : 0.42}"${dash}`);
  }

  // ---- the core
  const c = core(h, { x: L.core[0], w: L.core[1] - L.core[0], yOf, top, bot, ink: T, flat: !!o.flat, fine: card, symbols: !!L.words && L.words[1] - L.words[0] < 240, clear: hz.map(q => q.ft) });
  p.push(c.g);

  // ---- how it was drilled, along the core as a log sheet has it
  if (L.method) for (const m of h.methods) {
    const [a, b] = [Math.max(top, m.top ?? 0), Math.min(bot, m.base ?? 0)];
    if (b - a < 1e-6) continue;
    const [ya, yb] = [yOf(a), yOf(b)], mx = (L.method[0] + L.method[1]) / 2, word = m.method ?? "";
    const long = widthOf(word, SMALL, "sans");
    const fits = yb - ya > long + 14;
    // (a long stretch says how every page of it was drilled, once in the middle of what is seen of it)
    // (and clear of the lines that cross the track)
    const crossed = (m0: number) => hz.some(q => Math.abs(yOf(q.ft) - m0) < long / 2 + 6);
    let mid = (ya + yb) / 2;
    if (fits) { mid = ya + Math.max(long / 2 + 8, Math.min((yb - ya) / 2, 90)); while (crossed(mid) && mid + long / 2 + 10 < yb) mid += 4; mid = Math.min(mid, yb - long / 2 - 6); }
    p.push(`<g class="method"><path d="M${r1(mx)} ${r1(ya + 1)}V${r1(fits ? mid - long / 2 - 5 : yb - 1)}${fits ? `M${r1(mx)} ${r1(mid + long / 2 + 5)}V${r1(yb - 1)}` : ""}M${r1(mx - 3)} ${r1(ya + 0.5)}h6M${r1(mx - 3)} ${r1(yb - 0.5)}h6" stroke="${T.rule2}" fill="none"/>`
      + (fits ? `<text transform="translate(${r1(mx + 3.8)} ${r1(mid)}) rotate(-90)" text-anchor="middle" fill="${T.faint}" font-family="${SANS}">${esc(word)}</text>` : "") + `<title>${esc(`${word} ${fmt(m.top, 1)}–${fmt(m.base, 1)} ft`)}</title></g>`);
    if (fits) kept.push({ x0: L.method[0] - 1, x1: L.method[1] + 1, y0: mid - long / 2, y1: mid + long / 2 });
  }

  // ---- the horizons on the core and on the rulers
  type Tag = { q: Horizon; y: number; col: string };
  const tags: Tag[] = hz.map(q => ({ q, y: yOf(q.ft), col: horizonInk(q.key, T) }));
  const lead = (ft: number) => (byElev ? fmt(elev - ft, 1) : fmt(ft, 1)), other = (ft: number) => (elev == null ? "" : byElev ? fmt(ft, 1) : fmt(elev - ft, card ? 0 : 1));
  const ys = settle(tags.map(t => t.y - 7.5), tags.map(() => 15), tags.map(t => (t.q.key === "native" ? 40 : 1)), y0 - 9, y1 + 9, 1);
  tags.forEach((t, k) => {
    const y = t.y, ty = ys[k]!, solid = t.q.key !== "strata";
    p.push(`<g class="hz" data-key="${t.q.key}" data-ft="${t.q.ft}"><path d="M${r1(L.left)} ${r1(y)}H${r1(L.core[1])}" stroke="${t.col}" stroke-width="${t.q.key === "native" ? 2.4 : 1.6}" fill="none"${solid ? "" : ` stroke-dasharray="4 3"`}/>`);
    // over the light core the line is edged, or a gold line on it is lost
    p.push(`<path d="M${r1(L.core[0])} ${r1(y)}H${r1(L.core[1])}" stroke="${solid ? "#1B1611" : "#3A4145"}" stroke-width="${t.q.key === "native" ? 5 : 3.6}" stroke-opacity=".8" fill="none"/><path d="M${r1(L.core[0])} ${r1(y)}H${r1(L.core[1])}" stroke="${o.flat && t.q.key === "native" ? "#FFC61A" : solid ? t.col : "#F2F5F5"}" stroke-width="${t.q.key === "native" ? 2.6 : 1.6}" fill="none"${solid ? "" : ` stroke-dasharray="4 3"`}/>`);
    if (t.q.key === "water") p.push(`<path class="level" data-ft="${t.q.ft}" d="M${r1(L.core[1] - 15)} ${r1(y - 9)}h11l-5.5 8z" fill="${o.flat ? t.col : "#1C8FCB"}" stroke="#F4FAFC" stroke-width="1.2" stroke-linejoin="round"/>`);
    p.push(`<title>${esc(`${t.q.said} ${fmt(t.q.ft, 1)} ft${t.q.note ? ` · ${t.q.note}` : ""}`)}</title></g>`);
    // its depth on the ruler that leads, as a tag cut to the ruler's edge
    const s = lead(t.q.ft), wide = widthOf(s, SMALL, "mono") + 8, bx = L.left - wide;
    const b: Box = { x0: bx, x1: L.left + 4, y0: ty, y1: ty + 15 };
    kept.push(b);
    p.push(`<path d="M${r1(bx + 2)} ${r1(ty)}H${r1(L.left - 1)}L${r1(L.left + 4)} ${r1(clamp(y, ty + 1, ty + 14))}L${r1(L.left - 1)} ${r1(ty + 15)}H${r1(bx + 2)}a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2z" fill="${solid ? t.col : T.ground}"${solid ? "" : ` stroke="${T.dim}" stroke-width=".9"`}/>`);
    p.push(textOf({ x: L.left - 3.5, y: ty + 11.4, s, size: SMALL, face: "mono", anchor: "end" }, solid ? T.on : T.dim, ` font-weight="600" class="tag"`));
    // on the other: its name on a card (the elevation is a sum away and the cursor says it), its elevation on a sheet
    const r = card ? t.q.word : L.elev ? other(t.q.ft) : "";
    if (r) { const tx: Text = { x: L.right + 8, y: ty + 11.4, s: r, size: SMALL, face: card ? "bold" : "mono" }; kept.push(boxOf(tx.x, tx.y, tx.s, tx.size, tx.face)); p.push(textOf(tx, t.col, ` class="hzw"`)); }
  });

  // ---- the two rulers
  const step = stepFor(ppf, card ? 40 : 44), minor = [1, 2, 5, 10, 25].find(s => s * ppf >= 5.5 && step % s === 0) ?? step;
  const marks: [number, boolean][] = [];
  if (byElev) for (let z = Math.ceil((elev - bot) / minor) * minor; z <= elev - top + 1e-6; z += minor) marks.push([elev - z, Math.abs(z / step - Math.round(z / step)) < 1e-6]);
  else for (let ft = Math.ceil(top / minor - 1e-9) * minor; ft <= bot + 1e-6; ft += minor) marks.push([ft, Math.abs(ft / step - Math.round(ft / step)) < 1e-6]);
  line(L.left, y0, L.left, y1, T.rule2, 1);
  if (L.elev) line(L.right, y0, L.right, y1, T.rule2, 1);
  if (last) {
    // where the hole ends is a depth worth its own words
    const y = yOf(depth);
    p.push(`<path class="foot" data-ft="${depth}" d="M${r1(L.left - 4)} ${r1(y)}H${r1(L.core[1])}M${r1(L.right)} ${r1(y)}h4" stroke="${T.text}" stroke-width="1.4" fill="none"/>`);
    say({ x: L.left - 7, y: y + 4, s: byElev ? fmt(elev - depth, 1) : fmt(depth, 1), size: SMALL, face: "mono", anchor: "end" }, T.text, ` font-weight="600"`)
      || (y + 18 <= H && say({ x: L.left - 7, y: y + 15, s: byElev ? fmt(elev - depth, 1) : fmt(depth, 1), size: SMALL, face: "mono", anchor: "end" }, T.text, ` font-weight="600"`));
    if (elev != null && L.elev) say({ x: L.right + 8, y: y + 4, s: byElev ? fmt(depth, 1) : card ? whole(elev - depth) : fmt(elev - depth, 1), size: SMALL, face: "mono" }, T.text);
  }
  let ticksL = "", ticksB = "";
  for (const [ft, big] of marks) {
    const y = yOf(ft), k = `M${r1(L.left)} ${r1(y)}h-${big ? 5 : 2.5}${L.elev ? `M${r1(L.right)} ${r1(y)}h${big ? 5 : 2.5}` : ""}`;
    if (big) ticksB += k; else ticksL += k;
    if (!big) continue;
    say({ x: L.left - 7, y: y + 4, s: byElev ? whole(elev - ft) : String(Math.round(ft)), size: SMALL, face: "mono", anchor: "end" }, T.dim, "", 3);
    if (elev != null && L.elev) say({ x: L.right + 8, y: y + 4, s: byElev ? String(Math.round(ft)) : whole(elev - ft), size: SMALL, face: "mono" }, T.faint, "", 3);
  }
  p.push(`<path d="${ticksL}" stroke="${T.rule2}" fill="none"/><path d="${ticksB}" stroke="${T.dim}" fill="none"/>`);

  // ---- the drives: the sampler's box with what it brought up in it, and N on its axis: a stem to a round head. A drive
  // that was refused is a stem to a stop, and its own words
  {
    const S = L.spt, bx = S.x0 - S.box - 6;
    for (const s of h.spt) {
      if (s.base <= top + 1e-6 || (s.top >= bot - 1e-6 && !last)) continue;
      const [ya, yb] = [yAt(Math.max(top, s.top)), yAt(last ? s.base : Math.min(bot, s.base))], y = (ya + yb) / 2, hh = Math.max(3, yb - ya);
      const kind = /^ST/i.test(s.ref || "") ? "ST" : /^MC/i.test(s.ref || "") ? "MC" : "SS", refused = s.refusal || s.n == null;
      const got = s.rec_pct == null ? null : clamp(s.rec_pct / 100, 0, 1);
      const words = `${s.ref}  ${fmt(s.top, 1)}–${fmt(s.base, 1)} ft  N = ${s.n_text ?? "—"}${s.rec_pct != null ? `  recovery ${whole(s.rec_pct)} %` : ""}${s.blows_6in ? `  blows ${s.blows_6in.join("-")}` : ""}`;
      p.push(`<g class="spt" data-ref="${esc(s.ref || "")}" data-n="${s.n ?? ""}" data-refusal="${refused ? 1 : 0}" data-kind="${kind}">`);
      p.push(`<rect x="${r1(bx)}" y="${r1(ya)}" width="${S.box}" height="${r1(hh)}" fill="none" stroke="${T.data}" stroke-width=".9" stroke-opacity=".55"/>`);
      if (got) p.push(`<rect x="${r1(bx)}" y="${r1(ya)}" width="${S.box}" height="${r1(hh * got)}" fill="${T.data}" fill-opacity="${kind === "ST" ? 0.22 : kind === "MC" ? 0.45 : 0.75}"/>`);
      // (a tube pushed and not driven has no count: its box says it was taken)
      const nt = (s.n_text ?? "").replace(/\s+/g, "").replace(/"$/, "″");
      if (s.n != null || nt) {
        const room = S.x1 + S.room, need = widthOf(nt, SMALL, "mono") + 6;
        const x = refused ? Math.min(S.x1, room - need) : xOn(S, s.n!);
        p.push(`<path d="M${r1(S.x0)} ${r1(y)}H${r1(x)}" stroke="${T.data}" stroke-width="1.3" stroke-opacity=".8" fill="none"/>`);
        p.push(refused ? `<path d="M${r1(x)} ${r1(y - 3.6)}v7.2" stroke="${T.data}" stroke-width="2" fill="none"/>` : `<circle cx="${r1(x)}" cy="${r1(y)}" r="${card ? 2.6 : 3}" fill="${T.data}"/>`);
        say({ x: x + 6, y: y + 4, s: nt, size: SMALL, face: "mono" }, refused ? T.dim : T.text, ` class="n"`);
      }
      p.push(`<title>${esc(words)}</title></g>`);
      if (L.blows && s.blows_6in?.length) say({ x: L.blows[0], y: y + 4, s: s.blows_6in.map(b => whole(b)).join("-"), size: SMALL, face: "mono" }, T.faint, ` class="blows"`);
    }
  }

  // ---- what was measured on each of the other axes
  for (const col of L.cols) {
    if (col.key === "pH") {
      const t = h.tests.filter(q => q.key === "pH" && q.depth != null && below(q.depth)).sort((a, b) => a.depth - b.depth);
      if (t.length > 1) p.push(`<path d="${t.map((q, i) => `${i ? "L" : "M"}${r1(xOn(col, q.value))} ${r1(yAt(q.depth))}`).join("")}" stroke="${T.data}" stroke-width="1" stroke-opacity=".35" stroke-linejoin="round" fill="none"/>`);
      for (const q of t) p.push(`<circle class="ph" data-ph="${q.value}" cx="${r1(xOn(col, q.value))}" cy="${r1(yAt(q.depth))}" r="${card ? 2.6 : 3}" fill="${q.value < PH_ACID ? T.over : T.data}"><title>pH ${fmt(q.value, 1)} at ${fmt(q.depth, 2)} ft</title></circle>`);
    } else if (col.key === "pp") {
      for (const q of h.pen) if (below(q.depth)) { const [x, y] = [xOn(col, q.tsf), yAt(q.depth)]; p.push(`<path class="pen" data-tsf="${q.tsf}" d="M${r1(x)} ${r1(y - 3.8)}l3.8 3.8-3.8 3.8-3.8-3.8z" fill="${T.ground}" stroke="${T.data}" stroke-width="1.3"><title>pocket penetrometer ${fmt(q.tsf, 2)} tsf at ${fmt(q.depth, 2)} ft</title></path>`); }
    } else if (col.key === "index") {
      const by = new Map<string, Record<string, number>>();
      for (const q of h.tests) if (/^(LL|PI|WC|Fines)$/.test(q.key) && q.depth != null && below(q.depth)) { const k = q.depth.toFixed(2); let r = by.get(k); if (!r) by.set(k, (r = {})); r[q.key] = q.value; }
      for (const [d, r] of by) {
        const y = yAt(+d), said: string[] = [];
        let g = "";
        if (r["LL"] !== undefined && r["PI"] !== undefined) { const [a, b] = [xOn(col, r["LL"] - r["PI"]), xOn(col, r["LL"])]; g += `<path d="M${r1(a)} ${r1(y)}H${r1(b)}M${r1(a)} ${r1(y - 3.5)}v7M${r1(b)} ${r1(y - 3.5)}v7" stroke="${T.data}" stroke-width="1.2" stroke-opacity=".75" fill="none"/>`; said.push(`plastic limit ${fmt(r["LL"] - r["PI"], 0)}, liquid limit ${fmt(r["LL"], 0)}`); }
        if (r["Fines"] !== undefined) { const x = xOn(col, r["Fines"]); g += `<path d="M${r1(x)} ${r1(y - 3.6)}l3.6 6.6h-7.2z" fill="none" stroke="${T.dim}" stroke-width="1.1"/>`; said.push(`fines ${fmt(r["Fines"], 0)} %`); }
        if (r["WC"] !== undefined) { g += `<circle cx="${r1(xOn(col, r["WC"]))}" cy="${r1(y)}" r="2.8" fill="${T.data}"/>`; said.push(`water content ${fmt(r["WC"], 1)} %`); }
        p.push(`<g class="ix" data-ft="${d}">${g}<title>${esc(`${said.join(" · ")} at ${fmt(+d, 2)} ft`)}</title></g>`);
      }
    } else if (col.assay) {
      const a = col.assay;
      let was: { x: number; base: number } | null = null;
      for (const s of a.samples) {
        if (s.base <= top + 1e-6 || s.top >= bot - 1e-6) continue;
        const [ya, yb] = [yOf(Math.max(top, s.top)), yOf(Math.min(bot, s.base))], x = xOn(col, s.v), tone = s.under ? "" : a.rod !== undefined && s.v > a.rod ? "over" : a.pmb !== undefined && s.v > a.pmb ? "mid" : "";
        const ink = tone === "over" ? T.over : tone === "mid" ? T.mid : T.data;
        p.push(`<g class="as" data-v="${s.v}" data-under="${s.under ? 1 : 0}" data-tone="${tone}">`);
        if (!s.under) p.push(`<rect x="${r1(col.x0)}" y="${r1(ya + 0.5)}" width="${r1(Math.max(0, x - col.x0))}" height="${r1(Math.max(1, yb - ya - 1))}" fill="${ink}" fill-opacity="${tone ? 0.24 : 0.13}"/>`);
        p.push(`<path d="M${r1(x)} ${r1(ya + 0.5)}V${r1(yb - 0.5)}" stroke="${ink}" stroke-width="${s.under ? 1.2 : 2}" fill="none"${s.under ? ` stroke-dasharray="2 2.5"` : ""}/>`);
        if (was && Math.abs(was.base - s.top) < 0.01) p.push(`<path d="M${r1(was.x)} ${r1(ya)}H${r1(x)}" stroke="${T.data}" stroke-opacity=".3" fill="none"/>`);
        p.push(`<title>${esc(`${a.name} ${s.said} ${a.unit}, ${fmt(s.top, 1)}–${fmt(s.base, 1)} ft`)}</title></g>`);
        was = { x, base: s.base };
      }
    }
  }

  // ---- the words: each unit's by its top (or a leader to them), what changes inside it and what was remarked at a depth
  // quieter, and a row of their own for each horizon's name
  let left = 0, cut = 0;
  if (L.words) {
    const [wx, wx1] = L.words, slim = wx1 - wx < 240, SYMW = slim ? 8 : 52, tx = wx + SYMW, roomW = wx1 - tx;
    type Block = { ft: number; kind: "unit" | "change" | "note" | "hz"; lines: Run[][]; sym: string; range: string; q?: Horizon; hh: number; rank: number };
    const LH = 16, us = units(h), make: Block[] = [];
    h.strata.forEach((s, i) => {
      const u = us.find(q => q.i === i), said = s.desc || s.name || "";
      if (!said || s.base <= top + 1e-6 || s.top > bot - 1e-6) return;
      const ft = Math.max(top, s.top);
      if (u) {
        const m = /^(.*?\([A-Z]{2}(?:[-/][A-Z]{2})?\))/.exec(said) ?? /^((?:[A-Z]{3,}[ ]?)+(?:\([A-Z]+\))?)/.exec(said);
        make.push({ ft, kind: "unit", lines: wrap(said, roomW, WORDS, m ? m[1]!.length : 0), sym: u.sym || (u.fam.startsWith("rock") ? "Rock" : ""), range: `${fmt(u.top, 1)}`, hh: 0, rank: 3 });
      } else if (s.top >= top - 1e-6) make.push({ ft, kind: "change", lines: wrap(said, roomW, WORDS), sym: "", range: fmt(s.top, 1), hh: 0, rank: 2 });
    });
    // (a penetrometer reading written down as a remark as well is on its own axis)
    const said_ = (n: { depth: number; text: string }) => /^-?\s*[\d.]+\s*tsf$/i.test(n.text.trim()) && h.pen.some(q => Math.abs(q.depth - n.depth) <= 0.6);
    for (const n of h.notes) if (n.text.trim() && !said_(n) && (n.depth != null && inside(Math.min(n.depth, depth)) && (n.depth < bot || last))) make.push({ ft: Math.min(n.depth, depth), kind: "note", lines: wrap(n.text, roomW, SMALL), sym: "", range: fmt(n.depth, 1), hh: 0, rank: 1 });
    for (const q of hz) make.push({ ft: q.ft, kind: "hz", lines: [], sym: "", range: "", q, hh: 18, rank: 9 });
    const order = { hz: 0, unit: 1, change: 2, note: 3 } as const;
    const all = make.sort((a, b) => a.ft - b.ft || order[a.kind] - order[b.kind]);
    // a horizon's name is ON its line, and the words are set between the horizons: over one, or under it, as the ground is
    const GAP = 3, HZ = 18, hzs = all.filter(b => b.kind === "hz");
    const hy = settle(hzs.map(b => yOf(b.ft) - HZ / 2), hzs.map(() => HZ), hzs.map(b => (b.q!.key === "native" ? 40 : 1)), y0 - HZ / 2, H - 1, 0);
    const high = (b: Block, most: number) => (b.kind === "note" ? 14 : LH) * Math.min(b.lines.length, most) + (b.kind === "unit" ? 3 : 1);
    const blocks: Block[] = [], at: number[] = [];
    hzs.forEach((b, k) => { blocks.push(b); at.push(hy[k]!); });
    for (let k = 0; k <= hzs.length; k++) {
      const lo = k ? hy[k - 1]! + HZ + 1 : y0 - 8, hi = k < hzs.length ? hy[k]! - 1 : H - 3;
      const from = k ? all.indexOf(hzs[k - 1]!) + 1 : 0, to = k < hzs.length ? all.indexOf(hzs[k]!) : all.length;
      let some = all.slice(from, to);
      // as many lines each as this stretch has room for; past one line each the remarks go, then what changes, the least room first
      const total = (most: number) => some.reduce((s, b) => s + high(b, most) + GAP, -GAP);
      let most = 9;
      while (most > 1 && total(most) > hi - lo) most--;
      for (const rank of [1, 2, 3]) while (some.length && total(most) > hi - lo) {
        let i = -1, tight = Infinity;
        some.forEach((b, j) => { if (b.rank !== rank) return; const g = (some[j + 1]?.ft ?? bot) - (some[j - 1]?.ft ?? top); if (g < tight) { tight = g; i = j; } });
        if (i < 0) break;
        some = some.filter((_, j) => j !== i);
        left++;
      }
      // (what room is left over goes a line at a time to the words that want one)
      const n = some.map(b => Math.min(b.lines.length, most));
      for (let room = hi - lo - total(most), more = true; more;) { more = false; some.forEach((b, j) => { const lh = b.kind === "note" ? 14 : LH; if (n[j]! < b.lines.length && room >= lh) { n[j]!++; room -= lh; more = true; } }); }
      for (const [j, b] of some.entries()) {
        const most = n[j]!;
        b.hh = high(b, most);
        if (b.lines.length <= most) continue;
        cut++;
        b.lines = b.lines.slice(0, most);
        const end = b.lines[most - 1]!, run = end[end.length - 1]!;
        while (run.s.length > 1 && widthOf(end.map(q => q.s).join("") + "…", WORDS, "bold") > roomW) run.s = run.s.slice(0, -1);
        run.s = run.s.replace(/[\s,;.(]+$/, "") + "…";
      }
      settle(some.map(b => yOf(b.ft) - 1), some.map(b => b.hh), some.map(b => (b.kind === "unit" ? 3 : 1)), lo, hi, GAP).forEach((y, j) => { blocks.push(some[j]!); at.push(y); });
    }
    blocks.forEach((b, k) => {
      const y = at[k]!;
      if (b.kind === "hz") {
        const q = b.q!, ya = yOf(q.ft), col = horizonInk(q.key, T), word = q.said + (q.key === "strata" ? "" : ""), note = q.note;
        const w1 = widthOf(word, WORDS, "bold"), w2 = note ? widthOf(` · ${note}`, SMALL, "sans") : 0, fit = wx + 14 + w1 + w2 + 20 < wx1;
        const ty = y + 13.2;
        line(L.core[1], ya, wx + 4, ty - 4.2, col, 1.4, q.key === "strata" ? ` stroke-dasharray="4 3"` : "");
        p.push(`<text class="hzl" data-key="${q.key}" x="${r1(wx + 10)}" y="${r1(ty)}" font-size="${WORDS}" font-family="${SANS}" fill="${col}"><tspan font-weight="600">${esc(word)}</tspan>${fit && note ? `<tspan font-size="${SMALL}" fill="${T.dim}"> · ${esc(note)}</tspan>` : ""}</text>`);
        const x2 = wx + 10 + w1 + (fit ? w2 : 0);
        kept.push({ x0: wx + 10, x1: x2, y0: ty - 10, y1: ty + 3 });
        line(x2 + 8, ty - 4.2, wx1 + 8, ya, col, 1, ` stroke-opacity="${q.key === "native" ? 0.6 : 0.42}"${q.key === "strata" ? ` stroke-dasharray="4 3"` : ""}`);
        return;
      }
      const quiet = b.kind !== "unit", size = b.kind === "note" ? SMALL : WORDS, lh = b.kind === "note" ? 14 : LH, base = y + (b.kind === "note" ? 11 : 12.5), ya = yOf(b.ft), mid = base - 4.2;
      // the leader: from the core at its own depth, over to its words
      p.push(`<path class="leader" d="M${r1(L.core[1] + (quiet ? 2 : 0))} ${r1(ya)}h${quiet ? 3 : 5}L${r1(wx - 4)} ${r1(mid)}h4" stroke="${T.rule2}" stroke-width="1" fill="none"${b.kind === "note" ? ` stroke-dasharray="1.5 2.5"` : ""}/>`);
      if (slim) { /* the symbols are on the core, and a leader says the depth */ }
      else if (b.sym) { p.push(textOf({ x: wx + 5, y: base, s: b.sym, size: 12, face: "mono" }, T.text, ` font-weight="600" class="sym"`)); kept.push(boxOf(wx + 5, base, b.sym, 12, "mono")); }
      else { p.push(textOf({ x: wx + 5, y: base, s: b.range, size: SMALL, face: "mono" }, T.faint)); kept.push(boxOf(wx + 5, base, b.range, SMALL, "mono")); }
      b.lines.forEach((ln, j) => {
        const yy = base + j * lh, col = b.kind === "unit" ? T.dim : T.faint;
        p.push(`<text class="w ${b.kind}" x="${r1(tx)}" y="${r1(yy)}" font-family="${SANS}"${size !== SMALL ? ` font-size="${size}"` : ""} fill="${col}"${b.kind === "note" ? ` font-style="italic"` : ""}>${ln.map(q => (q.bold ? `<tspan font-weight="600" fill="${T.text}">${esc(q.s)}</tspan>` : esc(q.s))).join("")}</text>`);
        kept.push({ x0: tx, x1: tx + ln.reduce((s, q) => s + widthOf(q.s, size, q.bold ? "bold" : "sans"), 0), y0: yy - 0.76 * size, y1: yy + 0.22 * size });
      });
    });
  }
  // ---- a card has no words: each unit's symbol beside it, on a tick
  if (L.sym) {
    const us = units(h).filter(u => u.sym && u.base > top && u.top < bot);
    // (the thickest first: where two are too close, it is the thin one's that goes, and its core and its cursor still say it)
    const at: { y: number; u: Unit }[] = [];
    for (const u of [...us].sort((a, b) => b.base - b.top - (a.base - a.top))) { const [ya, yb] = [yOf(Math.max(top, u.top)), yOf(Math.min(bot, u.base))]; let y = (ya + yb) / 2; const over = tags.find(t => Math.abs(t.y - y) < 9); if (over) { const up = over.y - 9, down = over.y + 9; y = up - ya > yb - down ? up : down; } if (at.every(q => Math.abs(q.y - y) >= 13)) at.push({ y, u }); }
    for (const { y, u } of at.sort((a, b) => a.y - b.y)) say({ x: L.sym[0], y: y + 4, s: u.sym, size: SMALL, face: "mono" }, T.dim, ` class="sym"`);
  }

  // ---- the names over the columns, and their axes' numbers
  const head: string[] = [], hb: Box[] = [];
  const hsay = (t: Text, col: string, more = ""): void => { const b = boxOf(t.x, t.y, t.s, t.size, t.face, t.anchor); if (hb.some(k => meet(k, { ...b, x0: b.x0 - 2, x1: b.x1 + 2 }))) return; hb.push(b); head.push(textOf(t, col, more)); };
  hsay({ x: card ? 0 : 2, y: row1, s: byElev ? "Elev, ft" : card ? "ft" : "Depth, ft", size: SMALL, face: "sans" }, T.dim, ` class="hd"`);
  if (!card) {
    if (L.elev) hsay({ x: L.w - 2, y: row1, s: byElev ? "Depth, ft" : "Elev, ft", size: SMALL, face: "sans", anchor: "end" }, T.dim, ` class="hd"`);
    hsay({ x: L.core[0], y: row1, s: "Core", size: SMALL, face: "sans" }, T.dim, ` class="hd"`);
    if (L.words) hsay({ x: L.words[0] + 5, y: row1, s: "Description", size: SMALL, face: "sans" }, T.dim, ` class="hd"`);
    if (L.blows) hsay({ x: L.blows[0], y: row1, s: "per 6 in", size: SMALL, face: "sans" }, T.dim, ` class="hd"`);
  } else hsay({ x: L.w, y: row1, s: "Elev", size: SMALL, face: "sans", anchor: "end" }, T.dim, ` class="hd"`);
  for (const c2 of plots) {
    hsay({ x: c2.x0, y: row1, s: c2.title, size: SMALL, face: "sans" }, T.dim, ` class="hd" data-col="${c2.key}"`);
    for (const pass of [true, false]) for (const [v, s, tone] of c2.ticks) if (!!tone === pass) hsay({ x: xOn(c2, v), y: row2, s, size: SMALL, face: "mono", anchor: "middle" }, tone === "over" ? T.over : tone === "mid" ? T.mid : T.faint);
  }
  const rule = `<path d="M0 ${HH - 0.5}H${r1(L.w)}" stroke="${T.rule2}" fill="none"/>`;
  const defs = o.flat ? "" : `<defs>${CORE_DEFS}</defs>`;
  const svg = svgOf(card ? "log card" : "log sheet", L.w, H, defs + (heads ? head.join("") + (card ? "" : rule) : "") + p.join(""), `Boring ${h.id}: ${fmt(depth, 1)} ft`);
  return { svg, w: L.w, h: H, ppf, at: L, top, bot, yOf, ftOf, heading: svgOf("log heads", L.w, HH, head.join("") + rule), left, cut };
}

/** The scale a card's drawing is at: every hole about as tall as every other, the short ones no larger than a sheet's. */
export const cardScale = (depth: number): number => clamp(430 / Math.max(1, depth), 3.4, 15);

// ---- holes side by side ------------------------------------------------------------------------

export type Compared = {
  svg: string; w: number; h: number;
  /** The elevation at the top of every column, and pixels per foot down them. */
  zTop: number; zBot: number; ppf: number; yOf(z: number): number;
  /** The scale it is drawn at, as it says in its own foot: feet to an inch (96 px to the inch). */
  ft_per_in: number;
  /** Where each core's collar is drawn, and each horizon line between two holes that both met it. */
  collars: { id: string; x: number; y: number }[];
  links: { key: string; from: string; to: string }[];
};
/** Feet to an inch as it is said: whole feet from ten up, a tenth of a foot under. */
export const scaleSaid = (ft: number): string => (ft >= 9.95 ? String(Math.round(ft)) : (Math.round(ft * 10) / 10).toString());

/** Holes side by side on ONE elevation datum, the highest ground at the top, in the order given. `ppf` is the scale asked
 *  for; `room` is the height there is to draw in, when the whole set is to be seen at once (the scale is then the
 *  ceiling); `wide` is the width there is, which the holes are set across. */
export function compareSvg(holes: Hole[], o: { ppf: number; room?: number; wide?: number }): Compared {
  const T = NIGHT, CW = 46, NW = 44, PADL = 58, PADR = 58, PADT = 52, FOOT = 64, LEAST = 96;
  const zTop = Math.max(...holes.map(h => h.elev)) + 2, zBot = Math.min(...holes.map(h => h.elev - (h.depth || h.strata_base || 1))) - 2, span = Math.max(1, zTop - zBot);
  const ppf = o.room ? Math.min(o.ppf, Math.max(0.6, (o.room - PADT - FOOT) / span)) : o.ppf;
  const each = CW + 12 + NW + 30, n = holes.length, need = PADL + 36 + n * each + (n - 1) * LEAST * 0.4 + PADR;
  const W = Math.max(need, Math.min(o.wide ?? 0, PADL + PADR + n * 300), 440), H = Math.ceil(PADT + span * ppf + FOOT);
  const yOf = (z: number) => PADT + (zTop - z) * ppf, foot = PADT + span * ppf;
  const pitch = n > 1 ? (W - PADL - PADR - 36 - each) / (n - 1) : 0, xs = holes.map((_, i) => PADL + 36 + (n > 1 ? i * pitch : (W - PADL - PADR - each) / 2));
  const p: string[] = [], kept: Box[] = [], tag = (t: Text, col: string, more = "", must = false): void => {
    const b = boxOf(t.x, t.y, t.s, t.size, t.face, t.anchor);
    if (!must && kept.some(k => meet(k, b))) return;
    kept.push(b);
    p.push(`<text x="${r1(t.x)}" y="${r1(t.y)}" fill="${col}"${t.size !== SMALL ? ` font-size="${t.size}"` : ""}${t.face === "mono" ? "" : ` font-family="${SANS}"`}${t.face === "bold" ? ` font-weight="600"` : ""}${t.anchor && t.anchor !== "start" ? ` text-anchor="${t.anchor}"` : ""}${more}>${esc(t.s)}</text>`);
  };
  // the one datum: its elevations at both sides, ruled across behind everything
  const step = stepFor(ppf, 30);
  let rules = "";
  for (let z = Math.ceil(zBot / step) * step; z <= zTop; z += step) {
    rules += `M${PADL - 6} ${r1(yOf(z))}H${r1(W - PADR + 6)}`;
    tag({ x: PADL - 11, y: yOf(z) + 4, s: whole(z), size: SMALL, face: "mono", anchor: "end" }, T.dim, ` class="z" data-z="${z}"`);
    tag({ x: W - PADR + 11, y: yOf(z) + 4, s: whole(z), size: SMALL, face: "mono" }, T.faint);
  }
  p.unshift(`<path d="${rules}" stroke="${T.rule}" fill="none"/>`);
  tag({ x: PADL - 11, y: 20, s: "ft", size: SMALL, face: "sans", anchor: "end" }, T.faint);
  // what two neighbours both met is joined, straight, from the one's to the other's; under the cores
  const links: Compared["links"] = [], hz = holes.map(h => horizons(h).filter(q => q.key !== "strata"));
  for (const key of ["native", "rock", "water"] as const) for (let i = 0; i + 1 < n; i++) {
    const [a, b] = [hz[i]!.find(q => q.key === key), hz[i + 1]!.find(q => q.key === key)];
    if (!a || !b) continue;
    links.push({ key, from: holes[i]!.id, to: holes[i + 1]!.id });
    p.push(`<path class="lk lk-${key}" d="M${r1(xs[i]! + CW)} ${r1(yOf(holes[i]!.elev - a.ft))}L${r1(xs[i + 1]! - 5)} ${r1(yOf(holes[i + 1]!.elev - b.ft))}" stroke="${horizonInk(key, T)}" stroke-width="${key === "native" ? 1.8 : 1.3}" stroke-opacity=".75" fill="none"${key === "native" ? "" : ` stroke-dasharray="${key === "rock" ? "7 4" : "2.5 3"}"`}><title>${esc(`${a.said}: ${fmt(holes[i]!.elev - a.ft, 1)} ft at ${holes[i]!.id}, ${fmt(holes[i + 1]!.elev - b.ft, 1)} ft at ${holes[i + 1]!.id}`)}</title></path>`);
  }
  holes.forEach((h, i) => {
    const x = xs[i]!, y = (ft: number) => yOf(h.elev - ft), mid = x + CW / 2;
    tag({ x: mid, y: 19, s: h.id, size: 14, face: "bold", anchor: "middle" }, T.text, ` class="who" data-hole="${esc(h.id)}" tabindex="0" role="button"`, true);
    tag({ x: mid, y: 36, s: `${fmt(h.elev, 1)} ft · ${fmt(h.depth, 0)} deep`, size: SMALL, face: "mono", anchor: "middle" }, T.dim, "", true);
    // a plumb line from its name to its collar
    p.push(`<path d="M${r1(mid)} 42V${r1(y(0) - 3)}M${r1(x - 9)} ${r1(y(0))}h${CW + 14}" stroke="${T.rule2}" fill="none"/>`);
    p.push(`<g class="hole" data-hole="${esc(h.id)}">${core(h, { x, w: CW, yOf: y, ink: T, fine: true }).g}`);
    // the drives beside it: N, 0 to 50
    const nx = x + CW + 12;
    p.push(`<path d="M${r1(nx)} ${r1(y(0))}V${r1(y(h.depth))}" stroke="${T.rule2}" fill="none"/>`);
    let stems = "", stops = "";
    for (const s of h.spt) if (s.n != null || s.n_text) { const v = s.refusal || s.n == null ? null : clamp(s.n / N_MAX, 0, 1), ys = y((s.top + s.base) / 2); stems += `M${r1(nx)} ${r1(ys)}h${r1((v ?? 1) * NW)}`; if (v === null) stops += `M${r1(nx + NW)} ${r1(ys - 2.6)}v5.2`; else p.push(`<circle cx="${r1(nx + v * NW)}" cy="${r1(ys)}" r="2" fill="${T.data}"/>`); }
    p.push(`<path class="n" d="${stems}" stroke="${T.data}" stroke-opacity=".6" fill="none"/><path d="${stops}" stroke="${T.data}" stroke-width="1.5" fill="none"/>`);
    for (const q of hz[i]!) { const yy = y(q.ft), col = horizonInk(q.key, T); p.push(`<path class="hz" data-key="${q.key}" data-ft="${q.ft}" d="M${r1(x - 9)} ${r1(yy)}h${CW + 13}" stroke="#1B1611" stroke-opacity=".8" stroke-width="${q.key === "native" ? 4.4 : 3.4}" fill="none"/><path d="M${r1(x - 9)} ${r1(yy)}h${CW + 13}" stroke="${col}" stroke-width="${q.key === "native" ? 2.4 : 1.6}" fill="none"/>`); }
    p.push("</g>");
    // how far down each horizon is, at the core's left, one never on another
    // (and beside the line that comes to it from the hole at its left: under one that comes down to it, over one that comes up)
    const aside = (q: Horizon) => { const l = i ? hz[i - 1]!.find(z => z.key === q.key) : undefined; return l ? (yOf(holes[i - 1]!.elev - l.ft) > y(q.ft) ? -9 : 8) : 0; };
    const at = settle(hz[i]!.map(q => y(q.ft) - 6.5 + aside(q)), hz[i]!.map(() => 13), hz[i]!.map(q => (q.key === "native" ? 40 : 1)), y(0) - 8, foot + 8, 0);
    hz[i]!.forEach((q, k) => tag({ x: x - 13, y: at[k]! + 10.5, s: fmt(q.ft, 1), size: SMALL, face: "mono", anchor: "end" }, horizonInk(q.key, T), ` class="hzd" stroke="${T.ground}" stroke-width="4" paint-order="stroke" stroke-linejoin="round"`));
  });
  // how far apart two neighbours are
  for (let i = 0; i + 1 < n; i++) {
    const [a, b] = [holes[i]!, holes[i + 1]!], [x0, x1] = [xs[i]! + CW / 2, xs[i + 1]! + CW / 2], s = `${whole(Math.hypot(b.x - a.x, b.y - a.y))} ft`, half = widthOf(s, SMALL, "mono") / 2 + 7, yy = foot + 14, m = (x0 + x1) / 2;
    p.push(`<path d="M${r1(x0)} ${r1(yy - 4)}v8M${r1(x0)} ${r1(yy)}H${r1(m - half)}M${r1(m + half)} ${r1(yy)}H${r1(x1)}M${r1(x1)} ${r1(yy - 4)}v8" stroke="${T.rule2}" fill="none"/>`);
    tag({ x: m, y: yy + 4, s, size: SMALL, face: "mono", anchor: "middle" }, T.dim, ` class="apart"`, true);
  }
  // what the lines are, and the scale it is drawn at: whatever was asked for, this is what a ruler on it reads
  let kx = PADL;
  for (const [key, word] of [["native", "native contact"], ["rock", "top of bedrock"], ["water", "groundwater"]] as const) if (hz.some(q => q.some(z => z.key === key))) {
    p.push(`<path d="M${r1(kx)} ${r1(H - 25)}h20" stroke="${horizonInk(key, T)}" stroke-width="${key === "native" ? 2.4 : 1.6}" fill="none"/>`);
    tag({ x: kx + 27, y: H - 21, s: word, size: SMALL, face: "sans" }, T.dim, "", true);
    kx += 27 + widthOf(word, SMALL, "sans") + 20;
  }
  const ft_per_in = 96 / ppf, scale = `1 in = ${scaleSaid(ft_per_in)} ft · N 0–50 beside each · ft NAVD88`;
  tag({ x: PADL, y: H - 5, s: scale, size: SMALL, face: "sans" }, T.faint, ` class="scale"`, true);
  return { svg: svgOf("log blcmp", W, H, `<defs>${CORE_DEFS}</defs>${p.join("")}`, `${holes.map(h => h.id).join(", ")} on one elevation datum`), w: W, h: H, zTop, zBot, ppf, yOf, ft_per_in, collars: holes.map((h, i) => ({ id: h.id, x: xs[i]!, y: yOf(h.elev) })), links };
}

// ---- what is at a depth -----------------------------------------------------------------------

export type Read = { k: string; v: string; more?: string; tone?: "over" | "mid" | "contact" | "rock" | "water" };
/** Everything the log says at a depth: the unit, what changed in it, the drive, the readings within half a foot, the sample. */
export function readAt(h: Hole, ft: number, assays: Assay[] = []): Read[] {
  const out: Read[] = [], near = (d: number | null | undefined) => d != null && Math.abs(d - ft) <= 0.5, in_ = (a: number, b: number) => ft >= a - 1e-6 && ft <= b + 1e-6;
  for (const q of horizons(h)) if (Math.abs(q.ft - ft) <= 0.35) out.push({ k: q.said, v: `${fmt(q.ft, 1)} ft`, ...(q.note ? { more: q.note } : {}), ...(q.key === "strata" ? {} : { tone: q.key === "native" ? "contact" : q.key }) });
  const u = units(h).find(q => in_(q.top, q.base) && ft < q.base) ?? units(h).find(q => in_(q.top, q.base));
  if (u) {
    const s = h.strata[u.i]!;
    out.push({ k: classWord(u.cls), v: u.sym || (u.fam.startsWith("rock") ? "Rock" : "no symbol"), more: s.desc || s.name || "" });
    const ch = h.strata.filter((q, i) => i !== u.i && !names(q) && in_(q.top, q.base) && (q.desc || q.name) && q.top >= u.top - 1e-6).pop();
    if (ch) out.push({ k: `from ${fmt(ch.top, 1)} ft`, v: "", more: ch.desc || ch.name || "" });
  }
  const s = h.spt.find(q => in_(q.top, q.base));
  if (s) out.push({ k: s.ref, v: s.n_text ? `N ${s.n_text}` : "no count", more: [s.blows_6in ? s.blows_6in.join("-") : "", s.rec_pct != null ? `${whole(s.rec_pct)} % recovered` : ""].filter(Boolean).join(" · ") });
  const pen = h.pen.find(q => near(q.depth));
  if (pen) out.push({ k: "PP", v: `${fmt(pen.tsf, 2)} tsf` });
  const tests = h.tests.filter(q => (near(q.depth) || (q.interval && in_(q.interval[0], q.interval[1]))) && q.key !== "PP");
  const ph = tests.find(q => q.key === "pH");
  if (ph) out.push({ k: "pH", v: fmt(ph.value, 1), ...(ph.value < PH_ACID ? { tone: "over" as const } : {}) });
  const NAMES: Record<string, string> = { WC: "water", LL: "LL", PI: "PI", Fines: "fines", Gravel: "gravel", Sand: "sand", DD: "dry density", Su: "Su", C: "cohesion", phi: "φ", Cc: "Cc", Cr: "Cr" };
  const rest = new Map<string, string>();
  for (const q of tests) if (q.key !== "pH") rest.set(q.key, `${NAMES[q.key] ?? q.key} ${q.value % 1 ? fmt(q.value, q.value < 1 ? 2 : 1) : whole(q.value)}${q.unit === "deg" ? "°" : q.unit ? ` ${q.unit}` : ""}`);
  if (rest.size) out.push({ k: "Lab", v: "", more: [...rest.values()].join(" · ") });
  for (const a of assays) { const q = a.samples.find(z => ft >= z.top - 1e-6 && ft < z.base - 1e-6) ?? a.samples.find(z => in_(z.top, z.base)); if (q) out.push({ k: a.sym, v: `${q.said} ${a.unit}`, ...(q.under ? {} : a.rod !== undefined && q.v > a.rod ? { tone: "over" as const, more: "over the ROD level" } : a.pmb !== undefined && q.v > a.pmb ? { tone: "mid" as const, more: "over the PMB level" } : {}) }); }
  const n = h.notes.find(q => near(q.depth));
  if (n) out.push({ k: "Note", v: "", more: n.text });
  const m = h.methods.find(q => in_(q.top ?? 0, q.base ?? 0));
  if (m?.method) out.push({ k: "Drilled", v: "", more: m.method.toLowerCase() });
  return out;
}
