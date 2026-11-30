// The layers: the panel that lists them, the chip that names what the pointer
// is on, and the card that says what it is.
//
// Everything here is read from the engine: the catalog declares each layer
// once, and the panel, the chip and the card are three views of it.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";

type Stroke = { color: string; width: number; casing?: number; dash?: [number, number] };
type Symbol = { shape: string; size: number; color: string; outline?: string };
type Class = { name: string; stroke?: Stroke; fill?: string; point?: Symbol; labelled?: boolean };
type Layer = { id: string; group: string; sub: string | null; label: string; on: boolean; opacity: number; loaded: boolean; features: number | null; provenance: string | null; props: string | null; classes: Class[] };
type Tree = { groups: { id: string; label: string }[]; layers: Layer[] };
type Found = { layer: string; label: string; feature: number; name: string; px: number | null; inside: boolean; props: string | null };

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

/** A small picture of how a class is drawn. */
function swatch(c: Class): string {
  const s = c.stroke, p = c.point;
  if (p) {
    const o = p.outline ?? "#10161a";
    const shape = p.shape === "square" || p.shape === "boring" ? `<rect x="5" y="5" width="10" height="10"` : p.shape === "triangle" ? `<path d="M10 4 16 15H4Z"` : p.shape === "diamond" ? `<path d="M10 3 17 10 10 17 3 10Z"` : `<circle cx="10" cy="10" r="5.5"`;
    const hollow = p.shape === "ring" || p.shape === "boring";
    return `<svg viewBox="0 0 20 20" width="18" height="18">${shape} fill="${hollow ? "none" : p.color}" stroke="${hollow ? p.color : o}" stroke-width="${hollow ? 2 : 1.3}"/></svg>`;
  }
  const dash = s?.dash ? ` stroke-dasharray="${s.dash.join(" ")}"` : "";
  const fill = c.fill ? `<rect x="2" y="4" width="16" height="12" rx="2" fill="${c.fill}"/>` : "";
  const line = s ? (c.fill ? `<rect x="2" y="4" width="16" height="12" rx="2" fill="none" stroke="${s.color}" stroke-width="${Math.min(s.width, 2.5)}"${dash}/>` : `<path d="M2 14 8 7 12 12 18 5" fill="none" stroke="${s.color}" stroke-width="${Math.min(s.width, 2.5)}"${dash} stroke-linecap="round" stroke-linejoin="round"/>`) : "";
  return `<svg viewBox="0 0 20 20" width="18" height="18">${fill}${line}</svg>`;
}

export function attachLayers(canvas: HTMLCanvasElement, engine: Engine, stream: Stream, kick: () => void): void {
  const panel = document.getElementById("layers")!;
  const body = panel.querySelector<HTMLElement>(".body")!;
  const toggle = document.getElementById("layersBtn")!;
  const open: Record<string, boolean> = {};

  const render = () => {
    const tree = JSON.parse(engine.layers()) as Tree;
    toggle.hidden = tree.layers.length === 0;
    const onCount = tree.layers.filter(l => l.on).length;
    toggle.querySelector("b")!.textContent = String(onCount);
    body.replaceChildren();
    for (const g of tree.groups) {
      const mine = tree.layers.filter(l => l.group === g.id);
      if (!mine.length) continue;
      const sec = el("section");
      const head = el("button", "group");
      const isOpen = open[g.id] ?? mine.some(l => l.on);
      head.setAttribute("aria-expanded", String(isOpen));
      head.append(el("span", "chev"), el("span", "", g.label), el("em", "", `${mine.filter(l => l.on).length}/${mine.length}`));
      head.onclick = () => { open[g.id] = !isOpen; render(); };
      sec.append(head);
      if (isOpen) {
        let sub: string | null = null;
        for (const l of mine) {
          if (l.sub !== sub) { sub = l.sub; if (sub) sec.append(el("h4", "", sub)); }
          const row = el("label", "row" + (l.on ? " on" : ""));
          const box = el("input");
          box.type = "checkbox";
          box.checked = l.on;
          box.onchange = () => { engine.set_layer(l.id, box.checked, l.opacity); kick(); render(); };
          const sw = el("span", "sw");
          sw.innerHTML = swatch(l.classes[0]!);
          // the count has its own column
          const name = el("span", "name", l.label.replace(/\s*\(\d+\)$/, ""));
          if (l.provenance) row.title = l.provenance;
          row.append(box, sw, name);
          if (l.on && !l.loaded) row.append(el("i", "wait"));
          else if (l.features !== null) row.append(el("em", "", String(l.features)));
          sec.append(row);
          // a layer with several classes shows what each one is
          if (l.on && l.classes.length > 1) {
            const key = el("div", "key");
            for (const c of l.classes) {
              const k = el("span");
              k.innerHTML = swatch(c);
              k.append(c.name || "—");
              key.append(k);
            }
            sec.append(key);
          }
        }
      }
      body.append(sec);
    }
  };
  stream.onLayers = render;
  toggle.onclick = () => { panel.hidden = !panel.hidden; toggle.setAttribute("aria-pressed", String(!panel.hidden)); };
  panel.querySelector<HTMLElement>(".close")!.onclick = () => toggle.click();
  addEventListener("keydown", e => {
    if ((e.key === "l" || e.key === "L") && !e.ctrlKey && !e.metaKey && !(e.target as HTMLElement).matches?.("input, textarea")) toggle.click();
  });
  render();

  // ---- what the pointer is on -------------------------------------------------
  const tip = document.getElementById("tip")!;
  const card = document.getElementById("card")!;
  let at: [number, number] | null = null;
  let asked = false;
  let down: { x: number; y: number; t: number } | null = null;
  const local = (e: PointerEvent): [number, number] => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const find = (x: number, y: number) => JSON.parse(engine.pick_features(x, y)) as Found[];
  const hover = () => {
    asked = false;
    const f = at && !down ? find(at[0], at[1])[0] : undefined;
    // a polygon the pointer is only inside is named on a click, not on every move across it
    if (!f || f.px === null || !at) { tip.hidden = true; canvas.classList.remove("over"); return; }
    tip.hidden = false;
    tip.replaceChildren(el("b", "", f.name || f.label), el("span", "", f.name ? f.label : ""));
    tip.style.transform = `translate(${Math.round(at[0] + 14)}px, ${Math.round(at[1] + 16)}px)`;
    canvas.classList.add("over");
  };
  canvas.addEventListener("pointermove", e => { at = local(e); if (!asked) { asked = true; requestAnimationFrame(hover); } });
  canvas.addEventListener("pointerleave", () => { at = null; tip.hidden = true; });
  canvas.addEventListener("pointerdown", e => { const [x, y] = local(e); down = e.button === 0 ? { x, y, t: e.timeStamp } : null; tip.hidden = true; });
  canvas.addEventListener("pointerup", e => {
    const d = down;
    down = null;
    if (!d) return;
    const [x, y] = local(e);
    // a click, by the events' own clock: not a drag, not a hold
    if (Math.hypot(x - d.x, y - d.y) > 4 || e.timeStamp - d.t > 350) return;
    void show(find(x, y));
  });

  const cache = new Map<string, Record<string, unknown>[]>();
  const propsOf = async (key: string | null, i: number): Promise<Record<string, unknown> | null> => {
    if (!key) return null;
    if (!cache.has(key)) {
      const bytes = await stream.fetchChunk(key);
      if (!bytes) return null;
      cache.set(key, JSON.parse(new TextDecoder().decode(bytes)) as Record<string, unknown>[]);
    }
    return cache.get(key)![i] ?? null;
  };
  const fmt = (v: unknown): string => (typeof v === "number" ? (Number.isInteger(v) ? v.toLocaleString("en-US") : v.toLocaleString("en-US", { maximumFractionDigits: 2 })) : v === null || v === undefined ? "—" : typeof v === "object" ? JSON.stringify(v) : String(v));
  let showing = 0;
  async function show(found: Found[], which = 0): Promise<void> {
    const f = found[which];
    const turn = ++showing;
    if (!f) { card.hidden = true; return; }
    card.hidden = false;
    card.replaceChildren();
    const head = el("header");
    head.append(el("b", "", f.name || f.label), el("span", "", f.label));
    const x = el("button", "close", "×");
    x.onclick = () => { card.hidden = true; };
    head.append(x);
    card.append(head);
    const table = el("dl");
    card.append(table);
    if (found.length > 1) {
      const also = el("footer");
      also.append(el("span", "", "also here"));
      found.forEach((o, i) => {
        if (i === which) return;
        const b = el("button", "", o.name || o.label);
        b.onclick = () => void show(found, i);
        also.append(b);
      });
      card.append(also);
    }
    const p = await propsOf(f.props, f.feature);
    if (turn !== showing || !p) return;
    for (const [k, v] of Object.entries(p)) {
      if (v === null || v === "" || k.startsWith("_")) continue;
      table.append(el("dt", "", k.replace(/_/g, " ")), el("dd", "", fmt(v)));
    }
  }
  addEventListener("keydown", e => { if (e.key === "Escape") card.hidden = true; });
}
