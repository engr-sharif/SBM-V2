// What an area's volume, or the sections along a line, can be taken against by
// name: a pad kept on one of the user's own areas, or a surface EA has given
// (the pack's list, `g/surfaces`), or the Northwest Pit cap's design once it is here.
//
// A choice is kept as a short word — `pad:<the area's id>`, `ea:<the surface's
// id>`, `cap:<its revision>` — and becomes what the worker's job is told only when it is asked: a pad
// moved since is then taken as it is now, and one that is gone is known to be.

import type { Engine } from "./pkg/sbmm_web.js";

type XY = [number, number];
/** A surface as the pack lists it (`sbmm_core::surface::Listed`). */
export type Listed = { id: string; label: string; chunk: string; bbox: [number, number, number, number]; note: string; short?: string; asked?: boolean; check?: boolean; /** Worked out here, not EA's: the bottom of the waste. */ ours?: boolean };
/** A pad kept on an area of the user's own. */
export type PadOn = { id: number; name: string; ring: XY[]; plan: { z: number; ratio: number; grade_pct: number; grade_dir: number } };
/** The cap design in use: its revision, where it is, and its top as the worker takes a surface. */
export type CapOn = { rev: string; bbox: [number, number, number, number]; top(): Uint8Array };
export type Choice = { value: string; text: string; tip: string; /** Said, and not to be chosen. */ off?: true };
export type Choices = { group: string; list: Choice[] }[];

const WORK = "mywork/features";
const ft1 = (v: number) => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** A bearing as a wind is named: sixteen points. */
export function rose(deg: number): string {
  const P = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
  return P[((Math.round(deg / 22.5) % 16) + 16) % 16]!;
}

/** A pad in a few words: its elevation, and its fall if it has one. */
export const padSaid = (p: PadOn["plan"]): string => `${ft1(p.z)} ft${p.grade_pct ? `, falling ${p.grade_pct} % to ${rose(p.grade_dir)}` : ""}`;

export const boxOf = (pts: XY[]): [number, number, number, number] => pts.reduce<[number, number, number, number]>((b, p) => [Math.min(b[0], p[0]), Math.min(b[1], p[1]), Math.max(b[2], p[0]), Math.max(b[3], p[1])], [Infinity, Infinity, -Infinity, -Infinity]);
const meets = (a: number[], b: number[]) => a[0]! < b[2]! && a[2]! > b[0]! && a[1]! < b[3]! && a[3]! > b[1]!;

/** What there is to choose over a box: every pad kept, and the surfaces of EA's that reach it (null: their list did not come). */
export function choices(pads: PadOn[], listed: Listed[] | null, box: number[], cap: CapOn | null = null): Choices {
  const out: Choices = [
    { group: "A pad", list: pads.map(p => ({ value: `pad:${p.id}`, text: `a pad: ${p.name}`, tip: `Pad on ${p.name} at ${padSaid(p.plan)}` })) },
    { group: "EA", list: !listed ? [{ value: "ea", text: "EA's surfaces did not load", tip: "", off: true as const }] : listed.filter(s => !s.ours && meets(s.bbox, box)).map(s => ({ value: `ea:${s.id}`, text: `EA: ${s.short || s.label.toLowerCase()}`, tip: `${s.note}${s.check ? " · a check on the lidar, not a design" : ""}` })) },
    { group: "In the ground", list: (listed ?? []).filter(s => s.ours && meets(s.bbox, box)).map(s => ({ value: `ea:${s.id}`, text: s.short || s.label.toLowerCase(), tip: s.note })) },
    { group: "Northwest Pit cap", list: cap && meets(cap.bbox, box) ? [{ value: `cap:${cap.rev}`, text: `cap design ${cap.rev} (concept)`, tip: `The top of the cap, ${cap.rev}: a concept` }] : [] },
  ];
  return out.filter(g => g.list.length > 0);
}

/** Is this a choice by name, and not one of the bases read off an area's own edge? */
export const byName = (v: string): boolean => v.startsWith("pad:") || v.startsWith("ea:") || v.startsWith("cap:");

/** What the worker is told of a choice (`against::Against`); null when it is of a pad that is no longer there. */
export function askOf(value: string, pads: PadOn[], cap: CapOn | null = null): Record<string, unknown> | null {
  if (value.startsWith("cap:")) {
    if (!cap || value !== `cap:${cap.rev}`) return null;
    let s = "";
    for (const b of cap.top()) s += String.fromCharCode(b);
    return { heights: btoa(s), name: `cap design ${cap.rev}`, note: "the Northwest Pit cap, a concept" };
  }
  if (value.startsWith("ea:")) return { surface: value.slice(3) };
  const p = pads.find(p => `pad:${p.id}` === value);
  return p ? { name: p.name, pad: { ring: p.ring, ...p.plan } } : null;
}

/** The pads there are now, off the store. */
export function padsNow(engine: Engine): PadOn[] {
  const out: PadOn[] = [];
  (JSON.parse(engine.work()) as { id: number; name: string; pad?: PadOn["plan"] }[]).forEach((f, i) => {
    if (!f.pad) return;
    const flat = engine.ring(WORK, i);
    const ring = Array.from({ length: flat.length / 2 }, (_, k) => [flat[k * 2]!, flat[k * 2 + 1]!] as XY);
    if (ring.length >= 3) out.push({ id: f.id, name: f.name, ring, plan: f.pad });
  });
  return out;
}

/** Put the choices by name after a select's own options, in place of the last ones, and leave what was chosen chosen. */
export function fillChoices(select: HTMLSelectElement, groups: Choices): void {
  const was = select.value;
  for (const g of select.querySelectorAll("optgroup")) g.remove();
  for (const g of groups) {
    const box = document.createElement("optgroup");
    box.label = g.group;
    for (const c of g.list) {
      const o = new Option(c.text, c.value);
      o.title = c.tip;
      o.disabled = !!c.off;
      box.append(o);
    }
    select.append(box);
  }
  select.value = was;
}

/** The cap design in use, once its file is here (it is fetched when any of it is first looked at). */
export function capNow(engine: Engine): CapOn | null {
  if (!(JSON.parse(engine.cap()) as { arrived: boolean }).arrived) return null;
  const flat = engine.cap_limit(), { rev } = JSON.parse(engine.cap_info()) as { rev: string };
  const pts = Array.from({ length: flat.length / 2 }, (_, i) => [flat[i * 2]!, flat[i * 2 + 1]!] as XY);
  return pts.length ? { rev, bbox: boxOf(pts), top: () => engine.cap_top() } : null;
}
