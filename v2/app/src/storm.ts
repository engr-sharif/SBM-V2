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
// It shares the foot of the view with the table and a fence's section.

import type { Stream } from "./stream.ts";
import { DRAWER } from "./table.ts";

/** Asked for from elsewhere on the page (the layers panel's own button). */
export const STORM = "sbv2:storm";
const KEY = "a/runoff";

type Series = { step_h: number | null; q: (number | null)[] | null };
type Catchment = Series & { id: string; name: string; kind: string | null; area_ac: number; cn: number; c: number; q_in: number; volume_acft: number; tc_min: number; path_ft: number; rational_cfs: number | null; i_inhr: number | null; peak_cfs: number; t_peak_h: number; tc: { kind: string; length_ft: number; slope_pct: number; t_min: number; cover: string | null }[] };
type Pond = { name: string; catchment_ac: number; inflow_acft: number; inflow_peak_cfs: number; start_ft: number; peak_ft: number; peak_t_h: number; rise_ft: number; rim_ft: number; conduit_ft: number | null; conduit: string | null; overtops: boolean; through_conduit: boolean; peak_out_cfs: number; balance_pct: number; into: string | null; step_h: number; level: number[] };
type Run = { id: string; name: string; ari: number; hours: number; p_in: number; site: Series & { area_ac: number; cn: number; volume_acft: number; peak_cfs: number; t_peak_h: number }; catchments: Catchment[]; ponds: Pond[]; goes: { class: string; name: string; acres: number; volume_acft: number }[] };
export type Storms = { provisional: boolean; source: string; distribution: string; default: string; drains: boolean; grid_ft: number; labels_ft: number; assumptions: Record<string, number | string | null>; cover: { key: string; name: string; acres: number; cn: number | null; hsg: string | null; c: number | null }[]; storms: Run[] };
export type StormDrawer = { open(id?: string): Promise<void>; close(): void; shown(): string | null; data(): Storms | null };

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
  for (let t = 0; t <= tMax + 1e-9; t += every) s += `<line x1="${x(t).toFixed(1)}" x2="${x(t).toFixed(1)}" y1="${h - B}" y2="${h - B + 4}" stroke="rgba(255,255,255,0.3)"/><text x="${x(t).toFixed(1)}" y="${h - 6}" text-anchor="middle">${f(t, every < 1 ? 1 : 0)}</text>`;
  s += `<text x="${w - R}" y="${h - 6}" text-anchor="end" class="u">hours</text><text x="${L + 6}" y="${T + 10}" class="u">cfs</text>`;
  for (const l of lines.slice().reverse()) {
    let d = "";
    l.q.forEach((v, i) => { d += `${i ? "L" : "M"}${x((i + 0.5) * l.step).toFixed(1)} ${y(v ?? 0).toFixed(1)}`; });
    s += `<path d="${d}" fill="none" stroke="${l.ink}" stroke-width="${l.wide}" stroke-linejoin="round"><title>${esc(l.name)}</title></path>`;
  }
  return s + "</svg>";
}

/** A storm as a table someone can keep: the site, the catchments, the ponds, where the water goes. */
export function stormCsv(d: Storms, r: Run): string {
  const cell = (v: unknown) => { const s = v === null || v === undefined ? "" : String(v); return /[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s; };
  const out: unknown[][] = [
    ["SBMM design storm", r.name, `${r.p_in} in`, d.distribution, d.provisional ? "PROVISIONAL rainfall depths" : ""],
    [],
    ["catchment", "acres", "CN", "runoff_in", "volume_acft", "tc_min", "peak_cfs", "t_peak_h", "rational_cfs"],
    ["Site", r.site.area_ac, r.site.cn, "", r.site.volume_acft, "", r.site.peak_cfs, r.site.t_peak_h, ""],
    ...r.catchments.map(c => [c.name, c.area_ac, c.cn, c.q_in, c.volume_acft, c.tc_min, c.peak_cfs, c.t_peak_h, c.rational_cfs ?? ""]),
    [],
    ["pond", "catchment_ac", "inflow_acft", "start_ft", "peak_ft", "rise_ft", "rim_ft", "conduit_ft", "conduit", "outcome", "peak_out_cfs"],
    ...r.ponds.map(p => [p.name, p.catchment_ac, p.inflow_acft, p.start_ft, p.peak_ft, p.rise_ft, p.rim_ft, p.conduit_ft ?? "", p.conduit ?? "", fate(p), p.peak_out_cfs]),
    [],
    ["where the water goes", "acres", "volume_acft"],
    ...r.goes.map(g => [g.name, g.acres, g.volume_acft]),
    [],
    ["cover", "acres", "CN", "soil group"],
    ...d.cover.map(c => [c.name, c.acres, c.cn ?? "", c.hsg ?? ""]),
  ];
  return out.map(row => row.map(cell).join(",")).join("\n") + "\n";
}

export function attachStorm(stream: Stream): StormDrawer {
  const el = document.createElement("aside");
  el.id = "storm";
  el.className = "glass drawer";
  el.hidden = true;
  el.innerHTML = `<header><b>Design storm</b><select aria-label="Which storm"></select><span class="what"></span><button class="csv" title="This storm as a table">CSV</button><button class="close" title="Close" aria-label="Close">×</button></header><div class="body"></div>`;
  document.body.append(el);
  const [pick, what, body] = [el.querySelector<HTMLSelectElement>("select")!, el.querySelector<HTMLElement>(".what")!, el.querySelector<HTMLElement>(".body")!];
  let data: Storms | null = null;
  let cur: Run | null = null;

  const paint = () => {
    if (!data || !cur) return;
    const [d, r] = [data, cur];
    what.innerHTML = `<b>${f(r.p_in, 2)} in</b> in ${f(r.hours, 0)} h · ${esc(d.distribution)}${d.provisional ? ` · <i class="prov" title="${esc(d.source)}">provisional depths</i>` : ""}`;
    const head = `<div class="sum"><span><b>${f(r.site.volume_acft, 1)}</b> ac-ft runs off</span><span><b>${f(r.site.peak_cfs, 0)}</b> cfs at ${f(r.site.t_peak_h, 1)} h</span><span>${f(r.site.area_ac, 2)} ac · CN ${f(r.site.cn, 1)}</span></div>`;
    const cats = `<table><thead><tr><th>Catchment</th><th class="n">ac</th><th class="n">CN</th><th class="n">runoff in</th><th class="n">ac-ft</th><th class="n">Tc min</th><th class="n">peak cfs</th></tr></thead><tbody>${shown(r)
      .map((c, i) => `<tr title="${esc(c.tc.map(s => `${s.kind} ${f(s.length_ft, 0)} ft at ${f(s.slope_pct, 1)} %: ${f(s.t_min, 1)} min`).join(" · "))}"><td><i style="background:${INK[i % INK.length]}"></i>${esc(c.name)}</td><td class="n">${f(c.area_ac, 2)}</td><td class="n">${f(c.cn, 1)}</td><td class="n">${f(c.q_in, 2)}</td><td class="n">${f(c.volume_acft, 1)}</td><td class="n">${f(c.tc_min, 1)}</td><td class="n">${f(c.peak_cfs, 0)}</td></tr>`)
      .join("")}</tbody></table>`;
    const ponds = r.ponds.length
      ? `<table><thead><tr><th>Pond</th><th class="n">inflow ac-ft</th><th class="n">from ft</th><th class="n">to ft</th><th class="n">rise ft</th><th>outcome</th></tr></thead><tbody>${r.ponds
          .map(p => `<tr class="${p.overtops ? "over" : ""}" title="rim ${f(p.rim_ft, 2)} ft${p.conduit_ft !== null ? ` · ${esc(p.conduit ?? "conduit")} at ${f(p.conduit_ft, 2)} ft` : ""} · peak at ${f(p.peak_t_h, 1)} h"><td>${esc(p.name)}</td><td class="n">${f(p.inflow_acft, 1)}</td><td class="n">${f(p.start_ft, 2)}</td><td class="n">${f(p.peak_ft, 2)}</td><td class="n">${f(p.rise_ft, 2)}</td><td>${esc(fate(p))}</td></tr>`)
          .join("")}</tbody></table>`
      : "";
    const goes = `<table><thead><tr><th>Where the water goes</th><th class="n">ac</th><th class="n">ac-ft</th></tr></thead><tbody>${r.goes.map(g => `<tr><td>${esc(g.name)}</td><td class="n">${f(g.acres, 2)}</td><td class="n">${f(g.volume_acft, 1)}</td></tr>`).join("")}</tbody></table>`;
    const a = d.assumptions;
    const rules = `<p class="rules">NRCS curve number, AMC II · TR-55 time of concentration (sheet to ${a["sheet_max_ft"]} ft, channel from ${a["channel_start_ac"]} ac upstream) · SCS unit hydrograph · no Rational peak over ${a["rational_max_ac"]} ac · ponds by level-pool routing, conduits pass their inflow (no surveyed capacity) · ${d.grid_ft}-ft lidar${d.drains ? ", storm drains assumed working" : ""} · planning-level</p>`;
    body.innerHTML = `<div class="left">${head}${cats}${ponds}${goes}${rules}</div><div class="right">${chart(r, Math.max(320, Math.min(620, Math.round(el.clientWidth * 0.42))), 230)}</div>`;
  };
  const close = () => {
    if (el.hidden) return;
    el.hidden = true;
    document.body.classList.remove("sectioned");
  };
  const open = async (id?: string): Promise<void> => {
    document.dispatchEvent(new CustomEvent(DRAWER, { detail: "storm" }));
    el.hidden = false;
    document.body.classList.add("sectioned");
    if (!data) {
      body.textContent = "Fetching the storms…";
      const bytes = await stream.fetchChunk(KEY).catch(() => null);
      if (bytes) data = JSON.parse(new TextDecoder().decode(bytes)) as Storms;
      if (!data) { body.textContent = "No design storm in this pack."; return; }
      pick.replaceChildren(...data.storms.map(s => { const o = document.createElement("option"); o.value = s.id; o.textContent = s.name; return o; }));
    }
    cur = data.storms.find(s => s.id === (id ?? cur?.id ?? data!.default)) ?? data.storms[0] ?? null;
    if (cur) pick.value = cur.id;
    if (!el.hidden) paint();
  };
  pick.onchange = () => { cur = data?.storms.find(s => s.id === pick.value) ?? cur; paint(); };
  el.querySelector<HTMLElement>(".close")!.onclick = close;
  el.querySelector<HTMLElement>(".csv")!.onclick = () => {
    if (!data || !cur) return;
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([stormCsv(data, cur)], { type: "text/csv" }));
    a.download = `design_storm_${cur.id.replace(":", "yr_")}h.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  };
  document.addEventListener(DRAWER, e => { if ((e as CustomEvent).detail !== "storm") close(); });
  document.addEventListener(STORM, () => { if (el.hidden) void open(); else close(); });
  addEventListener("keydown", e => { if (e.key === "Escape" && !el.hidden && el.contains(document.activeElement)) { close(); e.stopPropagation(); } }, true);
  addEventListener("resize", () => { if (!el.hidden) paint(); });
  return { open, close, shown: () => (el.hidden ? null : cur?.id ?? null), data: () => data };
}
