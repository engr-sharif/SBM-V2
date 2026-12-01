// The drainage map for the storm drains as they are taken to be.
//
// The pack carries the map with every storm drain working. A raindrop already
// honours the drains switched out, or a conduit taken as broken; the map did
// not. Here it is worked out again for that state — the worker's `drainage`
// job: the same kernel over the same ground, with the conduit list the state
// leaves — and its four layers take the pack's place: their declarations,
// their geometry and their attributes, in the forms the pack carries them.
// With every drain working again the pack's own come back. Nothing is worked
// out until it is asked for: the map is ten seconds of a worker and half a
// gigabyte of it at the survey's own two feet (a phone works at four).

import type { Engine } from "./pkg/sbmm_web.js";
import type { Stream } from "./stream.ts";
import type { Compute } from "./compute.ts";
import { WORKER_DIED } from "./died.ts";
import { fromBase64 } from "./pack.ts";

export type Drains = { storm: boolean; broken: string[] };
/** The layers a map is: the pack's four. */
export const DRAIN_LAYERS = ["framework/drainage_outlets", "framework/drainage_capture", "framework/drainage_paths", "framework/water_goes"] as const;
/** Said when a map has been put in the pack's place, or the pack's own back: who shows a layer's attributes forgets what it had. */
export const REPLACED = "sbv2:layers-replaced";
/** Said when what the drains are taken to be changes. */
export const WATER = "sbv2:water";

/** A state of the drains as one line that two states can be told apart by. */
export const keyOf = (d: Drains): string => (d.storm ? [...new Set(d.broken)].sort().join(",") : "off");
/** A state of the drains in words. */
export function wordsOf(d: Drains): string {
  if (!d.storm) return "the storm drains left out";
  const n = new Set(d.broken).size;
  return n ? `${n} ${n === 1 ? "conduit" : "conduits"} taken as broken` : "every storm drain working";
}
/** The line under the map's heading: what the map drawn is of, and whether that is what the drains are now taken to be. */
export function lineOf(drawn: Drains, now: Drains, working: boolean): { text: string; ask: string | null } {
  if (working) return { text: `Working the map out for ${wordsOf(now)}…`, ask: null };
  if (keyOf(drawn) === keyOf(now)) return { text: keyOf(drawn) === "" ? "" : `Worked out here for ${wordsOf(drawn)}.`, ask: null };
  return { text: `This map is of ${wordsOf(drawn)}.`, ask: keyOf(now) === "" ? "Put the pack's own back" : `Work it out for ${wordsOf(now)}` };
}

type Got = { cell_ft: number; storm: boolean; broken: string[]; layers: { decl: { id: string; props?: string | null }; geom: string; props: string }[] };
type Decl = { id: string; chunk: string; props?: string | null };

export type DrainLive = {
  /** What the map drawn is of, what the drains are now taken to be, and whether a map is being worked out. */
  state(): { drawn: Drains; now: Drains; working: boolean };
  line(): { text: string; ask: string | null };
  /** Make the map drawn the map of the drains as they are now. The reason, in words, when it cannot be. */
  run(): Promise<string>;
};

export function attachDrainLive(engine: Engine, stream: Stream, compute: Compute, now: () => Drains, after: () => void): DrainLive {
  let drawn: Drains = { storm: true, broken: [] };
  let working = false;
  const enc = new TextEncoder();
  const said = () => { document.dispatchEvent(new CustomEvent(REPLACED)); after(); };

  /** The pack's own four, back in their places. */
  const packs = async (): Promise<string> => {
    const cat = await stream.fetchChunk("catalog");
    if (!cat) return "The pack's catalog could not be read.";
    const decls = (JSON.parse(new TextDecoder().decode(cat)) as { layers: Decl[] }).layers.filter(l => (DRAIN_LAYERS as readonly string[]).includes(l.id));
    for (const d of decls) {
      if (d.props) stream.replace(d.props, null);
      const geom = await stream.fetchChunk(d.chunk);
      if (!geom) return `${d.id}: its geometry could not be read.`;
      engine.replace_layer(JSON.stringify(d), geom, false);
    }
    return "";
  };

  const run = async (): Promise<string> => {
    if (working) return "A map is being worked out.";
    const want = now();
    if (keyOf(want) === keyOf(drawn)) return "";
    working = true;
    after();
    let why = "";
    try {
      if (keyOf(want) === "") why = await packs();
      else {
        // the survey's own 2-ft grid where there is the memory for it; every other node of it on a phone
        // (a device that does not say how much memory it has is asked for 2 ft; if that is more than it gives, 4 ft is asked once)
        const small = matchMedia("(max-width: 600px)").matches || ((navigator as { deviceMemory?: number }).deviceMemory ?? 8) < 4;
        const ask = (cell: number) => compute.run<Got>({ kind: "drainage", storm: want.storm, broken: want.broken, cell });
        const got = small ? await ask(4) : await ask(2).catch((e: unknown) => { if (e instanceof Error && e.message === WORKER_DIED) return ask(4); throw e; });
        for (const l of got.layers) {
          // what the layer says of itself is the pack's words: here it was not worked out when the pack was built, nor for drains all working
          const d = l.decl as { provenance?: string | null };
          if (d.provenance) d.provenance = d.provenance.replace("Worked out when the pack was built", "Worked out here, when asked").replace(" and assumed working", "").replace(/no storm network \(it is not in this build\)/, "the storm network left out") + ` This map: ${wordsOf(want)}${got.cell_ft > 2 ? `, on every other node of the grid (${got.cell_ft} ft)` : ""}.`;
          if (!engine.replace_layer(JSON.stringify(l.decl), fromBase64(l.geom), true)) { why = `${l.decl.id}: there is no such layer to put it in.`; break; }
          if (l.decl.props) stream.replace(l.decl.props, enc.encode(l.props));
        }
      }
      if (!why) drawn = { storm: want.storm, broken: [...want.broken] };
    } catch (e) {
      const w = e instanceof Error ? e.message : String(e);
      why = w.charAt(0).toUpperCase() + w.slice(1);
    }
    working = false;
    said();
    return why;
  };

  document.addEventListener(WATER, () => after());
  return { state: () => ({ drawn, now: now(), working }), line: () => lineOf(drawn, now(), working), run };
}
