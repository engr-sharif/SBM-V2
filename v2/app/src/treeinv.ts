// The trees as an inventory: a least height, how many of each form are shown,
// and the table of them.
//
// The least height is the engine's (`set_tree_least`): a tree under it is not
// drawn, casts nothing and is not picked, and the counts and the table are of
// the same trees. It is kept between visits, and while it is in force the
// Trees row says so, whether or not its strip is open.

import type { Engine } from "./pkg/sbmm_web.js";
import { inHand } from "./settle.ts";

const KEY = "sbv2.trees.v1";
export type Stand = { least: number; trees: number; tallest: number; /** Broadleaf, conifer, brush. */ shown: [number, number, number] };

const n = (v: number) => v.toLocaleString("en-US");
/** A least height as it was kept: whole feet, none for anything that is not one. */
export const readLeast = (text: string | null): number => { const v = Math.round(Number(text)); return Number.isFinite(v) && v > 0 && v < 400 ? v : 0; };
export const total = (s: Stand): number => s.shown.reduce((a, b) => a + b, 0);
/** The end of the Trees row: how many are shown, and over what height where that is not all of them. */
export const rowSaid = (s: Stand): string => (s.least > 0 ? `≥ ${s.least} ft · ${n(total(s))}` : n(s.trees));
/** The trees shown, by form. */
export const formsSaid = (s: Stand): string => `${n(s.shown[0])} broadleaf · ${n(s.shown[1])} conifer · ${n(s.shown[2])} brush`;

export type TreeInventory = {
  /** What the trees are now, or null until their table is here. */
  stand(): Stand | null;
  /** The filter, the counts and the table, for the row's strip: one element, kept. */
  controls(): HTMLElement;
  setLeast(ft: number): void;
};

export function attachTrees(engine: Engine, kick: () => void, render: () => void, say: (text: string, ms?: number) => void): TreeInventory {
  let least = 0;
  try { least = readLeast(localStorage.getItem(KEY)); } catch { /* every tree */ }
  if (least) engine.set_tree_least(least);

  let was: { s: Stand | null; least: number } | null = null;
  const stand = (): Stand | null => {
    // (counted again only when the height, or the table's being here, has changed)
    if (was?.s && was.least === least) return was.s;
    const t = engine.tree_stand();
    was = { s: t ? (JSON.parse(t) as Stand) : null, least };
    return was.s;
  };

  const box = document.createElement("div");
  box.className = "worked trees";
  const line = document.createElement("label");
  line.className = "least";
  const range = document.createElement("input");
  range.type = "range";
  range.min = "0";
  range.setAttribute("aria-label", "Least height of the trees shown, feet");
  const out = document.createElement("output");
  out.title = "Canopy over bare earth, from lidar: an inventory of crowns, not a count of stems. The power poles and wires the lidar has as well are not in it";
  const forms = document.createElement("span");
  forms.className = "forms";
  const foot = document.createElement("div");
  foot.className = "opts";
  const csv = document.createElement("button");
  csv.type = "button";
  csv.className = "here";
  csv.textContent = "CSV";
  csv.title = "The trees shown as a table: where each stands, its height, its crown, its form, its ground, and which survey found it";
  line.append("Least height", range);
  foot.append(forms, csv);
  box.append(line, out, foot);

  const paint = () => {
    const s = stand();
    range.disabled = csv.disabled = !s;
    if (!s) { out.textContent = "Loading the trees"; return; }
    range.max = String(Math.ceil(s.tallest));
    if (!inHand(range)) range.value = String(least);
    range.setAttribute("aria-valuetext", least > 0 ? `${least} feet and over` : "every tree");
    out.textContent = least > 0 ? `≥ ${least} ft · ${n(total(s))} of ${n(s.trees)}` : `Every tree · ${n(s.trees)}`;
    forms.textContent = formsSaid(s);
    csv.disabled = !total(s);
  };
  const self: TreeInventory = {
    stand,
    controls() { paint(); return box; },
    setLeast(ft) {
      least = readLeast(String(ft));
      engine.set_tree_least(least);
      try { if (least) localStorage.setItem(KEY, String(least)); else localStorage.removeItem(KEY); } catch { /* not kept */ }
      kick();
      render();
      paint();
    },
  };
  range.oninput = () => self.setLeast(Number(range.value));
  csv.onclick = () => {
    const s = stand();
    if (!s || !total(s)) { say("No tree is shown.", 4000); return; }
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([engine.tree_csv()], { type: "text/csv" }));
    a.download = `sbmm_trees${least ? `_${least}ft_and_over` : ""}.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 2000);
    say(`${n(total(s))} trees written.`);
  };
  return self;
}
