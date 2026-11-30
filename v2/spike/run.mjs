// Spike harness: serve v2/ over http, open the engine on each backend, measure, photograph.
// WebGPU draws nothing in headless Chromium on a machine with no GPU: run under xvfb-run.
import http from "node:http"; import fs from "node:fs"; import path from "node:path";
import { fileURLToPath } from "node:url"; import { createRequire } from "node:module";
const HERE = path.dirname(fileURLToPath(import.meta.url)), ROOT = path.resolve(HERE, "..");
const { chromium } = createRequire(path.resolve(HERE, "../../test/x.js"))("playwright");
const MIME = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".json": "application/json", ".jpg": "image/jpeg" };
const srv = http.createServer((q, s) => { const f = path.join(ROOT, decodeURIComponent(q.url.split("?")[0]));
  fs.readFile(f, (e, d) => { if (e) { s.writeHead(404); s.end(); return; } s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" }); s.end(d); }); });
await new Promise(r => srv.listen(0, r)); const base = "http://localhost:" + srv.address().port + "/spike/index.html";
const modes = (process.argv[2] || "webgpu,gl").split(","), out = {};
const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];
const VIEWS = { overview: { x: 6371500, y: 2129200, z: 1400, az: 0.5, el: 0.55, r: 3500 }, near: { x: 6371300, y: 2129000, z: 1380, az: 0.9, el: 0.25, r: 600 }, plan: { x: 6371400, y: 2129100, z: 1380, az: 0, el: 1.5707, r: 900 } };
for (const mode of modes) {
  const args = mode === "webgpu" ? ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--ignore-gpu-blocklist", "--no-sandbox"] : ["--use-angle=swiftshader", "--ignore-gpu-blocklist"];
  const b = await chromium.launch({ args, headless: false, executablePath: "/opt/pw-browsers/chromium" }); const p = await b.newPage({ viewport: { width: 1440, height: 900 } });
  const logs = []; p.on("console", m => logs.push(m.text())); p.on("pageerror", e => logs.push("PAGEERROR " + e.message));
  try {
    await p.goto(base + "?" + (mode === "gl" ? "gl&" : "") + (process.argv[3] || ""));
    await p.waitForFunction("window.READY === true", null, { timeout: 180000 });
    const r = { backend: await p.evaluate(() => SP.backend), boot: await p.evaluate(() => SP.T), views: {} };
    for (const [name, v] of Object.entries(VIEWS)) {
      const s = await p.evaluate(async v => { Object.assign(SP.cam, v); const st = await SP.settle(); const ms = SP.timed(10, 0.004); SHOW(); return { st, ms, probe: SP.probe() }; }, v);
      r.views[name] = { settle: s.st.ms + " ms, " + s.st.files + " files, " + s.st.MB + " MB", patches: s.st.stats[0], tris: s.st.stats[1], cpuMs: +s.st.stats[3].toFixed(2), tiles: [s.st.stats[6], s.st.stats[7]], frameMs: +med(s.ms).toFixed(1), lit: s.probe.lit };
      await p.screenshot({ path: path.join(HERE, "shot_" + mode + "_" + name + ".png") });
    }
    r.net = await p.evaluate(() => SP.net); r.logs = logs.filter(l => !/DevTools|404/.test(l)).slice(0, 6); out[mode] = r;
  } catch (e) { out[mode] = { error: String(e).slice(0, 300), logs: logs.slice(-12) }; }
  await b.close();
}
console.log(JSON.stringify(out, null, 1)); srv.close();
