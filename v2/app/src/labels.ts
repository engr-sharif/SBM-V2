// Names on the view.
//
// The engine decides which names are shown and where (placement and collision
// are in Rust, the same in plan and in 3D). What it cannot do is set type, and
// a browser can: so for each layer that has names, the page draws every
// distinct name once into one picture — light letters on a dark halo, at the
// screen's own pixel density — and hands the engine the picture with where
// each name is in it.

import type { Engine } from "./pkg/sbmm_web.js";

const FACE = "ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";
/** How a name is set, by the style its class asks for (`catalog::Naming::style`):
 *  the plain names of features; the lake, spaced capitals; water, italic; the
 *  areas of the site; a note written on a drawing; a level of the groundwater. */
type Style = { font: string; fill: string; spacing?: number; upper?: boolean };
export const STYLES: Record<string, Style> = {
  "": { font: `600 11.5px ${FACE}`, fill: "#f4f7f9" },
  lake: { font: `italic 500 13.5px ${FACE}`, fill: "#a8d3e2", spacing: 3, upper: true },
  water: { font: `italic 600 12px ${FACE}`, fill: "#bfe6f5" },
  area: { font: `600 12.5px ${FACE}`, fill: "#eaf1f4", spacing: 0.3 },
  /** A contour of the water table, and the level of the water in a well. */
  contour: { font: `600 11px ${FACE}`, fill: "#c9f1ff" },
  level: { font: `600 11.5px ${FACE}`, fill: "#8fdcff" },
  note: { font: `500 10.5px ${FACE}`, fill: "#d5dee4" },
};
/** CSS pixels: the halo's reach, and the width a picture is wrapped at. */
const HALO = 2.5;
const WRAP = 1024;
const LINE = 18;

/** Layers whose picture is being made. */
const drawing = new Set<string>();

/** Draw the names of every loaded layer that has none drawn yet. Cheap to call often:
 *  the engine is asked each time which names it is missing, so a layer whose
 *  geometry arrives again is named again. */
export function nameLayers(engine: Engine, scale: number, kick: () => void): void {
  for (const id of engine.unnamed()) {
    if (drawing.has(id)) continue;
    const texts = JSON.parse(engine.label_texts(id)) as [string, string][];
    if (!texts.length) continue;
    drawing.add(id);
    void draw(texts, scale)
      .then(a => { if (a) { engine.put_label_atlas(id, a.picture, a.rects, scale); kick(); } })
      .finally(() => drawing.delete(id));
  }
}

/** Set the context to a style; answers the text as that style writes it. */
function set(g: CanvasRenderingContext2D, name: [string, string]): string {
  const t = STYLES[name[1]] ?? STYLES[""]!;
  g.font = t.font;
  g.fillStyle = t.fill;
  // (where a browser cannot space letters the name is only a little narrower)
  if ("letterSpacing" in g) g.letterSpacing = `${t.spacing ?? 0}px`;
  return t.upper ? name[0].toUpperCase() : name[0];
}

async function draw(texts: [string, string][], scale: number): Promise<{ picture: ImageBitmap; rects: Float32Array } | null> {
  const probe = document.createElement("canvas").getContext("2d");
  if (!probe) return null;
  // lay the names out in rows, each in a box a whole number of the picture's pixels across
  const pad = Math.ceil(HALO + 1);
  const rects = new Float32Array(texts.length * 4);
  let [x, y] = [0, 0];
  const h = Math.ceil(LINE * scale);
  for (let i = 0; i < texts.length; i++) {
    const w = Math.ceil((probe.measureText(set(probe, texts[i]!)).width + pad * 2) * scale);
    if (x + w > WRAP * scale && x > 0) { x = 0; y += h; }
    rects.set([x, y, w, h], i * 4);
    x += w;
  }
  const c = document.createElement("canvas");
  c.width = Math.ceil(WRAP * scale);
  c.height = y + h;
  // a picture taller than a GPU will take is a layer with too many names to draw this way
  if (c.height > 4096) return null;
  const g = c.getContext("2d")!;
  g.scale(scale, scale);
  g.textBaseline = "middle";
  g.lineJoin = "round";
  g.lineWidth = HALO * 2;
  g.strokeStyle = "rgba(8, 13, 18, 0.9)";
  for (let i = 0; i < texts.length; i++) {
    const [tx, ty] = [rects[i * 4]! / scale + pad, rects[i * 4 + 1]! / scale + LINE / 2 + 0.5];
    const t = set(g, texts[i]!);
    g.strokeText(t, tx, ty);
    g.fillText(t, tx, ty);
  }
  return { picture: await createImageBitmap(c, { premultiplyAlpha: "none", colorSpaceConversion: "none" }), rects };
}
