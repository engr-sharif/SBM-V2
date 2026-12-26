// The legend on the view: what the colours on it mean, for the layers that are
// on.
//
// The panel has every layer's legend under its row, and is often shut or
// scrolled elsewhere; this is the ones being looked at, in one small card over
// the scale bar. Its scales and symbols are the panel's own (made by the same
// functions, marked by the same reading at the pointer), so the two cannot
// come apart. The card is glass to the pointer — the view goes on under it —
// all but its heading, which folds it away.

import { colourOf, tinted, type Class } from "./classes.ts";
import { plain } from "./presets.ts";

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
};
export type LegendCard = { el: HTMLElement; render(layers: LegendLayer[]): void };

export function attachLegend(d: LegendDeps): LegendCard {
  const box = document.createElement("aside");
  box.id = "legend";
  box.className = "glass";
  box.setAttribute("aria-label", "Legend");
  const head = document.createElement("button");
  head.type = "button";
  head.title = "The colours of the layers that are on";
  const chev = document.createElement("span");
  chev.className = "chev";
  const count = document.createElement("em");
  head.append(chev, "Legend", count);
  const body = document.createElement("div");
  body.className = "body";
  body.id = "legendBody";
  head.setAttribute("aria-controls", body.id);
  box.append(head, body);
  // beside the panel in the page, so that where it stands can follow the panel's being open
  document.getElementById("layers")!.after(box);

  let shut = false, drawn = "", last: LegendLayer[] = [];
  try { shut = localStorage.getItem(KEY) === "shut"; } catch { /* open, as it comes */ }
  const fold = () => { head.setAttribute("aria-expanded", String(!shut)); body.hidden = shut; };
  head.onclick = () => {
    shut = !shut;
    try { if (shut) localStorage.setItem(KEY, "shut"); else localStorage.removeItem(KEY); } catch { /* not kept */ }
    fold();
    drawn = "";
    render(last);
  };

  /** As many of the layers as the card has room for, and how many it has not: the rest are in the panel. */
  const fit = () => {
    const rows = [...body.querySelectorAll<HTMLElement>(".lay")];
    for (const r of rows) r.hidden = false;
    const more = body.querySelector<HTMLElement>(".more")!;
    more.hidden = true;
    let left = 0;
    while (body.scrollHeight > body.clientHeight + 1 && left < rows.length - 1) {
      left++;
      rows[rows.length - left]!.hidden = true;
      more.hidden = false;
      more.textContent = `and ${left} more`;
    }
  };
  const render = (layers: LegendLayer[]) => {
    last = layers;
    const say = layers.filter(says), lead = d.lead?.() ?? null;
    const many = say.length + (lead ? 1 : 0);
    box.hidden = !many;
    count.textContent = shut && many ? String(many) : "";
    if (shut || !many) { if (!many) { body.replaceChildren(); drawn = ""; } return; }
    // built again only when what it says is another thing: a mark the pointer is moving stays where it is
    const now = JSON.stringify([innerHeight, box.offsetParent !== null, lead?.key ?? "", say.map(l => [l.id, l.classes, l.away, l.tints, l.values])]);
    if (now === drawn) return;
    drawn = now;
    const more = document.createElement("p");
    more.className = "more";
    body.replaceChildren(...(lead ? [lead.el] : []), ...say.map(l => {
      const lay = document.createElement("div");
      lay.className = "lay";
      lay.dataset.layer = l.id;
      const name = document.createElement("b");
      name.textContent = plain(l.label);
      if (says(l) === "scale") { lay.append(name, d.scale(l.id, l.values!)); return lay; }
      const classes = shownClasses(l);
      const look = (i: number) => d.swatch(tinted(l.classes[i]!, l.tints.find(t => t[0] === i)?.[1]));
      // one class is the layer: its symbol stands before its name
      if (classes.length === 1) { const s = document.createElement("i"); s.innerHTML = look(classes[0]!); lay.classList.add("one"); lay.append(s, name); return lay; }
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
      lay.append(name, key);
      return lay;
    }), more);
    fit();
  };
  addEventListener("resize", () => render(last));
  // (a drawer across the foot of the view takes this card's place, and gives it back)
  new MutationObserver(() => render(last)).observe(document.body, { attributes: true, attributeFilter: ["class"] });
  fold();
  box.hidden = true;
  return { el: box, render };
}
