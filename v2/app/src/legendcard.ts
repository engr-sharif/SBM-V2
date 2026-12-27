// On the map: what is on, and what its colours mean.
//
// One small card over the scale, always the same place: every layer that is
// on, with its legend; × takes it off, its name opens the header it lives
// under. Its scales and symbols are the panel's own (made by the same
// functions, marked by the same reading at the pointer), so the two cannot
// come apart. Its heading folds it.

import { colourOf, tinted, type Class } from "./classes.ts";
import { seatOf } from "./topics.ts";

export type LegendScale = { arrived: boolean; names: string[] };
export type LegendLayer = { id: string; label: string; on: boolean; opacity: number; classes: Class[]; away: number[]; tints: [number, string][]; picture: boolean | null; trees: number | null; solids: number | null; worked: string | null; values: LegendScale | null };

/** What a layer has to say in a legend: its classes in view, its scale, or nothing. A drawing sheet explains itself;
 *  so do a tree, a roof, and a layer that is only names; and what the user has made is listed where it was made. */
export function says(l: LegendLayer): "classes" | "scale" | null {
  if (!l.on || l.opacity <= 0 || l.id === "mywork/features" || l.picture !== null || l.trees !== null || l.solids !== null) return null;
  if (l.values) return !l.values.arrived ? null : l.values.names.length ? "classes" : "scale";
  // worked out on the page, and not worked out yet
  if (l.worked) return null;
  return shownClasses(l).some(i => { const c = l.classes[i]!; return c.stroke || c.fill || c.point; }) ? "classes" : null;
}
/** The classes of a layer that are drawn, by their place in it. */
export const shownClasses = (l: Pick<LegendLayer, "classes" | "away">): number[] => l.classes.flatMap((_, i) => (l.away.includes(i) ? [] : [i]));

const KEY = "sbv2.legend.v1";
export type LegendDeps = {
  swatch(c: Class): string;
  scale(id: string, s: LegendScale): HTMLElement;
  word(name: string): string;
  /** What the legend begins with that is no layer's own: what the holes' columns show (underground.ts). */
  lead?(): { key: string; el: HTMLElement } | null;
  /** Take a layer off; open the panel it is in, at it. */
  off(id: string): void;
  open(id: string): void;
  /** The line at its foot: how what is on differs from the opening map, and the way back (presets.ts). */
  foot: HTMLElement;
};
export type LegendCard = { el: HTMLElement; render(layers: LegendLayer[]): void };

export function attachLegend(d: LegendDeps): LegendCard {
  const box = document.createElement("aside");
  box.id = "legend";
  box.className = "glass";
  box.setAttribute("aria-label", "On the map");
  const head = document.createElement("button");
  head.type = "button";
  head.title = "What is on, and what its colours mean";
  const chev = document.createElement("span");
  chev.className = "chev";
  const count = document.createElement("em");
  const name = document.createElement("b");
  name.textContent = "On the map";
  head.append(name, count, chev);
  const body = document.createElement("div");
  body.className = "body";
  body.id = "legendBody";
  head.setAttribute("aria-controls", body.id);
  box.append(head, body);
  document.getElementById("layers")!.after(box);

  let shut = false, drawn = "", last: LegendLayer[] = [];
  try { const k = localStorage.getItem(KEY); shut = k ? k === "shut" : matchMedia("(max-width: 700px)").matches; } catch { /* open, as it comes */ }
  const fold = () => { head.setAttribute("aria-expanded", String(!shut)); body.hidden = shut; };
  head.onclick = () => {
    shut = !shut;
    try { localStorage.setItem(KEY, shut ? "shut" : "open"); } catch { /* not kept */ }
    fold();
    drawn = "";
    render(last);
  };

  const quit = (l: LegendLayer) => {
    const x = document.createElement("button");
    x.type = "button";
    x.className = "x";
    x.textContent = "×";
    x.title = `Take ${seatOf(l).name} off`;
    x.setAttribute("aria-label", x.title);
    x.onclick = () => d.off(l.id);
    return x;
  };
  const named = (l: LegendLayer) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "nm";
    b.textContent = seatOf(l).name;
    b.title = "Find it in the panel";
    b.onclick = () => d.open(l.id);
    return b;
  };
  const render = (layers: LegendLayer[]) => {
    last = layers;
    // (what the opening map always has on it — names, trees, buildings — is the map, not something on it)
    const on = layers.filter(l => l.on && l.id !== "mywork/features" && !/^base\/(place_names|trees|buildings|fences|poles)$/.test(l.id)), say = on.filter(says), also = on.filter(l => !says(l)), lead = d.lead?.() ?? null;
    const many = on.length;
    box.hidden = !many && !lead && d.foot.hidden;
    count.textContent = many ? String(many) : "";
    if (shut || box.hidden) { if (box.hidden) { body.replaceChildren(); drawn = ""; } return; }
    // built again only when what it says is another thing: a mark the pointer is moving stays where it is
    const now = JSON.stringify([lead?.key ?? "", say.map(l => [l.id, l.label, l.classes, l.away, l.tints, l.values]), also.map(l => [l.id, l.label])]);
    if (now === drawn) return;
    drawn = now;
    const rest = document.createElement("div");
    rest.className = "also";
    for (const l of also) { const s = document.createElement("span"); s.dataset.layer = l.id; s.append(named(l), quit(l)); rest.append(s); }
    body.replaceChildren(...(lead ? [lead.el] : []), ...say.map(l => {
      const lay = document.createElement("div");
      lay.className = "lay";
      lay.dataset.layer = l.id;
      const top = document.createElement("div");
      top.className = "top";
      const name = named(l);
      if (says(l) === "scale") { top.append(name, quit(l)); lay.append(top, d.scale(l.id, l.values!)); return lay; }
      const classes = shownClasses(l);
      const look = (i: number) => d.swatch(tinted(l.classes[i]!, l.tints.find(t => t[0] === i)?.[1]));
      // one class is the layer: its symbol stands before its name
      if (classes.length === 1) { const s = document.createElement("i"); s.innerHTML = look(classes[0]!); lay.classList.add("one"); top.append(s, name, quit(l)); lay.append(top); return lay; }
      top.append(name, quit(l));
      const key = document.createElement("div");
      key.className = "key";
      key.dataset.layer = l.id;
      for (const i of classes) {
        const k = document.createElement("span");
        k.dataset.class = String(i);
        k.dataset.colour = colourOf(tinted(l.classes[i]!, l.tints.find(t => t[0] === i)?.[1]));
        k.innerHTML = look(i);
        k.append(d.word(l.classes[i]!.name) || "—");
        key.append(k);
      }
      lay.append(top, key);
      return lay;
    }), ...(also.length ? [rest] : []), d.foot);
  };
  fold();
  box.hidden = true;
  return { el: box, render };
}
