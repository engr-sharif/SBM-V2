// The offline copy: the hosted app kept on this device, to open with no signal.
//
// Until a copy is asked for this worker answers nothing — every request goes
// to the network as if it were not here. Once one is kept:
//
//   a chunk of the pack   the copy first. Chunks are named by their content, so
//                         one that is kept is right for ever, and a newer
//                         build only fetches the chunks that changed.
//   anything else here    the network first, the kept one when there is no
//                         network: a deployed change wins the moment it can
//                         be reached (the page, its scripts, the pack's index).
//
// The page does the keeping (src/offline.ts: it has the pack's index, and a
// copy of 135 MB is longer than one event of a worker may run); this only
// answers from what was kept. The kept page is a whole build and is replaced
// only as a whole, by the page, when asked: passing traffic is never written
// into it, so it cannot become half of one build and half of another. A chunk
// fetched in passing IS kept — it is named by what it holds.
//
// The caches are named for where this copy of the app is served from, so two
// copies under one origin (a site and a preview of it) do not share or clear
// each other's.

const BASE = new URL("./", self.location.href).pathname;
const [SHELL, PACK, META] = ["shell", "pack", "meta"].map(n => `sbv2-${n}-v2:${BASE}`);
/** Whether a copy is kept: null until it has been read (a worker is started cold for a page's first request). */
let have = null;
/** The record of the copy, if one is kept (asking must not make the cache it would be in). */
const record = async () => ((await caches.has(META)) ? (await caches.open(META)).match("kept") : undefined);
// (what is read is only taken if nothing has said otherwise while it was being read; storage that cannot be read is no copy)
const kept = async () => {
  if (have === null) {
    let v = false;
    try { v = !!(await record()); } catch { v = false; }
    if (have === null) have = v;
  }
  return have;
};
kept();

const isChunk = u => /\/pack\/[0-9a-f]{16}\.bin$/.test(u.pathname);

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", e => e.waitUntil(self.clients.claim()));

self.addEventListener("fetch", e => {
  const u = new URL(e.request.url);
  if (e.request.method !== "GET" || u.origin !== self.location.origin || !u.pathname.startsWith(BASE) || have === false) return;
  // whatever goes wrong in here, the request is still answered the way it would be without a worker
  e.respondWith(answer(e.request, u).catch(() => fetch(e.request)));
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
  try {
    return await fetch(req);
  } catch (err) {
    const shell = await caches.open(SHELL);
    // a folder's own address is its index.html
    const hit = (await shell.match(u.pathname)) ?? (u.pathname.endsWith("/") ? await shell.match(u.pathname + "index.html") : undefined);
    if (hit) return hit;
    throw err;
  }
}

// the page says when a copy has been kept or let go: a worker that had read "none" would go on answering nothing
self.addEventListener("message", e => {
  const m = e.data ?? {};
  if (m.type === "kept") have = true;
  else if (m.type === "dropped") have = false;
  e.source?.postMessage({ type: "heard", have });
});
