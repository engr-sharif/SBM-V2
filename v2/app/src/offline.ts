// The offline copy: the hosted app kept on this device, to open with no signal.
//
// One button in the "?" panel. The page keeps the copy itself, in the caches
// the service worker (public/sw.js) answers from: the page's own files (the
// build lists them in `shell.json`) and every chunk of the pack (the engine
// names them: it has the index) — about 135 MB — saying how far it has got.
// Until a copy is asked for, the worker answers no request. A copy of an older
// build says so, and updating it fetches only the chunks that changed (they
// are named by their content). The page's own files are kept as a whole build
// and replaced as one: fetched into a cache of their own, and put in the kept
// one's place only once all of them are in hand. The portable build has none
// of this: it is already a folder on the disk.

import type { Engine } from "./pkg/sbmm_web.js";
import { fetchOk, me, newer, sameBuild, shellNow as shellOut, whyOf, type Shell } from "./load.ts";

export type Kept = { when: string; files: number; built: string; stamp: string };

export const mb = (n: number) => `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0)} MB`;
/** What the panel says of a copy: none, kept, or kept but of an older build (`missing` files of this build are not in it; `old`: its page is another build's). */
export function words(kept: Kept | null, missing: number, size: number, old = false): string {
  if (!kept) return `None kept. A copy is the whole app, ${mb(size)}, on this device: it then opens with no signal.`;
  const day = kept.when.slice(0, 10);
  if (missing > 0) return `Kept on ${day}, of an older build: ${missing.toLocaleString("en-US")} of its files have changed.`;
  return old ? `Kept on ${day}, of an older build: the page itself has changed.` : `Kept on ${day}: this opens with no signal.`;
}
/** The caches a copy served from `base` (a path ending in "/") is kept in: the worker's own names. */
export const cachesFor = (base: string) => ({ shell: `sbv2-shell-v2:${base}`, pack: `sbv2-pack-v2:${base}`, meta: `sbv2-meta-v2:${base}` });

export type Offline = { state(): Promise<{ kept: Kept | null; missing: number; old: boolean }>; keep(): Promise<string>; drop(): Promise<void>; said(): string; names(): { shell: string; pack: string; meta: string } };

const AT_ONCE = 6;

/** Add the offline copy to the "?" panel. Nothing is added (and null comes back) where there can be none. */
export function attachOffline(engine: Engine, panel: HTMLElement): Offline | null {
  if (__PORTABLE__ || !("serviceWorker" in navigator) || !("caches" in globalThis) || !/^https?:$/.test(location.protocol)) return null;
  const h = document.createElement("h3");
  h.textContent = "Offline copy";
  const box = document.createElement("div");
  box.className = "offline";
  const line = document.createElement("p");
  const bar = document.createElement("progress");
  bar.hidden = true;
  const go = document.createElement("button"), drop = document.createElement("button");
  drop.textContent = "Remove";
  drop.hidden = true;
  box.append(line, bar, go, drop);
  panel.append(h, box);

  const base = new URL("./", location.href).pathname;
  const N = cachesFor(base);
  let size = 135e6;
  const reg = navigator.serviceWorker.register("./sw.js").then(() => navigator.serviceWorker.ready);
  /** Tell the worker a copy has been kept or let go, and wait until it has heard. */
  const tell = async (type: "kept" | "dropped"): Promise<void> => {
    const r = await reg;
    await new Promise<void>(resolve => {
      const on = (e: MessageEvent<{ type?: string }>) => { if (e.data?.type === "heard") { navigator.serviceWorker.removeEventListener("message", on); resolve(); } };
      navigator.serviceWorker.addEventListener("message", on);
      r.active!.postMessage({ type });
      setTimeout(() => { navigator.serviceWorker.removeEventListener("message", on); resolve(); }, 4000);
    });
  };
  const chunkPaths = () => engine.chunk_files().map(f => `${base}pack/${f}.bin`);
  /** This page's own build's list of its files. A list of another build's — one put up since this page was opened — is
   *  no list of this page's: paired with this page's chunks it would be a copy that is half of each. */
  let list: Shell | null = null;
  const shellNow = async (): Promise<Shell | null> => {
    if (list) return list;
    const s = await shellOut(), us = me();
    if (s && us && !sameBuild(s, us)) { await newer(); return null; }
    return (list = s);
  };
  const record = async (): Promise<Kept | null> => {
    if (!(await caches.has(N.meta))) return null;
    const r = await (await caches.open(N.meta)).match("kept");
    return r ? ((await r.json()) as Kept) : null;
  };
  const state = async () => {
    const kept = await record();
    if (!kept) return { kept, missing: 0, old: false };
    // how many of the chunks this build names are not in the copy, and whether the kept page is this build's
    const have = new Set((await (await caches.open(N.pack)).keys()).map(r => new URL(r.url).pathname));
    const missing = chunkPaths().filter(p => !have.has(p)).length;
    const now = await shellNow();
    return { kept, missing, old: !!now?.stamp && now.stamp !== kept.stamp };
  };
  const show = async () => {
    const { kept, missing, old } = await state();
    line.textContent = words(kept, missing, size, old);
    go.textContent = !kept ? "Keep an offline copy" : missing > 0 || old ? "Update the copy" : "Check again";
    go.disabled = false;
    drop.hidden = !kept;
    bar.hidden = true;
  };
  /** Fetch and keep `paths` in a cache, a few at once; those already kept are left unless `fresh`. */
  const keepAll = async (cache: Cache, paths: string[], fresh: boolean, each: (bytes: number) => void): Promise<void> => {
    let next = 0;
    const one = async () => {
      while (next < paths.length) {
        const p = paths[next++]!;
        if (!fresh && (await cache.match(p))) { each(0); continue; }
        const r = await fetchOk(p, { cache: fresh ? "reload" : "default" });
        await cache.put(p, new Response(r.bytes as BlobPart, { headers: { "content-type": r.type } }));
        each(r.bytes.length);
      }
    };
    await Promise.all(Array.from({ length: AT_ONCE }, one));
  };
  const keep = async (): Promise<string> => {
    go.disabled = true;
    drop.hidden = true;
    // ask the browser not to clear it when the disk runs short; it may say no, and the copy is kept all the same
    try { await navigator.storage?.persist?.(); } catch { /* not offered here */ }
    bar.hidden = false;
    bar.removeAttribute("value");
    let why = "";
    try {
      // (the list on the site is the one asked: a page left open while a newer version was put up is not copied)
      const was = list;
      list = null;
      const now = await shellNow();
      if (!now) { list = was; throw new Error((await newer()) ? "A newer version is out: reload, and keep that one" : "The site could not be reached"); }
      const it = now;
      const shell = [...it.files.map(f => base + f), `${base}shell.json`, `${base}pack/boot.bin`], chunks = chunkPaths();
      const total = shell.length + chunks.length;
      let done = 0, bytes = 0, told = 0;
      const each = (n: number) => {
        done++; bytes += n;
        const t = performance.now();
        if (t - told < 150 && done !== total) return;
        told = t;
        bar.max = total; bar.value = done;
        line.textContent = `Keeping ${done.toLocaleString("en-US")} of ${total.toLocaleString("en-US")} files · ${mb(bytes)} fetched`;
      };
      // the page's own files: a whole build beside the kept one, put in its place only when all of it is here
      const fresh = `${N.shell}:new`;
      await caches.delete(fresh);
      const next = await caches.open(fresh);
      await keepAll(next, shell, true, each);
      // the page and the pack's index have no name of their build's on them: if one was put up while they were being
      // fetched, what is in hand is part of each
      const after = await shellOut();
      if (after && (after.stamp !== it.stamp || after.boot !== it.boot)) { await newer(); throw new Error("A newer version came out while it was being kept: reload, and keep that one"); }
      const pack = await caches.open(N.pack);
      await keepAll(pack, chunks, false, each);
      await caches.delete(N.shell);
      const into = await caches.open(N.shell);
      for (const req of await next.keys()) { const r = await next.match(req); if (r) await into.put(req, r); }
      await caches.delete(fresh);
      // chunks of an older build that this one does not name are let go
      const wanted = new Set(chunks);
      for (const r of await pack.keys()) if (!wanted.has(new URL(r.url).pathname)) await pack.delete(r);
      const meta: Kept = { when: new Date().toISOString(), files: total, built: it.built ?? "", stamp: it.stamp ?? "" };
      await (await caches.open(N.meta)).put("kept", new Response(JSON.stringify(meta), { headers: { "content-type": "application/json" } }));
      await tell("kept");
    } catch (e) {
      why = whyOf(e);
    }
    await show();
    if (why) line.textContent = `The copy is not whole: ${why}. What was fetched is kept; ask again to go on.`;
    return why;
  };
  const letGo = async (): Promise<void> => {
    // the worker first: once it answers nothing, nothing is written back into what is being cleared
    await tell("dropped");
    for (const c of [N.shell, `${N.shell}:new`, N.pack, N.meta]) await caches.delete(c);
    await show();
  };
  go.onclick = () => void keep();
  drop.onclick = async () => { drop.disabled = true; await letGo(); drop.disabled = false; };
  void shellNow().then(j => { if (j?.bytes) size = j.bytes; }).then(show);
  return { state, keep, drop: letGo, said: () => line.textContent ?? "", names: () => N };
}
