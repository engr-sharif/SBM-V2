// The 2025 boring logs, one hole at a time: the rows a log's card opens on,
// the strip log drawn as one SVG string, and the hole's four tables as CSV.
//
// A port of the current app's own drawing, and its output is the reference:
// the same columns, the same colours, the same words and the same numbers.
// It is PURE — a hole of the payload in, strings and plain data out, nothing
// read from a page or a global — so it runs in node as it is.
//
// Two rules the drawing keeps, both from the exported picture:
//   * every colour is a presentation ATTRIBUTE, never a class: the strip is
//     serialised into an image and a stylesheet does not travel with it;
//   * no two texts overlap. Each text is placed in order of importance and a
//     text that would land on one already placed is left out; its reading is
//     then in the <title> of the shape it belongs to (never inside a <text>).
//
// Nothing here reconciles the two contact statements. The logger's remark
// leads, the strata's reading is drawn beside it where the two differ, and
// each flag is named.

// ---- the payload ---------------------------------------------------------

export type Cls = "waste" | "native" | "bedrock" | "unknown";

/** One drilling method over a depth range (hand auger, sonic). */
export type Method = {
  top: number | null;
  base: number | null;
  method: string | null;
  logger: string;
  driller: string | null;
  contractor: string | null;
  equipment: string | null;
  start: string | null;
  end: string | null;
};

/** One logged unit. A primary row is a stratum; the others are changes inside it. */
export type Stratum = {
  top: number;
  base: number;
  type: string | null;
  cls: Cls;
  uscs: string | null;
  legend: string | null;
  name: string | null;
  desc: string;
  moisture: string | null;
  plasticity: string | null;
  primary: boolean;
  /** the class was carried down from the unit above */
  cls_inherited?: boolean;
};

export type Note = { depth: number; text: string };

/** One SPT drive. `blows_6in` for a full drive, `blows` and `pen_in` for a refusal. */
export type Spt = {
  top: number;
  base: number;
  ref: string;
  n_text: string | null;
  n: number | null;
  refusal: boolean;
  rec_pct: number | null;
  rec_in: number | null;
  blows_6in?: number[];
  blows?: number;
  pen_in?: number;
};

/** A pocket-penetrometer reading. */
export type Pen = { depth: number; tsf: number };

/** A lab or field value the logger wrote down, at a depth. */
export type Test = {
  key: string;
  value: number;
  unit: string | null;
  depth: number;
  interval?: [number, number];
  method?: string;
};

export type Water = {
  depth: number | null;
  encountered: boolean;
  perched: boolean;
  when: string | null;
  event: string | null;
  note: string | null;
};

export type Casing = { top: number | null; base: number | null; diam_in: number | null; note: string | null };

/** The class profile: the log reduced to waste / native / bedrock bands. */
export type Band = { top: number; base: number; cls: Cls };

/** The two contact statements and what they disagree about. */
export type Contacts = {
  waste_base_strata: number;
  native_top_strata: number | null;
  bedrock_top: number | null;
  waste_thickness_strata: number;
  waste_layered_below_native: boolean;
  native_remark: number;
  native_remarks_all: number[];
  native_contact: number;
  source: string;
  flags: string[];
};

export type Hole = {
  id: string;
  /** the surveyed coordinate, EPSG:6418 US survey feet */
  x: number;
  y: number;
  /** where the logging export plots it (a constant offset from x, y) */
  og_xy: [number, number];
  /** surveyed ground elevation, ft NAVD88 */
  elev: number;
  /** total depth drilled, ft below ground */
  depth: number;
  lat: number;
  lon: number;
  date_start: string;
  date_end: string;
  checked_by: string;
  type: string;
  methods: Method[];
  strata: Stratum[];
  notes: Note[];
  spt: Spt[];
  pen: Pen[];
  tests: Test[];
  water: Water | null;
  casing: Casing[];
  logger: string;
  method_words: string;
  profile: Band[];
  contacts: Contacts;
  strata_base: number;
};

// ---- the palette -----------------------------------------------------------

/** The class colours: the stylesheet's --bl-waste, --bl-native, --bl-rock,
 *  --bl-unknown and --bl-contact. One palette for the strip, the 3D stick and
 *  the legend. */
export const PALETTE: Readonly<Record<string, string>> = {
  waste: "#E0733F", native: "#7FC77A", bedrock: "#9B8BD6",
  unknown: "#6C7F8A", contact: "#FFD34D",
};

export function classColor(cls: string): string {
  return PALETTE[cls] ?? "#6C7F8A";
}

const CLASS_WORD: Record<string, string> = {
  waste: "mine waste", native: "native soil", bedrock: "bedrock", unknown: "not classed",
};

// ---- formatting, as the current app formats --------------------------------

/** A number to d decimals with thousands separators; a dash for no number. */
export function fmt(v: number | null | undefined, d = 1): string {
  return v == null || isNaN(v) ? "—"
    : v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
}
const fmt0 = (v: number | null | undefined): string =>
  v == null || isNaN(v) ? "—" : Math.round(v).toLocaleString("en-US");
const clamp = (v: number, a: number, b: number): number => v < a ? a : v > b ? b : v;
const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
const esc = (s: string): string => s.replace(/[&<>"']/g, c => ESC[c] ?? c);

/** The two statements differ by more than a hundredth of a foot. */
export const differs = (a: number | null | undefined, b: number | null | undefined): boolean =>
  a != null && b != null && Math.abs(a - b) > 0.01;

// ---- the card --------------------------------------------------------------

/** The rows a log's card opens on, in the card's order and words. */
export function summary(h: Hole): [string, string][] {
  const c = h.contacts, w = h.water;
  const m0 = h.methods[0];
  const rows: [string, string][] = [];
  rows.push(["Native contact", c.native_contact == null ? "not stated"
    : `${fmt(c.native_contact, 1)} ft · ${c.source === "remark" ? "logger's remark" : "from the strata"}`]);
  if (c.waste_base_strata != null)
    rows.push(["Waste base — strata", `${fmt(c.waste_base_strata, 1)} ft`
      + (c.waste_thickness_strata != null ? ` · ${fmt(c.waste_thickness_strata, 1)} ft of waste` : "")]);
  rows.push(["Bedrock", c.bedrock_top == null ? "not reached" : `${fmt(c.bedrock_top, 1)} ft`]);
  rows.push(["Groundwater", w && w.encountered && w.depth != null
    ? `${fmt(w.depth, 1)} ft bgs${w.perched ? " · perched" : ""}${w.event ? " · " + w.event.toLowerCase() : ""}`
    : (w ? "not encountered" : "not recorded")]);
  rows.push(["Total depth", `${fmt(h.depth, 1)} ft`
    + (h.elev != null ? ` · base ${fmt(h.elev - h.depth, 1)} ft` : "")]);
  if (h.elev != null) rows.push(["Ground elevation", `${fmt(h.elev, 1)} ft`]);
  rows.push(["Drilled", `${h.date_start || "—"}${h.date_end && h.date_end !== h.date_start ? " to " + h.date_end : ""}`
    + ` · ${h.method_words || "—"}`]);
  rows.push(["Logged by", `${h.logger || "—"}${h.checked_by ? " · checked " + h.checked_by : ""}`]);
  if (m0 && (m0.driller || m0.contractor))
    rows.push(["Driller", [m0.driller, m0.contractor, m0.equipment].filter(Boolean).join(" · ")]);
  if (c.flags.length) rows.push(["Flags", c.flags.join(" · ")]);
  return rows;
}

/** The three lines a boring's popup leads with, before its attribute table. */
export function lead(h: Hole): string[] {
  const c = h.contacts;
  const bits: string[] = [];
  if (c.native_contact != null)
    bits.push(`native contact ${fmt(c.native_contact, 1)} ft (${c.source === "remark" ? "logger's remark" : "from strata"})`);
  if (c.waste_thickness_strata != null)
    bits.push(`${fmt(c.waste_thickness_strata, 1)} ft of waste logged`);
  const w = h.water;
  bits.push(w && w.encountered && w.depth != null
    ? `groundwater ${fmt(w.depth, 1)} ft bgs${w.perched ? " (perched)" : ""}`
    : "groundwater not encountered");
  return bits;
}

// ---- the strip log -----------------------------------------------------------

// The card is ~300 px wide and every column was sized against that.
const W = 300, TOPM = 26, BOTM = 22;
const AX = 20;                 // depth labels end here
const MET = [22, 26] as const; // drilling-method strip
const PROF = [29, 47] as const; // the class profile band
const STR = [50, 106] as const; // the primary strata boxes
const SPT = [110, 190] as const; // SPT N (0–50) and PP (0–4.5 tsf)
const SPT_TXT = 28;            // room kept at its right for the N
const PHC = [194, 244] as const; // pH, 2–8
const EAX = 248;               // elevation labels start here
const N_MAX = 50, PP_MAX = 4.5, PH_LO = 2, PH_HI = 8, PH_ACID = 4;
// a dark halo under any label that crosses a column
const HALO = ' stroke="#0D1215" stroke-width="2.6" paint-order="stroke" stroke-linejoin="round"';

/** The depth axis's tick spacing, ft. */
export const tickStep = (depth: number): number => depth <= 30 ? 5 : depth <= 80 ? 10 : 20;

// How wide a text is taken to be: the strip's one face is monospace, at 0.62
// of an em a character — a little wide, so a text that is kept never lands on
// its neighbour. Its height is one em, four fifths of it above the baseline.
export const MONO_EM = 0.62;
/** Two texts may share at most this much of a box, px, in both directions. */
const SLACK = 0.5;

// The order texts are placed in: the higher first. A text that lands on one
// already placed is left out.
const PRI = { head: 9, ph4: 8, contact: 7, td: 6, strata: 5, water: 4, uscs: 3, spt: 2, tick: 1 } as const;

type Box = { x0: number; x1: number; y0: number; y1: number };
type Txt = { x: number; y: number; s: string; col: string; size: number; anchor: string | null; extra: string; pri: number; owner: Own | null };
// a shape that can carry the reading of a text left out
type Own = { head: string; title: string; notes: string[]; close: string };
type Part = { k: "raw"; s: string } | { k: "text"; t: Txt } | { k: "own"; o: Own };

/** The box a text is taken to fill, from its position, anchor, size and length. */
export function textBox(x: number, y: number, s: string, size: number, anchor: string | null): Box {
  const w = [...s].length * size * MONO_EM;
  const x0 = anchor === "end" ? x - w : anchor === "middle" ? x - w / 2 : x;
  return { x0, x1: x0 + w, y0: y - 0.8 * size, y1: y + 0.2 * size };
}
const hits = (a: Box, b: Box, slack: number): boolean =>
  Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > slack && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > slack;

/** The strip log as one SVG string, the results card's strip at its 300-px width. */
export function stripLog(h: Hole, width: number = W): string {
  // the columns are laid out for 300 px; a wider drawing is the same strip on a wider sheet
  const SW = Math.max(W, width);
  const depth = h.depth || h.strata_base || 1;
  // 6 px/ft is the floor the card scrolls at; a short hole is drawn bigger
  const ppf = clamp(520 / depth, 6, 14);
  const Y = (ft: number): number => TOPM + ft * ppf;
  const H = TOPM + depth * ppf + BOTM;
  const el = h.elev;
  const p: Part[] = [];
  const raw = (s: string): void => { p.push({ k: "raw", s }); };
  const lineHead = (x1: number, y1: number, x2: number, y2: number, col: string, w: number, dash: string | null, cls: string, attrs: string): string =>
    `<line class="${cls}" x1="${x1.toFixed(1)}" y1="${y1.toFixed(1)}" x2="${x2.toFixed(1)}" y2="${y2.toFixed(1)}"`
    + ` stroke="${col}" stroke-width="${w || 1}"${dash ? ` stroke-dasharray="${dash}"` : ""}${attrs}`;
  const line = (x1: number, y1: number, x2: number, y2: number, col: string, w: number, dash: string | null = null, cls = "", attrs = ""): Own => {
    const o: Own = { head: lineHead(x1, y1, x2, y2, col, w, dash, cls, attrs), title: "", notes: [], close: "line" };
    p.push({ k: "own", o });
    return o;
  };
  const text = (x: number, y: number, s: string, col: string, size: number, anchor: string | null, pri: number, owner: Own | null = null, extra = ""): void => {
    p.push({ k: "text", t: { x, y, s, col, size, anchor, extra, pri, owner } });
  };

  // --- column headings
  text(PROF[0], 10, "cls", "#8FA3AE", 8.5, null, PRI.head);
  text(STR[0], 10, "strata", "#8FA3AE", 8.5, null, PRI.head);
  text(SPT[0], 10, "SPT · PP", "#8FA3AE", 8.5, null, PRI.head);
  text(PHC[0], 10, "pH", "#8FA3AE", 8.5, null, PRI.head);
  text(EAX, 10, "elev", "#8FA3AE", 8.5, null, PRI.head);
  text(AX, 10, "ft bgs", "#8FA3AE", 8.5, "end", PRI.head);

  // --- the depth / elevation axes
  const step = tickStep(depth);
  for (let ft = 0; ft <= depth + 1e-6; ft += step) {
    const y = Y(Math.min(ft, depth));
    const g = line(AX + 1, y, EAX - 3, y, "rgba(44,59,69,.55)", 1);
    text(AX - 2, y + 3, String(Math.round(ft)), "#6C7F8A", 8.5, "end", PRI.tick, g);
    if (el != null) text(EAX, y + 3, fmt0(el - ft), "#6C7F8A", 8.5, null, PRI.tick, g);
  }
  // the last foot is where the hole was terminated — always labelled
  const yEnd = Y(depth);
  const td = line(AX + 1, yEnd, EAX - 3, yEnd, "#3A4C58", 1.2);
  text(AX - 2, yEnd + 9, fmt(depth, 1), "#C3D0D7", 8.5, "end", PRI.td, td);

  // --- the drilling-method strip (hand auger vs sonic)
  for (const m of h.methods) {
    const y0 = Y(Math.max(0, m.top ?? 0)), y1 = Y(Math.min(depth, m.base ?? 0));
    if (y1 - y0 < 0.5) continue;
    const auger = /auger/i.test(m.method || "");
    raw(`<rect class="blmethod" x="${MET[0]}" y="${y0.toFixed(1)}" width="${MET[1] - MET[0]}"`
      + ` height="${(y1 - y0).toFixed(1)}" fill="${auger ? "#3E5763" : "#26343D"}"`
      + ` stroke="#0D1215" stroke-width=".5"><title>${esc(m.method || "")} `
      + `${fmt(m.top, 1)}–${fmt(m.base, 1)} ft</title></rect>`);
  }

  // --- column 1: the class profile (no word in the band: the legend and the title name it)
  for (const r of h.profile) {
    const y0 = Y(Math.max(0, r.top)), y1 = Y(Math.min(depth, r.base));
    if (y1 - y0 < 0.4) continue;
    raw(`<rect class="blprof" data-cls="${esc(r.cls)}" x="${PROF[0]}" y="${y0.toFixed(1)}"`
      + ` width="${PROF[1] - PROF[0]}" height="${(y1 - y0).toFixed(1)}" fill="${classColor(r.cls)}"`
      + ` fill-opacity=".85" stroke="#0D1215" stroke-width=".6">`
      + `<title>${esc(CLASS_WORD[r.cls] || r.cls)} ${fmt(r.top, 1)}–${fmt(r.base, 1)} ft</title></rect>`);
  }

  // --- column 2: the primary strata, the USCS symbol in the box
  h.strata.forEach((s, i) => {
    const y0 = Y(Math.max(0, s.top)), y1 = Y(Math.min(depth, s.base));
    if (!s.primary) {
      // a change inside a stratum is a tick on the box's right edge
      if (y0 > TOPM && y0 < Y(depth))
        raw(`<line class="blsub" data-i="${i}" x1="${(STR[1] - 9).toFixed(1)}" y1="${y0.toFixed(1)}"`
          + ` x2="${STR[1]}" y2="${y0.toFixed(1)}" stroke="#8FA3AE" stroke-width="1">`
          + `<title>${esc((s.name || s.uscs || "sub-unit") + " @ " + fmt(s.top, 1) + " ft")}</title></line>`);
      return;
    }
    if (y1 - y0 < 0.4) return;
    // the box's title already carries the symbol, so a symbol left out loses nothing
    raw(`<rect class="blstrat" data-i="${i}" x="${STR[0]}" y="${y0.toFixed(1)}"`
      + ` width="${STR[1] - STR[0]}" height="${(y1 - y0).toFixed(1)}" fill="${classColor(s.cls)}"`
      + ` fill-opacity=".22" stroke="${classColor(s.cls)}" stroke-width=".8" style="cursor:pointer">`
      + `<title>${esc(fmt(s.top, 1) + "–" + fmt(s.base, 1) + " ft  " + (s.uscs || "") + "  " + (s.desc || s.name || ""))}</title></rect>`);
    if (y1 - y0 > 10 && s.uscs)
      text(STR[0] + 3, (y0 + y1) / 2 + 3.2, s.uscs, "#E8EEF1", 9, null, PRI.uscs, null, ' font-weight="600"');
  });

  // --- column 3: SPT and the pocket penetrometer. The N axis stops SPT_TXT
  // short of the column's edge, so a 50-blow bar and its number never meet.
  const nW = SPT[1] - SPT_TXT - SPT[0];
  const nx = (n: number): number => SPT[0] + nW * clamp(n / N_MAX, 0, 1);
  line(SPT[0], TOPM, SPT[0], Y(depth), "rgba(44,59,69,.9)", 1);
  for (const s of h.spt) {
    const y = Y(clamp((s.top + s.base) / 2, 0, depth));
    const ref = s.refusal || s.n == null;
    const w = ref || s.n == null ? nW : Math.max(1.5, nx(s.n) - SPT[0]);
    // the bar's title carries N, so a number left out loses nothing
    raw(`<rect class="blspt" data-ref="${esc(s.ref || "")}" data-n="${s.n == null ? "" : s.n}"`
      + ` data-refusal="${ref ? 1 : 0}" x="${SPT[0]}" y="${(y - 2.5).toFixed(1)}" width="${w.toFixed(1)}"`
      + ` height="5" fill="${ref ? "#E4796A" : "#4FB3CE"}" fill-opacity="${ref ? ".9" : ".8"}">`
      + `<title>${esc((s.ref || "") + "  " + fmt(s.top, 1) + "–" + fmt(s.base, 1) + " ft  N = " + (s.n_text || "—")
          + (s.rec_pct != null ? "  rec " + fmt0(s.rec_pct) + "%" : "")
          + (s.blows_6in ? "  " + s.blows_6in.map(b => fmt0(b)).join("-") : ""))}</title></rect>`);
    text(SPT[1], y + 3, s.n_text || "—", ref ? "#E4796A" : "#C3D0D7", 8, "end", PRI.spt);
  }
  for (const q of h.pen) {
    const y = Y(clamp(q.depth, 0, depth));
    const x = SPT[0] + nW * clamp(q.tsf / PP_MAX, 0, 1);
    raw(`<path class="blpen" d="M${x.toFixed(1)} ${(y - 3).toFixed(1)} L${(x + 3).toFixed(1)} ${y.toFixed(1)} `
      + `L${x.toFixed(1)} ${(y + 3).toFixed(1)} L${(x - 3).toFixed(1)} ${y.toFixed(1)} Z" fill="none"`
      + ` stroke="#E8B34B" stroke-width="1"><title>pocket penetrometer ${fmt(q.tsf, 2)} tsf @ ${fmt(q.depth, 2)} ft</title></path>`);
  }

  // --- column 4: pH against the acid-generating threshold (under 4 is the
  // mine waste's signature on this site)
  const phx = (v: number): number => PHC[0] + (PHC[1] - PHC[0]) * clamp((v - PH_LO) / (PH_HI - PH_LO), 0, 1);
  line(PHC[0], TOPM, PHC[0], Y(depth), "rgba(44,59,69,.9)", 1);
  const ph4 = line(phx(PH_ACID), TOPM, phx(PH_ACID), Y(depth), "#E4796A", 1, "2 3", "blph4");
  text(phx(PH_ACID) + 2, TOPM - 2, "pH 4", "#E4796A", 8, null, PRI.ph4, ph4);
  for (const t of h.tests) {
    if (t.key !== "pH" || t.depth == null) continue;
    const y = Y(clamp(t.depth, 0, depth)), x = phx(t.value);
    raw(`<circle class="blph" data-ph="${t.value}" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="2.6"`
      + ` fill="${t.value < PH_ACID ? "#E4796A" : "#7CD0E6"}">`
      + `<title>pH ${fmt(t.value, 1)} @ ${fmt(t.depth, 2)} ft</title></circle>`);
  }

  // --- the two contact statements
  const c = h.contacts;
  const nc = c.native_contact, sc = c.waste_base_strata;
  if (sc != null && differs(sc, nc)) {
    const y = Y(clamp(sc, 0, depth));
    const o = line(AX + 1, y, EAX - 3, y, "#C3D0D7", 1, "5 3", "blstrataline", ` data-ft="${sc}"`);
    text(EAX - 4, y - 3, `strata ${fmt(sc, 1)} ft`, "#C3D0D7", 8, "end", PRI.strata, o, HALO);
  }
  if (nc != null) {
    const y = Y(clamp(nc, 0, depth));
    const o = line(AX + 1, y, EAX - 3, y, classColor("contact"), 2, null, "blcontact",
      ` data-ft="${nc}" data-src="${esc(c.source || "")}"`);
    text(AX + 3, y - 4, `native contact ${fmt(nc, 1)} ft · ${c.source === "remark" ? "remark" : "strata"}`,
      classColor("contact"), 8.5, null, PRI.contact, o, ' font-weight="600"' + HALO);
  }

  // --- the water level
  const w = h.water;
  if (w && w.encountered && w.depth != null) {
    const y = Y(clamp(w.depth, 0, depth));
    const o = line(AX + 1, y, EAX - 3, y, "#55C1FF", 1, "4 2");
    // the standard inverted triangle, sitting on the level it marks
    const wx = STR[0] + 2;
    raw(`<polygon class="blwater" data-ft="${w.depth}" points="${wx},${(y - 6).toFixed(1)} `
      + `${(wx + 10)},${(y - 6).toFixed(1)} ${(wx + 5)},${y.toFixed(1)}" fill="#55C1FF">`
      + `<title>groundwater ${fmt(w.depth, 1)} ft bgs${w.perched ? " (perched)" : ""}`
      + `${w.event ? " — " + esc(w.event) : ""}</title></polygon>`);
    text(wx + 13, y - 1, `GW ${fmt(w.depth, 1)} ft${w.perched ? " (perched)" : ""}`, "#9FDCFF", 8, null, PRI.water, o, HALO);
  }

  // --- place the texts, the most important first
  const texts = p.flatMap(q => q.k === "text" ? [q.t] : []);
  const order = texts.map((t, i) => ({ t, i })).sort((a, b) => b.t.pri - a.t.pri || a.i - b.i);
  const kept = new Set<Txt>();
  const boxes: Box[] = [];
  for (const { t } of order) {
    const b = textBox(t.x, t.y, t.s, t.size, t.anchor);
    if (boxes.some(o => hits(o, b, SLACK))) { if (t.owner) t.owner.notes.push(t.s); continue; }
    boxes.push(b);
    kept.add(t);
  }

  const out = p.map(q => {
    if (q.k === "raw") return q.s;
    if (q.k === "own") {
      const o = q.o, tt = [o.title, ...o.notes].filter(Boolean).join(" · ");
      return tt ? `${o.head}><title>${esc(tt)}</title></${o.close}>` : `${o.head}/>`;
    }
    const t = q.t;
    if (!kept.has(t)) return "";
    return `<text x="${t.x.toFixed(1)}" y="${t.y.toFixed(1)}" fill="${t.col}" font-size="${t.size || 9}"`
      + `${t.anchor ? ` text-anchor="${t.anchor}"` : ""}${t.extra}>${esc(t.s)}</text>`;
  });

  const HH = Math.ceil(H);
  return `<svg class="blsvg" viewBox="0 0 ${SW} ${HH}" width="${SW}" height="${HH}"`
    + ` xmlns="http://www.w3.org/2000/svg" role="img">`
    + `<style>text{font-family:"SF Mono",ui-monospace,Consolas,Menlo,monospace;font-size:9px}</style>`
    + `<rect x="0" y="0" width="${SW}" height="${HH}" fill="none"/>`
    + out.join("") + `</svg>`;
}

// ---- CSV -----------------------------------------------------------------------

// One long table with a `table` column (strata / spt / pen / tests) rather than
// four files: a hole's log is one thing.
const q = (v: string | number | null | undefined): string =>
  v == null || v === "" ? "" : `"${String(v).replace(/"/g, '""')}"`;

/** The hole's four tables as one CSV. */
export function logCsv(h: Hole): string {
  let out = "table,hole,top_ft,base_ft,depth_ft,key,value,unit,text\n";
  for (const s of h.strata)
    out += `strata,${q(h.id)},${s.top},${s.base},,${q(s.uscs)},,,${q((s.primary ? "" : "[sub-unit] ") + (s.desc || s.name || ""))}\n`;
  for (const s of h.spt)
    out += `spt,${q(h.id)},${s.top},${s.base},,${q(s.ref)},${s.n == null ? "" : s.n},${q("blows/ft")},`
      + `${q((s.n_text || "") + (s.refusal ? " refusal" : "") + (s.rec_pct != null ? ", rec " + s.rec_pct + "%" : "")
            + (s.blows_6in ? ", " + s.blows_6in.join("-") : ""))}\n`;
  for (const p of h.pen)
    out += `pen,${q(h.id)},,,${p.depth},PP,${p.tsf},tsf,\n`;
  for (const t of h.tests)
    out += `tests,${q(h.id)},${t.interval ? t.interval[0] : ""},${t.interval ? t.interval[1] : ""},`
      + `${t.depth == null ? "" : t.depth},${q(t.key)},${t.value},${q(t.unit)},${q(t.method)}\n`;
  return out;
}
