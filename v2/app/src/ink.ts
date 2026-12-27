// What a log is drawn with: the two papers, the ground's own patterns, and how
// wide a word is.
//
// Every drawing of a hole on the page (the card, the log sheet, the printed
// page, Compare, a fence's section) is made with these and nothing else, so
// that they are one drawing at different sizes. It is PURE: numbers in, SVG
// text out, nothing read from a page.
//
// THE CORE IS THE LIGHT THING ON THE SCREEN. The page is a dark instrument; the
// ground that came up out of a hole is laid on it on light paper, in both
// papers the same: what it is, by its USCS symbol, is the PATTERN; whose it is
// (waste, native, rock) is the TINT. All round it is quiet.
//
// THE PATTERNS ARE DRAWN, MARK BY MARK. No tile is repeated: each grain,
// pebble and bedding line has its own place, worked out from the unit it is in
// and its row and column there, so a unit looks the same every time it is
// drawn, keeps its grains where they are while the scale changes round them,
// and is as sharp as the screen or the printer is.

export type Ink = {
  /** The paper the drawing is on, what is written on it (three weights), and its hairlines (two). */
  ground: string; text: string; dim: string; faint: string; rule: string; rule2: string;
  /** What was measured; what is over a level or under a threshold; what is between two levels. */
  data: string; over: string; mid: string;
  /** The three horizons. */
  contact: string; rock: string; water: string;
  /** What is written on a horizon's own colour. */
  on: string;
};
export const NIGHT: Ink = {
  ground: "#0A0F12", text: "#E6EFF1", dim: "#8FA3AA", faint: "#7C9098", rule: "rgba(173,216,224,.10)", rule2: "rgba(173,216,224,.24)",
  data: "#D3E2E6", over: "#FF6A4D", mid: "#F0B04A",
  contact: "#FFD34D", rock: "#B6A9EA", water: "#5CC1F2", on: "#10171B",
};
export const PAPER: Ink = {
  ground: "#FFFFFF", text: "#12181B", dim: "#4C585D", faint: "#66737A", rule: "#DDE2E3", rule2: "#A9B3B6",
  data: "#22303A", over: "#C2321A", mid: "#9A6200",
  contact: "#8A6A00", rock: "#4B3E86", water: "#0B6FA8", on: "#FFFFFF",
};

/** The paper a class's ground is laid on, and the ink its pattern is drawn in. */
export const CORE: Readonly<Record<string, { paper: string; ink: string }>> = {
  waste: { paper: "#EBC2A6", ink: "#6A2F14" },
  native: { paper: "#C9D9B8", ink: "#30492A" },
  bedrock: { paper: "#C6C1DC", ink: "#3A3264" },
  unknown: { paper: "#D3D9DA", ink: "#4A565B" },
};
export const coreOf = (cls: string): { paper: string; ink: string } => CORE[cls] ?? CORE["unknown"]!;

// ---- words -------------------------------------------------------------------

export const SANS = "'Inter',system-ui,-apple-system,'Segoe UI',Helvetica,Arial,sans-serif";
export const MONO = "'JetBrains Mono',ui-monospace,'SF Mono',Menlo,Consolas,monospace";
/** The faces a drawing is set in: words, words that lead, and every number. */
export type Face = "sans" | "bold" | "mono";

// The advance of each character from the space to the tilde, thousandths of an
// em, of the faces the app carries: a text's width is known without a page, so
// what fits is known where the drawing is made.
const WIDE: Record<"sans" | "bold", number[]> = {
  sans: [281,288,466,633,642,982,644,300,365,365,501,662,288,460,288,360,631,407,610,618,646,593,620,566,619,620,288,302,662,662,662,511,966,690,654,730,722,601,590,746,743,269,571,672,565,903,753,765,639,765,644,642,646,744,690,985,682,679,629,365,360,365,471,456,323,562,612,571,612,583,370,613,591,242,242,549,242,876,591,600,612,612,376,528,327,591,562,818,546,562,552,426,333,426,662],
  bold: [252,321,523,644,650,1004,663,326,373,373,540,673,319,465,319,379,660,423,623,636,666,612,640,576,640,640,319,329,673,673,673,543,999,728,659,737,722,605,588,749,746,277,580,703,565,922,759,769,645,773,652,650,660,736,728,1020,720,713,652,373,379,373,481,469,351,574,624,583,624,591,389,625,612,262,262,569,262,900,612,609,624,624,397,549,353,612,587,839,569,588,566,455,359,455,673],
};
const MORE: Record<"sans" | "bold", Record<string, number>> = {
  sans: { "–": 500, "—": 1000, "·": 288, "°": 456, "×": 662, "″": 442, "′": 223, "≥": 549, "≤": 549, "µ": 586, "−": 662, "…": 864, "’": 261 },
  bold: { "–": 500, "—": 1000, "·": 319, "°": 458, "×": 673, "″": 512, "′": 257, "≥": 549, "≤": 549, "µ": 614, "−": 673, "…": 956, "’": 294 },
};
/** How wide a text is, px. */
export function widthOf(s: string, size: number, face: Face = "sans"): number {
  if (face === "mono") return [...s].length * 0.6 * size;
  let w = 0;
  for (const c of s) { const k = c.charCodeAt(0) - 32; w += WIDE[face][k] ?? MORE[face][c] ?? 700; }
  return (w / 1000) * size;
}
export type Box = { x0: number; x1: number; y0: number; y1: number };
/** The box a text fills: its letters' own height, a little over a capital and down to the foot of a "g". */
export function boxOf(x: number, y: number, s: string, size: number, face: Face, anchor: "start" | "middle" | "end" = "start"): Box {
  const w = widthOf(s, size, face), x0 = anchor === "end" ? x - w : anchor === "middle" ? x - w / 2 : x;
  return { x0, x1: x0 + w, y0: y - 0.76 * size, y1: y + 0.22 * size };
}
export const meet = (a: Box, b: Box, slack = 0.5): boolean =>
  Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0) > slack && Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0) > slack;

const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" };
export const esc = (s: string): string => s.replace(/[&<>"]/g, c => ESC[c]!);
/** A number of a drawing: a tenth of a pixel is enough, and no more is written. */
export const r1 = (v: number): string => { const t = v.toFixed(1); return t.endsWith(".0") ? t.slice(0, -2) : t; };

/** Words broken into lines no wider than `room`; the first `lead` characters are set bold. Each line is its runs. */
export type Run = { s: string; bold: boolean };
export function wrap(text: string, room: number, size: number, lead = 0): Run[][] {
  const out: Run[][] = [];
  let line: Run[] = [], used = 0, at = 0;
  const put = (s: string, bold: boolean) => { const last = line[line.length - 1]; if (last && last.bold === bold) last.s += s; else line.push({ s, bold }); };
  for (const word of text.split(/\s+/).filter(Boolean)) {
    const from = text.indexOf(word, at), bold = lead > 0 && from + word.length <= lead + 1;
    at = from + word.length;
    let w = word;
    for (;;) {
      const face = bold ? "bold" : "sans", gap = line.length ? widthOf(" ", size, face) : 0, wide = widthOf(w, size, face);
      if (used + gap + wide <= room) { put((line.length ? " " : "") + w, bold); used += gap + wide; break; }
      if (line.length) { out.push(line); line = []; used = 0; continue; }
      // a word wider than the room is broken, never let run out of it
      let k = Math.max(1, w.length - 1);
      while (k > 1 && widthOf(w.slice(0, k) + "-", size, face) > room) k--;
      out.push([{ s: w.slice(0, k) + "-", bold }]);
      w = w.slice(k);
    }
  }
  if (line.length) out.push(line);
  return out;
}

// ---- the ground's patterns -----------------------------------------------------

/** A number from 0 to 1 that is always the same for the same place in the same unit. */
function at(seed: number, j: number, i: number, k: number): number {
  let h = (seed ^ Math.imul(j + 1, 0x9e3779b1) ^ Math.imul(i + 1, 0x85ebca6b) ^ Math.imul(k + 1, 0xc2b2ae35)) | 0;
  h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
  h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
  return ((h ^ (h >>> 15)) >>> 0) / 4294967296;
}
/** A seed from a name: a hole and a unit of it. */
export function seedOf(s: string): number { let h = 2166136261; for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619); return h | 0; }

type Cut = { x: number; y: number; w: number; h: number; seed: number };
const path = (d: string, ink: string, w: number, o: number, fill = "none"): string =>
  (d ? `<path d="${d}" fill="${fill}" stroke="${ink}" stroke-width="${w}" stroke-opacity="${o}" stroke-linecap="round" stroke-linejoin="round"/>` : "");

/** Grains: dots at a jittered place each, `cell` px apart; the well graded in three sizes, the poorly graded in one. */
function grains(c: Cut, ink: string, cell: number, graded: boolean): string {
  const d = ["", "", ""];
  for (let j = 0; (j + 0.5) * cell < c.h; j++) for (let i = 0; i * cell < c.w; i++) {
    const x = c.x + (i + 0.5 + (j & 1 ? 0.25 : -0.25) + (at(c.seed, j, i, 0) - 0.5) * 0.7) * cell, y = c.y + (j + 0.5 + (at(c.seed, j, i, 1) - 0.5) * 0.7) * cell;
    if (x < c.x + 1.4 || x > c.x + c.w - 1.4 || y < c.y + 1.2 || y > c.y + c.h - 1.2) continue;
    const q = at(c.seed, j, i, 2), k = graded ? (q < 0.45 ? 0 : q < 0.82 ? 1 : 2) : q < 0.3 ? 0 : 1;
    d[k] += `M${r1(x)} ${r1(y)}h.01`;
  }
  return path(d[0]!, ink, 0.9, 0.8) + path(d[1]!, ink, 1.4, 0.85) + path(d[2]!, ink, 2.2, 0.8);
}
/** Pebbles: small turned ovals, none touching the side of the core. */
function pebbles(c: Cut, ink: string, cell: number, graded: boolean): string {
  let d = "";
  for (let j = 0; (j + 0.5) * cell < c.h; j++) for (let i = 0; i * cell < c.w; i++) {
    if (at(c.seed, j, i, 5) < 0.16) continue;
    const big = graded ? 0.55 + 0.75 * at(c.seed, j, i, 3) : 0.85 + 0.3 * at(c.seed, j, i, 3);
    const rx = cell * 0.27 * big, ry = rx * (0.55 + 0.3 * at(c.seed, j, i, 4)), turn = Math.round((at(c.seed, j, i, 6) - 0.5) * 80);
    const x = c.x + (i + 0.5 + (j & 1 ? 0.25 : -0.25) + (at(c.seed, j, i, 0) - 0.5) * 0.34) * cell, y = c.y + (j + 0.5 + (at(c.seed, j, i, 1) - 0.5) * 0.4) * cell;
    if (x - rx < c.x + 1 || x + rx > c.x + c.w - 1 || y - rx < c.y + 0.8 || y + rx > c.y + c.h - 0.8) continue;
    const t = (turn * Math.PI) / 180, [cx, cy] = [Math.cos(t) * rx, Math.sin(t) * rx];
    d += `M${r1(x - cx)} ${r1(y - cy)}A${r1(rx)} ${r1(ry)} ${turn} 1 1 ${r1(x + cx)} ${r1(y + cy)}A${r1(rx)} ${r1(ry)} ${turn} 1 1 ${r1(x - cx)} ${r1(y - cy)}`;
  }
  return path(d, ink, 0.85, 0.9, "rgba(255,255,255,.28)");
}
/** Rows of dashes: `long` px each and `gap` apart, every row set over by its own amount. */
function dashes(c: Cut, ink: string, row: number, long: number, gap: number, w = 0.8, o = 0.8): string {
  let d = "";
  for (let j = 0; (j + 0.5) * row < c.h; j++) {
    const y = c.y + (j + 0.5) * row, pitch = long + gap;
    if (y > c.y + c.h - 1) break;
    for (let x = c.x - at(c.seed, j, 0, 7) * pitch; x < c.x + c.w; x += pitch * (0.85 + 0.3 * at(c.seed, j, Math.round(x - c.x) + 99, 8))) {
      const [a, b] = [Math.max(c.x + 1.2, x), Math.min(c.x + c.w - 1.2, x + long)];
      if (b - a > 1.5) d += `M${r1(a)} ${r1(y)}H${r1(b)}`;
    }
  }
  return path(d, ink, w, o);
}
/** Beds of rock: a line right across, the joints between them broken from bed to bed; a mudstone's have their laminae in. */
function beds(c: Cut, ink: string, row: number, laminae: boolean, sandy: boolean): string {
  let d = "", l = "";
  for (let j = 0; j * row < c.h; j++) {
    const y0 = c.y + j * row, y1 = Math.min(c.y + c.h, y0 + row);
    if (j && y0 < c.y + c.h - 1) d += `M${r1(c.x)} ${r1(y0)}H${r1(c.x + c.w)}`;
    for (let i = 0, x = c.x + (0.25 + 0.5 * at(c.seed, j, 0, 9)) * row * 1.9; x < c.x + c.w - 2; i++, x += row * (1.7 + 0.9 * at(c.seed, j, i, 10))) {
      const lean = (at(c.seed, j, i, 11) - 0.5) * 1.6;
      if (x > c.x + 2) d += `M${r1(x)} ${r1(y0)}L${r1(x + lean)} ${r1(y1)}`;
    }
    if (laminae) for (const f of [0.36, 0.68]) {
      const y = y0 + row * f;
      if (y > c.y + c.h - 1) continue;
      for (let i = 0, x = c.x + 2 + at(c.seed, j, i, f * 20) * 7; x < c.x + c.w - 3; i++) { const b = Math.min(c.x + c.w - 2, x + 4 + 7 * at(c.seed, j, i, 12 + f)); l += `M${r1(x)} ${r1(y)}H${r1(b)}`; x = b + 3 + 8 * at(c.seed, j, i, 14 + f); }
    }
  }
  return path(d, ink, 0.8, 0.8) + path(l, ink, 0.6, 0.55) + (sandy ? grains(c, ink, 7, false) : "");
}
/** What was described and not named: a wide hatch, so that nothing is taken for a blank. */
function hatch(c: Cut, ink: string): string {
  let d = "";
  for (let k = 8; k < c.w + c.h; k += 12) {
    // from the left side or the foot, up to the top or the right side
    const a = k <= c.h ? [c.x, c.y + k] : [c.x + k - c.h, c.y + c.h], b = k <= c.w ? [c.x + k, c.y] : [c.x + c.w, c.y + k - c.w];
    d += `M${r1(a[0]!)} ${r1(a[1]!)}L${r1(b[0]!)} ${r1(b[1]!)}`;
  }
  return path(d, ink, 0.7, 0.35);
}
/** Roots and peat: small tufts. */
function tufts(c: Cut, ink: string): string {
  let d = "";
  for (let j = 0; (j + 0.5) * 11 < c.h; j++) for (let i = 0; i * 12 < c.w; i++) {
    const x = c.x + (i + 0.5 + (j & 1 ? 0.25 : -0.25)) * 12, y = c.y + (j + 0.7) * 11;
    if (x < c.x + 4 || x > c.x + c.w - 4 || y > c.y + c.h - 1.5 || y < c.y + 6) continue;
    d += `M${r1(x)} ${r1(y)}v-5M${r1(x)} ${r1(y - 1.5)}l-2.6-2.6M${r1(x)} ${r1(y - 1.5)}l2.6-2.6`;
  }
  return path(d, ink, 0.8, 0.85);
}

/** One unit of the ground, laid on its paper: `fam` is what it is (borelog.ts `famOf`), `cls` whose. `fine` draws it closer, for a narrow core. */
export function groundIn(fam: string, cls: string, c: Cut, o: { graded?: boolean; sandstone?: boolean; fine?: boolean } = {}): string {
  const { paper, ink } = coreOf(cls), k = o.fine ? 0.8 : 1, g = !!o.graded;
  let s = `<rect x="${r1(c.x)}" y="${r1(c.y)}" width="${r1(c.w)}" height="${r1(c.h)}" fill="${paper}"/>`;
  const [main = "none", with_] = fam.split("+");
  if (main === "gravel") s += (with_ === "C" ? dashes(c, ink, 13 * k, 26, 9, 0.65, 0.6) : with_ === "M" ? dashes(c, ink, 11 * k, 4, 8, 0.65, 0.65) : "") + pebbles(c, ink, 14 * k, g) + (with_ ? "" : grains(c, ink, 9 * k, false));
  else if (main === "sand") s += (with_ === "C" ? dashes(c, ink, 10 * k, 22, 7, 0.65, 0.65) : with_ === "M" ? dashes(c, ink, 9 * k, 4, 8, 0.65, 0.7) : "") + grains(c, ink, 6 * k, g);
  else if (main === "M") s += dashes(c, ink, 6.5 * k, 5, 6);
  else if (main === "MH") s += dashes(c, ink, 5.5 * k, 11, 6);
  else if (main === "C") s += dashes(c, ink, 6.5 * k, 26, 5, 0.75, 0.62);
  else if (main === "CH") s += dashes(c, ink, 4 * k, 48, 4, 0.7, 0.66);
  else if (main === "org") s += tufts(c, ink);
  else if (main === "rock" || main === "rockmd") s += beds(c, ink, 11 * k, main === "rockmd" || !o.sandstone, !!o.sandstone);
  else s += hatch(c, ink);
  return s;
}
