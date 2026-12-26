// Any layer as a file.
//
// A layer's row carries Export: GeoJSON in State Plane feet (EPSG:6418) or in
// longitude and latitude, and a release-12 drawing with a CAD layer a
// class. The engine writes them (`layer_export`, from the geometry it holds and
// the attributes the pack carries, the same row a card shows); this fetches the
// attributes, and — for a layer whose geometry has not arrived — switches it on
// until it has, then leaves it as it was. A layer of numbers on a grid leaves as
// the grid it already has (an ASCII grid, its projection and what it is, one
// zip); one with none to give, or nothing to write, says so.

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import { whyOf } from "./load.ts";

export type Out = "geojson" | "geojson-6418" | "dxf";
type L = { id: string; label: string; on: boolean; opacity: number; loaded: boolean; props: string | null; values: unknown; worked: string | null; trees: number | null; solids: number | null; sheet: number | null };

/** A file name for a layer: its label in plain characters (the engine's `layerout::file_stem`). */
export function fileStem(label: string): string {
  const s = label.replace(/[^A-Za-z0-9-]/g, "_").toLowerCase().split("_").filter(Boolean).join("_");
  return s || "layer";
}
/** The file each kind of export is saved as. */
export function fileName(label: string, what: Out): string {
  return `${fileStem(label)}_${what === "geojson" ? "wgs84.geojson" : what === "geojson-6418" ? "stateplane_6418.geojson" : "stateplane.dxf"}`;
}

const layersOf = (engine: Engine) => (JSON.parse(engine.layers()) as { layers: L[] }).layers;

/** A layer as a file's text: its geometry fetched first if it has not arrived (the layer is left on or off as it was). */
export async function layerText(engine: Engine, stream: Stream, kick: () => void, id: string, what: Out): Promise<{ text: string; name: string; why?: string }> {
  const l = layersOf(engine).find(x => x.id === id);
  if (!l) return { text: "", name: "", why: "There is no such layer." };
  const name = fileName(l.label.replace(/\s*\(\d+\)$/, ""), what);
  if (l.trees !== null) return { text: "", name, why: `${l.label} is a table of trees, not linework: its table leaves as CSV.` };
  if (l.solids !== null) {
    // (what EA drew of a fence or a pole is a layer of its own, and leaves from there)
    const drawn = { "base/fences": "design/gis_fence", "base/poles": "design/gis_util" }[id], from = drawn && layersOf(engine).find(x => x.id === drawn);
    return { text: "", name, why: `${l.label} are drawn standing, not as linework${from ? `: EA's own are in the layer ${from.label.replace(/\s*\(\d+\)$/, "")}` : ""}.` };
  }
  if (l.sheet !== null) return { text: "", name, why: `${l.label} is a surface, not linework: it leaves as a grid.` };
  if (!l.loaded) {
    engine.set_layer(id, true, l.opacity);
    kick();
    const t0 = performance.now();
    while (!layersOf(engine).find(x => x.id === id)?.loaded) {
      if (performance.now() - t0 > 60000) { engine.set_layer(id, l.on, l.opacity); kick(); return { text: "", name, why: `${l.label}: its geometry did not arrive.` }; }
      await new Promise(r => setTimeout(r, 120));
      kick();
    }
    if (!l.on) { engine.set_layer(id, false, l.opacity); kick(); }
  }
  let props = "";
  if (l.props) {
    // (a file with the shapes and none of what they are is not the layer: none is written)
    try {
      const bytes = await stream.fetchChunk(l.props);
      if (bytes) { props = new TextDecoder().decode(bytes); JSON.parse(props); }
    } catch (e) { return { text: "", name, why: `${l.label.replace(/\s*\(\d+\)$/, "")} was not written: its attributes did not load. ${whyOf(e)}.` }; }
  }
  const text = engine.layer_export(id, what, props);
  if (!text) return { text: "", name, why: what === "geojson" ? `${l.label}: the pack does not say where the site is on the earth.` : `${l.label} has nothing to write.` };
  return { text, name };
}

const save = (name: string, data: BlobPart, type: string) => {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([data], { type }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
};

/** A layer's Export, for its row's strip: three buttons, or for a layer of values its grid. */
export function exportRow(engine: Engine, stream: Stream, kick: () => void, say: (text: string, ms?: number) => void, l: L, grid: (id: string) => { name: string; bytes: Uint8Array } | null): HTMLElement {
  const out = document.createElement("div");
  out.className = "out lout";
  out.dataset["layer"] = l.id;
  const span = document.createElement("span");
  span.textContent = "Export";
  out.append(span);
  const button = (label: string, title: string, go: () => void | Promise<void>) => {
    const b = document.createElement("button");
    b.textContent = label;
    b.title = title;
    b.onclick = async e => { e.preventDefault(); b.disabled = true; try { await go(); } finally { b.disabled = false; } };
    out.append(b);
  };
  if (l.values || l.worked || l.sheet !== null) {
    button("Grid", "As a grid for a GIS: an ESRI ASCII grid, its projection and what it is, in one zip", () => {
      const g = grid(l.id);
      if (!g) { say(`${l.label.replace(/\s*\(\d+\)$/, "")} has no grid to give: it is drawn from the pack's picture of it.`, 5000); return; }
      save(g.name, g.bytes as BlobPart, "application/zip");
    });
    return out;
  }
  for (const [what, label, title, type] of [["geojson-6418", "GeoJSON", "GeoJSON in State Plane feet, EPSG:6418, every attribute with each feature", "application/geo+json"], ["geojson", "WGS84", "GeoJSON in longitude and latitude (WGS84)", "application/geo+json"], ["dxf", "DXF", "A drawing (DXF R12) in State Plane feet, a CAD layer a class, for AutoCAD or Civil 3D", "application/dxf"]] as const) {
    button(label, title, async () => {
      const r = await layerText(engine, stream, kick, l.id, what);
      if (r.why) { say(r.why, 5000); return; }
      save(r.name, r.text, type);
    });
  }
  return out;
}
