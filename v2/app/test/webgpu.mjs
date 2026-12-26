// The shaders, as a WebGPU browser takes them: node test/webgpu.mjs
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/webgpu.mjs
//
// The suite (run.mjs) is run on WebGL2 where there is no GPU, and there the
// shaders reach the browser translated. A WebGPU browser reads them as they
// are written and is stricter about it (a derivative taken inside a branch
// that depends on a varying is refused), and a page whose shaders it refuses
// falls back to WebGL2 and goes on working — so nothing else would say. This
// opens the built app on WebGPU, on the software adapter a CI machine has,
// and holds that it IS on WebGPU, that no shader or pipeline was refused, and
// that the ground is drawn — closed, and cut open. Where the browser has no
// WebGPU adapter at all it says so and passes: there is nothing to check
// against. Prints PASS/FAIL lines; any FAIL exits 1.

import { chromium } from "playwright";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DIST = path.resolve(HERE, "../dist/hosted");
const CHROME = process.env.CHROME_BIN || (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);
const GATE_HASH = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.resolve(HERE, "../../../js/gate.js"), "utf8"))[1];
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".bin": "application/octet-stream" };
const srv = http.createServer((q, s) => {
  const f = path.join(DIST, decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html"));
  fs.readFile(f, (e, d) => {
    if (e) { s.writeHead(404); s.end(); return; }
    s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" });
    s.end(d);
  });
});
await new Promise(r => srv.listen(0, r));
const URL_ = `http://localhost:${srv.address().port}/index.html`;

let failed = 0;
const check = (name, ok, detail = "") => { if (!ok) failed++; console.log(`${ok ? "PASS" : "FAIL"} [webgpu] ${name}${detail ? "  " + detail : ""}`); };
const browser = await chromium.launch({ args: ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"], headless: false, executablePath: CHROME });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  await page.addInitScript(h => { try { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, GATE_HASH);
  const said = [];
  page.on("console", m => { if (m.type() === "error" || m.type() === "warning") said.push(m.text()); });
  page.on("pageerror", e => said.push("PAGEERROR " + e.message));
  await page.goto(URL_);
  const adapter = await page.evaluate(async () => { try { return !!(await navigator.gpu?.requestAdapter()); } catch { return false; } });
  if (!adapter) console.log("(this browser has no WebGPU adapter: the shaders are not checked against one here)");
  else {
    await page.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
    await page.evaluate(() => SBV2.settled(120000));
    const boot = await page.evaluate(() => ({ backend: SBV2.backend, fallback: !!SBV2.timings.fallback }));
    check("the app is on WebGPU, not fallen back from it", /WebGpu/.test(boot.backend) && !boot.fallback, boot.backend);
    // a frame of the ground closed, and one with it cut open (the cut is in the ground's own shader)
    const drawn = await page.evaluate(async () => {
      const E = SBV2.engine;
      const lit = () => { const c = document.createElement("canvas"); c.width = 64; c.height = 40; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 64, 40); const d = g.getImageData(0, 0, 64, 40).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] + d[i + 1] + d[i + 2] > 24) n++; return n / (d.length / 4); };
      const closed = lit();
      const [x, y] = E.camera();
      const cut = E.set_cut(x - 300, y - 300, x + 300, y + 300, false, 60);
      const open = lit();
      E.clear_cut();
      return { closed, cut, open };
    });
    check("the ground is drawn, closed and cut open", drawn.closed > 0.5 && drawn.cut && drawn.open > 0.5, `${(drawn.closed * 100).toFixed(0)} % of the view lit closed, ${(drawn.open * 100).toFixed(0)} % cut open`);
    const refused = said.filter(t => /WGSL|ShaderModule|RenderPipeline|Invalid|validation/i.test(t));
    check("no shader or pipeline was refused", refused.length === 0, refused.slice(0, 3).join(" | ").slice(0, 600));
  }
} finally {
  await browser.close();
  srv.close();
}
process.exit(failed ? 1 : 0);
