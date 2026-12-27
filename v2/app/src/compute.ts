// Analyses, off the page's thread.
//
// A job — where a raindrop goes, say — can take a second, and a frame cannot
// wait a second. Jobs run in a worker (`sbmm-compute`: the kernels and the
// little host round them). The worker is made from a Blob, the one way to
// start a worker that works from a folder on disk as it does from a web host,
// and it has nothing to fetch with there: when a job needs files of the pack
// it asks, and the page — which has a transport either way — hands them over.

import glue from "./pkg-compute/sbmm_compute.js?raw";
import wasmUrl from "./pkg-compute/sbmm_compute_bg.wasm?url";
import { fromBase64, type Transport } from "./pack.ts";
import { fetchOk, LoadError, whyOf, type Kind } from "./load.ts";

/** The worker's own code, after the glue (which defines `wasm_bindgen`). */
const BOOT = `
let C = null;
const waiting = new Map();
const want = file => new Promise((res, rej) => {
  const w = waiting.get(file);
  if (w) w.push({ res, rej }); else { waiting.set(file, [{ res, rej }]); postMessage({ t: "want", file }); }
});
const said = e => String((e && e.message) || e);
onmessage = async e => {
  const m = e.data;
  try {
    if (m.t === "init") {
      await wasm_bindgen({ module_or_path: m.wasm });
      C = new wasm_bindgen.Compute(m.manifest);
      postMessage({ t: "ready" });
    } else if (m.t === "file") {
      const w = waiting.get(m.file) || [];
      waiting.delete(m.file);
      // (what kind of failure it was goes with it: the page says it in its own words)
      for (const x of w) m.bytes ? x.res(m.bytes) : x.rej(Object.assign(new Error("a file did not come"), { load: m.load }));
    } else if (m.t === "fabric") {
      const b = C.fabric(m.which);
      postMessage({ t: "done", id: m.id, result: b }, [b.buffer]);
    } else if (m.t === "run") run(m.id, m.job);
  } catch (err) { postMessage({ t: "broken", why: said(err) }); }
};
async function run(id, job) {
  let h = 0;
  try {
    h = C.start(job);
    for (;;) {
      const s = JSON.parse(C.step(h));
      if (s.state === "need") {
        const got = await Promise.all(s.files.map(async f => [f, await want(f)]));
        for (const [f, b] of got) C.put(f, b);
      } else if (s.state === "more") await new Promise(r => setTimeout(r, 0));
      else if (s.state === "done") { postMessage({ t: "done", id, result: s.result }); break; }
      else throw new Error(s.why);
    }
  } catch (err) {
    // a trap inside the module (it ran out of memory) leaves it unusable: say so, and the page starts another
    const dead = (typeof WebAssembly !== "undefined" && err instanceof WebAssembly.RuntimeError) || /unreachable|out of memory|recursive use|null pointer passed/i.test(said(err));
    postMessage({ t: "fail", id, why: said(err), dead, load: err && err.load });
    if (dead) return;
  }
  try { if (h) C.end(h); } catch (err) { /* the job is over either way */ }
}
`;

type FromWorker = { t: "ready" } | { t: "want"; file: string } | { t: "done"; id: number; result: unknown } | { t: "fail"; id: number; why: string; dead?: boolean; load?: Kind } | { t: "broken"; why: string };

/** What a job that took its worker down with it is refused with. */
import { NO_START, RESTARTED, WORKER_DIED } from "./died.ts";
export { WORKER_DIED };

/** The engine's bytes for the worker: fetched from a host, a script in a folder on disk. */
async function wasmBytes(): Promise<Uint8Array> {
  if (!__PORTABLE__) return (await fetchOk(wasmUrl)).bytes;
  const g = globalThis as { __sbcompute?: string };
  if (!g.__sbcompute) {
    await new Promise<void>((resolve, reject) => {
      const s = document.createElement("script");
      s.src = "./compute.js";
      s.onload = () => resolve();
      s.onerror = () => { s.remove(); reject(new LoadError("folder")); };
      document.head.append(s);
    });
  }
  return fromBase64(g.__sbcompute!);
}

export class Compute {
  /** What jobs have fetched: files, bytes. */
  readonly net = { files: 0, bytes: 0 };
  private worker: Promise<Worker> | null = null;
  private jobs = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();
  private next = 1;

  private transport: Transport;
  private manifest: string;

  constructor(transport: Transport, manifest: string) {
    this.transport = transport;
    this.manifest = manifest;
  }

  /** How many jobs are running. */
  get busy(): number {
    return this.jobs.size;
  }

  /** The worker, started if there is none. */
  private at(): Promise<Worker> {
    // (one that could not be started is not kept: the next job asked for starts another)
    const starting = (this.worker ??= this.start());
    return starting.catch((e: unknown) => { if (this.worker === starting) this.worker = null; throw e; });
  }

  /** Run a job; answers its result. The worker starts the first time one is asked for. */
  async run<T>(job: Record<string, unknown>): Promise<T> {
    const w = await this.at();
    const id = this.next++;
    return new Promise<T>((resolve, reject) => {
      this.jobs.set(id, { resolve: resolve as (v: unknown) => void, reject });
      w.postMessage({ t: "run", id, job: JSON.stringify(job) });
    });
  }

  /** A picture of what the ground is made of, close to (`Engine.put_fabric`). */
  async fabric(which: number): Promise<Uint8Array> {
    const w = await this.at();
    const id = this.next++;
    return new Promise<Uint8Array>((resolve, reject) => {
      this.jobs.set(id, { resolve: resolve as (v: unknown) => void, reject });
      w.postMessage({ t: "fabric", id, which });
    });
  }

  private async start(): Promise<Worker> {
    const wasm = await wasmBytes();
    const url = URL.createObjectURL(new Blob([glue, "\n", BOOT], { type: "text/javascript" }));
    const w = new Worker(url);
    const fail = (why: string) => {
      for (const j of this.jobs.values()) j.reject(new Error(why));
      this.jobs.clear();
      this.worker = null;
      w.terminate();
    };
    return new Promise<Worker>((resolve, reject) => {
      w.onerror = e => { console.error(e.message); reject(new Error(NO_START)); fail(RESTARTED); };
      w.onmessage = (e: MessageEvent<FromWorker>) => {
        const m = e.data;
        if (m.t === "ready") { URL.revokeObjectURL(url); resolve(w); }
        else if (m.t === "want") this.hand(w, m.file);
        else if (m.t === "broken") { console.error(m.why); reject(new Error(NO_START)); fail(NO_START); }
        else {
          const j = this.jobs.get(m.id);
          this.jobs.delete(m.id);
          if (m.t === "done") j?.resolve(m.result);
          else if (m.dead) {
            // the module trapped: nothing more can be asked of this worker. The job is refused in words, any other job
            // with it, and the next one asked for starts a fresh worker
            j?.reject(new Error(WORKER_DIED));
            fail(RESTARTED);
          } else j?.reject(m.load ? new LoadError(m.load) : new Error(whyOf(new Error(m.why))));
        }
      };
      w.postMessage({ t: "init", wasm, manifest: this.manifest });
    });
  }

  /** Hand the worker a file it asked for. (A copy: the page's own stream may be reading the same bytes.) */
  private hand(w: Worker, file: string): void {
    this.transport.get(file).then(
      bytes => { this.net.files++; this.net.bytes += bytes.length; w.postMessage({ t: "file", file, bytes }); },
      (e: unknown) => w.postMessage({ t: "file", file, bytes: null, load: e instanceof LoadError ? e.kind : "away" }),
    );
  }
}
