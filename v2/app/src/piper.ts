// The major ions of a water as the two figures they are read in: the Piper
// diagram, which places every water by what its ions are and not by how much
// of them there is, and the Stiff, one water's ions as a shape whose width is
// how much. Only rounds whose cations and anions come within a tenth of each
// other are drawn: a water that does not balance has something missing, and
// where it would fall means nothing. No page in it.
//
// The shares are of calcium, magnesium, sodium and potassium on one side and
// bicarbonate, sulphate and chloride on the other, as the figure is always
// drawn. In the acid waters of the mine much of the cation charge is iron,
// aluminium and acid, which the figure has no corner for: those are drawn
// hollow, and it is said.

import { type Ions, type Well, dayText, isoDay } from "./wells.ts";

/** How far a round's cations and anions may be apart and still be drawn, %. */
export const BALANCE_PCT = 10;
export const balances = (i: Ions): boolean => Math.abs(i.balance) <= BALANCE_PCT;
/** More than this much of the cation charge outside the figure's corners, and its mark is hollow. */
export const OTHER = 0.25;
export const otherShare = (i: Ions): number => i.other / Math.max(1e-9, i.ca + i.mg + i.na + i.k + i.other);

/** Percent of the cations and of the anions, each side to a hundred. */
export function shares(i: Ions): { ca: number; mg: number; nak: number; hco3: number; so4: number; cl: number } {
  const c = i.ca + i.mg + i.na + i.k || 1, a = i.hco3 + i.so4 + i.cl || 1;
  return { ca: (100 * i.ca) / c, mg: (100 * i.mg) / c, nak: (100 * (i.na + i.k)) / c, hco3: (100 * i.hco3) / a, so4: (100 * i.so4) / a, cl: (100 * i.cl) / a };
}

const S3 = Math.sqrt(3);
/** The figure's own frame: triangles 100 on a side with `GAP` between, y up. */
const GAP = 24;
type P = [number, number];
/** Where a water falls: among the cations, among the anions, and in the diamond over both. */
export function places(i: Ions): { cat: P; ani: P; dia: P } {
  const s = shares(i);
  const cat: P = [s.nak + s.mg / 2, (s.mg * S3) / 2];
  const ani: P = [100 + GAP + s.cl + s.so4 / 2, (s.so4 * S3) / 2];
  // up the line of equal (Na + K) from one, and the line of equal (HCO₃) from the other, to where they cross
  const x = (cat[0] + ani[0]) / 2 + (ani[1] - cat[1]) / (2 * S3);
  return { cat, ani, dia: [x, cat[1] + S3 * (x - cat[0])] };
}

/** What kind of water it is, by the ion that is more than half of each side, or none is. */
export function kind(i: Ions): string {
  const s = shares(i);
  const c = s.ca > 50 ? "calcium" : s.mg > 50 ? "magnesium" : s.nak > 50 ? "sodium" : "mixed-cation";
  const a = s.hco3 > 50 ? "bicarbonate" : s.so4 > 50 ? "sulfate" : s.cl > 50 ? "chloride" : "mixed-anion";
  return `${c} ${a}`;
}

/** A water's colour: by the rock its well's screen is in, and the waters standing on the site apart. */
export type Family = { key: string; name: string; ink: string };
export const FAMILIES: Family[] = [
  { key: "waste", name: "waste rock", ink: "#F0803C" },
  { key: "andesite", name: "andesite", ink: "#E8C04B" },
  { key: "upper", name: "upper lake sediment", ink: "#7FD48A" },
  { key: "lower", name: "lower lake sediment", ink: "#35A889" },
  { key: "franciscan", name: "Franciscan", ink: "#B79CF2" },
  { key: "unsaid", name: "unit not known", ink: "#A9B6C0" },
  { key: "surface", name: "surface water", ink: "#4FA3F7" },
];
const UNIT: Record<string, string> = { "Waste Rock": "waste", Andesite: "andesite", "Upper Lake Sediment": "upper", "Lower Lake Sediment": "lower", Franciscan: "franciscan" };
export function familyOf(site: string, wells: Map<string, Well>): Family {
  const w = wells.get(site);
  const key = w ? UNIT[w.unit ?? ""] ?? "unsaid" : site.startsWith("Borehole") ? "unsaid" : "surface";
  return FAMILIES.find(f => f.key === key)!;
}

const esc = (s: string) => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
export type Mark = { ions: Ions; ink: string; key: string; on?: boolean };
/** What a mark is, in a line. */
export function markText(i: Ions): string {
  const o = otherShare(i);
  return `${i.site} · ${dayText(i.day)} · ${kind(i)}${i.ph === undefined ? "" : ` · pH ${i.ph.toFixed(1)}`}${o > OTHER ? ` · ${Math.round(o * 100)} % of the cations Fe, Al, Mn, NH₄ and acid` : ""}`;
}

/** The Piper diagram of some waters, `w` across. A mark carries its place in the list (`data-k`); one with `on` is drawn over the rest, which stand back. */
export function piper(marks: Mark[], w: number, opt: { small?: boolean } = {}): { svg: string; h: number } {
  const small = !!opt.small, pad = small ? 21 : 30, top = small ? 4 : 8;
  const W0 = 200 + GAP, H0 = S3 * (100 + GAP / 2);
  const k = (w - pad * 2) / W0, h = Math.round(H0 * k + top + (small ? 24 : 34));
  const X = (p: P) => (pad + p[0] * k).toFixed(1), Y = (p: P) => (top + (H0 - p[1]) * k).toFixed(1);
  const at = (p: P) => `${X(p)} ${Y(p)}`;
  const line = (a: P, b: P, c = "g") => `<path class="${c}" d="M${at(a)}L${at(b)}"/>`;
  const A: P = [0, 0], B: P = [100, 0], C: P = [50, 50 * S3];
  const o = 100 + GAP, D: P = [o, 0], E: P = [o + 100, 0], F: P = [o + 50, 50 * S3];
  const cx = 100 + GAP / 2, y0 = (GAP * S3) / 2;
  const L: P = [cx - 50, y0 + 50 * S3], R: P = [cx + 50, y0 + 50 * S3], T: P = [cx, y0 + 100 * S3], Bo: P = [cx, y0];
  const mix = (a: P, b: P, t: number): P => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
  let s = `<path class="fld" d="M${at(A)}L${at(B)}L${at(C)}ZM${at(D)}L${at(E)}L${at(F)}ZM${at(L)}L${at(T)}L${at(R)}L${at(Bo)}Z"/>`;
  for (let i = 1; i < 5; i++) {
    const t = i / 5;
    for (const [p, q, r] of [[A, B, C], [D, E, F]] as [P, P, P][]) s += line(mix(p, r, t), mix(q, r, t)) + line(mix(p, q, t), mix(p, r, t)) + line(mix(q, p, t), mix(q, r, t));
    s += line(mix(L, T, t), mix(Bo, R, t)) + line(mix(L, Bo, t), mix(T, R, t));
  }
  s += `<path class="ed" d="M${at(A)}L${at(B)}L${at(C)}ZM${at(D)}L${at(E)}L${at(F)}ZM${at(L)}L${at(T)}L${at(R)}L${at(Bo)}Z"/>`;
  // the sides are named on the side each is counted along; the numbers are only on the large one
  const t = (p: P, dx: number, dy: number, said: string, turn = 0, a = "middle", c = "nm") => { const [x, y] = [+X(p) + dx, +Y(p) + dy]; return `<text class="${c}" x="${x.toFixed(1)}" y="${y.toFixed(1)}" text-anchor="${a}"${turn ? ` transform="rotate(${turn} ${x.toFixed(1)} ${y.toFixed(1)})"` : ""}>${said}</text>`; };
  const g = small ? 6 : 17;
  if (small) {
    s += t(A, -2, 12, "Ca") + t(B, 5, 12, "Na+K", 0, "end") + t(C, -4, -1, "Mg", 0, "end") + t(D, -1, 12, "HCO₃", 0, "start") + t(E, 2, 12, "Cl") + t(F, 4, -1, "SO₄", 0, "start");
  } else {
    const gx = (g * S3) / 2, gy = g / 2;
    s += t(mix(A, B, 0.5), 0, 29, "← Ca") + t(mix(D, E, 0.5), 0, 29, "Cl →");
    s += t(mix(A, C, 0.5), -gx, -gy, "Mg →", -60) + t(mix(B, C, 0.5), gx + 3, -gy - 2, "Na + K", 60);
    s += t(mix(D, F, 0.5), -gx - 3, -gy - 2, "HCO₃", -60) + t(mix(E, F, 0.5), gx, -gy, "← SO₄", 60);
    s += t(mix(L, T, 0.5), -gx, -gy, "SO₄ + Cl →", -60) + t(mix(R, T, 0.5), gx, -gy, "← Ca + Mg", 60);
    for (const i of [1, 2, 3, 4]) {
      const v = String(i * 20), q = i / 5;
      s += t(mix(B, A, q), 0, 12, v, 0, "middle", "n") + t(mix(D, E, q), 0, 12, v, 0, "middle", "n");
      s += t(mix(A, C, q), -4, 1, v, 0, "end", "n") + t(mix(E, F, q), 4, 1, v, 0, "start", "n");
      s += t(mix(L, T, q), -4, 1, v, 0, "end", "n") + t(mix(R, T, q), 4, 1, v, 0, "start", "n");
    }
  }
  const back = marks.some(m => m.on);
  const r = small ? 2.6 : 4;
  marks.map((m, i) => ({ m, i })).sort((p, q) => Number(!!p.m.on) - Number(!!q.m.on)).forEach(({ m, i }) => {
    const p = places(m.ions), hollow = otherShare(m.ions) > OTHER;
    const c = [p.cat, p.ani, p.dia].map(q => `<circle cx="${X(q)}" cy="${Y(q)}" r="${m.on ? r + 0.8 : r}"/>`).join("");
    s += `<g class="mk${m.on ? " on" : back ? " bk" : ""}${hollow ? " ho" : ""}" data-k="${i}" style="--i:${m.ink}">${c}</g>`;
  });
  return { svg: `<svg class="piper" viewBox="0 0 ${w} ${h}" role="img" aria-label="${esc(`Piper diagram of ${marks.length} water${marks.length === 1 ? "" : "s"}`)}">${s}</svg>`, h };
}

/** A Stiff diagram: cations to the left, anions to the right, milliequivalents a litre. `most`: the half-width's value, so several can be set to one scale. */
export function stiff(i: Ions, w: number, h: number, ink: string, most?: number): string {
  const rows: [string, number, string, number][] = [["Na+K", i.na + i.k, "Cl", i.cl], ["Ca", i.ca, "HCO₃", i.hco3], ["Mg", i.mg, "SO₄", i.so4]];
  // where the acid's own metals are much of it, they have a row of their own
  if (otherShare(i) > OTHER) rows.push(["Fe+Al…", i.other, "", 0]);
  const m = most ?? stiffTop(i);
  const pad = 38, half = w / 2 - pad, t = 6, b = 19, dy = (h - t - b) / (rows.length - 1);
  const y = (r: number) => t + r * dy, L = (v: number) => w / 2 - (Math.min(v, m) / m) * half, R = (v: number) => w / 2 + (Math.min(v, m) / m) * half;
  let s = "";
  for (const q of [-1, -0.5, 0.5, 1]) s += `<line class="g" x1="${(w / 2 + q * half).toFixed(1)}" x2="${(w / 2 + q * half).toFixed(1)}" y1="${t - 3}" y2="${h - b + 3}"/>`;
  const pts = [...rows.map((r, k) => `${L(r[1]).toFixed(1)} ${y(k).toFixed(1)}`), ...rows.map((r, k) => `${R(r[3]).toFixed(1)} ${y(k).toFixed(1)}`).reverse()];
  s += `<path class="sh" style="--i:${ink}" d="M${pts.join("L")}Z"/><line class="ax" x1="${w / 2}" x2="${w / 2}" y1="${t - 3}" y2="${h - b + 3}"/>`;
  rows.forEach((r, k) => { s += `<text x="${pad - 5}" y="${(y(k) + 3.2).toFixed(1)}" text-anchor="end">${r[0]}</text><text x="${w - pad + 5}" y="${(y(k) + 3.2).toFixed(1)}">${r[2]}</text>`; });
  const n = (v: number) => (v >= 10 ? v.toFixed(0) : String(+v.toPrecision(2)));
  s += `<text class="n" x="${pad}" y="${h - 1}" text-anchor="middle">${n(m)}</text><text class="n" x="${w / 2}" y="${h - 1}" text-anchor="middle">0</text><text class="n" x="${w - pad}" y="${h - 1}" text-anchor="middle">${n(m)}</text>`;
  const said = rows.map(r => `${r[0]} ${n(r[1])}${r[2] ? `, ${r[2]} ${n(r[3])}` : ""}`).join("; ");
  return `<svg class="stiff" viewBox="0 0 ${w} ${h}" role="img" aria-label="${esc(`Stiff diagram, ${i.site}, ${dayText(i.day)}, meq/L: ${said}`)}">${s}</svg>`;
}
/** A round number at or over the widest of a water's ions, meq/L. */
export function stiffTop(...of: Ions[]): number {
  const v = Math.max(1e-3, ...of.flatMap(i => [i.na + i.k, i.ca, i.mg, otherShare(i) > OTHER ? i.other : 0, i.cl, i.hco3, i.so4]));
  const p = 10 ** Math.floor(Math.log10(v));
  return ([1, 1.5, 2, 3, 4, 5, 6, 8, 10].find(q => q * p >= v) ?? 10) * p;
}

/** Every round with its major ions, those that do not balance among them and marked: a row each. */
export function ionsCsv(ions: Ions[], sources: string[]): string {
  const cell = (v: unknown) => { const t = v === null || v === undefined ? "" : String(v); return /[",\n]/.test(t) ? `"${t.replace(/"/g, '""')}"` : t; };
  const rows = ions.map(i => { const s = shares(i); return [i.site, i.station ?? i.site, isoDay(i.day), i.how, i.ca, i.mg, i.na, i.k, i.other, i.hco3, i.so4, i.cl, i.balance, balances(i) ? "yes" : "no", kind(i), ...[s.ca, s.mg, s.nak, s.hco3, s.so4, s.cl].map(v => v.toFixed(1)), i.ph, i.tds, sources[i.src] ?? ""].map(cell).join(","); });
  return ["site,station,date,method,ca_meq_l,mg_meq_l,na_meq_l,k_meq_l,other_cations_meq_l,hco3_meq_l,so4_meq_l,cl_meq_l,balance_pct,drawn,kind,ca_pct,mg_pct,na_k_pct,hco3_pct,so4_pct,cl_pct,ph,tds_mg_l,source", ...rows].join("\n") + "\n";
}
