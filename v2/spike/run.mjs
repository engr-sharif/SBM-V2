// Spike harness: serve v2/spike over http, open it on each backend, measure, photograph.
import http from "node:http"; import fs from "node:fs"; import path from "node:path";
import { fileURLToPath } from "node:url"; import { createRequire } from "node:module";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const { chromium } = createRequire(path.resolve(HERE, "../../test/x.js"))("playwright");
const MIME = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".json": "application/json", ".jpg": "image/jpeg" };
const srv = http.createServer((q, s) => { const f = path.join(HERE, decodeURIComponent(q.url.split("?")[0]).replace(/^\/$/, "/index.html"));
  fs.readFile(f, (e, d) => { if (e) { s.writeHead(404); s.end(); return; } s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" }); s.end(d); }); });
await new Promise(r => srv.listen(0, r)); const base = "http://localhost:" + srv.address().port + "/";
const exe = fs.existsSync("/opt/pw-browsers/chromium") ? fs.readdirSync("/opt/pw-browsers").includes("chromium") && undefined : undefined;
const modes = (process.argv[2] || "webgpu,gl").split(",");
const out = {};
for (const mode of modes) {
  // WebGPU draws nothing in headless Chromium here; it needs a window (run under xvfb-run)
  const args = mode === "webgpu" ? ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--ignore-gpu-blocklist", "--no-sandbox"] : ["--use-angle=swiftshader", "--ignore-gpu-blocklist"];
  const b = await chromium.launch({ args, headless: false, executablePath: "/opt/pw-browsers/chromium" }); const p = await b.newPage({ viewport: { width: 1440, height: 900 } });
  const logs = []; p.on("console", m => logs.push(m.text())); p.on("pageerror", e => logs.push("PAGEERROR " + e.message));
  try {
    await p.goto(base + "?" + (mode === "gl" ? "gl&" : "") + (process.argv[3] || ""));
    await p.waitForFunction("window.READY === true", null, { timeout: 180000 });
    const r = await p.evaluate(async () => { const o = await SP.orbit(24, 0.02); const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];
      return { backend: SP.backend, T: SP.T, patches: o.patches, tris: med(o.tris), wallMed: +med(o.wall.slice(4)).toFixed(1), cpuMed: +med(o.cpu.slice(4)).toFixed(2) }; });
    const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];
    const tm = await p.evaluate(() => SP.timed(12, 0.02)); r.gpuFrameMs = +med(tm).toFixed(1);
    const pr = await p.evaluate(() => SP.probe()); r.probe = { lit: pr.lit, mean: pr.mean, colours: pr.colours };
    fs.writeFileSync(path.join(HERE, "probe_" + mode + ".png"), Buffer.from(pr.url.split(",")[1], "base64"));
    out[mode] = r; await p.screenshot({ path: path.join(HERE, "shot_" + mode + ".png") });
    // near, low view
    const r2 = await p.evaluate(async () => { Object.assign(SP.cam, { x: 6371300, y: 2129000, z: 1380, el: 0.25, r: 600 }); const o = await SP.orbit(24, 0.02); const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];
      return { patches: o.patches, tris: med(o.tris), wallMed: +med(o.wall.slice(4)).toFixed(1), cpuMed: +med(o.cpu.slice(4)).toFixed(2) }; });
    const tm2 = await p.evaluate(() => SP.timed(12, 0.02)); r2.gpuFrameMs = +med(tm2).toFixed(1);
    out[mode].near = r2; await p.screenshot({ path: path.join(HERE, "shot_" + mode + "_near.png") });
  } catch (e) { out[mode] = { error: String(e).slice(0, 300), logs: logs.slice(-12) }; }
  if (out[mode] && !out[mode].error) out[mode].logs = logs.filter(l => !/DevTools/.test(l)).slice(0, 8);
  await b.close();
}
console.log(JSON.stringify(out, null, 1)); srv.close();
