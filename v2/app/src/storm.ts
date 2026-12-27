// The design storm: how much water, over the drainage map's own catchments.
//
// Nothing here is worked out. Every storm the current app's dialog offers was
// run when the pack was built — by the same kernels, over the same rasters —
// and travels as one chunk (`a/runoff`): per storm the site and each
// catchment (area, composite curve number, runoff depth and volume, time of
// concentration, peak, hydrograph), each named pond routed through its own
// stage table, and the volume by where the water goes. This module picks a
// storm and shows it: the numbers in rows, the hydrographs as one chart.
//
// A storm of one's own IS worked out: a depth, a duration and the two
// assumptions the current app's dialog lets one change (how the rain falls in
// time, and the soil group) go to the worker's `storm` job, which runs the
// same kernels over the set-up the pack carries for it (`a/runoff_setup`) and
// answers in the shape of a baked storm — so it is shown, charted and saved
// the same way, and stands beside the others in *Compare*.
//
// It shares the foot of the view with the table and a fence's section.

import { tried, tryAgain, whyOf } from "./load.ts";
import type { Stream } from "./stream.ts";
import type { Compute } from "./compute.ts";
import { DRAWER } from "./table.ts";

/** Asked for from elsewhere on the page (the layers panel's own button). */
export const STORM = "sbv2:storm";
const KEY = "a/runoff";

type Series = { step_h: number | null; q: (number | null)[] | null };
type Catchment = Series & { id: string; name: string; kind: string | null; area_ac: number; cn: number; c: number; q_in: number; volume_acft: number; tc_min: number; path_ft: number; rational_cfs: number | null; i_inhr: number | null; peak_cfs: number; t_peak_h: number; tc: { kind: string; length_ft: number; slope_pct: number; t_min: number; cover: string | null }[] };
/** `catchment_ac`: the ground whose water meets this pond before any other that is routed; `above`: the routed ponds that send it theirs. */
type Pond = { name: string; catchment_ac: number; own_acft: number; above_acft: number; above: string[]; held_acft: number; out_acft: number; rim_into: string | null; needs: { cfs: number; in: number; said: string } | null; inflow_acft: number; inflow_peak_cfs: number; start_ft: number; peak_ft: number; peak_t_h: number; rise_ft: number; rim_ft: number; conduit_ft: number | null; conduit: string | null; overtops: boolean; through_conduit: boolean; peak_out_cfs: number; balance_pct: number; into: string | null; step_h: number; level: number[] };
type Run = { id: string; name: string; ari: number; hours: number; p_in: number; /** The share of the rain fallen at even steps of its length. */ rain?: number[]; site: Series & { area_ac: number; cn: number; volume_acft: number; peak_cfs: number; t_peak_h: number }; catchments: Catchment[]; ponds: Pond[]; goes: { class: string; name: string; acres: number; volume_acft: number }[]; /** The site's peak were the same rain to fall otherwise in time. */ peaks: { dist: string; peak_cfs: number; t_peak_h: number; table_h?: [number, number] }[] };
export type Storms = { provisional: boolean; source: string; distribution: string; default: string; drains: boolean; grid_ft: number; labels_ft: number; assumptions: Record<string, number | string | null>; cover: { key: string; name: string; acres: number; cn: number | null; hsg: string | null; c: number | null }[]; storms: Run[] };
/** How the rain of a storm of one's own falls in time, and what its soils are taken as: the job's own words for them, and ours. */
export const DISTS: [string, string][] = [["IA", "Type IA"], ["I", "Type I"], ["nested", "nested"], ["uniform", "uniform"]];
export const SOILS: [string, string][] = [["ruling", "soils as mapped"], ["C", "all group C"], ["D", "all group D"]];
export type Own = { depth_in: number; duration_h: number; dist: string; soil: string };
/** What a storm of one's own is called: its depth and duration, and what was changed from the usual. */
export function ownName(o: Own): string {
  const h = Number.isInteger(o.duration_h) ? String(o.duration_h) : f(o.duration_h, 1);
  const more = [o.dist !== "IA" ? DISTS.find(d => d[0] === o.dist)?.[1] : null, o.soil !== "ruling" ? SOILS.find(x => x[0] === o.soil)?.[1] : null].filter(Boolean);
  return `${f(o.depth_in, 2)} in in ${h} h${more.length ? ` (${more.join(", ")})` : ""}`;
}
/** Why a storm of one's own cannot be run, in words; "" when it can. */
export function ownWhy(o: Own): string {
  if (!(o.depth_in > 0) || o.depth_in > 40) return "A depth is more than 0 and at most 40 inches.";
  if (!(o.duration_h >= 0.1) || o.duration_h > 72) return "A duration is between 0.1 and 72 hours.";
  return "";
}

/** The storms side by side: a row a storm; after the site's numbers, each pond's highest water and what became of it. */
export function compare(runs: Run[]): { head: string[]; rows: string[][] } {
  const ponds = [...new Set(runs.flatMap(r => r.ponds.map(p => p.name)))];
  return {
    head: ["Storm", "in", "h", "runs off ac-ft", "peak cfs", "at h", ...ponds],
    rows: runs.map(r => [r.name, f(r.p_in, 2), f(r.hours, r.hours < 10 && !Number.isInteger(r.hours) ? 1 : 0), f(r.site.volume_acft, 1), f(r.site.peak_cfs, 0), f(r.site.t_peak_h, 1), ...ponds.map(n => { const p = r.ponds.find(x => x.name === n); return p ? `${f(p.peak_ft, 2)} ft · ${fate(p)}` : "—"; })]),
  };
}

export type StormDrawer = { open(id?: string): Promise<void>; close(): void; /** The storms fetched, without the drawer: "", or why there are none. */ load(): Promise<string>; shown(): string | null; data(): Storms | null; /** Run a storm of one's own and show it; the reason, in words, when it cannot be. */ own(o: Own): Promise<string>; /** Every storm there is to show: the pack's, then one's own. */ all(): Run[]; compare(on: boolean): void };

const f = (v: number | null | undefined, d: number): string => (v === null || v === undefined || !Number.isFinite(v) ? "—" : v.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }));
const esc = (s: string): string => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
/** The catchments' lines, in the order they are listed. */
const INK = ["#4FA3F7", "#93A6B3", "#7FD8C9", "#E8B34B", "#C9A7FF", "#E4796A"];

/** What became of a pond in a storm, in a few words. */
export function fate(p: Pond): string {
  if (p.overtops) return "over its rim";
  if (p.through_conduit) return `out through ${p.conduit ?? "its conduit"}`;
  const to = p.conduit_ft !== null ? Math.min(p.rim_ft, p.conduit_ft) : p.rim_ft;
  return `held, ${f(to - p.peak_ft, 2)} ft to spare`;
}

/** What a pond's water goes on to, as the outcome says it: the next routed pond, where there is one. */
const onto = (p: Pond): string => { const to = p.overtops ? p.rim_into : p.through_conduit ? p.into : null; return to ? ` → ${to}` : ""; };

/** The same rain falling otherwise in time, in one line: the site's peak under each. */
export function peaksSaid(r: Run): string {
  return (r.peaks ?? []).map(p => `${DISTS.find(d => d[0] === p.dist)?.[1] ?? p.dist} ${f(p.peak_cfs, 0)} cfs`).join(" · ");
}
/** What the nested storm is made of, for whoever asks. */
function nestedSaid(r: Run): string {
  const h = r.peaks?.find(p => p.dist === "nested")?.table_h;
  return h ? `Nested: each duration's depth inside the next, 5 min to ${f(r.hours, Number.isInteger(r.hours) ? 0 : 1)} h, off the rainfall table's ${f(h[0], h[0] < 1 ? 2 : 0)}-h and ${f(h[1], 0)}-h depths; those between and under them are on the line through the two` : "";
}

/** A chart's axis ends at a round number a little over the most it has to show: one whose quarters are round too. */
export function axisTop(most: number): number {
  if (!(most > 0)) return 1;
  const p = 10 ** Math.floor(Math.log10(most));
  return ([1, 1.2, 1.6, 2, 2.4, 3.2, 4, 6, 8, 10].find(m => m * p >= most) ?? 10) * p;
}

/** A catchment the drainage map has for completeness and a storm has nothing to say about: a depression a few cells across. */
const SLIVER_AC = 0.005;
/** The catchments a storm is shown by. */
export const shown = (r: Run): Catchment[] => r.catchments.filter(c => c.area_ac >= SLIVER_AC);

/** The hydrographs of a storm as one chart: the site's, and each catchment's under it. */
export function chart(r: Run, w: number, h: number): string {
  const [L, R, T, B] = [46, 10, 8, 22];
  const lines = [{ name: "Site", q: r.site.q ?? [], step: r.site.step_h ?? 0, ink: "#F2F5F7", wide: 1.8 }].concat(shown(r).filter(c => (c.q?.length ?? 0) > 1).map((c, i) => ({ name: c.name, q: c.q ?? [], step: c.step_h ?? 0, ink: INK[i % INK.length]!, wide: 1.2 })));
  const tMax = Math.max(1e-9, ...lines.map(l => l.q.length * l.step));
  const qMax = Math.max(1e-9, ...lines.flatMap(l => l.q.map(v => v ?? 0)));
  const top = axisTop(qMax);
  const x = (t: number) => L + ((w - L - R) * t) / tMax;
  const y = (q: number) => T + (h - T - B) * (1 - q / top);
  let s = `<svg viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-label="Hydrographs of the ${esc(r.name)} storm">`;
  for (let k = 0; k <= 4; k++) {
    const q = (top * k) / 4;
    s += `<line x1="${L}" x2="${w - R}" y1="${y(q).toFixed(1)}" y2="${y(q).toFixed(1)}" stroke="rgba(255,255,255,${k ? 0.07 : 0.22})"/><text x="${L - 6}" y="${(y(q) + 3.5).toFixed(1)}" text-anchor="end">${f(q, 0)}</text>`;
  }
  const every = tMax > 30 ? 12 : tMax > 12 ? 6 : tMax > 4 ? 2 : 0.5;
  // the unit stands at the axis's end, under it — unless the last tick's own number reaches that far (a narrow
  // chart, a phone's): then the last number carries it ("24 h"), so the two are never one word ("24hours")
  const tick = (t: number) => f(t, every < 1 ? 1 : 0);
  const lastT = Math.floor(tMax / every + 1e-9) * every;
  const crowded = x(lastT) + 3 * tick(lastT).length + 5 > w - R - 30;
  for (let t = 0; t <= tMax + 1e-9; t += every) s += `<line x1="${x(t).toFixed(1)}" x2="${x(t).toFixed(1)}" y1="${h - B}" y2="${h - B + 4}" stroke="rgba(255,255,255,0.3)"/><text x="${x(t).toFixed(1)}" y="${h - 6}" text-anchor="middle">${tick(t)}${crowded && t + every > tMax + 1e-9 ? " h" : ""}</text>`;
  s += `${crowded ? "" : `<text x="${w - R}" y="${h - 6}" text-anchor="end" class="u">hours</text>`}<text x="${L + 6}" y="${T + 10}" class="u">cfs</text>`;
  for (const l of lines.slice().reverse()) {
    let d = "";
    l.q.forEach((v, i) => { d += `${i ? "L" : "M"}${x((i + 0.5) * l.step).toFixed(1)} ${y(v ?? 0).toFixed(1)}`; });
    s += `<path d="${d}" fill="none" stroke="${l.ink}" stroke-width="${l.wide}" stroke-linejoin="round"><title>${esc(l.name)}</title></path>`;
  }
  return s + "</svg>";
}

/** A storm as a table someone can keep: the site, the catchments, the ponds, where the water goes. */
export function stormCsv(d: Storms, r: Run, asked?: Own): string {
  const cell = (v: unknown) => { const s = v === null || v === undefined ? "" : String(v); return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s; };
  const out: unknown[][] = [
    // a storm of one's own was run on what was asked, not on the pack's table: how its rain falls, and its soils
    asked
      ? ["SBMM design storm", r.name, `${r.p_in} in`, DISTS.find(x => x[0] === asked.dist)?.[1] ?? asked.dist, SOILS.find(x => x[0] === asked.soil)?.[1] ?? asked.soil, "a storm of one's own"]
      : ["SBMM design storm", r.name, `${r.p_in} in`, d.distribution, d.provisional ? "PROVISIONAL rainfall depths" : ""],
    [],
    ["catchment", "acres", "CN", "runoff_in", "volume_acft", "tc_min", "peak_cfs", "t_peak_h", "rational_cfs"],
    ["Site", r.site.area_ac, r.site.cn, "", r.site.volume_acft, "", r.site.peak_cfs, r.site.t_peak_h, ""],
    ...r.catchments.map(c => [c.name, c.area_ac, c.cn, c.q_in, c.volume_acft, c.tc_min, c.peak_cfs, c.t_peak_h, c.rational_cfs ?? ""]),
    [],
    ["pond", "own_ground_ac", "own_acft", "from_ponds_above_acft", "inflow_acft", "held_acft", "start_ft", "peak_ft", "rise_ft", "rim_ft", "conduit_ft", "conduit", "outcome", "goes_on_to", "peak_out_cfs", "conduit_needs"],
    ...r.ponds.map(p => [p.name, p.catchment_ac, p.own_acft, p.above_acft, p.inflow_acft, p.held_acft, p.start_ft, p.peak_ft, p.rise_ft, p.rim_ft, p.conduit_ft ?? "", p.conduit ?? "", fate(p), onto(p).replace(" → ", ""), p.peak_out_cfs, p.needs ? `${p.needs.cfs} cfs: ${p.needs.said}` : ""]),
    [],
    ["rain falling as", "site_peak_cfs", "t_peak_h"],
    ...(r.peaks ?? []).map(p => [DISTS.find(d => d[0] === p.dist)?.[1] ?? p.dist, p.peak_cfs, p.t_peak_h]),
    [],
    ["where the water goes", "acres", "volume_acft"],
    ...r.goes.map(g => [g.name, g.acres, g.volume_acft]),
    [],
    // (with every soil taken as one group the cover's mapped curve numbers are not the ones the run used: they are left out)
    ...(asked && asked.soil !== "ruling" ? [["cover", "acres"], ...d.cover.map(c => [c.name, c.acres])] : [["cover", "acres", "CN", "soil group"], ...d.cover.map(c => [c.name, c.acres, c.cn ?? "", c.hsg ?? ""])]),
  ];
  return out.map(row => row.map(cell).join(",")).join("\n") + "\n";
}

export function attachStorm(stream: Stream, compute: Compute): StormDrawer {
  const el = document.createElement("aside");
  el.id = "storm";
  el.className = "glass drawer";
  el.hidden = true;
  el.innerHTML =
    `<header><b>Design storm</b><select class="which" aria-label="Which storm"></select>` +
    `<form class="own" hidden novalidate><input class="p" type="number" step="any" min="0.1" max="40" value="4" aria-label="Depth, inches" title="Rain, inches"> in ` +
    `<input class="h" type="number" step="any" min="0.1" max="72" value="24" aria-label="Duration, hours" title="Over this many hours"> h ` +
    `<select class="dist" aria-label="How the rain falls in time" title="How the rain falls in time">${DISTS.map(([v, n]) => `<option value="${v}">${n}</option>`).join("")}</select>` +
    `<select class="soil" aria-label="Soil group" title="The hydrologic soil group the curve numbers are read for">${SOILS.map(([v, n]) => `<option value="${v}">${n}</option>`).join("")}</select>` +
    `<button class="run" type="submit" title="Run this storm over the same catchments, cover and ponds">Run</button></form>` +
    `<span class="what"></span><button class="watch" title="This storm over the site, by the clock: the rain, what runs off, the ponds coming up">Watch</button><button class="cmp" aria-pressed="false" title="Every storm side by side: what runs off, the peak, and how high each pond comes">Compare</button>` +
    `<button class="csv" title="This storm as a table">CSV</button><button class="close" title="Close" aria-label="Close">×</button></header><div class="body"></div>`;
  document.body.append(el);
  const [pick, what, body] = [el.querySelector<HTMLSelectElement>("select.which")!, el.querySelector<HTMLElement>(".what")!, el.querySelector<HTMLElement>(".body")!];
  const form = el.querySelector<HTMLFormElement>("form.own")!, cmp = el.querySelector<HTMLButtonElement>(".cmp")!;
  let data: Storms | null = null;
  /** Why there are none to show, when there are none. */
  let why = "";
  let cur: Run | null = null;
  /** Storms of one's own, run this visit: each with what it was asked as. */
  const mine: (Run & { asked: Own })[] = [];
  let comparing = false;
  const OWN = "own";
  const all = (): Run[] => [...(data?.storms ?? []), ...mine];
  const options = () => {
    pick.replaceChildren(...all().map(s => new Option(s.name, s.id)), new Option("A storm of one's own…", OWN));
    pick.value = cur?.id ?? OWN;
  };

  const paint = () => {
    if (!data || !cur) return;
    body.classList.remove("stale");
    const [d, r] = [data, cur];
    if (comparing) {
      const t = compare(all());
      what.textContent = `${t.rows.length} storms`;
      body.innerHTML = `<div class="left wide"><table class="cmp"><thead><tr>${t.head.map((h, i) => `<th${i && i < 6 ? ` class="n"` : ""}>${esc(h)}</th>`).join("")}</tr></thead><tbody>${t.rows.map((row, k) => `<tr${all()[k]!.id === r.id ? ` class="cur"` : ""}>${row.map((c, i) => i >= 6 ? `<td class="pond">${esc(c.split(" · ")[0]!)}${c.includes(" · ") ? `<i> · </i><small>${esc(c.split(" · ").slice(1).join(" · "))}</small>` : ""}</td>` : `<td${i ? ` class="n"` : ""}>${esc(c)}</td>`).join("")}</tr>`).join("")}</tbody></table><p class="rules">The same catchments, cover and ponds under each storm; a pond starts every storm at the level it stands at.</p></div>`;
      return;
    }
    const asked = mine.find(m => m.id === r.id)?.asked;
    const how = asked ? [DISTS.find(x => x[0] === asked.dist)?.[1] ?? asked.dist, ...(asked.soil !== "ruling" ? [SOILS.find(x => x[0] === asked.soil)?.[1] ?? asked.soil] : [])].join(" · ") : d.distribution;
    what.innerHTML = `<b>${f(r.p_in, 2)} in</b> in ${f(r.hours, r.hours < 10 && !Number.isInteger(r.hours) ? 1 : 0)} h · ${esc(how)}${asked ? " · one's own" : d.provisional ? ` · <i class="prov" title="${esc(d.source)}">provisional depths</i>` : ""}`;
    const head = `<div class="sum"><span><b>${f(r.site.volume_acft, 1)}</b> ac-ft runs off</span><span><b>${f(r.site.peak_cfs, 0)}</b> cfs at ${f(r.site.t_peak_h, 1)} h</span><span>${f(r.site.area_ac, 2)} ac · CN ${f(r.site.cn, 1)}</span></div>` +
      (r.peaks?.length ? `<p class="peaks" title="${esc(nestedSaid(r))}">Peak by how the rain falls: ${esc(peaksSaid(r))} · the volume the same</p>` : "");
    const cats = `<table><thead><tr><th>Catchment</th><th class="n">ac</th><th class="n">CN</th><th class="n">runoff in</th><th class="n">ac-ft</th><th class="n">Tc min</th><th class="n">peak cfs</th></tr></thead><tbody>${shown(r)
      .map((c, i) => `<tr title="${esc(c.tc.map(s => `${s.kind} ${f(s.length_ft, 0)} ft at ${f(s.slope_pct, 1)} %: ${f(s.t_min, 1)} min`).join(" · "))}"><td><i style="background:${INK[i % INK.length]}"></i>${esc(c.name)}</td><td class="n">${f(c.area_ac, 2)}</td><td class="n">${f(c.cn, 1)}</td><td class="n">${f(c.q_in, 2)}</td><td class="n">${f(c.volume_acft, 1)}</td><td class="n">${f(c.tc_min, 1)}</td><td class="n">${f(c.peak_cfs, 0)}</td></tr>`)
      .join("")}</tbody></table>`;
    const ponds = r.ponds.length
      ? `<table><thead><tr><th>Pond</th><th class="n">its own ac</th><th class="n">inflow ac-ft</th><th class="n">from ft</th><th class="n">to ft</th><th class="n">rise ft</th><th>outcome</th></tr></thead><tbody>${r.ponds
          .map(p => `<tr class="${p.overtops ? "over" : ""}" title="${p.above_acft > 0 ? `${f(p.own_acft, 1)} ac-ft off its own ground, ${f(p.above_acft, 1)} from ${esc(p.above.join(" and "))} · ` : ""}rim ${f(p.rim_ft, 2)} ft${p.conduit_ft !== null ? ` · ${esc(p.conduit ?? "conduit")} at ${f(p.conduit_ft, 2)} ft` : ""} · peak at ${f(p.peak_t_h, 1)} h"><td>${esc(p.name)}</td><td class="n">${f(p.catchment_ac, 2)}</td><td class="n">${f(p.inflow_acft, 1)}</td><td class="n">${f(p.start_ft, 2)}</td><td class="n">${f(p.peak_ft, 2)}</td><td class="n">${f(p.rise_ft, 2)}</td><td>${esc(fate(p) + onto(p))}</td></tr>${p.needs ? `<tr class="needs"><td colspan="7">${esc(`${p.conduit ?? "its conduit"} carries ${f(p.needs.cfs, 0)} cfs at the peak: ${p.needs.said}`)}</td></tr>` : ""}`)
          .join("")}</tbody></table>`
      : "";
    const goes = `<table><thead><tr><th>Where the water goes</th><th class="n">ac</th><th class="n">ac-ft</th></tr></thead><tbody>${r.goes.map(g => `<tr><td>${esc(g.name)}</td><td class="n">${f(g.acres, 2)}</td><td class="n">${f(g.volume_acft, 1)}</td></tr>`).join("")}</tbody></table>`;
    const a = d.assumptions;
    const rules = `<p class="rules">NRCS curve number, AMC II · TR-55 time of concentration (sheet to ${a["sheet_max_ft"]} ft, channel from ${a["channel_start_ac"]} ac upstream) · SCS unit hydrograph · no Rational peak over ${a["rational_max_ac"]} ac · ponds by level-pool routing, each on all the ground whose water meets it first (smaller depressions taken as full), conduits pass their inflow (no surveyed capacity) · ${d.grid_ft}-ft lidar${d.drains ? ", storm drains assumed working" : ""} · planning-level</p>`;
    body.innerHTML = `<div class="left">${head}${cats}${ponds}${goes}${rules}</div><div class="right">${chart(r, Math.max(300, Math.min(620, Math.round(el.clientWidth * (el.clientWidth < 1280 ? 0.33 : 0.42)))), 230)}</div>`;
  };
  const close = () => {
    if (el.hidden) return;
    el.hidden = true;
    document.body.classList.remove("sectioned");
  };
  /** The storms, fetched once without the drawer; "" or why there are none. */
  const load = async (): Promise<string> => {
    if (!data) {
      const got = await tried(stream.json<Storms>(KEY));
      data = got.v;
      why = data ? "" : got.why || "No design storm in this pack.";
    }
    return why;
  };
  const open = async (id?: string): Promise<void> => {
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "storm" }));
    el.hidden = false;
    document.body.classList.add("sectioned");
    if (!data) {
      body.textContent = "Fetching the storms…";
      const got = await tried(stream.json<Storms>(KEY));
      data = got.v;
      why = data ? "" : got.why || "No design storm in this pack.";
      if (!data) { body.replaceChildren(got.why ? tryAgain("The design storms did not load", got.why, () => open(id)) : why); return; }
    }
    cur = all().find(s => s.id === (id ?? cur?.id ?? data!.default)) ?? data.storms[0] ?? null;
    options();
    form.hidden = true;
    if (!el.hidden) paint();
  };
  pick.onchange = () => {
    // "a storm of one's own" opens its line of numbers; a storm picked puts it away
    form.hidden = pick.value !== OWN;
    // the storm on show is not the one being asked for: it is set back until an answer takes its place
    body.classList.toggle("stale", pick.value === OWN);
    if (pick.value === OWN) { what.textContent = "not run yet"; form.querySelector<HTMLInputElement>(".p")!.focus(); return; }
    cur = all().find(s => s.id === pick.value) ?? cur;
    paint();
  };
  const own = async (o: Own): Promise<string> => {
    const no = ownWhy(o);
    if (no) return no;
    if (!data) await open();
    if (!data) return why;
    const name = ownName(o), id = `own:${o.depth_in}:${o.duration_h}:${o.dist}:${o.soil}`;
    let run = mine.find(m => m.id === id);
    if (!run) {
      try {
        run = { ...(await compute.run<Run>({ kind: "storm", depth_in: o.depth_in, duration_h: o.duration_h, dist: o.dist, soil: o.soil, id, label: name })), asked: o };
      } catch (e) {
        const w = whyOf(e);
        return w.charAt(0).toUpperCase() + w.slice(1);
      }
      mine.push(run);
    }
    cur = run;
    options();
    form.hidden = true;
    if (!el.hidden) paint();
    return "";
  };
  form.onsubmit = async e => {
    e.preventDefault();
    const num = (c: string) => Number(form.querySelector<HTMLInputElement>(c)!.value);
    const go = form.querySelector<HTMLButtonElement>(".run")!;
    go.disabled = true;
    go.textContent = "Running…";
    const why = await own({ depth_in: num(".p"), duration_h: num(".h"), dist: form.querySelector<HTMLSelectElement>(".dist")!.value, soil: form.querySelector<HTMLSelectElement>(".soil")!.value });
    go.disabled = false;
    go.textContent = "Run";
    if (why) { form.hidden = false; what.textContent = why; }
  };
  const setCompare = (on: boolean) => { comparing = on; cmp.setAttribute("aria-pressed", String(on)); paint(); };
  cmp.onclick = () => setCompare(!comparing);
  el.querySelector<HTMLElement>(".watch")!.onclick = () => { if (cur) document.dispatchEvent(new CustomEvent("sbv2:watch", { detail: { what: "storm", id: cur.id } })); };
  el.querySelector<HTMLElement>(".close")!.onclick = close;
  el.querySelector<HTMLElement>(".csv")!.onclick = () => {
    if (!data || !cur) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([stormCsv(data, cur, mine.find(m => m.id === cur!.id)?.asked)], { type: "text/csv" }));
    a.download = cur.id.startsWith("own:") ? `design_storm_${cur.p_in}in_${cur.hours}h.csv` : `design_storm_${cur.id.replace(":", "yr_")}h.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "storm") close(); });
  document.addEventListener(STORM, () => { if (el.hidden) void open(); else close(); });
  addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && el.contains(document.activeElement)) { close(); e.stopPropagation(); } }, true);
  addEventListener("resize", () => { if (!el.hidden) paint(); });
  return { open, close, load, shown: () => (el.hidden ? null : cur?.id ?? null), data: () => data, own, all, compare: setCompare };
}
