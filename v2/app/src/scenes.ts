// What happens in each of the things that can be watched (watch.ts), as numbers:
// how far along it is, how high the water stands or the fill is there, and what
// is said of it. Nothing here works out hydrology or earthwork: a scene reads the
// table an analysis has already answered, between its rows where it has to.

import type { StageRow } from "./stagechart.ts";

/** A place along a scene that has a name: the first discharge, the storm's peak, the cap's own layers. */
export type Mark = { at: number; name: string };
/** A scene as it is drawn and said: `u` runs 0 to 1 over its axis. */
export type Script = {
  id: string; title: string;
  /** How long it plays, seconds. */
  seconds: number;
  /** The axis under it: from, to, its unit, and where its numbers stand. */
  axis: { from: number; to: number; unit: string; ticks: number[] };
  /** The curves behind the scrubber: each `[u, share of the height]`; the first is filled. */
  curves: { name: string; pts: [number, number][]; cls: string }[];
  marks: Mark[];
  /** The one line that matters now, and the quieter one under it. */
  say(u: number): { lead: string; more: string };
  /** What the numbers rest on, in a clause. */
  note: string;
};

const n = (v: number, dp = 0) => v.toLocaleString("en-US", { minimumFractionDigits: dp, maximumFractionDigits: dp });
const ACRE = 43560;
const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));

/** Round places for an axis's numbers: about `want` of them. */
export function ticks(from: number, to: number, want = 6): number[] {
  const span = to - from;
  if (!(span > 0)) return [from];
  const raw = span / want, p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map(k => k * p).find(s => s >= raw - 1e-12)!;
  const out: number[] = [];
  for (let v = Math.ceil(from / step - 1e-9) * step; v <= to + step * 1e-6; v += step) out.push(Math.abs(v) < step * 1e-6 ? 0 : v);
  return out;
}

/** `y` at `x` along rows that rise in `x`, straight between them, and held at the ends. */
export function along(xs: readonly number[], ys: readonly number[], x: number): number {
  const last = xs.length - 1;
  if (last < 0) return NaN;
  if (x <= xs[0]!) return ys[0]!;
  if (x >= xs[last]!) return ys[last]!;
  let a = 0, b = last;
  while (b - a > 1) { const m = (a + b) >> 1; if (xs[m]! <= x) a = m; else b = m; }
  const w = xs[b]! - xs[a]!;
  return w > 0 ? ys[a]! + ((ys[b]! - ys[a]!) * (x - xs[a]!)) / w : ys[b]!;
}

// ---- water rising

export type Filling = { water: string; stage: StageRow[]; rim: number | null; /** What it leaves through first, and at what level. */ out: { level: number; through: string } | null; levels: { name: string; level: number }[]; note: string };

/** A body of water filled at a steady rate: the axis is the water added, so the level slows as the water spreads. */
export function filling(f: Filling): (Script & { level(u: number): number }) | null {
  const top = f.rim ?? f.out?.level ?? f.stage.at(-1)?.level ?? NaN;
  // a little past where it goes over, and no further than the table goes
  const rows = f.stage.filter((s, i) => s.level <= top + 0.5 || (i > 0 && f.stage[i - 1]!.level < top + 0.5));
  if (rows.length < 3) return null;
  const vol = rows.map(r => r.storage_ft3 / ACRE), lev = rows.map(r => r.level), area = rows.map(r => r.area_ft2 / ACRE);
  const [v0, v1, z0, z1] = [vol[0]!, vol.at(-1)!, lev[0]!, lev.at(-1)!];
  if (!(v1 > v0)) return null;
  const v = (u: number) => v0 + (v1 - v0) * clamp(u, 0, 1);
  const level = (u: number) => along(vol, lev, v(u));
  const at = (z: number) => (along(lev, vol, z) - v0) / (v1 - v0);
  const out = f.out, rim = f.rim;
  const marks: Mark[] = [];
  if (out) marks.push({ at: at(out.level), name: `leaves by ${out.through}` });
  if (rim !== null) marks.push({ at: at(rim), name: "over the rim" });
  for (const l of f.levels) {
    const u = at(l.level);
    if (l.level > z0 + 0.05 && l.level < z1 && marks.every(m => Math.abs(m.at - u) > 0.04)) marks.push({ at: u, name: l.name });
  }
  return {
    id: "fill", title: `${f.water} fills`, seconds: 22, level,
    axis: { from: v0, to: v1, unit: "ac-ft added", ticks: ticks(v0, v1) },
    curves: [{ name: "level", cls: "level", pts: rows.map((r, i) => [(vol[i]! - v0) / (v1 - v0), 0.08 + (0.84 * (r.level - z0)) / (z1 - z0)] as [number, number]) }],
    marks: marks.sort((a, b) => a.at - b.at),
    say: u => {
      const z = level(u);
      const state = rim !== null && z >= rim - 1e-6 ? "over the rim" : out && z >= out.level - 1e-6 ? `leaving by ${out.through}` : `${n((out?.level ?? rim ?? z) - z, 2)} ft to the ${out ? "first way out" : "rim"}`;
      return { lead: `${n(z, 2)} ft`, more: `+${n(z - z0, 2)} ft · ${n(v(u), 0)} ac-ft added · ${n(along(lev, area, z), 1)} ac · ${state}` };
    },
    note: f.note,
  };
}

// ---- a storm

type Series = { step_h: number | null; q: (number | null)[] | null };
export type StormPond = { name: string; start_ft: number; peak_ft: number; peak_t_h: number; rim_ft: number; conduit_ft: number | null; conduit_id?: string | null; overtops: boolean; step_h: number | null; level: (number | null)[] | null };
export type StormRun = { name: string; hours: number; p_in: number; site: Series & { peak_cfs: number; t_peak_h: number; volume_acft: number }; ponds: StormPond[] };

/** How much of a storm's rain has fallen by a share of its length: the cumulative curve it was run with, or evenly. */
export type Rain = (share: number) => number;

/** A storm over the site by the clock: the runoff as the kernel has it, each pond at its routed level. */
export function storming(r: StormRun, rain: Rain | null, note: string): (Script & { flow(u: number): number; raining(u: number): number; ponds(u: number): { name: string; level: number; /** The conduit it is leaving through then. */ out: string | null }[] }) | null {
  const q = (r.site.q ?? []).map(v => v ?? 0), step = r.site.step_h ?? 0;
  if (q.length < 3 || !(step > 0)) return null;
  const peak = Math.max(...q);
  if (!(peak > 0)) return null;
  // until the runoff has gone down to a fiftieth of its peak, and at least as long as it rains
  let last = q.length - 1;
  while (last > 0 && q[last]! < peak / 50) last--;
  const to = Math.min(Math.max((last + 1) * step, r.hours), q.length * step);
  const h = (u: number) => clamp(u, 0, 1) * to;
  const mid = q.map((_, i) => (i + 0.5) * step);
  const flow = (u: number) => along([0, ...mid], [0, ...q], h(u));
  const levels = r.ponds.filter(p => (p.level?.length ?? 0) > 1 && (p.step_h ?? 0) > 0).map(p => {
    const l = p.level!.map(v => v ?? p.start_ft);
    return { name: p.name, p, xs: [0, ...l.map((_, i) => (i + 1) * p.step_h!)], ys: [p.start_ft, ...l] };
  });
  const ponds = (u: number) => levels.map(l => { const level = along(l.xs, l.ys, h(u)); return { name: l.name, level, out: l.p.conduit_id && l.p.conduit_ft !== null && level >= l.p.conduit_ft - 0.005 ? l.p.conduit_id : null }; });
  const fell = (u: number) => r.p_in * (h(u) >= r.hours ? 1 : rain ? rain(h(u) / r.hours) : h(u) / r.hours);
  // how hard it rains, as a share of the hardest it does
  const hard = (u: number) => { const a = h(u) / r.hours, d = 0.01; return a >= 1 ? 0 : !rain ? 1 : Math.max(0, rain(Math.min(1, a + d)) - rain(Math.max(0, a - d))); };
  let most = 1e-9;
  for (let i = 0; i <= 200; i++) most = Math.max(most, hard(i / 200));
  const marks: Mark[] = [{ at: r.site.t_peak_h / to, name: `peak ${n(r.site.peak_cfs)} cfs` }];
  if (r.hours < to - 0.05 * to) marks.push({ at: r.hours / to, name: "rain ends" });
  for (const l of levels) {
    // (one that stands at its rim before the rain has nothing to be marked)
    if (l.p.overtops && l.p.start_ft < l.p.rim_ft - 0.005) marks.push({ at: l.xs[l.ys.findIndex(z => z >= l.p.rim_ft)]! / to, name: `${l.name} over its rim` });
  }
  const pts = (ys: number[], xs: number[]) => xs.map((x, i) => [x / to, ys[i]!] as [number, number]).filter(p => p[0] <= 1.0001);
  const many = Array.from({ length: 121 }, (_, i) => i / 120);
  return {
    id: "storm", title: `${r.name} storm`, seconds: 26, flow, ponds, raining: u => hard(u) / most,
    axis: { from: 0, to, unit: "hours", ticks: ticks(0, to) },
    curves: [
      { name: "runoff", cls: "flow", pts: pts(q.map(v => (0.9 * v) / peak), mid) },
      { name: "rain so far", cls: "rain", pts: many.map(u => [u, (0.9 * fell(u)) / Math.max(r.p_in, 1e-9)]) },
    ],
    marks: marks.filter(m => m.at >= 0 && m.at <= 1).sort((a, b) => a.at - b.at),
    say: u => {
      // the pond that has come up most, first
      const up = ponds(u).map((p, i) => ({ ...p, rise: p.level - levels[i]!.p.start_ft })).sort((a, b) => b.rise - a.rise).filter(p => p.rise >= 0.005).slice(0, 3);
      return {
        lead: `${n(flow(u))} cfs`,
        more: [`${n(h(u), 1)} h`, `${n(fell(u), 2)} of ${n(r.p_in, 2)} in fallen`, ...up.map(p => `${p.name} +${n(p.rise, 2)} ft`)].join(" · "),
      };
    },
    note,
  };
}

// ---- a pit filled and capped

export type Lifts = { from_ft: number; yd3: number[]; over_ft: number; all_yd3: number };

/** The fill brought up in level lifts at a steady rate, then the cap's own layers over it: the axis is what has been placed. */
export function capping(title: string, l: Lifts, note: string): (Script & { built(u: number): { level: number; over: number } }) | null {
  const fill = l.yd3.at(-1) ?? 0;
  if (!(fill > 0) || l.yd3.length < 3) return null;
  const all = Math.max(l.all_yd3, fill), top = l.from_ft + l.yd3.length - 1;
  const levels = l.yd3.map((_, i) => l.from_ft + i);
  const turn = l.over_ft > 0 ? fill / all : 1;
  const built = (u: number) => {
    const v = clamp(u, 0, 1) * all;
    return v < fill && u < 1 ? { level: along(l.yd3, levels, v), over: l.over_ft } : { level: top + l.over_ft + 1, over: all > fill ? l.over_ft * (1 - (v - fill) / (all - fill)) : 0 };
  };
  const first = l.yd3.findIndex(v => v > 0);
  const lo = l.from_ft + Math.max(0, first - 1);
  return {
    id: "cap", title, seconds: 24, built,
    axis: { from: 0, to: all, unit: "CY placed", ticks: ticks(0, all) },
    curves: [{ name: "level of the fill", cls: "fill", pts: [...l.yd3.map((v, i) => [v / all, 0.06 + (0.8 * (levels[i]! - lo)) / Math.max(top - lo, 1)] as [number, number]).slice(Math.max(0, first - 1)), [1, 0.94]] }],
    marks: l.over_ft > 0 && turn < 0.995 ? [{ at: turn, name: `cap layers, ${n(l.over_ft, l.over_ft % 1 ? 1 : 0)} ft` }] : [],
    say: u => {
      const v = clamp(u, 0, 1) * all, b = built(u);
      return v < fill && u < 1
        ? { lead: `${n(v)} CY`, more: `fill to ${n(b.level, 0)} ft · ${n((100 * v) / fill, 0)} % of ${n(fill)} CY of fill` }
        : { lead: `${n(v)} CY`, more: u >= 1 ? `filled and capped · ${n(fill)} CY of fill${all - fill > 1 ? `, ${n(all - fill)} CY of cap layers` : ""}` : `cap layers ${n(l.over_ft - b.over, 1)} of ${n(l.over_ft, 1)} ft · fill in place` };
    },
    note,
  };
}

// ---- the scrubber's picture

const esc = (s: string) => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** The curves, the marks and the axis, as SVG as wide as the bar: the scrubber lies over it. */
export function track(s: Script, w: number, h: number): string {
  const T = 15, B = 16, x = (u: number) => u * w, y = (v: number) => T + (h - T - B) * (1 - v);
  let out = `<svg viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" aria-hidden="true"><line class="base" x1="0" x2="${w}" y1="${h - B}" y2="${h - B}"/>`;
  s.curves.forEach((c, i) => {
    const d = c.pts.map((p, k) => `${k ? "L" : "M"}${x(p[0]).toFixed(1)} ${y(p[1]).toFixed(1)}`).join("");
    if (!i && c.pts.length) out += `<path class="${c.cls} area" d="${d}L${x(c.pts.at(-1)![0]).toFixed(1)} ${h - B}L${x(c.pts[0]![0]).toFixed(1)} ${h - B}Z"/>`;
    out += `<path class="${c.cls}" d="${d}"><title>${esc(c.name)}</title></path>`;
  });
  const { from, to, unit } = s.axis, dp = s.axis.ticks.some(t => Math.abs(t - Math.round(t)) > 1e-9) ? 1 : 0;
  const end = w - unit.length * 5.6 - 10;
  for (const t of s.axis.ticks) {
    const at = x((t - from) / (to - from)), wide = n(t, dp).length * 6;
    out += `<line class="tick" x1="${at.toFixed(1)}" x2="${at.toFixed(1)}" y1="${h - B}" y2="${h - B + 3}"/>`;
    if (at + wide / 2 < end) out += `<text x="${Math.max(at, 0).toFixed(1)}" y="${h - 3}" text-anchor="${at < wide / 2 ? "start" : "middle"}">${n(t, dp)}</text>`;
  }
  out += `<text class="u" x="${w}" y="${h - 3}" text-anchor="end">${esc(unit)}</text>`;
  // a mark's name stands over its rule, the way there is room, or on a line under where the last one is in its way;
  // one that neither line has room for is left to its rule
  const used = [-1e9, -1e9];
  for (const m of s.marks) {
    const at = x(m.at), long = m.name.length * 5.7, back = at + long + 4 > w, a = back ? at - long - 4 : at + 4;
    out += `<line class="mark" x1="${at.toFixed(1)}" x2="${at.toFixed(1)}" y1="2" y2="${h - B}"><title>${esc(m.name)}</title></line>`;
    const line = used.findIndex(end => a > end + 6);
    if (line >= 0) { out += `<text class="name" x="${(back ? at - 4 : at + 4).toFixed(1)}" y="${10 + line * 12}"${back ? ` text-anchor="end"` : ""}>${esc(m.name)}</text>`; used[line] = a + long; }
  }
  return out + "</svg>";
}
