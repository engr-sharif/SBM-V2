// The TEM model against what was drilled and against itself: the calibration
// against the 2025 borings, and the probes that are kept.
//
// The calibration is the worker's (`temcal`: the model read every foot down
// each boring inside the survey through the classes its logged contacts set,
// the medians, and the one resistivity that best tells waste from native).
// What the page decides is here: the table and its CSV.
//
// A kept probe — a PIN — is an ordinary point of the user's own that carries
// the depth it was read at as two attributes (`TEM probe depth (ft)`,
// `TEM probe elevation (ft)`), so it is in the work store, a session, the
// exports and undo with nothing new; what it SHOWS is read off the model as
// it stands whenever its card is opened. Two or more pins compare on one
// chart: each one's model down its point, a colour a pin.

/** The worker's answer for the calibration. */
export type CalClass = { samples: number; holes: number; median: number | null; p25: number | null; p75: number | null };
export type CalHole = { id: string; native_ft: number | null; rock_ft: number | null; depth_ft: number | null; sounding: string; sounding_ft: number; med: { waste: number | null; native: number | null; bedrock: number | null }; n: { waste: number; native: number; bedrock: number } };
export type Cal = { holes: CalHole[]; classes: { waste: CalClass; native: CalClass; bedrock: CalClass }; threshold: { rho: number; dir: "above" | "below"; acc: number } | null; /** The one depth that best tells them apart with no model at all: what the model has to beat. */ by_depth?: { ft: number; dir: "above" | "below"; acc: number } | null; verdict?: string | null; said: string; rows: [string, string][]; note: string; model: { method: string; cell: number; blank: number; blend: boolean } };
export const CLASSES = ["waste", "native", "bedrock"] as const;

/** The attribute names a pin carries (the work store's own, crates/sbmm-core `TEM_PIN_DEPTH` / `TEM_PIN_ELEV`). */
export const PIN_DEPTH = "TEM probe depth (ft)";
export const PIN_ELEV = "TEM probe elevation (ft)";

/** `toPrecision(4)`, read back: what a CSV carries of a resistivity. */
const p4 = (v: number | null | undefined): string => (v === null || v === undefined || !Number.isFinite(v) ? "" : String(+v.toPrecision(4)));
/** A resistivity as the current app says one in a table: three figures. */
export const ohm = (v: number | null | undefined): string => (v === null || v === undefined || !Number.isFinite(v) ? "—" : v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2));
const csvCell = (s: string): string => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

/**
 * The calibration as a table (js/geophys.js `calibCsv`): a row a boring, the
 * median per class; then the classes pooled; then the threshold.
 */
export function calCsv(c: Cal): string {
  let out = "# TEM2Go resistivity (ohm-m, interpolated) against the 2025 borings' logged classes;"
    + " median per hole and class; interpreted, planning-level\n"
    + "boring,native_contact_ft,bedrock_top_ft,depth_ft,nearest_sounding,sounding_ft,waste_ohm_m,native_ohm_m,bedrock_ohm_m\n";
  for (const h of c.holes) out += [csvCell(h.id), p4(h.native_ft), p4(h.rock_ft), p4(h.depth_ft), csvCell(h.sounding), p4(h.sounding_ft), p4(h.med.waste), p4(h.med.native), p4(h.med.bedrock)].join(",") + "\n";
  out += "\nclass,holes,samples_ft,median_ohm_m,p25_ohm_m,p75_ohm_m\n";
  for (const k of CLASSES) {
    const x = c.classes[k];
    out += [k, x.holes, x.samples, p4(x.median), p4(x.p25), p4(x.p75)].join(",") + "\n";
  }
  if (c.threshold) out += `\nwaste_vs_native_threshold_ohm_m,${p4(c.threshold.rho)}\nwaste_is,${c.threshold.dir}\nbalanced_accuracy,${c.threshold.acc.toFixed(3)}\n`;
  if (c.by_depth) out += `depth_alone_threshold_ft,${p4(c.by_depth.ft)}\nwaste_is_by_depth,${c.by_depth.dir}\nbalanced_accuracy_by_depth,${c.by_depth.acc.toFixed(3)}\n`;
  return out;
}

/** The calibration's boring by boring, as a table for a card: the native contact logged, the median of each class, how far the nearest sounding is. */
export function calTable(c: Cal): string {
  const ft = (v: number | null) => (v === null || !Number.isFinite(v) ? "—" : v.toFixed(1));
  let s = `<table class="lmtab temcal"><caption>median Ω·m down each class · native contact and nearest sounding in ft</caption><thead><tr><th>boring</th><th>contact</th><th>waste</th><th>native</th><th>bedrock</th><th>sounding</th></tr></thead><tbody>`;
  for (const h of c.holes) s += `<tr data-id="${esc(h.id)}"><td class="k">${esc(h.id)}</td><td>${ft(h.native_ft)}</td><td>${ohm(h.med.waste)}</td><td>${ohm(h.med.native)}</td><td>${ohm(h.med.bedrock)}</td><td title="${esc(h.sounding)}">${Math.round(h.sounding_ft)}</td></tr>`;
  return s + "</tbody></table>";
}

/** Where a pin was read: the depth below ground (and the elevation that was there), from a made feature's rows; none for a point that is not a pin. */
export function pinOf(rows: [string, string][]): { depth: number; elev: number | null } | null {
  const num = (k: string) => { const r = rows.find(x => x[0] === k); const v = r ? Number(r[1]) : NaN; return r && r[1].trim() !== "" && Number.isFinite(v) ? v : null; };
  const depth = num(PIN_DEPTH);
  return depth === null || depth < 0 ? null : { depth, elev: num(PIN_ELEV) };
}

/** The next pin's name: one more than the highest "TEM P<n>" there is. */
export function nextPinName(names: string[]): string {
  const n = names.reduce((m, s) => Math.max(m, Number(/^TEM P(\d+)$/.exec(s)?.[1] ?? 0)), 0);
  return `TEM P${n + 1}`;
}

/** A pin as a session's one feature, for the work store to open as one edit. */
export function pinSession(x: number, y: number, name: string, depth: number, elev: number | null): string {
  const attrs: [string, string][] = [[PIN_DEPTH, String(+depth.toFixed(2))]];
  if (elev !== null && Number.isFinite(elev)) attrs.push([PIN_ELEV, String(+elev.toFixed(2))]);
  return JSON.stringify([{ id: 0, kind: "point", name, pts: [[x, y]], attrs }]);
}

/** A colour a pin, in turn. */
export const PIN_INKS = ["#E4796A", "#7FD8C9", "#F1CE7A", "#9FB7FF", "#C9A7FF", "#8BD17C", "#F59FC6", "#D9D9D9"];

/** What a pin's profile is drawn from: the worker's probe at its point. */
export type PinProfile = { name: string; ink: string; depth_ft: number; value: number | null; top_ft: number[]; bot_ft: number[]; model: number[]; x: number; y: number; ground_ft: number; near: { id: string; dist_ft: number } };

/**
 * The frame every pin's profile is drawn in: resistivity along on a
 * logarithm between whole powers of ten round every value, depth down to the
 * deepest layer's bottom. `null` with nothing to draw.
 */
export function compareFrame(pins: { model: number[] }[], deep: number, w: number, h: number): { lo: number; hi: number; x(v: number): number; y(d: number): number; L: number; R: number; T: number; B: number } | null {
  const all = pins.flatMap(p => p.model).filter(v => v > 0 && Number.isFinite(v));
  if (!all.length || !(deep > 0)) return null;
  const [L, R, T, B] = [34, 10, 16, 8];
  const lo = Math.floor(Math.log10(Math.min(...all)) - 1e-9), hi = Math.max(lo + 1, Math.ceil(Math.log10(Math.max(...all)) + 1e-9));
  return { lo, hi, L, R, T, B, x: v => L + ((w - L - R) * (Math.log10(v) - lo)) / (hi - lo), y: d => T + ((h - T - B) * d) / deep };
}

const esc = (s: string): string => s.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** Every pin's model down its point on one chart: a step a layer, a colour a pin, each pin's depth ruled across in its colour. */
export function compareChart(pins: PinProfile[], w: number, h: number): string {
  const first = pins[0];
  if (!first) return "";
  const nl = first.top_ft.length, deep = first.bot_ft[nl - 1] ?? 0;
  const f = compareFrame(pins, deep, w, h);
  if (!f) return "";
  let s = `<svg viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" aria-label="${esc(`The model down ${pins.length} pinned points`)}">`;
  for (let d = f.lo; d <= f.hi; d++) {
    const v = 10 ** d, x = f.x(v).toFixed(1);
    s += `<line x1="${x}" x2="${x}" y1="${f.T}" y2="${h - f.B}" stroke="rgba(255,255,255,0.12)"/><text x="${x}" y="${f.T - 5}" text-anchor="middle">${v >= 1 ? v.toFixed(0) : v}</text>`;
  }
  const every = deep > 250 ? 100 : deep > 100 ? 50 : 20;
  for (let d = 0; d <= deep + 1e-9; d += every) s += `<line x1="${f.L - 3}" x2="${f.L}" y1="${f.y(d).toFixed(1)}" y2="${f.y(d).toFixed(1)}" stroke="rgba(255,255,255,0.35)"/><text x="${f.L - 6}" y="${(f.y(d) + 3.5).toFixed(1)}" text-anchor="end">${d}</text>`;
  // (the unit stands at the top left, clear of the last power of ten)
  s += `<text x="${f.L - 6}" y="${f.T - 5}" text-anchor="end" class="u">Ω·m</text><text x="${f.L - 6}" y="${h - 1}" text-anchor="end" class="u">ft</text>`;
  for (const p of pins) {
    if (p.model.length !== nl) continue;
    let d = "";
    for (let k = 0; k < nl; k++) {
      const v = p.model[k]!;
      if (!(v > 0)) continue;
      d += `${d ? "L" : "M"}${f.x(v).toFixed(1)} ${f.y(p.top_ft[k]!).toFixed(1)}L${f.x(v).toFixed(1)} ${f.y(p.bot_ft[k]!).toFixed(1)}`;
    }
    s += `<path class="pin" data-pin="${esc(p.name)}" d="${d}" fill="none" stroke="${p.ink}" stroke-width="1.8" stroke-linejoin="round"><title>${esc(p.name)}</title></path>`;
    if (p.depth_ft >= 0 && p.depth_ft <= deep) s += `<line x1="${f.L}" x2="${w - f.R}" y1="${f.y(p.depth_ft).toFixed(1)}" y2="${f.y(p.depth_ft).toFixed(1)}" stroke="${p.ink}" stroke-dasharray="3 3" stroke-opacity="0.8"><title>${esc(`${p.name}: ${p.depth_ft} ft`)}</title></line>`;
  }
  return s + "</svg>";
}

/** Every pin's profile as a table (js/temprobe.js `probesCsv`): a row a pin, its value at its depth, then the model layer by layer. */
export function compareCsv(pins: PinProfile[]): string {
  const first = pins[0];
  if (!first) return "";
  let out = "# TEM probes — resistivity (ohm-m) by model layer; EPSG:6418 ft, NAVD88; planning-level\nprobe,easting_ft,northing_ft,model_ground_ft,depth_ft,resistivity_at_depth";
  first.top_ft.forEach((t, l) => { out += `,L${l + 1}_${t}_${first.bot_ft[l]}ft`; });
  out += "\n";
  for (const p of pins) out += [csvCell(p.name), p.x.toFixed(2), p.y.toFixed(2), Number.isFinite(p.ground_ft) ? p.ground_ft.toFixed(2) : "", p.depth_ft.toFixed(1), p4(p.value), ...p.model.map(v => p4(v))].join(",") + "\n";
  return out;
}
