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

// ---- the column renderer ---------------------------------------------------------
//
// Every face of a boring that is drawn as a COLUMN — the mini chip, the stick
// a fence and a compare place at their stations, the log sheet — is one
// function placed differently. `g` is an SVG fragment with no transform of its
// own (the caller places it) and `defs` the <defs> of exactly the patterns it
// used. Ported: the `mini` and `stick` tiers, both datums. The `sheet` tier
// (the log window and the printed page: descriptions, lab chips, remarks,
// blows, pH and penetrometer columns, the heading band and the horizon tags)
// is NOT ported yet; asking for it throws rather than drawing something else.

/** The class word a key or a legend prints. */
export const classWord = (c: string): string => CLASS_WORD[c] ?? c;

// The graphic-log patterns. The CLASS is the tint and the USCS is the
// PATTERN, so waste that is a clayey sand reads as orange-tinted SC and native
// SC as green-tinted SC. The pattern column is drawn on light paper in both
// themes: the pattern ink is near-black by convention and would vanish on the
// dark panel.
const PAPER = "#F1EFE8", PINK = "#2A2A2A";
const TILE = 24;
const PAT: Record<string, (k: string) => string> = {
  // gravel: large open circles, scattered
  gravel: k => `<circle cx="6" cy="6" r="3.3" fill="none" stroke="${k}" stroke-width=".9"/>`
    + `<circle cx="17.5" cy="15" r="2.6" fill="none" stroke="${k}" stroke-width=".9"/>`
    + `<circle cx="10" cy="19" r="1.9" fill="none" stroke="${k}" stroke-width=".9"/>`,
  // sand: fine dots
  sand: k => [[4, 5], [12, 3], [19, 7], [7, 12], [16, 14], [3, 18], [11, 20], [20, 21]]
    .map(([x, y]) => `<circle cx="${x}" cy="${y}" r=".95" fill="${k}"/>`).join(""),
  // ML: short horizontal dashes
  M: k => `<path d="M2 6h7M13 6h7M6 14h7M17 14h5M2 21h6M12 21h8" stroke="${k}" stroke-width=".85" fill="none"/>`,
  // CL: horizontal lines
  C: k => `<path d="M0 6h24M0 14h24M0 22h24" stroke="${k}" stroke-width=".85" fill="none"/>`,
  // MH: long dashes
  MH: k => `<path d="M1 7h14M9 17h14" stroke="${k}" stroke-width=".95" fill="none"/>`,
  // CH: close horizontal lines
  CH: k => `<path d="M0 3h24M0 8h24M0 13h24M0 18h24M0 23h24" stroke="${k}" stroke-width=".8" fill="none"/>`,
  // organic: grass ticks
  org: k => `<path d="M4 20v-6M4 14l-2.5-3M4 14l2.5-3M14 22v-7M14 15l-2.5-3M14 15l2.5-3"`
    + ` stroke="${k}" stroke-width=".85" fill="none"/>`,
  // bedrock: brick
  rock: k => `<path d="M0 8h24M0 16h24M0 24h24M8 0v8M16 8v8M8 16v8M0 0v8M24 8v8" stroke="${k}" stroke-width=".85" fill="none"/>`,
  // mudstone: dashed brick
  rockmd: k => `<path d="M0 8h10M14 8h10M0 16h6M10 16h8M22 16h2M0 24h10M14 24h10M8 0v8M16 8v8M8 16v8"`
    + ` stroke="${k}" stroke-width=".8" stroke-dasharray="3 2" fill="none"/>`,
  // described but not classified: a diagonal hatch, so a blank is never read
  none: k => `<path d="M-6 6L6 -6M0 24L24 0M18 30L30 18" stroke="${k}" stroke-width=".8" fill="none"/>`,
};

/** The pattern family of one stratum, from its USCS symbol and its type. */
export function famOf(s: Pick<Stratum, "uscs" | "desc" | "name" | "legend" | "cls" | "type">): string {
  const u = String(s.uscs || "").toUpperCase().replace(/\s+/g, "");
  const words = String(s.desc || "") + " " + String(s.name || "") + " " + String(s.legend || "");
  if (s.cls === "bedrock" || s.type === "Rock" || /^(BEDROCK|ROCK)$/.test(u))
    return /MUDSTONE|SHALE|CLAYSTONE/i.test(words) ? "rockmd" : "rock";
  if (!u || u === "BEDROCK") return "none";
  const toks = u.split(/[-/]/).filter(Boolean);
  const a = toks[0] || "", p = a[0], q2 = a[1];
  if (p === "G" || p === "S") {
    const coarse = p === "G" ? "gravel" : "sand";
    let f: string | null = (q2 === "M" || q2 === "C") ? q2 : null;
    if (!f) for (const t of toks.slice(1)) { if (t[1] === "M" || t[1] === "C") { f = t[1]; break; } }
    return f ? coarse + "+" + f : coarse;
  }
  // a fines-only symbol: the second letter is the plasticity, MH and CH denser
  if (p === "M" || p === "C") return q2 === "H" ? p + "H" : p;
  if (p === "O" || p === "P") return "org";
  return "none";
}
export const patternId = (fam: string, cls: string): string => "blp_" + fam.replace("+", "_") + "_" + cls;

/** A USCS symbol, or an em dash: the payload carries the word "Bedrock" where
 *  a hole logged rock, and a word is wider than the column at every tier. */
export function uscsSymbol(u: string | null | undefined): string {
  const t = String(u == null ? "" : u).trim().toUpperCase();
  return /^[A-Z]{1,2}([-/][A-Z]{1,2})?$/.test(t) ? t : "—";
}

/** The <defs> for exactly the "family|class" pairs a drawing uses. */
export function defsFor(pairs: Iterable<string>): string {
  const out: string[] = [];
  for (const key of pairs) {
    const [fam = "", cls = ""] = key.split("|");
    const body = fam.split("+").map(p => (PAT[p] ?? PAT.none!)(PINK)).join("");
    out.push(`<pattern id="${patternId(fam, cls)}" width="${TILE}" height="${TILE}"`
      + ` patternUnits="userSpaceOnUse">`
      + `<rect width="${TILE}" height="${TILE}" fill="${PAPER}"/>`
      + `<rect width="${TILE}" height="${TILE}" fill="${classColor(cls)}" fill-opacity=".34"/>`
      + body + `</pattern>`);
  }
  return out.length ? `<defs>${out.join("")}</defs>` : "";
}

/** A lane: one column's vertical stack. A box is pushed below the last by
 *  `gap`, and refused (null) when the push would carry its bottom past
 *  `limit` — what is refused is left out, never overprinted. */
export function lane(gap: number): { at(y: number, hh: number, limit: number | null): number | null; reset(): void } {
  let last = -1e9;
  return {
    at(y, hh, limit) {
      const yy = Math.max(y, last + gap);
      if (limit != null && yy + hh > limit) return null;
      last = yy + hh;
      return yy;
    },
    reset() { last = -1e9; },
  };
}

export type Tier = "mini" | "stick" | "sheet";
export type ColumnOpts = {
  tier?: Tier;
  /** px per foot: a scale, never a fit */
  ppf?: number;
  datum?: "depth" | "elev";
  /** the elevation window, with datum "elev" */
  zTop?: number;
  zBot?: number;
  /** the depth window, with datum "depth" */
  top?: number;
  bot?: number;
  w?: number;
  padTop?: number;
  padBot?: number;
  headings?: boolean;
  print?: boolean;
  axes?: boolean;
  /** columnSvg only: the CSS size of the standalone svg */
  cssW?: number | string;
  cssH?: number | string;
};
export type Column = {
  g: string; defs: string; w: number; h: number; ppf: number;
  top: number; bot: number; yOf: (ft: number) => number; pairs: string[];
  /** every text drawn, in the column's own frame: what a placer around it must avoid */
  texts: { x: number; y: number; s: string; size: number; anchor: string | null }[];
};

const TIER_W: Record<Tier, number> = { mini: 36, stick: 90, sheet: 900 };
const THEME = {
  dark: { ax: "#6C7F8A", hd: "#8FA3AE", ink: "#C3D0D7", grid: "rgba(44,59,69,.55)",
          rule: "#3A4C58", box: "#26343D", box2: "#3E5763", halo: "#0D1215" },
  print: { ax: "#444", hd: "#333", ink: "#111", grid: "#ccc",
           rule: "#111", box: "#e6e6e6", box2: "#c9c9c9", halo: "#ffffff" },
} as const;

type Layout = {
  ax: number; fs: number; eax: number | null; grid: boolean;
  prof: [number, number] | null; gl: [number, number] | null; smp: [number, number] | null;
};
function layoutFor(tier: Tier, W: number): Layout {
  if (tier === "mini") return { ax: 0, fs: 7, eax: null, grid: false, prof: [0, W], gl: null, smp: null };
  if (tier === "stick") return { ax: 16, fs: 7.5, eax: null, grid: false, prof: [18, 24],
                                 gl: [26, W - 22], smp: [W - 20, W - 2] };
  // the sheet layout (from both ends, the description taking what is left)
  // goes here with the sheet tier
  throw new Error("the sheet tier of the column renderer is not ported");
}

/** One boring as a column. */
export function column(h: Hole, opts: ColumnOpts = {}): Column {
  const o = opts;
  const tier: Tier = o.tier || "sheet";
  const T = o.print ? THEME.print : THEME.dark;
  const W = Math.max(20, o.w || TIER_W[tier] || 90);
  const depth = h.depth || h.strata_base || 1;
  const elev = h.elev;

  // the window, in DEPTH feet, whichever datum was asked for; an elevation
  // window (a fence's) may start above the ground, so `top` may be negative
  let top = o.top != null ? o.top : 0;
  let bot = o.bot != null ? o.bot : depth;
  let y0ft = top;
  const useElev = o.datum === "elev" && elev != null;
  if (useElev) {
    const zT = o.zTop != null ? o.zTop : elev;
    const zB = o.zBot != null ? o.zBot : elev - depth;
    top = elev - zT; bot = elev - zB;
    y0ft = top;
  }
  const ppf = o.ppf || (tier === "sheet" ? 19.2 : tier === "stick" ? 3 : 2);
  // the shared datum is set by zTop and nothing else: the top of the window
  // lands on padTop for every column on a drawing
  const PADT = o.padTop != null ? o.padTop : (tier === "sheet" ? (o.headings ? 30 : 16) : 2);
  const yOf = (ft: number): number => PADT + (ft - y0ft) * ppf;
  const PADB = o.padBot != null ? o.padBot : (tier === "sheet" ? 22 : 2);
  const H = Math.ceil(PADT + (bot - y0ft) * ppf + PADB);
  // nothing outside the hole is drawn; the window may be bigger than it is
  const cTop = Math.max(top, 0), cBot = Math.min(bot, depth);

  const p: string[] = [], pairs = new Set<string>();
  const texts: Column["texts"] = [];
  const line = (x1: number, y1: number, x2: number, y2: number, col: string, w: number, dash: string | null = null, cls: string | null = null, at = ""): string =>
    `<line${cls ? ` class="${cls}"` : ""} x1="${x1.toFixed(1)}" y1="${y1.toFixed(1)}" x2="${x2.toFixed(1)}"`
    + ` y2="${y2.toFixed(1)}" stroke="${col}" stroke-width="${w || 1}"`
    + `${dash ? ` stroke-dasharray="${dash}"` : ""}${at}/>`;
  const text = (x: number, y: number, s: string, col: string, size: number, anchor: string | null = null, extra = ""): string => {
    texts.push({ x, y, s, size, anchor });
    return `<text x="${x.toFixed(1)}" y="${y.toFixed(1)}" fill="${col}" font-size="${size || 9}"`
      + `${anchor ? ` text-anchor="${anchor}"` : ""}${extra}>${esc(s)}</text>`;
  };

  const L = layoutFor(tier, W);
  // (the heading band is drawn by the sheet tier only)

  // ---- the two axes; the datum decides which one is ticked on round numbers
  const wantAxes = o.axes != null ? o.axes : tier !== "mini";
  if (wantAxes) {
    const step = ppf >= 12 ? 1 : ppf >= 5 ? 2 : ppf >= 2 ? 5 : 10;
    const lab = ppf >= 12 ? 5 : ppf >= 5 ? 10 : ppf >= 2 ? 10 : 20;
    const ticks: [number, boolean][] = [];
    if (useElev) {
      const z0 = elev - cBot, z1 = elev - cTop;
      for (let z = Math.ceil(z0 / step) * step; z <= z1 + 1e-6; z += step)
        ticks.push([elev - z, Math.abs(z / lab - Math.round(z / lab)) < 1e-6]);
    } else {
      for (let ft = Math.ceil(cTop / step) * step; ft <= cBot + 1e-6; ft += step)
        ticks.push([ft, Math.abs(ft / lab - Math.round(ft / lab)) < 1e-6]);
    }
    // the terminated depth owns its own label: a round tick within a label's
    // height of it would print the same number twice
    const tdY = cBot >= depth - 1e-6 ? yOf(depth) : null;
    for (const [ft, big] of ticks) {
      const y = yOf(ft);
      p.push(line(L.ax + (big ? 0 : 4), y, L.ax + 6, y, T.grid, big ? 1 : .7));
      if (big && tdY != null && Math.abs(y - tdY) < 11) continue;
      if (big) {
        const near = String(useElev ? fmt0(elev - ft) : Math.round(ft));
        const far = elev != null ? (useElev ? String(Math.round(ft)) : fmt0(elev - ft)) : null;
        p.push(text(L.ax - 2, y + 3, near, T.ax, L.fs, "end"));
        if (far != null && L.eax != null) p.push(text(L.eax, y + 3, far, T.ax, L.fs));
        if (L.grid) p.push(line(L.ax + 7, y, L.eax != null ? L.eax - 4 : W, y, T.grid, .6));
      }
    }
    // the terminated depth always carries a label
    if (cBot >= depth - 1e-6) {
      const y = yOf(depth);
      p.push(line(L.ax, y, L.eax != null ? L.eax - 4 : W, y, T.rule, 1.3));
      p.push(text(L.ax - 2, y + 9, useElev ? fmt0(elev - depth) : fmt(depth, 1), T.ink, L.fs, "end"));
      if (elev != null && L.eax != null)
        p.push(text(L.eax, y + 9, useElev ? fmt(depth, 1) : fmt0(elev - depth), T.ink, L.fs));
    }
  }

  // (the method and casing band is a sheet-tier column)

  // ---- the class profile band (every tier draws it)
  if (L.prof) {
    for (const r of (h.profile || [])) {
      const a = Math.max(cTop, r.top), b = Math.min(cBot, r.base);
      if (b - a < 1e-6) continue;
      p.push(`<rect class="blprof" data-cls="${esc(r.cls)}" x="${L.prof[0]}" y="${yOf(a).toFixed(1)}"`
        + ` width="${L.prof[1] - L.prof[0]}" height="${((b - a) * ppf).toFixed(1)}"`
        + ` fill="${classColor(r.cls)}" fill-opacity=".85" stroke="${T.halo}" stroke-width=".5">`
        + `<title>${esc((CLASS_WORD[r.cls] || r.cls) + " " + fmt(r.top, 1) + "–" + fmt(r.base, 1) + " ft")}</title></rect>`);
    }
  }

  // ---- the graphic log: pattern by USCS, tint by class
  if (L.gl) {
    const gl = L.gl;
    const gw = gl[1] - gl[0];
    // at stick width the USCS symbol goes INSIDE the graphic log; two thin
    // units would print theirs through each other, so they share one lane
    const gLane = lane(1.4);
    (h.strata || []).forEach((s, i) => {
      if (!s.primary) return;
      const a = Math.max(cTop, s.top), b = Math.min(cBot, s.base);
      if (b - a < 1e-6) return;
      const fam = famOf(s), cls = s.cls || "unknown";
      pairs.add(fam + "|" + cls);
      const hh = (b - a) * ppf;
      p.push(`<rect class="blgl" data-i="${i}" data-top="${s.top}" data-base="${s.base}"`
        + ` data-fam="${esc(fam)}" x="${gl[0]}" y="${yOf(a).toFixed(1)}" width="${gw}"`
        + ` height="${hh.toFixed(1)}" fill="url(#${patternId(fam, cls)})" stroke="${PINK}"`
        + ` stroke-width=".7" style="cursor:pointer">`
        + `<title>${esc(fmt(s.top, 1) + "–" + fmt(s.base, 1) + " ft  " + (s.uscs || "no USCS")
            + "  " + (s.desc || s.name || ""))}</title></rect>`);
      // a symbol, never a word: the brick pattern already says rock
      if (s.uscs && hh > 9) {
        const sym = uscsSymbol(s.uscs);
        if (sym !== "—") {
          const gy = gLane.at(yOf((a + b) / 2) - 4.6, 9.4, null);
          if (gy != null)
            p.push(text(gl[0] + gw / 2, gy + 7.8, sym, PINK, 8.5, "middle", ' font-weight="700"'));
        }
      }
    });
  }

  // (the USCS and description columns are sheet-tier columns)

  // ---- the sample column: drives, and recovery up the box's left edge
  if (L.smp) {
    const smp = L.smp;
    for (const s of (h.spt || [])) {
      const a = Math.max(cTop, s.top), b = Math.min(cBot, s.base);
      if (b - a < 1e-6) continue;
      const ya = yOf(a), yb = yOf(b), hh = Math.max(4, yb - ya);
      const kind = /^ST/i.test(s.ref || "") ? "ST" : /^MC/i.test(s.ref || "") ? "MC" : "SS";
      // a Shelby is an open box, a Modified California cross-hatched, a split
      // spoon filled: the three glyphs a log sheet uses
      p.push(`<rect class="blsmp" data-ref="${esc(s.ref || "")}" data-kind="${kind}"`
        + ` x="${smp[0]}" y="${ya.toFixed(1)}" width="14" height="${hh.toFixed(1)}"`
        + ` fill="${kind === "ST" ? "none" : kind === "MC" ? "rgba(79,179,206,.22)" : "rgba(79,179,206,.42)"}"`
        + ` stroke="#4FB3CE" stroke-width="1">`
        + `<title>${esc((s.ref || "") + "  " + fmt(s.top, 1) + "–" + fmt(s.base, 1) + " ft  N = "
            + (s.n_text || "—") + (s.rec_pct != null ? "  recovery " + fmt0(s.rec_pct) + "%" : "")
            + (s.blows_6in ? "  blows " + s.blows_6in.join("-") : ""))}</title></rect>`);
      if (s.rec_pct != null)
        p.push(`<rect x="${smp[0] + 1}" y="${(yb - hh * clamp(s.rec_pct / 100, 0, 1) + 1).toFixed(1)}"`
          + ` width="3" height="${Math.max(1, hh * clamp(s.rec_pct / 100, 0, 1) - 2).toFixed(1)}"`
          + ` fill="#7FC77A" fill-opacity=".8"/>`);
      // the N bar and its number need a column wider than 30 px: sheet tier
    }
  }

  // ---- the two contact statements, across the whole column
  const c = h.contacts;
  // on white the screen palette stops being lines, so the horizons darken
  const HC = o.print ? { contact: "#8A6A00", bedrock: "#4B3E86", water: "#0B6FA8" }
                     : { contact: classColor("contact"), bedrock: classColor("bedrock"), water: "#55C1FF" };
  const across0 = L.ax + 1, across1 = L.eax != null ? L.eax - 3 : W;
  // (the short horizon tags are drawn by the sheet tier only)
  if (c.waste_base_strata != null && differs(c.waste_base_strata, c.native_contact)
      && c.waste_base_strata >= cTop && c.waste_base_strata <= cBot) {
    const y = yOf(c.waste_base_strata);
    p.push(line(across0, y, across1, y, T.ink, 1, "5 3", "blstrataline",
      ` data-ft="${c.waste_base_strata}"`)
      .replace("/>", `><title>waste base from the strata rows — `
        + `${fmt(c.waste_base_strata, 1)} ft</title></line>`));
  }
  if (c.native_contact != null && c.native_contact >= cTop && c.native_contact <= cBot) {
    const y = yOf(c.native_contact);
    p.push(line(across0, y, across1, y, HC.contact, tier === "mini" ? 1.4 : 2.2, null,
      "blcontact", ` data-ft="${c.native_contact}" data-src="${esc(c.source || "")}"`)
      .replace("/>", `><title>native contact ${fmt(c.native_contact, 1)} ft · `
        + `${c.source === "remark" ? "logger's remark" : "from the strata"}`
        + `${c.waste_layered_below_native ? " · waste logged below native — interlayered" : ""}`
        + `</title></line>`));
  }
  if (c.bedrock_top != null && c.bedrock_top >= cTop && c.bedrock_top <= cBot && tier !== "mini") {
    const y = yOf(c.bedrock_top);
    p.push(line(across0, y, across1, y, HC.bedrock, 1.4, "6 3", "blrockline",
      ` data-ft="${c.bedrock_top}"`)
      .replace("/>", `><title>top of bedrock ${fmt(c.bedrock_top, 1)} ft</title></line>`));
  }

  // ---- water: the standard triangle
  const w = h.water;
  if (w && w.encountered && w.depth != null && w.depth >= cTop && w.depth <= cBot) {
    const y = yOf(w.depth), wx = (L.gl ? L.gl[0] : L.prof ? L.prof[0] : across0) + 2;
    p.push(line(across0, y, across1, y, HC.water, 1, "4 2"));
    p.push(`<polygon class="blwater" data-ft="${w.depth}" points="${wx},${(y - 7).toFixed(1)} `
      + `${(wx + 11)},${(y - 7).toFixed(1)} ${(wx + 5.5)},${y.toFixed(1)}" fill="#55C1FF">`
      + `<title>groundwater ${fmt(w.depth, 1)} ft bgs${w.perched ? " (perched)" : ""}`
      + `${w.event ? " — " + esc(w.event) : ""}${w.when ? " · " + esc(String(w.when).slice(0, 10)) : ""}</title></polygon>`);
  }

  return { g: `<g class="blcol" data-hole="${esc(h.id)}">${p.join("")}</g>`,
           defs: defsFor(pairs), w: W, h: H, ppf, top, bot, yOf, pairs: [...pairs], texts };
}

/** A standalone <svg> around one column. */
export function columnSvg(h: Hole, opts: ColumnOpts = {}): string {
  const r = column(h, opts);
  return `<svg class="blcolsvg" viewBox="0 0 ${r.w} ${r.h}" width="${opts.cssW || r.w}"`
    + ` height="${opts.cssH || r.h}" xmlns="http://www.w3.org/2000/svg" role="img">`
    + `<style>text{font-family:"SF Mono",ui-monospace,Consolas,Menlo,monospace}</style>`
    + r.defs + r.g + `</svg>`;
}
