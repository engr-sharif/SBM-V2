// What each place to start from does (start.ts, topics.ts): its layers, its
// view, its header. Everything here is what a button elsewhere already does,
// put together; the layers as they were are one "Back" away.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Past } from "./past.ts";
import type { Presets } from "./presets.ts";
import type { Shell } from "./shell.ts";
import { WATCH } from "./watch.ts";
import type { TopicId } from "./topics.ts";

export type PlaceDeps = {
  engine: Engine; shell: Shell; past: Past; presets: Presets;
  kick(): void;
  walk(): void; tour(): void;
  /** Show a metal down every hole. */
  metal(sym: string): void;
  /** The TEM's ground cut open under the middle of the view. */
  openTem(): void;
  /** The cap design's card. */
  cap(): void;
};

/** The ground as it stands, that a body of data is shown over. */
const SITE = /^base\/(place_names|trees|buildings|fences|poles)$/;
/** The middle of the mine, and how far off it all fits. */
const MINE = [6371900, 2128700] as const;

export function placeRunner(d: PlaceDeps): (id: string) => void {
  const { engine, shell } = d;
  /** Fly there, the place in the middle of what the panel leaves of the view. */
  const look = (x: number, y: number, az: number, el: number, range: number) => {
    const panel = document.getElementById("layers")!, [, , , , , r = 1, ftPx = 1] = engine.camera();
    const aside = (panel.hidden || innerWidth <= 700 ? 0 : panel.offsetWidth / 2) * (ftPx / r) * range, a = (az * Math.PI) / 180;
    engine.fly(x - Math.cos(a) * aside, y + Math.sin(a) * aside, az, el, range, NaN);
    d.kick();
  };
  const show = (name: string, has: (id: string) => boolean) => void d.presets.show(name, has);
  const at: Record<string, () => void> = {
    history: () => { shell.go("history"); look(MINE[0], MINE[1] - 200, 0, 90, 5200); void d.past.open().then(ok => { if (ok) d.past.compare(true, d.past.photos()[0]!.label, "Now"); }); },
    levels: () => { shell.go("levels"); show("Water levels", id => /^base\/place_names$|^invest\/(water_table|monitoring_wells)/.test(id)); look(MINE[0], MINE[1] - 100, 0, 90, 5600); },
    tem: () => { shell.go("tem"); show("TEM model", id => SITE.test(id) || /^invest\/tem_slice$/.test(id)); look(6371560, 2128900, 25, 38, 2400); d.openTem(); },
    metals: () => { shell.go("borings"); show("Metals in the ground", id => /^base\/(place_names|buildings)$|^invest\/(soil_borings_2025|test_pits_2025|soil_ea_mine|ne_borrow|northwest_pile)/.test(id)); d.metal("Hg"); look(6371700, 2128750, 20, 34, 2900); },
    walk: d.walk,
    tour: d.tour,
    fill: () => { shell.go("drainage"); document.dispatchEvent(new CustomEvent(WATCH, { detail: { what: "fill" } })); },
    drains: () => { shell.go("drainage", { group: "drainage/runs" }); show("Where the rain goes", id => /^base\/place_names$|^framework\/(water_goes|accum_streams|storm_cad|storm_nodes)$|^design\/gis_water$/.test(id)); look(MINE[0], MINE[1], 0, 90, 7000); },
    cap: () => { shell.go("design"); d.cap(); document.dispatchEvent(new CustomEvent(WATCH, { detail: { what: "cap" } })); },
    homes: () => { shell.go("design", { group: "design/res" }); d.presets.apply("Residential design"); look(6370800, 2129650, 0, 52, 2300); },
  };
  return id => at[id]?.();
}

/** The layers a header shows when it is pressed and none of its own are on: the lead of each big investigation. */
const LEADS: Partial<Record<TopicId, RegExp>> = { levels: /^invest\/water_table$/, tem: /^invest\/tem_slice$/, borings: /^invest\/soil_borings_2025/ };

/** A header pressed by hand shows its data, and takes it away again when another is pressed — unless a switch was moved
 *  under it meanwhile: then it is the user's, and stays. */
export function leadBy(shell: Shell, rows: () => { id: string; on: boolean }[], set: (id: string, on: boolean) => void): void {
  let lent: { topic: TopicId; id: string; was: string } | null = null;
  const stands = () => JSON.stringify(rows().map(l => l.on));
  let byHand = false;
  document.getElementById("heads")!.addEventListener("click", () => { byHand = true; setTimeout(() => { byHand = false; }); }, true);
  shell.on(now => {
    if (lent && lent.topic !== now) { if (lent.was === stands()) set(lent.id, false); lent = null; }
    const re = LEADS[now];
    if (!byHand || shell.shut || !re || lent) return;
    const all = rows(), lead = all.find(l => re.test(l.id));
    if (!lead || lead.on) return;
    set(lead.id, true);
    lent = { topic: now, id: lead.id, was: stands() };
  });
}
