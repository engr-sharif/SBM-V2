// Names on the view.
//
// The engine decides which names are shown and where (placement and collision
// are in Rust, the same in plan and in 3D). What it cannot do is set type, and
// a browser can: so for each layer that has names, the page draws every
// distinct name once into one picture — light letters on a dark halo, at the
// screen's own pixel density — and hands the engine the picture with where
// each name is in it.

import type { Engine } from "./pkg/sbmm_web.js";

const FONT = "600 11.5px ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";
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
  const tree = JSON.parse(engine.layers()) as { layers: { id: string; loaded: boolean }[] };
  for (const l of tree.layers) {
    if (!l.loaded || drawing.has(l.id)) continue;
    const texts = JSON.parse(engine.label_texts(l.id)) as string[];
    if (!texts.length) continue;
    drawing.add(l.id);
    void draw(texts, scale)
      .then(a => { if (a) { engine.put_label_atlas(l.id, a.picture, a.rects, scale); kick(); } })
      .finally(() => drawing.delete(l.id));
  }
}

async function draw(texts: string[], scale: number): Promise<{ picture: ImageBitmap; rects: Float32Array } | null> {
  const probe = document.createElement("canvas").getContext("2d");
  if (!probe) return null;
  probe.font = FONT;
  // lay the names out in rows, each in a box a whole number of the picture's pixels across
  const pad = Math.ceil(HALO + 1);
  const rects = new Float32Array(texts.length * 4);
  let [x, y] = [0, 0];
  const h = Math.ceil(LINE * scale);
  for (let i = 0; i < texts.length; i++) {
    const w = Math.ceil((probe.measureText(texts[i]!).width + pad * 2) * scale);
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
  g.font = FONT;
  g.textBaseline = "middle";
  g.lineJoin = "round";
  g.lineWidth = HALO * 2;
  g.strokeStyle = "rgba(8, 13, 18, 0.9)";
  g.fillStyle = "#f4f7f9";
  for (let i = 0; i < texts.length; i++) {
    const [tx, ty] = [rects[i * 4]! / scale + pad, rects[i * 4 + 1]! / scale + LINE / 2 + 0.5];
    g.strokeText(texts[i]!, tx, ty);
    g.fillText(texts[i]!, tx, ty);
  }
  return { picture: await createImageBitmap(c, { premultiplyAlpha: "none", colorSpaceConversion: "none" }), rects };
}
