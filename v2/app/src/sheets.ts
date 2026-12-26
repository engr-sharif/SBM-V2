// A drawing sheet laid out flat: the whole sheet as it was plotted — the plan,
// its title block, its notes and details — in a panel of its own, to read
// closely and to measure on.
//
// On the view a sheet's plan lies on the ground where its registration puts
// it; here the sheet is square to the screen, zoomed with the wheel or a pinch
// and moved with a drag. Each sheet carries how a pixel of it is a place on
// the ground: one affine for the page (plans are drafted turned, so it is
// rarely north up), or one a plan where a sheet draws the same ground twice;
// a sheet of details or notes lies nowhere and says so. So with a tool in
// hand a click on a plan is that tool's click there, snapped to a vertex as
// on the view, and what is made is an ordinary feature — on the view at once,
// and drawn back over the sheet. A click off the plans of a sheet that has
// several, or on a sheet that lies nowhere, is refused in words. Nothing is
// kept of the sheet itself.

import { tried } from "./load.ts";
import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { typingIn } from "./typing.ts";
import { blunt, pointerOf } from "./gesture.ts";

/** Pixel to world feet: `x = a·u + b·v + c`, `y = d·u + e·v + f` (u a column, v a row from the top). */
export type Affine = [number, number, number, number, number, number];
export type View = { name: string; px: [number, number, number, number]; affine: Affine };
export type Sheet = {
  id: string; title: string; set: string; chunk: string; size: [number, number];
  /** The page's own affine; null for a sheet that lies nowhere on the ground. */
  affine: Affine | null;
  /** The plans of a sheet that has several (or one that is only part of the page): each its rectangle of pixels and its affine. */
  viewports: View[];
  /** The layer that is this sheet's plan on the ground, if it has one. */
  layer: string | null;
};
/** Where the picture is in its panel: the pixel of the picture at the panel's top-left, and screen pixels to one of its own. */
export type Pan = { u: number; v: number; k: number };

const apply = (a: Affine, u: number, v: number): [number, number] => [a[0] * u + a[1] * v + a[2], a[3] * u + a[4] * v + a[5]];
const invert = (a: Affine, x: number, y: number): [number, number] => {
  const det = a[0] * a[4] - a[1] * a[3];
  return [(a[4] * (x - a[2]) - a[1] * (y - a[5])) / det, (-a[3] * (x - a[2]) + a[0] * (y - a[5])) / det];
};
const inside = (w: View, u: number, v: number) => u >= w.px[0] && u <= w.px[2] && v >= w.px[1] && v <= w.px[3];

/** The affine a pixel is read through: the plan it falls in where the sheet has plans of its own, else the page's. Null where the pixel is on no plan, or the sheet lies nowhere. */
export function affineAt(s: Sheet, u: number, v: number): Affine | null {
  if (s.viewports.length) return s.viewports.find(w => inside(w, u, v))?.affine ?? null;
  return s.affine;
}
/** A place on the picture as world feet; null where it is no place on the ground. */
export const toWorld = (s: Sheet, u: number, v: number): [number, number] | null => { const a = affineAt(s, u, v); return a ? apply(a, u, v) : null; };
/** Feet of ground to a pixel of the picture (of its first plan); 0 for a sheet that lies nowhere. */
export const feetPerPixel = (s: Sheet): number => { const a = s.viewports[0]?.affine ?? s.affine; return a ? Math.sqrt(Math.abs(a[0] * a[4] - a[1] * a[3])) : 0; };
/** A north-up picture with its corners known (a plan as it is draped) as a sheet. */
export function northUp(id: string, title: string, chunk: string, rect: [number, number, number, number], size: [number, number], layer: string): Sheet {
  return { id, title, set: "", chunk, size, layer, viewports: [], affine: [(rect[2] - rect[0]) / size[0], 0, rect[0], 0, -(rect[3] - rect[1]) / size[1], rect[3]] };
}

/** The whole picture in a panel `w` by `h`, with a little margin. */
export function fit(s: { size: [number, number] }, w: number, h: number): Pan {
  const k = Math.min(w / s.size[0], h / s.size[1]) * 0.96;
  return { k, u: -(w / k - s.size[0]) / 2, v: -(h / k - s.size[1]) / 2 };
}

/** Zoom by `factor` about a place in the panel (`px`, `py`): that place of the picture stays under it. Held between `least` and 12 screen pixels to one of the picture's. */
export function zoomAt(p: Pan, px: number, py: number, factor: number, least: number): Pan {
  const k = Math.min(12, Math.max(least, p.k * factor));
  return { k, u: p.u + px / p.k - px / k, v: p.v + py / p.k - py / k };
}

type Feat = { geometry: { type: string; coordinates: unknown }; properties: { name?: string; tool?: string } };

/** The user's features as SVG over the picture, in the picture's own pixels: once through the page's affine, or once a plan (each kept to its own rectangle) where the sheet has several. `px` is how many picture pixels a screen pixel is. */
export function overlay(s: Sheet, features: Feat[], px: number): string {
  const esc = (t: string) => t.replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]!));
  const draw = (a: Affine): string => {
    const pt = (c: number[]) => { const [u, v] = invert(a, c[0]!, c[1]!); return `${u.toFixed(1)},${v.toFixed(1)}`; };
    let out = "";
    for (const f of features) {
      const g = f.geometry, red = f.properties.tool === "redline";
      const stroke = red ? "#ff4d4d" : "#e08a00", w = (red ? 3 : 2) * px;
      if (g.type === "LineString") out += `<polyline points="${(g.coordinates as number[][]).map(pt).join(" ")}" fill="none" stroke="${stroke}" stroke-width="${w.toFixed(2)}" stroke-linejoin="round" stroke-linecap="round"/>`;
      else if (g.type === "Polygon") out += `<polygon points="${((g.coordinates as number[][][])[0] ?? []).map(pt).join(" ")}" fill="rgba(224,138,0,0.14)" stroke="${stroke}" stroke-width="${w.toFixed(2)}" stroke-linejoin="round"/>`;
      else if (g.type === "Point") {
        const [u, v] = invert(a, (g.coordinates as number[])[0]!, (g.coordinates as number[])[1]!);
        out += `<circle cx="${u.toFixed(1)}" cy="${v.toFixed(1)}" r="${(4 * px).toFixed(2)}" fill="${stroke}" stroke="#1a1a1a" stroke-width="${px.toFixed(2)}"/>`;
        if (f.properties.tool === "text" && f.properties.name) out += `<text x="${(u + 7 * px).toFixed(1)}" y="${(v + 4 * px).toFixed(1)}" font-size="${(13 * px).toFixed(1)}" fill="#111" stroke="#fff" stroke-width="${(3 * px).toFixed(2)}" paint-order="stroke">${esc(f.properties.name)}</text>`;
      }
    }
    return out;
  };
  if (!features.length) return "";
  if (s.viewports.length) {
    return s.viewports.map((w, i) => `<clipPath id="shv${i}"><rect x="${w.px[0]}" y="${w.px[1]}" width="${w.px[2] - w.px[0]}" height="${w.px[3] - w.px[1]}"/></clipPath><g clip-path="url(#shv${i})">${draw(w.affine)}</g>`).join("");
  }
  return s.affine ? draw(s.affine) : "";
}

/** A sketch in hand over the picture: a dashed line through its points (the last is where the pointer aims) and a mark on each one placed. */
export function sketched(s: Sheet, pts: number[][], px: number): string {
  if (!pts.length) return "";
  const draw = (a: Affine): string => {
    const at = pts.map(c => invert(a, c[0]!, c[1]!));
    const line = at.length > 1 ? `<polyline class="sk" points="${at.map(([u, v]) => `${u.toFixed(1)},${v.toFixed(1)}`).join(" ")}" fill="none" stroke="#fff" stroke-width="${(2 * px).toFixed(2)}" stroke-dasharray="${(7 * px).toFixed(2)} ${(5 * px).toFixed(2)}" stroke-linejoin="round" style="paint-order:stroke"/>` : "";
    // every point but the last is one placed; a sketch of one point is that point, placed or aimed at
    const placed = at.length > 1 ? at.slice(0, -1) : at;
    return `<g class="sketch">${line.replace('stroke="#fff"', 'stroke="#1a1a1a"').replace(/stroke-width="([\d.]+)"/, (_, w: string) => `stroke-width="${(Number(w) * 2).toFixed(2)}"`).replace(/ stroke-dasharray="[^"]*"/, "")}${line}${placed.map(([u, v]) => `<rect class="skp" x="${(u - 3.5 * px).toFixed(1)}" y="${(v - 3.5 * px).toFixed(1)}" width="${(7 * px).toFixed(2)}" height="${(7 * px).toFixed(2)}" fill="#fff" stroke="#1a1a1a" stroke-width="${px.toFixed(2)}"/>`).join("")}</g>`;
  };
  if (s.viewports.length) {
    // the plan the sketch began on: its first point says which
    const [u0, v0] = [pts[0]![0]!, pts[0]![1]!];
    const w = s.viewports.find(w => { const [u, v] = invert(w.affine, u0, v0); return u >= w.px[0] && u <= w.px[2] && v >= w.px[1] && v <= w.px[3]; }) ?? s.viewports[0]!;
    return draw(w.affine);
  }
  return s.affine ? draw(s.affine) : "";
}

export type Sheets = {
  /** Lay a sheet out flat: by its layer on the ground (`design/sheet_c_106`) or by its number (`C-106`). False if there is no such sheet. */
  open(which: string): Promise<boolean>;
  close(): void;
  /** What was made has changed: it is drawn over the sheet again. */
  refresh(): void;
  /** Every sheet there is to lay out. */
  list(): Promise<Sheet[]>;
  said(): { open: boolean; id: string; title: string; k: number; ft_px: number; drawn: number; placed: boolean; plans: number; size: [number, number] };
  /** A place in the panel (pixels from its top-left) as world feet; null with no sheet open, or where the sheet is no place on the ground. */
  worldAt(px: number, py: number): [number, number] | null;
};

export function attachSheets(engine: Engine, stream: Stream, kick: () => void, tools: { active(): boolean; clickWorld(x: number, y: number, reach: number): void; moveWorld(x: number, y: number, reach: number): void; finish(): void; say(text: string, ms?: number): void }): Sheets {
  const box = document.createElement("aside");
  box.id = "sheet";
  box.className = "glass";
  box.hidden = true;
  box.setAttribute("aria-label", "A drawing sheet, laid out flat");
  box.innerHTML =
    `<header><select class="which" aria-label="Which sheet"></select><span class="what"></span>` +
    `<button class="out" title="Smaller (−)" aria-label="Smaller">−</button><button class="in" title="Larger (+)" aria-label="Larger">+</button>` +
    `<button class="fit" title="The whole sheet">Fit</button>` +
    `<button class="wide" title="Give the sheet the width of the view, or half of it again" aria-pressed="false">Wide</button>` +
    `<button class="go" title="Where this sheet's plan lies on the ground: the view goes there, with the plan on">On the ground</button>` +
    `<button class="close" aria-label="Close">×</button></header>` +
    `<div class="pane" tabindex="0"><canvas></canvas><svg xmlns="http://www.w3.org/2000/svg" preserveAspectRatio="none"></svg></div>`;
  document.body.append(box);
  const q = <T extends Element>(s: string) => box.querySelector<T>(s)!;
  const [which, what, pane, cv, svg, go] = [q<HTMLSelectElement>(".which"), q<HTMLElement>(".what"), q<HTMLElement>(".pane"), q<HTMLCanvasElement>("canvas"), q<SVGSVGElement>("svg"), q<HTMLButtonElement>(".go")];
  let cur: { sheet: Sheet; bmp: ImageBitmap } | null = null;
  let pan: Pan = { u: 0, v: 0, k: 1 }, least = 0.01, drawn = 0, turn = 0;

  /** Every sheet: the pack's list of whole sheets; in a pack with none, the plans as they are draped. */
  let listed: Promise<Sheet[]> | null = null;
  const list = () => (listed ??= (async () => {
    // (a pack that has the list and could not hand it over just now is asked again next time: the plans as they are
    // draped stand in for this once, and are not kept as the list)
    const has = !!engine.chunk_name("g/sheets");
    const bytes = has ? await stream.fetchChunk("g/sheets").catch(() => null) : null;
    if (bytes) return JSON.parse(new TextDecoder().decode(bytes)) as Sheet[];
    if (has) queueMicrotask(() => { listed = null; });
    type L = { id: string; label: string; picture: boolean | null };
    return (JSON.parse(engine.layers()) as { layers: L[] }).layers.filter(l => l.picture !== null).flatMap(l => {
      const p = engine.picture_of(l.id);
      if (!p) return [];
      const d = JSON.parse(p) as { chunk: string; rect: [number, number, number, number]; size: [number, number] };
      const [id, ...rest] = l.label.split(" · ");
      return [northUp(id ?? l.label, rest.join(" · "), d.chunk, d.rect, d.size, l.id)];
    });
  })());

  // The part of the picture the pane shows is drawn into a canvas the pane's own size: a sheet of twelve
  // megapixels scaled as an element is more than a browser will composite at a close zoom, and a canvas is not.
  const place = () => {
    if (!cur) return;
    const [w, h, dpr] = [pane.clientWidth, pane.clientHeight, Math.min(2, devicePixelRatio || 1)];
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const [iw, ih] = cur.sheet.size;
    // the sheet's paper, then the part of its picture in view (a picture may be transparent where it has nothing)
    const [x0, y0, x1, y1] = [Math.max(0, -pan.u * pan.k), Math.max(0, -pan.v * pan.k), Math.min(w, (iw - pan.u) * pan.k), Math.min(h, (ih - pan.v) * pan.k)];
    if (x1 > x0 && y1 > y0) {
      g.fillStyle = "#efece4";
      g.fillRect(x0, y0, x1 - x0, y1 - y0);
      g.imageSmoothingEnabled = pan.k < 4;
      g.imageSmoothingQuality = "high";
      g.drawImage(cur.bmp, pan.u + x0 / pan.k, pan.v + y0 / pan.k, (x1 - x0) / pan.k, (y1 - y0) / pan.k, x0, y0, x1 - x0, y1 - y0);
    }
    svg.setAttribute("viewBox", `${pan.u} ${pan.v} ${w / pan.k} ${h / pan.k}`);
    const ft = feetPerPixel(cur.sheet) / pan.k, s = cur.sheet;
    what.textContent = !ft ? "not placed on the ground: read only" : `${ft < 1 ? ft.toFixed(2) : ft.toFixed(1)} ft to a pixel${s.viewports.length > 1 ? ` · ${s.viewports.length} plans` : ""}${s.set && s.set !== "Final" ? ` · ${s.set}` : ""}`;
  };
  /** What was made, as it was last drawn: the sketch in hand is drawn over it without asking for it again. */
  let made = "";
  /** The sketch in hand, drawn on the sheet as it is on the ground: its points as they are placed and the line on to the pointer. */
  const sketch = () => {
    if (!cur) return;
    const p: number[] = tools.active() ? Array.from(engine.tool_points() as ArrayLike<number>) : [];
    const pts = Array.from({ length: p.length / 2 }, (_, i) => [p[i * 2]!, p[i * 2 + 1]!]);
    svg.innerHTML = made + sketched(cur.sheet, pts, 1 / pan.k);
  };
  const marks = () => {
    if (!cur) return;
    const fc = JSON.parse(engine.work_export("geojson-6418") || '{"features":[]}') as { features: Feat[] };
    drawn = fc.features.length;
    // lines stay a couple of screen pixels wide whatever the zoom
    made = overlay(cur.sheet, fc.features, 1 / pan.k);
    sketch();
  };
  document.addEventListener("sbv2:tool", () => { if (cur) sketch(); });
  const whole = () => { if (cur) { pan = fit(cur.sheet, pane.clientWidth, pane.clientHeight); least = pan.k / 2; place(); marks(); } };
  const zoom = (px: number, py: number, f: number) => { pan = zoomAt(pan, px, py, f, least); place(); marks(); };
  const at = (e: { clientX: number; clientY: number }): [number, number] => { const r = pane.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const worldAt: Sheets["worldAt"] = (px, py) => (cur ? toWorld(cur.sheet, pan.u + px / pan.k, pan.v + py / pan.k) : null);
  /** How far a vertex is snapped to, feet: nine screen pixels, as on the view. */
  const reach = () => (cur ? (9 * feetPerPixel(cur.sheet)) / pan.k : 0);
  /** Why a place on this sheet is no place on the ground. */
  const nowhere = () => (cur && !cur.sheet.affine && !cur.sheet.viewports.length ? `${cur.sheet.id} lies nowhere on the ground: it is read, not measured on.` : "That is off the plan: a place is measured on a plan of the sheet.");

  pane.addEventListener("wheel", e => { e.preventDefault(); const [x, y] = at(e); zoom(x, y, Math.exp(-e.deltaY * 0.0015)); }, { passive: false });
  // a drag moves the sheet; a press let go where it began is a click — the tool's, if one is in hand
  const held = new Map<number, [number, number]>();
  let moved = 0, spread = 0;
  pane.addEventListener("pointerdown", e => { if (e.pointerType === "mouse" && e.button !== 0) return; held.set(e.pointerId, at(e)); moved = held.size > 1 ? 99 : 0; pane.setPointerCapture(e.pointerId); if (held.size === 2) { const [a, b] = [...held.values()]; spread = Math.hypot(a![0] - b![0], a![1] - b![1]); } });
  pane.addEventListener("pointermove", e => {
    const was = held.get(e.pointerId), now = at(e);
    if (!was) { const w = worldAt(now[0], now[1]); if (w && tools.active()) tools.moveWorld(w[0], w[1], reach()); return; }
    held.set(e.pointerId, now);
    if (held.size === 2) {
      // two fingers: the spread between them is the zoom, about the place between them
      const [a, b] = [...held.values()], d = Math.hypot(a![0] - b![0], a![1] - b![1]);
      if (spread > 0 && d > 0) zoom((a![0] + b![0]) / 2, (a![1] + b![1]) / 2, d / spread);
      spread = d; moved += 9;
      return;
    }
    moved += Math.abs(now[0] - was[0]) + Math.abs(now[1] - was[1]);
    pan = { ...pan, u: pan.u - (now[0] - was[0]) / pan.k, v: pan.v - (now[1] - was[1]) / pan.k };
    place();
  });
  const up = (e: PointerEvent) => {
    const was = held.get(e.pointerId);
    held.delete(e.pointerId);
    // (two fingers lifted are a pinch ended, not a click: `moved` was counted up while they were down)
    // (how far a press may wander and still be a click, and how near a vertex it snaps to, are the pointer's own: a
    // fingertip's are wider than a mouse's or a pencil's on the same sheet)
    const p = pointerOf(e.pointerType);
    if (!was || held.size || moved > 6 * blunt(p) || e.type === "pointercancel" || !tools.active()) return;
    const w = worldAt(...at(e));
    if (w) tools.clickWorld(w[0], w[1], reach() * blunt(p)); else tools.say(nowhere(), 4200);
  };
  pane.addEventListener("pointerup", up);
  // a double-click finishes what is in hand, as it does on the view
  pane.addEventListener("dblclick", e => { if (tools.active()) { tools.finish(); e.preventDefault(); } });
  pane.addEventListener("pointercancel", up);
  // a pointer whose lift the pane never hears of (a menu took it, the panel closed under it) is not still down
  pane.addEventListener("lostpointercapture", e => { held.delete(e.pointerId); });
  pane.addEventListener("keydown", e => { if (e.key === "+" || e.key === "=") zoom(pane.clientWidth / 2, pane.clientHeight / 2, 1.3); else if (e.key === "-") zoom(pane.clientWidth / 2, pane.clientHeight / 2, 1 / 1.3); else return; e.stopPropagation(); });
  q<HTMLButtonElement>(".in").onclick = () => zoom(pane.clientWidth / 2, pane.clientHeight / 2, 1.4);
  q<HTMLButtonElement>(".out").onclick = () => zoom(pane.clientWidth / 2, pane.clientHeight / 2, 1 / 1.4);
  q<HTMLButtonElement>(".fit").onclick = whole;
  // a sheet is wider than it is tall: it can have the view's width, and is fitted to it again
  const wide = q<HTMLButtonElement>(".wide");
  wide.onclick = () => { const on = !box.classList.contains("wide"); box.classList.toggle("wide", on); wide.setAttribute("aria-pressed", String(on)); requestAnimationFrame(whole); };
  go.onclick = () => { const l = cur?.sheet.layer; if (!l || !engine.picture_of(l)) return; engine.set_layer(l, true, 1); if (engine.fly_to_layer(l, 0)) kick(); };
  const close = () => { turn++; held.clear(); box.hidden = true; document.body.classList.remove("sheeted"); cur?.bmp.close(); cur = null; svg.innerHTML = ""; };
  q<HTMLButtonElement>(".close").onclick = close;
  addEventListener("keydown", e => { if (e.key === "Escape" && !box.hidden && !tools.active() && !typingIn(e)) close(); });
  new ResizeObserver(() => { if (cur) { place(); marks(); } }).observe(pane);

  const open: Sheets["open"] = async name => {
    const mine = ++turn;
    const all = await list();
    const sheet = all.find(s => s.layer === name || s.id === name);
    if (!sheet) return false;
    if (!which.options.length) for (const s of all) which.append(new Option(`${s.id} · ${s.title}`, s.id));
    which.value = sheet.id;
    const got = await tried(stream.fetchChunk(sheet.chunk)), bytes = got.v;
    if (mine !== turn) return false;
    let bmp: ImageBitmap | null = null;
    if (bytes) try { bmp = await createImageBitmap(new Blob([bytes as BlobPart])); } catch { /* said below */ }
    if (!bmp) {
      const why = got.why || "What arrived was not whole";
      tools.say(`${sheet.id} did not load: ${why}.`, 6000);
      // (a panel already open on another sheet goes on showing it, and says which that is)
      if (cur) which.value = cur.sheet.id;
      return false;
    }
    if (mine !== turn) { bmp.close(); return false; }
    cur?.bmp.close();
    cur = { sheet: { ...sheet, size: [bmp.width, bmp.height] }, bmp };
    // an affine is in the pixels of the size the list says: a picture of another size is read through it scaled
    if (bmp.width !== sheet.size[0] && sheet.size[0] > 0) {
      const r = sheet.size[0] / bmp.width, scale = (a: Affine): Affine => [a[0] * r, a[1] * r, a[2], a[3] * r, a[4] * r, a[5]];
      cur.sheet.affine = sheet.affine && scale(sheet.affine);
      cur.sheet.viewports = sheet.viewports.map(w => ({ ...w, px: w.px.map(v => v / r) as View["px"], affine: scale(w.affine) }));
    }
    go.hidden = !(sheet.layer && engine.picture_of(sheet.layer));
    box.hidden = false;
    document.body.classList.add("sheeted");
    whole();
    return true;
  };
  which.onchange = () => void open(which.value);

  return {
    open, close, refresh: marks, list, worldAt,
    said: () => ({ open: !box.hidden, id: cur?.sheet.id ?? "", title: cur?.sheet.title ?? "", k: pan.k, ft_px: cur ? feetPerPixel(cur.sheet) / pan.k : 0, drawn, placed: !!cur && (!!cur.sheet.affine || cur.sheet.viewports.length > 0), plans: cur?.sheet.viewports.length ?? 0, size: cur?.sheet.size ?? [0, 0] }),
  };
}
