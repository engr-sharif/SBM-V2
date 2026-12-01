// The offline copy: the hosted app kept on this device, to open with no signal.
//
// Until a copy is asked for this worker answers nothing — every request goes
// to the network as if it were not here. Once one is kept:
//
//   a chunk of the pack   cache first. Chunks are named by their content, so
//                         one that is kept is right for ever, and a newer
//                         build only fetches the chunks that changed.
//   anything else here    network first, the kept one when there is no
//                         network: a deployed change wins the moment it can
//                         be reached (the page, its scripts, the pack's index).
//
// It keeps what it is told to: the page names the pack's chunks (it has the
// index), the build names the page's own files (shell.json). Only this origin.

const SHELL = "sbv2-shell-v1", PACK = "sbv2-pack-v1", META = "sbv2-meta-v1";
const AT_ONCE = 6;
/** Whether a copy is kept: null until it has been read (a worker is started cold for a page's first request). */
let have = null;
/** The record of the copy, if one is kept (asking must not make the cache it would be in). */
const record = async () => ((await caches.has(META)) ? (await caches.open(META)).match("kept") : undefined);
const kept = async () => (have ??= !!(await record()));
kept();

const isChunk = u => /\/pack\/[0-9a-f]{16}\.bin$/.test(u.pathname);

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", e => e.waitUntil(self.clients.claim()));

self.addEventListener("fetch", e => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== self.location.origin || have === false) return;
  e.respondWith(answer(e.request, u));
});

async function answer(req, u) {
  if (!(await kept())) return fetch(req);
  if (isChunk(u)) {
    const pack = await caches.open(PACK);
    const hit = await pack.match(u.pathname);
    if (hit) return hit;
    const r = await fetch(req);
    if (r.ok) pack.put(u.pathname, r.clone());
    return r;
  }
  const shell = await caches.open(SHELL);
  try {
    const r = await fetch(req);
    if (r.ok) shell.put(u.pathname, r.clone());
    return r;
  } catch (err) {
    // a folder's own address is its index.html
    const hit = (await shell.match(u.pathname)) ?? (u.pathname.endsWith("/") ? await shell.match(u.pathname + "index.html") : undefined);
    if (hit) return hit;
    throw err;
  }
}

/** Fetch and keep `paths` (of this origin) in a cache, a few at once; those already kept are left. Returns bytes fetched. */
async function keepAll(cache, paths, fresh, each) {
  let next = 0, bytes = 0;
  const one = async () => {
    while (next < paths.length) {
      const p = paths[next++];
      if (!fresh && (await cache.match(p))) { each(0); continue; }
      const r = await fetch(p, { cache: fresh ? "reload" : "default" });
      if (!r.ok) throw new Error(`${p.split("/").pop()}: ${r.status}`);
      const body = await r.clone().arrayBuffer();
      bytes += body.byteLength;
      await cache.put(p, r);
      each(body.byteLength);
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, one));
  return bytes;
}

const base = () => new URL("./", self.location.href).pathname;

self.addEventListener("message", e => {
  const m = e.data ?? {}, to = e.source;
  const say = o => to?.postMessage(o);
  const work = (async () => {
    if (m.type === "state") {
      const meta = await record();
      say({ type: "state", kept: meta ? await meta.json() : null });
    } else if (m.type === "check") {
      // how many of the chunks this build names are not in the copy: a copy of an older build lacks some
      const pack = await caches.open(PACK);
      const names = new Set((await pack.keys()).map(r => new URL(r.url).pathname));
      say({ type: "checked", missing: m.files.filter(f => !names.has(`${base()}pack/${f}.bin`)).length });
    } else if (m.type === "keep") {
      try {
        const b = base();
        const list = await (await fetch(`${b}shell.json`, { cache: "reload" })).json();
        const shell = [...list.files.map(f => b + f), `${b}shell.json`, `${b}pack/boot.bin`];
        const chunks = m.files.map(f => `${b}pack/${f}.bin`);
        const total = shell.length + chunks.length;
        let done = 0, bytes = 0, told = 0;
        const each = n => { done++; bytes += n; const now = Date.now(); if (now - told > 150 || done === total) { told = now; say({ type: "progress", done, total, bytes }); } };
        await keepAll(await caches.open(SHELL), shell, true, each);
        const pack = await caches.open(PACK);
        await keepAll(pack, chunks, false, each);
        // chunks of an older build that this one does not name are let go
        const wanted = new Set(chunks);
        for (const r of await pack.keys()) if (!wanted.has(new URL(r.url).pathname)) await pack.delete(r);
        const meta = { when: new Date().toISOString(), files: total, built: list.built ?? "" };
        await (await caches.open(META)).put("kept", new Response(JSON.stringify(meta), { headers: { "content-type": "application/json" } }));
        have = true;
        say({ type: "kept", kept: meta, fetched: bytes });
      } catch (err) {
        say({ type: "failed", why: String(err?.message ?? err) });
      }
    } else if (m.type === "drop") {
      have = false;
      for (const c of [SHELL, PACK, META]) await caches.delete(c);
      say({ type: "dropped" });
    }
  })();
  e.waitUntil(work);
});
