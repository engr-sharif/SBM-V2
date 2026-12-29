// The browser suite for the V2 app: what only a browser can show.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/run.mjs [webgpu,gl,file]
//
// It opens the built app (dist/hosted over http on each backend, dist/portable
// over file://), drives it with real pointer events and checks the things the
// native tests cannot: that both backends draw, that an idle view draws
// nothing, that the ground follows the hand, and that the page that opens from
// disk streams its data without fetching anything. It prints PASS/FAIL lines
// and a table of timings, and writes screenshots to test/shots/.
//
// WebGPU draws nothing in headless Chromium on a machine with no GPU, so the
// browser is opened with a window: run under xvfb-run.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DIST = path.resolve(HERE, "../dist");
const SHOTS = path.join(HERE, "shots");
fs.mkdirSync(SHOTS, { recursive: true });
const CHROME = process.env.CHROME_BIN || (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);

// the gate's hash, from the one place it lives
const GATE_HASH = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.resolve(HERE, "../../../js/gate.js"), "utf8"))[1];
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".bin": "application/octet-stream" };
// (the server can be taken away, to try the offline copy)
let down = false;
const srv = http.createServer((q, s) => {
  if (down) { q.socket.destroy(); return; }
  const f = path.join(DIST, "hosted", decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html"));
  fs.readFile(f, (e, d) => {
    if (e) { s.writeHead(404); s.end(); return; }
    s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" });
    s.end(d);
  });
});
await new Promise(r => srv.listen(0, r));
const HOSTED = `http://localhost:${srv.address().port}/index.html`;
const PORTABLE = pathToFileURL(path.join(DIST, "portable/index.html")).href;

const ARGS = {
  webgpu: ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"],
  gl: ["--use-angle=swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"],
};
const modes = (process.argv[2] || "webgpu,gl,file").split(",");
let failed = 0;
const table = {};
// a step that waits for something that never comes would otherwise use up the whole job and say nothing: with no check for
// this long (the longest step of a slow machine is under three minutes), the suite says after which one it stopped, and stops
const STUCK_MS = 12 * 60e3;
let said = Date.now(), last = "the start";
setInterval(() => { if (Date.now() - said > STUCK_MS) { console.log(`FAIL nothing for ${STUCK_MS / 60e3} minutes after: ${last}`); process.exit(1); } }, 15e3).unref();
/** What is being waited for now, for when it never comes. */
const doing = t => { last = `${last.split(" · then: ")[0]} · then: ${t}`; };
/** Where a download was saved; one that never ends is an error, not a wait. */
const savedAt = d => Promise.race([d.path(), new Promise((_, no) => setTimeout(() => no(new Error(`the download ${d.suggestedFilename()} never finished`)), 90e3).unref())]);
const check = (mode, name, ok, detail = "") => { said = Date.now(); last = name; if (!ok) failed++; console.log(`${ok ? "PASS" : "FAIL"} [${mode}] ${name}${detail ? "  " + detail : ""}`); };
const med = a => a.slice().sort((x, y) => x - y)[a.length >> 1];

for (const mode of modes) {
  const file = mode === "file";
  const browser = await chromium.launch({ args: ARGS[file ? "gl" : mode], headless: false, executablePath: CHROME });
  // (a slow machine takes most of a minute over a page of this size: what is waited for with no time of its own is given two)
  for (const k of ["newContext", "newPage"]) { const of = browser[k].bind(browser); browser[k] = async (...a) => { const c = await of(...a); c.setDefaultTimeout(120000); return c; }; }
  // the gate first, on a page with no remembered unlock (the hosted app is enough: one implementation)
  if (!file) {
    const cold = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    // (a machine with no graphics card opens on the whole site from straight above; here it is asked to arrive as others do)
    await cold.goto(HOSTED + "?view=arrive" + (mode === "gl" ? "&gl" : ""));
    await cold.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
    const before = await cold.evaluate(() => Array.from(SBV2.engine.camera()));
    await cold.mouse.move(700, 450); await cold.mouse.down(); await cold.mouse.move(900, 520, { steps: 4 }); await cold.mouse.up();
    await cold.mouse.wheel(0, -400);
    await cold.keyboard.type("not the password");
    await cold.keyboard.press("Enter");
    await cold.waitForFunction(() => document.querySelector("#gate .note").textContent, null, { timeout: 30000 }).catch(() => {});
    const g = await cold.evaluate(() => ({ up: !document.getElementById("gate").hidden, locked: SBV2.gate.locked, note: document.querySelector("#gate .note").textContent, typed: document.querySelector("#gate input").value.length, cam: Array.from(SBV2.engine.camera()), saved: localStorage.getItem("sbmm.gate.v1") }));
    check(mode, "the gate is up on a browser that has not been unlocked, and a wrong password is refused", g.up && g.locked && /not the password/i.test(g.note) && g.saved === null, g.note);
    check(mode, "behind the gate the view hears no pointer, wheel or key", g.cam.every((v, i) => i === 2 || Math.abs(v - before[i]) < 1e-9) && g.typed > 0);
    // unlocked, the first view draws back over the mine; where it waits is not remembered as a view
    await cold.evaluate(h => { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); }, GATE_HASH);
    const above = await cold.evaluate(() => localStorage.getItem("sbv2.view.v1"));
    await cold.reload();
    await cold.waitForFunction("globalThis.SBV2 !== undefined && !SBV2.gate.locked", null, { timeout: 180000 });
    await cold.waitForFunction(() => { const c = SBV2.engine.camera(); return Math.abs(c[4] - 15) < 0.2 && Math.abs(c[5] - 3900) < 25; }, null, { timeout: 240000 }).catch(() => {});
    const land = await cold.evaluate(() => { const c = Array.from(SBV2.engine.camera()), p = document.getElementById("layers"), mid = (p.offsetWidth + SBV2.canvas.clientWidth) / 2, s = SBV2.engine.screen_of(6371950, 2128200, SBV2.engine.ground_at(6371950, 2128200)); return { az: c[3], el: c[4], range: c[5], off: Math.abs(s[0] - mid), start: SBV2.shell.topic }; });
    check(mode, "a first visit waits where the login's scene comes down, over the mine, and draws back as it opens, looking to the lake and Mount Konocti, the mine in the middle of what the panel leaves", Math.abs(before[0] - 6371950) < 5 && Math.abs(before[1] - 2128200) < 5 && Math.abs(before[4] - 15) < 0.2 && Math.abs(before[5] - 2400) < 5 && above === null && Math.abs(land.az - 246) < 0.2 && Math.abs(land.el - 15) < 0.2 && Math.abs(land.range - 3900) < 25 && land.off < 40 && land.start === "start", JSON.stringify({ from: before.slice(3, 6).map(Math.round), land }));
    await cold.close();
  }
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  // (a long piece of work inside the page says how far it has got: that is not nothing)
  await page.exposeFunction("__doing", t => { said = Date.now(); doing(t); });
  // A click is sent whole. Playwright's own sends the press, waits for the page to answer it, then sends the
  // lift — so a slow frame between the two (one software-GL frame can be half a second on a shared runner)
  // makes the lift late by the events' own clock, and the app, which tells a click from a hold by that clock,
  // rightly takes it for a hold. A hand's click has no such wait in it: the press and the lift are both sent
  // before either is answered.
  {
    const m = page.mouse;
    m.click = async (x, y, o = {}) => {
      await m.move(x, y);
      for (let k = 0; k < (o.clickCount ?? 1); k++) await Promise.all([m.down({ button: o.button, clickCount: k + 1 }), m.up({ button: o.button, clickCount: k + 1 })]);
    };
  }
  // every other check runs on a browser that HAS been unlocked: exactly the record a real unlock writes
  await page.addInitScript(h => { try { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, GATE_HASH);
  const logs = [];
  const requests = [];
  page.on("console", m => { if (m.type() === "error" || m.type() === "warning") logs.push(m.text()); });
  page.on("pageerror", e => logs.push("PAGEERROR " + e.message));
  page.on("request", r => requests.push(r.url()));
  try {
    await page.goto((file ? PORTABLE : HOSTED) + "?perf" + (mode === "gl" ? "&gl" : ""));
    await page.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
    const S = (fn, arg) => page.evaluate(fn, arg);
    /** Look for something in the one search, as a hand does: "/", its name, and what is asked for is first in the list. */
    const ask = async text => {
      await page.keyboard.press("/");
      await page.keyboard.type(text);
      await page.waitForFunction(t => SBV2.palette.rows()[0]?.toLowerCase().startsWith(t), text.toLowerCase(), { timeout: 30000 }).catch(() => {});
    };
    // in the page: open the header a layer lives under, at its row; and a header by itself
    // (what every part of the story uses in the page, there again whenever the page is loaded again)
    const helps = () => { globalThis.__row = id => { SBV2.shell.fold(false); SBV2.panel.showRow(id); return document.querySelector(`#layers .row[data-layer="${id}"]`); }; globalThis.__head = (t, o) => { SBV2.shell.fold(false); SBV2.shell.go(t, o); };
      // how the ground is lit: a line of Map that opens
      globalThis.__light = () => { globalThis.__head("map"); const b = document.querySelector('#ground [data-group="map/light"]'); if (b.getAttribute("aria-expanded") !== "true") b.click(); };
      // the middle of what the panel, the bar and a drawer leave of the view: where a flight to something puts it
      globalThis.__mid = () => { const l = document.getElementById("layers"), d = ["section", "xsec", "table", "storm", "piper"].map(i => document.getElementById(i)).find(e => e && !e.hidden), top = document.getElementById("bar").getBoundingClientRect().bottom; return [((l.hidden ? 0 : l.getBoundingClientRect().right) + innerWidth) / 2, (top + (d ? d.getBoundingClientRect().top : innerHeight)) / 2]; }; };
    await page.addInitScript(helps);
    await S(helps);
    const boot = await S(() => ({ ...SBV2.timings, backend: SBV2.backend }));
    check(mode, "the app starts and names its backend", /WebGpu|Gl/.test(boot.backend), boot.backend);
    if (mode === "webgpu") check(mode, "WebGPU is the backend when the browser has it", /WebGpu/.test(boot.backend) && !boot.fallback);
    check(mode, "the first frame came from the boot bundle alone", boot.bootBytes < 3e6, `${(boot.bootBytes / 1e6).toFixed(2)} MB, first frame at ${boot.total} ms`);

    check(mode, "the opening view settles", await S(() => SBV2.settled(180000)));
    const netFirst = await S(() => ({ ...SBV2.stream.net }));
    // how much of the view is ground (unlike the corner, which is beyond the survey), and how varied it is
    const lit = () => S(() => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); const d = g.getImageData(0, 0, 160, 100).data; let n = 0; const seen = new Set(); for (let i = 0; i < d.length; i += 4) { if (Math.abs(d[i] - d[0]) + Math.abs(d[i + 1] - d[1]) + Math.abs(d[i + 2] - d[2]) > 24) n++; seen.add((d[i] >> 4) << 8 | (d[i + 1] >> 4) << 4 | d[i + 2] >> 4); } return { ground: +(n / (d.length / 4)).toFixed(3), colours: seen.size }; });
    const open = await lit();
    check(mode, "the survey is on screen, in plan, with its photograph", open.colours > 100, JSON.stringify(open));
    // beyond the survey: the lake to the west is water, the hills to the east are ground, both from public data
    const px = (x, y) => page.evaluate(([x, y]) => { const c = document.createElement("canvas"); c.width = c.height = 1; const g = c.getContext("2d"); SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); g.drawImage(SBV2.canvas, x * SBV2.canvas.width / SBV2.canvas.clientWidth, y * SBV2.canvas.height / SBV2.canvas.clientHeight, 1, 1, 0, 0, 1, 1); return Array.from(g.getImageData(0, 0, 1, 1).data); }, [x, y]);
    const lake = { at: await S(() => Array.from(SBV2.engine.pick(60, 450))), px: await px(60, 450) };
    const hill = { at: await S(() => Array.from(SBV2.engine.pick(1380, 140))), px: await px(1380, 140) };
    const src = await S(() => Array.from(SBV2.engine.sources()));
    check(mode, "the lake beyond the survey is drawn as water, from public data", lake.at[3] === 0 && Math.abs(lake.at[2] - 1321.45) < 0.2 && lake.px[2] > lake.px[0] + 25, `${lake.at[2]?.toFixed(2)} ft, rgb ${lake.px.slice(0, 3)}`);
    check(mode, "the hills beyond the survey are drawn with their photograph", hill.at[3] === 0 && hill.at[2] > 1340 && src[4] > 0 && hill.px[0] + hill.px[1] > 80 && hill.px[1] > hill.px[2], `${hill.at[2]?.toFixed(0)} ft, rgb ${hill.px.slice(0, 3)}, ${src[4]} patches`);
    const cam0 = await S(() => Array.from(SBV2.engine.camera()));
    check(mode, "it opens in plan, north up", cam0[4] > 89.9 && Math.abs(cam0[3]) < 1e-6, `elevation ${cam0[4].toFixed(2)}`);
    await page.screenshot({ path: path.join(SHOTS, `${mode}_1_plan.png`) });

    // what a first visit has on it; then the layers the rest of the story was written over (every share of it: part.mjs)
    const tree = () => S(() => JSON.parse(SBV2.engine.layers()));
    const t0 = await tree();
    const firstOn = t0.layers.filter(l => l.on && l.group !== "mywork"), wells = firstOn.find(l => l.id.startsWith("invest/monitoring_wells"));
    check(mode, "a first visit has the site as it stands, the names of its places and the wells on it, loaded from the boot bundle, and no work: no decision units, no piles", t0.groups.length >= 4 && t0.layers.length >= 30 && firstOn.length === 6 && wells?.loaded && wells.features === 95 && firstOn.every(l => l === wells || /^base\/(place_names|trees|buildings|fences|poles)$/.test(l.id)), `${t0.layers.length} layers in ${t0.groups.length} groups; on: ${firstOn.map(l => l.id).join(", ")}`);
    // (what follows was written over the decision units and the piles, with no wells: they are put on for it, and are its "usual" from here)
    await S(id => { const E = SBV2.engine; for (const [l, on] of [["framework/dus", true], ["framework/piles", true], [id, false]]) E.set_layer(l, on, 1); SBV2.kick(); SBV2.stream.onLayers(); }, wells.id);
    await page.waitForFunction(() => ["framework/dus", "framework/piles"].every(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded), null, { timeout: 60000 });

    // what more than one part of the story uses: a coarse picture of the view, how much of one is not another, the names that meet, what has been made
    const grid = () => S(() => { const c = document.createElement("canvas"); c.width = 144; c.height = 90; const g = c.getContext("2d"); SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 144, 90); return Array.from(g.getImageData(0, 0, 144, 90).data); });
    const changed = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 18) n++; return n / (a.length / 4); };
    const overlap = L => { let n = 0; for (let i = 0; i < L.length; i++) for (let j = i + 1; j < L.length; j++) { const [a, b] = [L[i].box, L[j].box]; if (Math.abs(a[0] - b[0]) * 2 < a[2] + b[2] && Math.abs(a[1] - b[1]) * 2 < a[3] + b[3]) n++; } return n; };
    const made = () => S(() => JSON.parse(SBV2.engine.work()));

    // ---- the layers: declared once, drawn on the ground, the same in plan and in 3D
    const dus = (await tree()).layers.find(l => l.id === "framework/dus");
    check(mode, "nothing protected is in the catalog", !/cultural/i.test(JSON.stringify(t0)));
    // (with all of the ground there: a piece that came between two pictures would be a difference)
    check(mode, "the view settles with the layers on it", await S(() => SBV2.settled(180000)));
    const withDus = await grid();
    await S(() => { SBV2.engine.set_layer("framework/dus", false, 1); SBV2.engine.set_layer("framework/piles", false, 1); });
    const bare = await grid();
    await S(() => { SBV2.engine.set_layer("framework/dus", true, 1); SBV2.engine.set_layer("framework/piles", true, 1); });
    const again = await grid();
    const diff = changed(withDus, bare);
    check(mode, "switching a layer off and on changes its own pixels and nothing else", diff > 0.002 && diff < 0.2 && changed(withDus, again) === 0, `${(diff * 100).toFixed(2)} % of the view`);
    // names: placed by the engine, drawn from a picture the page made
    await page.waitForFunction(() => SBV2.stats[12] > 0, null, { timeout: 30000 }).catch(() => {});
    const names0 = await S(() => { SBV2.engine.frame(performance.now()); return JSON.parse(SBV2.engine.labels()); });
    const duNames = names0.filter(l => l.layer === "framework/dus").map(l => l.name);
    // light letters where a name is, read off the canvas
    const ink = await S(L => { const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height; const g = c.getContext("2d"); SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0); const k = c.width / SBV2.canvas.clientWidth; return L.map(l => { const [x, y, w, h] = l.box; const d = g.getImageData(Math.round((x - w / 2) * k), Math.round((y - h / 2) * k), Math.round(w * k), Math.round(h * k)).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 225 && d[i + 1] > 225 && d[i + 2] > 225) n++; return n; }); }, names0.filter(l => l.layer === "framework/dus"));
    check(mode, "the decision units are named on the view, each name where no other is", duNames.length >= 3 && duNames.every(n => /^DU/.test(n)) && overlap(names0) === 0 && ink.every(n => n > 12), `${names0.length} names: ${duNames.join(", ")}; light pixels ${Math.min(...ink)}..${Math.max(...ink)}`);
    // the places: names and nothing else, each shown once the thing it names is big enough on the view
    const PLACES = "base/place_names";
    const places0 = names0.filter(l => l.layer === PLACES);
    const said = places0.map(l => l.name);
    check(mode, "the lake, the impoundment and the areas of the site are named, and a pond too small to see is not", ["Clear Lake", "Herman Impoundment", "Residential lots", "North Waste Rock Cell", "South Waste Rock Cell"].every(n => said.includes(n)) && !said.includes("Terminal Pond") && !said.includes("Green Pond"), said.join(", "));
    const herman = places0.find(l => l.name === "Herman Impoundment");
    if (herman) {
      // a name is picked by the name itself: anywhere on it, and nowhere off it
      const [hx, hy, hw, hh] = herman.box;
      const at = await S(([x, y, w, h]) => { const of = (px, py) => JSON.parse(SBV2.engine.pick_features(px, py)).filter(f => f.layer === "base/place_names").map(f => f.name); return { mid: of(x, y), end: of(x + w / 2 - 3, y), off: of(x, y + h / 2 + 14) }; }, herman.box);
      check(mode, "a place is picked by its name on the view, end to end, and not beside it", at.mid[0] === "Herman Impoundment" && at.end[0] === "Herman Impoundment" && at.off.length === 0, JSON.stringify(at));
      await page.mouse.click(hx + hw / 2 - 4, hy);
      await page.waitForFunction(() => /Herman/.test(document.querySelector("#card header")?.textContent ?? "") && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
      const pc = await S(() => ({ head: document.querySelector("#card header")?.textContent ?? "", text: document.getElementById("card").textContent }));
      check(mode, "a click on the name opens the place's card", /Herman Impoundment/.test(pc.head) && /Water body/.test(pc.text), pc.head);
      await page.keyboard.press("Escape");
    }
    // find a decision unit under the pointer, hover its edge, click its inside
    const hit = await S(() => { for (let y = 120; y < 800; y += 8) for (let x = 320; x < 1300; x += 8) { const f = JSON.parse(SBV2.engine.pick_features(x, y)); const d = f.find(o => o.layer === "framework/dus"); if (d && d.inside) return { x, y, name: d.name, n: f.length }; } return null; });
    check(mode, "the pick finds a decision unit under the pointer", !!hit && /^DU/.test(hit.name), JSON.stringify(hit));
    if (hit) {
      await page.mouse.click(hit.x, hit.y);
      await page.waitForFunction(() => document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
      const card = await S(() => ({ shown: !document.getElementById("card").hidden, head: document.querySelector("#card header")?.textContent ?? "", rows: document.querySelectorAll("#card dd").length }));
      check(mode, "a click opens its card, with its attributes fetched on demand", card.shown && card.head.includes(hit.name) && card.rows > 0, `${card.head} · ${card.rows} rows`);
      // what the card is about is marked on the view — its own outline again, in white — and the mark goes when the card does
      const marked = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const shot = () => { const c = document.createElement("canvas"); c.width = 720; c.height = 450; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 720, 450); return g.getImageData(0, 0, 720, 450).data; };
        const white = px => { let n = 0; for (let i = 0; i < px.length; i += 4) if (px[i] > 235 && px[i + 1] > 235 && px[i + 2] > 235) n++; return n; };
        await SBV2.settled(30000);
        const on = Array.from(E.marked()), lit = white(shot());
        document.querySelector("#card .close").click();
        for (let k = 0; k < 40 && E.marked()[0] > 0; k++) await wait(25);
        await SBV2.settled(30000);
        return { on, off: Array.from(E.marked()), lit, dark: white(shot()) };
      });
      check(mode, "what a card is about is marked on the view, and the mark goes when the card does", marked.on[0] >= 1 && marked.on[1] === 0 && marked.off.join() === "0,0" && marked.lit > marked.dark + 25, JSON.stringify(marked));
      await page.keyboard.press("Escape");
    }
    // a layer that is not in the boot bundle streams when it is switched on
    await S(() => { SBV2.engine.set_layer("framework/storm_nodes", true, 1); SBV2.kick(); });
    await page.waitForFunction(() => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "framework/storm_nodes").loaded, null, { timeout: 60000 }).catch(() => {});
    const storm = (await tree()).layers.find(l => l.id === "framework/storm_nodes");
    check(mode, "a layer switched on streams its geometry and is drawn", storm.loaded && storm.features === 44 && changed(again, await grid()) > 0.0002, `${storm.features} structures`);
    await S(() => SBV2.settled());

    // ---- a place is found by name, in a layer that has never been on
    await ask("MW-32");
    const offered = await S(() => SBV2.palette.rows());
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => /MW-32/.test(document.querySelector("#card header")?.textContent ?? "") && document.querySelectorAll("#card dd").length > 0, null, { timeout: 60000 }).catch(() => {});
    await S(() => SBV2.settled());
    const found = await S(() => { const c = SBV2.engine.camera(); const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.id.startsWith("invest/monitoring_wells")); return { head: document.querySelector("#card header")?.textContent ?? "", on: l.on, loaded: l.loaded, ftPx: c[6], under: JSON.parse(SBV2.engine.pick_features(...globalThis.__mid())).map(f => f.name) }; });
    check(mode, "a well is found by name in a layer that was off: its layer comes on, the view flies to it, its card opens", /^MW-32/.test(offered[0] ?? "") && /MW-32/.test(found.head) && found.on && found.loaded && found.ftPx < 1 && found.under.some(n => /MW-32/.test(n)), `offered ${offered.join(", ")}; ${found.ftPx.toFixed(2)} ft/px; under the centre: ${found.under.join(", ")}`);
    // back as it was
    await S(() => { document.getElementById("card").hidden = true; SBV2.engine.set_layer(JSON.parse(SBV2.engine.layers()).layers.find(l => l.id.startsWith("invest/monitoring_wells")).id, false, 1); SBV2.engine.home(); SBV2.kick(); return SBV2.settled(); });

    // ---- a boring's card leads with what was logged down the hole
    await ask("SB-9");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => !!document.querySelector("#card .blog svg.card"), null, { timeout: 60000 }).catch(() => {});
    // (every text of a drawing as the page sets it, less the air over and under its letters: the pairs that meet)
    await S(() => { globalThis.__clash = svg => { const bs = [...svg.querySelectorAll("text")].map(t => { const r = t.getBoundingClientRect(), tall = Math.abs(r.width) > 0 && t.hasAttribute("transform"), k = tall ? 0 : r.height * 0.2; return { s: t.textContent, l: r.left + (tall ? r.width * 0.2 : 0), r: r.right - (tall ? r.width * 0.2 : 0), t: r.top + k, b: r.bottom - k }; }).filter(q => q.r > q.l), hits = []; for (let i = 0; i < bs.length; i++) for (let j = i + 1; j < bs.length; j++) { const [a, b] = [bs[i], bs[j]]; if (Math.min(a.r, b.r) - Math.max(a.l, b.l) > 0.5 && Math.min(a.b, b.b) - Math.max(a.t, b.t) > 0.5) hits.push(`"${a.s}" / "${b.s}"`); } return { n: bs.length, hits }; }; });
    const bl = await S(() => {
      const card = document.getElementById("card");
      const pairs = [...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent ?? "", dt.hidden]);
      const svg = card.querySelector(".blog .log svg.card");
      const fold = card.querySelector("dt.fold button");
      const hiddenBefore = pairs.filter(p => p[2]).length;
      fold?.click();
      return { head: card.querySelector("header")?.textContent ?? "", native: pairs.find(p => p[0] === "Native contact")?.[1] ?? "", water: pairs.find(p => p[0] === "Groundwater")?.[1] ?? "", marks: svg ? svg.querySelectorAll("*").length : 0, wide: svg ? svg.getBoundingClientRect().width : 0, room: card.querySelector(".blog .log").clientWidth, csv: [...card.querySelectorAll(".acts button")].some(b => b.textContent === "Log as CSV"), fold: fold?.textContent ?? "", hiddenBefore, hiddenAfter: [...card.querySelectorAll("dl dt")].filter(dt => dt.hidden).length };
    });
    check(mode, "a boring's card leads with its log: the contact as logged, the log drawn, the tables as CSV; the dataset's row folds under it", /SB-9/.test(bl.head) && /^7\.5 ft · logger/.test(bl.native) && /^32\.0 ft bgs/.test(bl.water) && bl.marks > 100 && bl.wide > 250 && bl.wide <= bl.room && bl.csv && bl.hiddenBefore > 5 && bl.hiddenAfter === 0, `${bl.head} · native ${bl.native} · ${bl.marks} marks, ${Math.round(bl.wide)} px in ${bl.room} · ${bl.fold}`);
    // ---- the log on the card is read by pointing at it: everything logged at that depth is said under it, and the same
    // depth is ringed on the hole's column in the ground; the arrow keys read it too, and no text of it is on another
    const reads = await S(async () => {
      const wait = ms => new Promise(r => setTimeout(r, ms)), log = document.querySelector("#card .blog .log"), svg = log.querySelector("svg.card"), read = document.querySelector("#card .blog .reader");
      const still = read.textContent, drives = [...svg.querySelectorAll("g.spt")], g = drives.find(e => e.dataset.ref === "SS-3").querySelector("rect").getBoundingClientRect();
      log.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, pointerType: "mouse", clientX: g.left + 2, clientY: g.top + g.height / 2 }));
      await wait(60);
      const pointed = { said: read.textContent, line: log.querySelector(".logcur text.a")?.textContent ?? "", ring: Array.from(SBV2.engine.marked_down()) };
      const key = k => log.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
      key("Home"); key("ArrowDown"); key("ArrowDown");
      await wait(60);
      const keyed = { line: log.querySelector(".logcur text.a")?.textContent ?? "", ring: Array.from(SBV2.engine.marked_down()) };
      log.dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" }));
      await wait(60);
      return { still, pointed, keyed, left: Array.from(SBV2.engine.marked_down()).length, back: read.textContent === still, clash: globalThis.__clash(svg) };
    });
    check(mode, "the card's log is read by pointing at it: the drive, the soil and the pH at that depth are said, and the depth is ringed on the hole's column; the arrow keys read it as well; left, who logged it is said again", /SS-3/.test(reads.pointed.said) && /N\s*18/.test(reads.pointed.said) && /pH/.test(reads.pointed.said) && reads.pointed.ring.length === 3 && Math.abs(reads.pointed.ring[2] - Number(reads.pointed.line)) < 0.01 && Math.abs(reads.pointed.ring[2] - 8.25) < 0.15 && reads.keyed.line === "1.0" && Math.abs(reads.keyed.ring[2] - 1) < 1e-3 && reads.left === 0 && reads.back && /logged|Logged/.test(reads.still), JSON.stringify({ ...reads, still: reads.still.slice(0, 60) }));
    check(mode, "no two texts of the card's log are on each other, as the page's own faces draw them", reads.clash.n > 30 && reads.clash.hits.length === 0, `${reads.clash.n} texts, ${reads.clash.hits.slice(0, 4).join("; ")}`);
    // ---- the log as a sheet at a scale: every stratum in words, the headings held still above it; at another
    // scale and by elevation; and beside its neighbours on one elevation datum, their horizons joined
    const lsheet = await S(async () => {
      const wait = ms => new Promise(r => setTimeout(r, ms)), L = SBV2.logsheet, el = document.getElementById("logsheet");
      [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Log sheet")?.click();
      for (let k = 0; k < 200 && !(L.said().open && el.querySelector(".body svg.sheet")); k++) await wait(50);
      const body = el.querySelector(".body"), svg = () => body.querySelector("svg.log"), box = () => svg().getBoundingClientRect();
      const heads = () => [...el.querySelectorAll("div.heads text.hd")].map(t => t.textContent);
      const at5 = { said: L.said(), w: box().width, h: box().height, room: body.clientWidth, heads: heads(), words: svg().querySelectorAll("text").length, lead: el.querySelector(".lead").textContent, under: getComputedStyle(document.getElementById("card")).display === "none", marked: Array.from(SBV2.engine.marked()) };
      // the headings stand over their own columns
      const over = (() => { const h = el.querySelector("div.heads svg").getBoundingClientRect(), b = box(); return Math.abs(h.left - b.left) + Math.abs(h.width - b.width); })();
      const clash = globalThis.__clash(svg());
      // the wheel with Ctrl held is a zoom about the pointer: the depth under it stays under it
      const paper = el.querySelector(".paper"), at = () => { const b = box(); return b; }, py = body.getBoundingClientRect().top + 220, px = box().left + 200;
      const point = () => { paper.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, pointerType: "mouse", clientX: px, clientY: py })); return L.said().cursor; };
      const was = point();
      for (let k = 0; k < 4; k++) { body.dispatchEvent(new WheelEvent("wheel", { deltaY: -100, ctrlKey: true, bubbles: true, cancelable: true, clientX: px, clientY: py })); await wait(40); }
      await wait(500);
      paper.dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" }));
      const zoomed = { was, ft: L.said().ft_per_in, now: point(), read: el.querySelector(".reader").textContent };
      paper.dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" }));
      const sc = el.querySelector("select.sc"); sc.value = "10"; sc.dispatchEvent(new Event("change"));
      await wait(150);
      const at10 = { h: box().height, what: el.querySelector(".what").textContent };
      // the sheet as it prints: the current app's pages, a Letter page to 43 ft of hole
      const doc = L.printed(), nPages = (doc.match(/<svg /g) ?? []).length;
      const print = { button: !!el.querySelector("button.print"), pages: nPages, last: doc.includes(`page ${nPages} of ${nPages}`), wide: (doc.match(/width="720"/g) ?? []).length, letter: /@page\s*\{[^}]*letter/i.test(doc), lidar: /lidar/i.test(doc) };
      const dm = el.querySelector("select.dm"); dm.value = "elev"; dm.dispatchEvent(new Event("change"));
      await wait(150);
      const byElev = heads();
      el.querySelector('.tabs button[data-v="compare"]').click();
      for (let k = 0; k < 200 && !body.querySelector("svg.blcmp"); k++) await wait(50);
      const cmp = { said: L.said(), names: [...body.querySelectorAll("text.who")].map(t => t.textContent), links: body.querySelectorAll("path.lk").length, chips: el.querySelectorAll(".pick .chip").length, fits: box().height <= body.clientHeight + 2 };
      // a neighbour's name opens its own log
      body.querySelectorAll("text.who")[1]?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
      await wait(200);
      const other = L.said();
      el.querySelector(".close").click();
      await wait(50);
      return { at5, over, clash, zoomed, at10, print, byElev, cmp, other, closed: !L.said().open && getComputedStyle(document.getElementById("card")).display !== "none" };
    });
    check(mode, "a boring's log opens as a sheet at a scale: one inch to five feet, every column headed, the card waiting under it; at ten feet it is half as long, and it reads by elevation", lsheet.at5.said.open && lsheet.at5.said.hole === "SB-9" && lsheet.at5.said.ft_per_in === 5 && Math.abs(lsheet.at5.w - Math.max(330, lsheet.at5.room - 24)) < 2 && lsheet.at5.heads.includes("Description") && lsheet.at5.heads[0] === "Depth, ft" && lsheet.over < 1 && lsheet.at5.words > 60 && /native contact 7\.5 ft/.test(lsheet.at5.lead) && lsheet.at5.under && lsheet.at5.marked[1] === 1 && /1 in = 10 ft/.test(lsheet.at10.what) && lsheet.at10.h < lsheet.at5.h * 0.62 && lsheet.byElev[0] === "Elev, ft" && lsheet.byElev.includes("Depth, ft"), JSON.stringify({ at5: lsheet.at5, over: lsheet.over, at10: lsheet.at10, byElev: lsheet.byElev }));
    check(mode, "no two texts of the sheet are on each other, as the page's own faces draw them", lsheet.clash.n > 60 && lsheet.clash.hits.length === 0, `${lsheet.clash.n} texts, ${lsheet.clash.hits.slice(0, 4).join("; ")}`);
    check(mode, "the sheet zooms about the pointer: the depth under it stays there while the scale changes, and what is logged at it is said", lsheet.zoomed.ft < 4.5 && lsheet.zoomed.was > 0 && Math.abs(lsheet.zoomed.now - lsheet.zoomed.was) <= 0.15 && lsheet.zoomed.read.length > 20, JSON.stringify(lsheet.zoomed));
    check(mode, "the log prints as the current app's sheet: Letter pages of 43 ft at one inch to five feet, each drawing 7.5 in wide, the lidar's ground beside the surveyed", lsheet.print.button && lsheet.print.pages >= 1 && lsheet.print.last && lsheet.print.wide === lsheet.print.pages && lsheet.print.letter && lsheet.print.lidar, JSON.stringify(lsheet.print));
    check(mode, "Compare stands a hole beside its three nearest on one elevation datum, their horizons joined; a neighbour's name opens its log; closing brings the card back", lsheet.cmp.said.view === "compare" && lsheet.cmp.names.length === 4 && lsheet.cmp.names[0] === "SB-9" && lsheet.cmp.said.compared.join() === lsheet.cmp.names.join() && lsheet.cmp.links > 0 && lsheet.cmp.chips === 4 && lsheet.cmp.fits && lsheet.other.view === "log" && lsheet.other.hole === lsheet.cmp.names[1] && lsheet.closed, JSON.stringify({ cmp: lsheet.cmp, other: lsheet.other, closed: lsheet.closed }));
    await S(() => { document.getElementById("card").hidden = true; SBV2.engine.set_layer(JSON.parse(SBV2.engine.layers()).layers.find(l => l.id.startsWith("invest/soil_borings_2025")).id, false, 1); SBV2.kick(); });
    await S(() => SBV2.settled());

    // ---- what the laboratory found is on the card of the place it was sampled at
    await ask("W01");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => /^W01/.test(document.querySelector("#card header b")?.textContent ?? "") && !!document.querySelector("#card dd.metals table"), null, { timeout: 60000 }).catch(() => {});   // (its own: the card before it may have one as well)
    const lab = await S(() => {
      const c = document.getElementById("card"), m = c.querySelector("dd.metals");
      const cells = m ? [...m.querySelectorAll("tr")].map(r => [...r.children].map(td => td.textContent + (td.classList.contains("lmrod") ? "!" : td.classList.contains("lmpmb") ? "~" : ""))) : [];
      const lat = [...c.querySelectorAll("dl dt")].find(dt => /^lat/i.test(dt.textContent))?.nextElementSibling?.textContent ?? "";
      return { head: c.querySelector("header")?.textContent ?? "", cells, ex: m?.querySelector(".lmex")?.textContent ?? "", key: m?.querySelector(".lmkey")?.textContent ?? "", lat };
    });
    check(mode, "a sample location's card carries the laboratory's result: over the ROD in red, a non-detect as its detection limit, and what it exceeds", /W01/.test(lab.head) && lab.cells.length === 2 && lab.cells[0].join() === ",Hg,As,Sb,Tl" && lab.cells[1].join() === "Shallow,1,300D!,2.7J-,1.9J-~,<0.87U" && /^exceeds · ROD Hg · PMB Hg, Sb, Tl$/.test(lab.ex) && /ROD Hg 204/.test(lab.key) && (lab.lat === "" || /^\d+\.\d{6}$/.test(lab.lat)), `${lab.cells[1]?.join(" | ")} · ${lab.ex}${lab.lat ? " · lat " + lab.lat : ""}`);
    await S(() => { document.getElementById("card").hidden = true; SBV2.engine.set_layer("invest/samples", false, 1); SBV2.kick(); });
    await S(() => SBV2.settled());

    // ---- the keys and the gestures are looked up under the brand, and put away by a press elsewhere
    await page.keyboard.press("?");
    const keysUp = await S(() => { const k = document.getElementById("keys"), r = k.getBoundingClientRect(); return { shown: !k.hidden, rows: k.querySelectorAll("dt").length, fence: /fence/i.test(k.textContent), inside: r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight, said: document.getElementById("keysBtn").getAttribute("aria-expanded") }; });
    const here = await S(() => ({ said: SBV2.machine.said(), text: SBV2.machine.text(), shown: [...document.querySelectorAll("#keys h3")].find(h => h.textContent === "This computer")?.nextElementSibling?.textContent ?? "" }));
    check(mode, "the panel says what this computer draws with and how evenly it moved, and has the numbers behind it as text", here.said.card.length > 4 && here.shown.includes(here.said.card) && here.shown.includes(here.said.pace) && /^Graphics: .+\nView: \d+ x \d+/.test(here.text) && /\nMoving: /.test(here.text), `${here.said.card}; ${here.said.pace}`);
    await page.mouse.click(900, 500);
    await page.waitForTimeout(300);
    // (the press was on the view: whatever card it opened is put away again)
    const keysDown = await S(() => { document.getElementById("card").hidden = true; return document.getElementById("keys").hidden; });
    check(mode, "the keys and gestures are a panel under the brand, opened by ? and put away by a press elsewhere", keysUp.shown && keysUp.rows >= 18 && keysUp.fence && keysUp.inside && keysUp.said === "true" && keysDown, `${keysUp.rows} rows`);

    // ---- a fence: a line drawn through three borings (each click snaps to its hole) is kept as a section through them
    const span = await S(async () => {
      const E = SBV2.engine, id = JSON.parse(E.layers()).layers.find(l => l.logs).id;
      const was = { cam: Array.from(E.camera()) };
      E.set_layer(id, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !JSON.parse(E.layers()).layers.find(l => l.id === id).loaded; k++) await new Promise(r => setTimeout(r, 50));
      const names = JSON.parse(E.feature_names(id)), xy = E.feature_points(id);
      const at = n => { const i = names.indexOf(n); return [xy[i * 2], xy[i * 2 + 1]]; };
      const [a, b] = [at("SB-9"), at("SB-11")];
      E.fly((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, 0, 90, 1500, 0); SBV2.kick();
      await SBV2.settled();
      const find = n => { for (let y = 60; y < innerHeight - 60; y += 3) for (let x = 300; x < innerWidth - 80; x += 3) if (JSON.parse(E.pick_features(x, y)).some(o => o.name === n && o.px !== null && o.px < 3)) return [x, y]; return null; };
      return { id, was, pts: ["SB-9", "SB-10", "SB-11"].map(find), points: xy.length / 2 };
    });
    if (span.pts.every(Boolean)) {
      await page.keyboard.press("f");
      const armed = await S(() => ({ pressed: document.querySelector('[data-tool="fence"]').getAttribute("aria-pressed"), mode: document.getElementById("mode").textContent }));
      for (const [x, y] of span.pts) { await page.mouse.move(x - 4, y + 3); await page.mouse.click(x - 4, y + 3); }
      await page.keyboard.press("Enter");
      await page.waitForFunction(() => !!document.querySelector("#section .draw svg") && !!SBV2.section.said(), null, { timeout: 60000 }).catch(() => {});
      await S(() => SBV2.settled());
      await page.waitForFunction(() => [...document.querySelectorAll("#card dl dt")].some(dt => /^Holes/.test(dt.textContent)), null, { timeout: 30000 }).catch(() => {});
      const fence = await S(() => {
        const E = SBV2.engine, sec = document.getElementById("section"), r = sec.getBoundingClientRect(), d = sec.querySelector(".draw"), svg = d.querySelector("svg");
        const m = JSON.parse(E.work()).find(m => m.kind === "fence");
        return { said: SBV2.section.said(), what: sec.querySelector(".what").textContent, made: m && { name: m.name, text: m.text, swath: m.fence.swath_ft, ve: m.fence.ve, pts: m.fence.pts.length }, rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), head: document.querySelector("#card header")?.textContent ?? "", box: [r.left, r.top, r.right, r.bottom], view: [innerWidth, innerHeight], svg: [svg.getBoundingClientRect().width, d.clientWidth, d.scrollWidth], marks: svg.querySelectorAll("*").length, tool: document.getElementById("mode").hidden, kept: /"fence"/.test(localStorage.getItem("sbv2.work.v1") ?? ""), band: JSON.parse(E.labels()).length >= 0 };
      });
      const sta = fence.said?.holes.map(h => h.sta) ?? [];
      await page.screenshot({ path: path.join(SHOTS, `${mode}_fence.png`) });
      check(mode, "a fence drawn through three borings snaps to each and is kept as their section: stations 0 / 463.70 / 869.19 ft, 5 class bands, 9 units matched", armed.pressed === "true" && /fence/.test(armed.mode) && !!fence.said && fence.said.holes.map(h => h.id).join() === "SB-9,SB-10,SB-11" && Math.abs(sta[0]) < 0.05 && Math.abs(sta[1] - 463.70) < 0.05 && Math.abs(sta[2] - 869.19) < 0.05 && fence.said.holes.every(h => Math.abs(h.off) < 0.05) && fence.said.bands === 5 && fence.said.units === 9 && fence.said.left === 0 && fence.made?.name === "Fence 1" && fence.made.swath === 150 && fence.made.ve === 2 && fence.made.pts === 3 && /^3 borings · 869 ft/.test(fence.what) && fence.tool && fence.kept, `${fence.said?.holes.map(h => `${h.id} ${h.sta.toFixed(2)}`).join(", ")} · ${fence.said?.bands} bands, ${fence.said?.units} units · ${fence.what}`);
      check(mode, "its section is a drawer across the foot of the view that fits it, and its card says what the section found", /Fence 1/.test(fence.head) && fence.rows["Holes in the swath"] === "3" && /^869\.2 ft/.test(fence.rows["Alignment"] ?? "") && fence.rows["Class bands"] === "5 over 2 spans" && fence.rows["Units correlated"] === "9" && fence.box[0] >= 0 && fence.box[2] <= fence.view[0] && fence.box[3] <= fence.view[1] && fence.box[1] > fence.view[1] * 0.4 && fence.svg[0] <= fence.svg[1] && fence.svg[2] <= fence.svg[1] && fence.marks > 300, `${JSON.stringify(fence.box)} · drawing ${Math.round(fence.svg[0])} px in ${fence.svg[1]} · ${fence.marks} marks`);
      // cut differently: one edit, undone
      await page.selectOption("#section .ve", "5");
      await page.waitForFunction(h => (SBV2.section.said()?.h ?? 0) > h * 1.5, fence.said.h, { timeout: 30000 }).catch(() => {});
      const tall = await S(() => ({ h: SBV2.section.said()?.h, ve: JSON.parse(SBV2.engine.work()).find(m => m.kind === "fence").fence.ve }));
      await S(() => document.getElementById("undo").click());
      await page.waitForFunction(h => Math.abs((SBV2.section.said()?.h ?? 0) - h) < 2, fence.said.h, { timeout: 30000 }).catch(() => {});
      const back = await S(() => ({ h: SBV2.section.said()?.h, ve: JSON.parse(SBV2.engine.work()).find(m => m.kind === "fence").fence.ve, said: document.getElementById("toast").textContent }));
      // and gone with its fence
      const gone = await S(async was => {
        const E = SBV2.engine;
        for (const f of JSON.parse(E.work())) if (f.kind === "fence") E.work_remove(f.id);
        localStorage.setItem("sbv2.work.v1", E.work_json());
        SBV2.section.refresh();
        await new Promise(r => setTimeout(r, 100));
        const out = { hidden: document.getElementById("section").hidden, shown: SBV2.section.shown(), body: document.body.classList.contains("sectioned") };
        document.getElementById("card").hidden = true;
        E.set_layer(was.id, false, 1);
        E.fly(was.was.cam[0], was.was.cam[1], was.was.cam[3], was.was.cam[4], was.was.cam[5], 0); SBV2.kick();
        await SBV2.settled();
        return out;
      }, span);
      check(mode, "a fence is cut differently as one edit, undone; and its drawer goes with it", tall.ve === 5 && tall.h > fence.said.h * 1.5 && back.ve === 2 && Math.abs(back.h - fence.said.h) < 2 && /^Undid: recut Fence 1/.test(back.said) && gone.hidden && gone.shown === null && !gone.body, `heights ${fence.said.h} -> ${tall.h} -> ${back.h} px · "${back.said}"`);
    } else check(mode, "a fence drawn through three borings snaps to each and is kept as their section: stations 0 / 463.70 / 869.19 ft, 5 class bands, 9 units matched", false, `the holes were not found on the view: ${JSON.stringify(span.pts)}`);

    // ---- a layer's attributes as a table: sorted by a column, narrowed by a word, a row goes to its feature
    const tab = await S(async () => {
      const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
      const l = JSON.parse(E.layers()).layers.find(l => l.logs);
      const cam = Array.from(E.camera());
      E.set_layer(l.id, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !JSON.parse(E.layers()).layers.find(x => x.id === l.id).loaded; k++) await wait(50);
      await wait(200);
      const row = globalThis.__row(l.id);
      row.querySelector(".more").click();
      await wait(100);
      const button = [...document.querySelectorAll("#layers .strip button")].find(b => b.textContent === "Table");
      button?.click();
      for (let k = 0; k < 400 && !document.querySelector("#table tbody tr"); k++) await wait(50);
      const t = document.getElementById("table"), head = n => [...t.querySelectorAll("th")].find(h => h.textContent.startsWith(n));
      const ids = () => [...t.querySelectorAll("tbody tr")].map(r => r.children[0].textContent);
      const out = { button: !!button, what: t.querySelector(".what").textContent, cols: t.querySelectorAll("th").length, asIs: ids().slice(0, 3) };
      head("Total depth").click(); out.up = ids().slice(0, 2);
      head("Total depth").click(); out.down = ids().slice(0, 3); out.sort = head("Total depth").getAttribute("aria-sort");
      const q = t.querySelector("input"); q.value = "sonic 2025-10-2"; q.dispatchEvent(new Event("input"));
      await wait(300);
      out.narrowed = { what: t.querySelector(".what").textContent, n: ids().length, all: [...t.querySelectorAll("tbody tr")].every(r => /sonic/i.test(r.textContent) && /2025-10-2/.test(r.textContent)) };
      q.value = ""; q.dispatchEvent(new Event("input"));
      await wait(300);
      const r = t.getBoundingClientRect();
      out.box = [r.left, r.top, r.right, r.bottom]; out.view = [innerWidth, innerHeight];
      t.querySelector("tbody tr").click();
      for (let k = 0; k < 600 && !document.querySelector("#card .blog svg.card"); k++) await wait(50);
      await SBV2.settled();
      out.card = document.querySelector("#card header")?.textContent ?? "";
      out.at = [...t.querySelectorAll("tr.at")].map(r => r.children[0].textContent);
      // the hole is in sight above the drawer
      const tr = t.getBoundingClientRect();
      out.under = JSON.parse(E.pick_features(...globalThis.__mid())).map(o => o.name);
      t.querySelector(".close").click();
      out.closed = t.hidden && !document.body.classList.contains("sectioned");
      document.getElementById("card").hidden = true;
      row.querySelector(".more")?.click();
      E.set_layer(l.id, false, 1);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled();
      return out;
    });
    check(mode, "a layer's table: its rows sorted by a column and narrowed by words, and a row goes to its feature, framed above the drawer", tab.button && tab.what === "44 rows" && tab.cols > 10 && tab.asIs.join() === "SB-1,SB-2,SB-3" && tab.down.join() === "SB-10,SB-18,SB-17" && tab.sort === "descending" && tab.up[0] !== "SB-10" && /^\d+ of 44 rows$/.test(tab.narrowed.what) && tab.narrowed.n > 0 && tab.narrowed.n < 44 && tab.narrowed.all && tab.box[0] >= 0 && tab.box[2] <= tab.view[0] && tab.box[3] <= tab.view[1] && /^SB-10/.test(tab.card) && tab.at.join() === "SB-10" && tab.under.includes("SB-10") && tab.closed, `${tab.what} · ${tab.cols} columns · deepest ${tab.down.join(", ")} · ${tab.narrowed.what} · a row: ${tab.card.slice(0, 5)}`);

    // ---- a pond too small to name from far is found by name, framed, and named there
    await ask("green pond");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => /Green Pond/.test(document.querySelector("#card header")?.textContent ?? ""), null, { timeout: 60000 }).catch(() => {});
    await S(() => SBV2.settled());
    const pond = await S(() => { SBV2.engine.frame(performance.now()); const c = SBV2.engine.camera(); const n = JSON.parse(SBV2.engine.labels()).find(l => l.layer === "base/place_names" && l.name === "Green Pond"); return { head: document.querySelector("#card header")?.textContent ?? "", ftPx: c[6], box: n?.box ?? null, mid: globalThis.__mid() }; });
    check(mode, "a pond is found by name, framed by its own size, and named where it is", /Green Pond/.test(pond.head) && pond.ftPx < 1 && !!pond.box && Math.abs(pond.box[0] - pond.mid[0]) < 80 && Math.abs(pond.box[1] - pond.mid[1]) < 80, `${pond.ftPx.toFixed(2)} ft/px; name at ${pond.box?.slice(0, 2).map(v => v.toFixed(0))}`);
    await S(() => { document.getElementById("card").hidden = true; });

    // ---- what EA wrote on the drawing is written on the view, from close
    const NOTES = "design/cad_anno";
    await S(L => { SBV2.engine.set_layer(L, true, 1); SBV2.kick(); }, NOTES);
    await page.waitForFunction(L => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === L).loaded, NOTES, { timeout: 60000 }).catch(() => {});
    const lot = await S(L => { const i = JSON.parse(SBV2.engine.feature_names(L)).findIndex(n => /^LOT \d+ · [\d,]+ SF$/.test(n)); if (i >= 0) { SBV2.engine.fly_to_layer(L, i); SBV2.kick(); } return i; }, NOTES);
    await S(() => SBV2.settled());
    await page.waitForFunction(L => { SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); return JSON.parse(SBV2.engine.labels()).some(l => l.layer === L); }, NOTES, { timeout: 30000 }).catch(() => {});
    const near = await S(L => ({ ftPx: SBV2.engine.camera()[6], names: JSON.parse(SBV2.engine.labels()).filter(l => l.layer === L).map(l => l.name) }), NOTES);
    await S(() => { SBV2.engine.home(); SBV2.kick(); return SBV2.settled(); });
    const far = await S(L => { SBV2.engine.frame(performance.now()); return JSON.parse(SBV2.engine.labels()).filter(l => l.layer === L).length; }, NOTES);
    check(mode, "EA's notes are written where EA wrote them from close, and not from across the site", lot >= 0 && near.ftPx <= 2 && near.names.some(n => /^LOT \d+ · [\d,]+ SF$/.test(n)) && far === 0, `${near.names.length} notes at ${near.ftPx.toFixed(2)} ft/px (${near.names.slice(0, 3).join("; ")}); ${far} from home`);
    await S(L => { SBV2.engine.set_layer(L, false, 1); SBV2.kick(); return SBV2.settled(); }, NOTES);

    // ---- heavy work waits for the view to rest: the biggest layer there is (EA's contours, 445,000
    // edges) is switched on as a flight begins. Its geometry does not go in, and no linework is
    // reduced, in a frame of the flight; it is all there once the view is still.
    const BIG = "design/cad_contour";
    await S(L => {
      const e = SBV2.engine, f = e.frame.bind(e);
      globalThis.__F = [];
      e.frame = t => { const before = e.calm(); const r = f(t); if (r[11]) __F.push([before && e.calm(), r[14], JSON.parse(e.layers()).layers.find(l => l.id === L).loaded]); return r; };
      e.set_layer(L, true, 1);
      const c = e.camera();
      e.fly(c[0] + 900, c[1] + 500, 25, 42, c[5] * 0.6, 1.4);
      SBV2.kick();
    }, BIG);
    await page.waitForTimeout(300);
    await S(() => SBV2.settled(120000));
    const rest = await S(L => { delete SBV2.engine.frame; const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === L); return { frames: __F, loaded: l.loaded, features: l.features }; }, BIG);
    const inFlight = rest.frames.filter(f => !f[0]);
    check(mode, "a layer's geometry and its reduced linework wait for the view to rest, and are there when it does", inFlight.length >= 1 && inFlight.every(f => !f[2] && f[1] < 12) && rest.loaded && rest.features === 3159, `${inFlight.length} frames in flight, the longest ${Math.max(0, ...inFlight.map(f => f[1])).toFixed(1)} ms on layers; ${rest.frames.length - inFlight.length} at rest, the longest ${Math.max(0, ...rest.frames.filter(f => f[0]).map(f => f[1])).toFixed(1)} ms`);
    await S(L => { SBV2.engine.set_layer(L, false, 1); SBV2.engine.home(); SBV2.kick(); return SBV2.settled(); }, BIG);

    // ---- an analysis runs in a worker, fed the survey's own tiles by the page: the elevation at a
    // point, off the finest grid with ground there, is what the view's own ground says there
    const job = await S(async () => {
      const c = SBV2.engine.camera();
      const z = SBV2.engine.pick(...globalThis.__mid());
      const t0 = performance.now();
      const r = await SBV2.compute.run({ kind: "elev", x: z[0], y: z[1] });
      const ms = performance.now() - t0;
      const again = performance.now();
      const r2 = await SBV2.compute.run({ kind: "elev", x: z[0], y: z[1] });
      let refused = "";
      try { await SBV2.compute.run({ kind: "tea" }); } catch (e) { refused = e.message; }
      return { z: r.z, cell: r.cell, view: z[2], ms, ms2: performance.now() - again, same: r2.z === r.z, refused, net: SBV2.compute.net, at: [c[0], c[1]] };
    });
    check(mode, "a job runs in a worker on the survey's own nodes, fetched for it, and a job that is not one is refused by name", Number.isFinite(job.z) && Math.abs(job.z - job.view) < 6 && job.same && job.net.files >= 1 && /no such job/.test(job.refused), `${job.z?.toFixed(2)} ft on the ${job.cell}-ft grid (the view's ground: ${job.view.toFixed(2)}); ${job.ms.toFixed(0)} ms with the worker's start and ${job.net.files} files, ${job.ms2.toFixed(1)} ms again`);

    // ---- the raindrop: a drop set down in the Herman Impoundment fills it to the lower surveyed
    // invert and leaves through the south barrel and its own line to the outfall — 812.2 ft of pipe,
    // the current app's number — traced in the worker on the 1-ft and 2-ft grids, streamed for it
    await S(() => { SBV2.engine.fly(6372600, 2127750, 0, 90, 2600, 0); SBV2.kick(); return SBV2.settled(); });
    await page.keyboard.press("r");
    const armed = await S(() => ({ pressed: document.querySelector('[data-tool="raindrop"]').getAttribute("aria-pressed"), mode: document.getElementById("mode").textContent }));
    await page.mouse.click(720, 450);
    await page.waitForFunction(() => /tracing/.test(document.getElementById("mode").textContent), null, { timeout: 5000 }).catch(() => {});
    await page.waitForFunction(() => JSON.parse(SBV2.engine.work()).some(f => f.kind === "raindrop"), null, { timeout: 120000 }).catch(() => {});
    await S(() => SBV2.settled());
    const rain = await S(() => {
      const e = SBV2.engine;
      e.set_sun(180, 33); e.frame(performance.now());
      const f = JSON.parse(e.work()).find(f => f.kind === "raindrop");
      const names = JSON.parse(e.labels());
      return { f, pipe: names.filter(l => l.layer === "mywork/water").map(l => l.name), named: names.filter(l => l.layer === "mywork/features").map(l => l.name), net: SBV2.compute.net, listed: JSON.parse(e.layers()).layers.some(l => l.id === "mywork/water"), undo: e.work_history()[0] };
    });
    const row = k => rain.f?.rows.find(r => r[0] === k)?.[1] ?? "";
    const chain = rain.f?.rows[rain.f.rows.findIndex(r => r[0] === "In pipes") + 1]?.[1] ?? "";
    check(mode, "a raindrop in the Herman Impoundment leaves through the south barrel and its line: 812 ft of pipe to the outfall", armed.pressed === "true" && /raindrop/.test(armed.mode) && !!rain.f && /^812\.2 ft/.test(row("In pipes")) && chain === "herman pipe s → herman main s" && /outfall/.test(row("Ends")) && /1,341\.5/.test(row("Pond")) && /taken to work/.test(row("Storm drains")) && !rain.listed && rain.undo === 1, `${rain.f?.name}: ${row("Over the ground")} over the ground, ${row("In pipes")} in pipes (${chain}); ${row("Pond")}; ${row("Ends")}; ${rain.net.files} files, ${(rain.net.bytes / 1e6).toFixed(1)} MB`);
    check(mode, "the run is drawn with its pipes and named", rain.named.some(n => /^Raindrop 1 · /.test(n)) && rain.pipe.some(n => /^in pipe · /.test(n)), `${rain.named.join("; ")} · ${rain.pipe.join("; ")}`);
    await page.screenshot({ path: path.join(SHOTS, `${mode}_raindrop.png`) });
    // ---- water moves along the run when it is let to; left alone, the view rests
    const flow = await S(async () => {
      const E = SBV2.engine, G = SBV2.ground, wait = ms => new Promise(r => setTimeout(r, ms));
      globalThis.__light();
      const was = G.flow();
      const shot = t => { const c = document.createElement("canvas"); c.width = 400; c.height = 250; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(t); g.drawImage(SBV2.canvas, 0, 0, 400, 250); return g.getImageData(0, 0, 400, 250).data; };
      const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return n / (a.length / 4); };
      G.setFlow(false);
      await SBV2.settled();
      const t = performance.now();
      const still = differ(shot(t), shot(t + 300));
      const f0 = SBV2.frames; await wait(700); const rest = SBV2.frames - f0;
      G.setFlow(true);
      const on = E.flowing();
      const t1 = performance.now();
      const moved = differ(shot(t1), shot(t1 + 300));
      const f1 = SBV2.frames; await wait(4000); const ran = SBV2.frames - f1;
      const settles = await SBV2.settled(20000);
      G.setFlow(false);
      await wait(300);
      const f2 = SBV2.frames; await wait(700); const after = SBV2.frames - f2;
      const off = E.flowing();
      G.setFlow(was);
      return { was, still, rest, on, moved, ran, settles, after, off, box: document.querySelector("#ground .mv input").checked === was };
    });
    check(mode, "water moves along a raindrop's run when it is let to, at its own pace; left alone the view rests", flow.still === 0 && flow.rest === 0 && flow.on && flow.moved > 0.0001 && flow.ran >= 2 && flow.settles && flow.after <= 1 && !flow.off && flow.box, JSON.stringify(flow));
    // what it found is on its card as soon as it lands
    const landed = await S(() => ({ shown: !document.getElementById("card").hidden, head: document.querySelector("#card header")?.textContent ?? "", acts: [...document.querySelectorAll("#card .acts button")].map(b => b.textContent) }));
    check(mode, "a run that has landed shows its card, with no handle to reshape it by", landed.shown && /Raindrop 1/.test(landed.head) && !landed.acts.includes("Edit shape") && landed.acts.includes("Delete"), `${landed.head} · ${landed.acts.join(", ")}`);
    // ---- the ground close to the eye: grass and stones on it, its own grain back in the photograph, trees in the wind;
    // none of it in a plan view, none of it offered under the pointer, and a view left alone comes to rest
    {
      const life = await S(async () => {
        const E = SBV2.engine, G = SBV2.ground, cam = Array.from(E.camera()), q = () => JSON.parse(E.quality()), was = { grass: G.grass(), flow: G.flow() };
        const shot = () => { const c = document.createElement("canvas"); c.width = 360; c.height = 225; const g = c.getContext("2d", { willReadFrequently: true }); E.redraw(); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 360, 225); return g.getImageData(0, 0, 360, 225).data; };
        const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 12) n++; return +(n / (a.length / 4)).toFixed(3); };
        const mean = a => { let s = 0; for (let i = 0; i < a.length; i += 4) s += a[i] + a[i + 1] + a[i + 2]; return s / (a.length / 4 * 3); };
        const wait = ms => new Promise(r => setTimeout(r, ms)), at = t => globalThis.__doing?.(t);
        // (at six tenths of its size: what is close to the eye is the dearest thing there is to draw in software)
        const size = k => { const c = SBV2.canvas, r = devicePixelRatio * k; c.width = Math.round(c.clientWidth * r); c.height = Math.round(c.clientHeight * r); E.resize(c.clientWidth, c.clientHeight, r); };
        size(0.6);
        // open grass on the north side, from a few feet over it
        at("the bare ground");
        globalThis.__light();
        G.setFlow(false); G.setGrass(false);
        E.fly(6374058, 2130278, 250, 14, 60, 0); SBV2.kick(); await SBV2.settled(60000);
        // (read finely once first: the finer pictures that asks for are then in memory for every shot, and no shot differs by them)
        E.set_anisotropy(2); SBV2.kick(); await wait(300); await SBV2.settled(60000);
        E.set_anisotropy(1); SBV2.kick(); await wait(300); await SBV2.settled(60000);
        // (a picture that comes out twice: a machine that is late with the photograph is waited for)
        const sure = async () => { let last = shot(); for (let k = 0; k < 6; k++) { await wait(1500); await SBV2.settled(60000); const now = shot(); if (differ(last, now) === 0) break; last = now; } return last; };
        const bare = await sure(), none = q().grown;
        at("its grain");
        // the grain is the photograph's own light: finer, and no lighter
        E.set_anisotropy(2); SBV2.kick(); await wait(300); await SBV2.settled(60000);
        const nap = shot(); E.set_anisotropy(1);
        const back = differ(bare, shot());
        at("the grass");
        G.setGrass(true); await wait(300); await SBV2.settled(60000);
        const grown = shot(), n = q().grown, on = SBV2.engine.pick_features(450, 500);
        const f0 = SBV2.frames; await wait(1200); const rest = SBV2.frames - f0;
        at("the wind");
        // the wind: it blows while the view is in use, dies down, and the picture is the still one again
        E.set_life(true, true); E.fly(6374060, 2130278, 250, 14, 60, 0); E.frame(performance.now()); E.fly(6374058, 2130278, 250, 14, 60, 0.6);
        const t0 = performance.now(); let up = 0;
        for (let k = 0; k < 400 && performance.now() - t0 < 60000; k++) { E.frame(performance.now()); up = Math.max(up, q().wind); if (up > 0 && !E.breezing()) break; await wait(5); }
        // (put back exactly where the first picture was taken from: a view that glides to a place stops within a tenth of a pixel of it)
        E.set_life(true, false); E.fly(6374058, 2130278, 250, 14, 60, 0); SBV2.kick(); await SBV2.settled(60000); const still = differ(grown, shot());
        at("nothing over contours, a slope or a map");
        // contours are read off the ground, a slope is a reading of it: nothing grows over either; nor over a map
        G.set("photo", true); shot(); const lines = q().grown;
        G.set("slope", false); shot(); const slope = q().grown;
        G.set("photo", false);
        E.fly(6374058, 2130278, 0, 90, 300, 0); SBV2.kick(); await SBV2.settled(60000);
        const mapOn = shot(), plan = q().grown; G.setGrass(false); const map = differ(mapOn, shot());
        at("the roads");
        // and a road from beside it: a paved street and a gravel haul road, each with its own look, and as light as the photograph has it
        const roads = [];
        for (const at of [[6370710, 2129880, 28, 9, 30, 0], [6371272, 2128330, 5, 9, 45, 0]]) {
          E.set_anisotropy(1); E.fly(...at); SBV2.kick(); await SBV2.settled(60000); const flat = shot();
          E.set_anisotropy(2); SBV2.kick(); await wait(300); await SBV2.settled(60000); const own = shot();
          roads.push([differ(flat, own), +(mean(own) / mean(flat)).toFixed(3)]);
        }
        E.set_anisotropy(1); size(1);
        G.setGrass(was.grass); G.setFlow(was.flow);
        E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        return { roads, none, n, grown: differ(bare, grown), light: +(mean(grown) / mean(bare)).toFixed(3), nap: differ(bare, nap), napLight: +(mean(nap) / mean(bare)).toFixed(3), back, on: JSON.parse(on).map(f => f.label), rest, up: +up.toFixed(2), dies: !E.breezing(), still, lines, slope, plan, map, box: document.querySelector("#ground .gr input").checked === was.grass };
      });
      check(mode, "close to the ground there is grass on grass, as light as the photograph is there; none in a plan view, over contours or on a reading of the ground; and it is not offered under the pointer", life.none === 0 && life.n > 1000 && life.grown > 0.05 && Math.abs(life.light - 1) < 0.08 && life.plan === 0 && life.map === 0 && life.lines === 0 && life.slope === 0 && !life.on.some(l => /grass|stone/i.test(l)) && life.box, JSON.stringify(life));
      check(mode, "the ground's own grain comes back where the photograph has run out, and makes it no lighter or darker", life.nap > 0.1 && Math.abs(life.napLight - 1) < 0.03 && life.back === 0, `${life.nap} of the view, ${life.napLight} of its light`);
      check(mode, "a paved street and a gravel road have a road's own grain from beside them, and are no lighter or darker for it", life.roads.every(r => r[0] > 0.05 && Math.abs(r[1] - 1) < 0.03), life.roads.map(r => `${r[0]} of the view, ${r[1]} of its light`).join("; "));
      check(mode, "the wind stirs while the view is in use and dies down; a view with grass on it rests", life.up > 0 && life.dies && life.still === 0 && life.rest === 0, `up to ${life.up}; ${life.rest} frames at rest; ${life.still} changed`);
    }
    // it is one edit: undone and redone like any other, and kept between visits
    const und = await S(() => { const e = SBV2.engine; const before = JSON.parse(e.work()).length; document.getElementById("undo").click(); const mid = JSON.parse(e.work()).length; document.getElementById("redo").click(); return { before, mid, after: JSON.parse(e.work()).length, kept: /"flow"/.test(localStorage.getItem("sbv2.work.v1") ?? "") }; });
    check(mode, "a raindrop is one edit, undone and redone, and kept between visits", und.mid === und.before - 1 && und.after === und.before && und.kept, JSON.stringify(und));
    // the same drop with the south barrel taken as broken goes through the north one; with the
    // drains left out (S) it fills to the rim and runs over the ground
    const dropAgain = async () => {
      const n = await S(() => JSON.parse(SBV2.engine.work()).length);
      await page.mouse.click(720, 450);
      await page.waitForFunction(n => JSON.parse(SBV2.engine.work()).length > n && !/tracing/.test(document.getElementById("mode").textContent), n, { timeout: 120000 }).catch(() => {});
      return S(() => { const f = JSON.parse(SBV2.engine.work()).at(-1); const at = f.rows.findIndex(r => r[0] === "In pipes"); return { chain: at < 0 ? "" : f.rows[at + 1][1], pond: f.rows.filter(r => r[0] === "Pond").map(r => r[1]).join(" | "), drains: f.rows.find(r => r[0] === "Storm drains")?.[1], said: document.getElementById("mode").textContent }; });
    };
    await S(() => { document.getElementById("card").hidden = true; SBV2.tools.setBroken("herman_pipe_s", true); });
    const north = await dropAgain();
    await S(() => SBV2.tools.setBroken("herman_pipe_s", false));
    await page.keyboard.press("s");
    const dry = await dropAgain();
    await page.keyboard.press("s");
    const keptWater = await S(() => JSON.parse(localStorage.getItem("sbv2.water.v1")));
    check(mode, "a conduit taken as broken is not used, and with the drains left out the run goes over the rim", north.chain === "herman pipe n → herman main n" && /1 broken/.test(north.said) && dry.chain === "" && /1,343\.8/.test(dry.pond) && /spills over its rim/.test(dry.pond) && dry.drains === "not counted" && /left out/.test(dry.said) && keptWater.storm === true && keptWater.broken.length === 0, `broken: ${north.chain}; left out: ${dry.pond} (${dry.drains})`);
    await page.keyboard.press("Escape");
    await S(() => { const e = SBV2.engine; for (const f of JSON.parse(e.work())) if (f.kind === "raindrop") e.work_remove(f.id); localStorage.setItem("sbv2.work.v1", e.work_json()); e.home(); SBV2.kick(); return SBV2.settled(); });

    // ---- THE GOLDEN NUMBER, in the running app: Pile 1 (Fig 2), against the surface across its own
    // edge, is 278.4 cu yd of fill and -48.1 net (within 10). Worked out in the worker by the moved
    // kernels on the 1-ft survey's own nodes, fetched for it, summed at half a foot (an area this
    // narrow is; the current app sums it at a foot: 278.47).
    const gold = await S(async () => {
      const e = SBV2.engine, L = "framework/piles";
      const i = JSON.parse(e.feature_names(L)).indexOf("Pile 1 (Fig 2)");
      const flat = Array.from(e.ring(L, i));
      const ring = Array.from({ length: flat.length / 2 }, (_, k) => [flat[k * 2], flat[k * 2 + 1]]);
      const t0 = performance.now();
      try { return { i, n: ring.length, ms: performance.now() - t0, ...(await SBV2.compute.run({ kind: "volume", ring })) }; } catch (err) { return { i, why: String(err) }; }
    });
    check(mode, "the golden number: Pile 1 (Fig 2) is 278.4 cu yd of fill and -48.1 net, from the streamed survey", Math.abs(gold.fill_yd3 - 278.4) < 10 && Math.abs(gold.net_yd3 + 48.1) < 10 && gold.grid === "dem_abp" && gold.step === 0.5, gold.rows ? `${gold.fill_yd3.toFixed(3)} fill, ${gold.net_yd3.toFixed(3)} net on ${gold.grid} at ${gold.step} ft; reported as "${gold.rows.map(r => r[1]).join(" / ")}"` : JSON.stringify(gold));

    // ---- the tools: a click is a point on the ground, and the engine says what the points measure
    // (over open grass, where nothing drawn is near enough for a point to be caught by it)
    await S(() => { SBV2.engine.fly(6373900, 2130300, 0, 90, 1400, 0); SBV2.kick(); return SBV2.settled(); });
    const ftPx0 = (await S(() => Array.from(SBV2.engine.camera())))[6];
    await page.keyboard.press("d");
    const T1 = [760, 300], T2 = [1060, 300];
    await page.mouse.click(...T1); await page.mouse.move(900, 340);
    const live = await S(() => JSON.parse(SBV2.engine.tool_state()));
    // a drag with the tool in hand still moves the view, and places nothing
    const camA = await S(() => Array.from(SBV2.engine.camera()));
    await page.mouse.move(900, 500); await page.mouse.down(); await page.mouse.move(930, 520, { steps: 4 }); await page.mouse.up();
    await S(() => SBV2.settled());
    const camB = await S(() => Array.from(SBV2.engine.camera()));
    const stillOne = (await S(() => JSON.parse(SBV2.engine.tool_state()))).points;
    await S(c => { SBV2.engine.fly(c[0], c[1], NaN, NaN, NaN, 0); SBV2.kick(); return SBV2.settled(); }, camA);
    await page.mouse.click(...T2); await page.keyboard.press("Enter");
    const m1 = await made();
    const want = 300 * ftPx0;
    const len = parseFloat((m1[0]?.rows.find(r => r[0] === "Length")?.[1] ?? "").replace(/,/g, ""));
    check(mode, "a distance drawn with two clicks is the distance on the ground between them", m1.length === 1 && m1[0].kind === "distance" && Math.abs(len - want) < want * 0.01 + 0.2 && live?.points === 1 && live.text !== "", `${len} ft for ${want.toFixed(1)} ft; while drawing: "${live?.text}"`);
    check(mode, "a drag with a tool in hand moves the view and places no point", Math.hypot(camB[0] - camA[0], camB[1] - camA[1]) > ftPx0 * 10 && stillOne === 1, `moved ${Math.hypot(camB[0] - camA[0], camB[1] - camA[1]).toFixed(0)} ft, ${stillOne} point`);
    await page.keyboard.press("a");
    for (const q of [[760, 400], [960, 400], [960, 600], [760, 600]]) await page.mouse.click(...q);
    await page.mouse.dblclick(760, 600);
    const m2 = await made();
    const ac = parseFloat(m2[1]?.rows[0]?.[1] ?? ""), wantAc = (200 * ftPx0) ** 2 / 43560;
    check(mode, "an area drawn with clicks and finished with a double-click is its area on the ground", m2.length === 2 && m2[1].kind === "area" && Math.abs(ac - wantAc) < wantAc * 0.01 + 0.002, `${ac} ac for ${wantAc.toFixed(3)} ac`);
    await page.keyboard.press("Escape");
    // its card has a Volume button, which says what the kernels say
    await page.mouse.click(860, 500);
    await page.waitForFunction(() => [...document.querySelectorAll("#card .acts button")].some(b => b.textContent === "Volume"), null, { timeout: 10000 }).catch(() => {});
    await S(() => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Volume")?.click());
    await page.waitForFunction(() => !!document.querySelector("#card .note"), null, { timeout: 60000 }).catch(() => {});
    const vcard = await S(() => ({ rows: [...document.querySelectorAll("#card dt")].map(e => e.textContent), note: document.querySelector("#card .note")?.textContent ?? "" }));
    check(mode, "an area's card works out its volume when asked", vcard.rows.includes("Standing above its edge") && vcard.rows.includes("Net") && /planning-level/.test(vcard.note), vcard.note || vcard.rows.join(", "));
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => { SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); return JSON.parse(SBV2.engine.labels()).some(l => l.layer === "mywork/features"); }, null, { timeout: 30000 }).catch(() => {});
    const written = (await S(() => JSON.parse(SBV2.engine.labels()))).filter(l => l.layer === "mywork/features").map(l => l.name);
    await page.keyboard.press("Control+z");
    const afterUndo = (await made()).length;
    await page.keyboard.press("Control+y");
    const afterRedo = await made();
    const kept = await S(() => JSON.parse(localStorage.getItem("sbv2.work.v1") ?? "[]").length);
    check(mode, "what was made is written on the view, undone and redone, and kept for the next visit", written.length >= 1 && /ft|ac/.test(written.join()) && afterUndo === 1 && afterRedo.length === 2 && afterRedo[1].id === m2[1].id && kept === 2, `on the view: ${written.join(", ")}; ${afterUndo} after undo, ${afterRedo.length} after redo, ${kept} kept`);
    // out of the app: GeoJSON the current app reads (WGS84 and State Plane), and a table
    await S(() => globalThis.__head("work"));
    const files = await S(() => ({ ll: SBV2.engine.work_export("geojson"), sp: SBV2.engine.work_export("geojson-6418"), csv: SBV2.engine.work_export("csv"), dxf: SBV2.engine.work_export("dxf"), buttons: [...document.querySelectorAll("#layers .out:not(.file) button")].map(b => b.textContent) }));
    const [gll, gsp] = [JSON.parse(files.ll || "{}"), JSON.parse(files.sp || "{}")];
    const c0 = gll.features?.[0]?.geometry.coordinates[0] ?? [], s0 = gsp.features?.[0]?.geometry.coordinates[0] ?? [];
    // and as a drawing: release-12 DXF in State Plane feet, a distance open and an area closed
    const dl = files.dxf.split("\r\n");
    const dxfSaid = { polylines: dl.filter((v, i) => v === "POLYLINE" && dl[i - 1] === "0").length, closed: dl.filter((v, i) => v === "1" && dl[i - 1] === "70" && dl[i - 3] === "66").length, ends: files.dxf.endsWith("0\r\nEOF\r\n") && files.dxf.includes("AC1009"), x: Number(dl[dl.indexOf("VERTEX") + 4]) };
    check(mode, "what was made goes out as GeoJSON (WGS84 and State Plane), as a table and as a DXF drawing", gll.features?.length === 2 && gsp.features?.length === 2 && gsp.crs?.properties.name.endsWith("6418") && c0[0] < -122.5 && c0[0] > -122.8 && c0[1] > 38.9 && c0[1] < 39.1 && s0[0] > 6.36e6 && s0[0] < 6.38e6 && gsp.features[1].geometry.type === "Polygon" && Math.abs(gsp.features[0].properties.length_ft - len) < 1 && files.csv.split("\n").length === 4 && files.buttons.length === 6 && files.buttons.slice(4).join() === "Table,Report" && dxfSaid.polylines === 2 && dxfSaid.closed === 1 && dxfSaid.ends && dxfSaid.x > 6.36e6 && dxfSaid.x < 6.38e6, `first point ${c0.map(v => v.toFixed(5))} / ${s0.map(v => v.toFixed(0))}; ${files.csv.split("\n")[1]?.slice(0, 60)}`);
    // snapping: a point placed a few pixels from a vertex of something drawn lands exactly on it
    const coords = () => S(() => JSON.parse(SBV2.engine.work_export("geojson-6418")).features.map(f => f.geometry.coordinates));
    const c1 = await coords();
    await page.keyboard.press("d");
    await page.mouse.move(T1[0] + 4, T1[1] + 3);
    const snapSaid = await S(() => document.querySelector("#mode .d")?.textContent ?? "");
    await page.mouse.click(T1[0] + 4, T1[1] + 3);
    await page.mouse.click(T1[0] + 4, T1[1] + 90);
    await page.keyboard.press("Enter");
    await page.keyboard.press("Escape");
    const c2 = await coords();
    check(mode, "a point placed four pixels from a vertex snaps onto it exactly, and the tool says so", c2.length === 3 && c2[2][0][0] === c1[0][0][0] && c2[2][0][1] === c1[0][0][1] && /^on /.test(snapSaid), `"${snapSaid}"; ${c2[2]?.[0]} on ${c1[0][0]}`);
    await page.keyboard.press("Control+z");
    // changing a shape: drag a point, add one, take one out — each one edit, each undone
    const lengthNow = async () => (await made())[0].rows.find(r => r[0] === "Length")[1];
    const len0 = await lengthNow();
    await S(id => { SBV2.engine.edit(id); SBV2.kick(); }, m1[0].id);
    await page.mouse.move(...T2); await page.mouse.down(); await page.mouse.move(T2[0], T2[1] + 100, { steps: 5 }); await page.mouse.up();
    const dragged = parseFloat((await lengthNow()).replace(/,/g, "")), wantDrag = Math.hypot(300, 100) * ftPx0;
    await page.mouse.dblclick((T1[0] + T2[0]) / 2, (T1[1] + T2[1] + 100) / 2);
    const added = (await coords())[0].length;
    await page.mouse.dblclick((T1[0] + T2[0]) / 2, (T1[1] + T2[1] + 100) / 2);
    const taken = (await coords())[0].length;
    await page.keyboard.press("Escape");
    const stopped = await S(() => SBV2.engine.editing());
    for (let k = 0; k < 3; k++) await page.keyboard.press("Control+z");
    const lenBack = await lengthNow();
    check(mode, "a shape is changed by dragging a point, a double-click adds or removes one, and each is one edit to undo", Math.abs(dragged - wantDrag) < wantDrag * 0.01 + 0.5 && added === 3 && taken === 2 && stopped === -1 && lenBack === len0 && (await made()).length === 2, `${dragged} ft for ${wantDrag.toFixed(0)}; ${added} then ${taken} points; back to ${lenBack}`);
    // a click on a measurement, with no tool in hand, opens its card
    await page.mouse.click(910, 300);
    await page.waitForFunction(() => document.querySelectorAll("#card dd").length > 0, null, { timeout: 10000 }).catch(() => {});
    const wcard = await S(() => ({ head: document.querySelector("#card header")?.textContent ?? "", rows: [...document.querySelectorAll("#card dt")].map(e => e.textContent) }));
    check(mode, "a measurement's card says what it measures", /Distance 1/.test(wcard.head) && wcard.rows.includes("Length") && wcard.rows.includes("Over the ground"), `${wcard.head}: ${wcard.rows.join(", ")}`);
    // the ground along it, as a chart; pointing at the chart marks the place on the view
    const chart = await S(() => { const b = document.querySelector("#card .profile svg")?.getBoundingClientRect(); return b ? [b.left, b.top, b.width, b.height] : null; });
    // (the ground along the line, every pixel of it: the mark is a few of them)
    const strip = () => S(([x, y]) => { const c = document.createElement("canvas"); c.width = 340; c.height = 60; const k = SBV2.canvas.width / SBV2.canvas.clientWidth; SBV2.engine.set_sun(180, 33); SBV2.engine.frame(performance.now()); c.getContext("2d").drawImage(SBV2.canvas, (x - 20) * k, (y - 30) * k, 340 * k, 60 * k, 0, 0, 340, 60); return Array.from(c.getContext("2d").getImageData(0, 0, 340, 60).data); }, T1);
    const before = chart ? await strip() : null;
    if (chart) await page.mouse.move(chart[0] + chart[2] * 0.5, chart[1] + chart[3] * 0.5);
    const along = await S(() => document.querySelector("#card .profile p")?.textContent ?? "");
    const marked = chart ? changed(before, await strip()) : 0;
    check(mode, "a distance's card draws the ground along it, and pointing at the chart marks the place on the view", !!chart && /ft along · ground [\d,.]+ ft/.test(along) && marked > 0 && marked < 0.1, `"${along}", ${(marked * 100).toFixed(3)} % of the view changed`);
    await page.mouse.move(1200, 700);
    // put everything back as it was for the checks that follow
    await S(() => { for (const m of JSON.parse(SBV2.engine.work())) SBV2.engine.work_remove(m.id); SBV2.engine.tool(""); localStorage.removeItem("sbv2.work.v1"); document.getElementById("card").hidden = true; SBV2.kick(); return SBV2.settled(); });
    // ---- what it takes for the impoundment to overtop: asked from the water body's own card, answered by the
    // worker from the pack's tiles with the survey's numbers, and the water raised on the view by a slider
    const overAt = await S(async () => {
      const E = SBV2.engine, ID = "design/gis_water";
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const was = { cam: Array.from(E.camera()), on: row().on, opacity: row().opacity };
      E.set_layer(ID, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !row().loaded; k++) await new Promise(r => setTimeout(r, 50));
      E.fly_to_layer(ID, JSON.parse(E.feature_names(ID)).indexOf("Herman Impoundment")); SBV2.kick();
      await SBV2.settled(60000);
      const r = SBV2.canvas.getBoundingClientRect();
      return { was, x: r.left + r.width / 2, y: r.top + r.height / 2 };
    });
    // the card, by a click on the water; then its button
    await page.mouse.click(overAt.x, overAt.y);
    const over = await S(async was => {
      const E = SBV2.engine, ID = "design/gis_water", cam = was.cam;
      const shot = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); return g.getImageData(0, 0, 160, 100).data; };
      const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return +(n / (a.length / 4)).toFixed(3); };
      for (let k = 0; k < 100 && document.getElementById("card").hidden; k++) await new Promise(r => setTimeout(r, 50));
      const card = document.getElementById("card"), title = card.querySelector("header b")?.textContent;
      // the water's NAME stands there too, and is what a click on it finds first: the water body is "also here"
      const button = () => [...card.querySelectorAll(".acts button")].find(b => b.textContent === "Overtopping");
      for (let n = card.querySelectorAll("footer button").length, k = 0; k < n && !button(); k++) {
        card.querySelectorAll("footer button")[0]?.click();
        await new Promise(r => setTimeout(r, 200));
      }
      const b = button();
      if (!b) return { title, button: false, also: [...card.querySelectorAll("footer button")].map(x => x.textContent) };
      // (the view as it is without the analysis: the card's own mark on the impoundment aside, which goes with the card)
      E.unmark();
      const before = shot();
      b.click();
      for (let k = 0; k < 1200 && !card.querySelector(".stage input"); k++) await new Promise(r => setTimeout(r, 50));
      const rows = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent]));
      const range = card.querySelector(".stage input"), out = card.querySelector(".stage output");
      await SBV2.settled(60000);
      const atFirst = { said: out?.textContent, px: shot(), names: JSON.parse(E.labels()).map(l => l.name).filter(n => /ft$/.test(n)) };
      // the rim band came with the answer: a grid on the water's own layer, read under the pointer as feet above the rim's low point
      const reads = (x, y) => JSON.parse(E.values_at(x, y) || "[]").find(v => v.layer === "mywork/water") ?? null;
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight;
      const band = { unit: null, found: 0, least: 9, at: null };
      for (let j = 0.03; j < 1; j += 0.03) for (let i = 0.012; i < 1; i += 0.012) {
        const p = E.pick(i * W, j * H);
        const v = p.length ? reads(p[0], p[1]) : null;
        if (v) { band.found++; band.unit = v.unit; if (v.value < band.least) { band.least = v.value; band.at = [p[0], p[1]]; } }
      }
      range.value = range.max; range.dispatchEvent(new Event("input"));
      await SBV2.settled(60000);
      const atTop = { said: out.textContent, px: shot(), band: band.at ? reads(band.at[0], band.at[1])?.value ?? null : null };
      range.value = "0"; range.dispatchEvent(new Event("input"));
      await SBV2.settled(60000);
      const atLow = { said: out.textContent, px: shot() };
      // the rim's overflow as a what-if: a raindrop from the rim's low point that is not let fall back into the water it left
      const rimB = [...card.querySelectorAll(".acts button")].find(b => /^Rim overflow/.test(b.textContent));
      const n0 = SBV2.tools.made().length, rimLabel = rimB?.textContent ?? "", rimTitle = rimB?.title ?? "";
      rimB?.click();
      for (let k = 0; k < 2400 && rimB && !/Traced|No route/.test(rimB.textContent); k++) await new Promise(r => setTimeout(r, 50));
      const rim = { label: rimLabel, title: rimTitle, said: rimB?.textContent ?? "", made: SBV2.tools.made().slice(n0).map(m => ({ kind: m.kind, name: m.name, at: m.at, rows: m.rows })) };
      // made under its name in one edit: one undo takes it away
      rim.undos = 0;
      for (let k = 0; k < 3 && SBV2.tools.made().length > n0; k++) { E.work_undo(); rim.undos++; }
      rim.left = SBV2.tools.made().length - n0;
      card.querySelector("header .close").click();
      await SBV2.settled(60000);
      const gone = shot();
      band.gone = !!band.at && reads(band.at[0], band.at[1]) === null;
      band.kept = atTop.band;
      E.set_layer(ID, was.on, was.opacity);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return { title, button: true, band, rows, note: card.querySelector(".note")?.textContent, rim, steps: Number(range.max) + 1, first: atFirst.said, names: atFirst.names, top: atTop.said, low: atLow.said, raised: differ(before, atFirst.px), more: differ(atFirst.px, atTop.px), less: differ(atFirst.px, atLow.px), gone: differ(before, gone) };
        }, overAt.was);
    check(mode, "the impoundment's overtopping is asked from its card and answered with the survey's numbers, and a slider raises the water", over.button && over.title === "Herman Impoundment" && /^1,336\.45 ft · surveyed Aug 2026/.test(over.rows?.["Water level"] ?? "") && /^1,341\.55 ft · \+5\.10 ft · 109\.2 ac-ft · through /.test(over.rows["First discharge"] ?? "") && /^1,343\.54 ft/.test(over.rows["Sandbag crest"] ?? "") && /^1,343\.84 ft · \+7\.39 ft · 160\.7 ac-ft/.test(over.rows["Rim spill"] ?? "") && /planning-level/.test(over.note ?? "") && over.steps === 44 && /^1,341\.55 ft · 22\.2 ac · 109\.2 ac-ft · leaving through /.test(over.first) && /over the rim$/.test(over.top) && /^1,336\.45 ft .* 5\.10 ft to go$/.test(over.low) && over.raised > 0.01 && over.more > 0.002 && over.less > 0.002 && over.gone < 0.01, `${over.title}; ${JSON.stringify(over.rows)}; ${over.steps} levels; "${over.first}" / "${over.top}" / "${over.low}"; view changed ${over.raised}, ${over.more}, ${over.less}; after closing ${over.gone}; names ${over.names?.join(" | ")}`);
    check(mode, "where the water would go over the rim if the pipes did not carry it is traced as a what-if: a raindrop from the rim's low point, named for what it assumes", over.rim?.label === "Rim overflow, what if" && /would go over the rim at 1,343\.84 ft if .* did not carry it: a what-if/.test(over.rim.title) && over.rim.said === "Traced" && over.rim.made.length === 1 && over.rim.made[0].kind === "raindrop" && over.rim.made[0].name === "Herman Impoundment rim overflow · what-if" && over.rim.undos === 1 && over.rim.left === 0, JSON.stringify(over.rim));
    check(mode, "the analysis's rim band is on the view with it: where the water gets out, read under the pointer in feet above the rim's low point, and gone with the card", over.band && over.band.unit === "ft above the rim's low point" && over.band.found > 10 && over.band.least < 1.5 && over.band.kept === over.band.least && over.band.gone, JSON.stringify(over.band));

    // a drawing sheet lies on the ground where it was registered: a picture layer, fetched when switched on,
    // drawn under the linework, inside its rectangle and nowhere else, and gone again when switched off
    // (a sheet drafted on a turned grid is a turned plan in a transparent frame, so about half its rectangle changes)
    const sheet = await S(async () => {
      const E = SBV2.engine, ID = "design/sheet_c_103", cam = Array.from(E.camera());
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const shot = () => { const c = document.createElement("canvas"); c.width = 288; c.height = 180; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 288, 180); return g.getImageData(0, 0, 288, 180).data; };
      const before = row();
      // its footprint first (the layer's own geometry), to fly to it; then the view with the sheet off
      E.set_layer(ID, true, 0.85); SBV2.kick();
      for (let k = 0; k < 400 && !(row().loaded && row().picture); k++) await new Promise(r => setTimeout(r, 50));
      const arrived = row();
      E.fly_to_layer(ID, -1); SBV2.kick();
      await SBV2.settled(60000);
      const on = shot();
      const light = d => { let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] > 200 && d[i + 2] > 200) n++; return n / (d.length / 4); };
      // where on the view the rectangle is: the sheet's four corners, projected by picking the ground back
      E.set_layer(ID, false, 0.85); SBV2.kick();
      await SBV2.settled(60000);
      const off = shot();
      let inside = 0, outside = 0, nIn = 0, nOut = 0;
      const [x0, y0, x1, y1] = [6370568.887, 2129343.982, 6370922.387, 2129677.482];
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight;
      for (let j = 4; j < 180; j += 8) for (let i = 4; i < 288; i += 8) {
        const p = E.pick((i + 0.5) * W / 288, (j + 0.5) * H / 180), k = (j * 288 + i) * 4;
        if (!p.length) continue;
        const d = Math.abs(on[k] - off[k]) + Math.abs(on[k + 1] - off[k + 1]) + Math.abs(on[k + 2] - off[k + 2]) > 24;
        // a margin either side of the edge: a sample is a block of pixels, and the footprint's own outline is drawn there
        if (p[0] > x0 + 12 && p[0] < x1 - 12 && p[1] > y0 + 12 && p[1] < y1 - 12) { nIn++; if (d) inside++; }
        else if (p[0] < x0 - 12 || p[0] > x1 + 12 || p[1] < y0 - 12 || p[1] > y1 + 12) { nOut++; if (d) outside++; }
      }
      const found = JSON.parse(E.pick_features(W / 2, H / 2)).map(f => f.layer);
      E.set_layer(ID, true, 0.85); SBV2.kick();
      await SBV2.settled(60000);
      const picked = JSON.parse(E.pick_features(W / 2, H / 2)).filter(f => f.layer === ID).map(f => f.name);
      const net = SBV2.stream.net.files;
      E.set_layer(ID, false, 0.85); SBV2.kick();
      E.set_layer(ID, true, 0.85); SBV2.kick();
      await SBV2.settled(60000);
      const again = SBV2.stream.net.files - net;
      E.set_layer(ID, before.on, before.opacity);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return { before, arrived, lightOn: light(on), lightOff: light(off), inside, nIn, outside, nOut, found, picked, again, sheets: JSON.parse(E.layers()).layers.filter(l => l.picture !== null && l.id.startsWith("design/sheet_")).length };
    });
    check(mode, "a drawing sheet lies on the ground where it was registered: inside its rectangle and nowhere else", sheet.before.picture === false && !sheet.before.on && Math.abs(sheet.before.opacity - 0.85) < 1e-6 && sheet.arrived.picture === true && sheet.sheets === 14 && sheet.nIn > 40 && sheet.inside / sheet.nIn > 0.4 && sheet.nOut > 20 && sheet.outside === 0 && !sheet.found.includes("design/sheet_c_103") && sheet.picked.join() === "C-103" && sheet.again === 0, `${sheet.sheets} sheets; C-103: ${sheet.inside} of ${sheet.nIn} samples inside changed, ${sheet.outside} of ${sheet.nOut} outside; picked ${sheet.picked.join()}; fetched again ${sheet.again}`);

    // ---- the area that drains through the ground: the streams of the site as lines that run downhill when
    // water is let to move, and the area itself as numbers on a grid the engine colours and reads back at the
    // pointer (both worked out when the pack was built)
    const acc = await S(async () => {
      const E = SBV2.engine, G = SBV2.ground, cam = Array.from(E.camera()), wait = ms => new Promise(r => setTimeout(r, ms));
      const ST = "framework/accum_streams", RA = "framework/accum_raster";
      const row = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
      const shot = t => { const c = document.createElement("canvas"); c.width = 400; c.height = 250; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(t); g.drawImage(SBV2.canvas, 0, 0, 400, 250); return g.getImageData(0, 0, 400, 250).data; };
      const differ = (a, b, by = 24) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > by) n++; return n / (a.length / 4); };
      const before = [row(ST), row(RA)];
      const was = G.flow();
      // the hillside east of the impoundment, from above
      E.fly(6374300, 2127900, 0, 89, 3500, 0); SBV2.kick();
      await SBV2.settled(60000);
      const t = performance.now();
      G.setFlow(true);
      const idle = differ(shot(t), shot(t + 300));
      G.setFlow(false);
      const bare = shot(t);
      E.set_layer(ST, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !row(ST).loaded; k++) await wait(50);
      await SBV2.settled(60000);
      const lines = shot(t);
      // a stream under the pointer says what it is
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight;
      let named = "";
      for (let j = 0.3; j < 0.75 && !named; j += 0.02) for (let i = 0.3; i < 0.8 && !named; i += 0.01) named = JSON.parse(E.pick_features(i * W, j * H)).find(f => f.layer === ST)?.name ?? "";
      const still = differ(shot(t), shot(t + 300));
      G.setFlow(true);
      const moved = differ(shot(t), shot(t + 300));
      G.setFlow(false);
      // the grid: nothing is said of it until it is on and has arrived
      const silent = E.values_at(6373929, 2127877);
      E.set_layer(RA, true, 0.75); SBV2.kick();
      for (let k = 0; k < 400 && !row(RA).values.arrived; k++) await wait(50);
      await SBV2.settled(60000);
      const washed = differ(lines, shot(t), 12);
      const arrived = [row(ST), row(RA)];
      // read where the most ground of the site drains through one cell (the pack's verify names the place), and off the survey
      const most = JSON.parse(E.values_at(6373929, 2127877) || "[]"), off = E.values_at(6360000, 2127877);
      // and under the pointer: the status line says it, and the layer's scale marks it
      E.fly(6373929, 2127877, 0, 89, 1200, 0); SBV2.kick();
      await SBV2.settled(60000);
      const r = SBV2.canvas.getBoundingClientRect();
      globalThis.__row(RA);
      SBV2.canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: r.left + W / 2, clientY: r.top + H / 2, bubbles: true }));
      // (read at most once a frame, and a frame is slow on a software renderer)
      const box = document.querySelector('#layers .scale[data-layer="framework/accum_raster"]');
      for (let k = 0; k < 200 && (!/upstream/.test(document.getElementById("coords").textContent) || box?.querySelector(".mark").hidden); k++) await wait(50);
      const said = { status: document.getElementById("coords").textContent, mark: box ? !box.querySelector(".mark").hidden && parseFloat(box.querySelector(".mark").style.left) : null, ticks: box ? [...box.querySelectorAll(".ticks span")].map(s => s.textContent).join(" ") : "", unit: box?.querySelector(".unit").textContent };
      SBV2.canvas.dispatchEvent(new PointerEvent("pointerleave", { bubbles: true }));
      E.set_layer(ST, before[0].on, before[0].opacity); E.set_layer(RA, before[1].on, before[1].opacity);
      G.setFlow(was);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return { before: before.map(r => [r.on, r.values?.arrived ?? null]), features: arrived[0].features, classes: arrived[0].classes.map(c => c.name), scale: [arrived[1].values.lo, arrived[1].values.hi, arrived[1].values.log, arrived[1].values.unit, arrived[1].values.stops.length], opacity: arrived[1].opacity, drawn: differ(bare, lines), named, idle, still, moved, washed, silent, most, off, said };
    });
    check(mode, "the site's streams are lines that run downhill when water is let to move", !acc.before[0][0] && acc.features === 101 && acc.classes.join() === "order 1,order 2,order 3,order 4" && acc.drawn > 0.003 && /^Stream · order [1-4]$/.test(acc.named) && acc.still === 0 && acc.moved > acc.idle + 0.0003, JSON.stringify({ features: acc.features, drawn: acc.drawn, named: acc.named, idle: acc.idle, still: acc.still, moved: acc.moved }));
    check(mode, "the area that drains through the ground is numbers the engine colours and reads back: on the ground, in the status line, on the layer's scale", !acc.before[1][0] && acc.before[1][1] === false && acc.scale.join() === "0.02,1000,true,ac upstream,6" && Math.abs(acc.opacity - 0.75) < 1e-6 && acc.washed > 0.1 && acc.silent === "" && acc.off === "" && acc.most.length === 1 && acc.most[0].layer === "framework/accum_raster" && Math.abs(Math.log(acc.most[0].value / 197.82)) < 0.03 && acc.most[0].along > 0.8 && acc.most[0].along < 0.9 && /≈ 200 ac upstream/.test(acc.said.status) && Math.abs(acc.said.mark - acc.most[0].along * 100) < 0.2 && acc.said.ticks === "0.1 1 10 100 1k" && acc.said.unit === "ac upstream", JSON.stringify({ scale: acc.scale, washed: acc.washed, most: acc.most, said: acc.said }));

    // ---- the design storm: what the ground is (a layer of kinds, read by name), and the storms the builder
    // ran, shown in a drawer across the foot of the view
    const design = await S(async () => {
      const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
      const ID = "framework/cover", row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const before = row();
      E.set_layer(ID, true, before.opacity); SBV2.kick();
      for (let k = 0; k < 400 && !row().values.arrived; k++) await wait(50);
      await SBV2.settled(60000);
      const on = row();
      // the impoundment is open water; a decision unit is mine waste; off the survey there is nothing to say
      const at = (x, y) => JSON.parse(E.values_at(x, y) || "[]").map(v => v.name).join();
      const read = { water: at(6372711, 2127863), waste: at(6371660, 2129057), off: at(6360000, 2127863) };
      globalThis.__row(ID);
      const key = document.querySelector('#layers .key[data-layer="framework/cover"]');
      const legend = { kinds: key ? key.children.length : 0, bar: !!document.querySelector('#layers .scale[data-layer="framework/cover"]') };
      // the storms: asked for from the layers panel's own button
      const button = [...document.querySelectorAll("#layers .deeds button")].find(b => b.textContent === "Results");
      const net = SBV2.stream.net.files;
      button?.click();
      for (let k = 0; k < 200 && !document.querySelector("#storm .sum"); k++) await wait(50);
      const drawer = document.getElementById("storm"), pick = drawer.querySelector("select");
      const text = () => ({ storm: pick.value, sum: drawer.querySelector(".sum")?.textContent ?? "", peaks: drawer.querySelector(".peaks")?.textContent ?? "", what: drawer.querySelector(".what").textContent, cats: [...drawer.querySelectorAll("table")[0].querySelectorAll("tbody tr")].map(r => r.textContent), ponds: [...drawer.querySelectorAll("table")[1].querySelectorAll("tbody tr")].map(r => r.textContent), goes: drawer.querySelectorAll("table")[2].querySelectorAll("tbody tr").length, lines: drawer.querySelectorAll("svg path").length });
      const first = text();
      const fetched = SBV2.stream.net.files - net;
      const inside = (() => { const r = drawer.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight && r.height <= innerHeight * 0.49; })();
      pick.value = "100:24"; pick.dispatchEvent(new Event("change"));
      const big = text();
      pick.value = "25:1"; pick.dispatchEvent(new Event("change"));
      const hour = text();
      // one drawer at a time: when another says it is opening, this one is put away
      document.dispatchEvent(new CustomEvent("sbv2:drawer", { detail: "table" }));
      const turned = drawer.hidden;
      await SBV2.storm.open("25:24");
      const again = { shown: SBV2.storm.shown(), files: SBV2.stream.net.files - net - fetched };
      drawer.querySelector(".close").click();
      E.set_layer(ID, before.on, before.opacity); SBV2.kick();
      await SBV2.settled(60000);
      return { before: [before.on, before.values.arrived, before.opacity], names: on.values.names.length, classes: on.classes.length, read, legend, button: !!button, first, fetched, inside, big, hour, turned, again, closed: drawer.hidden };
    });
    check(mode, "what the ground is, for the storm's curve numbers, is a layer of kinds read by name", !design.before[0] && design.before[1] === false && Math.abs(design.before[2] - 0.6) < 1e-6 && design.names === 8 && design.classes === 8 && design.read.water === "Open water · CN 100" && /^Mine waste .* · CN 94$/.test(design.read.waste) && design.read.off === "" && design.legend.kinds === 8 && !design.legend.bar, JSON.stringify({ read: design.read, legend: design.legend }));
    check(mode, "the design storm opens across the foot of the view on the 25-year storm, with the recorded numbers: catchments, ponds on all the ground that meets them (the current app's impoundment stops at 1,337.27 ft on under half of it), what size a pond's conduit would have to be, the peak by how the rain falls, where the water goes, hydrographs", design.button && design.first.storm === "25:24" && /356\.7 ac-ft runs off/.test(design.first.sum) && /1,035 cfs/.test(design.first.sum) && /978\.49 ac · CN 82\.2/.test(design.first.sum) && /6\.40 in in 24 h/.test(design.first.what) && /provisional/.test(design.first.what) && design.first.cats.length === 3 && /Clear Lake — direct overland403\.0382\.04\.36146\.554\.6439/.test(design.first.cats[0]) && design.first.ponds.some(p => /^Herman Impoundment84\.0933\.11,336\.451,338\.041\.59held, 3\.51 ft to spare$/.test(p)) && design.first.ponds.some(p => /^Frog Pond163\.76.*out through pond culvert → Green Pond$/.test(p)) && design.first.ponds.some(p => /^pond culvert carries 235 cfs at the peak: needs about 44 in corrugated \(n 0\.024\) at 14\.9 % off the lidar, size not surveyed$/.test(p)) && design.first.ponds.some(p => /^Green Pond6\.7372\.2.*out through green outlet$/.test(p)) && /^Peak by how the rain falls: Type IA 1,035 cfs · Type I 1,631 cfs · nested 1,002 cfs · the volume the same$/.test(design.first.peaks) && design.first.goes === 4 && design.first.lines === 4 && design.fetched === 1 && design.inside, JSON.stringify(design.first).slice(0, 700));
    check(mode, "another storm is another answer from the same chunk; drawers take turns", /502\.7 ac-ft/.test(design.big.sum) && design.big.storm === "100:24" && /1\.05 in in 1 h/.test(design.hour.what) && design.hour.sum !== design.big.sum && design.turned && design.again.shown === "25:24" && design.again.files <= 1 && design.closed, JSON.stringify({ big: design.big.sum, hour: design.hour.sum, hourWhat: design.hour.what, turned: design.turned, again: design.again }));

    // ---- the excavation against the lidar: the design's excavation bottom less the ground, worked out when the
    // pack was built — cut and fill either side of no change (which is not drawn), and each limit of excavation
    // with the cut inside it
    const iso = await S(async () => {
      const E = SBV2.engine, cam = Array.from(E.camera()), wait = ms => new Promise(r => setTimeout(r, ms));
      const ID = "design/isopach", LOT13 = [6370733.4, 2129540.6];
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const shot = () => { const c = document.createElement("canvas"); c.width = 400; c.height = 250; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 400, 250); return g.getImageData(0, 0, 400, 250).data; };
      const before = row();
      E.fly(LOT13[0], LOT13[1], 0, 89, 700, 0); SBV2.kick();
      await SBV2.settled(60000);
      const bare = shot(), silent = E.values_at(LOT13[0], LOT13[1]);
      E.set_layer(ID, true, before.opacity); SBV2.kick();
      for (let k = 0; k < 400 && !(row().values.arrived && row().loaded); k++) await wait(50);
      await SBV2.settled(60000);
      const on = shot();
      // redder where it is cut: the pixels that changed, and how much redder they are than they were
      let n = 0, red = 0;
      for (let i = 0; i < on.length; i += 4) if (Math.abs(on[i] - bare[i]) + Math.abs(on[i + 1] - bare[i + 1]) + Math.abs(on[i + 2] - bare[i + 2]) > 24) { n++; red += (on[i] - on[i + 2]) - (bare[i] - bare[i + 2]); }
      // inside Lot 13's limit, and 45 ft outside any (the design is the ground there: nothing)
      const cut = JSON.parse(E.values_at(LOT13[0], LOT13[1]) || "[]"), none = E.values_at(6370733, 2129400);
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight, r = SBV2.canvas.getBoundingClientRect();
      SBV2.canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: r.left + W / 2, clientY: r.top + H / 2, bubbles: true }));
      globalThis.__row(ID);
      for (let k = 0; k < 200 && !/design less ground/.test(document.getElementById("coords").textContent); k++) await wait(50);
      const box = document.querySelector(`#layers .scale[data-layer="${ID}"]`);
      const said = { status: document.getElementById("coords").textContent, mark: box ? !box.querySelector(".mark").hidden && parseFloat(box.querySelector(".mark").style.left) : null, ticks: box ? [...box.querySelectorAll(".ticks span")].map(s => s.textContent).join(" ") : "", unit: box?.querySelector(".unit").textContent, bar: box?.querySelector(".bar").style.background ?? "" };
      const under = JSON.parse(E.pick_features(W / 2, H / 2)).filter(f => f.layer === ID).map(f => [f.name, f.inside]);
      const l = row();
      return { before: [before.on, before.values?.arrived ?? null, before.opacity.toFixed(2)], cam, features: l.features, scale: [l.values.lo, l.values.hi, l.values.log, l.values.unit, l.values.stops.length], provenance: l.provenance, changed: n / (on.length / 4), red: n ? red / n : 0, silent, cut, none, said, under, at: [r.left + W / 2, r.top + H / 2] };
    });
    await page.mouse.click(iso.at[0], iso.at[1]);
    await page.waitForFunction(() => document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
    // (whatever else lies under the pointer is offered beside it)
    await S(() => { if (!/Lot 13/.test(document.querySelector("#card header")?.textContent ?? "")) [...document.querySelectorAll("#card footer button")].find(b => /Limit of excavation — Lot 13/.test(b.textContent))?.click(); });
    await page.waitForFunction(() => /Lot 13/.test(document.querySelector("#card header")?.textContent ?? "") && [...document.querySelectorAll("#card dt")].some(d => d.textContent === "cut yd3"), null, { timeout: 30000 }).catch(() => {});
    // a limit is an area: its card works out its volume, and — lying on the excavation's surface — the cut to it,
    // by the same kernel inside its own ring (the ring as the pack holds it, to a 128th of a foot: a cell or two
    // on its edge fall the other way from the source's own ring, which the native test holds to the last figure)
    await S(() => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Volume")?.click());
    await page.waitForFunction(() => !!document.querySelector("#card .note"), null, { timeout: 60000 }).catch(() => {});
    const isoCard = await S(async cam => {
      const E = SBV2.engine;
      const out = { head: document.querySelector("#card header")?.textContent ?? "", rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), note: document.querySelector("#card .note")?.textContent ?? "" };
      document.querySelector("#card .close")?.click();
      SBV2.canvas.dispatchEvent(new PointerEvent("pointerleave", { bubbles: true }));
      E.set_layer("design/isopach", false, 0.7);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return out;
    }, iso.cam);
    check(mode, "the excavation against the lidar is cut either side of no change: red where it is dug, nothing where the design is the ground, read back in feet", iso.before.join() === "false,false,0.70" && iso.features === 15 && iso.scale.join() === "-1.2,1.2,false,ft, design less ground,4" && /7,556 yd³ of cut over 203,975 ft², no fill/.test(iso.provenance) && iso.changed > 0.05 && iso.red > 25 && iso.silent === "" && iso.none === "" && iso.cut.length === 1 && iso.cut[0].layer === "design/isopach" && Math.abs(iso.cut[0].value + 1) < 0.03 && Math.abs(iso.cut[0].along - 0.2 / 2.4) < 0.02 && /≈ -1 ft, design less ground/.test(iso.said.status) && Math.abs(iso.said.mark - iso.cut[0].along * 100) < 0.2 && iso.said.ticks === "-1.2 -0.6 0 0.6 1.2" && /rgba\(228, 90, 74, 0\.93\).*rgba\(79, 140, 230, 0\.93\)/.test(iso.said.bar), JSON.stringify({ before: iso.before, features: iso.features, scale: iso.scale, changed: iso.changed, red: iso.red, cut: iso.cut, none: iso.none, said: iso.said }));
    check(mode, "a limit of excavation says the cut inside it, beside EA's own area times its depth", iso.under.some(u => u[0] === "Limit of excavation — Lot 13" && u[1]) && /Lot 13/.test(isoCard.head) && isoCard.rows["cut"] === "846.4 cu yd" && isoCard.rows["ea area x depth"] === "846.3 cu yd" && isoCard.rows["depth"] === "1 ft" && isoCard.rows["sheet"] === "C-103", JSON.stringify({ under: iso.under, card: isoCard }));
    check(mode, "an area lying on the excavation says the cut to its bottom when its volume is asked: the kernel inside its own ring", /^850 cu yd over 22,84\d sq ft$/.test(isoCard.rows["Cut to the residential excavation bottom"] ?? "") && "Standing above its edge" in isoCard.rows && /residential excavation bottom: .*not an EA TIN, compared at 1 ft/.test(isoCard.note), `${isoCard.rows["Cut to the residential excavation bottom"]} · ${isoCard.note}`);

    // ---- the TEM geophysics: a slice through the ground's resistivity is worked out when its layer is switched on —
    // the worker grids the soundings once and reads every slice off that grid — and is a layer of values like any other
    const tem = await S(async () => {
      const { engine: E, tem: T, compute: C, stream } = SBV2;
      const layer = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
      const row = () => globalThis.__row("invest/tem_slice");
      const until = async (f, ms = 60000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await new Promise(r => setTimeout(r, 50)); return !!f(); };
      localStorage.removeItem("sbv2.tem.v1");
      const out = { declared: { worked: layer("invest/tem_slice")?.worked, values: layer("invest/tem_slice")?.values, on: layer("invest/tem_slice")?.on }, before: C.net.files };
      // its group is opened, and its box ticked: that is the whole of asking
      globalThis.__row("invest/tem_slice");
      row()?.querySelector("input").click();
      out.answered = await until(() => T.shown() && layer("invest/tem_slice").values?.arrived);
      const s = T.shown(), v = layer("invest/tem_slice").values;
      out.first = { said: s?.said, have: s?.have, nodes: s?.model.nodes, method: s?.model.method, soundings: s?.soundings, unit: v?.unit, log: v?.log, lo: v?.lo, hi: v?.hi, stops: v?.stops.length, files: C.net.files - out.before };
      out.ticks = [...document.querySelectorAll('#layers .scale[data-layer="invest/tem_slice"] .ticks span')].map(t => t.textContent).join(" ");
      const box = document.querySelector("#layers .worked");
      out.controls = { said: box?.querySelector("output")?.textContent, max: box?.querySelector("input[type=range]")?.max, value: box?.querySelector("input[type=range]")?.value, depth: box?.querySelector(".seg button")?.getAttribute("aria-pressed"), note: box?.querySelector(".note")?.textContent };
      // what the slice says where a sounding stands, against what that sounding measured: the middle of all of them
      const m = JSON.parse(new TextDecoder().decode(await stream.fetchChunk("g/tem")));
      const mid = l => (m.top_ft[l] + m.bot_ft[l]) / 2;
      const own = (k, d) => { let l = 0; while (l < m.nl - 2 && d >= mid(l + 1)) l++; if (d <= mid(0)) return m.r[k * m.nl]; const f = Math.min(1, (d - mid(l)) / (mid(l + 1) - mid(l))); return 10 ** (Math.log10(m.r[k * m.nl + l]) * (1 - f) + Math.log10(m.r[k * m.nl + l + 1]) * f); };
      const off = d => { const a = []; for (let k = 0; k < m.n; k++) { const r = E.values_at(m.x[k], m.y[k]); const mine = r ? JSON.parse(r).find(x => x.layer === "invest/tem_slice") : null; if (mine) a.push(Math.abs(Math.log10(mine.value) - Math.log10(own(k, d)))); } a.sort((p, q) => p - q); return { n: a.length, mid: +a[a.length >> 1]?.toFixed(4) }; };
      out.near30 = off(30);
      // the slice as a grid for a GIS: one zip, its first file the ASCII grid — read back here
      const z = T.grid("invest/tem_slice");
      const dv = z ? new DataView(z.bytes.buffer) : null;
      const nameLen = dv ? dv.getUint16(26, true) : 0, size = dv ? dv.getUint32(18, true) : 0;
      const asc = z ? new TextDecoder().decode(z.bytes.subarray(30 + nameLen, 30 + nameLen + size)).trimEnd().split("\n") : [];
      const vals = asc.slice(6).flatMap(r => r.split(" ").map(Number));
      out.grid = { name: z?.name, file: z ? new TextDecoder().decode(z.bytes.subarray(30, 30 + nameLen)) : "", head: asc.slice(0, 6).map(l => l.replace(/\s+/g, " ")).join("|"), held: vals.filter(v => v !== -9999).length, cells: vals.length, button: !box.querySelector("button.out").hidden };
      const at = (k = 500) => { const r = E.values_at(m.x[k], m.y[k]); return r ? JSON.parse(r).find(x => x.layer === "invest/tem_slice")?.value : null; };
      out.at30 = at();
      // another depth: the slider is moved, and the answer comes off the kept grid — no file, no gridding, a few milliseconds
      const range = box.querySelector("input[type=range]");
      const files = C.net.files;
      const t0 = performance.now();
      range.value = "120";
      range.dispatchEvent(new Event("input", { bubbles: true }));
      out.moved = await until(() => /^120 ft below ground/.test(T.shown()?.said ?? ""));
      out.deep = { ms: Math.round(performance.now() - t0), said: T.shown()?.said, files: C.net.files - files, at: at(), near: off(120), same: document.querySelector("#layers .worked input[type=range]") === range, kept: JSON.parse(localStorage.getItem("sbv2.tem.v1") ?? "{}").depth };
      // a level slice: at one elevation, the model wherever that is in the ground
      box.querySelectorAll(".seg button")[1].click();
      out.levelled = await until(() => /^elevation/.test(T.shown()?.said ?? ""));
      const lev = T.setting().elev;
      out.level = { said: T.shown()?.said, elev: lev, have: T.shown()?.have, min: +range.min, max: +range.max, value: +range.value, pressed: box.querySelectorAll(".seg button")[1].getAttribute("aria-pressed") };
      // above the highest ground there is no slice to draw
      await T.set({ elev: +range.max });
      out.top = { have: T.shown()?.have, row: T.shown()?.rows[1][1] };
      // back to a depth; off, the layer says nothing at a point; on again, it is there without being asked for anew
      await T.set({ datum: "depth", depth: 30 });
      out.back = { said: T.shown()?.said, at: at() };
      row().querySelector("input").click();
      out.off = { on: layer("invest/tem_slice").on, at: at() ?? null, controls: !!document.querySelector("#layers .worked") };
      const jobs = C.net.files;
      row().querySelector("input").click();
      await until(() => !!document.querySelector("#layers .worked"));
      out.on = { at: at(), files: C.net.files - jobs, controls: !!document.querySelector("#layers .worked") };
      return out;
    });
    const t1 = tem.first;
    check(mode, "the TEM slice is worked out when its layer is switched on: 1,032 soundings kriged on a 20-ft grid in the worker, 30 ft below ground, drawn on its scale and saying what each sounding measured where it stands; it leaves as a grid for a GIS", tem.declared.worked === "tem" && tem.declared.values === null && !tem.declared.on && tem.answered && /^30 ft below ground · layer 7 of 20 \(29\.6–37\.6 ft\)$/.test(t1.said) && t1.have === 3305 && t1.nodes === 3305 && t1.method === "krig" && t1.soundings === 1032 && t1.unit === "Ω·m" && t1.log && t1.lo === 4 && t1.hi === 48 && t1.stops === 11 && t1.files === 1 && tem.ticks === "5 10 20" && tem.controls.said === t1.said && tem.controls.max === "394" && tem.controls.value === "30" && tem.controls.depth === "true" && /kriging · spherical variogram/.test(tem.controls.note) && tem.near30.n === 1032 && tem.near30.mid < 0.05 && tem.grid.name === "tem_slice_30ft.zip" && tem.grid.file === "tem_slice_30ft.asc" && /^ncols 69\|nrows 79\|xllcenter 6370940\.000\|yllcenter 2127080\.000\|cellsize 20\|NODATA_value -9999$/.test(tem.grid.head) && tem.grid.held === 3305 && tem.grid.cells === 69 * 79 && tem.grid.button, `${t1.said} · ${t1.have} nodes · ${t1.lo}–${t1.hi} ${t1.unit} · ticks ${tem.ticks} · ${t1.files} file · median |slice − sounding| ${tem.near30.mid} log10 over ${tem.near30.n} · ${tem.grid.name}: ${tem.grid.head}`);
    check(mode, "another depth is read off the kept grid: the slider moves, no file is fetched, and the slice is the model there; a level slice is cut at an elevation", tem.moved && /^120 ft below ground · layer 13 of 20/.test(tem.deep.said) && tem.deep.files === 0 && tem.deep.same && tem.deep.kept === 120 && tem.deep.at !== tem.at30 && tem.deep.near.mid < 0.05 && tem.levelled && /^elevation [\d,]+ ft/.test(tem.level.said) && tem.level.pressed === "true" && tem.level.min === 935 && tem.level.max === 1404 && tem.level.value === tem.level.elev && tem.level.have > 0 && tem.top.have === 0 && /does not reach/.test(tem.top.row) && /^30 ft below ground/.test(tem.back.said) && tem.back.at === tem.at30 && !tem.off.on && tem.off.at === null && !tem.off.controls && tem.on.at === tem.at30 && tem.on.files === 0 && tem.on.controls, `120 ft in ${tem.deep.ms} ms, ${tem.deep.files} files, ${tem.at30?.toFixed(2)} → ${tem.deep.at?.toFixed(2)} Ω·m at ID501 · ${tem.level.said} (${tem.level.have} nodes; ${tem.level.min}–${tem.level.max}) · above the ground ${tem.top.have} · off ${tem.off.at} · on again ${tem.on.at?.toFixed(2)}`);

    // maps derived from the same grid: an interval of the model as one value a node, and the top of its conductor
    const dmap = await S(async () => {
      const { engine: E, tem: T, compute: C } = SBV2;
      const layer = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
      const row = () => globalThis.__row("invest/tem_map");
      const until = async (f, ms = 60000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await new Promise(r => setTimeout(r, 50)); return !!f(); };
      localStorage.removeItem("sbv2.temmap.v1");
      const files = C.net.files;
      const out = { declared: layer("invest/tem_map")?.worked };
      row()?.querySelector("input").click();
      out.answered = await until(() => T.map.shown() && layer("invest/tem_map").values?.arrived);
      const box = document.querySelector('#layers .worked[data-layer="invest/tem_map"]');
      const rows = () => Object.fromEntries(T.map.shown()?.rows ?? []);
      const scale = () => { const v = layer("invest/tem_map").values; return v ? { lo: v.lo, hi: v.hi, log: v.log, unit: v.unit } : null; };
      out.interval = { said: T.map.shown()?.said, lead: T.map.shown()?.rows[0][0], g: rows()["Geometric mean, median"], cond: rows()["Conductance, median"], scale: scale(), shown: box?.querySelector("output")?.textContent, from: box?.querySelector('input[aria-label="From, ft"]')?.value, to: box?.querySelector('input[aria-label="To, ft"]')?.value, files: C.net.files - files };
      // the same interval shown as its conductance: another scale, in siemens
      const show = box.querySelector('select[aria-label="Shown as"]:not([hidden])');
      show.value = "cond";
      show.dispatchEvent(new Event("change", { bubbles: true }));
      await until(() => T.map.shown()?.rows[0][0] === "Conductance, median");
      out.cond = { scale: scale(), ticks: [...document.querySelectorAll('#layers .scale[data-layer="invest/tem_map"] .ticks span')].map(t => t.textContent).join(" "), lead: T.map.shown()?.rows[0][0] };
      // the top of the conductor: how far down the model first goes below 10 ohm-m
      [...box.querySelectorAll(".seg button")][1].click();
      await until(() => T.map.shown()?.what === "top");
      out.top = { said: T.map.shown()?.said, found: rows()["Found"], depth: rows()["Depth, median"], thick: rows()["Thickness, median"], surface: rows()["At the surface"], scale: scale(), have: T.map.shown()?.have, thr: box.querySelector('input[aria-label="Resistivity, Ω·m"]')?.value, hiddenInterval: box.querySelector(".ask").hidden };
      // read under the pointer like any layer of values: where the top is found, feet below ground
      const m = JSON.parse(new TextDecoder().decode(await SBV2.stream.fetchChunk("g/tem")));
      const reads = []; for (let k = 0; k < m.n; k += 7) { const r = E.values_at(m.x[k], m.y[k]); const mine = r ? JSON.parse(r).find(x => x.layer === "invest/tem_map") : null; if (mine) reads.push(mine); }
      out.read = { n: reads.length, unit: reads[0]?.unit, least: Math.min(...reads.map(r => r.value)), most: Math.max(...reads.map(r => r.value)) };
      // a resistivity nothing in the model is below: refused in words, and the row does not wait for ever
      await T.map.set({ thr: 0.01 });
      await until(() => !!T.map.why());
      out.none = { why: T.map.why(), said: box.querySelector("output")?.textContent, shown: T.map.shown() };
      await T.map.set({ thr: 10, what: "interval", ishow: "rhoG" });
      out.back = { lead: T.map.shown()?.rows[0][0], kept: JSON.parse(localStorage.getItem("sbv2.temmap.v1") ?? "{}").what };
      // the grid is the slice's: gridded another way, the map is another map
      const before = T.map.shown()?.rows[0][1];
      await T.set({ method: "idw" });
      await until(() => /inverse distance/.test(T.map.shown()?.note ?? ""));
      out.idw = { note: T.map.shown()?.note, differs: T.map.shown()?.rows[0][1] !== before, slice: T.shown()?.model.method };
      await T.set({ method: "krig" });
      await until(() => /kriging/.test(T.map.shown()?.note ?? ""));
      out.krig = T.map.shown()?.rows[0][1] === before;
      row().querySelector("input").click();
      out.off = { on: layer("invest/tem_map").on, controls: !!document.querySelector('#layers .worked[data-layer="invest/tem_map"]') };
      return out;
    });
    check(mode, "maps derived from the same grid, with the current app's recorded numbers: the top 30 ft as one value a node (14.9 Ω·m, 0.64 S), and the top of the conductor (below 10 Ω·m at 3,186 of 3,305 nodes, 23.7 ft down, 26.8 ft thick, 947 at the surface)", dmap.declared === "temmap" && dmap.answered && dmap.interval.lead === "Geometric mean, median" && /^14\.9 Ω·m/.test(dmap.interval.g) && /^0\.64 S/.test(dmap.interval.cond) && /^0–30 ft below ground: 14\.9 Ω·m at the median/.test(dmap.interval.said) && dmap.interval.shown === dmap.interval.said && dmap.interval.from === "0" && dmap.interval.to === "30" && dmap.interval.files === 0 && dmap.interval.scale.lo === 4 && dmap.interval.scale.hi === 48 && dmap.interval.scale.unit === "Ω·m" && dmap.cond.lead === "Conductance, median" && dmap.cond.scale.unit === "S" && dmap.cond.scale.log && dmap.cond.scale.lo !== 4 && dmap.cond.ticks.length > 0 && /^3,186 of 3,305 nodes/.test(dmap.top.found) && /^23\.7 ft/.test(dmap.top.depth) && /^26\.8 ft/.test(dmap.top.thick) && /^947 nodes/.test(dmap.top.surface) && dmap.top.have === 3186 && dmap.top.scale.unit === "ft below ground" && dmap.top.scale.lo === 0 && !dmap.top.scale.log && dmap.top.thr === "10" && dmap.top.hiddenInterval && dmap.read.n > 100 && dmap.read.unit === "ft below ground" && dmap.read.least >= 0 && dmap.read.most < 394, `${dmap.interval.said} · conductance ${dmap.cond.scale.lo}–${dmap.cond.scale.hi} S (${dmap.cond.ticks}) · ${dmap.top.said} · read at ${dmap.read.n} soundings: ${dmap.read.least?.toFixed(1)} to ${dmap.read.most?.toFixed(1)} ft`);
    check(mode, "a map that cannot be made says why; the map follows the slice's own grid; off, its controls go", /nothing below 0\.01 Ω·m/.test(dmap.none.why) && /^No map: nothing below/.test(dmap.none.said) && dmap.none.shown === null && dmap.back.lead === "Geometric mean, median" && dmap.back.kept === "interval" && /inverse distance/.test(dmap.idw.note) && dmap.idw.differs && dmap.idw.slice === "idw" && dmap.krig && !dmap.off.on && !dmap.off.controls, `${dmap.none.said} · gridded by ${dmap.idw.slice}: ${dmap.idw.differs ? "another map" : "the same"} · back ${dmap.krig}`);

    // two interpretations of the same model, read against the borings and the water: the base of waste, and the
    // conductive zones between the impoundment and the lake — each with the current app's recorded numbers
    const interp = await S(async () => {
      const { engine: E, tem: T, compute: C } = SBV2;
      const layer = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
      const row = re => globalThis.__row(re.test("Base of waste") ? "invest/tem_waste" : "invest/tem_seep");
      const until = async (f, ms = 60000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await new Promise(r => setTimeout(r, 50)); return !!f(); };
      const rows = p => Object.fromEntries(p.shown()?.rows ?? []);
      for (const k of ["sbv2.temwaste.v1", "sbv2.temseep.v1"]) localStorage.removeItem(k);
      const out = { files: C.net.files, declared: [layer("invest/tem_waste")?.worked, layer("invest/tem_seep")?.worked] };
      row(/Base of waste/).querySelector("input").click();
      out.wasteAnswered = await until(() => T.waste.shown() && layer("invest/tem_waste").values?.arrived);
      const wbox = document.querySelector('#layers .worked[data-layer="invest/tem_waste"]');
      out.wasteNotes = JSON.parse(E.notes());
      out.waste = { said: T.waste.shown()?.said, finding: T.waste.shown()?.finding, shown: wbox?.querySelector("output")?.textContent, kind: wbox?.querySelector("output")?.dataset.finding, listed: wbox?.querySelectorAll(".rows dt").length, borings: rows(T.waste)["Error, borings only"], tem: rows(T.waste)["Error, borings + TEM"], mean: rows(T.waste)["Error, average of holes"], r: rows(T.waste)["TEM break vs contact"], volume: rows(T.waste)["Waste volume"], unit: layer("invest/tem_waste").values?.unit, have: T.waste.shown()?.have, files: C.net.files - out.files };
      // the report sheet says what this layer says, while it is on the view
      { const doc = SBV2.report(); out.sheet = { tem: doc.includes("<span>TEM geophysics</span>"), waste: doc.includes(">Base of waste<"), finding: doc.includes((T.waste.shown()?.said ?? "\u0000").slice(0, 30).replace(/&/g, "&amp;")) }; }
      const show = wbox.querySelector('select[aria-label="Shown as"]');
      show.value = "se";
      show.dispatchEvent(new Event("change", { bubbles: true }));
      await until(() => layer("invest/tem_waste").values?.unit === "ft, standard error");
      out.se = { unit: layer("invest/tem_waste").values?.unit, lo: layer("invest/tem_waste").values?.lo };
      row(/Base of waste/).querySelector("input").click();
      row(/Conductive zones/).querySelector("input").click();
      out.seepAnswered = await until(() => T.seep.shown() && layer("invest/tem_seep").values?.arrived);
      const zbox = document.querySelector('#layers .worked[data-layer="invest/tem_seep"]');
      out.notes = JSON.parse(E.notes());
      out.seep = { said: T.seep.shown()?.said, finding: T.seep.shown()?.finding, below: rows(T.seep)["Conductive below"], low: rows(T.seep)["Lowest connecting ρ"], length: rows(T.seep)["Route length"], median: rows(T.seep)["Band median ρ"], joined: rows(T.seep)["Zones joining both"], band: rows(T.seep)["Band"], unit: layer("invest/tem_seep").values?.unit, thr: zbox?.querySelector("input[type=number]")?.value, shown: zbox?.querySelector("output")?.textContent };
      // a threshold set by hand above the worst point of the route: the two waters are joined
      const thr = zbox.querySelector("input[type=number]");
      thr.value = "10.1";
      thr.dispatchEvent(new Event("change", { bubbles: true }));
      await until(() => T.seep.shown()?.finding === "joined");
      out.joined = { said: T.seep.shown()?.said, below: rows(T.seep)["Conductive below"] };
      await T.seep.set({ thr: 0 });
      row(/Conductive zones/).querySelector("input").click();
      out.off = [layer("invest/tem_waste").on, layer("invest/tem_seep").on, !!document.querySelector('#layers .worked[data-layer="invest/tem_seep"]')];
      out.notesOff = JSON.parse(E.notes());
      out.refusedNotes = [E.set_notes("x", "{}"), E.set_notes("x", "nonsense"), E.set_notes("x", "")];
      return out;
    });
    check(mode, "the base of waste, between the holes: the borings' logged contacts kriged over the dry survey footprint, and the TEM does not earn its place (±12.4 ft borings only, ±12.2 with the TEM, ±12.8 for their plain average; r = 0.45 over 13 holes); five borings proposed where the map is least sure", interp.declared.join() === "temwaste,temseep" && interp.wasteAnswered && interp.waste.finding === "flat" && interp.waste.kind === "flat" && /^Between holes the logged base varies more than 13 borings resolve/.test(interp.waste.said) && interp.waste.shown === interp.waste.said && interp.waste.listed === 9 && interp.waste.borings === "±12.4 ft · used" && interp.waste.tem === "±12.2 ft" && interp.waste.mean === "±12.8 ft" && interp.waste.r === "r = 0.45 · 13 holes" && /yd³/.test(interp.waste.volume) && interp.waste.unit === "ft of waste" && interp.waste.have > 2500 && interp.waste.have < 3305 && interp.waste.files === 1 && interp.se.unit === "ft, standard error" && interp.se.lo === 0 && JSON.stringify(interp.wasteNotes) === '{"invest/tem_waste":[0,5]}', `${interp.waste.said} · ${interp.waste.volume} · ${interp.waste.have} dry nodes · ${interp.waste.files} file`);
    check(mode, "the report sheet carries what a TEM layer on the view says: the base of waste and what it found", interp.sheet?.tem && interp.sheet.waste && interp.sheet.finding, JSON.stringify(interp.sheet));
    check(mode, "the conductive zones 0 to 100 ft under the impoundment's water: conductive below 6.32 Ω·m, the least-resistive way to the lake 951 ft long and 10.0 Ω·m at its worst point (drawn on the view, and gone with its layer), no zone joining the two; set by hand above that, one does", interp.seepAnswered && interp.seep.finding === "path" && /^6\.32 Ω·m · the band's most conductive tenth/.test(interp.seep.below) && interp.seep.low === "10.0 Ω·m" && interp.seep.length === "951 ft" && /^10\.5 Ω·m/.test(interp.seep.median) && interp.seep.joined === "none" && /1,236–1,336 ft elevation/.test(interp.seep.band) && interp.seep.unit === "Ω·m" && interp.seep.thr === "" && interp.seep.shown === interp.seep.said && /^A continuous zone below 10\.1 Ω·m joins/.test(interp.joined.said) && interp.joined.below === "10.1 Ω·m · set by hand" && interp.off.join() === "false,false,false" && JSON.stringify(interp.notes) === '{"invest/tem_seep":[1,1]}' && JSON.stringify(interp.notesOff) === "{}" && interp.refusedNotes.join() === "false,false,true", `${interp.seep.said} · ${interp.seep.below} · route ${interp.seep.length} · by hand: ${interp.joined.said}`);

    // the ground cut open to the slice: a rectangle of the survey's surface lowered, wearing the model that is under it.
    // The model is a block of colour on the GPU, so moving the cut or deepening it is a number in the frame: nothing is asked for.
    const cutc = await S(async () => {
      const { engine: E, tem: T, compute: C, kick } = SBV2;
      const until = async (f, ms = 60000) => { const t = performance.now(); while (!f() && performance.now() - t < ms) await new Promise(r => setTimeout(r, 50)); return !!f(); };
      const px = (x, y) => { const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0); const k = SBV2.canvas.width / SBV2.canvas.clientWidth; return Array.from(g.getImageData(Math.round(x * k), Math.round(y * k), 1, 1).data.slice(0, 3)); };
      const m = JSON.parse(new TextDecoder().decode(await SBV2.stream.fetchChunk("g/tem")));
      const k = m.id.indexOf("ID501"), [cx, cy] = [m.x[k], m.y[k]];
      const box = T.controls();
      const tick = [...box.querySelectorAll("label.opt input")].find(i => /Cut the ground/.test(i.parentElement.textContent));
      // straight down on a sounding, the slice on: the pixel there is the draped slice over the photograph
      E.fly(cx, cy, 0, 90, 500, 0); kick();
      await SBV2.settled(60000);
      const r = SBV2.canvas.getBoundingClientRect(), mid = [r.width / 2, r.height / 2];
      localStorage.removeItem("sbv2.tem.v1");
      const out = { before: JSON.parse(E.cut()), draped: px(mid[0], mid[1]), here: box.querySelector(".here").hidden, files: C.net.files };
      tick.click();
      out.asked = await until(() => JSON.parse(E.cut()).volume);
      // (ticking it tilts a view that is straight down; this check looks straight down)
      E.fly(cx, cy, 0, 90, 500, 0); kick();
      await SBV2.settled(60000);
      const cut = JSON.parse(E.cut());
      out.cut = cut.cut; out.volume = cut.volume; out.kept = T.setting().cut;
      const inside = cut.cut && cx > cut.cut.rect[0] && cx < cut.cut.rect[2] && cy > cut.cut.rect[1] && cy < cut.cut.rect[3];
      out.inside = inside;
      // the floor of the cut is the slice at its own depth, in its scale's own colour, solid
      const v = JSON.parse(E.layers()).layers.find(l => l.id === "invest/tem_slice").values;
      const colourOf = val => { const t = Math.log(val / v.lo) / Math.log(v.hi / v.lo); const at = s => Math.log(s.at / v.lo) / Math.log(v.hi / v.lo); let i = 0; while (i < v.stops.length - 2 && t > at(v.stops[i + 1])) i++; const f = Math.min(1, Math.max(0, (t - at(v.stops[i])) / (at(v.stops[i + 1]) - at(v.stops[i])))); const h = s => [1, 3, 5].map(o => parseInt(s.color.slice(o, o + 2), 16)); const [a, b] = [h(v.stops[i]), h(v.stops[i + 1])]; return a.map((c, j) => Math.round(c + (b[j] - c) * f)); };
      // (the pick still finds the ground that was there: the slice is read at the same place)
      const read = () => { const p = E.pick(mid[0], mid[1]); const said = E.values_at(cx, cy); return { ground: p.length ? p[2] : null, slice: said ? JSON.parse(said).find(q => q.layer === "invest/tem_slice")?.value ?? null : null }; };
      const far = (a, b) => Math.max(...a.map((c, j) => Math.abs(c - b[j])));
      const at30 = read();
      out.floor30 = { px: px(mid[0], mid[1]), want: colourOf(at30.slice), value: at30.slice };
      out.floor30.off = far(out.floor30.px, out.floor30.want);
      out.changed = far(out.floor30.px, out.draped);
      // deeper: the slider is moved and the cut is deeper in the same instant — the engine was told a number
      const range = box.querySelector("input[type=range]");
      range.value = "150";
      range.dispatchEvent(new Event("input", { bubbles: true }));
      out.atOnce = JSON.parse(E.cut()).cut?.value;
      await until(() => /^150 ft below ground/.test(T.shown()?.said ?? ""));
      const at150 = read();
      out.floor150 = { px: px(mid[0], mid[1]), want: colourOf(at150.slice), value: at150.slice };
      out.floor150.off = far(out.floor150.px, out.floor150.want);
      out.blockFiles = C.net.files - out.files;
      // outside the cut the ground is as it was: the draped slice over the photograph
      const edge = [mid[0] + (cut.cut.rect[2] - cx + 40) / E.camera()[6], mid[1]];
      out.outside = { px: px(edge[0], edge[1]), ground: E.pick(edge[0], edge[1])[2] };
      // a level slice cuts to an elevation
      await T.set({ datum: "elev", elev: 1250 });
      out.level = JSON.parse(E.cut()).cut;
      // the cut is under the middle of the view: the view is moved, and the ground opens where it now looks
      const centre = () => { const r = JSON.parse(E.cut()).cut.rect; return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]; };
      const asked = C.net.files;
      E.fly(cx + 200, cy - 100, 0, 90, 500, 0); kick();
      await SBV2.settled(60000);
      await until(() => Math.abs(centre()[0] - (cx + 200)) <= 1, 5000);
      out.followed = [centre()[0] - (cx + 200), centre()[1] - (cy - 100), C.net.files - asked, T.setting().follow, box.querySelector(".here").hidden];
      // let go, it stays where it was as the view moves on; "Here" brings it to the middle of the view
      [...box.querySelectorAll("label.opt input")].find(i => /under the view/.test(i.parentElement.textContent)).click();
      E.fly(cx + 60, cy + 150, 0, 90, 500, 0); kick();
      await SBV2.settled(60000);
      await new Promise(r => setTimeout(r, 300));
      out.stayed = [centre()[0] - (cx + 200), centre()[1] - (cy - 100), box.querySelector(".here").hidden];
      box.querySelector(".here").click();
      out.moved = [centre()[0] - (cx + 60), centre()[1] - (cy + 150)];
      await T.set({ follow: true });
      // closed again: the ground is the ground, and the layer off takes the cut with it
      tick.click();
      out.closed = JSON.parse(E.cut()).cut;
      tick.click();
      // (the panel is drawn again at every switch: the row is found anew)
      const row = () => globalThis.__row("invest/tem_slice");
      row().querySelector("input").click();
      out.offWithLayer = JSON.parse(E.cut()).cut;
      row().querySelector("input").click();
      await until(() => JSON.parse(E.cut()).cut);
      out.backWithLayer = !!JSON.parse(E.cut()).cut;
      await T.set({ cut: false, datum: "depth", depth: 30, rect: null });
      out.end = JSON.parse(E.cut()).cut;
      out.refused = [E.set_cut(0, 0, 0, 10, false, 5), E.set_cut(0, 0, 10, 10, false, 0), E.clear_cut()];
      return out;
    });
    check(mode, "the ground is cut open to the slice: a rectangle of the survey's surface is lowered and wears the model under it, its floor the slice at its own depth in the scale's own colour", cutc.before.cut === null && cutc.here && cutc.asked && cutc.inside && cutc.kept && cutc.cut.value === 30 && !cutc.cut.level && cutc.volume.size.join() === "69,79,128" && Math.abs(cutc.volume.deep_ft - 393.7) < 0.1 && cutc.floor30.off <= 22 && cutc.floor150.off <= 22 && Math.max(...cutc.floor30.px.map((c, j) => Math.abs(c - cutc.floor150.px[j]))) > 30, `cut ${JSON.stringify(cutc.cut?.rect)} · block ${cutc.volume?.size.join(" x ")} to ${cutc.volume?.deep_ft} ft · 30 ft: ${cutc.floor30.value?.toFixed(2)} Ω·m drawn ${cutc.floor30.px} for ${cutc.floor30.want} (draped it was ${cutc.draped}) · 150 ft: ${cutc.floor150.value?.toFixed(2)} Ω·m drawn ${cutc.floor150.px} for ${cutc.floor150.want}`);
    check(mode, "deepening the cut asks for nothing: the engine is told a number as the slider moves; a level slice cuts to an elevation; the cut stays under the middle of the view as the view moves (and where it was, let go), is closed, and goes with its layer", cutc.atOnce === 150 && cutc.blockFiles === 0 && cutc.level?.level === true && cutc.level.value === 1250 && Math.abs(cutc.followed[0]) <= 1 && Math.abs(cutc.followed[1]) <= 1 && cutc.followed[2] === 0 && cutc.followed[3] === true && cutc.followed[4] === true && Math.abs(cutc.stayed[0]) <= 1 && Math.abs(cutc.stayed[1]) <= 1 && cutc.stayed[2] === false && Math.abs(cutc.moved[0]) <= 1 && Math.abs(cutc.moved[1]) <= 1 && cutc.closed === null && cutc.offWithLayer === null && cutc.backWithLayer && cutc.end === null && cutc.refused.join() === "false,false,false" && cutc.outside.ground > 1000, `closed ${JSON.stringify(cutc.closed)} · off with its layer ${JSON.stringify(cutc.offWithLayer)}, back ${cutc.backWithLayer} · ground beside it ${cutc.outside.ground?.toFixed(1)} ft · at once ${cutc.atOnce} ft · ${cutc.blockFiles} files · level ${JSON.stringify(cutc.level)} · followed the view to within ${cutc.followed.slice(0, 2).map(v => Number(v).toFixed(1))} ft, ${cutc.followed[2]} files · let go, stayed (${cutc.stayed.slice(0, 2).map(v => Number(v).toFixed(1))}) · "Here" off by ${cutc.moved.map(v => v.toFixed(1))} ft`);

    await S(async () => { SBV2.engine.set_layer("invest/tem_soundings", true, 1); SBV2.kick(); for (let k = 0; k < 200 && !SBV2.engine.fly_to_layer("invest/tem_soundings", -1); k++) await new Promise(r => setTimeout(r, 100)); SBV2.kick(); return SBV2.settled(60000); });
    await page.screenshot({ path: path.join(SHOTS, `${mode}_tem.png`) });
    // under the pointer the slice is read as the number it is, and marked on its scale
    const spot = await S(() => { const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(); const on = (x, y) => { const p = E.pick(x, y); const v = p.length ? E.values_at(p[0], p[1]) : ""; return !!v && JSON.parse(v).some(q => q.layer === "invest/tem_slice"); }; /* (a place well inside the slice, not on its edge: its neighbours are on it too) */ for (let y = 200; y < r.height - 200; y += 40) for (let x = 400; x < r.width - 200; x += 40) if (on(x, y) && on(x - 40, y) && on(x + 40, y) && on(x, y - 40) && on(x, y + 40)) return [x + r.left, y + r.top]; return null; });
    if (spot) await page.mouse.move(spot[0], spot[1]);
    await page.waitForFunction(() => /Ω·m/.test(document.getElementById("coords").textContent), null, { timeout: 20000 }).catch(() => {});
    const hov = await S(() => ({ text: document.getElementById("coords").textContent, mark: document.querySelector('#layers .scale[data-layer="invest/tem_slice"] .mark')?.hidden === false }));
    check(mode, "under the pointer the slice says its resistivity, the number itself, and its scale carries a mark there", !!spot && /·\s+[\d.]+ Ω·m/.test(hov.text) && !/[≈≤≥] [\d.]+ Ω·m/.test(hov.text) && hov.mark, hov.text);
    // a click there, where nothing else is: what the model says down that point, over what the nearest sounding measured
    let probed = null;
    if (spot) {
      // (a place on the slice that no feature is under: the soundings' layer is put away for the click)
      await S(() => { SBV2.engine.set_layer("invest/tem_soundings", false, 1); SBV2.kick(); return SBV2.settled(30000); });
      const free = await S(([sx, sy]) => { const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(); for (let d = 0; d < 400; d += 24) for (const [ox, oy] of [[d, 0], [0, d], [-d, 0], [0, -d]]) { const [x, y] = [sx - r.left + ox, sy - r.top + oy]; const p = E.pick(x, y); if (p.length && !JSON.parse(E.pick_features(x, y)).length && E.values_at(p[0], p[1]).includes("invest/tem_slice")) return [x + r.left, y + r.top]; } return null; }, spot);
      if (free) {
        await page.mouse.click(free[0], free[1]);
        await page.waitForFunction(() => !!document.querySelector("#card .sounding svg") || [...document.querySelectorAll("#card dl dt")].some(d => d.textContent === "No reading"), null, { timeout: 60000 }).catch(() => {});
        probed = await S(() => {
          const card = document.getElementById("card");
          const pairs = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent ?? ""]));
          const out = { head: card.querySelector("header")?.textContent ?? "", paths: card.querySelectorAll(".sounding svg path").length, mark: !!card.querySelector(".sounding svg line.at"), at: pairs["At the slice"] ?? "", near: pairs["Nearest sounding"] ?? "", ground: pairs["Ground"] ?? "", note: card.querySelector("p.note")?.textContent ?? "", go: [...card.querySelectorAll(".acts button")].map(b => b.textContent).find(t => /^ID\d+$/.test(t)) ?? "", pin: [...card.querySelectorAll(".acts button")].some(b => b.textContent === "Pin"), refused: pairs["No reading"] ?? "" };
          card.hidden = true;
          return out;
        });
      }
      await S(() => { SBV2.engine.set_layer("invest/tem_soundings", true, 1); SBV2.kick(); return SBV2.settled(30000); });
    }
    check(mode, "a click on the slice where nothing else is opens what the model says down that point: the model layer by layer over what the nearest sounding measured, the slice ruled across, and the sounding a click away", !!probed && /^TEM at this point/.test(probed.head) && probed.paths === 2 && probed.mark && /^[\d.]+ Ω·m · 30 ft down · layer 7 of 20$/.test(probed.at) && /^ID\d+ · \d+ ft away · measured [\d.]+ Ω·m at that depth$/.test(probed.near) && /the model's own$/.test(probed.ground) && /interpolated/.test(probed.note) && /^ID\d+$/.test(probed.go), probed ? `${probed.head} · ${probed.at} · ${probed.near}${probed.refused ? ` · no reading: ${probed.refused}` : ""}` : "no place found to click");
    await page.mouse.move(700, 430);
    // a sounding's card leads with what was measured there: its own model, resistivity by depth, the slice ruled across it
    await ask("ID501");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => !!document.querySelector("#card .sounding svg"), null, { timeout: 60000 }).catch(() => {});
    const snd = await S(async () => {
      const card = document.getElementById("card");
      const svg = card.querySelector(".sounding svg");
      const pairs = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent ?? ""]));
      const m = JSON.parse(new TextDecoder().decode(await SBV2.stream.fetchChunk("g/tem")));
      const k = m.id.indexOf("ID501");
      // (what it measured at the slice's depth is read as the slice is: blended between two layers' middles)
      const mid = q => (m.top_ft[q] + m.bot_ft[q]) / 2;
      let l = 0; while (l < m.nl - 2 && 30 >= mid(l + 1)) l++;
      const share = (30 - mid(l)) / (mid(l + 1) - mid(l));
      const d = svg?.querySelector("path")?.getAttribute("d") ?? "";
      const out = { head: card.querySelector("header")?.textContent ?? "", steps: (d.match(/[ML]/g) ?? []).length, layers: m.nl, mark: !!svg?.querySelector("line.at"), at: pairs["At the slice"] ?? "", own: 10 ** (Math.log10(m.r[k * m.nl + l]) * (1 - share) + Math.log10(m.r[k * m.nl + l + 1]) * share), least: pairs["least ohm m"], wide: svg?.getBoundingClientRect().width ?? 0, room: card.clientWidth, on: JSON.parse(SBV2.engine.layers()).layers.find(x => x.id === "invest/tem_soundings").on };
      // back as it was
      card.hidden = true;
      for (const id of ["invest/tem_slice", "invest/tem_soundings"]) SBV2.engine.set_layer(id, false, 1);
      SBV2.engine.home(); SBV2.kick();
      return out;
    });
    check(mode, "a TEM sounding is found by name and its card leads with the model measured there: a step a layer, the slice's depth ruled across it, and what it measured at that depth", /ID501/.test(snd.head) && snd.on && snd.steps === snd.layers * 2 && snd.layers === 20 && snd.mark && snd.at.startsWith(`${snd.own >= 100 ? snd.own.toFixed(0) : snd.own >= 10 ? snd.own.toFixed(1) : snd.own.toFixed(2)} Ω·m measured here, 30 ft down`) && snd.wide > 200 && snd.wide <= snd.room, `${snd.head} · ${snd.steps} steps of ${snd.layers} layers · ${snd.at}`);
    await S(() => SBV2.settled(60000));

    // what the ground wears: the photograph, or a reading of the lidar worked out in the shader — relief (grey),
    // slope, facing, elevation (each a colour scale with its legend) — and contours over any of them
    await page.mouse.move(700, 430);
    await S(() => globalThis.__light());
    const worn = await S(async () => {
      const E = SBV2.engine, wait = () => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
      const shot = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); return g.getImageData(0, 0, 160, 100).data; };
      const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return +(n / (a.length / 4)).toFixed(3); };
      const chroma = d => { const v = []; for (let i = 0; i < d.length; i += 4) v.push(Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2])); v.sort((a, b) => a - b); return v[v.length >> 1]; };
      const photo = shot(), out = { pick: Array.from(E.pick(700, 430)) };
      for (const w of ["relief", "slope", "aspect", "elevation"]) {
        document.querySelector(`#ground .pick button[data-wear=${w}]`).click();
        const d = shot();
        await wait();
        out[w] = { differ: differ(photo, d), chroma: chroma(d), on: document.querySelector("#ground .pick [aria-checked=true]")?.textContent, legend: document.querySelector("#ground .lg").hidden ? "" : document.querySelector("#ground .lg .t").textContent, read: document.getElementById("coords").textContent };
        if (w === "slope" || w === "aspect") { SBV2.canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: 700 + (w === "slope" ? 1 : 2), clientY: 430, bubbles: true })); await wait(); out[w].read = document.getElementById("coords").textContent; }
      }
      out.kept = localStorage.getItem("sbv2.ground.v1");
      out.refused = E.set_ground("nonsense", true);
      SBV2.ground.set("photo", false);
      const plain = shot();
      dispatchEvent(new KeyboardEvent("keydown", { key: "c" }));
      const lined = shot();
      await wait();
      const g = JSON.parse(E.ground());
      out.contours = { differ: differ(plain, lined), said: document.querySelector("#ground .ct em").textContent, interval: g.interval, ftPx: E.camera()[6], lo: g.lo, hi: g.hi, box: document.querySelector("#ground .ct input").checked };
      dispatchEvent(new KeyboardEvent("keydown", { key: "g" }));
      out.next = JSON.parse(E.ground()).wear;
      SBV2.ground.set("photo", false);
      out.back = differ(photo, shot());
      return out;
    });
    await page.screenshot({ path: path.join(SHOTS, `${mode}_ground.png`) });
    {
      const w = worn, nice = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000], c = w.contours;
      const ok = w.relief.differ > 0.5 && w.relief.chroma < 14 && w.slope.differ > 0.5 && w.slope.chroma > 30 && w.aspect.chroma > 30 && w.elevation.chroma > 20
        && w.slope.on === "Slope" && /^0°15°30°45°\+$/.test(w.slope.legend) && w.aspect.legend === "NESWN" && / ft$/.test(w.elevation.legend) && w.relief.legend === ""
        && /° \(\d+ %\)/.test(w.slope.read) && /faces [NESW]+ \d+°|level/.test(w.aspect.read)
        && w.pick.length === 6 && w.pick[4] >= 0 && w.pick[4] < 90 && w.pick[5] >= 0 && w.pick[5] < 360
        && /"wear":"elevation"/.test(w.kept) && w.refused === false
        && c.differ > 0.01 && c.differ < 0.6 && c.box && c.said === `every ${c.interval} ft` && c.interval === nice.find(v => v >= c.ftPx * 6) && c.lo < 1330 && c.hi > 1500 && c.lo % 20 === 0
        && w.next === "relief" && w.back === 0;
      check(mode, "the ground wears relief, slope, facing or elevation with a legend and a reading at the pointer, and contours that follow the zoom", ok, `relief ${w.relief.differ}/${w.relief.chroma}, slope ${w.slope.differ}/${w.slope.chroma} "${w.slope.read}", facing ${w.aspect.chroma} "${w.aspect.read}", elevation ${w.elevation.chroma} ${w.elevation.legend}; contours ${c.differ} ${c.said} at ${c.ftPx.toFixed(2)} ft/px, ${c.lo}–${c.hi} ft; back ${w.back}`);
    }

    // ---- the sun is moved on its dome: the view is relit, the choice is kept, and "as photographed" puts it back to the pixel
    const sunShot = `(() => { const E = SBV2.engine; const c = document.createElement("canvas"); c.width = 400; c.height = 250; const g = c.getContext("2d", { willReadFrequently: true }); E.set_flow(SBV2.ground.flow()); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 400, 250); return Array.from(g.getImageData(0, 0, 400, 250).data); })()`;
    const sunDiffer = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return n / (a.length / 4); };
    const sunSaid = () => S(() => { const row = document.querySelector("#ground .sun"); return { ...SBV2.sun.said(), text: row.querySelector("b").textContent, back: row.querySelector("button").hidden, kept: localStorage.getItem("sbv2.sun.v1") }; });
    await S(() => globalThis.__head("map"));
    if (await S(() => document.querySelector('#ground [data-group="map/light"]').getAttribute("aria-expanded") !== "true")) await page.click('#ground [data-group="map/light"]');
    await S(() => SBV2.settled());
    const sun0 = await sunSaid();
    const lit0 = await page.evaluate(sunShot);
    // a press on the dome's north-west, two thirds of the way out
    const domeAt = await S(() => { const b = document.querySelector("#ground .dome").getBoundingClientRect(); return { x: b.left + b.width * (0.5 - 0.33 * Math.SQRT1_2), y: b.top + b.height * (0.5 - 0.33 * Math.SQRT1_2), w: b.width }; });
    await page.mouse.click(domeAt.x, domeAt.y);
    await S(() => SBV2.settled());
    const sun1 = await sunSaid();
    const lit1 = sunDiffer(lit0, await page.evaluate(sunShot));
    await page.keyboard.press("ArrowRight");
    const sun2 = await sunSaid();
    await S(() => document.querySelector("#ground .sun button").click());
    await S(() => SBV2.settled());
    const sun3 = await sunSaid();
    const lit3 = sunDiffer(lit0, await page.evaluate(sunShot));
    await S(() => document.activeElement?.blur?.());
    check(mode, "the sun is dragged on its dome and the view is relit; the choice is kept; as photographed puts it back to the pixel", domeAt.w > 30 && sun0.photo && Math.abs(sun0.az - 180) < 0.01 && Math.abs(sun0.el - 33) < 0.01 && sun0.text === "S 180° · 33° up" && sun0.back && Math.abs(sun1.az - 315) < 3 && sun1.el > 22 && sun1.el < 42 && /^NW 31\d° · \d+° up$/.test(sun1.text) && !sun1.back && !!sun1.kept && lit1 > 0.02 && Math.abs(sun2.az - sun1.az - 5) < 0.01 && sun3.photo && sun3.back && sun3.kept === null && lit3 === 0, `${sun0.text} -> ${sun1.text} (view changed ${lit1.toFixed(3)}) -> right ${sun2.az.toFixed(1)} -> ${sun3.photo ? "as photographed" : "not back"}, view differs ${lit3}`);

    // ---- the hour puts the sun where it stands over the site: the slider and the date, sunrise and sunset marked, the day
    // played and stopped, the clouds in the sky and never on the map; and as photographed is what it was, to the pixel
    {
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), panel: document.getElementById("layers").hidden, flow: SBV2.ground.flow() }));
      if (was.panel) await page.click("#layersBtn");
      await S(() => { SBV2.ground.setFlow(false); });
      await S(() => globalThis.__head("map"));
      const folded = await S(() => document.querySelector('#ground [data-group="map/light"]').getAttribute("aria-expanded") !== "true");
      if (folded) await page.click('#ground [data-group="map/light"]');
      const put = async (...a) => { await S(p => { SBV2.engine.fly(...p, 0); SBV2.kick(); }, a); await S(() => SBV2.settled(120000)); };
      const shot = () => S(async () => { await SBV2.settled(120000); const c = document.createElement("canvas"); c.width = 400; c.height = 250; const g = c.getContext("2d", { willReadFrequently: true }); SBV2.engine.finish(performance.now(), 1); g.drawImage(SBV2.canvas, 0, 0, 400, 250); return Array.from(g.getImageData(0, 0, 400, 250).data); });
      const parts = (a, b, y0 = 0, y1 = 250) => { let n = 0; for (let i = y0 * 1600; i < y1 * 1600; i += 4) if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++; return n / ((y1 - y0) * 400); };
      const mean = (a, y0, y1) => { const m = [0, 0, 0]; for (let i = y0 * 1600; i < y1 * 1600; i += 4) for (let k = 0; k < 3; k++) m[k] += a[i + k] / ((y1 - y0) * 400); return m; };
      const clock = () => S(() => { const h = document.querySelector("#ground .hours"), t = h.querySelectorAll(".t span"); return { ...SBV2.sun.said(), hour: SBV2.sun.hour(), time: h.querySelector("output").textContent, rise: t[0].textContent, set: t[1].textContent, free: h.classList.contains("free"), slide: Number(h.querySelector("input[type=range]").value), kept: localStorage.getItem("sbv2.sun.v1") }; });
      const slideTo = async min => { await S(v => { const s = document.querySelector("#ground .hours input[type=range]"); s.value = String(v); s.dispatchEvent(new Event("input", { bubbles: true })); }, min); await S(() => SBV2.settled(120000)); };
      const dateTo = async d => { await page.fill("#ground .hours input[type=date]", d); await S(() => { const i = document.querySelector("#ground .hours input[type=date]"); i.dispatchEvent(new Event("change", { bubbles: true })); i.blur(); }); await S(() => SBV2.settled(120000)); };
      await S(() => { SBV2.sun.setSky("clear", false); document.querySelector("#ground .sun button").click(); });
      // (the sun moved once first: the heights its shadows are swept over are then in memory, and stay)
      await S(() => SBV2.engine.set_sun(250, 20)); await put(6372300, 2128100, 300, 9, 2600); await S(() => SBV2.settled(120000));
      await S(() => { SBV2.engine.set_sun(180, 33); SBV2.kick(); });
      const first = await shot();
      const c0 = await clock();
      // June and December, by the date box and the slider: an ephemeris has the sun there to a tenth of a degree
      await dateTo("2026-06-21"); await slideTo(420);
      const june = await clock(), early = await shot();
      await dateTo("2026-12-21"); await slideTo(990);
      const dec = await clock(), late = await shot();
      const near = (c, az, el) => Math.abs(c.az - az) < 0.5 && Math.abs(c.el - el) < 0.5;
      check(mode, "an hour of a date puts the sun where it stands over the site, with that day's sunrise and sunset on the slider", c0.free && c0.time === "No hour" && c0.hour === null && c0.photo && near(june, 69.61, 12.21) && june.time === "7:00 am" && !june.free && june.rise === "5:45 am" && june.set === "8:40 pm" && near(dec, 236.54, 2.75) && dec.time === "4:30 pm" && dec.rise === "7:26 am" && dec.set === "4:52 pm" && JSON.parse(dec.kept).date === "2026-12-21" && parts(early, late) > 0.5, JSON.stringify([june, dec]));
      // the evening's light is warm on the ground, and the sky under it is warmer than the photograph's
      const [g0, g1, k0, k1] = [mean(first, 130, 250), mean(early, 130, 250), mean(first, 40, 75), mean(late, 40, 75)];
      check(mode, "a low sun is warm on the ground and in the sky, and leaves the photograph a photograph", g1[0] / g1[2] > (g0[0] / g0[2]) * 1.06 && g1[0] / g1[2] < (g0[0] / g0[2]) * 1.6 && k1[0] / k1[2] > (k0[0] / k0[2]) * 1.1 && Math.max(...g1) < 200, JSON.stringify([g0, g1, k0, k1].map(m => m.map(Math.round))));
      // the dome takes the sun out of the clock's hands; as photographed is the picture it was, every pixel of it
      await S(() => document.querySelector("#ground .dome").focus()); await page.keyboard.press("ArrowRight");
      const hand = await clock();
      await S(() => document.querySelector("#ground .sun button").click());
      const back = await shot(), again = parts(first, back), where = first.flatMap((v, i) => (v !== back[i] ? [[(i >> 2) % 400, Math.floor(i / 1600), v, back[i]].join(" ")] : [])).slice(0, 6);
      const c1 = await clock();
      check(mode, "a sun moved by hand belongs to no hour; as photographed is the same picture, every pixel", hand.free && hand.hour === null && Math.abs(hand.az - dec.az - 5) < 0.01 && /^\[/.test(hand.kept) && again === 0 && c1.photo && c1.kept === null, `${hand.time}, ${hand.az.toFixed(1)}; ${(again * 100).toFixed(3)} % of pixels differ ${where.join(", ")}`);
      // the clouds: in the sky, not on a plan of the ground, and the choice is kept
      const skies = {};
      for (const c of ["few", "overcast", "rain", "clear"]) { await S(k => document.querySelector(`#ground .sky [data-sky=${k}]`).click(), c); skies[c] = { sky: await shot(), kept: await S(() => JSON.parse(localStorage.getItem("sbv2.sky.v1")).clouds) }; }
      await S(() => SBV2.engine.set_sun(287, 12)); await put(6372300, 2128100, 0, 90, 2600);
      const plan = await shot();
      const plans = {};
      for (const c of ["few", "overcast", "rain"]) { await S(k => SBV2.sun.setSky(k, true), c); plans[c] = parts(plan, await shot()); }
      await S(() => SBV2.sun.setSky("clear", false));
      const of = c => parts(first, skies[c].sky, 0, 80);
      check(mode, "clouds are in the sky and not on a plan of the ground, in any light", of("few") > 0.25 && of("overcast") > 0.9 && parts(first, skies.clear.sky) === 0 && parts(skies.few.sky, first, 150, 250) < 0.12 && Object.values(plans).every(v => v === 0) && ["few", "overcast", "clear"].every(c => skies[c].kept === c), JSON.stringify({ few: of("few"), overcast: of("overcast"), clear: parts(first, skies.clear.sky), ground: parts(skies.few.sky, first, 150, 250), plans, kept: Object.values(skies).map(k => k.kept) }));
      // rain: the sky closes over, the ground is dark with wet and further off is lost in it; it falls while water is let
      // move and holds still when not; a storm's own rain comes and goes with the storm and leaves the view as it was
      const wet = mean(skies.rain.sky, 150, 250), dry = mean(skies.overcast.sky, 150, 250);
      await put(6372300, 2128100, 300, 9, 2600); await S(() => { SBV2.engine.set_sun(180, 33); SBV2.kick(); });
      const before = await shot();
      const falls = await S(async () => {
        const rest = ms => new Promise(r => setTimeout(r, ms)), rain = v => document.dispatchEvent(new CustomEvent("sbv2:rain", { detail: v }));
        rain(0.8); await SBV2.settled(120000); const f0 = SBV2.frames; await rest(900); const held = SBV2.frames - f0;
        SBV2.ground.setFlow(true); const f1 = SBV2.frames, t = performance.now(); while (SBV2.frames < f1 + 3 && performance.now() - t < 60000) await rest(50); const ran = SBV2.frames - f1;
        rain(0); SBV2.ground.setFlow(false); await SBV2.settled(120000); return { held, ran };
      });
      const dried = parts(before, await shot());
      check(mode, "rain closes the sky, wets the ground and falls; none on a plan, and none left when it is over", of("rain") > 0.9 && wet[1] < dry[1] * 0.96 && parts(skies.overcast.sky, skies.rain.sky, 0, 80) > 0.05 && falls.held === 0 && falls.ran >= 3 && dried === 0, JSON.stringify({ sky: of("rain"), wet: wet.map(Math.round), dry: dry.map(Math.round), ...falls, dried }));
      // the day played: it moves, it is stopped where it is, played again it ends at sunset, and then nothing is drawn
      await put(6372300, 2128100, 0, 90, 2600);
      const played = await S(async () => {
        const btn = document.querySelector("#ground .play"), rest = ms => new Promise(r => setTimeout(r, ms));
        const until = async f => { const t = performance.now(); while (!f() && performance.now() - t < 60000) await rest(50); };
        btn.click(); await until(() => SBV2.sun.hour()?.min > 0);
        const a = SBV2.sun.hour().min, on = btn.getAttribute("aria-pressed"), f0 = SBV2.frames;
        await until(() => SBV2.frames > f0 + 1 && SBV2.sun.hour().min > a); const b = SBV2.sun.hour().min, ran = SBV2.frames - f0;
        btn.click(); await SBV2.settled(120000); const f1 = SBV2.frames, c = SBV2.sun.hour().min; await rest(900);
        const held = { idle: SBV2.frames - f1, moved: SBV2.sun.hour().min - c, off: btn.getAttribute("aria-pressed") };
        const d = SBV2.sun.hour().date; const set = SBV2.engine.constructor.sun_day(...d.split("-").map(Number))[2];
        SBV2.sun.at(d, set - 60); btn.click(); const t0 = performance.now(); while (SBV2.sun.playing() && performance.now() - t0 < 60000) await rest(50);
        const took = performance.now() - t0; await SBV2.settled(120000); const f2 = SBV2.frames; await rest(900);
        return { a, b, on, ran, held, end: SBV2.sun.hour().min - set, took, idle: SBV2.frames - f2 };
      });
      check(mode, "the day plays from the hour it is at to sunset and stops there; stopped or over, nothing is drawn", played.on === "true" && played.b > played.a && played.ran > 0 && played.held.idle === 0 && played.held.moved === 0 && played.held.off === "false" && Math.abs(played.end) < 0.01 && played.idle === 0, JSON.stringify(played));
      await S(() => document.querySelector("#ground .sun button").click());
      await S(f => { SBV2.ground.setFlow(f); localStorage.removeItem("sbv2.sky.v1"); document.activeElement?.blur?.(); }, was.flow);
      await put(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5]);
      if (folded) await page.click('#ground [data-group="map/light"]');
      if (was.panel) await page.click("#layersBtn");
    }

    // a file is opened INTO what is here, as one edit: the current app's session (what this app keeps is taken, the
    // rest counted and said), and this app's own; a file that is not one is refused in words
    const opened = await S(async s0 => {
      const before = SBV2.tools.made().length;
      const v1 = JSON.stringify({ app: "SBMM Site Explorer", version: 8, features: [
        { name: "Old line", type: "line", pts: [s0, [s0[0] + 40, s0[1] + 10]], props: {} },
        { name: "Old pile", type: "volume", pts: [s0, [s0[0] + 30, s0[1]], [s0[0] + 30, s0[1] + 30]], props: {} },
        { name: "A note", type: "text", pts: [s0], props: {} },
        { name: "P-1", type: "photo", pts: [s0], props: {} },
        { name: "Old drop", type: "flow", pts: [s0, [s0[0] + 20, s0[1] - 20], [s0[0] + 50, s0[1] - 30]], props: { length_ft: 61.9, pipe_ft: 0, fall_ft: 3.1, storm: true, end: { reason: "nodata" }, grids: ["1-ft"], legs: [], ponds: [] } }] });
      const ok = SBV2.tools.open(v1, "old.sbmm.json");
      const said = document.getElementById("toast").textContent;
      const made = SBV2.tools.made();
      const own = JSON.parse(SBV2.tools.session());
      const bad = SBV2.tools.open("{\"nothing\": 1}", "bad.json");
      const badSaid = document.getElementById("toast").textContent;
      globalThis.__head("work");
      const buttons = [...document.querySelector("#layers .out.file").querySelectorAll("button")].map(b => b.textContent);
      const undid = SBV2.engine.work_undo();
      const after = SBV2.tools.made().length;
      // this app's own file, opened on top: everything again, under ids of its own
      const again = SBV2.tools.open(JSON.stringify(own), "mine.sbmm2.json");
      const twice = SBV2.tools.made();
      SBV2.engine.work_undo();
      return { before, ok, said, kinds: made.slice(before).map(m => m.kind + ":" + m.name), app: own.app, n: own.features.length, bad, badSaid, buttons, undid, after, again, twice: twice.length, ids: new Set(twice.map(m => m.id)).size, end: SBV2.tools.made().length };
    }, [6371500, 2128700]);
    check(mode, "a session file is opened into what is here as one edit: the current app's, and this app's own", opened.ok && opened.kinds.join() === "distance:Old line,area:Old pile,text:A note,raindrop:Old drop" && /Opened 4 from old\.sbmm\.json · left: 1 photo without its picture/.test(opened.said) && opened.app === "SBMM Site Explorer V2" && opened.n === opened.before + 4 && !opened.bad && /bad\.json: not a session file/.test(opened.badSaid) && opened.buttons.join() === "Save,Open…,Earlier…" && opened.undid === "open 4 features" && opened.after === opened.before && opened.again && opened.twice === opened.before * 2 + 4 && opened.ids === opened.twice && opened.end === opened.before, `${opened.said}; ${opened.kinds.join()}; ${opened.badSaid}; ${opened.before} → ${opened.twice} → ${opened.end}`);
    // ---- the site through time: nothing of an earlier photograph is fetched until the strip is opened and a year looked
    // at; then the ground wears it, its day and whose it is are said, a line down the view shows two, and with the strip
    // away the ground is the survey's own photograph again, to the pixel
    {
      await S(() => { SBV2.engine.home(); SBV2.kick(); SBV2.ground.set("photo", false); });
      await S(() => SBV2.settled());
      const grab = () => S(() => { const c = document.createElement("canvas"); c.width = 480; c.height = 300; const g = c.getContext("2d", { willReadFrequently: true }); SBV2.engine.finish(performance.now(), 1); g.drawImage(SBV2.canvas, 0, 0, 480, 300); return Array.from(g.getImageData(0, 0, 480, 300).data); });
      // how unlike two views are over a part of the view (parts of its width), and how colourful the first is there: its
      // middle pixel, since what earlier blocks drew lies on the ground in its own colours
      const unlike = (a, b, x0 = 0.3, x1 = 0.7) => { let d = 0, n = 0; const c = []; for (let y = 60; y < 200; y++) for (let x = Math.round(480 * x0); x < 480 * x1; x++) { const i = (y * 480 + x) * 4; d += Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]); c.push(Math.max(a[i], a[i + 1], a[i + 2]) - Math.min(a[i], a[i + 1], a[i + 2])); n++; } return { d: d / n / 3, c: c.sort((p, q) => p - q)[n >> 1] }; };
      const now = await grab();
      const files = await S(() => ({ past: SBV2.engine.past(), keys: SBV2.engine.chunk_name("past1958/6/0/0"), list: SBV2.engine.chunk_name("past") }));
      const got = name => requests.some(r => r.includes(name));
      check(mode, "through time: the pack has earlier photographs, and none of them, nor their list, has been fetched before the strip is opened", !!files.keys && !!files.list && !got(files.keys) && !got(files.list) && JSON.parse(files.past).tiles === 0, files.past);

      await S(() => { void SBV2.past.open(); });
      await page.waitForFunction(() => SBV2.past.isOpen() && document.querySelectorAll("#past .stop").length > 3, null, { timeout: 60000 });
      await S(() => SBV2.settled());
      const strip = await S(() => ({ stops: SBV2.past.state().stops, words: [...document.querySelectorAll("#past .stop b")].map(b => b.textContent), said: document.querySelector("#past .what").textContent, tiles: SBV2.past.state().tiles }));
      check(mode, "through time: the strip has a tick a photograph, oldest first and now at the end, and opening it fetches no picture", strip.words.length >= 8 && strip.words[0] === "1958" && strip.words.at(-1) === "Now" && strip.words.slice(0, -1).every((w, i, a) => !i || +w > +a[i - 1]) && strip.tiles === 0 && /30 January 2024/.test(strip.said), JSON.stringify(strip));
      await S(() => SBV2.past.close());
      // the header, pressed: the oldest is beside today's at once
      await page.click('#heads [data-topic="history"]');
      await page.waitForFunction(() => { const s = SBV2.past.state(); return s.compare && !s.waiting; }, null, { timeout: 60000 }).catch(() => {});
      const pressed = await S(() => ({ link: SBV2.past.link(), rows: [...document.querySelectorAll("#years li b")].map(b => b.textContent), left: document.querySelector('#years .side[aria-pressed="true"]')?.getAttribute("aria-label"), two: document.querySelector('#years [data-two="true"]').getAttribute("aria-checked") }));
      check(mode, "through time: History, pressed, puts 1958 beside today's photograph, and lists every one with the two that are shown marked", pressed.link === "1958|Now" && pressed.rows.length >= 8 && pressed.rows[0] === "1958" && pressed.rows.at(-1) === "Now" && pressed.left === "1958 on the left" && pressed.two === "true", JSON.stringify(pressed));
      await S(() => { SBV2.past.compare(false); SBV2.past.go("Now"); });
      await S(() => SBV2.settled());

      // the oldest, by a press on its tick; then along by the arrow keys
      const at = await S(() => { const r = document.querySelector("#past .track > i").getBoundingClientRect(); return { x: r.left, y: r.top + 1, w: r.width }; });
      await page.mouse.click(at.x + 1, at.y);
      await page.waitForFunction(() => { const s = SBV2.past.state(); return s.shown.a === "past1958" && s.shown.share === 0 && !s.waiting; }, null, { timeout: 60000 });
      check(mode, "through time: the view of 1958 comes to rest with nothing more wanted", await S(() => SBV2.settled()));
      const old = await grab(), dOld = unlike(old, now);
      const said58 = await S(() => ({ b: document.querySelector("#past header b").textContent, what: document.querySelector("#past .what").textContent, net: SBV2.engine.past() }));
      check(mode, "through time: a press on 1958 lays the photograph of 26 August 1958 on the ground, grey as its film is, and says its day, its kind and whose it is", dOld.d > 25 && dOld.c < 11 && unlike(now, now).c > 18 && said58.b === "1958" && /26 August 1958 · USDA · black-and-white film.*within \d/.test(said58.what), JSON.stringify({ ...dOld, now: unlike(now, now).c, ...said58 }));
      await page.screenshot({ path: path.join(SHOTS, `${mode}-past-1958.png`) });
      const ground58 = await S(() => { return { z: SBV2.engine.pick(700, 400), on: SBV2.engine.ground() }; });
      await page.keyboard.press("ArrowRight");
      await page.waitForFunction(() => { const s = SBV2.past.state(); return s.at[0] === 1 && s.shown.share === 0 && !s.waiting; }, null, { timeout: 60000 });
      await S(() => SBV2.settled());
      const next = await grab(), dNext = unlike(next, old);
      check(mode, "through time: an arrow key goes to the next photograph, and the ground wears that", dNext.d > 8 && (await S(() => document.querySelector("#past header b").textContent)) === strip.words[1], JSON.stringify({ ...dNext, label: strip.words[1] }));
      const same = await S(() => SBV2.engine.pick(700, 400));
      check(mode, "through time: the ground under the picture is the same ground", ground58.z.every((v, i) => v === same[i]) && same.length > 2, same.slice(0, 3).map(v => v.toFixed(2)).join(", "));

      // between two, by hand: the one passes into the other, both named, and it comes to rest on one of them
      const step = at.w / (strip.words.length - 1);
      await page.mouse.move(at.x + step, at.y);
      await page.mouse.down();
      await page.mouse.move(at.x + step * 1.5, at.y, { steps: 4 });
      const mid = await S(() => ({ ...SBV2.past.state().shown, b2: document.querySelector("#past header b").textContent, wait: SBV2.past.state().waiting }));
      await page.waitForFunction(() => SBV2.past.state().shown.share > 0.3, null, { timeout: 60000 });
      const both = await S(() => document.querySelector("#past header b").textContent);
      await page.mouse.move(at.x + step * 1.2, at.y, { steps: 2 });
      await page.mouse.up();
      await page.waitForFunction(() => { const s = SBV2.past.state(); return s.at[0] === 1 && s.shown.share === 0; }, null, { timeout: 60000 });
      check(mode, "through time: held between two years the one passes into the other and both are named; let go, it comes to rest on the nearer", both === `${strip.words[1]} → ${strip.words[2]}`, JSON.stringify({ mid, both }));

      // two at once, either side of a line that the hand moves
      await page.click("#past .cmp");
      await S(() => SBV2.past.compare(true, "1958", "Now"));
      await page.waitForFunction(() => { const s = SBV2.past.state(); return s.shown.line === 0.5 && s.shown.a === "past1958" && s.shown.b === "" && !s.waiting; }, null, { timeout: 60000 });
      await S(() => SBV2.settled());
      const two = await grab();
      const L = [unlike(two, old, 0.3, 0.49), unlike(two, now, 0.51, 0.7), unlike(two, now, 0.3, 0.49)];
      const tags = await S(() => [...document.querySelectorAll("#wipe .tag")].map(t => t.textContent));
      check(mode, "through time: with two compared, the left of the line is 1958 and the right is now, and each side says its day", L[0].d < 0.5 && L[1].d < 0.5 && L[2].d > 5 && /^26 August 1958/.test(tags[0]) && /^30 January 2024/.test(tags[1]), JSON.stringify({ d: L.map(l => +l.d.toFixed(2)), tags }));
      await page.screenshot({ path: path.join(SHOTS, `${mode}-past-two.png`) });
      const g = await S(() => { const r = document.querySelector("#wipe > button").getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
      await page.mouse.move(g.x, g.y);
      await page.mouse.down();
      await page.mouse.move(g.x - 260, g.y, { steps: 5 });
      await page.mouse.up();
      await S(() => SBV2.settled());
      const moved = await grab(), line = await S(() => SBV2.past.state().shown.line);
      check(mode, "through time: the line goes with the hand, and what it uncovers is now", Math.abs(line - (0.5 - 260 / 1440)) < 0.01 && unlike(moved, now, 0.34, 0.49).d < 0.5, String(line));

      // a picture of the view carries the dates; so does the report's caption
      const pic = await S(async () => { const im = new Image(); im.src = SBV2.views.picture(); await im.decode(); const c = document.createElement("canvas"); c.width = im.width; c.height = im.height; const g = c.getContext("2d"); g.drawImage(im, 0, 0); const k = im.width / SBV2.canvas.clientWidth, d = g.getImageData(8 * k, 8 * k, 380 * k, 20 * k).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 225 && d[i + 1] > 225 && d[i + 2] > 225) n++; return { ink: n, said: SBV2.past.said(), rep: /photograph on the ground: 26 August 1958/.test(SBV2.report()) }; });
      check(mode, "through time: a picture of the view and the report both say which photographs they show", pic.ink > 200 && pic.said.length === 2 && pic.rep, JSON.stringify(pic));

      // away: the survey's own again, as it was
      await page.keyboard.press("Escape");
      await S(() => { if (SBV2.past.isOpen()) document.querySelector("#past .close").click(); });
      await S(() => SBV2.settled());
      const back = await grab();
      let off = 0;
      for (let i = 0; i < now.length; i++) if (now[i] !== back[i]) off++;
      check(mode, "through time: with the strip away the view is what it was before, to the pixel, and a picture says nothing of the past", off === 0 && (await S(() => document.getElementById("past").hidden && document.getElementById("wipe").hidden && SBV2.past.said().length === 0)), `${off} differ`);
    }

    // ---- drafting: a dimension, words, a redline; and what is made is moved, copied, turned, mirrored,
    // offset, taken apart and joined — each one edit. (On a view of its own, and cleared away after.)
    const draftWas = await S(async () => {
      const E = SBV2.engine, cam = Array.from(E.camera());
      E.fly(6371500, 2129300, 0, 90, 700, 0); SBV2.kick();
      await SBV2.settled(60000);
      return { cam, ids: SBV2.tools.made().map(m => m.id), ftPx: Array.from(E.camera())[6] };
    });
    const mine = async () => (await made()).filter(m => !draftWas.ids.includes(m.id));
    // a slow, careful click is a click; a press carried away and brought back to where it began is not
    await page.keyboard.press("p");
    await page.mouse.move(640, 430); await page.mouse.down(); await page.waitForTimeout(900); await page.mouse.up();
    const slow = (await mine()).length;
    await page.mouse.down(); await page.mouse.move(700, 470, { steps: 4 }); await page.mouse.move(640, 430, { steps: 4 }); await page.mouse.up();
    const carried = (await mine()).length;
    await S(n => { for (let k = 0; k < 4 && SBV2.tools.made().length > n; k++) SBV2.engine.work_undo(); SBV2.tools.touched(); SBV2.tools.stop(); }, draftWas.ids.length);
    check(mode, "a click held for most of a second places its point; a press dragged away and back places nothing", slow === 1 && carried === 1 && (await mine()).length === 0, `${slow}, ${carried}`);
    await page.keyboard.press("a");
    for (const q of [[600, 380], [780, 380], [780, 520], [600, 520]]) await page.mouse.click(...q);
    await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
    await page.keyboard.press("m");
    await page.mouse.click(600, 380); await page.mouse.click(780, 380); await page.mouse.move(700, 350);
    const dimLive = await S(() => JSON.parse(SBV2.engine.tool_state()));
    await page.mouse.click(700, 350); await page.keyboard.press("Escape");
    await page.keyboard.press("t");
    const noWords = await (async () => { await page.mouse.click(690, 450); return S(() => document.getElementById("toast").textContent); })();
    await page.keyboard.type("Stockpile A"); await page.keyboard.press("Enter");
    await page.mouse.click(690, 450); await page.keyboard.press("Escape");
    await page.click('[data-tool="redline"]');
    const camInk = await S(() => Array.from(SBV2.engine.camera()));
    await page.mouse.move(850, 380); await page.mouse.down();
    for (let i = 1; i <= 40; i++) await page.mouse.move(850 + i * 4, 380 + Math.sin(i / 5) * 40);
    await page.mouse.up(); await page.keyboard.press("Escape");
    const drafted = await S(was => {
      const E = SBV2.engine, g = JSON.parse(E.work_export("geojson-6418")).features;
      const cam = Array.from(E.camera());
      return { stroke: g.find(f => f.properties.tool === "redline")?.geometry.coordinates.length, held: Math.hypot(cam[0] - was[0], cam[1] - was[1]), pressed: [...document.querySelectorAll("#tools [aria-pressed=true]")].length, tools: g.map(f => f.properties.tool) };
    }, camInk);
    const d1 = await mine();
    const dimFt = parseFloat((d1[1]?.rows[0]?.[1] ?? "").replace(/,/g, "")), dimWant = 180 * draftWas.ftPx;
    check(mode, "a dimension is two points and where its line stands; words are typed, then set down; a redline is drawn with the pointer held, and the view stays still under it", d1.map(m => m.kind).join() === "area,dimension,text,redline" && Math.abs(dimFt - dimWant) < dimWant * 0.01 + 0.2 && dimLive.kind === "dimension" && dimLive.points === 2 && dimLive.detail === "where its line stands" && /to the left$/.test(d1[1].rows[1][1]) && /Type the words first/.test(noWords) && d1[2].name === "Stockpile A" && d1[2].text === "Stockpile A" && drafted.stroke >= 6 && drafted.stroke < 41 && drafted.held < 0.01 && drafted.pressed === 0, `${d1.map(m => m.kind + " " + m.text).join("; ")}; the dimension ${dimFt} ft for ${dimWant.toFixed(1)} ft, ${d1[1]?.rows[1]?.[1]}; a stroke of 41 places kept as ${drafted.stroke}`);
    // from the area's card: offset 25 ft, typed, to the side clicked
    await page.mouse.click(690, 500);
    await page.waitForFunction(() => !!document.querySelector('#card [data-op="offset"]'), null, { timeout: 10000 }).catch(() => {});
    const modRow = await S(() => [...document.querySelectorAll("#card .modify button")].map(b => b.textContent));
    await page.click('#card [data-op="offset"]');
    await page.fill("#typed", "25"); await page.keyboard.press("Enter");
    await page.mouse.move(560, 450);
    const offLive = await S(() => JSON.parse(SBV2.engine.tool_state()));
    await page.mouse.click(560, 450);
    await page.waitForFunction(() => !document.getElementById("card").hidden, null, { timeout: 10000 }).catch(() => {});
    const offCard = await S(() => document.querySelector("#card header b")?.textContent);
    const d2 = await mine();
    const sqft = m => parseFloat((m?.rows[1]?.[1] ?? "").replace(/,/g, ""));
    const side = Math.sqrt(sqft(d2[0]) / (180 * 140)) , offWant = (180 * side + 50) * (140 * side + 50);
    // the rest by what the buttons call: mirror, move, rotate by a typed angle, explode, join; then undone to the start
    const ops = await S(async ({ area, text, red }) => {
      const E = SBV2.engine, T = SBV2.tools, R = SBV2.canvas.getBoundingClientRect();
      const at = (x, y) => [x - R.left, y - R.top];
      const pts = id => JSON.parse(E.work_export("geojson-6418")).features[SBV2.tools.made().findIndex(m => m.id === id)].geometry.coordinates;
      const n0 = T.made().length, t0 = pts(text), a0 = pts(area)[0];
      T.op("mirror", red); T.click(...at(1030, 300)); T.move(...at(1030, 600)); T.click(...at(1030, 600));
      const mirrored = T.made().at(-1);
      T.op("move", text); T.click(...at(690, 450)); T.move(...at(690, 480)); T.click(...at(690, 480));
      const t1 = pts(text);
      T.op("rotate", area); E.op("rotate", area, 90); T.click(...at(690, 450));
      const a1 = pts(area)[0];
      const refused = [E.op("offset", text, 5), E.op("move", -1, NaN)];
      E.tool("");
      const exploded = E.work_explode(area), afterEx = T.made().length;
      const edge = T.made().find(m => / · 2$/.test(m.name));
      const joined = E.work_join(edge.id), afterJoin = T.made().length, ring = pts(edge.id);
      const said = [];
      for (let k = 0; k < 5; k++) said.push(E.work_undo());
      const back = { n: T.made().length, t: pts(text), a: pts(area)[0] };
      for (let k = 0; k < 5; k++) E.work_redo();
      const dxf = E.work_export("dxf"), file = T.session();
      return { n0, mirrored: mirrored.kind + ":" + mirrored.name, moved: [t1[0] - t0[0], t1[1] - t0[1]], turned: [Math.hypot(a1[0][0] - a1[1][0], a1[0][1] - a1[1][1]), Math.hypot(a0[0][0] - a0[1][0], a0[0][1] - a0[1][1]), Math.abs(a1[1][0] - a1[0][0]), Math.abs(a0[1][1] - a0[0][1])], refused, exploded, afterEx, joined, afterJoin, closes: ring.length === 5 && ring[0][0] === ring[4][0] && ring[0][1] === ring[4][1], said, back: back.n === n0 && back.t[0] === t0[0] && back.a[0][0] === a0[0][0], layers: ["SBMM-DIM", "SBMM-TEXT", "REDLINE"].filter(l => dxf.includes(`\r\n2\r\n${l}\r\n`)), notes: JSON.parse(file).features.map(f => f.note?.is).filter(Boolean) };
    }, { area: d2[0].id, text: d2[2].id, red: d2[3].id });
    check(mode, "a feature's card offers what can be done to it; an offset by a typed distance is a copy that far to the side clicked, and its card opens", modRow.join() === "Move,Copy,Rotate,Mirror,Offset,Explode" && offLive.kind === "offset" && offLive.text === "25.0 ft" && /which side$/.test(offLive.detail) && d2.length === 5 && d2[4].name === `${d2[0].name} · offset 25.0 ft` && Math.abs(sqft(d2[4]) - offWant) < offWant * 0.01 && offCard === d2[4].name, `${modRow.join(" ")}; ${d2[4]?.name}: ${sqft(d2[4])} sq ft for ${offWant.toFixed(0)}`);
    // (what is written out is to the hundredth of a foot: a place can come back a hundredth off, and a length between two places two)
    check(mode, "mirror, move, rotate, explode and join are each one edit, undone to where they began; the drafting goes out on layers of its own and into the session", ops.mirrored === `redline:${d2[3].name} · mirrored` && Math.abs(ops.moved[0]) < 0.015 && Math.abs(ops.moved[1] + 30 * draftWas.ftPx) < 0.5 && Math.abs(ops.turned[0] - ops.turned[1]) < 0.025 && ops.turned[2] < 0.5 && ops.turned[3] < 0.5 && ops.refused.join() === "false,false" && ops.exploded === 4 && ops.afterEx === ops.n0 + 1 + 3 && ops.joined === 4 && ops.afterJoin === ops.n0 + 1 && ops.closes && ops.said.join("|") === `join 4 lines into ${d2[0].name} · 2|explode ${d2[0].name}|edit ${d2[0].name}|edit Stockpile A|add ${d2[3].name} · mirrored` && ops.back && ops.layers.length === 3 && ops.notes.join() === "dim,text,ink,ink", JSON.stringify(ops));
    await page.screenshot({ path: `${SHOTS}/drafting_${mode}.png` });

    // ---- shapes read off the ground: with the Trace tool a click asks the worker for a pile's edge
    // (or a contour, or a toe), and what comes back is an area of the user's own
    await S(async () => { document.getElementById("card").hidden = true; SBV2.engine.fly(6371744, 2128677, 0, 90, 500, 0); SBV2.kick(); await SBV2.settled(60000); });
    await page.keyboard.press("b");
    const traceSaid = await S(() => ({ kind: document.querySelector("#mode b").textContent, how: document.querySelector("#mode .d").textContent, pressed: document.querySelector('[data-tool="boundary"]').getAttribute("aria-pressed") }));
    const mid = await S(() => { const r = SBV2.canvas.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
    await page.mouse.click(mid[0], mid[1]);
    await page.waitForFunction(() => SBV2.tools.made().some(m => /^Pile boundary/.test(m.name)), null, { timeout: 60000 }).catch(() => {});
    await page.waitForFunction(() => !document.getElementById("card").hidden, null, { timeout: 10000 }).catch(() => {});
    const traced = await S(() => { const m = SBV2.tools.made().find(m => /^Pile boundary/.test(m.name)); return { name: m?.name, kind: m?.kind, ac: parseFloat(m?.rows[0]?.[1] ?? ""), card: document.querySelector("#card header b")?.textContent, toast: document.getElementById("toast").textContent }; });
    await page.keyboard.press("s");
    const nextHow = await S(() => document.querySelector("#mode .d").textContent);
    await page.keyboard.press("Escape");
    check(mode, "the Trace tool reads a pile's edge off the ground at a click and keeps it as an area: the current app's wand, to its recorded area; S turns to the next kind of shape", traceSaid.kind === "trace" && traceSaid.how === "a pile's edge" && traceSaid.pressed === "true" && traced.name === "Pile boundary 1" && traced.kind === "area" && Math.abs(traced.ac - 0.2248) < 0.2248 * 0.03 && traced.card === "Pile boundary 1" && /stands .* above the ground round it/.test(traced.toast) && nextHow === "the contour round a place", JSON.stringify({ traceSaid, traced, nextHow }));

    // ---- a pad graded on an area: asked from the area's card, worked by the kernels, drawn where its
    // slopes meet the ground; Balance finds the elevation at which cut is fill; it is kept with the area
    const bench = await S(async () => {
      const id = SBV2.tools.keep("Bench", [[6371300, 2129000], [6371500, 2129000], [6371500, 2129200], [6371300, 2129200]], true);
      document.getElementById("card").hidden = true;
      SBV2.engine.fly(6371400, 2129100, 0, 90, 900, 0); SBV2.kick();
      await SBV2.settled(60000);
      const r = SBV2.canvas.getBoundingClientRect();
      return { id, x: r.left + r.width / 2, y: r.top + r.height / 2 };
    });
    await page.mouse.click(bench.x, bench.y);
    await page.waitForFunction(() => [...document.querySelectorAll("#card .acts button")].some(b => b.textContent === "Pad"), null, { timeout: 10000 }).catch(() => {});
    await S(() => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Pad")?.click());
    await page.waitForFunction(() => [...document.querySelectorAll("#card dt")].some(d => d.textContent === "Pad at"), null, { timeout: 60000 }).catch(() => {});
    const cardRow = k => S(k => { const dt = [...document.querySelectorAll("#card dt")].find(d => d.textContent === k); return dt?.nextElementSibling?.textContent ?? null; }, k);
    const padA = { z: await S(() => document.querySelector("#card .pad .z")?.value), cut: await cardRow("Cut"), fill: await cardRow("Fill"), net: await cardRow("Net"), notes: await S(() => JSON.parse(SBV2.engine.notes()).pad ?? null), note: await S(() => document.querySelector("#card .pad + .note")?.textContent ?? ""), kept: await S(id => SBV2.tools.made().find(m => m.id === id)?.pad ?? null, bench.id) };
    await S(() => document.querySelector("#card .pad .bal").click());
    await page.waitForFunction(() => /balanced/.test(document.querySelector("#card .pad + .note")?.textContent ?? ""), null, { timeout: 90000 }).catch(() => {});
    const padB = { z: await S(() => document.querySelector("#card .pad .z")?.value), net: await cardRow("Net"), cut: await cardRow("Cut"), fill: await cardRow("Fill"), rows: await S(() => [...document.querySelectorAll("#card dt")].filter(d => d.textContent === "Cut").length), kept: await S(id => SBV2.tools.made().find(m => m.id === id)?.pad ?? null, bench.id) };
    await S(() => document.querySelector("#card .pad .dl").click());
    const dayl = await S(() => { const m = SBV2.tools.made().find(m => /^Pad daylight/.test(m.name)); return m ? { name: m.name, sqft: parseFloat((m.rows[1]?.[1] ?? "").replace(/,/g, "")), all: SBV2.tools.made().filter(m => /^Pad daylight/.test(m.name)).length, lines: SBV2.earth.said().daylight } : null; });
    await S(() => { document.getElementById("card").hidden = true; });
    const padGone = await S(() => JSON.parse(SBV2.engine.notes()).pad ?? null);
    check(mode, "a pad graded on an area is the current app's: at the mean of its rim it cuts 2,100 and fills 2,300 cu yd, and its daylight lines and contours are drawn, every line kept when asked; Balance finds 1,382.55 ft; the pad is kept with the area and its drawing goes with the card", padA.z === "1382.71" && padA.cut === "2,100 cu yd" && padA.fill === "2,300 cu yd" && /to bring in$/.test(padA.net ?? "") && padA.notes?.[0] > 5 && /3:1 side slopes/.test(padA.note) && padA.kept?.z === 1382.71 && Math.abs(Number(padB.z) - 1382.55) <= 0.05 && padB.rows === 1 && padB.cut === padB.fill && Math.abs(padB.kept?.z - Number(padB.z)) < 0.005 && dayl?.name === "Pad daylight 1" && dayl.sqft > 40000 && dayl.all === dayl.lines && dayl.lines >= 1 && padGone === null, JSON.stringify({ padA, padB, dayl, padGone }));

    // ---- a design to be compared with, by name: a pad that falls, set on its area's card and balanced; the volume of
    // another area taken against it from the base chooser; sections across it; and one of EA's own surveys of the
    // ground, switched on as a layer and read under the pointer
    {
      const cardRows = () => S(() => Object.fromEntries([...document.querySelectorAll("#card > dl > dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])));
      const until = (f, a, ms = 90000) => page.waitForFunction(f, a, { timeout: ms }).then(() => true, () => false);
      const dw = await S(async () => {
        const E = SBV2.engine, layers = JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity]);
        // what other checks have made is set aside, and put back at the end
        window.__dwAside = E.work_json(); E.work_clear(); SBV2.tools.touched();
        window.__dw = { layers, cam: Array.from(E.camera()), n: SBV2.tools.made().length };
        // nothing else under the pointer while the two areas are asked about
        for (const [id] of layers) if (id !== "mywork/features") E.set_layer(id, false, 1);
        E.set_layer("mywork/features", true, 1);
        document.getElementById("card").hidden = true;
        const sq = (x, y, a) => [[x - a, y - a], [x + a, y - a], [x + a, y + a], [x - a, y + a]];
        const pad = SBV2.tools.keep("Laydown", sq(6371400, 2129100, 100), true);
        E.fly(6371400, 2129100, 0, 90, 1100, 0); SBV2.kick(); await SBV2.settled(60000);
        const r = SBV2.canvas.getBoundingClientRect(), at = (x, y) => { const s = E.screen_of(x, y, 1383); return [r.left + s[0], r.top + s[1]]; };
        return { pad, mid: at(6371400, 2129100), yard: at(6371400, 2129325) };
      });
// (a card is drawn again when the finest ground under what it is of has come: the button is pressed on the one that stays)
      const act = async name => { await until(() => { SBV2.kick(); return SBV2.engine.work_sure(); }, null, 30000); await page.waitForTimeout(400); await S(n => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === n)?.click(), name); };
      await page.mouse.click(dw.mid[0], dw.mid[1]);
      await until(() => /Laydown/.test(document.querySelector("#card header b")?.textContent ?? ""), null, 15000);
      await act("Pad");
      await until(() => [...document.querySelectorAll("#card dt")].some(d => d.textContent === "Pad at"));
      const level = { rows: await cardRows(), toward: await S(() => document.querySelector("#card .pad .to")?.hidden) };
      // the fall, by its own two boxes
      await page.fill("#card .pad .g", "3"); await page.keyboard.press("Tab");
      await until(() => [...document.querySelectorAll("#card dd")].some(d => /^3 % towards 0°$/.test(d.textContent)));
      await page.fill("#card .pad .b", "135"); await page.keyboard.press("Tab");
      await until(() => [...document.querySelectorAll("#card dd")].some(d => /^3 % towards 135°$/.test(d.textContent)));
      const fell = { rows: await cardRows(), rose: await S(() => document.querySelector("#card .pad .rose")?.textContent), kept: await S(id => SBV2.tools.made().find(m => m.id === id)?.pad, dw.pad), notes: await S(() => JSON.parse(SBV2.engine.notes()).pad ?? null) };
      await page.click("#card .pad .bal");
      await until(() => /^cut and fill balanced/.test(document.querySelector("#card .pad + .note")?.textContent ?? ""));
      const even = { rows: await cardRows(), kept: await S(id => SBV2.tools.made().find(m => m.id === id)?.pad, dw.pad) };
      await page.screenshot({ path: `${SHOTS}/pad_falling_${mode}.png` });
      check(mode, "a pad that falls is set on its area's card: 3 % towards 135°, with its edge at 1,387.0 and 1,378.5 ft; its cut, fill and net are said, it is kept with its fall, and a level pad asks for no bearing", level.toward === true && !("Its edge" in level.rows) && level.rows["Cut"] === "2,100 cu yd" && fell.rows["Pad at"] === "1,382.7 ft at its middle" && fell.rows["Falls"] === "3 % towards 135°" && fell.rows["Its edge"] === "1,387.0 ft down to 1,378.5 ft" && /^[\d,]+ cu yd$/.test(fell.rows["Cut"] ?? "") && fell.rows["Cut"] !== level.rows["Cut"] && / to (haul off|bring in)$/.test(fell.rows["Net"] ?? "") && fell.rose === "SE" && fell.kept?.grade_pct === 3 && fell.kept?.grade_dir === 135 && fell.notes?.[0] > 5, JSON.stringify({ level: level.rows["Cut"], fell }));
      check(mode, "Balance moves it bodily: the cut comes to within 1 % of the fill, and the fall stays", parseFloat((even.rows["Net"] ?? "").replace(/,/g, "")) < 40 && parseFloat(even.rows["Cut"].replace(/,/g, "")) > 3000 && Math.abs(even.kept?.z - 1382.71) < 2 && even.kept?.z !== fell.kept?.z && even.kept?.grade_pct === 3 && even.kept?.grade_dir === 135 && even.rows["Falls"] === "3 % towards 135°", JSON.stringify({ rows: even.rows, kept: even.kept }));

      // another area, round all the pad disturbs: against the pad its volume is the pad's own cut and fill
      await S(() => { SBV2.tools.keep("Yard", [[6371140, 2128840], [6371660, 2128840], [6371660, 2129360], [6371140, 2129360]], true); document.getElementById("card").hidden = true; });
      await page.mouse.click(dw.yard[0], dw.yard[1]);
      await until(() => /Yard/.test(document.querySelector("#card header b")?.textContent ?? ""), null, 15000);
      await act("Volume");
      await until(() => !!document.querySelector("#card .vol select optgroup[label='EA']"));
      const offered = await S(() => [...document.querySelectorAll("#card .vol select optgroup")].map(g => [g.label, [...g.children].map(o => o.textContent)]));
      await page.selectOption("#card .vol select", `pad:${dw.pad}`);
      await until(() => [...document.querySelectorAll("#card dt")].some(d => d.textContent === "Cut to the pad on Laydown 1"));
      const against = await cardRows();
      await page.check("#card .vol .map input");
      const mapped = await until(() => JSON.parse(SBV2.engine.values_at(6371330, 2129170) || "[]").some(v => v.layer === "mywork/water"));
      const read = await S(() => JSON.parse(SBV2.engine.values_at(6371330, 2129170) || "[]").find(v => v.layer === "mywork/water"));
      await page.screenshot({ path: `${SHOTS}/volume_against_pad_${mode}.png` });
      // the pad changed from elsewhere: the volume against it follows
      await S(([id, z]) => { SBV2.engine.work_plan(id, JSON.stringify({ pad: { z, ratio: 3, grade_pct: 3, grade_dir: 135 } })); SBV2.tools.touched(); }, [dw.pad, 1390]);
      await until(() => [...document.querySelectorAll("#card dd")].some(d => d.textContent === "pad on Laydown 1 at 1,390.0 ft"));
      const moved = await cardRows();
      await page.selectOption("#card .vol select", "ea:eg_ea");
      await until(() => [...document.querySelectorAll("#card dd")].some(d => d.textContent === "EA: existing ground (Civil 3D TIN)"));
      const tin = { rows: await cardRows(), note: await S(() => document.querySelector("#card > .note")?.textContent ?? "") };
      check(mode, "a volume is taken against a pad from the base chooser: over all the pad disturbs it is the pad's own cut and fill, the map says design less ground, and a pad moved elsewhere is followed", offered.map(g => g[0]).join() === "A pad,EA,In the ground" && offered[0][1].includes("a pad: Laydown 1") && offered[1][1].includes("EA: existing ground (Civil 3D TIN)") && against["Cut to the pad on Laydown 1"] === even.rows["Cut"] && against["Fill to the pad on Laydown 1"] === even.rows["Fill"] && /^pad on Laydown 1 at 1,38\d\.\d ft$/.test(against["Base"] ?? "") && mapped && read?.unit === "ft, design less ground" && Math.abs(read.value) < 20 && moved["Base"] === "pad on Laydown 1 at 1,390.0 ft" && moved["Fill to the pad on Laydown 1"] !== against["Fill to the pad on Laydown 1"], JSON.stringify({ offered, against, read, moved }));
      check(mode, "against EA's own survey of the ground it is a check: how far the two stand apart, and nothing dug or placed", /^(the two agree|the lidar is 0\.\d\d ft (above|below) it)$/.test(tin.rows["On the whole"] ?? "") && "Lidar standing above it" in tin.rows && !Object.keys(tin.rows).some(k => /^Cut to|^Fill to/.test(k)) && /a check, not a quantity/.test(tin.note), JSON.stringify(tin));

      // sections across the pad, asked for in the drawer
      const line = await S(async () => {
        document.querySelector("#card .close")?.click();
        const pts = [[6371200, 2129100], [6371600, 2129100]], id = SBV2.tools.keep("Across", pts, false);
        document.getElementById("card").hidden = true;
        await SBV2.earth.open(pts, id, "Across", { interval: 100, width: 400, against: "none" });
        return { id, against: SBV2.earth.said().against, offered: [...document.querySelectorAll("#xsec select.ag option")].map(o => o.textContent) };
      });
      await page.selectOption("#xsec select.ag", `pad:${dw.pad}`);
      await until(() => SBV2.earth.said().against === "Pad on Laydown 1");
      const across = await S(id => ({ drawn: document.querySelectorAll("#xsec svg.xs").length, design: document.querySelectorAll("#xsec svg.xs path.design").length, fill: document.querySelectorAll("#xsec svg.xs path.fill").length, what: document.querySelector("#xsec .what").textContent, kept: SBV2.tools.made().find(m => m.id === id)?.sections }), line.id);
      await page.screenshot({ path: `${SHOTS}/sections_against_pad_${mode}.png` });
      await page.click("#xsec .close");
      check(mode, "sections are drawn against a pad asked for by name, and it is kept with their line", line.against === null && line.offered[0] === "the design there" && line.offered[1] === "the ground alone" && line.offered.includes("a pad: Laydown 1") && across.drawn === 5 && across.design >= 3 && across.fill >= 2 && /fill to the pad on Laydown 1: [\d,]+ cu yd/.test(across.what) && across.kept?.against === `pad:${dw.pad}`, JSON.stringify({ line, across }));

      // EA's existing ground, as a layer: by its row in the panel, read under the pointer
      await S(async () => { const E = SBV2.engine; E.fly(6371744, 2128677, 0, 90, 700, 0); SBV2.kick(); await SBV2.settled(60000); });
      await ask("EA ground less lidar");
      const found = await S(() => { const names = SBV2.palette.rows(); SBV2.palette.close(); globalThis.__row("design/eg_ea").querySelector("input").click(); return names; });
      await until(() => { const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "design/eg_ea"); return l?.on && l.values?.arrived && l.loaded; });
      await S(async () => { SBV2.kick(); await SBV2.settled(60000); });
      // somewhere the two differ: a difference within the rasters' own steps is not drawn
      const spot = await S(() => { const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(); for (let k = 0; k < 4000; k++) { const x = 6371600 + (k % 80) * 4, y = 2128560 + Math.floor(k / 80) * 5, v = JSON.parse(E.values_at(x, y) || "[]").find(v => v.layer === "design/eg_ea"); if (v && Math.abs(v.value) > 0.15 && Math.abs(v.value) < 0.9) { const s = E.screen_of(x, y, 1390); if (document.elementFromPoint(r.left + s[0], r.top + s[1]) === SBV2.canvas) return { at: [r.left + s[0], r.top + s[1]], v }; } } return null; });
      if (spot) await page.mouse.move(spot.at[0], spot.at[1]);
      await until(() => /EA's survey less the lidar/.test(document.getElementById("coords").textContent), null, 15000);
      const check3 = await S(() => { const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "design/eg_ea"), box = document.querySelector('#layers .scale[data-layer="design/eg_ea"]'); return { status: document.getElementById("coords").textContent, sub: l.sub, provenance: l.provenance, scale: [l.values.lo, l.values.hi], ticks: box ? [...box.querySelectorAll(".ticks span")].map(s => s.textContent).join(" ") : "" }; });
      await page.screenshot({ path: `${SHOTS}/ea_ground_check_${mode}.png` });
      const back = await S(async () => {
        const E = SBV2.engine, w = window.__dw;
        document.getElementById("card").hidden = true;
        for (let k = 0; k < 40 && SBV2.tools.made().length > w.n; k++) E.work_undo();
        SBV2.tools.touched();
        for (const [id, on, op] of w.layers) E.set_layer(id, on, op);
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        const left = SBV2.tools.made().length - w.n;
        E.work_clear(); if (window.__dwAside) E.work_load(window.__dwAside); SBV2.tools.touched();
        delete window.__dw; delete window.__dwAside;
        return { left, layers: JSON.stringify(JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity])) === JSON.stringify(w.layers), notes: SBV2.engine.notes(), drawer: document.getElementById("xsec").hidden };
      });
      check(mode, "EA's own existing ground is a layer of its difference from the lidar, switched on in the panel and read under the pointer: a check of two surveys, so it says how far apart they are and no volume", !!spot && check3.sub === "EA's surveys against the lidar" && check3.scale.join() === "-1,1" && check3.ticks === "-1 -0.5 0 0.5 1" && /\+0\.01 ft on the mean, ±0\.16 ft \(one standard deviation\), 97\.8 % of 191 ac within 0\.5 ft\. A check of one survey/.test(check3.provenance) && !/yd³/.test(check3.provenance) && /≈ -?0\.\d+ ft, EA's survey less the lidar/.test(check3.status), JSON.stringify({ found, spot, check3 }));
      check(mode, "and everything is left as it was found", back.left === 0 && back.layers && back.drawer && !/pad|xsec/.test(back.notes), JSON.stringify(back));
    }

    // ---- cross-sections along a line: a drawing a station across the foot of the view, at one scale;
    // over the excavation, the design under the ground and the cut between them
    const xs = await S(async () => {
      const wait = ms => new Promise(r => setTimeout(r, ms)), X = SBV2.earth, box = document.getElementById("xsec");
      const line = [[6370000, 2126140], [6370300, 2126140]];
      const id = SBV2.tools.keep("Section line", line, false);
      const name = SBV2.tools.made().find(m => m.id === id).name;
      await X.open(line, id, name);
      const first = { said: X.said(), drawn: box.querySelectorAll("svg.xs").length, cut: box.querySelectorAll("svg.xs path.cut").length, design: box.querySelectorAll("svg.xs path.design").length, names: [...box.querySelectorAll("svg.xs text.sta")].map(t => t.textContent), what: box.querySelector(".what").textContent, on: JSON.parse(SBV2.engine.notes()).xsec ?? null, kept: SBV2.tools.made().find(m => m.id === id).sections ?? null };
      const iv = box.querySelector("select.iv"); iv.value = "25"; iv.dispatchEvent(new Event("change"));
      for (let k = 0; k < 400 && X.said().stations !== 13; k++) await wait(50);
      const closer = { stations: X.said().stations, kept: SBV2.tools.made().find(m => m.id === id).sections ?? null };
      box.querySelector(".close").click();
      return { first, closer, closed: box.hidden && (JSON.parse(SBV2.engine.notes()).xsec ?? null) === null, card: [...document.querySelectorAll("#card .acts button")].map(b => b.textContent) };
    });
    check(mode, "sections along a line are drawn a station a drawing, named 0+00 on; over the excavation each shows the design and the cut to it, with the volume by average end area; their spacing is changed and kept with the line", xs.first.said.open && xs.first.said.stations === 7 && xs.first.drawn === 7 && xs.first.said.against === "Residential excavation bottom" && xs.first.cut >= 3 && xs.first.design === 7 && xs.first.names.join() === "0+00,0+50,1+00,1+50,2+00,2+50,3+00" && /by average end area/.test(xs.first.what) && xs.first.on?.[0] === 7 && xs.first.kept?.interval === 50 && xs.closer.stations === 13 && xs.closer.kept?.interval === 25 && xs.closed, JSON.stringify(xs));

    // ---- a drawing is opened like a session: the DXF this app wrote comes back as lines, areas, points and words
    const dxfIn = await S(() => {
      const E = SBV2.engine, before = SBV2.tools.made().length;
      const ok = SBV2.tools.open(E.work_export("dxf"), "mine.dxf");
      const said = document.getElementById("toast").textContent, after = SBV2.tools.made();
      const kinds = [...new Set(after.slice(before).map(m => m.kind))].sort();
      const undid = E.work_undo();
      const bad = SBV2.tools.open("0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n5\n0\nENDSEC\n0\nEOF\n", "local.dxf");
      return { ok, said, took: after.length - before, kinds, undid, end: SBV2.tools.made().length === before, bad, badSaid: document.getElementById("toast").textContent };
    });
    check(mode, "a DXF drawing is opened into what is here as one edit; one that is not in State Plane feet is refused in words", dxfIn.ok && dxfIn.took > 5 && new RegExp(`^Opened ${dxfIn.took} from mine\\.dxf`).test(dxfIn.said) && dxfIn.kinds.includes("area") && dxfIn.kinds.includes("distance") && dxfIn.kinds.includes("text") && dxfIn.kinds.includes("redline") && dxfIn.undid === `open ${dxfIn.took} features` && dxfIn.end && !dxfIn.bad && /^local\.dxf: /.test(dxfIn.badSaid), JSON.stringify(dxfIn));
    // ---- a table of points is opened the same way: a row a point of the user's own, with its columns
    const csvIn = await S(() => {
      const E = SBV2.engine, before = SBV2.tools.made().length;
      const ok = SBV2.tools.open("Location,Easting,Northing,Hg (mg/kg)\nT-1,6371500,2129300,12.5\nT-2,6371520,2129310,\n,,,4\n", "pits.csv");
      const said = document.getElementById("toast").textContent, m = SBV2.tools.made().slice(before);
      // what was made as a table: a row a feature, a CSV's own columns among the columns; it follows what is made
      globalThis.__head("work");
      [...document.querySelectorAll("#layers .out button")].find(b => b.textContent === "Table")?.click();
      const heads = [...document.querySelectorAll("#table th")].map(t => t.textContent.trim()), n = document.querySelectorAll("#table tbody tr").length;
      const cells = [...(document.querySelectorAll("#table tbody tr")[before]?.children ?? [])].map(td => td.textContent);
      const undid = E.work_undo();
      SBV2.tools.touched();
      const table = { open: !document.getElementById("table").hidden, heads, n, cells, after: document.querySelectorAll("#table tbody tr").length };
      document.querySelector("#table .close")?.click();
      const bad = SBV2.tools.open("a,b\n1,2\n", "odd.csv");
      return { before, table, ok, said, names: m.map(x => x.name), kinds: m.map(x => x.kind), hg: m[0]?.rows.find(r => r[0] === "Hg (mg/kg)")?.[1], undid, bad, badSaid: document.getElementById("toast").textContent, end: SBV2.tools.made().length === before };
    });
    check(mode, "a CSV of points is opened into what is here as one edit: a row a point, named by its id and carrying its columns; a table whose columns do not say where is refused", csvIn.ok && csvIn.names.join() === "T-1,T-2" && csvIn.kinds.join() === "point,point" && csvIn.hg === "12.5" && /Opened 2 from pits\.csv · left: 1 rows without coordinates/.test(csvIn.said) && csvIn.undid === "open 2 features" && !csvIn.bad && /^odd\.csv: its columns do not say/.test(csvIn.badSaid) && csvIn.end, JSON.stringify(csvIn));
    check(mode, "what has been made is a table too: a row a feature, a CSV's own columns among its columns, and it follows what is made", csvIn.table.open && csvIn.table.heads.slice(0, 2).join() === "name,kind" && csvIn.table.heads.some(h => /^Hg \(mg\/kg\)/.test(h)) && csvIn.table.n === csvIn.before + 2 && csvIn.table.cells[0] === "T-1" && csvIn.table.cells.includes("12.5") && csvIn.table.after === csvIn.before, JSON.stringify(csvIn.table));

    // ---- a photograph is kept where its own GPS tag says, with its picture; it travels in the session
    const jpg = fs.readFileSync(path.resolve(HERE, "../../../test/fixtures/photo_exif.jpg")).toString("base64");
    const shot = await S(async b64 => {
      const E = SBV2.engine, bytes = Uint8Array.from(atob(b64), c => c.charCodeAt(0));
      const want = Array.from(E.to_plane(-122.66888086111112, 39.00603338888889));
      const id = await SBV2.photos.take(bytes, "image/jpeg");
      for (let k = 0; k < 100 && !document.querySelector("#card img.photo")?.naturalWidth; k++) await new Promise(r => setTimeout(r, 50));
      const m = SBV2.tools.made().find(x => x.id === id), pic = document.querySelector("#card img.photo");
      const kept = JSON.parse(SBV2.tools.session()).features.at(-1);
      const notOne = await SBV2.photos.take(new TextEncoder().encode("not a picture"), "image/jpeg");
      const out = { id, kind: m?.kind, name: m?.name, off: m ? Math.hypot(m.at[0] - want[0], m.at[1] - want[1]) : null, placed: m?.rows[0]?.[1], taken: m?.rows[1]?.[1], pic: pic ? [pic.naturalWidth, pic.naturalHeight] : null, kept: kept?.note?.is, keptPic: /^data:image\/jpeg;base64,/.test(kept?.note?.img ?? ""), notOne, said: document.getElementById("toast").textContent, report: SBV2.report() };
      document.getElementById("card").hidden = true;
      return { ...out, report: { sections: (out.report.match(/<section>/g) ?? []).length, made: SBV2.tools.made().length, figure: /<figure><img src="data:image\/jpeg;base64,[A-Za-z0-9+/]{2000,}/.test(out.report), photo: (out.report.match(/<section>.*?<\/section>/gs) ?? []).some(x => x.includes("Photograph") && x.includes('<img src="data:image/jpeg')), foot: /planning-level, 2 significant figures/.test(out.report) } };
    }, jpg);
    check(mode, "a photograph is kept where its own GPS tag says, with when it was taken and its picture on its card and in the session; what is not a picture makes nothing", shot.id > 0 && shot.kind === "photo" && shot.name === "Photo 1" && shot.off !== null && shot.off < 2 && /GPS tag/.test(shot.placed ?? "") && shot.taken === "2026-08-14 09:41:07" && shot.pic?.[0] > 8 && shot.kept === "photo" && shot.keptPic && shot.notOne === 0 && /not a picture/.test(shot.said), JSON.stringify({ ...shot, report: undefined }));
    check(mode, "the report sheet is the view as it stands and a section a feature made, a photograph with its picture, the planning-level caveat at its foot", shot.report.sections === shot.report.made && shot.report.sections > 3 && shot.report.figure && shot.report.photo && shot.report.foot, JSON.stringify(shot.report));

    // ---- a fence through borings named: typed in the fence tool's line, found on the layer that has their logs
    const thru = await S(async () => {
      const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id.startsWith("invest/soil_borings_2025"));
      const was = row().on;
      E.set_layer(row().id, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !row().loaded; k++) await wait(50);
      const lost = SBV2.tools.fenceThrough("SB-9 SB-999"), lostSaid = document.getElementById("toast").textContent;
      return { was, id: row().id, lost, lostSaid };
    });
    await page.keyboard.press("f");
    await page.fill("#typed", "9 sb10 SB-11"); await page.keyboard.press("Enter");
    await page.waitForFunction(() => !document.getElementById("section").hidden, null, { timeout: 30000 }).catch(() => {});
    const thruMade = await S(async t => {
      const m = SBV2.tools.made().find(x => x.kind === "fence" && x.fence?.through?.length === 3);
      const out = { through: m?.fence.through, len: parseFloat((m?.text ?? "").split("·").pop().replace(/,/g, "")), drawer: !document.getElementById("section").hidden, tool: document.querySelector('[data-tool="fence"]').getAttribute("aria-pressed") };
      document.querySelector("#section .close")?.click();
      document.getElementById("card").hidden = true;
      SBV2.engine.set_layer(t.id, t.was, 1); SBV2.kick();
      return out;
    }, thru);
    check(mode, "a fence through borings typed by name runs hole to hole in the order named (9, sb10, SB-11: 869 ft) and opens its section; a name that is not on the view is said", thru.lost === 0 && /No boring called SB-999/.test(thru.lostSaid) && thruMade.through?.join() === "SB-9,SB-10,SB-11" && Math.abs(thruMade.len - 869.2) < 1.5 && thruMade.drawer && thruMade.tool === "false", JSON.stringify({ thru, thruMade }));

    // ---- what a storm pipe can carry: on its card, from the worker; and where it cannot be said, what is not yet surveyed
    const pipeWas = await S(() => ({ cam: Array.from(SBV2.engine.camera()), ids: SBV2.tools.made().map(m => m.id) }));
    const pipe = await S(async () => {
      const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms)), ID = "framework/storm_cad";
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID), was = row().on;
      E.set_layer(ID, true, 1); SBV2.kick();
      for (let k = 0; k < 400 && !row().loaded; k++) await wait(50);
      const all = await SBV2.compute.run({ kind: "pipes" });
      const r = SBV2.canvas.getBoundingClientRect();
      return { was, known: all.known, total: all.total, said: all.said, main: all.conduits.find(c => c.id === "herman_main_n")?.rows, upper: all.conduits.find(c => c.id === "storm_main_upper")?.rows[2][1], x: r.left + r.width / 2, y: r.top + r.height / 2 };
    });
    // the card of a conduit, by a click on it: the impoundment's north main, where it leaves the wall
    const onPipe = await S(async () => {
      const E = SBV2.engine, ID = "framework/storm_cad", W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight;
      const names = JSON.parse(E.feature_names(ID) || "[]"), k = names.findIndex(n => /herman main/i.test(n));
      E.fly_to_layer(ID, k < 0 ? 0 : k); SBV2.kick();
      await SBV2.settled(60000);
      // a place on the view where a storm conduit is under the pointer: the nearest to one that is found
      let best = null;
      for (let j = 0.15; j < 0.9; j += 0.025) for (let i = 0.22; i < 0.85; i += 0.0125) {
        const f = JSON.parse(E.pick_features(i * W, j * H))[0];
        if (f && f.layer === ID && f.px !== null && (!best || f.px < best.px)) best = { i, j, px: f.px, name: f.name };
      }
      if (!best) return { names: names.slice(0, 6), k };
      const r = SBV2.canvas.getBoundingClientRect();
      return { x: r.left + best.i * W, y: r.top + best.j * H, name: best.name, px: best.px };
    });
    if (onPipe?.x) await page.mouse.click(onPipe.x, onPipe.y);
    await page.waitForFunction(() => [...document.querySelectorAll("#card dt")].some(d => d.textContent === "Flows full at"), null, { timeout: 30000 }).catch(() => {});
    const pipeCard = await S(t => {
      const rows = Object.fromEntries([...document.querySelectorAll("#card dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent]));
      const out = { title: document.querySelector("#card header b")?.textContent, pipe: rows["Pipe"], slope: rows["Slope"], full: rows["Flows full at"], note: [...document.querySelectorAll("#card .note")].map(n => n.textContent).join(" | ") };
      document.getElementById("card").hidden = true;
      SBV2.engine.set_layer("framework/storm_cad", t.was, 1); SBV2.kick();
      return out;
    }, pipe);
    check(mode, "what a storm pipe can carry flowing full is on its card — Manning where its size, material and a slope are known, and where one is not, which: 2 of the 27 today, both provisional", pipe.known === 2 && pipe.total === 27 && pipe.main?.[0][1] === "24 in HDPE" && /^29\.2 cfs at .* · provisional$/.test(pipe.main?.[2][1] ?? "") && /^unknown — survey pending: roughness/.test(pipe.upper ?? "") && !!onPipe?.x && !!pipeCard.pipe && !!pipeCard.slope && /cfs|unknown — survey pending/.test(pipeCard.full ?? "") && /Manning, flowing full/.test(pipeCard.note), JSON.stringify({ pipe: { ...pipe, main: pipe.main }, onPipe, pipeCard }));

    await S(async was => {
      const E = SBV2.engine;
      E.tool(""); document.getElementById("card").hidden = true;
      for (const m of SBV2.tools.made()) if (!was.ids.includes(m.id)) SBV2.tools.remove(m.id);
      E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
    }, pipeWas);

    // ---- drafting to the foot: the next point is typed, held to a bearing, or snapped to what is drawn. Held: a line
    // whose second point is typed @150<45 is 150.0 ft long at 45 degrees counter-clockwise from east (the current
    // app's angle); a point typed as an easting and a northing, or a latitude and a longitude, is on them, and one
    // that cannot be read is refused in words with nothing made; with Shift held the next point is on a 45-degree ray
    // from the last, and a Shift-drag still turns the view; the midpoint and the crossing of two lines of one's own —
    // and the foot of a perpendicular to one, and the nearest point of it — are landed on and said by kind, and none
    // of it with Alt held. (Every other layer is put away meanwhile: only the two lines are there to be snapped to.)
    {
      const dWas = await S(async () => {
        const E = SBV2.engine, cam = Array.from(E.camera());
        const layers = JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity]);
        for (const [id] of layers) if (!id.startsWith("mywork/")) E.set_layer(id, false, 1);
        // (and what an earlier block drew goes: the midpoint of a redline of its own is a thing to be landed on too)
        for (const m of SBV2.tools.made()) SBV2.tools.remove(m.id);
        document.getElementById("card").hidden = true;
        E.fly(6371500, 2129300, 0, 90, 700, 0); SBV2.kick();
        await SBV2.settled(60000);
        const r = SBV2.canvas.getBoundingClientRect();
        return { cam, layers, ids: SBV2.tools.made().map(m => m.id), box: [r.left, r.top, r.width, r.height] };
      });
      const dNew = () => S(ids => SBV2.tools.made().filter(m => !ids.includes(m.id)), dWas.ids);
      const dState = () => S(() => ({ ...JSON.parse(SBV2.engine.tool_state() ?? "null"), line: document.querySelector("#mode .d")?.textContent ?? "", typed: document.getElementById("typed").value, typing: document.activeElement?.id === "typed", shown: !document.getElementById("typed").hidden, toast: document.getElementById("toast").hidden ? "" : document.getElementById("toast").textContent }));
      // where a place on the ground is on the page: the view's own pick, turned round
      const dAt = xy => S(([x, y]) => {
        const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(), k = E.camera()[6];
        let [px, py] = [r.width / 2, r.height / 2];
        for (let i = 0; i < 6; i++) { const g = E.pick(px, py); if (!g.length) break; px += (x - g[0]) / k; py -= (y - g[1]) / k; }
        return [r.left + px, r.top + py];
      }, xy);
      const [cx, cy] = [dWas.box[0] + dWas.box[2] / 2, dWas.box[1] + dWas.box[3] / 2];

      // a line: its first point clicked, its second typed
      await page.keyboard.press("d");
      await page.mouse.move(cx - 120, cy + 90); await page.mouse.click(cx - 120, cy + 90);
      await page.keyboard.type("@150<45");
      const typing = await dState();
      await page.keyboard.press("Enter");
      const typedIn = await dState();
      await page.keyboard.press("Enter");
      const L1 = (await dNew())[0];
      const [a1, b1] = L1?.pts ?? [[0, 0], [0, 0]];
      const len1 = Math.hypot(b1[0] - a1[0], b1[1] - a1[1]), brg1 = Math.atan2(b1[1] - a1[1], b1[0] - a1[0]) * 180 / Math.PI;
      check(mode, "a line whose second point is typed @150<45 is 150.0 ft long at 45 degrees counter-clockwise from east, read back as it is typed and placed by Enter", L1?.kind === "distance" && Math.abs(len1 - 150) < 0.005 && Math.abs(brg1 - 45) < 0.001 && typing.typing && typing.shown && typing.typed === "@150<45" && /^→ E [\d,.]+  N [\d,.]+$/.test(typing.line) && typing.points === 1 && typedIn.points === 2 && !typedIn.typing && !typedIn.shown && /^150\.0 ft/.test(L1.rows[0][1]), `${len1.toFixed(4)} ft at ${brg1.toFixed(5)} deg; while typed: "${typing.line}"; its card: ${L1?.rows[0]?.[1]}`);

      // a point: an easting and a northing; a latitude and a longitude; and what is no point
      const want = [a1[0] + 61.25, a1[1] + 140.5];
      await page.keyboard.press("p");
      await page.keyboard.type(`${want[0].toLocaleString("en-US", { maximumFractionDigits: 3 })}, ${want[1].toFixed(3)}`);
      await page.keyboard.press("Enter");
      const P1 = (await dNew())[1];
      const ll = await S(() => { const c = SBV2.engine.camera(), q = Array.from(SBV2.engine.to_plane(-122.6627, 39.0057)); return { q, here: [c[0], c[1]] }; });
      await page.keyboard.type("39.0057, -122.6627");
      await page.keyboard.press("Enter");
      const P2 = (await dNew())[2];
      await page.keyboard.type("@10,0");
      await page.keyboard.press("Enter");
      const refused = await dState(), nRefused = (await dNew()).length;
      await page.keyboard.press("Escape");
      const putAway = await dState();
      await page.keyboard.type("150,75");
      await page.keyboard.press("Enter");
      const farOff = await dState(), nFar = (await dNew()).length;
      await page.keyboard.press("Escape"); await page.keyboard.press("Escape");
      const down = await S(() => SBV2.engine.tool_state());
      check(mode, "a point typed as an easting and a northing lands on them, and one typed as a latitude and a longitude where the projection puts it; one from a last point there is not, or nowhere near the site, is refused in words and nothing is made; Esc puts the typed line away first and the tool down second", P1?.kind === "point" && Math.hypot(P1.at[0] - want[0], P1.at[1] - want[1]) < 0.01 && ll.q.length === 2 && P2?.kind === "point" && Math.hypot(P2.at[0] - ll.q[0], P2.at[1] - ll.q[1]) < 0.01 && /no last point/.test(refused.toast) && refused.typed === "@10,0" && refused.typing && nRefused === 3 && putAway.kind === "point" && !putAway.shown && !putAway.typing && /^"150,75" is [\d,]+ miles from here: for a point from the last one, type @150,75\.$/.test(farOff.toast) && nFar === 3 && down === "null", `${P1?.at} for ${want}; ${P2?.at} for ${ll.q.map(v => v.toFixed(2))}; "${refused.toast}"; "${farOff.toast}"`);

      // Shift: the pointer is held to the nearest bearing from the last point, and the click lands on it
      const camS = await S(() => Array.from(SBV2.engine.camera()));
      await page.keyboard.press("d");
      await page.mouse.move(cx + 140, cy + 150); await page.mouse.click(cx + 140, cy + 150);
      await page.mouse.move(cx + 260, cy + 40);
      const free = await dState();
      await page.keyboard.down("Shift");
      const heldKey = await dState();
      await page.mouse.move(cx + 262, cy + 42);
      const held = await dState();
      await page.mouse.click(cx + 262, cy + 42);
      // still held, the pointer goes north of the new point; then Shift is let go with the pointer still, and a
      // distance typed goes along the bearing the sketch was left on (a number cannot be typed with Shift down)
      const [bx, by] = await dAt(await S(() => Array.from(SBV2.engine.tool_anchor()).slice(0, 2)));
      await page.mouse.move(bx + 6, by - 110);
      const north = await dState();
      await page.keyboard.up("Shift");
      const let_go = await dState();
      await page.keyboard.type("80");
      await page.keyboard.press("Enter");
      await page.keyboard.press("Enter");
      const L2 = (await dNew())[3];
      const [a2, b2, c2] = L2?.pts?.length === 3 ? L2.pts : [[0, 0], [0, 0], [1, 0]];
      const brg2 = Math.atan2(b2[1] - a2[1], b2[0] - a2[0]) * 180 / Math.PI, len2 = Math.hypot(b2[0] - a2[0], b2[1] - a2[1]);
      const camT = await S(() => Array.from(SBV2.engine.camera()));
      // and a Shift-DRAG, the tool still in hand, is the hand that turns the view: no point is placed
      await page.keyboard.down("Shift");
      await page.mouse.move(cx, cy + 60); await page.mouse.down(); await page.mouse.move(cx + 160, cy + 40, { steps: 6 });
      await page.waitForTimeout(300);
      await page.mouse.up(); await page.keyboard.up("Shift");
      await S(() => SBV2.settled());
      const turned = await S(() => ({ cam: Array.from(SBV2.engine.camera()), points: JSON.parse(SBV2.engine.tool_state()).points }));
      await S(c => { SBV2.engine.fly(c[0], c[1], c[3], c[4], c[5], 0); SBV2.kick(); return SBV2.settled(60000); }, camS);
      const turn = Math.abs(((turned.cam[3] - camT[3] + 540) % 360) - 180);
      check(mode, "with Shift held the next point of a line lies on a 45-degree ray from the last — said as a bearing and a distance, at the key and at the click; let go with the pointer still, a distance typed goes along the bearing it was left on: 80 ft due north to the last bit; and a Shift-drag still turns the view and places nothing", L2?.kind === "distance" && Math.abs(brg2 - 45) < 0.01 && len2 > 50 && !free.held && /^45° · [\d.]+ ft$/.test(heldKey.held ?? "") && /^45° · [\d.]+ ft$/.test(held.held ?? "") && /^held to 45° · /.test(held.line) && /^90° · /.test(north.held ?? "") && /^90° · /.test(let_go.held ?? "") && c2[0] === b2[0] && Math.abs(c2[1] - b2[1] - 80) < 1e-6 && Math.abs(camT[3] - camS[3]) < 0.01 && Math.hypot(camT[0] - camS[0], camT[1] - camS[1]) < 0.01 && turn > 20 && turned.points === 0, `${brg2.toFixed(5)} deg, ${len2.toFixed(2)} ft; "${held.line}"; then ${(c2[0] - b2[0]).toExponential(1)} ft east and ${(c2[1] - b2[1]).toFixed(6)} ft north; the click turned the view ${Math.abs(camT[3] - camS[3]).toFixed(3)} deg, the drag ${turn.toFixed(1)} deg`);
      await page.keyboard.press("Escape");

      // a second line across the first, typed from end to end; then what the two offer a point aimed near them
      await page.keyboard.press("d");
      await page.keyboard.type(`${(a1[0] + 40).toFixed(3)},${a1[1].toFixed(3)}`); await page.keyboard.press("Enter");
      await page.keyboard.type("@100<110"); await page.keyboard.press("Enter");
      await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
      const L3 = (await dNew())[4];
      const [a3, b3] = L3?.pts ?? [[0, 0], [0, 1]];
      const mid = [(a1[0] + b1[0]) / 2, (a1[1] + b1[1]) / 2];
      // where a1→b1 and a3→b3 cross
      const den = (b1[0] - a1[0]) * (b3[1] - a3[1]) - (b1[1] - a1[1]) * (b3[0] - a3[0]), t = ((a3[0] - a1[0]) * (b3[1] - a3[1]) - (a3[1] - a1[1]) * (b3[0] - a3[0])) / den;
      const cross = [a1[0] + (b1[0] - a1[0]) * t, a1[1] + (b1[1] - a1[1]) * t];
      await page.keyboard.press("p");
      const snapTo = async (xy, off) => {
        const [x, y] = await dAt(xy);
        await page.mouse.move(x + off[0], y + off[1]);
        const said = await dState();
        await page.keyboard.down("Alt");
        await page.mouse.move(x + off[0] + 1, y + off[1]);
        const alt = await dState();
        await page.keyboard.up("Alt");
        await page.mouse.move(x + off[0], y + off[1]);
        await page.mouse.click(x + off[0], y + off[1]);
        const at = (await dNew()).at(-1).at;
        return { said, alt, at, off: Math.hypot(at[0] - xy[0], at[1] - xy[1]) };
      };
      const sMid = await snapTo(mid, [4, 3]), sCross = await snapTo(cross, [-3, 4]);
      // three quarters of the way along the first line, clear of its middle, its ends and the crossing: the nearest point of it
      const q34 = [a1[0] + (b1[0] - a1[0]) * 0.78, a1[1] + (b1[1] - a1[1]) * 0.78];
      const sNear = await snapTo(q34, [3, 3]);
      const onLine = Math.abs((sNear.at[0] - a1[0]) * (b1[1] - a1[1]) - (sNear.at[1] - a1[1]) * (b1[0] - a1[0])) / len1;
      await page.keyboard.press("Escape");
      // a line begun off the first and aimed near the foot of its perpendicular lands on the foot
      const foot = [a1[0] + (b1[0] - a1[0]) * 0.64, a1[1] + (b1[1] - a1[1]) * 0.64], off1 = [foot[0] + 60 * Math.SQRT1_2, foot[1] - 60 * Math.SQRT1_2];
      await page.keyboard.press("d");
      await page.keyboard.type(`${off1[0].toFixed(4)},${off1[1].toFixed(4)}`); await page.keyboard.press("Enter");
      const [fx, fy] = await dAt(foot);
      await page.mouse.move(fx + 4, fy - 2);
      const sPerp = await dState();
      await page.mouse.click(fx + 4, fy - 2); await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
      const L4 = (await dNew()).at(-1);
      const footOff = Math.hypot(L4.pts[1][0] - foot[0], L4.pts[1][1] - foot[1]);
      check(mode, "a point aimed a few pixels from the midpoint of a line of one's own, and from where two of them cross, lands on it to the hundredth of a foot and the tool says which by kind; with Alt held it says nothing", !!L3 && Math.abs(Math.hypot(b3[0] - a3[0], b3[1] - a3[1]) - 100) < 0.005 && sMid.said.snap_kind === "midpoint" && sMid.said.snap === `midpoint of ${L1.name}` && sMid.said.line === sMid.said.snap && sMid.off < 0.01 && sCross.said.snap_kind === "intersection" && sCross.said.snap === `intersection of ${L1.name} and ${L3.name}` && sCross.off < 0.01 && sMid.alt.snap === null && sCross.alt.snap === null, `midpoint: "${sMid.said.line}", ${sMid.off.toFixed(4)} ft off; crossing: "${sCross.said.line}", ${sCross.off.toFixed(4)} ft off; with Alt: ${JSON.stringify(sMid.alt.snap)}`);
      check(mode, "anywhere else along the line a point lands on the line itself, and a line begun off it lands on the foot of its perpendicular: each said by kind", sNear.said.snap_kind === "nearest" && sNear.said.snap === `on ${L1.name}` && onLine < 0.01 && sNear.off < 12 * camS[6] && sPerp.snap_kind === "perpendicular" && sPerp.snap === `perpendicular to ${L1.name}` && footOff < 0.01, `"${sNear.said.line}", ${onLine.toFixed(4)} ft off the line; "${sPerp.snap}", ${footOff.toFixed(4)} ft off the foot; at ${camS[6].toFixed(2)} ft to a pixel`);

      // as it was found: what was made is undone, the layers and the view are put back, and nothing is left typed in
      const dEnd = await S(async was => {
        const E = SBV2.engine;
        document.activeElement?.blur?.();
        for (let k = 0; k < 20 && SBV2.tools.made().some(m => !was.ids.includes(m.id)); k++) E.work_undo();
        SBV2.tools.touched();
        for (const [id, on, opacity] of was.layers) E.set_layer(id, on, opacity);
        document.getElementById("card").hidden = true;
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick();
        await SBV2.settled(60000);
        return { left: SBV2.tools.made().length - was.ids.length, tool: E.tool_state(), focus: document.activeElement?.tagName };
      }, dWas);
      check(mode, "what the drafting made is undone and the view is as it was", dEnd.left === 0 && dEnd.tool === "null" && dEnd.focus !== "INPUT", JSON.stringify(dEnd));
    }

    // ---- overtopping for any pond and for an area of one's own: Frog Pond from its card through the real button
    // (its culvert, then its rim), the stage–storage chart with the slider's level a cursor on it, the routes and
    // the analysis taken away together; an area of one's own drawn as Green Pond gives Green Pond's numbers, and a
    // ring off the survey is refused in words
    {
      const pondAt = await S(async () => {
        const E = SBV2.engine, ID = "design/gis_water";
        const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
        const was = { cam: Array.from(E.camera()), on: row().on, opacity: row().opacity, ids: SBV2.tools.made().map(m => m.id) };
        E.set_layer(ID, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !row().loaded; k++) await new Promise(r => setTimeout(r, 50));
        E.fly_to_layer(ID, JSON.parse(E.feature_names(ID)).indexOf("Frog Pond")); SBV2.kick();
        await SBV2.settled(60000);
        const r = SBV2.canvas.getBoundingClientRect();
        return { was, x: r.left + r.width / 2, y: r.top + r.height / 2 };
      });
      await page.mouse.click(pondAt.x, pondAt.y);
      const pond = await S(async () => {
        const E = SBV2.engine, card = document.getElementById("card");
        for (let k = 0; k < 100 && card.hidden; k++) await new Promise(r => setTimeout(r, 50));
        const button = () => card.querySelector("header b")?.textContent === "Frog Pond" && [...card.querySelectorAll(".acts button")].find(b => b.textContent === "Overtopping");
        for (let n = card.querySelectorAll("footer button").length, k = 0; k < n && !button(); k++) {
          [...card.querySelectorAll("footer button")].find(b => b.textContent === "Frog Pond")?.click() ?? card.querySelectorAll("footer button")[0]?.click();
          await new Promise(r => setTimeout(r, 200));
        }
        const b = button();
        if (!b) return { button: false, title: card.querySelector("header b")?.textContent, also: [...card.querySelectorAll("footer button")].map(x => x.textContent) };
        b.click();
        for (let k = 0; k < 2400 && !card.querySelector(".stage input") && !/^No overtopping/.test(card.querySelector(".note")?.textContent ?? ""); k++) await new Promise(r => setTimeout(r, 50));
        const rows = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent]));
        const range = card.querySelector(".stage input"), fig = card.querySelector(".stagechart");
        const svg = fig?.querySelector("svg"), cur = () => Number(fig?.querySelector(".c line")?.getAttribute("x1"));
        const chart = { rows: Number(range?.max) + 1, rules: svg?.querySelectorAll("line.r").length ?? 0, named: [...(svg?.querySelectorAll("text.rn") ?? [])].map(t => t.textContent), label: svg?.getAttribute("aria-label") ?? "", shown: fig?.querySelector(".c")?.getAttribute("visibility"), csv: !!fig?.querySelector("button") };
        chart.x0 = cur(); chart.level0 = fig?.dataset.level;
        range.value = range.max; range.dispatchEvent(new Event("input"));
        chart.x1 = cur(); chart.level1 = fig?.dataset.level;
        range.value = "0"; range.dispatchEvent(new Event("input"));
        chart.x2 = cur();
        // the discharge traced, then the water cleared: the analysis and every route, one undo brings the routes back
        const n0 = SBV2.tools.made().length;
        const go = [...card.querySelectorAll(".acts button")].find(x => x.textContent === "Trace the discharge");
        go?.click();
        for (let k = 0; k < 2400 && go && !/Traced|No route/.test(go.textContent); k++) await new Promise(r => setTimeout(r, 50));
        const traced = SBV2.tools.made().length - n0;
        [...card.querySelectorAll(".acts button")].find(x => x.textContent === "Clear water")?.click();
        await SBV2.settled(60000);
        const clear = { traced, hidden: card.hidden, left: SBV2.tools.made().filter(m => m.kind === "raindrop").length, said: document.getElementById("toast")?.textContent ?? "", band: JSON.parse(E.values_at(...Array.from(E.camera()).slice(0, 2)) || "[]").some(v => v.layer === "mywork/water") };
        const undone = E.work_undo();
        clear.undo = undone; clear.back = SBV2.tools.made().length - n0;
        for (const m of SBV2.tools.made().slice(n0)) SBV2.tools.remove(m.id);
        return { button: true, title: card.querySelector("header b")?.textContent, rows, chart, clear };
      });
      check(mode, "any water body has the overtopping from its card: Frog Pond leaves through its culvert at 1,415.74 ft, under its rim at 1,416.04, with the stage–storage chart drawn and the slider's level a cursor on it", pond.button && pond.title === "Frog Pond" && /^1,415\.74 ft · \+[\d.]+ ft( · [\d.]+ ac-ft)? · through pond culvert$/.test(pond.rows?.["First discharge"] ?? "") && /^1,416\.04 ft .* above pond culvert$/.test(pond.rows["Rim spill"] ?? "") && /the lidar's flat return/.test(pond.rows["Water level"] ?? "") && pond.chart.rows > 2 && new RegExp(`, ${pond.chart.rows} rows$`).test(pond.chart.label) && pond.chart.rules >= 2 && pond.chart.named.includes("rim") && pond.chart.named.includes("pond culvert") && pond.chart.shown === "visible" && pond.chart.csv && pond.chart.x1 > pond.chart.x0 && pond.chart.x2 < pond.chart.x0 && pond.chart.level1 !== pond.chart.level0, JSON.stringify({ ...pond, clear: undefined }));
      check(mode, "clear water takes the analysis and every route away as one edit, and one undo brings the routes back", pond.clear?.traced === 1 && pond.clear.hidden && pond.clear.left === 0 && /water route cleared with the analysis/.test(pond.clear.said) && !pond.clear.band && pond.clear.undo === "delete 1 water route" && pond.clear.back === 1, JSON.stringify(pond.clear));
      const own = await S(async () => {
        const E = SBV2.engine, ID = "design/gis_water", card = document.getElementById("card");
        const ask = async (pts, name) => {
          const id = SBV2.tools.keep(name, pts, true);
          SBV2.tools.onMade(id);
          for (let k = 0; k < 100 && card.querySelector("header b")?.textContent !== name; k++) await new Promise(r => setTimeout(r, 50));
          const b = [...card.querySelectorAll(".acts button")].find(x => x.textContent === "Overtopping");
          b?.click();
          for (let k = 0; k < 2400 && b && !card.querySelector(".stage input") && !/^No overtopping/.test(card.querySelector(".note")?.textContent ?? ""); k++) await new Promise(r => setTimeout(r, 50));
          const out = { id, button: !!b, rows: Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent])), note: card.querySelector(".note")?.textContent ?? "", chart: !!card.querySelector(".stagechart svg") };
          card.hidden = true;
          SBV2.tools.remove(id);
          return out;
        };
        const flat = E.ring(ID, JSON.parse(E.feature_names(ID)).indexOf("Green Pond"));
        const ring = Array.from({ length: flat.length / 2 }, (_, i) => [flat[i * 2], flat[i * 2 + 1]]);
        const green = await ask(ring, "My Green Pond");
        // well west of the survey, out over the lake
        const off = await ask([[6360000, 2128000], [6360300, 2128000], [6360300, 2128300], [6360000, 2128300]], "Off the survey");
        return { green, off };
      }, null);
      check(mode, "an area of one's own drawn as Green Pond has Green Pond's numbers: out through its outlet at 1,394.50 ft, its rim at 1,399.14", own.green.button && /^1,394\.50 ft · .* · through green outlet$/.test(own.green.rows["First discharge"] ?? "") && /^1,399\.14 ft/.test(own.green.rows["Rim spill"] ?? "") && own.green.chart, JSON.stringify(own.green));
      check(mode, "a ring of one's own off the survey is refused in words", own.off.button && /^No overtopping analysis: .+\.$/.test(own.off.note) && !own.off.chart, JSON.stringify(own.off));
      await S(async was => {
        const E = SBV2.engine;
        document.getElementById("card").hidden = true;
        for (const m of SBV2.tools.made()) if (!was.ids.includes(m.id)) SBV2.tools.remove(m.id);
        E.set_layer("design/gis_water", was.on, was.opacity);
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick();
        await SBV2.settled(60000);
      }, pondAt.was);
    }

    // ---- a storm of one's own: a depth and a duration go to the worker, which runs the pack's own kernels over the
    // set-up the pack carries; the answer is a storm like the baked ones, and stands beside them in Compare
    {
      const own = await S(async () => {
        await SBV2.storm.open();
        const n0 = SBV2.storm.all().length;
        const bad = await SBV2.storm.own({ depth_in: 0, duration_h: 24, dist: "IA", soil: "ruling" });
        const why = await SBV2.storm.own({ depth_in: 3, duration_h: 6, dist: "IA", soil: "ruling" });
        const r = SBV2.storm.all().at(-1), by = Object.fromEntries(SBV2.storm.all().map(x => [x.id, x.site.volume_acft]));
        const what = document.querySelector("#storm .what").textContent, opts = [...document.querySelectorAll("#storm select.which option")].map(o => o.textContent);
        // the same storm on soils all of group D runs off more; asked again, it is not run again
        const whyD = await SBV2.storm.own({ depth_in: 3, duration_h: 6, dist: "IA", soil: "D" });
        const d = SBV2.storm.all().at(-1);
        await SBV2.storm.own({ depth_in: 3, duration_h: 6, dist: "IA", soil: "ruling" });
        SBV2.storm.compare(true);
        const rows = [...document.querySelectorAll("#storm table.cmp tbody tr")].map(tr => [...tr.children].map(td => td.textContent)), cur = document.querySelector("#storm table.cmp tr.cur td")?.textContent;
        SBV2.storm.compare(false);
        const out = { n0, n: SBV2.storm.all().length, bad, why, whyD, name: r.name, vol: r.site.volume_acft, peak: r.site.peak_cfs, sum: +r.catchments.reduce((a, c) => a + c.volume_acft, 0).toFixed(1), ponds: r.ponds.length, worst: Math.max(...r.ponds.map(p => Math.abs(p.balance_pct))), small: by["25:1"], two: by["2:24"], volD: d.site.volume_acft, nameD: d.name, what, opts, rows: rows.length, last: rows.at(-2), cur, chart: !!document.querySelector("#storm .right svg path"), form: !!document.querySelector("#storm form.own") };
        SBV2.storm.close();
        return out;
      });
      check(mode, "a storm of one's own is run in the worker over the pack's own catchments, cover and ponds: it lies between the storms either side of it, its ponds balance, and one that is no storm is refused in words", own.n0 === 5 && own.n === 7 && /more than 0 and at most 40/.test(own.bad) && own.why === "" && own.whyD === "" && own.name === "3.00 in in 6 h" && own.vol > own.small && own.vol < own.two && Math.abs(own.sum - own.vol) < 0.3 && own.ponds === 6 && own.worst < 0.7 && /* (a pond is out by part of the one step its conduit is reached in) */  own.volD > own.vol && own.nameD === "3.00 in in 6 h (all group D)" && /^3\.00 in in 6 h · Type IA · one's own$/.test(own.what) && own.opts.at(-1) === "A storm of one's own…" && own.chart && own.form, JSON.stringify({ ...own, opts: undefined, last: undefined }));
      check(mode, "the storms stand side by side: what runs off, the peak, and how high each pond comes and what becomes of it", own.rows === 7 && own.last?.[0] === "3.00 in in 6 h" && own.last[1] === "3.00" && own.last.length === 12 && /ft · /.test(own.last[7]) && own.cur === "3.00 in in 6 h", JSON.stringify(own.last));
    }

    // ---- the drainage map for the drains as they are taken to be: with a conduit taken as broken the map says it is no
    // longer the map of the drains as they are, is worked out again in the worker when asked, and takes the pack's place
    {
      const ID = "framework/drainage_outlets";
      const live = await S(async ID => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
        const acres = async () => Object.fromEntries(JSON.parse(new TextDecoder().decode(await SBV2.stream.fetchChunk("p/drainage_outlets"))).map(o => [o.kind, o.acres]));
        const was = { on: row().on, water: SBV2.tools.water() };
        E.set_layer(ID, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !row().loaded; k++) await wait(50);
        const before = { line: SBV2.drains.line(), acres: await acres(), prov: row().provenance };
        SBV2.tools.setBroken("herman_pipe_s", true); SBV2.tools.setBroken("herman_pipe_n", true);
        await wait(100);
        globalThis.__row(ID);
        const stale = { line: SBV2.drains.line(), dom: document.querySelector("#layers p.live")?.textContent ?? null, button: document.querySelector("#layers p.live button")?.textContent ?? null };
        document.querySelector("#layers p.live button")?.click();
        await wait(50);
        const busy = SBV2.drains.line().text;
        for (let k = 0; k < 2400 && SBV2.drains.state().working; k++) await wait(100);
        await SBV2.settled(60000);
        const after = { line: SBV2.drains.line(), dom: document.querySelector("#layers p.live")?.textContent ?? null, acres: await acres(), prov: row().provenance, loaded: row().loaded, n: row().features };
        // every drain working again: the pack's own are put back
        SBV2.tools.setBroken("herman_pipe_s", false); SBV2.tools.setBroken("herman_pipe_n", false);
        await wait(100);
        const offer = SBV2.drains.line();
        const why = await SBV2.drains.run();
        await SBV2.settled(60000);
        const back = { why, line: SBV2.drains.line(), acres: await acres(), prov: row().provenance === before.prov };
        E.set_layer(ID, was.on, 1); SBV2.kick();
        return { before: { ...before, prov: undefined }, stale, busy, after: { ...after, prov: after.prov.slice(-110) }, moved: after.prov !== before.prov && /Worked out here, when asked/.test(after.prov) && !/assumed working/.test(after.prov), offer, back };
      }, ID);
      const sum = o => Object.values(o).reduce((a, v) => a + v, 0);
      check(mode, "the drainage map says when it is not the map of the drains as they are now taken, and is worked out again for them when asked: the outfall loses the impoundment's ground, the site is the same site", live.before.line.text === "" && Math.abs(live.before.acres.outfall - 282.01) < 0.01 && live.stale.dom === "This map is of every storm drain working. Work it out for 2 conduits taken as broken" && /^Working the map out for 2 conduits/.test(live.busy) && live.after.line.text === "Worked out here for 2 conduits taken as broken." && live.after.line.ask === null && live.after.loaded && Math.abs(live.after.acres.outfall - 197.88) < 0.5 && Math.abs(sum(live.after.acres) - sum(live.before.acres)) < 0.05 && live.moved && /This map: 2 conduits taken as broken/.test(live.after.prov), JSON.stringify(live.after));
      check(mode, "with every drain working again the pack's own map is put back", live.offer.ask === "Put the pack's own back" && live.back.why === "" && live.back.line.text === "" && Math.abs(live.back.acres.outfall - 282.01) < 0.01 && live.back.prov, JSON.stringify({ offer: live.offer, back: live.back }));
    }

    // ---- the view, kept and gone back to: a view saved under a name, the standard views on their keys, a coordinate
    // typed where a place is looked for, the view as a picture, a turn about the target, and the padlock by the "?"
    {
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), kept: localStorage.getItem("sbv2.view.v1"), views: localStorage.getItem("sbv2.views.v1"), panel: document.getElementById("layers").hidden, made: JSON.parse(SBV2.engine.work()).length }));
      const camNow = () => S(() => Array.from(SBV2.engine.camera()));
      const still = () => S(async () => { for (let k = 0; k < 4; k++) if (await SBV2.settled()) return true; return false; });
      const put = async (x, y, az, el, range) => { await S(p => { SBV2.engine.fly(...p, 0); SBV2.kick(); }, [x, y, az, el, range]); return still(); };
      const turnOff = (a, b) => Math.abs(((a - b + 540) % 360) - 180);
      // a place in the mine area, in plan and close: frames here are cheap
      const [AX, AY] = [6371500, 2129300];
      await put(AX, AY, 0, 90, 700);
      const here = await camNow();

      // a view saved under a name, gone back to from somewhere else, and removed
      await S(() => { globalThis.__head("start"); const f = document.querySelector("#views form"); f.querySelector("input").value = "  Suite   view "; f.requestSubmit(); });
      const saved = await S(() => ({ open: !!document.getElementById("views").offsetParent, rows: [...document.querySelectorAll("#views .saved .go")].map(b => b.textContent), list: SBV2.views.list(), store: JSON.parse(localStorage.getItem("sbv2.views.v1") ?? "[]"), next: document.querySelector("#views form input").placeholder }));
      await put(AX + 260, AY - 180, 30, 90, 900);
      await S(() => { [...document.querySelectorAll("#views .saved .go")].find(b => b.textContent === "Suite view")?.click(); });
      await still();
      const back = await camNow();
      // (the view came to rest a moment ago: what is kept for the next visit is written within a second of that)
      await page.waitForTimeout(1300);
      const kept = await S(() => JSON.parse(localStorage.getItem("sbv2.view.v1") ?? "null"));
      await S(() => { [...document.querySelectorAll("#views .saved .x")].find(b => b.getAttribute("aria-label") === "Remove Suite view")?.click(); });
      const gone = await S(() => ({ rows: document.querySelectorAll("#views .saved .go").length, none: document.querySelector("#views .saved p")?.textContent ?? "", list: SBV2.views.list().length, store: localStorage.getItem("sbv2.views.v1"), went: SBV2.views.go("Suite view") }));
      const s0 = saved.list.find(v => v.name === "Suite view");
      check(mode, "a view saved under a name is gone back to — its target, bearing, tilt and range — and removed", saved.open && saved.rows.includes("Suite view") && !!s0 && saved.store.some(v => v.name === "Suite view" && v.plan === true) && Math.hypot(back[0] - here[0], back[1] - here[1]) < 0.5 && turnOff(back[3], here[3]) < 0.01 && Math.abs(back[4] - here[4]) < 0.01 && Math.abs(back[5] - here[5]) < 0.5 && gone.rows === saved.rows.length - 1 && gone.list === saved.list.length - 1 && !gone.went && (gone.list > 0 || (gone.store === null && gone.none === "None saved.")), `saved ${JSON.stringify(s0)}, next "${saved.next}"; back to within ${Math.hypot(back[0] - here[0], back[1] - here[1]).toFixed(3)} ft; then ${gone.list} kept`);
      check(mode, "where the view is, is written for the next visit once it has come to rest: this view, plan said outright", !!kept && Math.hypot(kept.x - back[0], kept.y - back[1]) < 0.02 && turnOff(kept.az, back[3]) < 0.002 && Math.abs(kept.el - back[4]) < 0.002 && Math.abs(kept.range - back[5]) < 0.02 && kept.plan === true, JSON.stringify(kept));

      // the standard views, on their keys: each from a little off it, so the flight to it is a short one (and from
      // far enough off that a low view to the horizon is not a million triangles on a renderer that counts them)
      const std = [];
      for (const [id, key, az, el] of [["top", "1", 0, 90], ["n", "2", 0, 26], ["e", "4", 90, 26], ["s", "Shift+Digit3", 180, 26], ["w", "5", 270, 26], ["iso", "6", 45, 35.264]]) {
        await S(p => { SBV2.engine.fly(...p, 0); }, [AX, AY, az + 4, el === 90 ? 84 : el + 3, 12000]);
        await page.keyboard.press(key);
        await still();
        const c = await camNow();
        std.push({ id, az: +c[3].toFixed(3), el: +c[4].toFixed(3), ok: turnOff(c[3], az) < 0.01 && Math.abs(c[4] - el) < 0.01 && Math.hypot(c[0] - AX, c[1] - AY) < 0.5 });
      }
      const stdBtns = await S(() => [...document.querySelectorAll("#views .std button")].map(b => `${b.textContent}:${b.title}`));
      check(mode, "the standard views are the bearing and tilt they say, about the same target: top, looking north, east, south (Shift+3: 3 is still plan or 3D), west, and the south-west isometric", std.length === 6 && std.every(v => v.ok) && stdBtns.length === 6 && /Looking south \(Shift\+3\)/.test(stdBtns.join()), std.map(v => `${v.id} ${v.az}°/${v.el}°`).join(", "));
      await put(AX, AY, 0, 90, 700);

      // a coordinate typed where a place is looked for: State Plane feet, then a latitude and longitude
      const type = async text => {
        await page.keyboard.press("/");
        await page.keyboard.type(text);
        await page.waitForFunction(() => /^Go to E /.test(SBV2.palette.rows()[0] ?? ""), null, { timeout: 30000 }).catch(() => {});
        return S(() => ({ first: SBV2.palette.rows()[0] ?? "", of: document.querySelector("#palette li em")?.textContent ?? "" }));
      };
      const marks = () => S(() => ({ marked: Array.from(SBV2.engine.marked()).join(), made: JSON.parse(SBV2.engine.work()).length, card: document.getElementById("card").hidden }));
      const m0 = await marks();
      const o1 = await type("6371820, 2129140");
      await page.keyboard.press("Enter");
      await still();
      const g1 = await camNow();
      const m1 = await marks();
      check(mode, "a State Plane pair typed where a place is looked for is the first thing offered, and Enter flies the view's target there to the foot, as close as it was, dropping nothing", o1.first === "Go to E 6,371,820 N 2,129,140" && o1.of === "Coordinate" && Math.hypot(g1[0] - 6371820, g1[1] - 2129140) < 1 && Math.abs(g1[5] - 700) < 1 && g1[4] > 89.9 && JSON.stringify(m1) === JSON.stringify(m0), `"${o1.first}" → ${g1[0].toFixed(2)}, ${g1[1].toFixed(2)} from ${g1[5].toFixed(0)} ft`);
      const o2 = await type("39.0057, -122.6627");
      await page.keyboard.press("Enter");
      await still();
      const g2 = await camNow();
      const want = await S(() => Array.from(SBV2.engine.to_plane(-122.6627, 39.0057)));
      const o3 = await type("6471500, 2129300");
      await page.keyboard.press("Enter");
      await still();
      const g3 = await camNow();
      check(mode, "a latitude and longitude go where the projection puts them; a pair off the surveyed ground is said to be, and is not gone to", /^Go to E 6,373,355(\.5)? N 2,128,76[56](\.6)?$/.test(o2.first) && Math.hypot(g2[0] - want[0], g2[1] - want[1]) < 3 && Math.hypot(g2[0] - 6373355.50, g2[1] - 2128765.57) < 3 && o3.first === "Go to E 6,471,500 N 2,129,300" && o3.of === "outside the surveyed ground" && Math.hypot(g3[0] - g2[0], g3[1] - g2[1]) < 0.01, `"${o2.first}" → ${g2[0].toFixed(2)}, ${g2[1].toFixed(2)}; "${o3.first}": ${o3.of}`);
      await S(panel => { if (document.getElementById("layers").hidden !== panel) document.getElementById("layersBtn").click(); }, was.panel);

      // the view as a picture: a PNG of the canvas's own size, the view (its edges gathered finer than a single frame's) and whose it is, in its corner
      const pic = await S(async () => {
        const url = SBV2.views.picture();
        const bytes = Uint8Array.from(atob(url.split(",")[1] ?? ""), c => c.charCodeAt(0));
        const dv = new DataView(bytes.buffer);
        const img = new Image(); img.src = url; await img.decode();
        const c = SBV2.canvas, k = c.width / c.clientWidth;
        const a = document.createElement("canvas"), b = document.createElement("canvas"); a.width = b.width = c.width; a.height = b.height = c.height;
        const ga = a.getContext("2d", { willReadFrequently: true }), gb = b.getContext("2d", { willReadFrequently: true });
        ga.drawImage(img, 0, 0);
        SBV2.engine.set_flow(SBV2.ground.flow()); SBV2.engine.frame(performance.now()); gb.drawImage(c, 0, 0);
        const da = ga.getImageData(0, 0, c.width, c.height).data, db = gb.getImageData(0, 0, c.width, c.height).data;
        // the corner the name is written in: 230 x 30 pointer pixels
        let corner = 0, rest = 0, lit = 0; const seen = new Set();
        for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) {
          const i = (y * c.width + x) * 4, d = Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]);
          if (x > c.width - 230 * k && y > c.height - 30 * k) { if (d > 24) corner++; } else if (d > 24) rest++;
          if ((x & 15) === 0 && (y & 15) === 0) { seen.add((da[i] >> 4) << 8 | (da[i + 1] >> 4) << 4 | da[i + 2] >> 4); if (da[i + 3] === 255) lit++; }
        }
        return { type: url.slice(0, 22), sig: Array.from(bytes.slice(0, 8)).join(), ihdr: String.fromCharCode(...bytes.slice(12, 16)), w: dv.getUint32(16), h: dv.getUint32(20), canvas: [c.width, c.height], corner, rest: +(rest / (c.width * c.height)).toFixed(5), colours: seen.size, opaque: lit === Math.ceil(c.width / 16) * Math.ceil(c.height / 16), mb: +(bytes.length / 1e6).toFixed(2) };
      });
      const [dl] = await Promise.all([page.waitForEvent("download", { timeout: 30000 }).catch(() => null), S(() => { document.getElementById("viewPng").click(); })]);
      const fname = dl?.suggestedFilename() ?? "";
      check(mode, "the view as a picture is a PNG of the canvas's own size: the view as it stands, with whose it is written in its corner; its button saves it as a file named for the day and the place", pic.type === "data:image/png;base64," && pic.sig === "137,80,78,71,13,10,26,10" && pic.ihdr === "IHDR" && pic.w === pic.canvas[0] && pic.h === pic.canvas[1] && pic.colours > 100 && pic.opaque && pic.corner > 150 && pic.rest < 0.01 && /^sbmm_view_\d{4}-\d\d-\d\d_E\d{7}_N\d{7}\.png$/.test(fname), `${pic.w} x ${pic.h}, ${pic.mb} MB, ${pic.colours} colours, ${pic.corner} pixels of name, ${(pic.rest * 100).toFixed(3)} % elsewhere; ${fname}`);

      // a turn about the target: not under reduced motion; else the bearing goes round until any key, and then the view is still
      await put(g2[0], g2[1], 20, 60, 700);
      await page.emulateMedia({ reducedMotion: "reduce" });
      const calm = await S(async () => { document.getElementById("flyRound").click(); await new Promise(r => setTimeout(r, 400)); return { turning: SBV2.views.turning(), said: document.getElementById("toast").hidden ? "" : document.getElementById("toast").textContent, az: SBV2.engine.camera()[3] }; });
      await page.emulateMedia({ reducedMotion: null });
      check(mode, "under reduced motion the view is not turned, and that is said", !calm.turning && /Reduced motion is on: the view is not turned/.test(calm.said) && turnOff(calm.az, 20) < 1e-6, calm.said);
      const t0 = await S(() => { globalThis.__head("start"); document.getElementById("flyRound").click(); return { turning: SBV2.views.turning(), pressed: document.getElementById("flyRound").getAttribute("aria-pressed") }; });
      await page.waitForFunction(() => Math.abs(((SBV2.engine.camera()[3] - 20 + 540) % 360) - 180) > 3, null, { timeout: 120000 }).catch(() => {});
      const t1 = await S(() => ({ turning: SBV2.views.turning(), cam: Array.from(SBV2.engine.camera()), moving: SBV2.stats[10] }));
      await page.keyboard.press("Shift");
      const t2 = await S(async () => { const turning = SBV2.views.turning(); const still = (await SBV2.settled()) || (await SBV2.settled()); const a = SBV2.engine.camera()[3]; await new Promise(r => setTimeout(r, 500)); return { turning, still, drift: Math.abs(SBV2.engine.camera()[3] - a), cam: Array.from(SBV2.engine.camera()), pressed: document.getElementById("flyRound").getAttribute("aria-pressed") }; });
      check(mode, "fly round turns the view about its target, at the tilt it had; any key stops it, and then the view is still", t0.turning && t0.pressed === "true" && t1.turning && turnOff(t1.cam[3], 20) > 3 && Math.hypot(t1.cam[0] - g2[0], t1.cam[1] - g2[1]) < 0.5 && Math.abs(t1.cam[4] - 60) < 0.01 && !t2.turning && t2.still && t2.drift === 0 && t2.pressed === "false" && Math.hypot(t2.cam[0] - g2[0], t2.cam[1] - g2[1]) < 0.5, `turned to ${t1.cam[3].toFixed(1)}° when a key was pressed, at rest on ${t2.cam[3].toFixed(1)}°`);

      // the padlock, on a page of its own (the suite's page is not locked: it could only come back by its password or
      // a reload): the gate goes up at once and the unlock is forgotten; unlocked again as this suite is, the app is back
      let lock = { skipped: true };
      if (mode !== "file") {
        const hash = await S(() => JSON.parse(localStorage.getItem("sbmm.gate.v1")).h);
        const lp = await page.context().browser().newPage({ viewport: { width: 1440, height: 900 } });
        await lp.addInitScript(h => { try { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, hash);
        await lp.goto(page.url());
        await lp.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
        const open = await lp.evaluate(() => ({ gate: document.getElementById("gate").hidden, locked: SBV2.gate.locked, by: document.getElementById("lockBtn")?.previousElementSibling?.id, limit: SBV2.lock.limit(), shown: document.querySelector("#keys .lock select")?.value, choices: [...document.querySelectorAll("#keys .lock option")].map(o => o.value).join() }));
        await lp.click("#keysBtn");
        await lp.selectOption("#keys .lock select", "15");
        const lim = await lp.evaluate(() => ({ kept: localStorage.getItem("sbmm.gate.idle"), limit: SBV2.lock.limit() }));
        await lp.click("#lockBtn");
        await lp.waitForTimeout(400);
        const cam = await lp.evaluate(() => Array.from(SBV2.engine.camera()));
        await lp.keyboard.press("2");
        await lp.mouse.wheel(0, -400);
        await lp.waitForTimeout(300);
        const shut = await lp.evaluate(() => ({ up: !document.getElementById("gate").hidden, locked: SBV2.gate.locked, record: localStorage.getItem("sbmm.gate.v1"), cam: Array.from(SBV2.engine.camera()) }));
        await lp.reload();
        await lp.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
        const again = await lp.evaluate(() => ({ gate: document.getElementById("gate").hidden, locked: SBV2.gate.locked }));
        await lp.close();
        lock = { open, lim, shut: { ...shut, cam: shut.cam.every((v, i) => i === 2 || Math.abs(v - cam[i]) < 1e-9) }, again };
      }
      check(mode, "the padlock by the \"?\" puts the gate up at once, forgets the unlock, and the view behind it hears nothing; unlocked again the app is back. The idle limit is chosen in the \"?\" panel", lock.skipped || (lock.open.gate && !lock.open.locked && lock.open.by === "keysBtn" && lock.open.limit === 0 && lock.open.shown === "0" && lock.open.choices === "5,15,30,60,0" && lock.lim.kept === "15" && lock.lim.limit === 15 && lock.shut.up && lock.shut.locked && lock.shut.record === null && lock.shut.cam && lock.again.gate && !lock.again.locked), JSON.stringify(lock));

      // as it was: the view, the panels, and what the browser keeps (a view kept by this block is not left for a later reload)
      await S(c => { SBV2.engine.fly(c[0], c[1], c[3], c[4], c[5], 0); SBV2.kick(); }, was.cam);
      await still();
      await page.waitForTimeout(1300);
      const end = await S(w => {
        for (const [k, v] of [["sbv2.view.v1", w.kept], ["sbv2.views.v1", w.views]]) { if (v === null) localStorage.removeItem(k); else localStorage.setItem(k, v); }
        const c = Array.from(SBV2.engine.camera());
        return { cam: c, off: Math.hypot(c[0] - w.cam[0], c[1] - w.cam[1]), kept: localStorage.getItem("sbv2.view.v1") === w.kept, views: localStorage.getItem("sbv2.views.v1") === w.views, panel: document.getElementById("layers").hidden === w.panel, found: !SBV2.palette.shown(), turning: SBV2.views.turning(), made: JSON.parse(SBV2.engine.work()).length === w.made };
      }, was);
      check(mode, "after all of it the view, the panels and what the browser keeps are as they were", end.off < 0.5 && turnOff(end.cam[3], was.cam[3]) < 0.01 && Math.abs(end.cam[4] - was.cam[4]) < 0.01 && Math.abs(end.cam[5] - was.cam[5]) < 0.5 && end.kept && end.views && end.panel && end.found && !end.turning && end.made, JSON.stringify({ ...end, cam: undefined }));
    }

    // ---- on foot, and on a tour: down to eye level where the pointer is and back; the keys walk, a drag looks, up at the
    // sky as well; water and the survey's end stop a foot; a card's own way down; a tour played, held, stepped and
    // scrubbed, one made of saved views that goes with the session; and a tour saved as a video a browser plays
    {
      const turnOff = (a, b) => Math.abs(((a - b + 540) % 360) - 180);
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), store: ["sbv2.view.v1", "sbv2.views.v1", "sbv2.tours.v1"].map(k => [k, localStorage.getItem(k)]) }));
      const rest = async () => (await S(() => SBV2.settled(60000))) || (await S(() => SBV2.settled(60000)));
      const foot = () => S(() => { const w = Array.from(SBV2.engine.walk()), c = SBV2.engine.camera(), r = Math.PI / 180; return { mode: w[0] ?? 0, ground: w[1], az: w[2], down: w[3], speed: w[4], pace: w[5], up: w[6], bar: w[7], x: w[8], y: w[9], eye: c[2] + 250 * Math.sin(c[4] * r), el: c[4], line: SBV2.walk.state().line, said: document.querySelector("#walk em").textContent }; });
      const land = () => page.waitForFunction(() => SBV2.engine.walk()[0] === 2, null, { timeout: 300000 });
      const over = (x, y, az, el, r) => S(([x, y, az, el, r]) => { SBV2.engine.fly(x, y, az, el, r, 0); SBV2.kick(); }, [x, y, az, el, r]);
      await over(6371560, 2128980, 30, 40, 900);
      await rest();
      const from = await S(() => Array.from(SBV2.engine.camera()));

      // down where the pointer is, by the key
      await page.mouse.move(700, 470);
      const spot = await S(() => { const r = SBV2.canvas.getBoundingClientRect(); return Array.from(SBV2.engine.pick(700 - r.left, 470 - r.top)); });
      await page.keyboard.press("v");
      await land();
      await rest();
      const down = await foot();
      const chrome = await S(() => ({ pressed: document.getElementById("walkBtn").getAttribute("aria-pressed"), line: !document.getElementById("walk").hidden, scale: getComputedStyle(document.getElementById("scale")).display }));
      check(mode, "V stands one on the ground under the pointer: the eye 5.6 ft over it, looking the way the view did, and a line says the ground, the bearing and the pace", Math.hypot(down.x - spot[0], down.y - spot[1]) < 1 && Math.abs(down.eye - down.ground - 5.6) < 0.4 && turnOff(down.az, 30) < 0.01 && chrome.pressed === "true" && chrome.line && chrome.scale === "none" && /^1,\d{3}\.\d ftNE 30°pace 9\.0 ft\/s$/.test(down.line), `"${down.line}"; ${(down.eye - down.ground).toFixed(2)} ft up`);

      // the keys walk, and when they are let go the view comes to rest and draws nothing
      await page.keyboard.down("w");
      await page.waitForFunction(([x, y]) => { const w = SBV2.engine.walk(); return Math.hypot(w[8] - x, w[9] - y) > 9; }, [down.x, down.y], { timeout: 300000 });
      const going = await foot();
      await page.keyboard.up("w");
      await rest();
      const there = await foot(), f0 = await S(() => SBV2.frames);
      await page.waitForTimeout(600);
      const f1 = await S(() => SBV2.frames);
      const along = Math.atan2(there.x - down.x, there.y - down.y) * 180 / Math.PI;
      check(mode, "W walks the way one looks, the eye kept over the ground; let go, the view is at rest and draws nothing", going.speed > 1 && turnOff(along, 30) < 12 && Math.abs(there.eye - there.ground - 5.6) < 0.5 && there.speed === 0 && f1 === f0, `${Math.hypot(there.x - down.x, there.y - down.y).toFixed(1)} ft on a bearing of ${along.toFixed(0)}°, then ${f1 - f0} frames`);

      // a drag looks: down the glass, up at the sky
      await page.mouse.move(700, 130);
      await page.mouse.down();
      for (let k = 1; k <= 6; k++) await page.mouse.move(700 + 20 * k, 130 + 75 * k);
      await page.waitForTimeout(200);
      await page.mouse.up();
      await rest();
      const up = await S(() => ({ el: SBV2.engine.camera()[4], sky: SBV2.engine.pick(720, 200).length }));
      const same = await foot();
      check(mode, "a drag looks round from where one stands, up at the sky too", up.el < -20 && up.sky === 0 && turnOff(same.az, there.az) > 3 && Math.hypot(same.x - there.x, same.y - there.y) < 0.01 && Math.abs(same.eye - there.eye) < 0.05, `${(-up.el).toFixed(0)}° up, bearing ${there.az.toFixed(0)}° to ${same.az.toFixed(0)}°`);

      // the wheel is the pace, and nothing else
      await page.mouse.move(600, 350);
      await page.mouse.wheel(0, -300);
      await page.waitForFunction(() => SBV2.engine.walk()[5] > 9.5, null, { timeout: 60000 }).catch(() => {});
      await rest();
      const quick = await foot();
      check(mode, "on foot the wheel is the pace", quick.pace > 10 && Math.hypot(quick.x - same.x, quick.y - same.y) < 0.01, `${same.pace.toFixed(0)} to ${quick.pace.toFixed(1)} ft/s`);

      // Esc: back to the view it was gone from
      await page.keyboard.press("Escape");
      await page.waitForFunction(() => !SBV2.engine.walk().length, null, { timeout: 300000 });
      await rest();
      const back = await S(() => ({ cam: Array.from(SBV2.engine.camera()), kept: localStorage.getItem("sbv2.view.v1"), line: document.getElementById("walk").hidden }));
      check(mode, "Esc goes back to the view one came down from", Math.hypot(back.cam[0] - from[0], back.cam[1] - from[1]) < 0.5 && Math.abs(back.cam[4] - from[4]) < 0.05 && Math.abs(back.cam[5] - from[5]) < 0.5 && turnOff(back.cam[3], from[3]) < 0.05 && back.line, back.cam.slice(3, 6).map(v => v.toFixed(1)).join("/"));

      // the middle of the impoundment is no place to stand: one is put on its shore; and walking back at it one stops at its edge, which is said
      await S(() => { SBV2.engine.walk_start(6372794, 2127831, 0, 3, 0); SBV2.kick(); });
      await land();
      await rest();
      const shore = await foot();
      await S(([x, y]) => { SBV2.engine.walk_start(x, y, Math.atan2(6372794 - x, 2127831 - y) * 180 / Math.PI, 3, 0); SBV2.kick(); }, [shore.x, shore.y]);
      await land();
      await rest();
      await page.keyboard.down("Shift");
      await page.keyboard.down("w");
      await page.waitForFunction(() => SBV2.engine.walk()[7] === 1, null, { timeout: 300000 }).catch(() => {});
      await page.waitForTimeout(1500);
      const edge = await foot();
      await page.keyboard.up("w");
      await page.keyboard.up("Shift");
      await rest();
      const kept = await foot();
      check(mode, "one is not stood in the water but on its shore, still water stops a foot at its edge, and the line says so", edge.bar === 1 && edge.said === "the water\u2019s edge" && Math.hypot(shore.x - 6372794, shore.y - 2127831) > 150 && kept.ground > 1336.4 && kept.ground < 1336.58 + 4 && kept.said === "", `${Math.hypot(shore.x - 6372794, shore.y - 2127831).toFixed(0)} ft from its middle, then ${Math.hypot(shore.x - kept.x, shore.y - kept.y).toFixed(0)} ft on, ground ${kept.ground.toFixed(1)} ft; "${edge.said}"`);

      // a card: what is under the pointer still opens one on foot, Esc closes it first, and its own way down goes beside its thing
      await over(6371560, 2128980, 30, 60, 700);
      await rest();
      const tap = await S(() => { const c = document.getElementById("card"); document.dispatchEvent(new CustomEvent("sbv2:press", { detail: { x: 720, y: 450 } })); const g = SBV2.engine.pick(720, 450); return { shown: !c.hidden, stand: [...c.querySelectorAll("button")].filter(b => b.textContent === "Stand here").length, at: [g[0], g[1]] }; });
      await S(() => [...document.querySelectorAll("#card button")].find(b => b.textContent === "Stand here").click());
      await land();
      await rest();
      const beside = await foot();
      const open1 = await S(() => !document.getElementById("card").hidden);
      await page.keyboard.press("Escape");
      const open2 = await S(() => ({ card: !document.getElementById("card").hidden, on: SBV2.walk.on() }));
      check(mode, "a card has a way down to what it is about; Esc closes the card first, and one is still standing there", tap.shown && tap.stand === 1 && Math.hypot(beside.x - tap.at[0], beside.y - tap.at[1]) < 500 && open1 && !open2.card && open2.on, `${Math.hypot(beside.x - tap.at[0], beside.y - tap.at[1]).toFixed(0)} ft from it`);

      // a view saved on foot is one, and a link to it says so
      await S(() => { SBV2.views.save("Suite foot"); });
      const saved = await S(() => { const v = SBV2.views.list().find(v => v.name === "Suite foot"), w = SBV2.engine.walk(); return { stand: v?.stand, off: v ? Math.hypot(v.x - w[8], v.y - w[9]) : NaN }; });
      await page.emulateMedia({ reducedMotion: "reduce" });
      await S(() => { SBV2.walk.stop(); });
      await rest();
      const gone = await S(() => SBV2.walk.on());
      await S(() => { SBV2.views.go("Suite foot"); });
      const jump = await S(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(SBV2.engine.walk()[0])))));
      await S(() => { SBV2.walk.stop(); });
      await rest();
      await page.emulateMedia({ reducedMotion: null });
      check(mode, "a place stood on is kept as a view and gone back to; under reduced motion one is there at once", saved.stand === true && saved.off < 0.05 && !gone && jump === 2, `${saved.off} ft off`);

      // ---- a tour
      await S(() => { SBV2.engine.fly(6371900, 2128300, 0, 50, 2500, 0); SBV2.views.tours.play("The site in a minute"); });
      await page.waitForFunction(() => (SBV2.views.tours.state()?.t ?? 0) > 0.2, null, { timeout: 300000 });
      const t1 = await S(() => ({ ...SBV2.views.tours.state(), bar: !document.getElementById("tour").hidden, ticks: document.querySelectorAll("#tour .ticks b").length }));
      check(mode, "a tour plays: the site in a minute, a view marked on its line for each place, what is said over the first", t1.running && t1.bar && t1.ticks === 7 && t1.seconds > 50 && t1.seconds < 80 && t1.said === "Sulphur Bank Mercury Mine · Operable Unit 1 · lidar survey of January 2024", `${t1.seconds.toFixed(0)} s; "${t1.said}"`);
      await page.keyboard.press("Space");
      await rest();
      const held = await S(() => ({ ...SBV2.views.tours.state(), f: SBV2.frames }));
      await page.waitForTimeout(500);
      const held2 = await S(() => ({ ...SBV2.views.tours.state(), f: SBV2.frames }));
      await page.keyboard.press("ArrowRight");
      await page.waitForFunction(() => SBV2.views.tours.state().stop === 1, null, { timeout: 300000 });
      await rest();
      const second = await S(() => ({ ...SBV2.views.tours.state(), cam: Array.from(SBV2.engine.camera()) }));
      check(mode, "Space holds it, and then nothing is drawn; the arrow goes to the next place, exactly", !held.running && held2.t === held.t && held2.f === held.f && !second.running && Math.hypot(second.cam[0] - 6372760, second.cam[1] - 2127840) < 0.5 && Math.abs(second.cam[4] - 24) < 0.01 && second.said === "Herman Impoundment · Water at 1,336.45 ft, surveyed August 2026", `held at ${held.t.toFixed(1)} s, ${held2.f - held.f} frames; "${second.said}"`);
      // the hand takes it, and the tour waits
      await page.mouse.move(760, 420); await page.mouse.down(); await page.mouse.move(700, 380, { steps: 4 }); await page.waitForTimeout(150); await page.mouse.up();
      await rest();
      const hand = await S(() => ({ ...SBV2.views.tours.state(), cam: Array.from(SBV2.engine.camera()) }));
      const scrubbed = await S(() => { const q = document.querySelector("#tour .track input"); q.value = "0"; q.dispatchEvent(new Event("input", { bubbles: true })); return { ...SBV2.views.tours.state(), el: SBV2.engine.camera()[4] }; });
      await page.keyboard.press("Escape");
      const left = await S(() => ({ active: SBV2.views.tours.active(), bar: document.getElementById("tour").hidden }));
      check(mode, "a hand on the view has it, and the tour waits where it was; its line goes to any moment of it, and Esc leaves it", hand.away && hand.said === "" && Math.hypot(hand.cam[0] - second.cam[0], hand.cam[1] - second.cam[1]) > 5 && scrubbed.t === 0 && !scrubbed.away && scrubbed.el > 89.9 && !left.active && left.bar, `at ${hand.t.toFixed(1)} s`);

      // one of one's own, from the panel: made of the saved views, changed there, and in the session
      await over(6371600, 2129090, 20, 35, 500);
      await S(() => { SBV2.views.save("Suite pile"); globalThis.__head("start"); document.querySelector("#views .tours .new").click(); });
      const made = await S(() => {
        const q = document.querySelectorAll("#views .edit .stop");
        const cap = q[1].querySelector(":scope > input"); cap.value = "Pile 1"; cap.dispatchEvent(new Event("change"));
        document.querySelector('#views .edit .stop .x[aria-label="Later: view 1"]').click();
        return { stops: q.length, tours: JSON.parse(localStorage.getItem("sbv2.tours.v1")), session: JSON.parse(SBV2.tools.session()) };
      });
      const names = await S(() => JSON.parse(localStorage.getItem("sbv2.tours.v1"))[0].stops.map(s => `${s.name}|${s.says ?? ""}`));
      const again = await S(() => {
        const text = SBV2.tools.session(), n = SBV2.tools.made().length;
        localStorage.removeItem("sbv2.tours.v1"); localStorage.removeItem("sbv2.views.v1");
        const ok = SBV2.tools.open(text, "suite.sbmm2.json");
        const said = document.getElementById("toast").textContent;
        // (what is made here was in the file too, and opening it added it again: one edit, taken back)
        if (SBV2.tools.made().length > n) { SBV2.engine.work_undo(); SBV2.tools.touched(); }
        return { ok, said, left: SBV2.tools.made().length - n, tours: SBV2.views.tours.list().filter(t => t.own).map(t => t.name), views: SBV2.views.list().length, features: "features" in JSON.parse(text) };
      });
      check(mode, "a tour of one's own is made of the saved views in the Views panel, captioned and put in order there, and goes with the session file and comes back out of it", made.stops === 2 && made.tours[0].name === "Tour" && names.join() === "Suite pile|Pile 1,Suite foot|" && again.ok && /1 tour/.test(again.said) && /2 saved views/.test(again.said) && again.tours.join() === "Tour" && again.views === 2 && again.features && again.left === 0, `${names.join(" → ")}; "${again.said}"`);

      // ---- a video: made at its own pace, signed, and one that a browser plays
      await S(() => { SBV2.views.tours.play("Tour"); });
      const film = await S(async () => {
        const page0 = SBV2.canvas.width / SBV2.canvas.clientWidth;
        const r = await SBV2.views.tours.record({ size: "640x360", seconds: 0.5, keep: false });
        if (!r) return { why: document.getElementById("toast").textContent };
        const v = document.createElement("video");
        v.muted = true; v.src = URL.createObjectURL(r.blob);
        await new Promise((y, n) => { v.onloadeddata = y; v.onerror = () => n(new Error("the video does not open")); });
        v.currentTime = 0.3;
        await new Promise(y => { v.onseeked = y; });
        const c = document.createElement("canvas"); c.width = v.videoWidth; c.height = v.videoHeight;
        const g = c.getContext("2d", { willReadFrequently: true });
        // (a frame that has been sought is on the glass a moment after it is said to be)
        for (let k = 0; k < 40; k++) { g.drawImage(v, 0, 0); const q = g.getImageData(c.width / 2, c.height / 2, 60, 60).data; if (q.some((b, i) => i % 4 < 3 && b > 8)) break; await new Promise(r => setTimeout(r, 100)); }
        const bright = (x, y, w, h) => { const d = g.getImageData(x, y, w, h).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 190 && d[i + 1] > 190 && d[i + 2] > 190) n++; return n; };
        const d = g.getImageData(0, 0, c.width, c.height).data; const seen = new Set(); for (let i = 0; i < d.length; i += 4 * 97) seen.add((d[i] >> 4) << 8 | (d[i + 1] >> 4) << 4 | d[i + 2] >> 4);
        return { w: v.videoWidth, h: v.videoHeight, s: v.duration, kind: r.kind, how: r.how, name: r.name, kb: Math.round(r.blob.size / 1e3), mark: bright(c.width - 100, c.height - 13, 96, 10), colours: seen.size, page: [SBV2.canvas.width, SBV2.canvas.height, SBV2.canvas.clientWidth, page0], pane: document.getElementById("filming").hidden };
      });
      check(mode, "a tour is saved as a video at the size asked for, whatever the machine's pace: it opens and plays, whose it is is in its corner, and the view is the page's again", film.w === 640 && film.h === 360 && Math.abs(film.s - 0.5) < 0.05 && film.mark > 12 && film.colours > 60 && /^sbmm_tour_tour_\d{4}-\d\d-\d\d\.(mp4|webm)$/.test(film.name) && Math.abs(film.page[0] / film.page[2] - film.page[3]) < 0.02 && film.pane, JSON.stringify(film));
      // where a browser only records what a canvas shows as it happens, it is recorded as it happens
      const live = await S(async () => {
        // (over before the machine has drawn its second picture, it has a picture in it all the same)
        const brief = await SBV2.views.tours.record({ size: "640x360", seconds: 0.01, keep: false, realtime: true });
        const r = await SBV2.views.tours.record({ size: "640x360", seconds: 1, keep: false, realtime: true });
        if (!r) return { why: document.getElementById("toast").textContent };
        const v = document.createElement("video");
        v.muted = true; v.src = URL.createObjectURL(r.blob);
        const ok = await new Promise(y => { v.onloadeddata = () => y(true); v.onerror = () => y(false); });
        return { ok, w: v.videoWidth, h: v.videoHeight, how: r.how, kind: r.kind, kb: Math.round(r.blob.size / 1e3), brief: brief?.blob.size ?? 0 };
      });
      check(mode, "without an encoder to hand it is recorded as it happens, and that opens too", live.ok && live.w === 640 && live.h === 360 && live.how === "as it happened" && live.brief > 500, JSON.stringify(live));
      const off = await S(async () => { const p = SBV2.views.tours.record({ size: "640x360", keep: false }); await new Promise(r => setTimeout(r, 1500)); const shown = !document.getElementById("filming").hidden, line = document.querySelector("#filming span").textContent; document.querySelector("#filming button").click(); const r = await p; return { r, shown, line, said: document.getElementById("toast").textContent, t: SBV2.views.tours.active() }; });
      check(mode, "how far a film has got is said, and Cancel saves nothing", off.r === null && off.shown && /^\d+ of \d+ s/.test(off.line) && /called off/.test(off.said) && off.t, `"${off.line}"`);

      const end = await S(w => {
        SBV2.views.tours.stop();
        SBV2.engine.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0);
        for (const [k, v] of w.store) { if (v === null) localStorage.removeItem(k); else localStorage.setItem(k, v); }
        document.getElementById("card").hidden = true;
        SBV2.kick();
        return { walk: SBV2.walk.on(), tour: SBV2.views.tours.active(), cls: document.body.className };
      }, was);
      await rest();
      check(mode, "after all of it one is off one's feet and off the tour, and the page is as it was", !end.walk && !end.tour && !/walking|ontour|touring|quiet|filming/.test(end.cls), end.cls || "no class");
    }

    // ---- the holes standing in the ground: a column down each of the 44 borings while their row is on, coloured by
    // the logged contacts. What the ground hides of one is drawn over it, faint, once the view is tilted; where the
    // ground is cut open it stands solid; it is pointed at like anything else and opens its hole's own card, with how
    // far down the hole the pointer is; and a hole a standing section draws on its wall is not drawn twice
    {
      const first = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const rows = () => JSON.parse(E.layers()).layers;
        const row = () => rows().find(l => l.id.startsWith("invest/soil_borings_2025"));
        const cols = () => JSON.parse(E.columns());
        const was = { cam: Array.from(E.camera()), rows: rows().filter(l => l.columns !== null).map(l => [l.id, l.on, l.opacity]), cut: JSON.parse(E.cut()).cut, card: document.getElementById("card").hidden, made: SBV2.tools.made().length };
        globalThis.__colWas = was;
        // the borings' row alone: any other row whose holes stand is put off for the count
        for (const [id] of was.rows) E.set_layer(id, false, 1);
        SBV2.kick(); await SBV2.settled(60000);
        const off = cols();
        E.set_layer(row().id, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !(row().loaded && cols().arrived); k++) await wait(50);
        // straight down a hole is a dot under its own symbol: nothing is drawn over the ground
        E.fly(NaN, NaN, NaN, 90, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        const plan = cols();
        // SB-9, from the south, looking down at forty degrees
        const names = JSON.parse(E.feature_names(row().id)), xy = E.feature_points(row().id), i = names.indexOf("SB-9");
        const [x, y] = [xy[i * 2], xy[i * 2 + 1]];
        E.fly(x, y, 0, 40, 240, 0); SBV2.kick(); await SBV2.settled(60000);
        const z = E.ground_at(x, y);
        const px = d => { const s = E.screen_of(x, y, z - d); const c = document.createElement("canvas"); c.width = c.height = 1; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, s[0] * SBV2.canvas.width / SBV2.canvas.clientWidth, s[1] * SBV2.canvas.height / SBV2.canvas.clientHeight, 1, 1, 0, 0, 1, 1); return Array.from(g.getImageData(0, 0, 1, 1).data).slice(0, 3); };
        globalThis.__colAt = { x, y, z, px, row: row().id };
        const tilted = cols();
        // forty feet down SB-9 the ground is in front of its column: it is drawn over the ground, faint
        const ghost = px(40);
        E.set_layer(row().id, false, 1);
        const bare = px(40), none = cols();
        E.set_layer(row().id, true, 1);
        // at rest, with the ghost on the view, nothing is drawn
        SBV2.kick(); await SBV2.settled(60000);
        const f0 = SBV2.frames; await wait(700); const rest = SBV2.frames - f0;
        // what a frame costs with the row on and with it off: the same view drawn and read back (which waits for it), turn about
        let faces = 0;
        const c1 = document.createElement("canvas"); c1.width = c1.height = 1; const g1 = c1.getContext("2d", { willReadFrequently: true });
        const drawn = on => { E.set_layer(row().id, on, 1); E.set_sun(180, 33); const t0 = performance.now(); const st = E.frame(t0); g1.drawImage(SBV2.canvas, 0, 0, 1, 1, 0, 0, 1, 1); g1.getImageData(0, 0, 1, 1); if (on) faces = st[19]; return performance.now() - t0; };
        const took = { true: [], false: [] };
        for (let k = 0; k < 10; k++) took[k % 2 === 0].push(drawn(k % 2 === 0));
        const mid = a => +a.sort((p, q) => p - q)[a.length >> 1].toFixed(1);
        const withThem = mid(took.true), without = mid(took.false);
        E.set_layer(row().id, true, 1); SBV2.kick(); await SBV2.settled(60000);
        const s = E.screen_of(x, y, z - 40);
        return { off, plan, rowCount: row().columns, tilted, none, ghost, bare, rest, cost: [withThem, without], tris: faces, at: [s[0], s[1]], cam: Array.from(E.camera()) };
      });
      const box = await S(() => { const r = SBV2.canvas.getBoundingClientRect(); return [r.left, r.top]; });
      const card = () => S(() => { const c = document.getElementById("card"); return { open: !c.hidden, name: c.querySelector("header b")?.textContent ?? "", at: c.querySelector("dd.downhole")?.previousElementSibling?.textContent ?? "", what: c.querySelector("dd.downhole")?.textContent ?? "", log: !!c.querySelector(".blog .log svg"), marked: Array.from(SBV2.engine.marked()) }; });
      // a pointer on the ghost names the hole, and a click opens the hole's own card: its log, and "at 40 ft"
      await page.mouse.move(box[0] + first.at[0], box[1] + first.at[1]);
      await S(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));   // (what is pointed at is named with the next frame drawn, which on a slow machine is seconds off)
      const named = await S(() => SBV2.canvas.classList.contains("over"));
      await page.mouse.click(box[0] + first.at[0], box[1] + first.at[1]);
      for (let k = 0; k < 100 && !(await card()).log; k++) await page.waitForTimeout(100);
      const onGhost = await card();
      // the ground cut open round the hole, fifty feet down: the column stands in the cut, solid; and below the cut's
      // floor it goes on, drawn over the floor
      const cut = await S(async () => {
        const E = SBV2.engine, { x, y, px, row } = globalThis.__colAt;
        document.getElementById("card").hidden = true;
        E.set_cut(x - 70, y - 110, x + 70, y + 50, false, 50); SBV2.kick(); await SBV2.settled(60000);
        const solid = px(30), under = px(70);
        E.set_layer(row, false, 1);
        const pit = px(30), floor = px(70);
        E.set_layer(row, true, 1); SBV2.kick(); await SBV2.settled(60000);
        const s = E.screen_of(x, y, globalThis.__colAt.z - 70);
        return { solid, under, pit, floor, at: [s[0], s[1]], cols: JSON.parse(E.columns()) };
      });
      await page.mouse.click(box[0] + cut.at[0], box[1] + cut.at[1]);
      for (let k = 0; k < 100 && !(await card()).log; k++) await page.waitForTimeout(100);
      const inCut = await card();
      // a section standing through SB-9, SB-10 and SB-11 draws those three on its wall: their columns are not drawn
      // while it stands, and are again when it lies down
      const stood = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms)), was = globalThis.__colWas, cols = () => JSON.parse(E.columns());
        document.getElementById("card").hidden = true;
        E.clear_cut();
        const id = SBV2.tools.fenceThrough("SB-9 SB-10 SB-11");
        await SBV2.section.open(id);
        for (let k = 0; k < 300 && !SBV2.section.said(); k++) await wait(100);
        await SBV2.settled(60000);
        const lying = cols();
        const btn = document.querySelector("#section .stand");
        btn.click();
        for (let k = 0; k < 100 && !SBV2.section.standing(); k++) await wait(50);
        await SBV2.settled(60000);
        const up = cols();
        btn.click();
        await wait(200); await SBV2.settled(60000);
        const down = cols(), late = E.set_strip_holes(new Float64Array([globalThis.__colAt.x, globalThis.__colAt.y]));
        SBV2.section.close();
        for (let k = 0; k < 3 && SBV2.tools.made().length > was.made; k++) E.work_undo();
        SBV2.tools.touched();
        // as it was found: the rows, the ground whole (or cut as it was), the card, the view
        for (const [id, on, opacity] of was.rows) E.set_layer(id, on, opacity);
        if (was.cut) E.set_cut(was.cut.rect[0], was.cut.rect[1], was.cut.rect[2], was.cut.rect[3], was.cut.level, was.cut.value);
        document.getElementById("card").hidden = was.card;
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        delete globalThis.__colAt; delete globalThis.__colWas;
        return { lying, up, down, late, left: SBV2.tools.made().length - was.made, rows: JSON.parse(E.layers()).layers.filter(l => l.columns !== null).map(l => [l.id, l.on, l.opacity]), was: was.rows, cut: JSON.stringify(JSON.parse(E.cut()).cut) === JSON.stringify(was.cut) };
      });
      const far = (a, b) => Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]) + Math.abs(a[2] - b[2]);
      const green = p => p[1] > p[0] + 12 && p[1] > p[2] + 12;
      check(mode, "a column stands down each of the 44 borings while their row is on, and none when it is off", first.off.drawn === 0 && first.off.prisms === 0 && first.rowCount === 44 && first.plan.drawn === 44 && first.plan.prisms > 88 && first.plan.layers[Object.keys(first.plan.layers).find(k => /soil_borings_2025/.test(k))] === 44 && first.none.drawn === 0, `${first.plan.drawn} holes in ${first.plan.prisms} prisms of ${first.plan.holes} in the pack; off ${first.off.drawn}`);
      check(mode, "what the ground hides of a column is drawn over it, faint, once the view is tilted — and not straight down", first.plan.ghost === false && first.tilted.ghost === true && far(first.ghost, first.bare) > 30 && first.ghost[1] - first.bare[1] > first.ghost[0] - first.bare[0], `40 ft down SB-9: ${first.ghost} over ${first.bare}`);
      check(mode, "a pointer on a column names its hole, and a click opens the hole's own card with how far down the pointer is", named && onGhost.open && onGhost.name === "SB-9" && onGhost.log && /^At (39|40|41)\.\d ft$/.test(onGhost.at) && onGhost.what === "native soil" && onGhost.marked.some(n => n > 0), JSON.stringify(onGhost));
      check(mode, "where the ground is cut open the column stands in the cut, solid, in its class's colour; below the cut's floor it is drawn over the floor", green(cut.solid) && far(cut.solid, cut.pit) > 60 && far(cut.under, cut.floor) > 20 && inCut.open && inCut.name === "SB-9" && /^At (69|70|71)\.\d ft$/.test(inCut.at) && inCut.what === "bedrock" && cut.cols.drawn === 44, `30 ft down, in the cut: ${cut.solid} for ${cut.pit}; 70 ft down, under its floor: ${cut.under} over ${cut.floor}; ${inCut.at} ${inCut.what}`);
      check(mode, "a hole a standing section draws on its wall is not drawn twice: its column is away while the section stands", stood.lying.drawn === 44 && stood.lying.away === 0 && stood.up.away === 3 && stood.up.drawn === 41 && stood.down.drawn === 44 && stood.down.away === 0 && stood.late === false, JSON.stringify({ lying: stood.lying.drawn, up: [stood.up.drawn, stood.up.away], down: [stood.down.drawn, stood.down.away] }));
      check(mode, "with the columns on the view, at rest, no frame is drawn; and the page is left as it was found", first.rest === 0 && stood.left === 0 && JSON.stringify(stood.rows) === JSON.stringify(stood.was) && stood.cut === true, `${first.rest} frames in 0.7 s; a frame ${first.cost[0]} ms with the row on (${first.tris} triangles of columns), ${first.cost[1]} ms with it off`);
    }

    // ---- what is in the ground, by the laboratory: the holes' columns as mercury by depth, on a scale about its cleanup
    // level; the ground seen through; the result under the pointer and on the card, the source's own; a hole and a metal
    // asked for in the search box; every sample as a table; and the bottom of the waste as a surface under the ground,
    // read where the pointer meets it, with an area's volume taken against it
    {
      const SOIL = JSON.parse(fs.readFileSync(path.join(HERE, "../../../data/pdi/soil_metals.json"), "utf8")), hg = SOIL.symbols.indexOf("Hg");
      const found = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms)), rows = () => JSON.parse(E.layers()).layers;
        globalThis.__was = { cam: Array.from(E.camera()), rows: rows().map(l => [l.id, l.on, l.opacity]), panel: document.getElementById("layers").hidden, card: document.getElementById("card").hidden, set: SBV2.underground.setting() };
        for (const l of rows()) if (l.on && l.group !== "base") E.set_layer(l.id, false, 1);
        globalThis.__head("borings");
        SBV2.underground.set({ metal: "", see: false, sunk: true, cut: false, depth: 50 });
        // SB-35, west of the dam, from the south
        const hole = id => { for (const l of rows().filter(l => l.metals && l.columns !== null)) { const i = JSON.parse(E.feature_names(l.id)).indexOf(id); if (i >= 0) { const xy = E.feature_points(l.id); return [xy[i * 2], xy[i * 2 + 1]]; } } return null; };
        const pressed = m => document.querySelector(`#under .pick [data-metal="${m}"]`);
        const logged = { pick: pressed("").getAttribute("aria-checked"), said: JSON.parse(E.underground()) };
        // a metal asked for with no hole on: the holes that have results come on
        pressed("Hg").click();
        for (let k = 0; k < 600 && !(JSON.parse(E.underground()).count && !JSON.parse(E.underground()).waiting && rows().filter(l => l.metals && l.columns !== null).every(l => l.on && l.loaded)); k++) await wait(100);
        await wait(300); await SBV2.settled(60000);
        const on = rows().filter(l => l.metals && l.columns !== null).map(l => l.id);
        const [x, y] = hole("SB-35"), z = E.ground_at(x, y);
        E.fly(x, y, 0, 30, 170, 0); SBV2.kick(); await SBV2.settled(60000);
        const mean = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d", { willReadFrequently: true }); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); const d = g.getImageData(0, 0, 160, 100).data; let t = 0; for (let i = 0; i < d.length; i += 4) t += d[i] + d[i + 1] + d[i + 2]; return t / (d.length / 4) / 3; };
        const whole = mean();
        document.querySelector("#under .open input[type=checkbox]").click(); await SBV2.settled(60000);
        const seen = { mean: mean(), through: JSON.parse(E.underground()).through, trees: SBV2.stats[16] };
        // straight down the ground is whole
        E.fly(NaN, NaN, NaN, 90, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        const plan = JSON.parse(E.underground()).through;
        E.fly(NaN, NaN, NaN, 30, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        const f0 = SBV2.frames; await wait(700);
        const legend = document.querySelector('#legend [data-layer="underground"]');
        const at = d => { const s = E.screen_of(x, y, z - d), r = SBV2.canvas.getBoundingClientRect(); return [s[0] + r.left, s[1] + r.top]; };
        return { logged, on, u: JSON.parse(E.underground()), whole, seen, plan, rest: SBV2.frames - f0, legend: legend?.textContent ?? "", panel: document.querySelector("#under .count").textContent, rod: document.querySelector("#under .rod")?.textContent, at: [4, 12, 22, 29].map(d => [d, ...at(d)]) };
      });
      // the count, again from the source
      const T = [...Object.values(SOIL.pdi), ...Object.values(SOIL.ea), ...Object.values(SOIL.epa)];
      const again = { holes: 0, holes_over: 0, samples: 0, over: 0, under_limit: 0, limit_over: 0 };
      for (const h of T) { let any = false, hot = false; for (const s of h) { const w = s[4].split(" ")[hg]; if (w === "-") continue; const v = parseFloat(w), nd = w.includes("U"); any = true; again.samples++; if (nd) { again.under_limit++; again.limit_over += v > 204; } else { again.over += v > 204; hot ||= v > 204; } } again.holes += any; again.holes_over += hot; }
      check(mode, "a metal asked for shows down every hole that has results, and what is over its cleanup level is counted as the source has it", found.logged.pick === "true" && found.logged.said.metal === null && found.on.length === 5 && Object.keys(again).every(k => again[k] === found.u.count[k]) && found.u.scale.level === 204 && found.panel.startsWith(`${again.over} of ${again.samples.toLocaleString("en-US")} samples over the level, in ${again.holes_over} of ${again.holes} holes`) && found.rod === "ROD 204" && /Mercury down the holes/.test(found.legend) && /ROD 204/.test(found.legend), `${found.panel}; ${JSON.stringify(again)}`);
      check(mode, "the ground is seen through once the view is tilted, whole straight down, and at rest no frame is drawn", found.seen.through > 0.95 && found.plan === 0 && found.seen.trees === 0 && found.seen.mean < found.whole * 0.85 && found.rest === 0, `mean ${found.whole.toFixed(0)} then ${found.seen.mean.toFixed(0)}; through ${found.seen.through}, in plan ${found.plan}; ${found.rest} frames in 0.7 s`);
      // each result pointed at down SB-35 is the source's
      const reads = [];
      for (const [d, x, y] of found.at) {
        await page.mouse.move(x - 40, y); await page.mouse.move(x, y);
        await S(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));   // (what is pointed at is named with the next frame drawn, which on a slow machine is seconds off)
        reads.push([d, await S(() => document.querySelector("#tip:not([hidden]) span, .tip:not([hidden]) span")?.textContent ?? "")]);
      }
      const word = (hole, d) => { const s = [...SOIL.pdi[hole]].filter(s => s[0] <= d && d < s[1] && s[4].split(" ")[hg] !== "-").sort((a, b) => parseFloat(b[4].split(" ")[hg]) - parseFloat(a[4].split(" ")[hg]))[0]; return s ? [s[4].split(" ")[hg], s[0], s[1]] : null; };
      const wants = found.at.map(([d]) => { const w = word("SB-35", d); return w ? `mercury ${w[0].includes("U") ? "<" : ""}${w[0].replace(/[UJ+-]+$/, "").replace(/\B(?=(\d{3})+$)/g, ",")} mg/kg${w[0].includes("U") ? ", not detected" : parseFloat(w[0]) > 204 ? ", over the ROD level" : ""} · ${w[1]}–${w[2]} ft` : "mercury not sampled here"; });
      const [d0, x0, y0] = found.at[1];
      await page.mouse.click(x0, y0);
      for (let k = 0; k < 100 && !(await S(() => !!document.querySelector("#card:not([hidden]) .lmtab tr.at"))); k++) await page.waitForTimeout(100);
      const card = await S(() => { const c = document.getElementById("card"); return { name: c.querySelector("header b")?.textContent, lab: [...c.querySelectorAll("dt")].find(t => t.textContent === "Laboratory")?.nextElementSibling?.textContent, at: c.querySelector(".lmtab tr.at td.k")?.textContent, rows: c.querySelectorAll(".lmtab")[0]?.querySelectorAll("tr:not(.dup)").length - 1, metals: c.querySelectorAll(".lmtab th[title]").length }; });
      check(mode, "the result under the pointer is the source's, down the hole, and the card has every sample and every metal with that one marked", JSON.stringify(reads.map(r => r[1])) === JSON.stringify(wants) && card.name === "SB-35" && card.lab?.startsWith(wants[1]) && card.at === `${word("SB-35", d0)[1]}–${word("SB-35", d0)[2]}` && card.rows === SOIL.pdi["SB-35"].length && card.metals === 23, `${JSON.stringify(reads)}; ${JSON.stringify(card)}`);
      // "SB-24 arsenic": the hole, with its column showing that metal; and every sample as a table
      const asked = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        document.querySelector("#card .close")?.click();
        SBV2.palette.open("SB-24 arsenic");
        for (let k = 0; k < 100 && !/^SB-24/.test(SBV2.palette.rows()[0] ?? ""); k++) await wait(50);
        const first = SBV2.palette.rows()[0];
        document.querySelector("#palette li")?.click();
        for (let k = 0; k < 100 && document.getElementById("card").hidden; k++) await wait(50);
        const out = { first, card: document.querySelector("#card header b")?.textContent, metal: SBV2.underground.setting().metal };
        SBV2.underground.set({ metal: "Hg" });
        await SBV2.underground.results();
        const t = document.getElementById("table");
        const head = [...t.querySelectorAll("th")].map(h => h.textContent), n = Number(/([\d,]+)/.exec(t.querySelector(".what").textContent)?.[1].replace(",", ""));
        const s = t.querySelector("input"); s.value = "SB-35"; s.dispatchEvent(new Event("input")); await wait(500);
        const rows = [...t.querySelectorAll("tbody tr, .rows tr")].filter(r => r.querySelector("td")).map(r => [...r.querySelectorAll("td")].map(c => c.textContent)).filter(r => r[0] === "SB-35");
        t.querySelector(".close").click();
        return { ...out, head, n, rows, title: t.querySelector("header b").textContent };
      });
      const all = T.flat(), sb = SOIL.pdi["SB-35"].flatMap(s => [s[4], s[5]].filter(Boolean)), col = asked.head.findIndex(h => /^Hg \(/.test(h));
      check(mode, "a hole and a metal typed in the search box go to the hole with its column showing that metal; and every sample is a row of a table, the metal shown first", /^SB-24 · arsenic/.test(asked.first ?? "") && asked.card === "SB-24" && asked.metal === "As" && asked.n === all.length + all.filter(s => s[5]).length && asked.rows.length === sb.length && col === 7 && asked.rows.map(r => r[col].replace(/,/g, "") + r[col + 1]).join() === sb.map(r => r.split(" ")[hg]).map(w => (w.includes("U") ? "<" : "") + w).join(), `${asked.first}; ${asked.title}: ${asked.n} rows, ${asked.rows.length} of SB-35; ${asked.head.slice(0, 9).join(", ")}`);
      // the bottom of the waste
      const body = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms)), B = "invest/waste_bottom", rows = () => JSON.parse(E.layers()).layers;
        for (const l of rows()) if (l.on && l.group !== "base") E.set_layer(l.id, false, 1);
        SBV2.underground.set({ metal: "", see: true, sunk: true });
        const [x, y] = [6371500, 2127450];
        E.set_layer(B, true, 1); E.fly(x, y, 20, 32, 700, 0); SBV2.kick();
        for (let k = 0; k < 600 && !(JSON.parse(E.underground()).surface > 0.9); k++) await wait(100);
        await SBV2.settled(60000);
        const ft = () => JSON.parse(E.values_at(x, y) || "[]").find(v => v.layer === B);
        for (let k = 0; k < 100 && !ft(); k++) await wait(100);
        const here = ft(), z = E.ground_at(x, y), s = E.screen_of(x, y, z - here.value), hit = Array.from(E.under_at(s[0], s[1]));
        const drawn = JSON.parse(E.underground());
        E.fly(NaN, NaN, NaN, 90, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        const plan = JSON.parse(E.underground()).surface;
        // an area of the user's own against it: what is dug to take the waste out
        const a = 150, id = E.work_add("area", new Float64Array([x - a, y - a, x + a, y - a, x + a, y + a, x - a, y + a, x - a, y - a]), "Waste under");
        SBV2.tools.touched();
        let sum = 0, n = 0; for (let i = 0; i < 30; i++) for (let j = 0; j < 30; j++) { const v = JSON.parse(E.values_at(x - a + 5 + i * 10, y - a + 5 + j * 10) || "[]").find(v => v.layer === B); if (v) { sum += v.value; n++; } }
        E.set_layer(B, false, 1); E.set_layer("mywork/features", true, 1); E.fly(x, y, 0, 90, 600, 0); SBV2.kick(); await SBV2.settled(60000);
        const r = SBV2.canvas.getBoundingClientRect();
        return { here, hit, off: hit.length ? Math.hypot(hit[0] - x, hit[1] - y, hit[2] - (z - here.value)) : null, drawn, plan, id, yd: (sum / n) * (2 * a) ** 2 / 27, n, at: [r.left + r.width / 2, r.top + r.height / 2], prov: rows().find(l => l.id === B).provenance };
      });
      await page.mouse.click(body.at[0], body.at[1]);
      await page.waitForFunction(() => [...document.querySelectorAll("#card .acts button")].some(b => b.textContent === "Volume"), null, { timeout: 10000 }).catch(() => {});
      await S(() => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Volume")?.click());
      await page.waitForFunction(() => !!document.querySelector("#card .vol select"), null, { timeout: 60000 }).catch(() => {});
      const dug = await S(async () => {
        const wait = ms => new Promise(r => setTimeout(r, ms)), pick = document.querySelector("#card .vol select");
        const rows = () => Object.fromEntries([...document.querySelectorAll("#card > dl > dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent]));
        const o = [...(pick?.querySelectorAll("option") ?? [])].find(o => o.value === "ea:waste_bottom");
        if (!o) return { none: [...(pick?.querySelectorAll("option") ?? [])].map(o => o.textContent) };
        pick.value = o.value; pick.dispatchEvent(new Event("change"));
        for (let k = 0; k < 600 && !/waste/.test(rows()["Base"] ?? ""); k++) await wait(100);
        return { group: o.parentElement.label, text: o.textContent, rows: rows() };
      });
      const yd = Math.max(0, ...Object.values(dug.rows ?? {}).filter(t => /cu yd/.test(t)).map(t => parseFloat(t.replace(/[^\d.]/g, ""))));
      check(mode, "the bottom of the waste lies under the ground by what is said to lie over it, is read where the pointer meets it, and says how far it is to be trusted", body.here?.value > 1 && body.off < 3 && body.drawn.triangles > 5000 && body.plan === 0 && /111/.test(body.prov) && /leave|left out/i.test(body.prov) && /interpolat/i.test(body.prov), `${body.here?.text ?? body.here?.value} there, met ${body.off?.toFixed(2)} ft off; ${body.prov}`);
      check(mode, "an area's volume is taken against it: what lies over it inside the line, to the grid's own", dug.group === "In the ground" && Math.abs(yd / body.yd - 1) < 0.03, `${JSON.stringify(dug)}; ${body.yd.toFixed(0)} yd³ by ${body.n} readings`);
      const left = await S(async () => {
        const E = SBV2.engine, w = globalThis.__was;
        document.querySelector("#card .close")?.click();
        for (let k = 0; k < 4 && JSON.parse(E.work()).some(f => /^Waste under/.test(f.name)); k++) E.work_undo();
        SBV2.tools.touched();
        SBV2.underground.set(w.set);
        for (const [id, on, o] of w.rows) E.set_layer(id, on, o);
        if (document.getElementById("layers").hidden !== w.panel) document.getElementById("layersBtn").click();
        document.getElementById("card").hidden = w.card;
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        delete globalThis.__was;
        const u = JSON.parse(E.underground());
        return { ok: JSON.stringify(JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity])) === JSON.stringify(w.rows) && u.metal === (w.set.metal || null) && u.surface === 0 && !JSON.parse(E.work()).some(f => /^Waste under/.test(f.name)), u };
      });
      check(mode, "and all of it is as it was found", left.ok, left.ok ? "" : JSON.stringify(left));
    }

    // ---- the water under the site through time: the wells with the water in them, a table through the shallow ones on
    // a round of readings, the date moved by the keyboard and by itself; a well's card with its water, what is in it and
    // what its ions make it; the ground cut open at it; every water on one Piper diagram; and the runoff's own card
    {
      const kept = await S(() => ({ g: localStorage.getItem("sbv2.gwater.v1"), l: localStorage.getItem("sbv2.layers.v2"), cam: Array.from(SBV2.engine.camera()), panel: document.getElementById("layers").hidden, rows: JSON.parse(SBV2.engine.layers()).layers.filter(l => !l.id.startsWith("mywork/")).map(l => [l.id, l.on, l.opacity]) }));
      await S(() => {
        const wait = ms => new Promise(r => setTimeout(r, ms));
        globalThis.__gw = {
          wait, row: id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id.startsWith(id)),
          until: async (f, n = 300) => { for (let k = 0; k < n; k++) { if (f()) return true; await wait(100); } return false; },
          // a layer switched by its own row, as a hand does it
          sw: async (id, on) => { const l = globalThis.__gw.row(id), row = globalThis.__row(l.id); if (l.on !== on) row.querySelector("input").click(); },
          visit: async (of, name, site = name) => { SBV2.palette.open(name); let b; await globalThis.__gw.until(() => (b = [...document.querySelectorAll("#palette li")].find(e => e.querySelector("span").textContent === name && e.querySelector("em").textContent.startsWith(of)))); b?.click(); await globalThis.__gw.until(() => document.getElementById("card").dataset.well === site); },
        };
      });
      const table = await S(async () => {
        const { sw, until, row } = globalThis.__gw, G = SBV2.gwater, E = SBV2.engine;
        const before = JSON.parse(E.groundwater()), barWas = document.getElementById("gwbar").hidden;
        await sw("invest/monitoring_wells", true);
        await sw("invest/water_table", true);
        const ready = await until(() => G.state().ready);
        await G.go(61);
        const gw = await SBV2.stream.json("g/gwater");
        await SBV2.settled(60000);
        const s = G.state(), [a, b] = [s.from, s.to];
        // at each well the table is through, the table under it is that well's own reading (to the lattice's cell)
        const off = [];
        for (const w of gw.wells) { const l = w.levels.filter(l => l[0] >= a && l[0] <= b && l[2] !== null).pop(), v = E.water_at(w.x, w.y); if (l && v.length) off.push([w.id, Math.abs(v[0] - l[2])]); }
        off.sort((p, q) => p[1] - q[1]);
        const mw = gw.wells.find(w => w.id === "MW-13"), v = Array.from(E.water_at(mw.x, mw.y)), said = JSON.parse(E.values_at(mw.x, mw.y)).find(r => r.layer === "invest/water_table");
        const text = { title: document.querySelector("#gwbar p b").textContent, sub: document.querySelector("#gwbar p span").textContent, value: document.querySelector("#gwbar input").getAttribute("aria-valuetext"), row: [...document.querySelectorAll("#layers .gwctl p")].map(p => p.textContent).find(t => /shallow/.test(t)) ?? "" };
        return { before, barWas, ready, s, engine: JSON.parse(E.groundwater()), wells: gw.wells.length, close: off.filter(o => o[1] < 1).length, of: off.length, v, said, text, waiting: row("invest/water_table").on, away: [E.water_at(6376500, 2127000).length, E.water_at(6372350, 2127650).length] };
      });
      check(mode, "the water table is worked out when its row is switched on, from the last round of readings: 52 wells of 74, 62 rounds of 135, and says so", table.barWas && !table.before.table && table.ready && table.s.bar && table.s.rounds === 62 && table.s.of === 135 && table.s.used === 52 && table.s.read === 74 && table.text.title === "29 Sep – 2 Oct 2025" && table.text.sub === "52 of 74 wells read" && /52 of 74 wells, round 62 of 62/.test(table.text.value) && /^29 Sep – 2 Oct 2025 · 52 shallow wells/.test(table.text.row), JSON.stringify(table.text));
      check(mode, "at a well the table is that well's reading; under the pointer it says how far down the water is; past the wells and under open water there is none", table.close >= 48 && table.v.length === 4 && /^water [\d.]+ ft down, at 1,?3\d\d\.\d ft$/.test(table.said?.name ?? "") && table.away.every(n => n === 0) && table.engine.table && table.engine.nodes === 39396, `${table.close} of ${table.of} read within a foot; at MW-13 ${table.said?.name}`);
      check(mode, "every well stands in the ground as a pipe, with the water it had about that date in it", table.engine.wells === table.wells && table.wells === 95 && table.engine.drawn >= 93 && table.engine.known >= 70, JSON.stringify(table.engine));
      await S(() => document.querySelector("#gwbar input").focus());
      await page.keyboard.press("ArrowLeft");
      const back = await S(async () => { const { until, wait } = globalThis.__gw, G = SBV2.gwater; await until(() => G.state().at === 60 && G.state().mix === 0 && G.state().ready); await wait(200); return { s: G.state(), title: document.querySelector("#gwbar p b").textContent, cam: Array.from(SBV2.engine.camera()) }; });
      const played = await S(async () => {
        const { until, wait } = globalThis.__gw, G = SBV2.gwater;
        await G.go(57);
        const seen = [];
        document.querySelector("#gwbar .play").click();
        await until(() => { const s = G.state(); seen.push([s.at + s.mix, JSON.parse(SBV2.engine.groundwater()).mix]); return s.at === 61 && s.mix === 0 && !s.playing; }, 1800);
        await wait(100);
        return { end: G.state(), between: seen.filter(p => p[1] > 0.02 && p[1] < 0.98).length, up: seen.every((p, i) => !i || p[0] >= seen[i - 1][0] - 1e-9), pressed: document.querySelector("#gwbar .play").getAttribute("aria-pressed") };
      });
      check(mode, "an arrow key moves the date a round, not the view; played, one round turns into the next and it stops at the last", back.s.at === 60 && back.title !== "29 Sep – 2 Oct 2025" && played.end.at === 61 && played.end.mix === 0 && played.up && played.pressed === "false" && (played.between > 0 || await S(() => matchMedia("(prefers-reduced-motion: reduce)").matches)), `${back.title}; seen between rounds ${played.between} times`);
      // the contours named where the view is, closer as it nears and of what the colour is; what is under the pointer; the chart
      // pointed at, and the wheel over it
      const look = await S(async () => {
        const { until, wait } = globalThis.__gw, E = SBV2.engine, G = SBV2.gwater, chip = document.getElementById("gwread"), r = SBV2.canvas.getBoundingClientRect(), out = {};
        document.getElementById("card").hidden = true;
        await until(() => G.state().ready);
        const names = () => { E.frame(performance.now()); return JSON.parse(E.labels()).filter(l => l.layer === "mywork/gw_contours"); };
        const view = async (x, y, ft) => { E.fly(x, y, 0, 90, ft, 0); SBV2.kick(); await SBV2.settled(60000); await wait(300); return { names: names().map(l => l.name), lines: JSON.parse(E.groundwater()).lines }; };
        const point = async (x, y) => { SBV2.canvas.dispatchEvent(new PointerEvent("pointermove", { clientX: r.left + x, clientY: r.top + y, pointerType: "mouse", bubbles: true })); /* (it is read on the next frame: until then the chip is of where the pointer was) */ await new Promise(q => requestAnimationFrame(() => requestAnimationFrame(q))); await until(() => !chip.hidden, 60); return chip.hidden ? "" : [...chip.children].map(p => p.textContent).join("|"); };
        const mw = (await SBV2.stream.json("g/gwater")).wells.find(w => w.id === "MW-13");
        out.far = await view(6372000, 2127900, 5200);
        out.near = await view(mw.x, mw.y, 700);
        const [cx, cy] = [r.width / 2, r.height / 2];
        await point(cx, cy);
        out.well = await point(cx + 6, cy);
        out.under = Array.from(E.water_under(cx + 6, cy));
        G.colour("depth");
        out.deep = await view(mw.x, mw.y, 700);
        out.down = await point(cx + 6, cy);
        G.colour("elev");
        await view(6372700, 2127700, 700);
        out.pit = await point(cx, cy);
        SBV2.canvas.dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" })); out.gone = await until(() => chip.hidden, 60);
        // the chart: a day HI was not read on, and one it was
        const t = document.querySelector("#gwbar .track"), b = t.getBoundingClientRect(), tag = t.querySelector(".tag");
        t.dispatchEvent(new PointerEvent("pointermove", { clientX: b.left + b.width * 0.3, clientY: b.top + 30, pointerType: "mouse" }));
        out.tag = [...tag.children].map(p => p.textContent).join("|"); out.inside = tag.getBoundingClientRect().right <= b.right + 1;
        t.dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" }));
        out.away = tag.hidden;
        const from = G.state().at;
        document.getElementById("gwbar").dispatchEvent(new WheelEvent("wheel", { deltaY: -120, cancelable: true, bubbles: true }));
        await until(() => G.state().at === from - 1 && G.state().mix === 0 && G.state().ready);
        out.wheel = [from, G.state().at];
        await G.go(61);
        await until(() => G.state().at === 61 && G.state().ready);
        const says = document.querySelector("#gwbar .says"), q = document.querySelector("#gwbar .help");
        q.click(); out.says = !says.hidden && says.querySelectorAll("dt").length; q.click(); out.shut = says.hidden;
        return out;
      });
      check(mode, "the water's contours are named where the view is: every five feet from afar, every foot near by, and in Depth by how far down", look.far.lines === 5 && look.far.names.length >= 6 && look.far.names.every(n => /^1,3\d[05]$/.test(n)) && look.near.lines <= 1 && look.near.names.length >= 2 && look.near.names.every(n => /^1,3\d\d(\.5)?$/.test(n)) && look.deep.names.length >= 1 && look.deep.names.every(n => /^\d+ ft down$/.test(n)), JSON.stringify({ far: look.far, near: look.near, deep: look.deep }));
      check(mode, "beside the pointer is the water there: its elevation, its depth, the way it flows, how well it is known and the nearest well; over HI, its level; and nothing when the pointer has gone", /^1,325\.\d ftwater\|[\d.]+ ft down, ground at 1,3\d\d\.\d ft\|Flows \w+, falling [\d.]+ ft in 100 ft\|Usually within 1\.4 ft\|Nearest well MW-13, \d+ ft away$/.test(look.well) && look.under.length === 6 && Math.abs(look.under[5] - look.under[2] - Number(/\|([\d.]+) ft down/.exec(look.well)?.[1])) < 0.06 && /^[\d.]+ ft downto water\|Water at 1,325/.test(look.down) && /^1,336\.03 ftHI\|12\.2 ft over Clear Lake\|29 Sep – 2 Oct 2025$/.test(look.pit) && look.gone, JSON.stringify({ well: look.well, down: look.down, pit: look.pit }));
      check(mode, "pointing along the chart gives HI and Clear Lake on that day; the wheel over the bar goes a round at a time; the ? says what the words are", /^\d+ \w+ 20\d\d\|HI1,3[34]\d\.\d\d ft.*\|Clear Lake1,3[23]\d\.\d\d ft\|HI over it[\d.]+ ft$/.test(look.tag) && look.inside && look.away && look.wheel[1] === look.wheel[0] - 1 && look.says === 7 && look.shut, JSON.stringify({ tag: look.tag, wheel: look.wheel }));
      const about = await S(async () => { const { until } = globalThis.__gw; SBV2.gwater.about(); const c = document.getElementById("card"); await until(() => c.querySelectorAll(".gwlist").length === 2); return { rows: [...c.querySelectorAll("dl dt")].map(d => d.textContent), text: c.innerText, used: c.querySelectorAll(".gwlist")[0].querySelectorAll("tbody tr").length, out: c.querySelectorAll(".gwlist")[1].querySelectorAll("tbody tr").length }; });
      check(mode, "the round's card lists the wells the table is through and those left out with why, its error, and what it is held to", about.used === 52 && about.out >= 20 && /Error/.test(about.rows.join()) && /half within that/.test(about.text) && /Herman Impoundment/.test(about.rows.join()) && /interpolated, planning-level/.test(about.text), about.rows.join(" · "));
      // the two waters it lies between: the lake's card, the impoundment's, and a reading added to it
      const lake = await S(async () => {
        const { until, wait } = globalThis.__gw, G = SBV2.gwater, c = document.getElementById("card");
        await until(() => G.state().ready);
        const ways = G.state().ways, bar = document.querySelector("#gwbar .nums").innerText.replace(/\s+/g, " ").trim(), track = [...document.querySelectorAll("#gwbar .track .l")].map(p => p.getAttribute("d").length);
        await G.water("Clear Lake");
        await until(() => c.querySelector("table.beside tbody tr"));
        const span = () => c.querySelector(".hydro svg").getAttribute("aria-label");
        const out = { ways, bar, track, title: c.querySelector("header").innerText, facts: c.querySelector("dl.lv").innerText.replace(/\s+/g, " "), find: c.querySelector(".find").textContent, wells: c.querySelectorAll("table.beside tbody tr").length, near: c.querySelector("table.beside tbody tr").innerText.replace(/\s+/g, " "), with: span(), acts: [...c.querySelectorAll(".acts button, .acts a")].map(b => b.textContent) };
        [...c.querySelectorAll(".opts button")].at(-1).click();
        await wait(50);
        return { ...out, all: span(), wide: c.querySelector(".gw").scrollWidth <= c.querySelector(".gw").clientWidth + 1 };
      });
      check(mode, "Clear Lake's card has its level from USGS since 1913, and what the wells beside it say: the groundwater falls towards it", /^Clear Lake/.test(lake.title) && /Since 1913 1,317\.2 – 1,332\.1/.test(lake.facts) && /On the round 1,323\.82 ft/.test(lake.facts) && /^It falls towards the lake: 8\d % of \d{3} readings stood over it\.$/.test(lake.find) && lake.wells === 32 && /^Clear Lake: 1 Jan 1913 to /.test(lake.all) && !/1913/.test(lake.with) && lake.acts.includes("Levels CSV") && lake.wide, JSON.stringify({ find: lake.find, near: lake.near, facts: lake.facts }));
      check(mode, "the ways the water goes lie on the table, and the bar has the level of HI and of Clear Lake on the round, and how far it and the shore's wells stand over the lake", lake.ways > 30 && lake.bar === "HI 1,336.03ft read 1 Oct 2025 Clear Lake 1,323.82ft daily mean HI over the lake 12.2ft Shore wells over the lake 0.8ft 15 wells" && lake.track.length === 2 && lake.track.every(n => n > 1000), `${lake.ways} ways; ${lake.bar}`);
      const high = await S(async () => {
        const { until } = globalThis.__gw, G = SBV2.gwater, c = document.getElementById("card"), kept = localStorage.getItem("sbv2.impoundment.v1");
        const press = t => [...c.querySelectorAll(".gwadd button")].find(b => b.textContent === t).click();
        await G.water("Herman Impoundment");
        await until(() => c.querySelector(".logd svg"));
        const facts = c.querySelector("dl.lv").innerText.replace(/\s+/g, " "), rain = (() => { [...c.querySelectorAll(".logd .opts button")].at(-1).click(); return c.querySelector(".logd .said").textContent; })();
        // a staff reading alone is refused with what it needs; a level is taken
        c.querySelector(".gwadd textarea").value = "2007-12-10 2.76";
        press("Add");
        const no = c.querySelector(".gwadd .note").textContent;
        // (December 2007: between August and January it was not read)
        const i = 45;
        await G.go(i);
        await until(() => G.state().at === i && G.state().mix === 0);
        await until(() => G.state().ready);
        await G.water("Herman Impoundment");
        c.querySelector(".gwadd textarea").value = "Date\tStage (feet NAVD88)\n12/10/2007\t1337.25";
        press("Add");
        await until(() => G.state().added === 1 && G.state().ready && [...c.querySelectorAll(".gwadd button")].some(b => b.textContent === "Take them off"));
        const level = () => document.querySelector("#gwbar .nums .hi b").textContent, bar = level();
        await G.about();
        await until(() => /added on this computer/.test(c.innerText), 200);
        const about = c.innerText.includes("held to it · a reading added on this computer"), store = localStorage.getItem("sbv2.impoundment.v1");
        await G.water("Herman Impoundment");
        press("Take them off");
        await until(() => G.state().added === 0 && G.state().ready);
        const after = level();
        if (kept === null) localStorage.removeItem("sbv2.impoundment.v1");
        await G.go(61);
        await until(() => G.state().at === 61 && G.state().ready);
        return { facts, rain, no, i, bar, about, store, after };
      });
      check(mode, "the impoundment's card has its latest level, how far it is under the pipes that let it out, and the rain beside it", /Latest 1,335\.33 ft 26 Oct 2026/.test(high.facts) && /Under the discharge pipes 6\.2 ft at its highest since 2000, 1\.2 ft under them/.test(high.facts) && /27\.\d in, water year 2026/.test(high.rain), `${high.facts}; ${high.rain}`);
      check(mode, "a level added to it is what a round it was not read on is held to, until it is taken off; a staff reading asks for its zero", /zero is needed/.test(high.no) && high.bar === "1,337.25ft" && high.after === "—" && high.about && /1337\.25/.test(high.store), JSON.stringify({ round: high.i, bar: high.bar, after: high.after, no: high.no }));
      const well = await S(async () => {
        const { visit, wait, until } = globalThis.__gw, c = document.getElementById("card");
        await visit("Monitoring wells", "MW-13");
        await until(() => c.querySelector(".trend svg"));
        const gw = await SBV2.stream.json("g/gwater"), w = gw.wells.find(w => w.id === "MW-13");
        const h = c.querySelector(".hydro svg"), t = c.querySelector(".trend svg");
        h.focus(); h.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
        const key = c.querySelector(".hydro .said").textContent;
        h.blur();
        const sel = c.querySelector(".chem select"), when = c.querySelector(".chem .when");
        const spring = { of: when.value, said: c.querySelector(".trend .said").textContent, joined: (c.querySelector(".trend .tl.ds")?.getAttribute("d").match(/[ML]/g) ?? []).length, level: [...c.querySelectorAll(".trend .ln")].map(e => e.textContent).filter(Boolean) };
        when.value = "all"; when.dispatchEvent(new Event("change"));
        const all = (c.querySelector(".trend .tl.ds")?.getAttribute("d").match(/[ML]/g) ?? []).length;
        sel.value = [...sel.options].find(o => /^Arsenic/.test(o.textContent)).value; sel.dispatchEvent(new Event("change"));
        const as = c.querySelector(".trend").dataset.analyte;
        sel.value = [...sel.options].find(o => /^Mercury/.test(o.textContent)).value; sel.dispatchEvent(new Event("change"));
        await wait(50);
        return { name: c.querySelector("header b").textContent, pts: h.querySelectorAll(".pt").length, read: w.levels.filter(l => l[2] !== null).length, first: key, spring, all, as, piper: c.querySelectorAll(".ions .piper .mk").length, stiff: !!c.querySelector(".ions .stiff .sh"), fold: c.querySelector("dt.fold button")?.textContent ?? "", acts: [...c.querySelectorAll(".gw .acts button")].map(b => b.textContent), wide: c.getBoundingClientRect().width, spill: [...c.querySelectorAll(".gw *")].some(e => e.getBoundingClientRect().right > c.getBoundingClientRect().right + 1 && !(e instanceof SVGElement)) };
      });
      check(mode, "a well's card leads with its water through time, a mark a reading, read along with the arrow keys", well.name === "MW-13" && well.pts === well.read && well.read > 30 && / ft · [\d.]+ ft below ground · /.test(well.first) && !well.spill, `${well.pts} levels; ${well.first}`);
      check(mode, "under it what is in its water: dissolved and total apart, the line of one season, the level drawn, and any analyte", well.spring.of === "spring" && well.spring.joined === 9 && well.all > 9 && /^dissolved in spring /.test(well.spring.said) && /median of 9 springs 154/.test(well.spring.said) && well.spring.level.some(t => /SBMM level/.test(t)) && well.as === "Arsenic", well.spring.said);
      check(mode, "and what its ions make it, with the tables to take away; the dataset's row folds away under it", well.piper >= 3 && well.stiff && ["Cut", "Levels CSV", "Chemistry CSV"].every(t => well.acts.includes(t)) && /^Show the dataset's row/.test(well.fold), `${well.piper} rounds; ${well.acts.join(", ")}; ${well.fold}`);
      const cut = await S(async () => { const { until, wait } = globalThis.__gw; [...document.querySelectorAll("#card .gw .acts button")].find(b => b.textContent === "Cut").click(); const up = await until(() => SBV2.engine.strip() > 0, 100); await wait(900); await until(() => { const el = SBV2.engine.camera()[4]; return el > 15 && el < 35; }, 200); await SBV2.settled(60000); const cam = Array.from(SBV2.engine.camera()); document.getElementById("card").hidden = true; await wait(100); return { up, el: cam[4], down: SBV2.engine.strip() }; });
      check(mode, "the ground is cut open at the well, and is whole again when its card goes", cut.up && cut.el > 15 && cut.el < 35 && cut.down === 0, JSON.stringify(cut));
      const piper = await S(async () => {
        const { until, wait } = globalThis.__gw, d = document.getElementById("piper");
        await SBV2.gwater.piper("MW-13");
        await until(() => d.querySelectorAll(".big .mk").length > 10);
        const last = d.querySelectorAll(".big .mk").length, on = [...d.querySelectorAll('.stiffs [aria-pressed="true"]')].map(b => b.dataset.site), said = d.querySelector(".what").textContent, stiffs = d.querySelectorAll(".stiffs button").length, bar = getComputedStyle(document.getElementById("gwbar")).display;
        const fam = [...d.querySelectorAll(".fams button")].find(b => /surface water/.test(b.textContent)), n = Number(fam.textContent.match(/\d+$/)[0]);
        fam.click();
        const less = d.querySelectorAll(".big .mk").length;
        [...d.querySelectorAll(".fams button")].find(b => /surface water/.test(b.textContent)).click();
        const s = d.querySelector("select"); s.value = "all"; s.dispatchEvent(new Event("change"));
        const all = d.querySelectorAll(".big .mk").length;
        const box = d.querySelector(".big svg").getBoundingClientRect(), own = d.getBoundingClientRect(), fits = box.top >= own.top && box.bottom <= own.bottom + 1;
        d.querySelector(".close").click();
        await wait(50);
        return { last, on, said, stiffs, bar, n, less, all, fits, closed: d.hidden && !document.body.classList.contains("sectioned") };
      });
      check(mode, "every water of the site is on one Piper diagram, a Stiff to each, and only the rounds that balance", piper.last === piper.stiffs && piper.last > 50 && piper.on.join() === "MW-13" && /^412 of 671 rounds /.test(piper.said) && piper.all === 412 && piper.less === piper.last - piper.n && piper.fits && piper.closed && piper.bar === "none", JSON.stringify(piper));
      const runoff = await S(async () => { const { visit, until } = globalThis.__gw, c = document.getElementById("card"); await globalThis.__gw.sw("invest/surface_water_samples", true); await until(() => globalThis.__gw.row("invest/surface_water_samples").loaded); await visit("Surface water", "HIPR-5"); await until(() => c.querySelector(".trend svg")); const t = c.querySelector(".trend .said").textContent; const hi = await (async () => { await visit("Surface water", "HI · Herman Impoundment", "Herman Impoundment"); await until(() => c.querySelector(".hydro svg")); return c.innerText; })(); const out = { t, hi, pts: c.querySelectorAll(".hydro .pt").length, when: c.querySelector(".chem .when").hidden }; c.hidden = true; await visit("Place names", "Herman Impoundment"); await until(() => c.querySelector(".gwfold .hydro svg")); const d = c.querySelector(".gwfold"); return { ...out, title: c.querySelector("header")?.textContent, fold: !!d && !d.open }; });
      check(mode, "a runoff's card has the same chart; the impoundment's has its level since 2000, by hand and logged, and says which; on the water body's own card it is folded away", /^total .* · highest 14,800 \(Dec 2015\) · 7 of 7 days over the level/.test(runoff.t) && runoff.pts === 0 && /2,680 levels, 1,334\.5 to 1,340\.3 ft/.test(runoff.hi) && /By hand to 2015, .* a logger since October 2023/.test(runoff.hi) && runoff.when && runoff.fold, `${runoff.t}; ${JSON.stringify({ folded: runoff.fold, title: runoff.title, season: runoff.when })}`);
      const end = await S(async k => {
        const { wait } = globalThis.__gw;
        document.querySelector("#gwbar .close").click();
        await wait(100);
        const shut = document.getElementById("gwbar").hidden && !globalThis.__gw.row("invest/water_table").on;
        for (const [id, on, o] of k.rows) SBV2.engine.set_layer(id, on, o);
        for (const [key, v] of [["sbv2.gwater.v1", k.g], ["sbv2.layers.v2", k.l]]) if (v === null) localStorage.removeItem(key); else localStorage.setItem(key, v);
        document.getElementById("card").hidden = true;
        if (document.getElementById("layers").hidden !== k.panel) document.getElementById("layersBtn").click();
        SBV2.engine.fly(k.cam[0], k.cam[1], k.cam[3], k.cam[4], k.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        delete globalThis.__gw;
        const g = JSON.parse(SBV2.engine.groundwater()), f0 = SBV2.frames; await wait(500);
        return { shut, table: g.table, drawn: g.drawn, rest: SBV2.frames - f0, bar: document.getElementById("gwbar").hidden };
      }, kept);
      check(mode, "closing the bar takes the table off the view; with its rows off nothing of it is drawn, and the view is at rest", end.shut && !end.table && end.drawn === 0 && end.bar && end.rest === 0, JSON.stringify(end));
    }

    // ---- a fence standing in the ground: the section on a wall along its line, from the ground down to its datum,
    // the ground beside it cut open on the side it is looked at from; lying down again, the ground is whole
    {
      const st = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const row = () => JSON.parse(E.layers()).layers.find(l => l.id.startsWith("invest/soil_borings_2025"));
        const was = { on: row().on, cam: Array.from(E.camera()), n: SBV2.tools.made().length };
        E.set_layer(row().id, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !row().loaded; k++) await wait(50);
        const id = SBV2.tools.fenceThrough("SB-9 SB-10 SB-11");
        await SBV2.section.open(id);
        for (let k = 0; k < 300 && !SBV2.section.said(); k++) await wait(100);
        await SBV2.settled(60000);
        const shot = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); return g.getImageData(0, 0, 160, 100).data; };
        const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return +(n / (a.length / 4)).toFixed(3); };
        const btn = document.querySelector("#section .stand");
        btn.click();
        for (let k = 0; k < 100 && !SBV2.section.standing(); k++) await wait(50);
        await SBV2.settled(60000);
        const up = { standing: SBV2.section.standing(), corners: E.strip(), cut: JSON.parse(E.cut()).trench, pressed: btn.getAttribute("aria-pressed"), drawer: getComputedStyle(document.querySelector("#section .draw")).display, cam: Array.from(E.camera()), px: shot() };
        // the TEM's cut is not the trench: cut and closed while the section stands, the wall and its trench are as they were
        const c0 = up.cam, tr0 = JSON.stringify(JSON.parse(E.cut()).trench);
        E.set_cut(c0[0] - 2000, c0[1] - 2000, c0[0] - 1900, c0[1] - 1900, false, 20);
        const both = { tem: !!JSON.parse(E.cut()).cut, trench: JSON.stringify(JSON.parse(E.cut()).trench) === tr0, corners: E.strip() };
        E.clear_cut();
        const apart = both.tem && both.trench && both.corners === up.corners && E.strip() === up.corners && JSON.stringify(JSON.parse(E.cut()).trench) === tr0 && JSON.parse(E.cut()).cut === null;
        // from the other side the trench is on the other side: the wall is seen from where it is looked at
        E.fly(NaN, NaN, up.cam[3] + 180, NaN, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        const round = JSON.parse(E.cut()).trench.rect;
        E.fly(NaN, NaN, up.cam[3], NaN, NaN, 0); SBV2.kick(); await SBV2.settled(60000);
        btn.click();
        await wait(200); await SBV2.settled(60000);
        const down = { standing: SBV2.section.standing(), corners: E.strip(), cut: JSON.parse(E.cut()).trench, drawer: getComputedStyle(document.querySelector("#section .draw")).display, px: shot() };
        // and it goes with its drawer
        btn.click();
        for (let k = 0; k < 100 && !SBV2.section.standing(); k++) await wait(50);
        SBV2.section.close();
        const closed = { corners: E.strip(), cut: JSON.parse(E.cut()).trench };
        const said = SBV2.section.said();
        for (let k = 0; k < 3 && SBV2.tools.made().length > was.n; k++) E.work_undo();
        E.set_layer(row().id, was.on, 1);
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        return { id, apart, up: { ...up, px: undefined }, round, down: { ...down, px: undefined }, closed, stood: differ(up.px, down.px), left: SBV2.tools.made().length - was.n, said };
      });
      const c = st.up.cut, len = c ? c.rect[2] - c.rect[0] : 0, wide = c ? Math.max(Math.abs(c.rect[1]), Math.abs(c.rect[3])) : 0;
      check(mode, "a fence stands in the ground: its section on a wall along its line, the ground beside it cut open down to the section's datum on the side it is looked at from", st.id > 0 && st.up.standing && st.up.corners > 100 && st.up.pressed === "true" && st.up.drawer === "none" && !!c && c.level && Math.abs(Math.hypot(c.axis[0], c.axis[1]) - 1) < 1e-9 && len > 840 && len < 900 && wide >= 80 && Math.min(Math.abs(c.rect[1]), Math.abs(c.rect[3])) === 6 && Math.abs(st.up.cam[4] - 28) < 0.5 && st.stood > 0.03 && Math.sign(st.round[1] + st.round[3]) === -Math.sign(c.rect[1] + c.rect[3]), `${st.up.corners} corners; cut ${JSON.stringify(c)}; from the other side ${JSON.stringify(st.round)}; the view changed ${st.stood}`);
      check(mode, "the TEM's cut and a standing section's trench are each their own: one cut and closed leaves the other as it was", st.apart === true, String(st.apart));
      check(mode, "lying down again, or its drawer closed, the wall is gone and the ground is whole", !st.down.standing && st.down.corners === 0 && st.down.cut === null && st.down.drawer !== "none" && st.closed.corners === 0 && st.closed.cut === null && st.left === 0, JSON.stringify({ down: st.down, closed: st.closed, left: st.left }));
    }

    // ---- what a walk through the app found: the view's keys go on working with a tick box last pressed, and the search box
    // gives the keyboard back; a card opens under the tools' band; the ways out of what was made stay on the panel; a storm of
    // one's own takes any hours; a fence typed by its borings switches their layer on and is brought into the view
    {
      const walk = await S(async () => {
        const E = SBV2.engine, cam = Array.from(E.camera());
        const wait = ms => new Promise(r => setTimeout(r, ms));
        const key = (k, target = document.activeElement ?? document.body) => target.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
        const layers0 = JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity]);
        globalThis.__head("map");
        // a tick box has the keyboard: 3 still tilts the view
        E.fly(cam[0], cam[1], 0, 90, cam[5], 0); SBV2.kick(); await SBV2.settled();
        const box = document.querySelector('#layers input[type="checkbox"]');
        box.focus();
        key("3", box);
        await SBV2.settled();
        const tilted = E.camera()[4];
        // a list chosen from with the pointer gives the keyboard back; chosen by key it keeps it
        const sel = document.createElement("select"); sel.innerHTML = "<option>a</option><option>b</option>"; document.body.append(sel);
        sel.focus(); document.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })); sel.value = "b"; sel.dispatchEvent(new Event("change", { bubbles: true }));
        const afterPointer = document.activeElement === sel;
        sel.focus(); key("ArrowDown", sel); sel.dispatchEvent(new Event("change", { bubbles: true }));
        const afterKey = document.activeElement === sel;
        sel.remove();
        // the search box: Enter goes to the place and leaves the box; Esc clears, then leaves
        const q = document.querySelector("#palette input");
        SBV2.palette.open("MW-05");
        for (let k = 0; k < 200 && !/^MW-05/.test(SBV2.palette.rows()[0] ?? ""); k++) await wait(50);
        key("Enter", q);
        await wait(100);
        const leftOnEnter = document.activeElement !== q && !SBV2.palette.shown();
        SBV2.palette.open("zz");
        const asked = document.activeElement === q && q.value === "zz";
        key("Escape", q); const cleared = asked, leftOnEsc = document.activeElement !== q && !SBV2.palette.shown();
        for (let k = 0; k < 100 && document.getElementById("card").hidden; k++) await wait(50);
        await SBV2.settled();
        // the card is under the tools' band and beside nothing of theirs
        const r = el => el.getBoundingClientRect();
        const [card, tools, redo] = [r(document.getElementById("card")), r(document.getElementById("tools")), r(document.getElementById("redo"))];
        const over = document.elementFromPoint(redo.left + redo.width / 2, redo.top + redo.height / 2);
        document.querySelector("#card .close")?.click();
        // what was made: its ways out wrap inside the panel
        const id = E.work_add("distance", new Float64Array([cam[0] - 60, cam[1], cam[0] + 60, cam[1]]), "Walk");
        SBV2.tools.touched();
        globalThis.__head("work");
        await wait(50);
        const out = document.querySelector("#layers .out"), panel = r(document.getElementById("layers"));
        const outs = [...out.querySelectorAll("button")].map(b => r(b));
        const body = document.querySelector("#layers .body");
        const fits = outs.length >= 5 && outs.every(b => b.left >= panel.left && b.right <= panel.right + 0.5) && body.scrollWidth <= body.clientWidth;
        // undo and redo each say what they did
        const said = [];
        document.getElementById("undo").click(); said.push(document.getElementById("toast").textContent);
        document.getElementById("redo").click(); said.push(document.getElementById("toast").textContent);
        E.work_undo(); SBV2.tools.touched();
        // a storm of one's own with the hours as they stand (24) is run: the form refuses nothing the worker would take
        await SBV2.storm.open();
        const pick = document.querySelector("#storm select.which");
        const n0 = pick.options.length;
        pick.value = "own"; pick.dispatchEvent(new Event("change", { bubbles: true }));
        const stale = document.querySelector("#storm .body").classList.contains("stale");
        const form = document.querySelector("#storm form.own");
        form.querySelector(".p").value = "3.7"; form.querySelector(".h").value = "24";
        form.requestSubmit();
        for (let k = 0; k < 600 && document.querySelector("#storm select.which").options.length === n0; k++) await wait(50);
        const ran = { n: document.querySelector("#storm select.which").options.length - n0, what: document.querySelector("#storm .what").textContent, stale: document.querySelector("#storm .body").classList.contains("stale") };
        SBV2.storm.close();
        // a fence typed by its borings, with their layer off: the layer is switched on, the fence made, and the view goes to it
        const logs = JSON.parse(E.layers()).layers.filter(l => l.logs);
        for (const l of logs) E.set_layer(l.id, false, 1);
        E.fly(cam[0] + 3000, cam[1] - 2500, 0, 90, 400, 0); SBV2.kick(); await SBV2.settled();
        const m0 = SBV2.tools.made().length;
        const at0 = SBV2.tools.fenceThrough("SB-9 SB-10 SB-11");
        for (let k = 0; k < 200 && SBV2.tools.made().length === m0; k++) await wait(50);
        await SBV2.settled();
        const made = SBV2.tools.made().slice(m0);
        const c = E.camera();
        const fence = { at0, n: made.length, kind: made[0]?.kind ?? null, on: JSON.parse(E.layers()).layers.filter(l => l.logs).every(l => l.on), far: made[0] ? Math.hypot(c[0] - made[0].at[0], c[1] - made[0].at[1]) : null };
        // put back
        SBV2.section.close();
        while (SBV2.tools.made().length > m0) { E.work_undo(); }
        SBV2.tools.touched();
        for (const [lid, on, op] of layers0) E.set_layer(lid, on, op);
        document.querySelector("#card .close")?.click();
        E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick(); await SBV2.settled();
        return { tilted, afterPointer, afterKey, leftOnEnter, cleared, leftOnEsc, card: [Math.round(card.top), Math.round(tools.bottom), Math.round(card.left), Math.round(tools.right)], redoIs: over?.id || over?.closest?.("button")?.id || over?.tagName, fits, outs: outs.length, said, stale, ran, fence, id, left: SBV2.tools.made().length };
      });
      check(mode, "with a tick box last pressed the view's keys still work, a list chosen with the pointer gives the keyboard back, and the search box leaves it on Enter and on a second Esc", walk.tilted > 20 && walk.tilted < 60 && !walk.afterPointer && walk.afterKey && walk.leftOnEnter && walk.cleared && walk.leftOnEsc, JSON.stringify({ tilted: walk.tilted, afterPointer: walk.afterPointer, afterKey: walk.afterKey, leftOnEnter: walk.leftOnEnter, cleared: walk.cleared, leftOnEsc: walk.leftOnEsc }));
      check(mode, "a card opens beside the tools or under them, and covers neither Undo nor Redo; the ways out of what was made wrap inside the panel; undo and redo each say what they did", (walk.card[0] >= walk.card[1] || walk.card[2] >= walk.card[3]) && walk.redoIs === "redo" && walk.fits && /^Undid: /.test(walk.said[0]) && /^Redid: /.test(walk.said[1]), JSON.stringify({ card: walk.card, redoIs: walk.redoIs, outs: walk.outs, fits: walk.fits, said: walk.said }));
      check(mode, "a storm of one's own is run with its hours as they stand, the storm it replaces set back until it is answered", walk.stale && walk.ran.n === 1 && !walk.ran.stale && /3\.70 in/.test(walk.ran.what), JSON.stringify({ stale: walk.stale, ran: walk.ran }));
      check(mode, "a fence typed by its borings with their layer off is made all the same — the layer switched on and waited for if its holes are not here yet — and is brought into the view", walk.fence.n === 1 && walk.fence.kind === "fence" && (walk.fence.at0 > 0 || walk.fence.on) && walk.fence.far < 600, JSON.stringify(walk.fence));
    }

    // ---- canopy stands: an area's card traces the canopy inside it (the current app's STANDS), every
    // stand an area of the user's own named "Stand N", as many as the worker found, all of them ONE undo;
    // an area off the canopy model (the mine area only) is refused in words
    {
      const st = await S(async () => {
        const E = SBV2.engine, T = SBV2.tools, wait = ms => new Promise(r => setTimeout(r, ms));
        const card = document.getElementById("card"), toastEl = document.getElementById("toast");
        const button = () => [...card.querySelectorAll(".acts button")].find(b => b.textContent === "Stands");
        const ring = [[6371200, 2129000], [6371700, 2129000], [6371760, 2129300], [6371450, 2129520], [6371180, 2129380]];
        const n0 = T.made().length;
        const id = E.work_add("area", new Float64Array(ring.flat()), "Woodland");
        T.touched(); T.onMade(id);
        for (let k = 0; k < 50 && !button(); k++) await wait(50);
        const b = button(), title = b?.title ?? "";
        b?.click();
        for (let k = 0; k < 600 && T.made().length === n0 + 1; k++) await wait(100);
        await wait(200);
        const made = T.made().slice(n0 + 1).map(m => ({ name: m.name, kind: m.kind, rows: m.rows.map(r => r[0]) }));
        const said = toastEl.textContent;
        const job = await SBV2.compute.run({ kind: "stands", ring });
        const undone = E.work_undo(); T.touched();
        const left = T.made().length - n0;
        // off the canopy model
        const off = E.work_add("area", new Float64Array([6368000, 2125000, 6368300, 2125000, 6368300, 2125300]), "Off the canopy");
        T.touched(); T.onMade(off);
        for (let k = 0; k < 50 && !button(); k++) await wait(50);
        toastEl.textContent = "";
        button()?.click();
        for (let k = 0; k < 300 && !toastEl.textContent; k++) await wait(100);
        const refused = { said: toastEl.textContent, added: T.made().length - n0 - 2 };
        E.work_undo(); E.work_undo(); T.touched();
        card.hidden = true;
        return { title, made, said, job: job.stands.length, said_job: job.said, undone, left, refused, back: T.made().length === n0 };
      });
      check(mode, "an area's card traces the canopy stands inside it: each an area named Stand N carrying its numbers, as many as the worker found, all of them one undo", st.made.length > 1 && st.made.length === st.job && st.made.every((m, i) => m.kind === "area" && m.name.startsWith("Stand ") && m.name === `Stand ${i + 1}` && m.rows.includes("Tallest canopy (ft)")) && st.said === st.said_job && /mine area only/.test(st.title) && st.undone === `add ${st.job} canopy stands` && st.left === 1, JSON.stringify({ n: st.made.length, job: st.job, said: st.said, undone: st.undone, left: st.left }));
      check(mode, "an area off the canopy model is refused in words, and nothing is added", /outside the canopy height model \(mine-area window only\)/.test(st.refused.said) && st.refused.added === 0 && st.back, JSON.stringify(st.refused));
    }

    // ---- the TEM against the 2025 borings, and probes that are kept: the calibration asked for through its own
    // button (13 holes, waste above 13.8 Ω·m at 70 % balanced accuracy); a probe opened by a click on the slice,
    // pinned as a point of the user's own with its depth, taken back by one undo; two pinned and compared
    {
      const was = await S(async () => {
        const { engine: E } = SBV2;
        const layer = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
        const out = { n: SBV2.tools.made().length, on: ["invest/tem_slice", "invest/tem_map", "invest/tem_waste", "invest/tem_seep", "invest/tem_soundings"].map(id => [id, !!layer(id)?.on]), cam: Array.from(E.camera()), panel: document.getElementById("layers").hidden };
        const tick = id => globalThis.__row(id)?.querySelector("input").click();
        for (const id of ["invest/tem_map", "invest/tem_waste", "invest/tem_seep"]) if (layer(id)?.on) tick(id);
        if (!layer("invest/tem_slice").on) tick("invest/tem_slice");
        await SBV2.tem.set({ datum: "depth", depth: 30 });
        for (let k = 0; k < 1200 && !SBV2.tem.shown(); k++) await new Promise(r => setTimeout(r, 50));
        E.set_layer("invest/tem_soundings", true, 1); SBV2.kick();
        for (let k = 0; k < 200 && !E.fly_to_layer("invest/tem_soundings", -1); k++) await new Promise(r => setTimeout(r, 100));
        SBV2.kick();
        await SBV2.settled(60000);
        E.set_layer("invest/tem_soundings", false, 1); SBV2.kick();
        await SBV2.settled(30000);
        return out;
      });
      // the calibration, through the button under the slice
      const calBtn = page.locator('#layers .worked[data-layer="invest/tem_slice"] button', { hasText: "Against the borings" });
      await calBtn.click();
      await page.waitForFunction(() => !!document.getElementById("card").dataset.temcal || /No answer/.test(document.getElementById("card").textContent), null, { timeout: 120000 }).catch(() => {});
      const cal = await S(() => {
        const card = document.getElementById("card");
        const pairs = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent ?? ""]));
        const out = { head: card.querySelector("header b")?.textContent, holes: card.dataset.temcal, said: card.querySelector(".said")?.textContent, rows: card.querySelectorAll(".holes tbody tr").length, waste: pairs["Waste"], native: pairs["Native"], bedrock: pairs["Bedrock"], thr: pairs["Waste against native"], note: card.querySelector("p.note")?.textContent, csv: [...card.querySelectorAll(".acts button")].some(b => b.textContent === "CSV") };
        delete card.dataset.temcal;
        card.hidden = true;
        return out;
      });
      check(mode, "the TEM against the 2025 borings, asked for under the slice: 13 holes inside the survey, waste 16.6 Ω·m, native 9.56, bedrock 17.2 at the median; waste above 13.8 Ω·m at 70 % balanced accuracy beside the 79 % of depth alone, a row a boring and a CSV", cal.head === "TEM against the borings" && cal.holes === "13" && cal.rows === 13 && cal.said === "13 borings inside the survey: waste reads above 13.8 Ω·m, native below it — 70 % balanced accuracy · 79 % by depth alone, waste above 21 ft: the resistivity tells waste from native no better than depth does" && /^16\.6 Ω·m · quartiles 9\.90–22\.4 · 12 holes/.test(cal.waste) && /^9\.56 Ω·m · quartiles 6\.68–13\.1 · 13 holes/.test(cal.native) && /^17\.2 Ω·m · quartiles 11\.0–29\.4 · 10 holes/.test(cal.bedrock) && cal.thr === "waste above 13.8 Ω·m · 70 % balanced accuracy · 79 % by depth alone, waste above 21 ft" && /interpreted, planning-level/.test(cal.note) && cal.csv, `${cal.said} · ${cal.waste} · ${cal.native} · ${cal.bedrock}`);

      // a probe, by a click on the slice where nothing else is; pinned
      const free = await S(() => { const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(); const got = []; for (let y = 200; y < r.height - 200; y += 37) for (let x = 400; x < r.width - 200; x += 41) { const p = E.pick(x, y); if (p.length && !JSON.parse(E.pick_features(x, y)).length && E.values_at(p[0], p[1]).includes("invest/tem_slice")) got.push([x + r.left, y + r.top]); } return got.length ? [got[Math.floor(got.length / 3)], got[Math.floor((2 * got.length) / 3)]] : null; });
      const pinAt = async xy => {
        await page.mouse.click(xy[0], xy[1]);
        await page.waitForFunction(() => /^TEM at this point/.test(document.querySelector("#card header")?.textContent ?? "") && !!document.querySelector("#card .sounding svg"), null, { timeout: 60000 }).catch(() => {});
        await page.locator("#card .acts button", { hasText: /^Pin$/ }).click({ timeout: 60000 }).catch(async () => console.log("  no Pin on the card: " + await S(() => document.getElementById("card").textContent.slice(0, 300))));
        await page.waitForFunction(() => /^TEM P\d/.test(document.querySelector("#card header b")?.textContent ?? "") && document.getElementById("card").dataset.pinValue !== undefined, null, { timeout: 60000 }).catch(() => {});
      };
      let pin = null;
      if (free) {
        await pinAt(free[0]);
        pin = await S(n => {
          const made = SBV2.tools.made(), m = made[made.length - 1], card = document.getElementById("card");
          const pairs = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent ?? ""]));
          return { added: made.length - n, kind: m?.kind, name: m?.name, depth: m?.rows.find(r => r[0] === "TEM probe depth (ft)")?.[1], elev: m?.rows.find(r => r[0] === "TEM probe elevation (ft)")?.[1], head: card.querySelector("header b")?.textContent, now: pairs["TEM now"], value: card.dataset.pinValue, session: SBV2.tools.session().includes("TEM probe depth (ft)") };
        }, was.n);
        // one undo takes the pin back
        await page.click("#undo");
        pin.undone = await S(n => SBV2.tools.made().length - n, was.n);
      }
      check(mode, "a probe opened by a click on the slice is pinned: one point of the user's own carrying the depth it was read at, its card reading the model there now; one undo takes it back", !!pin && pin.added === 1 && pin.kind === "point" && /^TEM P\d+$/.test(pin.name) && pin.depth === "30" && Number(pin.elev) > 1000 && pin.head === pin.name && /^[\d.]+ Ω·m · 30 ft down · layer 7 of 20$/.test(pin.now) && Number(pin.value) > 0 && pin.session && pin.undone === 0, pin ? `${pin.name} at ${pin.depth} ft (${pin.elev} ft elevation): ${pin.now} · undone, ${pin.undone} left` : "no place found to click");

      // two pinned: one chart, a line a pin
      let cmp = null;
      if (free) {
        await pinAt(free[0]);
        await S(() => { document.getElementById("card").hidden = true; });
        await S(() => SBV2.settled(30000));
        await pinAt(free[1]);
        await page.locator("#card .acts button", { hasText: /^Compare 2 pins$/ }).click();
        await page.waitForFunction(() => document.getElementById("card").dataset.pins !== undefined, null, { timeout: 60000 }).catch(() => {});
        cmp = await S(n => {
          const card = document.getElementById("card");
          const out = { head: card.querySelector("header b")?.textContent, pins: card.dataset.pins, lines: card.querySelectorAll(".compare svg path.pin").length, named: [...card.querySelectorAll(".compare svg path.pin")].map(p => p.dataset.pin), listed: card.querySelectorAll("dl dt .sw").length, csv: [...card.querySelectorAll(".acts button")].some(b => b.textContent === "CSV"), made: SBV2.tools.made().length - n };
          delete card.dataset.pins;
          card.hidden = true;
          return out;
        }, was.n);
        // the store as it was found: both pins taken back
        for (let k = 0; k < 2; k++) await page.click("#undo");
        cmp.left = await S(n => SBV2.tools.made().length - n, was.n);
      }
      check(mode, "two pins compare on one chart: each one's model down its point, a colour a pin, named, with a CSV", !!cmp && cmp.made === 2 && cmp.head === "TEM pins" && cmp.pins === "2" && cmp.lines === 2 && cmp.named.every(n => /^TEM P\d+$/.test(n)) && cmp.named[0] !== cmp.named[1] && cmp.listed === 2 && cmp.csv && cmp.left === 0, JSON.stringify(cmp));
      await S(async w => {
        const { engine: E } = SBV2;
        // every TEM layer off, each through its own box, as a reader leaves them
        const layer = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
        for (const [id] of w.on) if (layer(id)?.on) globalThis.__row(id)?.querySelector("input").click();
        if (w.panel) document.getElementById("layersBtn").click();
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick();
        await SBV2.settled(60000);
      }, was);
    }

    // ---- the TEM behind a fence: across the TEM survey, the resistivity model is painted behind the columns down the
    // line's own ground, on the slice's colours; standing, the wall carries it too
    {
      const tf = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const row = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
        const TS = JSON.parse(E.layers()).layers.find(l => /tem_sound/.test(l.id)).id;
        const was = { on: row(TS).on, cam: Array.from(E.camera()), n: SBV2.tools.made().length };
        E.set_layer(TS, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !row(TS).loaded; k++) await wait(50);
        // a line through the middle of the soundings
        const p = Array.from(E.feature_points(TS)), xs = [], ys = [];
        for (let i = 0; i < p.length; i += 2) if (Number.isFinite(p[i])) { xs.push(p[i]); ys.push(p[i + 1]); }
        const mid = a => a.slice().sort((x, y) => x - y)[a.length >> 1], cx = mid(xs), cy = mid(ys);
        const id = E.work_add_fence(new Float64Array([cx - 250, cy - 60, cx + 250, cy + 60]), [], "Across the TEM");
        SBV2.tools.touched();
        await SBV2.section.open(id);
        for (let k = 0; k < 300 && !SBV2.section.said(); k++) await wait(100);
        const btn = document.querySelector("#section .tem");
        const before = { hidden: btn.hidden, tem: SBV2.section.said()?.tem, img: !!document.querySelector("#section .draw svg image") };
        btn.click();
        for (let k = 0; k < 900 && !SBV2.section.said()?.tem; k++) await wait(100);
        const on = { pressed: btn.getAttribute("aria-pressed"), tem: SBV2.section.said()?.tem, covered: SBV2.section.said()?.covered, img: (document.querySelector("#section .draw svg image")?.getAttribute("href") ?? "").slice(0, 22) };
        // standing: the wall is the drawing with the model behind it, and is not the wall without
        const shot = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); return g.getImageData(0, 0, 160, 100).data; };
        const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return +(n / (a.length / 4)).toFixed(3); };
        document.querySelector("#section .stand").click();
        for (let k = 0; k < 100 && !SBV2.section.standing(); k++) await wait(50);
        await SBV2.settled(60000);
        const withTem = shot();
        btn.click();
        for (let k = 0; k < 300 && SBV2.section.said()?.tem; k++) await wait(100);
        await wait(300); await SBV2.settled(60000);
        const without = shot(), off = { pressed: btn.getAttribute("aria-pressed"), tem: SBV2.section.said()?.tem, standing: SBV2.section.standing() };
        SBV2.section.close();
        for (let k = 0; k < 3 && SBV2.tools.made().length > was.n; k++) E.work_undo();
        SBV2.tools.touched();
        E.set_layer(TS, was.on, 1);
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        return { before, on, off, wall: differ(withTem, without), left: SBV2.tools.made().length - was.n };
      });
      check(mode, "the TEM model is drawn behind a fence across its survey, down the line's own ground, and stands with it in the ground", !tf.before.hidden && !tf.before.tem && !tf.before.img && tf.on.pressed === "true" && tf.on.tem === true && tf.on.covered > 0.5 && tf.on.img === "data:image/png;base64," && tf.wall > 0.02 && tf.off.pressed === "false" && tf.off.tem === false && tf.off.standing && tf.left === 0, JSON.stringify(tf));
    }

    // ---- legibility: what was made reads at a glance in its list and its table, a card offers only what means
    // something for what it is about, a thing is called by one name, and a section's station axis stays in sight
    {
      const lg = await S(async () => {
        const E = SBV2.engine, T = SBV2.tools, wait = ms => new Promise(r => setTimeout(r, ms));
        const until = async (f, tries = 400) => { for (let k = 0; k < tries && !f(); k++) await wait(50); return !!f(); };
        const row = id => JSON.parse(E.layers()).layers.find(l => l.id === id);
        const panel = document.getElementById("layers"), card = document.getElementById("card");
        const was = { n: T.made().length, cam: Array.from(E.camera()), hidden: panel.hidden, nodes: row("framework/storm_nodes")?.on };
        if (panel.hidden) document.getElementById("layersBtn").click();
        const borings = JSON.parse(E.layers()).layers.find(l => l.logs).id, hadBorings = row(borings).on;
        // a point, an area and a raindrop set down in the Herman Impoundment
        document.querySelector('[data-tool="point"]').click();
        T.clickWorld(6372900, 2127900, 0);
        document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        T.keep("Plot", [[6372700, 2127500], [6373000, 2127500], [6373000, 2127790], [6372700, 2127790]], true);
        await T.dropAt(6372600, 2127750);
        await until(() => T.made().slice(was.n).some(m => m.kind === "raindrop"), 1200);
        const mine = T.made().slice(was.n).map(m => m.id);
        const made = () => T.made().filter(m => mine.includes(m.id));
        globalThis.__head("work");
        await until(() => panel.querySelectorAll(".made.tree li").length >= T.made().length, 100);
        // the list: each row's own name, and beside it what it measures — not its name again
        const list = [...panel.querySelectorAll(".made.tree li")].slice(-3).map(li => [li.querySelector("span").textContent, li.querySelector("em").textContent, li.querySelector("span").scrollWidth <= li.querySelector("span").clientWidth + 1]);
        // the table: every column named for what it holds
        [...panel.querySelectorAll(".out button")].find(b => b.textContent === "Table").click();
        const cells = () => { const t = document.querySelector("#table table"); const head = [...t.tHead.rows[0].cells].map(c => c.textContent); return { head, rows: [...t.tBodies[0].rows].map(r => Object.fromEntries([...r.cells].map((c, i) => [head[i], c.textContent]))) }; };
        await until(() => !!document.querySelector("#table table"), 100);
        // (a run's pipes are said by the storm network's own names once its two tables are read)
        await until(() => /Clear Lake outfall/.test(cells().rows.find(r => r.kind === "raindrop")?.Through ?? ""), 400);
        const table = cells();
        document.querySelector("#table .close").click();
        // the raindrop's card: its pipes by the network's names, and nothing offered that means nothing for a traced run
        const rainAt = T.made().findIndex(m => m.id === mine[2]);
        panel.querySelectorAll(".made.tree li")[rainAt]?.click();
        await until(() => !card.hidden && /raindrop/.test(card.querySelector("header").textContent), 100);
        await until(() => [...card.querySelectorAll("dl dt")].some(dt => dt.textContent === "Through" && /Clear Lake outfall/.test(dt.nextElementSibling.textContent)), 200);
        const rain = { acts: [...card.querySelectorAll(".acts button")].map(b => b.textContent), ops: [...card.querySelectorAll("[data-op]")].map(b => b.dataset.op), through: [...card.querySelectorAll("dl dt")].find(dt => dt.textContent === "Through")?.nextElementSibling.textContent ?? "", engine: T.made()[rainAt].rows.find((r, i, all) => all[i - 1]?.[0] === "In pipes")?.[1], can: T.made()[rainAt].can };
        // the area's card: its buttons each on one line, whatever rows they take
        const areaAt = T.made().findIndex(m => m.id === mine[1]);
        panel.querySelectorAll(".made.tree li")[areaAt]?.click();
        await until(() => !card.hidden && /area/.test(card.querySelector("header").textContent), 100);
        const btn = [...card.querySelectorAll(".acts button")].map(b => [b.textContent, b.offsetHeight]);
        const area = { ops: [...card.querySelectorAll("[data-op]")].map(b => b.dataset.op), tall: Math.max(...btn.map(b => b[1])), low: Math.min(...btn.map(b => b[1])), edit: btn.find(b => b[0] === "Edit shape")?.[1] };
        card.hidden = true;
        // the tool: Trace on the bar, trace in its line
        document.querySelector('[data-tool="boundary"]').click();
        const tool = { bar: document.querySelector('[data-tool="boundary"] span').textContent, line: document.querySelector("#mode b").textContent };
        document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        // a decision unit's card: what its outline encloses, and how long the outline is
        SBV2.palette.open("DU-1N");
        await until(() => SBV2.palette.rows()[0] === "DU-1N", 600);
        document.querySelector("#palette li")?.click();
        await until(() => !card.hidden && /DU-1N/.test(card.querySelector("header").textContent) && card.querySelectorAll("dl dt").length >= 2, 400);
        const du = Object.fromEntries([...card.querySelectorAll("dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent]));
        const ring = E.ring("framework/dus", JSON.parse(E.feature_names("framework/dus")).indexOf("DU-1N"));
        let a2 = 0; for (let i = 0, n = ring.length / 2; i < n; i++) { const j = (i + 1) % n; a2 += ring[i * 2] * ring[j * 2 + 1] - ring[j * 2] * ring[i * 2 + 1]; }
        card.hidden = true;
        // the storm structures' legend says each kind in words; a sub-heading is said once; the ground's own
        // contours are named apart from the survey's
        E.set_layer("framework/storm_nodes", true, 1); SBV2.kick(); globalThis.__row("framework/storm_nodes");
        await until(() => row("framework/storm_nodes").loaded && !!panel.querySelector('.key[data-layer="framework/storm_nodes"]'), 400);
        const kinds = [...panel.querySelectorAll('.key[data-layer="framework/storm_nodes"] > *')].map(k => k.textContent);
        globalThis.__head("design");
        await wait(100);
        const heads = [...panel.querySelectorAll("button.group > span")].map(h => h.firstChild?.textContent ?? "").filter(Boolean);
        const hairline = getComputedStyle(panel.querySelector(".sw svg")).filter;
        globalThis.__head("map");
        const tick = document.querySelector("#ground .ct span").textContent;
        // a fence through three borings at five times the heights: its drawing is taller than its drawer, and the
        // station axis is still in sight at the drawer's foot; no two of the drawing's texts are on each other
        E.set_layer(borings, true, 1); SBV2.kick();
        await until(() => row(borings).loaded, 400);
        const names = JSON.parse(E.feature_names(borings)), xy = E.feature_points(borings);
        const at = n => { const i = names.indexOf(n); return [xy[i * 2], xy[i * 2 + 1]]; };
        const fid = E.work_add_fence(new Float64Array(["SB-9", "SB-10", "SB-11"].flatMap(at)), ["SB-9", "SB-10", "SB-11"], "Legible");
        mine.push(fid);
        T.touched();
        E.work_set_fence(fid, 150, 5);
        T.touched();
        await SBV2.section.open(fid);
        await until(() => SBV2.section.said()?.id === fid && !!document.querySelector("#section .draw svg.fnaxis"), 600);
        const draw = document.querySelector("#section .draw"), box = e => e.getBoundingClientRect();
        const [d, plot, axis] = [box(draw), box(draw.querySelector("svg.fnplot")), box(draw.querySelector("svg.fnaxis"))];
        const texts = [...draw.querySelectorAll("svg.fnplot text, svg.fnkey text")].map(t => ({ s: t.textContent, b: box(t), col: t.closest(".fncol")?.dataset.hole ?? "", small: parseFloat(getComputedStyle(t).fontSize) < 10 }));
        let over = 0;
        for (let i = 0; i < texts.length; i++) for (let j = i + 1; j < texts.length; j++) {
          const [a, b] = [texts[i], texts[j]];
          if (a.col && b.col && a.col !== b.col) continue;
          if (Math.min(a.b.right, b.b.right) - Math.max(a.b.left, b.b.left) > 1.5 && Math.min(a.b.bottom, b.b.bottom) - Math.max(a.b.top, b.b.top) > 1.5) over++;
        }
        const stations = [...draw.querySelectorAll("svg.fnaxis text")].map(t => t.textContent);
        const fence = { plot: Math.round(plot.height), room: draw.clientHeight, axisTop: Math.round(axis.top - d.top), axisFoot: Math.round(d.bottom - axis.bottom), stations, texts: texts.length, over, small: texts.filter(t => t.small).length, named: ["SB-9", "SB-10", "SB-11"].every(n => texts.some(t => t.s === n)) };
        // scrolled to its end, the keys are under the axis and the axis is where it is drawn
        draw.scrollTop = draw.scrollHeight;
        await wait(60);
        const end = { axis: Math.round(box(draw.querySelector("svg.fnaxis")).bottom - box(draw.querySelector("svg.fnkey")).top), key: Math.round(d.bottom - box(draw.querySelector("svg.fnkey")).bottom) };
        SBV2.section.close();
        // the storms side by side: every pond is inside the table's width
        await SBV2.storm.open();
        SBV2.storm.compare(true);
        await until(() => !!document.querySelector("#storm table.cmp"), 200);
        const sb = document.querySelector("#storm .body"), th = [...document.querySelectorAll("#storm table.cmp th")];
        const cmp = { cols: th.length, last: th.at(-1).textContent, lastRight: Math.round(box(th.at(-1)).right), room: Math.round(box(sb).right), scroll: sb.scrollWidth - sb.clientWidth, cell: document.querySelector("#storm table.cmp td.pond").textContent };
        SBV2.storm.compare(false);
        SBV2.storm.close();
        // back as it was
        for (const id of mine) T.remove(id);
        E.set_layer("framework/storm_nodes", !!was.nodes, 1);
        E.set_layer(borings, hadBorings, 1);
        if (was.hidden) document.getElementById("layersBtn").click();
        E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick();
        await SBV2.settled();
        return { list, table, rain, area, tool, du, duArea: Math.abs(a2) / 2, kinds, heads, tick, hairline, fence, end, cmp, left: T.made().length - was.n };
      });
      check(mode, "what was made is listed by its name with what it measures beside it: a point its ground, a run its length, neither its name again", lg.list.length === 3 && lg.list.every(r => r[0] && !r[1].includes(r[0]) && r[2]) && /^[\d,.]+ ft$/.test(lg.list[0][1]) && / ac$/.test(lg.list[1][1]) && /^[\d,.]+ ft$/.test(lg.list[2][1]), JSON.stringify(lg.list));
      const rr = lg.table.rows.find(r => r.kind === "raindrop") ?? {}, ra = lg.table.rows.find(r => r.kind === "area" && /sq ft/.test(r["Area in sq ft"] ?? "")) ?? {};
      check(mode, "the table of what was made names every column for what it holds: an area's square feet, the pipes a run went through", lg.table.head.every(h => h.trim().length > 0) && new Set(lg.table.head).size === lg.table.head.length && lg.table.head.includes("Area in sq ft") && lg.table.head.includes("Through") && /^[\d,]+ sq ft$/.test(ra["Area in sq ft"] ?? "") && / ac$/.test(ra["Area"] ?? "") && !("" in rr), `${lg.table.head.join(" | ")}`);
      check(mode, "a run's pipes are said by the storm network's own names, the structures the water passes, each once; the engine's record of the run is as it was", lg.rain.engine === "herman pipe s → herman main s" && lg.rain.through === rr.Through && /^24 in corrugated HDPE pipe \(South\) — surveyed invert → 24 in corrugated HDPE pipe \(South\) — plotted west end → Clear Lake outfall/.test(lg.rain.through) && !/herman/.test(lg.rain.through), lg.rain.through);
      check(mode, "a raindrop's card offers no Copy and no Mirror (nor any other change to a traced run); an area's card offers them, each button's words on one line", lg.rain.ops.length === 0 && !lg.rain.acts.some(a => /Copy|Mirror|Edit shape/.test(a)) && lg.rain.acts.includes("Catchment") && lg.rain.acts.includes("Rename") && lg.area.ops.includes("copy") && lg.area.ops.includes("mirror") && lg.area.tall === lg.area.low && lg.area.edit === lg.area.low && lg.area.tall < 30, JSON.stringify({ rain: lg.rain.acts, engineOffers: lg.rain.can, area: lg.area }));
      check(mode, "the tool is Trace on the bar and trace in its line", lg.tool.bar === "Trace" && lg.tool.line === "trace", JSON.stringify(lg.tool));
      const duAc = parseFloat(lg.du["Area (outline)"] ?? "");
      check(mode, "a decision unit's card says what its outline encloses and how long it is", Math.abs(duAc - lg.duArea / 43560) < 0.0006 && Math.abs(duAc - 2.251) < 0.002 && /98,04\d sq ft$/.test(lg.du["Area (outline)"]) && /^[\d,.]+ ft$/.test(lg.du["Perimeter"] ?? ""), JSON.stringify(lg.du));
      check(mode, "a legend says a kind in words, a sub-heading is said once, the ground's own contours are named apart from the survey's, and a swatch has a hairline round it", lg.kinds.includes("flared end section") && !lg.kinds.includes("fes") && lg.kinds.includes("pipe end") && lg.heads.length > 2 && new Set(lg.heads).size === lg.heads.length && lg.heads.includes("Residential excavation") && lg.tick === "Contours at this zoom" && /drop-shadow/.test(lg.hairline), JSON.stringify({ kinds: lg.kinds, heads: lg.heads, tick: lg.tick }));
      check(mode, "a section taller than its drawer keeps its station axis in sight at the drawer's foot, the plot scrolling under it and the keys coming up after it; every hole is named and no two of its texts are on each other", lg.fence.plot > lg.fence.room && lg.fence.axisTop > 0 && Math.abs(lg.fence.axisFoot) <= 1 && lg.fence.stations.includes("0+00") && lg.fence.named && lg.fence.over === 0 && lg.fence.small === 0 && lg.fence.texts > 30 && Math.abs(lg.end.axis) <= 1 && lg.end.key >= 0, JSON.stringify({ fence: { ...lg.fence, stations: lg.fence.stations.length }, end: lg.end }));
      check(mode, "the storms side by side: every pond's column is inside the drawer, its highest water over what became of it", lg.cmp.cols >= 10 && lg.cmp.lastRight <= lg.cmp.room && lg.cmp.scroll <= 0 && / ft · /.test(lg.cmp.cell) && lg.left === 0, JSON.stringify(lg.cmp));
    }

    // ---- what has been made is managed where it is listed: a feature's own colour is drawn, a hidden one is not on
    // the view to be picked, a locked one refuses to be deleted and says so, a folder holds what is put in it and
    // hides it all at once, a kind is put away as a layer's class is, and Clear all is one undo that brings
    // everything back as it was kept. (On a view of its own; the store is left empty.)
    {
      const mgWas = await S(async () => {
        const E = SBV2.engine, cam = Array.from(E.camera());
        // what other checks have made is set aside, and put back at the end
        window.__aside = E.work_json(); window.__asideN = SBV2.tools.made().length; E.work_clear(); SBV2.tools.touched();
        const panel = document.getElementById("layers"), shut = panel.hidden;
        globalThis.__head("work");
        E.fly(6371500, 2129300, 0, 90, 700, 0); SBV2.kick();
        await SBV2.settled(60000);
        return { cam, shut, n: SBV2.tools.made().length, classes: localStorage.getItem("sbv2.classes.v1"), folders: localStorage.getItem("sbv2.made.v1") };
      });
      // (a click on the view is sent whole — the press and the release together — so a slow frame between them is not read as a hold)
      const tap = async (x, y) => { await page.mouse.move(x, y); await Promise.all([page.mouse.down(), page.mouse.up()]); };
      // three features, each made with its tool: an area, a distance across the foot of the view, a point
      await page.keyboard.press("a");
      for (const q of [[600, 380], [780, 380], [780, 520], [600, 520]]) await tap(...q);
      await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
      await page.keyboard.press("d");
      await tap(660, 620); await tap(840, 620);
      await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
      await page.keyboard.press("p");
      await tap(900, 450); await page.keyboard.press("Escape");
      const mgIds = await S(() => { const m = SBV2.tools.made(); return { area: m.find(f => f.kind === "area")?.id, line: m.find(f => f.kind === "distance")?.id, point: m.find(f => f.kind === "point")?.id, n: m.length, rows: document.querySelectorAll("#layers .made.tree li[data-id]").length, kinds: [...document.querySelectorAll("#layers .kinds button")].map(b => b.dataset.kind) }; });
      const row = id => `#layers .made.tree li[data-id="${id}"]`;
      const kept = () => S(() => SBV2.tools.made().map(m => ({ id: m.id, name: m.name, colour: m.colour, hidden: m.hidden, locked: m.locked, folder: m.folder })));
      const toastNow = () => S(() => document.getElementById("toast").textContent);
      // (a row gone to takes the view to its feature: the view is put back where the three were made, and the card away)
      const home = () => S(async () => { document.getElementById("card").hidden = true; SBV2.engine.fly(6371500, 2129300, 0, 90, 700, 0); SBV2.kick(); await SBV2.settled(60000); });
      // which of what was made a click at a pixel would find, by name
      const hits = (x, y) => S(([x, y]) => JSON.parse(SBV2.engine.pick_features(x, y)).filter(f => f.layer === "mywork/features").map(f => SBV2.tools.made()[f.feature]?.name), [x, y]);
      // pink on the view: the colour the area is given from its row (nothing of the site is drawn in it)
      const pink = () => S(() => { const E = SBV2.engine, c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height; const g = c.getContext("2d"); E.redraw(); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data; let n = 0; for (let i = 0; i < d.length; i += 4) if (d[i] > 225 && d[i + 1] > 80 && d[i + 1] < 140 && d[i + 2] > 185 && d[i + 2] < 245) n++; return n; });
      const pink0 = await pink();
      await page.click(`${row(mgIds.area)} button.dot`);
      const chips = await S(() => [...document.querySelectorAll("#layers .made.tree .mstrip.pal button")].map(b => b.dataset.colour ?? b.textContent));
      await page.click(`#layers .made.tree .mstrip.pal button[data-colour="#FF6BD6"]`);
      await page.waitForTimeout(400);
      const col = await S(id => ({ kept: SBV2.tools.made().find(m => m.id === id).colour, drawn: JSON.parse(SBV2.engine.work_drawn(id)), strip: !!document.querySelector("#layers .mstrip"), geo: JSON.parse(SBV2.engine.work_export("geojson-6418")).features.find(f => f.properties.tool === "area").properties.colour, dxf: /POLYLINE\r\n8\r\nSBMM-AREA\r\n62\r\n221\r\n/.test(SBV2.engine.work_export("dxf")) }), mgIds.area);
      const pink1 = await pink();
      col.undo = await S(() => { const E = SBV2.engine, u = E.work_undo(), r = E.work_redo(); SBV2.tools.touched(); return [u, r]; });
      check(mode, "a feature is given a colour of its own from its row — eight to choose from, and as drawn — and is drawn in it: one edit, and it goes out in the GeoJSON and as the drawing's colour", mgIds.n - mgWas.n === 3 && mgIds.rows === mgIds.n && mgIds.kinds.join() === "distance,area,point" && chips.length === 9 && chips[0] === "as drawn" && col.kept === "#FF6BD6" && col.drawn.colour === "#FF6BD6" && col.drawn.on && !col.strip && pink1 - pink0 > 300 && col.undo.join() === "colour Area 1,colour Area 1" && col.geo === "#FF6BD6" && col.dxf, JSON.stringify({ ...col, pink0, pink1, chips: chips.length }));

      // hidden: a real click where the line lies opens its card before, and not after; it keeps its place in the list
      await tap(690, 620);
      await page.waitForTimeout(300);
      const seen = await S(() => ({ card: document.querySelector("#card header b")?.textContent, hidden: document.getElementById("card").hidden }));
      await S(() => { document.getElementById("card").hidden = true; });
      await page.hover(row(mgIds.line));
      const quiet = await S(([a, b]) => [a, b].map(s => getComputedStyle(document.querySelector(s + " button.eye")).opacity), [row(mgIds.line), row(mgIds.area)]);
      await page.click(`${row(mgIds.line)} button.eye`);
      await page.waitForTimeout(300);
      await tap(690, 620);
      await page.waitForTimeout(300);
      const gone = await S(id => ({ card: document.getElementById("card").hidden ? null : document.querySelector("#card header b")?.textContent, drawn: JSON.parse(SBV2.engine.work_drawn(id)), row: document.querySelector(`#layers .made.tree li[data-id="${id}"]`)?.className, eye: getComputedStyle(document.querySelector(`#layers .made.tree li[data-id="${id}"] button.eye`)).opacity, n: SBV2.tools.made().length, undo: (() => { const u = SBV2.engine.work_undo(), r = SBV2.engine.work_redo(); SBV2.tools.touched(); return [u, r]; })() }), mgIds.line);
      gone.picked = await hits(690, 620);
      await S(() => { document.getElementById("card").hidden = true; });
      check(mode, "a feature hidden from its row's eye is kept, and is not on the view: a click where it lies no longer finds it; the eye is quiet until the pointer is on its row, and stays when it says hidden", seen.card === "Distance 1" && !seen.hidden && quiet[0] > 0.5 && quiet[1] === "0" && gone.card !== "Distance 1" && gone.picked.length === 0 && gone.drawn.on === false && /\bhid\b/.test(gone.row) && gone.eye === "1" && gone.n === mgIds.n && gone.undo.join() === "hide Distance 1,hide Distance 1", JSON.stringify({ seen, quiet, gone }));

      // locked: Delete, with its row chosen, is refused in words; so is the card's Delete; unlocked it is not asked twice
      await page.hover(row(mgIds.point));
      await page.click(`${row(mgIds.point)} button.lock`);
      await page.click(`${row(mgIds.point)} span`);
      await page.waitForTimeout(300);
      const lockCard = await S(() => ({ head: document.querySelector("#card header span")?.textContent, can: [...document.querySelectorAll("#card .modify button")].map(b => b.dataset.op), focus: document.activeElement?.className }));
      await page.keyboard.press("Delete");
      const refused = await toastNow();
      await S(() => { [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Edit shape")?.click(); });
      const refusedEdit = await toastNow();
      const locked = await S(id => ({ n: SBV2.tools.made().length, locked: SBV2.tools.made().find(m => m.id === id)?.locked, engine: [SBV2.engine.work_remove(id), SBV2.engine.edit(id), SBV2.engine.op("move", id, NaN)] }), mgIds.point);
      await home();
      locked.picked = await hits(900, 450);
      check(mode, "a locked feature is drawn and picked like any other, and refuses to be deleted or reshaped in a sentence that names it; its card offers a copy and no move", /point · locked/.test(lockCard.head) && lockCard.can.join() === "copy,mirror" && /made tree/.test(lockCard.focus) && refused === "Point 1 is locked: unlock it to delete it." && refusedEdit === "Point 1 is locked: unlock it to change its shape." && locked.n === mgIds.n && locked.locked === true && locked.engine.every(x => x === false) && locked.picked.join() === "Point 1", JSON.stringify({ lockCard, refused, refusedEdit, locked }));

      // a folder: two chosen (a click, then Ctrl with a click) are moved into a new one from the bar, and it is named
      // as it is made; the third is dragged in; the folder's eye hides everything in it
      await page.click(`${row(mgIds.area)} span`);
      await page.click(`${row(mgIds.line)} span`, { modifiers: ["Control"] });
      const bar = await S(() => ({ said: document.querySelector("#layers .mbar b")?.textContent, buttons: [...document.querySelectorAll("#layers .mbar button")].map(b => b.title) }));
      await page.click("#layers .mbar button.fold");
      await page.click("#layers .mstrip.fold button.new");
      await page.keyboard.type("Borrow study"); await page.keyboard.press("Enter");
      await page.waitForTimeout(300);
      const two = await S(() => ({ n: document.querySelector('#layers .made.tree li.folder[data-folder="Borrow study"] em.n')?.textContent, in: SBV2.tools.made().filter(m => m.folder === "Borrow study").map(m => m.name), order: [...document.querySelectorAll("#layers .made.tree li[data-key]")].map(li => li.dataset.key) }));
      await page.dragAndDrop(`${row(mgIds.point)} span`, '#layers .made.tree li.folder[data-folder="Borrow study"] span');
      await page.waitForTimeout(300);
      const three = await S(() => ({ n: document.querySelector('#layers .made.tree li.folder[data-folder="Borrow study"] em.n')?.textContent, in: SBV2.tools.made().filter(m => m.folder === "Borrow study").length }));
      await page.hover('#layers .made.tree li.folder[data-folder="Borrow study"]');
      await page.click('#layers .made.tree li.folder[data-folder="Borrow study"] button.eye');
      await page.waitForTimeout(300);
      await home();
      const hidPicked = (await hits(690, 380)).concat(await hits(900, 450));
      const hid = await S(ids => { const E = SBV2.engine, m = SBV2.tools.made(); const out = { hidden: m.map(f => f.hidden), drawn: ids.map(id => JSON.parse(E.work_drawn(id)).on) }; out.undo = E.work_undo(); out.shown = SBV2.tools.made().map(f => f.hidden); out.redo = E.work_redo(); SBV2.tools.touched(); return out; }, [mgIds.area, mgIds.line, mgIds.point]);
      // (the folder's eye again: all three are shown, the line with them)
      await page.click('#layers .made.tree li.folder[data-folder="Borrow study"] button.eye');
      await page.waitForTimeout(300);
      check(mode, "two chosen are moved into a new folder from the bar and it is named as it is made; a third is dragged in; the folder's eye hides everything in it, one edit said of the folder", bar.said === "2 chosen" && bar.buttons.join() === "Hide them,Lock them,Colour,Move to a folder,Delete these 2,Choose nothing" && two.n === "2" && two.in.join() === "Area 1,Distance 1" && two.order[0] === "f:Borrow study" && three.n === "3" && three.in === 3 && hid.hidden.every(Boolean) && hid.drawn.every(d => d === false) && hidPicked.length === 0 && hid.undo === "hide folder Borrow study" && hid.shown.join() === "false,true,false" && hid.redo === "hide folder Borrow study", JSON.stringify({ bar: bar.said, two, three, hid, hidPicked }));

      // a kind is put away above the list, as a layer's class is: not drawn, not picked, remembered; and brought back
      const shownBefore = (await hits(690, 380)).concat(await hits(900, 450));
      await page.click('#layers .kinds button[data-kind="point"]');
      await page.waitForTimeout(200);
      const kind = await S(() => ({ away: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "mywork/features").away, pressed: document.querySelector('#layers .kinds button[data-kind="point"]').getAttribute("aria-pressed"), kept: JSON.parse(localStorage.getItem("sbv2.classes.v1") ?? "{}")["mywork/features"]?.away }));
      kind.picked = (await hits(690, 380)).concat(await hits(900, 450));
      await page.click('#layers .kinds button[data-kind="point"]');
      await page.waitForTimeout(200);
      const kindBack = await S(() => ({ away: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "mywork/features").away.length }));
      kindBack.picked = await hits(900, 450);
      check(mode, "a kind of what was made is put away above the list and brought back, as a layer's class is: put away it is not picked, and the other kinds are", shownBefore.join() === "Area 1,Point 1" && kind.away.join() === "2" && kind.picked.join() === "Area 1" && kind.pressed === "false" && kind.kept?.join() === "point" && kindBack.away === 0 && kindBack.picked.join() === "Point 1", JSON.stringify({ shownBefore, kind, kindBack }));

      // the keyboard, with the list in hand: arrows move, F2 names, Space is the eye
      await page.click(`${row(mgIds.area)} span`);
      await home();
      await page.keyboard.press("ArrowDown");
      const moved = await S(() => ({ cur: document.querySelector("#layers .made.tree li.cur")?.dataset.key, chosen: [...document.querySelectorAll('#layers .made.tree li[data-id][aria-selected="true"]')].map(li => li.dataset.id), cam: Array.from(SBV2.engine.camera()).slice(0, 2) }));
      await page.keyboard.press("F2");
      await page.keyboard.type("Toe of slope"); await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      await page.waitForTimeout(200);
      const keyed = await S(id => { const m = SBV2.tools.made().find(f => f.id === id); return { name: m.name, hidden: m.hidden, cam: Array.from(SBV2.engine.camera()).slice(0, 2), focus: document.activeElement?.className }; }, mgIds.line);
      await page.keyboard.press("Space");
      check(mode, "with the list in hand the arrows move through it, F2 names the row in place and Space is its eye; the view stays where it is", moved.cur === `m:${mgIds.line}` && moved.chosen.join() === String(mgIds.line) && keyed.name === "Toe of slope" && keyed.hidden === true && Math.hypot(keyed.cam[0] - moved.cam[0], keyed.cam[1] - moved.cam[1]) < 0.01 && /made tree/.test(keyed.focus), JSON.stringify({ moved, keyed }));

      // Clear all asks once, takes everything — the locked with the rest — and one undo brings it all back as it was kept
      const before = await kept();
      await page.click("#layers .mfoot button.clear");
      const asked = await S(() => ({ ask: document.querySelector("#layers .mfoot .ask")?.textContent, n: SBV2.tools.made().length }));
      await page.click("#layers .mfoot button.yes");
      await page.waitForTimeout(300);
      const cleared = await S(() => ({ n: SBV2.tools.made().length, said: document.getElementById("toast").textContent, hint: document.querySelector("#layers .hint")?.textContent ?? "", list: !!document.querySelector("#layers .made.tree") }));
      await page.click("#undo");
      await page.waitForTimeout(300);
      const after = await kept(), undid = await toastNow();
      const pink2 = await pink();
      check(mode, "Clear all asks once and takes everything, the locked with the rest; one undo brings all of it back with its colour, its lock and its folder", asked.ask === "Clear all 3 (1 locked)? Undo brings them back." && asked.n === 3 && cleared.n === 0 && cleared.said === "Cleared 3. Undo brings them back." && /Nothing yet/.test(cleared.hint) && !cleared.list && undid === "Undid: clear all 3 features" && JSON.stringify(after) === JSON.stringify(before) && after.find(m => m.id === mgIds.area).colour === "#FF6BD6" && after.find(m => m.id === mgIds.point).locked && after.every(m => m.folder === "Borrow study") && pink2 - pink0 > 300, JSON.stringify({ asked, cleared, undid, after }));

      // the store empty again, and the view, the panel and what the browser keeps as they were
      const mgEnd = await S(async w => {
        const E = SBV2.engine;
        E.work_clear(); E.work_load(window.__aside); SBV2.tools.touched();
        document.getElementById("card").hidden = true;
        document.activeElement?.blur?.();
        if (w.classes === null) localStorage.removeItem("sbv2.classes.v1"); else localStorage.setItem("sbv2.classes.v1", w.classes);
        if (w.folders === null) localStorage.removeItem("sbv2.made.v1"); else localStorage.setItem("sbv2.made.v1", w.folders);
        if (w.shut) document.getElementById("layersBtn").click();
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick();
        await SBV2.settled(60000);
        return { n: SBV2.tools.made().length - window.__asideN, tool: E.tool_state() };
      }, mgWas);
      check(mode, "what was made to try the list is cleared away", mgEnd.n === 0 && mgEnd.tool === "null", JSON.stringify(mgEnd));
    }

    // ---- the layers panel as a tool: a preset's layers are exactly its rule's, and Back restores what was on; one
    // layer alone and back; two layers that overlap put in another order, the upper one's card opened by a click where
    // they do; the legend on the view; a least height for the trees, in the picture, the counts and the table; and all
    // of it from the keyboard, on rows that are changed in place. (The layers, the view and what is kept: as found.)
    {
      const KEEPS = ["sbv2.layers.v2", "sbv2.sets.v1", "sbv2.layerback.v1", "sbv2.order.v2", "sbv2.trees.v1", "sbv2.legend.v1"];
      const LOTS = "design/gis_lots", PARCELS = "design/gis_parcels", OUS = "design/gis_ou";
      const lxWas = await S(async KEEPS => {
        const E = SBV2.engine, panel = document.getElementById("layers"), shut = panel.hidden;
        globalThis.__head("start");
        document.getElementById("card").hidden = true;
        const was = { shut, cam: Array.from(E.camera()), layers: JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity]), kept: KEEPS.map(k => localStorage.getItem(k)) };
        // from the usual layers, and no way back but what is made here
        SBV2.presets.usual();
        while (SBV2.presets.back()) { /* every step that was there */ }
        for (const l of JSON.parse(E.layers()).layers) if (!l.id.startsWith("mywork/")) E.set_layer(l.id, !!l.usual[0], l.usual[1]);
        SBV2.stream.onLayers();
        return was;
      }, KEEPS);
      const lxOn = () => S(() => JSON.parse(SBV2.engine.layers()).layers.filter(l => l.on).map(l => l.id));
      const lxRow = id => page.locator(`#layers label.row[data-layer="${id}"]`);
      const lxStand = () => S(() => { const p = document.querySelector("#legend .stand"); return p.hidden ? "" : [...p.children].filter(e => !e.hidden).map(e => e.textContent).join(" · "); });

      // a preset, by its button; the usual is not said, and what differs is, with the way back
      const lxStart = await lxOn(), lxQuiet = await lxStand();
      await page.click('#sets .chip:text-is("Water")');
      const lxRule = await S(() => JSON.parse(SBV2.engine.layers()).layers.map(l => l.id).filter(id => id === "base/place_names" || /^framework\/storm_/.test(id) || id === "framework/accum_streams" || id === "design/gis_water" || /^invest\/survey_survey_(pipe|wall)$/.test(id)));
      const lxWater = (await lxOn()).filter(id => !id.startsWith("mywork/")), lxSaid = await lxStand();
      const lxMine = (await lxOn()).filter(id => id.startsWith("mywork/")).join() === lxStart.filter(id => id.startsWith("mywork/")).join();
      const lxLit = await S(() => document.querySelector('#sets .chip[aria-pressed="true"]')?.textContent);
      check(mode, "a preset puts on exactly its rule's layers and leaves what the user has made; the list of what is on says so in a line, which was not there while the layers were the usual ones", lxQuiet === "" && lxRule.length === 8 && lxWater.join() === lxRule.join() && lxMine && lxLit === "Water" && lxSaid === "Water · Back · Opening map", `${lxWater.length} on · "${lxSaid}"`);

      // one of one's own, kept under a name; one row alone in its group; and back, a step at a time
      await page.click("#sets .save");
      await page.keyboard.type("Pond day"); await page.keyboard.press("Enter");
      const lxOwn = await S(() => ({ kept: JSON.parse(localStorage.getItem("sbv2.sets.v1") ?? "[]").map(s => [s.name, Object.keys(s.on).length]), chip: document.querySelector("#sets .own .chip")?.textContent, lit: document.querySelector("#sets .own .chip")?.getAttribute("aria-pressed"), focus: document.activeElement?.className }));
      await S(() => void globalThis.__row("framework/storm_cad"));
      await lxRow("framework/storm_cad").locator(".more").click();
      await page.click("#layers .reach .only");
      const lxAlone = await lxOn(), lxAloneSaid = await lxStand();
      await page.click("#legend .stand .back");
      const lxBack1 = await lxOn();
      await page.click("#legend .stand .back");
      const lxBack2 = await lxOn(), lxBackSaid = await lxStand();
      check(mode, "a layer shown alone puts the rest of its group off and nothing else; Back restores it exactly, and again to before the preset; one's own preset is kept under its name", lxOwn.kept.join() === "Pond day,8" && lxOwn.chip === "Pond day" && lxOwn.lit === "true" && /save/.test(lxOwn.focus) && lxAlone.join() === lxWater.concat(lxStart.filter(id => id.startsWith("mywork/"))).filter(id => !id.startsWith("framework/") || id === "framework/storm_cad").join() && /^Only Storm conduits/.test(lxAloneSaid) && lxBack1.filter(id => !id.startsWith("mywork/")).join() === lxWater.join() && lxBack2.join() === lxStart.join() && lxBackSaid === "", JSON.stringify({ lxOwn, alone: lxAlone.length, lxAloneSaid, back: lxBackSaid }));
      // moved by hand since, and the way back is gone
      await S(() => globalThis.__head("start"));
      await page.click('#sets .chip:text-is("Site as it stands")');
      await S(() => void globalThis.__row("framework/dus"));
      await lxRow("framework/dus").locator("input").click();
      const lxHand = await lxStand();
      const lxDiffer = await S(() => { const L = JSON.parse(SBV2.engine.layers()).layers.filter(l => !l.id.startsWith("mywork/")), on = L.filter(l => l.on && !l.usual[0]).length, off = L.filter(l => !l.on && l.usual[0]).length; return `${on} layer${on === 1 ? "" : "s"} on beyond the usual, ${off} of the usual off · Opening map`; });
      await page.click("#legend .stand .usual");
      await S(() => globalThis.__head("start"));
      await page.click("#sets .own .x");
      const lxUsual = await S(() => ({ on: JSON.parse(SBV2.engine.layers()).layers.every(l => l.id.startsWith("mywork/") || l.on === !!l.usual[0]), sets: localStorage.getItem("sbv2.sets.v1") }));
      check(mode, "a switch moved by hand drops the way back, and what is left is how the layers differ from the usual, with the way there", lxHand === lxDiffer && /^[1-9].*, [1-9]/.test(lxHand) && lxUsual.on && lxUsual.sets === "[]", `"${lxHand}" · ${JSON.stringify(lxUsual)}`);

      // the keyboard: Space on a switch works it and stays on it, a chunk landing meanwhile; the same row, the same box
      await S(ids => { for (const id of ids) SBV2.engine.set_layer(id, true, 1); SBV2.engine.set_layer("framework/dus", false, 1); SBV2.engine.set_layer("framework/piles", false, 1); SBV2.engine.set_layer("base/trees", false, 1); for (const id of ["base/buildings", "base/fences", "base/poles"]) SBV2.engine.set_layer(id, false, 1); SBV2.kick(); SBV2.stream.onLayers(); }, [LOTS, PARCELS]);
      await page.waitForFunction(ids => ids.every(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded), [LOTS, PARCELS], { timeout: 60000 });
      await S(LOTS => void globalThis.__row(LOTS), LOTS);
      await lxRow(LOTS).locator("input").focus();
      await S(LOTS => { window.__lx = document.activeElement; }, LOTS);
      await page.keyboard.press("Space");
      const lxK1 = await S(LOTS => ({ on: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === LOTS).on, same: document.activeElement === window.__lx && window.__lx.isConnected, name: window.__lx.getAttribute("aria-label"), role: window.__lx.getAttribute("role") }), LOTS);
      await S(() => SBV2.stream.onLayers());
      await page.keyboard.press("Space");
      await page.keyboard.press("Shift+Tab");
      const lxK2 = await S(LOTS => ({ on: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === LOTS).on, at: document.activeElement?.className, name: document.activeElement?.getAttribute("aria-label") }), LOTS);
      await page.keyboard.press("Enter");
      await page.keyboard.press("Tab"); await page.keyboard.press("Tab");
      const lxK3 = await S(() => ({ open: document.querySelector('#layers .more[aria-expanded="true"]')?.getAttribute("aria-label"), at: document.activeElement?.getAttribute("aria-label") }));
      const lxNameless = await S(() => [...document.querySelectorAll("#layers button, #layers input:not([hidden]), #layers select, #legend button")].filter(e => e.offsetParent && !(e.getAttribute("aria-label") || e.textContent.trim() || e.title || e.closest("label")?.textContent.trim())).map(e => e.outerHTML.slice(0, 80)));
      check(mode, "a switch worked by Space keeps the keyboard, whatever lands meanwhile; the stop before it is its “⋯”, which opens the slider after it; every control in the panel has a name", !lxK1.on && lxK1.same && lxK1.role === "switch" && /^Elem Colony lots/.test(lxK1.name) && lxK2.on && lxK2.at === "more" && lxK2.name === "More of Elem Colony lots" && lxK3.open === "More of Elem Colony lots" && lxK3.at === "Opacity of Elem Colony lots" && lxNameless.length === 0, JSON.stringify({ lxK1, lxK2, lxK3, lxNameless }));

      // a slider in the hand is not taken from it: a chunk lands in the middle of the drag, and it goes on
      const lxS = await S(() => { const r = document.querySelector('#layers .strip input[type="range"]'); r.scrollIntoView({ block: "center" }); window.__lx = r; const b = r.getBoundingClientRect(); return [b.left, b.top + b.height / 2, b.width]; });
      await page.mouse.move(lxS[0] + lxS[2] * 0.95, lxS[1]);
      await page.mouse.down();
      await page.mouse.move(lxS[0] + lxS[2] * 0.7, lxS[1], { steps: 3 });
      const lxMid = await S(LOTS => { SBV2.engine.set_layer("base/trees", true, 1); SBV2.stream.onLayers(); return { same: window.__lx.isConnected && document.querySelector('#layers .strip input[type="range"]') === window.__lx, v: Number(window.__lx.value) }; }, LOTS);
      await page.mouse.move(lxS[0] + lxS[2] * 0.4, lxS[1], { steps: 3 });
      await page.mouse.up();
      const lxEnd = await S(LOTS => ({ v: Number(window.__lx.value), o: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === LOTS).opacity }), LOTS);
      check(mode, "an opacity slider being dragged stays the slider being dragged when the panel changes under it", lxMid.same && lxEnd.v < lxMid.v - 15 && Math.abs(lxEnd.o * 100 - lxEnd.v) < 0.6, JSON.stringify({ lxMid, lxEnd }));

      // two layers that overlap: as shipped the later is over; the lots dragged… the parcels under them, a click opens the lot
      const lxAt = await S(async ([LOTS, PARCELS]) => {
        const E = SBV2.engine;
        E.set_layer(LOTS, true, 1); E.set_layer("base/trees", false, 1); SBV2.stream.onLayers();
        for (let i = 0; i < 32; i++) {
          const r = E.ring(LOTS, i); if (r.length < 8) continue;
          let x = 0, y = 0; for (let k = 0; k < r.length; k += 2) { x += r[k]; y += r[k + 1]; } x /= r.length / 2; y /= r.length / 2;
          E.fly(x, y, 0, 90, 260, 0); SBV2.kick(); await SBV2.settled(60000);
          const w = SBV2.canvas.clientWidth / 2, h = SBV2.canvas.clientHeight / 2, f = JSON.parse(E.pick_features(w, h));
          // (inside both, and on the line of neither)
          if (f.length === 2 && f.every(o => o.px === null) && f[0].layer === PARCELS && f[1].layer === LOTS) { const b = SBV2.canvas.getBoundingClientRect(); return { lot: i, at: [b.left + w, b.top + h] }; }
        }
        return null;
      }, [LOTS, PARCELS]);
      const lxClick = async () => { await S(() => { document.getElementById("card").hidden = true; }); await page.mouse.click(...lxAt.at); await page.waitForTimeout(250); return S(() => (document.getElementById("card").hidden ? "" : document.querySelector("#card header span")?.textContent ?? "")); };
      const lxList = () => S(() => [...document.querySelectorAll('#layers .row[data-layer^="design/gis_"]')].map(r => r.dataset.layer).filter(id => /_(lots|ou|parcels)$/.test(id)).map(id => id.slice(11)).join());
      const lxShip = lxAt ? await lxClick() : "no place";
      const lxShipList = await lxList();
      // the lots' row dragged up over the operable units': the heading is ordered now, and its top row is over the rest
      await lxRow(LOTS).scrollIntoViewIfNeeded();
      const lxFrom = await lxRow(LOTS).locator(".name").boundingBox(), lxTo = await lxRow(OUS).boundingBox();
      await page.mouse.move(lxFrom.x + 20, lxFrom.y + lxFrom.height / 2);
      await page.mouse.down();
      await page.mouse.move(lxFrom.x + 20, lxFrom.y - 6, { steps: 2 });
      await page.mouse.move(lxFrom.x + 20, lxTo.y + 4, { steps: 3 });
      const lxLine = await S(() => document.querySelector("#layers .row.over")?.dataset.layer);
      await page.mouse.up();
      await page.waitForTimeout(150);
      const lxDragList = await lxList(), lxDrag = lxAt ? await lxClick() : "";
      const lxTold = await S(() => ({ said: document.querySelector("#layers .order")?.textContent, on: JSON.parse(SBV2.engine.layers()).layers.filter(l => /_(lots|parcels)$/.test(l.id) && l.on).length, kept: Object.keys(JSON.parse(localStorage.getItem("sbv2.order.v2") ?? "{}")) }));
      // and from the keyboard, the row keeping it
      await lxRow(LOTS).locator("input").focus();
      await page.keyboard.press("Alt+ArrowDown"); await page.keyboard.press("Alt+ArrowDown");
      const lxKeyList = await lxList(), lxKeyAt = await S(() => document.activeElement?.closest(".row")?.dataset.layer), lxKey = lxAt ? await lxClick() : "";
      await page.click("#layers .order button");
      const lxShipped = { list: await lxList(), card: lxAt ? await lxClick() : "", kept: await S(() => localStorage.getItem("sbv2.order.v2")), line: await S(() => !!document.querySelector("#layers .order")) };
      check(mode, "a row dragged over its neighbour orders its heading, and a click where two layers overlap opens the upper one's card; Alt+↓ twice puts it under again, the keyboard still on it; As shipped gives the first order back", !!lxAt && /parcels/i.test(lxShip) && lxShipList === "ou,lots,parcels" && lxLine === OUS && lxDragList === "lots,ou,parcels" && /lots/i.test(lxDrag) && /top row is drawn over the rest/.test(lxTold.said) && lxTold.on === 2 && lxTold.kept.join() === "areas/lots" && lxKeyList === "ou,parcels,lots" && lxKeyAt === LOTS && /parcels/i.test(lxKey) && lxShipped.list === "ou,lots,parcels" && /parcels/i.test(lxShipped.card) && lxShipped.kept === null && !lxShipped.line, JSON.stringify({ lxAt, lxShip, lxLine, lxDragList, lxDrag, lxTold, lxKeyList, lxKeyAt, lxKey, lxShipped }));

      // the legend on the view: the layers that are on and have something to say, no others; glass to the pointer but for its heading
      await S(() => { document.getElementById("card").hidden = true; const E = SBV2.engine; for (const id of ["framework/dus", "framework/accum_raster", "framework/storm_nodes", "base/trees", "base/place_names", "design/sheet_c_106"]) E.set_layer(id, true, 1); SBV2.kick(); SBV2.stream.onLayers(); });
      await page.waitForFunction(() => JSON.parse(SBV2.engine.layers()).layers.filter(l => l.on).every(l => l.loaded && l.values?.arrived !== false && l.picture !== false), null, { timeout: 60000 });
      await S(() => { SBV2.engine.fly(6373929, 2127877, 0, 90, 2600, 0); SBV2.kick(); return SBV2.settled(60000); });
      // (over the place the most ground drains through)
      await S(() => SBV2.stream.onLayers());
      const lxLeg = await S(() => {
        const card = document.getElementById("legend"), b = card.getBoundingClientRect(), bar = document.getElementById("status").getBoundingClientRect();
        const want = JSON.parse(SBV2.engine.layers()).layers.filter(l => l.on && !/^base\/(place_names|trees|buildings|fences|poles)$/.test(l.id) && l.id !== "mywork/features" && l.picture === null && l.trees === null && l.solids === null && (l.values || l.classes.some(c => c.stroke || c.fill || c.point))).map(l => l.id);
        const got = [...card.querySelectorAll(".lay")].map(l => l.dataset.layer), also = [...card.querySelectorAll(".also [data-layer]")].map(l => l.dataset.layer), hidden = [...card.querySelectorAll(".lay")].filter(l => l.hidden).length;
        const du = [...card.querySelectorAll('.lay[data-layer="framework/dus"] .key span')].map(k => [k.textContent, k.dataset.colour]);
        const classes = JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "framework/dus").classes.map(c => [c.name, c.stroke.color.toLowerCase()]);
        const head = card.querySelector("button").getBoundingClientRect(), on = (x, y) => document.elementFromPoint(x, y);
        return { want, got, also, hidden, du, classes, head: card.querySelector("button").contains(on(head.left + 20, head.top + 8)), above: b.bottom <= bar.top, clear: b.left >= document.getElementById("layers").getBoundingClientRect().right };
      });
      await S(() => void globalThis.__row("framework/accum_raster"));
      const lxC = await S(() => { const r = SBV2.canvas.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
      await page.mouse.move(lxC[0] + 40, lxC[1] + 20); await page.mouse.move(...lxC); await page.waitForTimeout(400);
      const lxMark = await S(() => { const m = p => { const e = document.querySelector(`${p} .scale[data-layer="framework/accum_raster"] .mark`); return e && !e.hidden ? e.style.left : null; }; return [m("#legend"), m("#layers")]; });
      await page.click("#legend > button");
      const lxFold = await S(() => ({ open: document.querySelector("#legend > button").getAttribute("aria-expanded"), rows: document.querySelector("#legend .body").offsetHeight, kept: localStorage.getItem("sbv2.legend.v1") }));
      await page.click("#legend > button");
      check(mode, "the legend on the view has exactly the layers that are on and have something to say, each class in its colour, its scale marked at the pointer as the panel's is; a sheet, which explains itself, is listed with no legend; and its heading folds it", lxLeg.got.join() === lxLeg.want.join() && lxLeg.got.length >= 5 && !lxLeg.got.includes("design/sheet_c_106") && lxLeg.also.join() === "design/sheet_c_106" && !lxLeg.got.includes("base/place_names") && JSON.stringify(lxLeg.du) === JSON.stringify(lxLeg.classes) && lxLeg.head && lxLeg.above && lxLeg.clear && lxMark[0] !== null && parseFloat(lxMark[0]) > 50 && lxMark[0] === lxMark[1] && lxFold.open === "false" && lxFold.rows === 0 && lxFold.kept === "shut", JSON.stringify({ ...lxLeg, lxMark, lxFold }));

      // the trees of 40 ft and over: what the engine draws is what the table counts, and what the CSV holds
      await S(() => { const E = SBV2.engine; for (const l of JSON.parse(E.layers()).layers) if (!l.id.startsWith("mywork/")) E.set_layer(l.id, l.id === "base/trees", 1); SBV2.stream.onLayers(); });
      const lxTrees = await S(async () => {
        const E = SBV2.engine;
        // the whole site from the south, so that every tree is in view
        E.fly(6372950, 2127250, 0, 35, 22000, 0); SBV2.kick(); await SBV2.settled(60000);
        const drawn = () => { E.redraw(); const s = E.frame(performance.now()); return [s[16], s[17], s[3]]; };
        // the pack's own table, read here: x y z h (steps of a tenth of a foot), r, form, colour, which survey
        const b = new DataView((await SBV2.stream.fetchChunk("t/trees")).slice().buffer), n = b.getUint32(4, true), want = [0, 0, 0];
        for (let i = 0; i < n; i++) if (b.getUint16(28 + i * 14 + 6, true) >= 400) want[b.getUint8(28 + i * 14 + 9)]++;
        const all = drawn();
        globalThis.__row("base/trees");
        if (document.querySelector('#layers .row[data-layer="base/trees"] .more').getAttribute("aria-expanded") !== "true") document.querySelector('#layers .row[data-layer="base/trees"] .more').click();
        const r = document.querySelector("#layers .trees input[type=range]");
        r.value = "40"; r.dispatchEvent(new Event("input", { bubbles: true }));
        await SBV2.settled(60000);
        const tall = drawn();
        return { n, want, all, tall, row: document.querySelector('#layers .row[data-layer="base/trees"] em').textContent, said: document.querySelector("#layers .trees output").textContent, forms: document.querySelector("#layers .trees .forms").textContent, kept: localStorage.getItem("sbv2.trees.v1") };
      });
      const [lxDl] = await Promise.all([page.waitForEvent("download", { timeout: 60000 }), page.click("#layers .trees .here")]);
      const lxCsv = fs.readFileSync(await savedAt(lxDl), "utf8").trim().split(/\r?\n/);
      const lxHead = lxCsv[0].split(","), lxCells = lxCsv.slice(1).map(l => l.match(/("[^"]*"|[^,]*)(,|$)/g).map(c => c.replace(/,$/, "").replace(/"/g, "")));
      const lxSum = lxTrees.want.reduce((a, b) => a + b, 0), lxBy = f => lxCells.filter(c => c[5] === f).length, lxN = v => v.toLocaleString("en-US");
      // a tree under it is not there for the pointer either; every tree again, and it is
      const lxPick = await S(async () => {
        const E = SBV2.engine, b = new DataView((await SBV2.stream.fetchChunk("t/trees")).slice().buffer), n = b.getUint32(4, true), x0 = b.getFloat64(8, true), y0 = b.getFloat64(16, true);
        let at = null; for (let i = 0; i < n && !at; i++) { const h = b.getUint16(28 + i * 14 + 6, true) / 10; if (h > 30 && h < 38) at = [x0 + b.getUint16(28 + i * 14, true) / 2, y0 + b.getUint16(28 + i * 14 + 2, true) / 2]; }
        E.fly(at[0], at[1], 0, 60, 300, 0); SBV2.kick(); await SBV2.settled(60000);
        const w = SBV2.canvas.clientWidth / 2, h = SBV2.canvas.clientHeight / 2, tree = () => JSON.parse(E.pick_features(w, h)).find(f => f.tree)?.tree.height_ft ?? null;
        const hid = tree(); SBV2.trees.setLeast(0); const shown = tree();
        return { hid, shown, kept: localStorage.getItem("sbv2.trees.v1"), row: document.querySelector('#layers .row[data-layer="base/trees"] em').textContent };
      });
      check(mode, "with a least height of 40 ft the engine draws exactly the table's trees of 40 ft and over, the row and the counts by form say them, and the CSV has a row for each; one under it is not picked", lxTrees.n > 24000 && lxTrees.all[0] === lxTrees.n && lxTrees.tall[0] === lxSum && lxTrees.tall[1] < lxTrees.all[1] && lxTrees.row === `≥ 40 ft · ${lxN(lxSum)}` && lxTrees.said === `≥ 40 ft · ${lxN(lxSum)} of ${lxN(lxTrees.n)}` && lxTrees.forms === `${lxN(lxTrees.want[0])} broadleaf · ${lxN(lxTrees.want[1])} conifer · ${lxN(lxTrees.want[2])} brush` && lxTrees.kept === "40" && lxHead.join() === "id,easting_ft,northing_ft,height_ft,crown_diameter_ft,form,ground_elev_ft,source" && lxCells.length === lxSum && lxCells.every(c => Number(c[3]) >= 40 && c.length >= 8) && [lxBy("broadleaf"), lxBy("conifer"), lxBy("brush")].join() === lxTrees.want.join() && lxCells.every(c => /lidar/.test(c[7])) && !(lxPick.hid !== null && lxPick.hid < 40) && lxPick.shown !== null && lxPick.kept === null && lxPick.row === lxN(lxTrees.n), JSON.stringify({ ...lxTrees, csv: [lxDl.suggestedFilename(), lxCells.length, lxCsv[1]], lxPick }));

      // as it was found
      const lxDone = await S(async ([w, KEEPS]) => {
        const E = SBV2.engine;
        for (const [id, on, o] of w.layers) E.set_layer(id, on, o);
        SBV2.stream.onLayers();
        while (document.querySelector('#layers .more[aria-expanded="true"]')) document.querySelector('#layers .more[aria-expanded="true"]').click();
        KEEPS.forEach((k, i) => (w.kept[i] === null ? localStorage.removeItem(k) : localStorage.setItem(k, w.kept[i])));
        document.getElementById("card").hidden = true;
        document.activeElement?.blur?.();
        delete window.__lx;
        if (w.shut) document.getElementById("layersBtn").click();
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick();
        await SBV2.settled(60000);
        return JSON.stringify(JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity])) === JSON.stringify(w.layers);
      }, [lxWas, KEEPS]);
      check(mode, "and the layers are left as they were found", lxDone, "");
    }

    // ---- a layer's classes, one at a time: a layer of the CAD is found by one of EA's own layer names, and that class
    // is put away, shown alone, given another colour and brought back from the legend; what is put away is not picked
    {
      const ID = "design/cad_storm";
      const cls0 = await S(async ID => {
        localStorage.removeItem("sbv2.classes.v1");
        const E = SBV2.engine, row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
        const was = { cam: Array.from(E.camera()), on: row().on };
        E.set_layer(ID, true, 1); SBV2.kick();
        for (let k = 0; k < 400 && !row().loaded; k++) await new Promise(r => setTimeout(r, 50));
        E.fly_to_layer(ID, 0); SBV2.kick();
        await SBV2.settled(60000);
        // magenta on the view: a colour nothing of the site is drawn in
        const magenta = () => { const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height; const g = c.getContext("2d"); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0); const d = g.getImageData(0, 0, c.width, c.height).data; let n = 0, at = null; for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] < 90 && d[i + 2] > 200) { n++; at ??= [((i / 4) % c.width) * SBV2.canvas.clientWidth / c.width, Math.floor(i / 4 / c.width) * SBV2.canvas.clientHeight / c.height]; } return { n, at }; };
        const names = row().classes.map(c => c.name);
        const none = magenta().n;
        // the class that is on this view: the one that turns it magenta
        let which = -1, lit = null;
        for (let i = 0; i < names.length && which < 0; i++) { E.set_class(ID, i, true, "#ff00ff"); const m = magenta(); if (m.n > 20) { which = i; lit = m; } else E.set_class(ID, i, true, ""); }
        const picked = at => JSON.parse(E.pick_features(at[0], at[1])).filter(f => f.layer === ID).length;
        // (how many of the layer's features are picked at a pixel of the line: another class's may lie within reach of it too)
        const hitBefore = lit ? picked(lit.at) : null;
        E.set_class(ID, which, false, "#ff00ff");
        const away = magenta().n, hitAway = lit ? picked(lit.at) : null, state = row();
        E.set_class(ID, which, true, "");
        const back = magenta().n, hitBack = lit ? picked(lit.at) : null;
        return { was, names, none, which, lit: lit?.n ?? 0, away, back, hitBefore, hitAway, hitBack, awayList: state.away, tints: state.tints, bad: E.set_class(ID, 99, false, "") || E.set_class("no/such", 0, false, "") };
      }, ID);
      // from the legend: the layer found by a class's name, the class lit; a click puts it away and it is remembered by name
      const name = cls0.names[cls0.which] ?? "";
      await ask(name.toLowerCase());
      await page.keyboard.press("Enter");
      await page.waitForTimeout(250);
      const nth = `#layers .key[data-layer="${ID}"] button:nth-of-type(${cls0.which + 1})`;
      const found = await S(([ID, nth]) => ({ keys: [...document.querySelectorAll("#layers .key")].filter(k => k.querySelector(".hit")).map(k => k.dataset.layer), hit: [...document.querySelectorAll(`#layers .key[data-layer="${ID}"] button.hit`)].map(b => b.textContent), title: document.querySelector(nth)?.title ?? "" }), [ID, nth]);
      await page.click(nth);
      await page.waitForTimeout(150);
      const off = await S(([ID, nth]) => ({ away: JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === ID).away, kept: JSON.parse(localStorage.getItem("sbv2.classes.v1") ?? "{}")[ID], pressed: document.querySelector(nth).getAttribute("aria-pressed") }), [ID, nth]);
      await page.click(nth);
      await page.click(nth, { modifiers: ["Shift"] });
      await page.waitForTimeout(150);
      const solo = await S(ID => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === ID).away, ID);
      await page.click(`#layers .key[data-layer="${ID}"] button.all`);
      await page.waitForTimeout(150);
      const end = await S(async ([ID, was]) => { const E = SBV2.engine, l = JSON.parse(E.layers()).layers.find(l => l.id === ID); const out = { away: l.away, tints: l.tints, kept: localStorage.getItem("sbv2.classes.v1"), all: !!document.querySelector(`#layers .key[data-layer="${ID}"] button.all`) }; E.set_layer(ID, was.on, 1); E.fly(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5], 0); SBV2.kick(); await SBV2.settled(60000); return out; }, [ID, cls0.was]);
      await S(() => document.activeElement?.blur?.());
      check(mode, "a class of a layer is drawn in another colour, put away and brought back: put away it is neither drawn nor picked", cls0.names.length === 5 && cls0.none === 0 && cls0.which >= 0 && cls0.lit > 20 && cls0.away === 0 && cls0.back === 0 && cls0.hitBefore > 0 && cls0.hitAway < cls0.hitBefore && cls0.hitBack === cls0.hitBefore && cls0.awayList.join() === String(cls0.which) && cls0.tints.length === 1 && !cls0.bad, JSON.stringify({ ...cls0, was: undefined }));
      check(mode, "a layer of the CAD is found by one of EA's own layer names; its legend puts that class away with a click (remembered by name), shows it alone with Shift, and puts all as drawn", found.keys.join() === ID && found.hit.includes(name) && /click: put away · Shift-click: only this · Alt-click: another colour/.test(found.title) && off.away.join() === String(cls0.which) && off.kept?.away.join() === name && off.pressed === "false" && solo.length === cls0.names.length - 1 && !solo.includes(cls0.which) && end.away.length === 0 && end.tints.length === 0 && end.kept === "{}" && !end.all, `${name}: ${JSON.stringify(found)} ${JSON.stringify(off)} solo ${solo} ${JSON.stringify(end)}`);
    }

    // ---- an area's volume against each of the current app's bases: the memo's perimeter TIN, a best-fit
    // plane, the lowest rim point, a fixed elevation; the range its edge and the lidar give it; the cut/fill map
    {
      // Pile 1 as traced from Fig 2, drawn as an area of the user's own: the numbers are the current app's for that ring
      const volSet = await S(async () => {
        const E = SBV2.engine;
        const RING = [6371601, 2129049.3, 6371564.5, 2129063.2, 6371561.5, 2129067.7, 6371558.5, 2129065.7, 6371552.8, 2129069.5, 6371552.3, 2129081.5, 6371555.8, 2129087.5, 6371549.3, 2129097.5, 6371559.2, 2129128, 6371562.5, 2129130.7, 6371611.5, 2129129.2, 6371640.9, 2129127.8, 6371650.4, 2129124.8, 6371657.2, 2129110, 6371647.7, 2129091.5, 6371651.2, 2129066, 6371647.2, 2129053, 6371641.5, 2129049.8, 6371601, 2129049.3];
        const layers = JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity]);
        window.__vol = { layers, cam: Array.from(E.camera()), n: SBV2.tools.made().length };
        // nothing else under the pointer: every other layer off while the area is asked about
        for (const [id] of layers) if (id !== "mywork/features") E.set_layer(id, false, 1);
        E.set_layer("mywork/features", true, 1);
        const id = E.work_add("area", new Float64Array(RING), "Pile by base");
        SBV2.tools.touched();
        E.fly(6371600, 2129090, 0, 90, 420, 0); SBV2.kick(); await SBV2.settled(60000);
        const r = SBV2.canvas.getBoundingClientRect();
        return { id, at: [r.left + r.width / 2, r.top + r.height / 2] };
      });
      const openVol = async () => {
        await page.mouse.click(volSet.at[0], volSet.at[1]);
        await page.waitForFunction(() => [...document.querySelectorAll("#card .acts button")].some(b => b.textContent === "Volume"), null, { timeout: 10000 }).catch(() => {});
        await S(() => [...document.querySelectorAll("#card .acts button")].find(b => b.textContent === "Volume")?.click());
        await page.waitForFunction(() => !!document.querySelector("#card .vol select"), null, { timeout: 60000 }).catch(() => {});
      };
      await openVol();
      const vol = await S(async () => {
        const E = SBV2.engine, wait = ms => new Promise(r => setTimeout(r, ms));
        const rows = () => Object.fromEntries([...document.querySelectorAll("#card > dl > dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent]));
        const pick = document.querySelector("#card .vol select"), z = document.querySelector("#card .vol input[type=number]");
        const until = async (f, n = 600) => { for (let k = 0; k < n && !f(); k++) await wait(100); return f(); };
        const out = { tin: rows(), base: pick?.value, opts: [...(pick?.querySelectorAll(":scope > option") ?? [])].map(o => o.textContent) };
        const to = async (v, label) => { pick.value = v; pick.dispatchEvent(new Event("change")); await until(() => rows()["Base"] === label); return rows(); };
        out.plane = await to("plane", "best-fit plane");
        out.lowest = await to("lowest", "lowest rim (1,386.6 ft)");
        pick.value = "fixed"; pick.dispatchEvent(new Event("change"));
        out.zShown = !z.closest("label").hidden;
        z.value = "1444"; z.dispatchEvent(new Event("change"));
        await until(() => rows()["Base"] === "fixed 1,444.0 ft");
        out.fixed = rows();
        out.back = await to("tin", undefined);
        out.notes = [...document.querySelectorAll("#card .note")].map(n => n.textContent).filter(t => /planning-level/.test(t)).length;
        // the range: one job, on demand
        document.querySelector("#card .vol button").click();
        await until(() => !!document.querySelector("#card .vrange dl"));
        out.range = { said: document.querySelector("#card .vrange .rhead")?.textContent, rows: Object.fromEntries([...document.querySelectorAll("#card .vrange dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), note: document.querySelector("#card .vrange .note")?.textContent, bases: document.querySelector("#card .vrange details summary")?.textContent };
        // the cut/fill map: on the view while asked for, read under the pointer
        const reads = (x, y) => JSON.parse(E.values_at(x, y) || "[]").find(v => v.layer === "mywork/water") ?? null;
        const box = document.querySelector("#card .vol .map input");
        out.mapBefore = reads(6371600, 2129090);
        box.checked = true; box.dispatchEvent(new Event("change"));
        await until(() => !!reads(6371600, 2129090));
        out.map = { at: reads(6371600, 2129090), outside: reads(6371700, 2129200), legend: [...document.querySelectorAll("#card .vlegend .ticks span")].map(s => s.textContent), unit: document.querySelector("#card .vlegend .unit")?.textContent };
        box.checked = false; box.dispatchEvent(new Event("change"));
        out.mapOff = reads(6371600, 2129090);
        // on again, and the card closed: gone with it
        box.checked = true; box.dispatchEvent(new Event("change"));
        await until(() => !!reads(6371600, 2129090));
        out.mapAgain = !!reads(6371600, 2129090);
        // the base chosen is kept for the visit: plane, closed, reopened
        await to("plane", "best-fit plane");
        document.querySelector("#card header .close").click();
        await wait(100);
        out.mapClosed = reads(6371600, 2129090);
        return out;
      });
      await openVol();
      const kept = await S(async () => {
        const wait = ms => new Promise(r => setTimeout(r, ms));
        for (let k = 0; k < 600 && ![...document.querySelectorAll("#card > dl > dt")].some(dt => dt.textContent === "Base"); k++) await wait(100);
        const out = { base: document.querySelector("#card .vol select")?.value, row: [...document.querySelectorAll("#card > dl > dt")].find(dt => dt.textContent === "Base")?.nextElementSibling.textContent };
        // and everything as it was found
        const E = SBV2.engine, w = window.__vol;
        document.querySelector("#card header .close")?.click();
        for (let k = 0; k < 3 && SBV2.tools.made().length > w.n; k++) E.work_undo();
        SBV2.tools.touched();
        for (const [id, on, op] of w.layers) E.set_layer(id, on, op);
        E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick(); await SBV2.settled(60000);
        out.left = SBV2.tools.made().length - w.n;
        out.layersBack = JSON.stringify(JSON.parse(E.layers()).layers.map(l => [l.id, l.on, l.opacity])) === JSON.stringify(w.layers);
        delete window.__vol;
        return out;
      });
      const r3 = o => o ? [o["Standing above its edge"] ?? o["Standing above the base"], o["Lying below its edge"] ?? o["Lying below the base"], o["Net"]].join(" / ") : "";
      check(mode, "an area's volume by the perimeter TIN is what it was: Pile 1 as traced, 280 above its edge, 330 below, -48 net", vol.base === "tin" && r3(vol.tin) === "280 cu yd / 330 cu yd / -48 cu yd" && !("Base" in vol.tin) && vol.opts.join("|") === "perimeter TIN (memo)|best-fit plane|lowest rim point|fixed elevation…", `${r3(vol.tin)} · ${vol.opts.join(", ")}`);
      check(mode, "each other base restates the rows in the current app's numbers: plane 330 / 300 / 22, lowest rim (1,386.6 ft) 1,100 / 62 / 1,100, and back to the TIN", r3(vol.plane) === "330 cu yd / 300 cu yd / 22 cu yd" && vol.plane["Base"] === "best-fit plane" && r3(vol.lowest) === "1,100 cu yd / 62 cu yd / 1,100 cu yd" && vol.lowest["Base"] === "lowest rim (1,386.6 ft)" && r3(vol.back) === r3(vol.tin) && !("Base" in vol.back) && vol.notes === 1, `${r3(vol.plane)} · ${r3(vol.lowest)} · ${r3(vol.back)} · ${vol.notes} planning-level note`);
      check(mode, "a fixed base above all the ground puts all of it below the base and nothing above (the current app's cut): 14,000 cu yd", vol.zShown && r3(vol.fixed) === "0 cu yd / 14,000 cu yd / -14,000 cu yd" && vol.fixed["Base"] === "fixed 1,444.0 ft", `${r3(vol.fixed)} · ${vol.fixed["Base"]}`);
      check(mode, "the range is what moves the volume — its edge in and out, the lidar's tenth of a foot — with the five bases folded beside it", vol.range.said === "What the volume may be out by" && /^\d+ – \d+ cu yd · as traced 280$/.test(vol.range.rows["Range, above"] ?? "") && /as traced 330$/.test(vol.range.rows["Range, below"] ?? "") && vol.range.rows["Edge as traced"] === "280 above · 330 below" && /above · .* below$/.test(vol.range.rows["Edge 3 ft in"] ?? "") && /^±\d+ cu yd$/.test(vol.range.rows["Lidar ±0.1 ft over it"] ?? "") && vol.range.bases === "5 base surfaces" && vol.range.rows["Across them"] === "280 – 1,100 cu yd · best 280" && vol.range.rows["perimeter TIN (memo method)"] === "280 cu yd" && vol.range.rows["best-fit plane"] === "330 cu yd" && vol.range.rows["lowest rim point"] === "1,100 cu yd" && Object.keys(vol.range.rows).length === 14 && /edge moved in and out/.test(vol.range.note ?? ""), JSON.stringify(vol.range.rows));
      check(mode, "the cut/fill map is on the view while asked for, read under the pointer in feet above the base, and gone when put away and when the card closes", vol.mapBefore === null && vol.map.at?.unit === "ft above the base" && vol.map.at.exact === true && Math.abs(vol.map.at.value) < 9 && vol.map.outside === null && vol.map.legend.length === 5 && /ft above the base/.test(vol.map.unit ?? "") && vol.mapOff === null && vol.mapAgain && vol.mapClosed === null, JSON.stringify(vol.map) + ` · off ${vol.mapOff} · closed ${vol.mapClosed}`);
      check(mode, "the base chosen is kept for the area for the visit, and the store, layers and view are left as they were", kept.base === "plane" && kept.row === "best-fit plane" && kept.left === 0 && kept.layersBack, JSON.stringify(kept));
      // an outline that crosses itself has no one area: the card says so in place of a number, and a volume of it is refused in the same words
      const tie = await S(async () => {
        const E = SBV2.engine, id = E.work_add("area", new Float64Array([6371300, 2129000, 6371500, 2129200, 6371500, 2129000, 6371300, 2129200]), "Bow-tie");
        const f = JSON.parse(E.work()).find(m => m.id === id);
        const csv = E.work_export("csv").split("\n").find(l => l.startsWith("Bow-tie "));
        E.work_undo();
        SBV2.tools.touched();
        return { row: f.rows[0], n: f.rows.length, csv };
      });
      check(mode, "an outline that crosses itself is said to on its card, in place of an area, and has none in the table", tie.row?.[0] === "Area" && tie.row[1] === "none: its outline crosses itself at E 6,371,400, N 2,129,100" && /^Bow-tie \d+,area,(?:[^,]*,){4},,/.test(tie.csv ?? ""), JSON.stringify(tie));
    }

    // ---- a drawing sheet laid out flat: every sheet of the set, whole, in a panel of its own; with a tool in hand a
    // click on a plan is that tool's click on the ground, and a click where the sheet is no place is refused in words
    const flat0 = await S(async () => {
      const list = await SBV2.sheets.list();
      const n0 = SBV2.tools.made().length;
      const ok = await SBV2.sheets.open("design/sheet_c_106");
      await new Promise(r => setTimeout(r, 300));
      const r = document.querySelector("#sheet .pane").getBoundingClientRect();
      return { n0, ok, n: list.length, placed: list.filter(s => s.affine || s.viewports.length).length, two: list.filter(s => s.viewports.length > 1).map(s => s.id), said: SBV2.sheets.said(), options: document.querySelectorAll("#sheet select option").length, lines: document.querySelectorAll("#sheet svg polyline").length, pane: [r.left, r.top, r.width, r.height], what: document.querySelector("#sheet .what").textContent };
    });
    {
      const [px, py, pw, ph] = flat0.pane;
      await page.mouse.move(px + pw / 2, py + ph / 2);
      for (let i = 0; i < 6; i++) await page.mouse.wheel(0, -240);
      await page.waitForTimeout(200);
      // (keys are the tools' only while nothing that is typed in has them)
      await S(() => document.activeElement?.blur?.());
      await page.keyboard.press("d");
      const A = [px + pw * 0.35, py + ph * 0.4], B = [px + pw * 0.65, py + ph * 0.6];
      const ends = await S(([a, b]) => [SBV2.sheets.worldAt(a[0], a[1]), SBV2.sheets.worldAt(b[0], b[1]), SBV2.sheets.said().k], [[A[0] - px, A[1] - py], [B[0] - px, B[1] - py]]);
      await page.mouse.click(...A); await page.mouse.move(B[0] - 20, B[1]); await page.mouse.click(...B);
      await page.keyboard.press("Enter"); await page.keyboard.press("Escape");
      await page.waitForTimeout(200);
      const flat = await S(async ({ n0, ends }) => {
        const made = SBV2.tools.made().slice(n0);
        const want = Math.hypot(ends[0][0] - ends[1][0], ends[0][1] - ends[1][1]);
        const drawn = document.querySelectorAll("#sheet svg polyline").length;
        // a sheet of two plans, by its number, from the panel's own list
        const sel = document.querySelector("#sheet select");
        sel.value = "C-202"; sel.dispatchEvent(new Event("change"));
        for (let k = 0; k < 200 && SBV2.sheets.said().id !== "C-202"; k++) await new Promise(r => setTimeout(r, 50));
        await new Promise(r => setTimeout(r, 200));
        const two = SBV2.sheets.said(), what2 = document.querySelector("#sheet .what").textContent;
        const r = document.querySelector("#sheet .pane").getBoundingClientRect();
        // its title block, at the right of the sheet: no place on the ground
        const off = [(r.width - 4200 * two.k) / 2 + 4100 * two.k, r.height / 2];
        return { made: made.map(m => [m.kind, m.rows[0]?.[1]]), want, drawn, two, what2, off, offWorld: SBV2.sheets.worldAt(off[0], off[1]), on: SBV2.sheets.worldAt((r.width - 4200 * two.k) / 2 + 900 * two.k, (r.height - 2800 * two.k) / 2 + 700 * two.k), pane: [r.left, r.top], go: !document.querySelector("#sheet .go").hidden };
      }, { n0: flat0.n0, ends });
      await page.keyboard.press("d");
      await page.mouse.click(flat.pane[0] + flat.off[0], flat.pane[1] + flat.off[1]);
      await page.waitForTimeout(150);
      const refused = await S(async () => {
        const toast = () => document.getElementById("toast").textContent;
        const offSaid = toast();
        // a sheet of details lies nowhere: it is read, and a tool's click on it is refused
        await SBV2.sheets.open("C-501");
        await new Promise(r => setTimeout(r, 200));
        const r = document.querySelector("#sheet .pane").getBoundingClientRect();
        return { offSaid, details: SBV2.sheets.said(), what: document.querySelector("#sheet .what").textContent, go: !document.querySelector("#sheet .go").hidden, at: [r.left + r.width / 2, r.top + r.height / 2] };
      });
      await page.mouse.click(...refused.at);
      await page.waitForTimeout(150);
      const end = await S(async n0 => {
        const said = document.getElementById("toast").textContent;
        const n = SBV2.tools.made().length - n0;
        document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
        return { said, n };
      }, flat0.n0);
      await page.keyboard.press("Escape"); await page.keyboard.press("Escape");
      const shut = await S(async n0 => { await new Promise(r => setTimeout(r, 100)); const open = SBV2.sheets.said().open; SBV2.sheets.close(); for (let k = 0; k < 3 && SBV2.tools.made().length > n0; k++) SBV2.engine.work_undo(); return { open, left: SBV2.tools.made().length - n0 }; }, flat0.n0);
      check(mode, "a drawing sheet is laid out flat, whole: all twenty of the set, each with how its pixels are places on the ground", flat0.ok && flat0.n === 20 && flat0.placed === 14 && flat0.two.join() === "C-202" && flat0.options === 20 && flat0.said.id === "C-106" && flat0.said.size.join() === "4200,2800" && flat0.said.placed && /ft to a pixel/.test(flat0.what) && flat.go, `${flat0.n} sheets, ${flat0.placed} placed; ${JSON.stringify(flat0.said)}; "${flat0.what}"`);
      check(mode, "with a tool in hand a click on a sheet's plan is that click on the ground: a distance measured on the sheet is the distance between the two places, and is drawn back over it", ends[2] > flat0.said.k * 4 && flat.made.length === 1 && flat.made[0][0] === "distance" && Math.abs(parseFloat(flat.made[0][1]) - flat.want) <= 0.06 && flat.drawn === flat0.lines + 1, `${JSON.stringify(flat.made)} for ${flat.want.toFixed(2)} ft at ${ends[2].toFixed(2)} px to a pixel`);
      check(mode, "a sheet of two plans reads a pixel through the plan it falls in, and its title block is no place: a click there, or on a sheet of details, is refused in words", flat.two.plans === 2 && /2 plans/.test(flat.what2) && flat.offWorld === null && Array.isArray(flat.on) && /^That is off the plan/.test(refused.offSaid) && !refused.details.placed && refused.details.id === "C-501" && /not placed on the ground/.test(refused.what) && !refused.go && /^C-501 lies nowhere on the ground/.test(end.said) && end.n === 1 && !shut.open && shut.left === 0, `"${flat.what2}"; "${refused.offSaid}"; "${refused.what}"; "${end.said}"; open ${shut.open}`);
    }

    // ---- the view under the hand: at rest nothing is drawn; the ground follows a drag, the wheel zooms about the pointer, plan to 3D and back is one camera

    // an idle view draws nothing (once what was done to it last has been drawn)
    await S(() => SBV2.settled()); await page.waitForTimeout(600); await S(() => SBV2.settled());
    const f0 = await S(() => SBV2.frames);
    await page.waitForTimeout(1500);
    const f1 = await S(() => SBV2.frames);
    check(mode, "an idle view draws no frame", f1 === f0, `${f1 - f0} frames in 1.5 s`);

    // the ground follows the hand (slowly, and held before release: no coasting)
    const A = [700, 300], B = [860, 420];
    const under = p => page.evaluate(p => Array.from(SBV2.engine.pick(p[0], p[1])), p);
    const g0 = await under(A);
    await page.mouse.move(...A);
    await page.mouse.down();
    await page.mouse.move((A[0] + B[0]) / 2, (A[1] + B[1]) / 2, { steps: 4 });
    await page.mouse.move(...B, { steps: 4 });
    await page.waitForTimeout(300);
    await page.mouse.up();
    await S(() => SBV2.settled());
    const g1 = await under(B);
    const ftPx = (await S(() => Array.from(SBV2.engine.camera())))[6];
    const slip = Math.hypot(g1[0] - g0[0], g1[1] - g0[1]);
    check(mode, "a drag carries the grabbed ground to the cursor", g0.length >= 3 && slip < ftPx * 1.5, `${slip.toFixed(2)} ft off at ${ftPx.toFixed(2)} ft/px`);

    // the wheel zooms about the cursor
    const C = [900, 380];
    const z0 = await under(C);
    const r0 = (await S(() => Array.from(SBV2.engine.camera())))[5];
    await page.mouse.move(...C);
    for (let i = 0; i < 4; i++) { await page.mouse.wheel(0, -200); await page.waitForTimeout(30); }
    await S(() => SBV2.settled());
    const z1 = await under(C);
    const cam1 = await S(() => Array.from(SBV2.engine.camera()));
    const drift = Math.hypot(z1[0] - z0[0], z1[1] - z0[1]);
    check(mode, "the wheel zooms in about the point under the cursor", cam1[5] < r0 * 0.5 && drift < cam1[6] * 2 + 1, `range ${r0.toFixed(0)} -> ${cam1[5].toFixed(0)} ft, the point moved ${drift.toFixed(2)} ft`);
    await page.screenshot({ path: path.join(SHOTS, `${mode}_2_zoomed.png`) });

    // plan to 3D and back is one camera
    await page.keyboard.press("3");
    await S(() => SBV2.settled());
    const cam2 = await S(() => Array.from(SBV2.engine.camera()));
    check(mode, "3 tilts into a 3D view of the same place", cam2[4] > 30 && cam2[4] < 45 && Math.hypot(cam2[0] - cam1[0], cam2[1] - cam1[1]) < 1, `elevation ${cam2[4].toFixed(1)}`);
    const names3 = await S(() => JSON.parse(SBV2.engine.labels()));
    check(mode, "names stand on the ground in 3D too, and still do not overlap", names3.length > 0 && overlap(names3) === 0, `${names3.length} names`);

    // the trees stand once the view is tilted, each cell of them at a level of detail; in plan the
    // photograph shows them and none is drawn; switched off there are none
    const trees = await S(async () => {
      const E = SBV2.engine, ID = "base/trees", cam = Array.from(E.camera());
      const row = () => JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const shot = () => { const c = document.createElement("canvas"); c.width = 160; c.height = 100; const g = c.getContext("2d"); E.set_sun(180, 33); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 160, 100); return g.getImageData(0, 0, 160, 100).data; };
      const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 24) n++; return +(n / (a.length / 4)).toFixed(3); };
      const at = async (el, on) => { E.set_layer(ID, on, 1); E.fly(6372150, 2128750, 20, el, 700, 0); SBV2.kick(); await SBV2.settled(60000); return { stood: SBV2.stats[16], faces: SBV2.stats[17], px: shot() }; };
      for (let k = 0; k < 400 && !(row() && row().trees >= 0); k++) { SBV2.kick(); await new Promise(r => setTimeout(r, 50)); }
      const first = row();
      const tilted = await at(40, true), bare = await at(40, false), plan = await at(90, true), planBare = await at(90, false);
      E.set_layer(ID, first.on, 1);
      E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return { n: first.trees, on: first.on, stood: tilted.stood, faces: tilted.faces, changed: differ(tilted.px, bare.px), none: bare.stood, plan: plan.stood, planChanged: differ(plan.px, planBare.px) };
    });
    check(mode, "the trees stand once the view is tilted, and in plan the photograph shows them", trees.on && trees.n > 20000 && trees.n <= 24310 && trees.stood > 50 && trees.faces > trees.stood * 4 && trees.changed > 0.02 && trees.none === 0 && trees.plan === 0 && trees.planChanged === 0, `${trees.n} trees; tilted: ${trees.stood} drawn in ${trees.faces} triangles, ${(trees.changed * 100).toFixed(1)} % of the view; off ${trees.none}; in plan ${trees.plan}, ${trees.planChanged} changed`);
    // a tree is pointed at as it stands: a click on one opens what the lidar's canopy says of it; with the
    // trees off, or from straight above (where none is drawn), there is none to point at
    const tpick = await S(async () => {
      const E = SBV2.engine, ID = "base/trees", cam = Array.from(E.camera()), was = JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight, r = SBV2.canvas.getBoundingClientRect();
      const first = () => { for (let j = 0.35; j < 0.8; j += 0.03) for (let i = 0.3; i < 0.8; i += 0.02) { const f = JSON.parse(E.pick_features(i * W, j * H)); const t = f.find(o => o.tree); if (t) return { x: i * W, y: j * H, t, last: f[f.length - 1] === t, others: f.length - 1 }; } return null; };
      E.set_layer(ID, true, 1); E.fly(6372150, 2128750, 20, 40, 700, 0); SBV2.kick();
      await SBV2.settled(60000);
      const hit = first();
      E.set_layer(ID, false, 1);
      const off = first();
      E.set_layer(ID, true, 1); E.fly(6372150, 2128750, 20, 90, 700, 0); SBV2.kick();
      await SBV2.settled(60000);
      const above = first();
      E.fly(6372150, 2128750, 20, 40, 700, 0); SBV2.kick();
      await SBV2.settled(60000);
      return { hit, off, above, cam, was: was.on, at: hit && [r.left + hit.x, r.top + hit.y] };
    });
    if (tpick.at) await page.mouse.click(tpick.at[0], tpick.at[1]);
    await page.waitForFunction(() => [...document.querySelectorAll("#card dt")].some(d => d.textContent === "Crown"), null, { timeout: 30000 }).catch(() => {});
    const tcard = await S(async p => {
      const E = SBV2.engine;
      // (whatever lies on the ground behind the tree leads the card; the tree is offered beside it)
      if (!document.querySelector("#card dt") || ![...document.querySelectorAll("#card dt")].some(d => d.textContent === "Crown")) [...document.querySelectorAll("#card footer button")].find(b => /· \d+ ft$/.test(b.textContent))?.click();
      await new Promise(r => setTimeout(r, 300));
      const out = { head: document.querySelector("#card header")?.textContent ?? "", rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), note: document.querySelector("#card .note")?.textContent ?? "" };
      document.querySelector("#card .close")?.click();
      E.set_layer("base/trees", p.was, 1);
      E.fly(p.cam[0], p.cam[1], p.cam[3], p.cam[4], p.cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return out;
    }, tpick);
    check(mode, "a tree is pointed at as it stands, and its card says what the lidar's canopy says of it", !!tpick.hit && tpick.hit.last && /^(Broadleaf|Conifer|Brush) · \d+ ft$/.test(tpick.hit.t.name) && tpick.hit.t.px === null && tpick.off === null && tpick.above === null && tcard.head.startsWith(tpick.hit.t.name) && tcard.rows["Height"] === `${tpick.hit.t.tree.height_ft.toFixed(1)} ft` && /^\d+ ft across$/.test(tcard.rows["Crown"] ?? "") && tcard.rows["Form"] === tpick.hit.t.tree.form.toLowerCase() && /ft$/.test(tcard.rows["Ground"] ?? "") && /not a species/.test(tcard.note), JSON.stringify({ hit: tpick.hit, off: tpick.off, above: tpick.above, card: tcard }));
    // a building is pointed at the same way: EA's footprint at the lidar's height says which it is
    const bpick = await S(async () => {
      const E = SBV2.engine, ID = "base/buildings", cam = Array.from(E.camera()), was = JSON.parse(E.layers()).layers.find(l => l.id === ID);
      const W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight, r = SBV2.canvas.getBoundingClientRect();
      const first = () => { for (let j = 0.3; j < 0.8; j += 0.02) for (let i = 0.3; i < 0.8; i += 0.01) { const f = JSON.parse(E.pick_features(i * W, j * H)); const b = f.find(o => o.building); if (b) return { x: i * W, y: j * H, b, before: f.indexOf(b) }; } return null; };
      // the houses of the residential lots, from the south-west
      E.set_layer(ID, true, 1); E.fly(6370760, 2129580, 30, 35, 420, 0); SBV2.kick();
      for (let k = 0; k < 400 && !(JSON.parse(E.layers()).layers.find(l => l.id === ID).solids > 0); k++) { SBV2.kick(); await new Promise(r => setTimeout(r, 50)); }
      await SBV2.settled(60000);
      const hit = first();
      E.set_layer(ID, false, 1); SBV2.kick();
      await SBV2.settled(60000);
      const off = first();
      E.set_layer(ID, true, 1); SBV2.kick();
      await SBV2.settled(60000);
      return { hit, off, cam, was: was.on, at: hit && [r.left + hit.x, r.top + hit.y] };
    });
    if (bpick.at) await page.mouse.click(bpick.at[0], bpick.at[1]);
    await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dt").length > 0, null, { timeout: 30000 }).catch(() => {});
    const bcard = await S(async p => {
      const E = SBV2.engine;
      if (![...document.querySelectorAll("#card dt")].some(d => d.textContent === "Footprint")) [...document.querySelectorAll("#card footer button")].find(b => /^(Building|Shed)$/.test(b.textContent))?.click();
      await new Promise(r => setTimeout(r, 300));
      const out = { head: document.querySelector("#card header")?.textContent ?? "", rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), note: document.querySelector("#card .note")?.textContent ?? "" };
      document.querySelector("#card .close")?.click();
      E.set_layer("base/buildings", p.was, 1);
      E.fly(p.cam[0], p.cam[1], p.cam[3], p.cam[4], p.cam[5], 0); SBV2.kick();
      await SBV2.settled(60000);
      return out;
    }, bpick);
    check(mode, "a building is pointed at as it stands, and its card says EA's footprint and the lidar's height", !!bpick.hit && /^(Building|Shed)$/.test(bpick.hit.b.name) && bpick.hit.b.px === null && bpick.hit.b.building.area_ft2 > 50 && bpick.off === null && bcard.head.startsWith(bpick.hit.b.name) && bcard.rows["Height"] === `about ${Math.round(bpick.hit.b.building.height_ft)} ft · lidar` && bcard.rows["Footprint"] === `${Math.round(bpick.hit.b.building.area_ft2).toLocaleString("en-US")} sq ft` && /ft$/.test(bcard.rows["Ground"] ?? "") && /roof shape not surveyed/.test(bcard.note), JSON.stringify({ hit: bpick.hit, off: bpick.off, card: bcard }));
    await page.screenshot({ path: path.join(SHOTS, `${mode}_3_tilted.png`) });

    // an orbit: right-drag turns about the point it began on
    const P = [700, 520];
    const o0 = await under(P);
    await page.mouse.move(...P);
    await page.mouse.down({ button: "right" });
    await page.mouse.move(P[0] + 160, P[1] - 30, { steps: 6 });
    await page.waitForTimeout(300);
    await page.mouse.up({ button: "right" });
    await S(() => SBV2.settled());
    const o1 = await under(P);
    const cam3 = await S(() => Array.from(SBV2.engine.camera()));
    const swing = Math.hypot(o1[0] - o0[0], o1[1] - o0[1]);
    check(mode, "a right-drag orbits about the point it began on", Math.abs(cam3[3] - cam2[3]) > 20 && swing < cam3[6] * 6 + 2, `turned ${(cam3[3] - cam2[3]).toFixed(1)} deg, the pivot moved ${swing.toFixed(2)} ft`);
    await page.screenshot({ path: path.join(SHOTS, `${mode}_4_orbit.png`) });

    // frame cost: each frame forced to completion by reading a pixel back
    const ms = await S(() => { const c = document.createElement("canvas"); c.width = c.height = 2; const g = c.getContext("2d", { willReadFrequently: true }); const out = []; const [, , , az] = SBV2.engine.camera(); for (let k = 0; k < 9; k++) { SBV2.engine.fly(NaN, NaN, az + 0.3 * (k + 1), NaN, NaN, 0); const t0 = performance.now(); SBV2.engine.frame(t0); g.drawImage(SBV2.canvas, 0, 0, 2, 2); g.getImageData(0, 0, 1, 1); out.push(performance.now() - t0); } return out; });
    const stats = await S(() => SBV2.stats);
    await page.keyboard.press("Home");
    check(mode, "Home flies back to the whole site and settles", await S(() => SBV2.settled(180000)));
    const net = await S(() => ({ ...SBV2.stream.net }));
    if (file) {
      const fetched = requests.filter(u => !u.startsWith("file:") && !u.startsWith("blob:") && !u.startsWith("data:"));
      check(mode, "opened from disk: data streamed with no request off the disk", net.files > 20 && fetched.length === 0, `${net.files} chunks, ${fetched.length} network requests`);
    } else check(mode, "data streamed by need: the opening view, settled, asked for a twentieth of the pack", net.files > 20 && netFirst.bytes < 15e6, `${netFirst.files} files, ${(netFirst.bytes / 1e6).toFixed(2)} MB; ${net.files} files, ${(net.bytes / 1e6).toFixed(2)} MB by the end of every check`);
    const errors = logs.filter(l => !/DevTools|GPU stall|Automatic fallback|powerPreference|willReadFrequently|No available adapters|GL Driver Message \(OpenGL, Performance/.test(l));
    check(mode, "no errors on the console", errors.length === 0, errors.slice(0, 3).join(" | "));
    table[mode] = { backend: boot.backend.split(" · ")[0], "boot MB": +(boot.bootBytes / 1e6).toFixed(2), "first frame ms": boot.total, "tilted frame ms": +med(ms).toFixed(0), triangles: stats[1], "engine ms": +stats[3].toFixed(2), "session MB": +(net.bytes / 1e6).toFixed(2) };


    // ---- the fences and the power poles stand where EA drew them: tilted, not in plan; picked, carded, and gone when they are off
    {
      const FE = "base/fences", PO = "base/poles", wasUp = await S(ids => { const E = SBV2.engine, l = JSON.parse(E.layers()).layers; return { cam: Array.from(E.camera()), on: Object.fromEntries(ids.map(id => [id, l.find(x => x.id === id)?.on])) }; }, [FE, PO, "base/trees", "design/gis_fence"]);
      const up = await S(async ids => {
        const E = SBV2.engine, row = id => JSON.parse(E.layers()).layers.find(l => l.id === id), first = ids.map(id => { const r = row(id); return r && [r.on, r.usual[0]]; });
        const shot = () => { const c = document.createElement("canvas"); c.width = 360; c.height = 225; const g = c.getContext("2d"); E.redraw(); E.frame(performance.now()); g.drawImage(SBV2.canvas, 0, 0, 360, 225); return g.getImageData(0, 0, 360, 225).data; };
        const differ = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]) > 12) n++; return n / (a.length / 4); };
        const put = (id, on) => E.set_layer(id, on, 1);
        for (const id of ids) put(id, true);
        for (let k = 0; k < 600 && !ids.every(id => row(id)?.solids > 0); k++) { SBV2.kick(); await new Promise(r => setTimeout(r, 50)); }
        const n = ids.map(id => row(id).solids);
        // (no trees: what is looked for is behind them)
        const all = JSON.parse(E.layers()).layers.find(l => l.id === "base/trees").trees;
        put("base/trees", false);
        const at = async (el, on) => { for (const id of ids) put(id, on.includes(id)); E.fly(6370679, 2129829, 330, el, 110, 0); SBV2.kick(); let last = null, now = null; for (let k = 0; k < 12; k++) { await SBV2.settled(60000); now = shot(); if (last && differ(now, last) === 0) break; last = now; } return now; };
        // (each picture is one that came out twice: a machine that is late with the photograph is waited for)
        const plan = await at(90, ids), planBare = await at(90, []);
        const both = await at(16, ids), bare = await at(16, []), fence = await at(16, [ids[0]]);
        // EA's line at a fence's foot is not drawn while the fence stands on it, and is when it does not
        put("design/gis_fence", true);
        for (let k = 0; k < 600 && !row("design/gis_fence").loaded; k++) { SBV2.kick(); await new Promise(r => setTimeout(r, 50)); }
        const doubled = await at(16, [ids[0]]), line = await at(16, []);
        put("design/gis_fence", false);
        const again = await at(16, []);
        await at(16, ids);
        const out = { first, n, trees: all, fence: differ(fence, bare), pole: differ(both, fence), again: differ(again, bare), plan: differ(plan, planBare), doubled: differ(doubled, fence), line: differ(line, bare) };
        return out;
      }, [FE, PO]);
      check(mode, "the fences and the power poles stand once the view is tilted, in plan the photograph is left alone, and off they leave nothing behind", up.first.every(f => f && f[0] && f[1] === 1) && up.n[0] === 5058 && up.n[1] === 86 && up.fence > 0.01 && up.pole > 0.0005 && up.again === 0 && up.plan === 0, JSON.stringify(up));
      check(mode, "a fence that stands is not drawn again as a line at its own foot", up.doubled === 0 && up.line > 0.0005, `with EA's line on as well ${(up.doubled * 100).toFixed(2)} % changed; the line alone ${(up.line * 100).toFixed(2)} %`);
      // what the lidar's canopy took for trees and is poles, and wires between them, is not in the table, whether they stand or not
      const twins = await S(async id => { const E = SBV2.engine, n = () => JSON.parse(E.layers()).layers.find(l => l.id === "base/trees").trees; E.set_layer("base/trees", true, 1); for (let k = 0; k < 400 && n() < 0; k++) { SBV2.kick(); await new Promise(r => setTimeout(r, 50)); } const on = n(); E.set_layer(id, false, 1); const off = n(); E.set_layer(id, true, 1); E.set_layer("base/trees", false, 1); SBV2.kick(); return [on, off, JSON.parse(E.layers()).layers.find(l => l.id === "base/trees").provenance ?? ""]; }, PO);
      check(mode, "the trees are the table's less what is a power pole or a wire between two, and say how many that was", twins[0] === 24298 - 53 - 77 && twins[1] === twins[0] && /130 .*53 are power poles and 77 the wires/.test(twins[2]), twins.join(" · "));
      // pointed at, and carded
      const hits = await S(async () => {
        const E = SBV2.engine, r = SBV2.canvas.getBoundingClientRect(), W = SBV2.canvas.clientWidth, H = SBV2.canvas.clientHeight;
        SBV2.kick(); await SBV2.settled(60000);
        const find = k => { for (let j = 0.15; j < 0.85; j += 0.01) for (let i = 0.28; i < 0.95; i += 0.004) { const x = i * W, y = j * H, f = JSON.parse(E.pick_features(x, y)); if (f[k === "fence" ? f.length - 1 : 0]?.[k] && (k === "fence" || f.length === 1 || !f[1].pole) && document.elementFromPoint(r.left + x, r.top + y) === SBV2.canvas) return { at: [r.left + x, r.top + y], f: f.find(o => o[k]), n: f.length }; } return null; };
        return { fence: find("fence"), pole: find("pole"), wire: find("wire") };
      });
      const cards = {};
      for (const k of ["fence", "pole", "wire"]) {
        if (!hits[k]) continue;
        await page.mouse.click(hits[k].at[0], hits[k].at[1]);
        await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dt").length > 0, null, { timeout: 30000 }).catch(() => {});
        cards[k] = await S(async name => {
          if (!document.querySelector("#card header")?.textContent.startsWith(name)) [...document.querySelectorAll("#card footer button")].find(b => b.textContent === name)?.click();
          await new Promise(r => setTimeout(r, 300));
          const out = { head: document.querySelector("#card header")?.textContent ?? "", rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling.textContent])), note: document.querySelector("#card .note")?.textContent ?? "" };
          document.querySelector("#card .close")?.click();
          return out;
        }, { fence: "Fence", pole: "Power pole", wire: "Wire" }[k]);
      }
      const F = cards.fence, Q = cards.pole, V = cards.wire;
      check(mode, "a fence and a power pole are pointed at as they stand; each card says where it is EA's, what the lidar has of it and what about it is only typical", !!F && F.head.startsWith("Fence") && F.rows["Height"] === "4.5 ft · typical" && /^[\d,]+ ft$/.test(F.rows["This line"] ?? "") && /ft$/.test(F.rows["Ground"] ?? "") && /typical, not surveyed/.test(F.note) && !!Q && Q.head.startsWith("Power pole") && /^4\d ft · lidar$/.test(Q.rows["Height"]) && /site lidar, January 2024 · crossarm typical/.test(Q.note), JSON.stringify({ hits, cards }));
      check(mode, "a wire hangs where the lidar saw one: pointed at, it says so and how high and how far, and is not called EA's", !!V && V.head.startsWith("Wire") && /^\d+ ft$/.test(V.rows["Over the ground here"] ?? "") && parseFloat(V.rows["Over the ground here"]) > 25 && /^\d+\.\d ft$/.test(V.rows["Sag"] ?? "") && /% of the span$/.test(V.rows["Seen over"] ?? "") && /seen by the site lidar, January 2024 · not in EA's CAD/.test(V.note), JSON.stringify({ hit: hits.wire, card: V }));
      await S(async w => { const E = SBV2.engine; for (const id in w.on) if (w.on[id] !== undefined) E.set_layer(id, w.on[id], 1); E.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick(); await SBV2.settled(60000); }, wasUp);
    }
    // ---- how the view is drawn: silhouettes smoothed, a view at rest gathered from several of itself and then left
    // alone, a movement drawn with fewer pixels where the machine is slow and at rest with all of them, shadows once
    // the sun is moved and none where the photograph has its own, still water that has the sky in it
    {
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), sun: Array.from(SBV2.engine.sun()) }));
      const q = () => S(() => JSON.parse(SBV2.engine.quality()));
      const put = async (...a) => { await S(p => { SBV2.engine.fly(...p, 0); SBV2.kick(); }, a); await S(() => SBV2.settled(120000)); };
      // the view as it stands, read in the breath it is drawn in: mean brightness of a box, and how many shades a row has
      const read = box => S(b => {
        const E = SBV2.engine; E.finish(performance.now(), 1);
        const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height;
        const g = c.getContext("2d", { willReadFrequently: true }); g.drawImage(SBV2.canvas, 0, 0);
        const k = c.width / SBV2.canvas.clientWidth, d = g.getImageData(b[0] * k, b[1] * k, b[2] * k, b[3] * k).data;
        const l = []; for (let i = 0; i < d.length; i += 4) l.push(0.299 * d[i] + 0.587 * d[i + 1] + 0.114 * d[i + 2]);
        return { mean: l.reduce((a, v) => a + v, 0) / l.length, l, w: Math.round(b[2] * k) };
      }, box);
      await put(6371700, 2128200, 20, 14, 900);
      const once = await q();
      await S(() => { SBV2.engine.set_stills(4); SBV2.kick(); });
      await S(() => SBV2.settled(120000));
      const rest = await S(async () => { const a = SBV2.frames; await new Promise(r => setTimeout(r, 900)); return { q: JSON.parse(SBV2.engine.quality()), drawn: SBV2.frames - a }; });
      check(mode, "a view at rest is drawn as many times as it is given, each a part of a pixel over, and then not again", once.still === once.stills && rest.q.still === 4 && rest.q.stills === 4 && rest.drawn === 0, JSON.stringify([once, rest]));
      // the skyline: from sky to hill down a column there are shades between the two, where one sample a pixel has none
      const edge = async n => {
        await S(k => { SBV2.engine.set_stills(k); SBV2.kick(); }, n); await S(() => SBV2.settled(120000));
        const r = await read([500, 60, 160, 260]); let between = 0;
        for (let x = 0; x < r.w; x++) {
          const col = []; for (let y = 0; y * r.w + x < r.l.length; y++) col.push(r.l[y * r.w + x]);
          let at = 1; for (let y = 1; y < col.length; y++) if (Math.abs(col[y] - col[y - 1]) > Math.abs(col[at] - col[at - 1])) at = y;
          const [a, b] = [col[Math.max(at - 3, 0)], col[Math.min(at + 2, col.length - 1)]];
          if ([col[at - 1], col[at]].some(v => Math.abs(v - a) > 0.12 * Math.abs(b - a) && Math.abs(v - b) > 0.12 * Math.abs(b - a))) between++;
        }
        return between / r.w;
      };
      const [one, many] = [await edge(1), await edge(4)];
      check(mode, "a hill against the sky has an edge with shades in it, drawn once or gathered", one > 0.3 && many > 0.45, `${(one * 100).toFixed(0)} % of columns drawn once, ${(many * 100).toFixed(0)} % gathered`);
      // and in movement it keeps what its last frames had of the same places: a frame out of the middle of one is nearer
      // to the view gathered there than a frame drawn once is, and holds no trail of where it was
      const drawn = await S(async () => {
        // (at a third of its size: a frame of a wood is the dearest there is in software, and this takes two dozen of them)
        const E = SBV2.engine, V = SBV2.canvas, size = k => { const r = devicePixelRatio * k; V.width = Math.round(V.clientWidth * r); V.height = Math.round(V.clientHeight * r); E.resize(V.clientWidth, V.clientHeight, r); };
        size(0.34); SBV2.kick(); await SBV2.settled(60000);
        const c = document.createElement("canvas"); c.width = V.width; c.height = V.height;
        const g = c.getContext("2d", { willReadFrequently: true }), grab = () => { g.drawImage(V, 0, 0); return g.getImageData(0, 0, c.width, c.height).data; };
        // turned about the middle of the view, which stays where it is: the view gathered at the last place of it is put
        // there exactly, and what is measured is how it was drawn and not a foot of where from. Its trees have their
        // leaves, which is what glitters: smooth ground drawn once a pixel is as good as it gets
        const at = Array.from(E.camera()), back = () => { E.fly(at[0], at[1], at[3], at[4], 500, 0); E.frame(performance.now()); };
        E.set_leaves(true); back(); await SBV2.settled(60000);
        const go = n => {
          back(); E.set_stills(n); let t = performance.now() + 50, x = V.clientWidth / 2, y = V.clientHeight / 2;
          E.pointer(3, x, y, t);
          for (let i = 0; i < 12; i++) { t += 16.7; x += 1.2; E.pointer(4, x, y, t); E.frame(t); }
          const last = grab(), c = Array.from(E.camera()); E.pointer(2, x, y, t + 600); return [last, c];
        };
        const [once, c1] = go(1), [kept, c2] = go(4);
        E.fly(c2[0], c2[1], c2[3], c2[4], c2[5], 0); E.finish(performance.now() + 900, 12); const rest = grab();
        E.set_leaves(false); size(1); E.set_stills(1); E.fly(at[0], at[1], at[3], at[4], at[5], 0); SBV2.kick();
        const off = a => { let s = 0; for (let i = 0; i < a.length; i += 4) { const d = a[i + 1] - rest[i + 1]; s += d * d; } return Math.sqrt(s / (a.length / 4)); };
        return { once: +off(once).toFixed(2), kept: +off(kept).toFixed(2), apart: Math.max(...c1.slice(0, 6).map((v, i) => Math.abs(v - c2[i]))) };
      });
      check(mode, "a view in movement keeps what its last frames had: it is nearer the gathered view than one drawn once is", drawn.apart < 1e-6 && drawn.kept < drawn.once * 0.85, JSON.stringify(drawn));
      // a pipe is a thin thing seen through the ground: laid over its last frames at the ground's distance it pales as the
      // view goes by, and drawn afresh in frames that are each shifted a part of a pixel it twinkles. It is on the glass,
      // and is neither: as much of the view, followed, as drawn once; and the same each time the view comes back to a place
      const pipes = await S(async () => {
        const E = SBV2.engine, V = SBV2.canvas, L = JSON.parse(E.layers()).layers, was = L.filter(l => /^(base|invest)\//.test(l.id)).map(l => [l.id, l.on, l.opacity]), wells = L.find(l => l.id.startsWith("invest/monitoring_wells")).id;
        const size = k => { const r = devicePixelRatio * k; V.width = Math.round(V.clientWidth * r); V.height = Math.round(V.clientHeight * r); E.resize(V.clientWidth, V.clientHeight, r); };
        for (const [id] of was) E.set_layer(id, id === wells, 1);
        E.fly(6371700, 2128200, 20, 14, 900, 0); size(0.5); SBV2.kick(); await SBV2.settled(60000);
        const c = document.createElement("canvas"); c.width = V.width; c.height = V.height;
        const g = c.getContext("2d", { willReadFrequently: true }), grab = () => { g.drawImage(V, 0, 0); return g.getImageData(0, 0, c.width, c.height).data; };
        const go = (n, on) => {
          E.set_layer(wells, on, 1); E.fly(6371700, 2128200, 20, 14, 900, 0); E.set_stills(1); E.frame(performance.now()); E.set_stills(n);
          let t = performance.now() + 50, x = V.clientWidth / 2; const y = V.clientHeight / 2, got = [];
          E.pointer(3, x, y, t);
          for (let i = 0; i < 13; i++) { t += 16.7; x += i < 8 ? 9 : i % 2 ? 9 : -9; E.pointer(4, x, y, t); E.frame(t); if (i >= 8 && i % 2 === 0) got.push(grab()); }
          E.pointer(2, x, y, t + 600); return got;
        };
        const off = (a, b, i) => Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]);
        const seen = n => { const a = go(n, true), b = go(n, false); let s = 0, t = 0, m = 0; for (let i = 0; i < a[0].length; i += 4) { const d = off(a[2], b[2], i); if (d > 70) { s += d; m++; t += (off(a[0], a[1], i) + off(a[1], a[2], i)) / 6; } } return { s, m, twinkle: t / Math.max(m, 1) }; };
        const once = seen(1), kept = seen(4);
        for (const [id, on, o] of was) E.set_layer(id, on, o);
        size(1); E.set_stills(1); SBV2.kick(); await SBV2.settled(60000);
        return { of: once.m, share: +(kept.s / once.s).toFixed(2), twinkle: +kept.twinkle.toFixed(2), once: +once.twinkle.toFixed(2) };
      });
      check(mode, "a well's pipe seen through the ground keeps its colour while the view moves, and does not twinkle", pipes.of > 300 && pipes.share > 0.9 && pipes.twinkle < 3, JSON.stringify(pipes));
      await S(() => { SBV2.engine.set_stills(1); SBV2.kick(); });

      // the sun low in the north-west: the ground west of the impoundment's rim goes into shade; put back, it is as it was
      await put(6371700, 2128200, 0, 90, 900);
      const noon = await read([300, 100, 700, 700]);
      await S(() => { SBV2.engine.set_shadows(true); SBV2.engine.set_sun(300, 12); SBV2.kick(); }); await S(() => SBV2.settled(120000));
      const low = await read([300, 100, 700, 700]);
      const relit = await q();
      await S(s => { SBV2.engine.set_sun(s[0], s[1]); SBV2.kick(); }, was.sun); await S(() => SBV2.settled(120000));
      const again = await read([300, 100, 700, 700]);
      const dark = low.l.filter((v, i) => v < noon.l[i] * 0.72).length / low.l.length;
      const same = again.l.reduce((a, v, i) => a + Math.abs(v - noon.l[i]), 0) / again.l.length;
      check(mode, "with the sun low, hills lay shadows on the photograph; with it where the photograph was taken there are none but the photograph's", relit.shadows && !(await q()).shadows && dark > 0.04 && dark < 0.7 && same < 0.5, `${(dark * 100).toFixed(1)} % of the ground in shade; back again within ${same.toFixed(2)} of 255`);

      // the impoundment, looked along: it has the sky in it, more of it farther off
      await put(6372700, 2127900, 270, 9, 700);
      const pond = await S(() => { const E = SBV2.engine; const at = (x, y) => { E.finish(performance.now(), 1); const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height; const g = c.getContext("2d", { willReadFrequently: true }); g.drawImage(SBV2.canvas, 0, 0); const k = c.width / SBV2.canvas.clientWidth; const r = E.screen_of(x, y, 1336.6); const d = g.getImageData(Math.round(r[0] * k) - 6, Math.round(r[1] * k) - 3, 13, 7).data; const m = [0, 0, 0]; for (let i = 0; i < d.length; i += 4) for (let j = 0; j < 3; j++) m[j] += d[i + j] / (d.length / 4); return m.map(Math.round); }; return { near: at(6372900, 2127880), far: at(6372150, 2127880) }; });
      const blue = c => c[2] / (c[0] + c[1] + c[2]);
      check(mode, "still water has the sky in it, the more the lower it is looked along", blue(pond.far) > blue(pond.near) + 0.018, JSON.stringify(pond));
      await put(was.cam[0], was.cam[1], was.cam[3], was.cam[4], was.cam[5]);
    }

    // ---- watch it happen: the impoundment brought up to its pipes and its rim, a storm by the clock, the pit filled in
    // lifts and capped — each on the view as its table says, and all of it put back when the bar is closed
    {
      const seen = await S(async () => {
        const E = SBV2.engine, W = SBV2.watch, out = {}, wait = ms => new Promise(r => setTimeout(r, ms));
        const cam = Array.from(E.camera()), layers = () => JSON.parse(E.layers()).layers.map(l => `${l.id}${l.on}${l.opacity}`).join();
        const was = layers();
        const mean = (x, y, w, h) => { E.redraw(); E.frame(performance.now()); E.finish(performance.now(), 1); const c = document.createElement("canvas"); c.width = w; c.height = h; const g = c.getContext("2d", { willReadFrequently: true }); g.drawImage(SBV2.canvas, x, y, w, h, 0, 0, w, h); const d = g.getImageData(0, 0, w, h).data; let r = [0, 0, 0]; for (let i = 0; i < d.length; i += 4) for (let k = 0; k < 3; k++) r[k] += d[i + k]; return r.map(v => Math.round(v / (w * h))); };
        const bar = document.getElementById("watch"), txt = s => bar.querySelector(s).textContent;
        // the water
        out.bodies = JSON.parse(E.still_water()).map(b => [b.name, +b.level.toFixed(2)]);
        out.whyFill = await W.open({ what: "fill" }); W.seek(0);
        const herman = JSON.parse(E.still_water()).find(b => /herman/i.test(b.name));
        out.fill = { title: txt("b"), lead: txt(".lead"), names: [...bar.querySelectorAll(".chart .name")].map(t => t.textContent), notes: JSON.parse(E.notes()).watch };
        // a place just outside the outline, where the ground is a few feet over the water as surveyed: dry, then under it
        let at = null;
        for (let a = 0; a < 360 && !at; a += 5) for (let r = 100; r < 1400; r += 10) { const x = herman.at[0] + r * Math.cos(a / 57.3), y = herman.at[1] + r * Math.sin(a / 57.3), z = E.ground_at ? E.ground_at(x, y) : E.pick_ground?.(x, y); if (z > herman.level + 3.5 && z < herman.level + 5) { at = [x, y]; break; } if (z > herman.level + 5) break; }
        out.at = at;
        if (at) { E.fly(at[0], at[1], 0, 90, 60, 0); SBV2.kick(); await SBV2.settled(60000); const c = SBV2.canvas; const dry = mean(c.width / 2 - 8, c.height / 2 - 8, 16, 16); W.seek(1); const wet = mean(c.width / 2 - 8, c.height / 2 - 8, 16, 16); W.seek(0); out.pix = [dry, wet, mean(c.width / 2 - 8, c.height / 2 - 8, 16, 16)]; }
        W.seek(1); out.full = [txt(".lead"), txt(".more")];
        // it plays by itself from the button, and stops at the hand on the scrubber
        // (put back to its start before it has begun by itself, it stays there)
        await W.open({ what: "fill" }); W.seek(0); await wait(1800); out.stays = W.state();
        W.seek(0); bar.querySelector(".go").click(); for (let k = 0; k < 200 && !(W.state().u > 0); k++) await wait(50); out.ran = W.state().u; const r = bar.querySelector("input"); r.value = "500"; r.dispatchEvent(new Event("input")); await wait(300); out.held = [W.state().u, W.state().playing];
        // the storm: the default one
        out.whyStorm = await W.open({ what: "storm" }); const st = SBV2.storm.all().find(x => x.id === SBV2.storm.data().default);
        W.seek(0); out.storm0 = W.state(); W.seek(1); out.storm1 = W.state(); out.rain = [st.rain?.length, st.rain?.[0], st.rain?.at(-1), st.rain?.every((v, i) => !i || v >= st.rain[i - 1])];
        // the pit
        out.capFirst = JSON.parse(E.cap()); out.whyCap = await W.open({ what: "cap" }); W.seek(0.4); out.cap4 = W.state(); E.frame(performance.now()); W.seek(1); out.cap1 = W.state();
        out.sheetOn = JSON.parse(E.layers()).layers.find(l => l.id === "framework/cap_3d_surface").on;
        bar.querySelector(".close").click();
        out.after = [bar.hidden, layers() === was, JSON.parse(E.notes()).watch ?? null, W.state()];
        E.fly(cam[0], cam[1], cam[3], cam[4], cam[5], 0); SBV2.kick();
        return out;
      });
      check(mode, "watch: the impoundment is filled from where the survey found it, past its pipes to its rim", !seen.whyFill && /fills$/.test(seen.fill.title) && seen.fill.names.some(t => /leaves by/.test(t)) && seen.fill.names.includes("over the rim") && seen.fill.notes?.[1] >= 2 && /over the rim/.test(seen.full[1]), JSON.stringify([seen.whyFill, seen.fill, seen.full]));
      check(mode, "watch: the bank it comes up over is under water on the view, and dry again when it goes down", !!seen.pix && Math.abs(seen.pix[0][0] - seen.pix[1][0]) + Math.abs(seen.pix[0][1] - seen.pix[1][1]) + Math.abs(seen.pix[0][2] - seen.pix[1][2]) > 12 && seen.pix[0].every((v, k) => Math.abs(v - seen.pix[2][k]) <= 3), JSON.stringify([seen.at, seen.pix]));
      check(mode, "watch: the button runs it, a hand on the scrubber takes it, and at its start too it stays where it was put", seen.stays.u === 0 && !seen.stays.playing && seen.ran > 0 && seen.ran < 0.5 && Math.abs(seen.held[0] - 0.5) < 1e-6 && seen.held[1] === false, JSON.stringify([seen.ran, seen.held]));
      check(mode, "watch: a storm by the clock, all its rain fallen by the end", !seen.whyStorm && seen.storm0.lead === "0 cfs" && (([, a, b]) => a === b)(/([\d.]+) of ([\d.]+) in fallen/.exec(seen.storm1.more) ?? []) && seen.rain[1] === 0 && seen.rain[2] === 1 && seen.rain[3], JSON.stringify([seen.whyStorm, seen.storm0, seen.storm1, seen.rain]));
      check(mode, "watch: nothing of the cap's design has been fetched before the pit is asked for", seen.capFirst.arrived === false && seen.capFirst.used === 0, JSON.stringify(seen.capFirst));
      check(mode, "watch: the pit filled in lifts, then capped", !seen.whyCap && /fill to 1,\d{3} ft/.test(seen.cap4.more) && /filled and capped/.test(seen.cap1.more) && seen.sheetOn, JSON.stringify([seen.whyCap, seen.cap4, seen.cap1]));
      check(mode, "watch: closed, everything is as it was", seen.after[0] && seen.after[1] && seen.after[2] === null && seen.after[3] === null, JSON.stringify(seen.after));
    }

    // ---- the Northwest Pit cap: a concept design read from its file — its layers, its surface over the ground, the depth of the fill under it, its card, and another file in its place
    {
      const IDS = "framework/cap_", TOP = "framework/cap_3d_surface", DEEP = "framework/cap_3d_depth";
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), panel: document.getElementById("layers").hidden, kept: localStorage.getItem("sbv2.cap.v1"), on: Object.fromEntries(JSON.parse(SBV2.engine.layers()).layers.map(l => [l.id, [l.on, l.opacity]])) }));
      if (was.panel) await page.click("#layersBtn");
      const layers = () => S(p => JSON.parse(SBV2.engine.layers()).layers.filter(l => l.id.startsWith(p)).map(l => ({ id: l.id, label: l.label, on: l.on, n: l.features, sub: l.sub, group: l.group })), IDS);
      const cap = () => S(() => { const s = JSON.parse(SBV2.engine.cap()); return { ...s, rev: s.arrived ? JSON.parse(SBV2.engine.cap_info()).rev : null }; });
      const put = async (...a) => { await S(p => { SBV2.engine.fly(...p, 0); SBV2.kick(); }, a); await S(() => SBV2.settled(120000)); };
      // the view as it stands, read in the breath it is drawn in: the colour of a box of the page about a place at a height
      const seen = (x, y, z, r = 9) => S(a => {
        const E = SBV2.engine; E.finish(performance.now(), 1);
        const c = document.createElement("canvas"); c.width = SBV2.canvas.width; c.height = SBV2.canvas.height;
        const g = c.getContext("2d", { willReadFrequently: true }); g.drawImage(SBV2.canvas, 0, 0);
        const k = c.width / SBV2.canvas.clientWidth, s = E.screen_of(a[0], a[1], a[2]);
        const d = g.getImageData(Math.round((s[0] - a[3]) * k), Math.round((s[1] - a[3]) * k), Math.round(2 * a[3] * k), Math.round(2 * a[3] * k)).data, m = [0, 0, 0];
        for (let i = 0; i < d.length; i += 4) for (let j = 0; j < 3; j++) m[j] += d[i + j] / (d.length / 4);
        return m.map(Math.round);
      }, [x, y, z, r]);
      const blue = c => c[2] - (c[0] + c[1]) / 2;

      const [first, before] = [await layers(), await cap()];
      const head = await S(() => { globalThis.__row("framework/cap_3d_surface"); return !!document.querySelector('#layers [data-act="cap"]'); });
      check(mode, "the cap's rows stand under their own heading of Site framework, all off", first.length === 18 && first.every(l => !l.on && l.group === "framework" && l.sub === "Northwest Pit cap") && before.designs.map(d => d.rev).join() === "r8,r7" && before.used === 0 && head, JSON.stringify([first.length, before, head]));

      // the design's card, by its button on the heading; the volume is worked out here beside the file's own
      await page.click('#layers [data-act="cap"]');
      await page.waitForFunction(() => document.getElementById("card").dataset.cap === "r8" && document.getElementById("card").dataset.fill, null, { timeout: 90000 });
      const cardOf = () => S(() => { const c = document.getElementById("card"); return { title: c.querySelector("header b").textContent, said: c.querySelector(".said").textContent, rows: Object.fromEntries([...c.querySelectorAll(".capnums dt")].map(d => [d.textContent, d.nextElementSibling.textContent])), folds: [...c.querySelectorAll("details summary")].map(s => s.textContent), note: c.querySelector(".note").textContent, fill: +c.dataset.fill, pressed: c.querySelector('.capwhich [aria-pressed="true"]')?.dataset.rev ?? null, acts: [...c.querySelectorAll(".acts button")].map(b => b.dataset.act), words: c.textContent }; });
      const r8 = await cardOf();
      check(mode, "the design's card: a concept, its status, its numbers, and its volume worked out on the survey's nodes within ten cubic yards of the file's", r8.title === "Northwest Pit cap extent, concept" && r8.said === "Concept r8 · 2026-11-24 · DRAFT. Concept level, not a grading design." && r8.rows["Cap limit"] === "7.10 ac" && r8.rows["Space under top of cap, above lidar"] === "315,389 CY" && Math.abs(r8.fill - 315389) < 10 && /^315,382 CY · 7 under the file's/.test(r8.rows["worked out here"]) && /^314,871 CY/.test(r8.rows["the same, edge cells left out"]) && r8.folds.join() === "Parameters,Perimeter notes · 8" && /^Built in · /.test(r8.note) && r8.pressed === "r8" && !/click|drag|use the/i.test(r8.words), JSON.stringify({ ...r8, words: undefined }));

      // shown: the layers its file shows together, and the surface over the ground, seen from the side
      await S(() => { for (const l of JSON.parse(SBV2.engine.layers()).layers) if (l.on) SBV2.engine.set_layer(l.id, false, l.opacity); SBV2.kick(); });
      await put(6371966, 2128930, 20, 35, 900);
      const at = [6371966, 2128930], z = await S(a => SBV2.engine.cap_at(a[0], a[1])[0], at);
      const bare = await seen(...at, z), none = await S(() => SBV2.engine.cap_drawn());
      await page.click('#card [data-act="show"]');
      await S(() => SBV2.settled(120000));
      const shown = await layers(), full = await seen(...at, z), tris = await S(() => SBV2.engine.cap_drawn());
      await page.screenshot({ path: path.join(SHOTS, `${mode}_cap.png`) });
      await S(id => { SBV2.engine.set_layer(id, true, 0.15); SBV2.kick(); }, TOP); await S(() => SBV2.settled(120000));
      const thin = await seen(...at, z);
      await S(id => { SBV2.engine.set_layer(id, false, 0.62); SBV2.kick(); }, TOP); await S(() => SBV2.settled(120000));
      const gone = await seen(...at, z), after = await S(() => SBV2.engine.cap_drawn());
      check(mode, "its surface is drawn over the ground in the row's opacity, and costs nothing with the row off", none === 0 && tris > 100000 && after === 0 && blue(full) > blue(bare) + 25 && blue(thin) < blue(full) - 12 && blue(gone) < blue(full) - 20 && shown.filter(l => l.on).length > 5, JSON.stringify({ bare, full, thin, gone, tris, on: shown.filter(l => l.on).length }));

      // a reading at the pointer, and the card of a place on it, in plan
      await S(id => { SBV2.engine.set_layer(id, true, 0.62); SBV2.kick(); }, TOP);
      await put(6371966, 2128930, 0, 90, 420);
      const px = await S(a => { const r = SBV2.canvas.getBoundingClientRect(), E = SBV2.engine; for (let d = 0; d < 90; d += 6) for (let k = 0; k < 8; k++) { const s = E.screen_of(a[0], a[1], a[2]), x = s[0] + d * Math.cos(k * Math.PI / 4), y = s[1] + d * Math.sin(k * Math.PI / 4); if (!JSON.parse(E.pick_features(x, y)).some(f => f.layer.startsWith("framework/cap_") && f.px !== null)) return [r.left + x, r.top + y, ...E.cap_under(x, y)]; } return null; }, [...at, z]);
      await page.mouse.move(px[0] - 3, px[1]); await page.mouse.move(px[0], px[1]);
      await page.waitForFunction(() => /cap/i.test(document.getElementById("coords").textContent), null, { timeout: 20000 }).catch(() => {});
      const line = await S(() => document.getElementById("coords").textContent);
      await page.mouse.click(px[0], px[1]);
      await page.waitForFunction(() => /Fill between/.test(document.getElementById("card").textContent), null, { timeout: 20000 }).catch(() => {});
      const place = await S(() => ({ rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(d => [d.textContent, d.nextElementSibling.textContent])), note: document.querySelector("#card .note")?.textContent ?? "" }));
      const [, , , , top, ground, fill] = px, f1 = v => v.toLocaleString("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
      check(mode, "the top of the cap, the ground and the fill between are read at the pointer and on the card of a click", line.includes(f1(top)) && line.includes(f1(fill)) && Math.abs(top - ground - fill) < 0.02 && place.rows["Top of cap here"] === `${f1(top)} ft` && place.rows["Ground under it"] === `${f1(ground)} ft` && place.rows["Fill between"] === `${f1(fill)} ft` && /^Concept, r8\./.test(place.note), JSON.stringify({ px, line, place }));

      // a feature of it: its card has the file's words, and says it is a concept
      const onIt = await S(async () => {
        const E = SBV2.engine; E.fly(NaN, NaN, NaN, 89, NaN, 0); E.fly_to_layer("framework/cap_segments", 0); SBV2.kick(); await SBV2.settled(120000);
        const [mx, my] = globalThis.__mid(), r = SBV2.canvas.getBoundingClientRect();
        for (let d = 0; d < 80; d += 3) for (let a = 0; a < 16; a++) { const x = mx + d * Math.cos(a * Math.PI / 8), y = my + d * Math.sin(a * Math.PI / 8), f = JSON.parse(E.pick_features(x, y)); if (f[0]?.layer === "framework/cap_segments") return [r.left + x, r.top + y, f[0].name]; }
        return null;
      });
      if (onIt) await page.mouse.click(onIt[0], onIt[1]);
      await page.waitForFunction(() => /North notch/.test(document.getElementById("card").textContent), null, { timeout: 20000 }).catch(() => {});
      const note = await S(() => document.getElementById("card").textContent);
      check(mode, "a perimeter note's card has the file's words and that it is a concept", onIt?.[2] === "1. North notch" && note.includes("North notch") && /concept/i.test(note) && note.includes("r8"), JSON.stringify([onIt, note.slice(0, 400)]));

      // the depth of the fill as a layer of values: worked out once, with a legend, a reading and a grid for a GIS
      await S(id => { SBV2.engine.set_layer(id, true, 1); SBV2.tools.touched(); SBV2.kick(); }, DEEP);
      await page.waitForFunction(id => { const l = JSON.parse(SBV2.engine.layers()).layers.find(x => x.id === id); return l.values?.arrived && document.querySelector(`#layers .scale[data-layer="${id}"]`); }, DEEP, { timeout: 90000 });
      const deep = await S(a => { const at = SBV2.engine.cap_at(a[0], a[1]); return { legend: document.querySelector(`#layers .scale[data-layer="${a[2]}"]`).textContent, v: JSON.parse(SBV2.engine.values_at(a[0], a[1])), fill: at[2] }; }, [...at, DEEP]);
      const vals = deep.v.find(v => v.layer === DEEP);
      check(mode, "the depth of the fill is a layer of values: a legend in feet, and at a node what the cap is over the ground", /ft/.test(deep.legend) && !!vals && Math.abs(vals.value - deep.fill) < 0.05, JSON.stringify(deep));

      // everything that leaves says it is a concept, and has the design's own elevations
      const out = await S(async a => {
        const geo = await SBV2.layerText("framework/cap_contours", "geojson-6418"), dxf = await SBV2.layerText("framework/cap_contours", "dxf"), g = SBV2.cap.grid(a[0]), d = SBV2.cap.grid(a[1]);
        const words = b => new TextDecoder("latin1").decode(b), f = JSON.parse(geo.text);
        return { names: [geo.name, dxf.name, g.name, d.name], n: f.features.length, z: f.features.map(x => x.geometry.coordinates.flat(9)[2]), said: f.features.every(x => /concept/i.test(JSON.stringify(x.properties))), dxf: /CONCEPT/.test(dxf.text), grids: [g, d].map(q => /concept/i.test(words(q.bytes)) && /ncols/i.test(words(q.bytes))) };
      }, [TOP, DEEP]);
      check(mode, "what leaves of it says it is a concept: a layer as GeoJSON at the design's elevations and as a drawing, the surface and the depth as grids", out.n === 37 && out.said && out.dxf && out.grids.every(Boolean) && out.z.every(v => v >= 1380 && v < 1428 && v % 2 === 0), JSON.stringify(out));

      // the other design that came with the app: the rows, the card and the numbers go over to it together
      await page.click('#layers [data-act="cap"]');
      await page.waitForSelector('#card .capwhich [data-rev="r7"]');
      await page.click('#card .capwhich [data-rev="r7"]');
      await page.waitForFunction(() => document.getElementById("card").dataset.cap === "r7" && document.getElementById("card").dataset.fill, null, { timeout: 90000 });
      const [r7, rows7] = [await cardOf(), await layers()];
      await S(() => SBV2.settled(120000));
      const top7 = await S(() => [JSON.parse(SBV2.engine.cap_info()).surface.nodes, SBV2.engine.cap_drawn()]);
      check(mode, "the other design in use: its rows, its numbers and its surface, and what was in view still is", r7.rows["Cap limit"] === "7.18 ac" && Math.abs(r7.fill - 316714) < 10 && r7.pressed === "r7" && rows7.length === 18 && !rows7.some(l => l.id.endsWith("r7limit")) && rows7.find(l => l.id === TOP).on && top7[0] === 78136 && top7[1] > 100000 && top7[1] !== tris, JSON.stringify([r7.rows["Cap limit"], r7.fill, rows7.map(l => l.id.slice(IDS.length)), top7]));

      // files opened in its place: refused ones change nothing and say why; a good one is used, kept, and put back
      const text = fs.readFileSync(path.resolve(HERE, "../../../data/cap_design.json"), "utf8");
      const make = f => { const d = JSON.parse(text); f(d); return JSON.stringify(d); };
      const send = async (name, body) => { await page.setInputFiles("#capfile", { name, mimeType: "application/json", buffer: Buffer.from(body) }); await page.waitForFunction(n => document.getElementById("toast").textContent.includes(n), name, { timeout: 30000 }).catch(() => {}); return S(() => document.getElementById("toast").textContent); };
      const no = [];
      for (const [name, body] of [["words.json", "{ not json"], ["schema.json", make(d => { d.schema = 9; })], ["short.json", make(d => { d.raster.w += 1; })], ["away.json", make(d => { d.raster.x0 += 90000; })]]) {
        const say = await send(name, body), now = await cap();
        no.push([name, say, now.rev]);
      }
      check(mode, "a file that cannot be read whole is refused with the reason, and the design in use is as it was", no.every(([n, say, rev]) => say.startsWith(`${n}: refused as a cap design — `) && say.length > n.length + 60 && rev === "r7") && new Set(no.map(n => n[1].slice(n[0].length))).size === 4, JSON.stringify(no));
      const good = await send("newer.json", make(d => { d.rev = "r9 test"; d.layers.find(l => l.key === "rim").name = "Pit rim, walked"; d.layers = d.layers.filter(l => l.key !== "divide"); }));
      const mine = { cap: await cap(), rows: await layers(), toast: good, card: await cardOf(), kept: await S(() => JSON.parse(localStorage.getItem("sbv2.cap.v1")).file?.name) };
      check(mode, "a newer file is used in its place: its own rows and words, kept on this device", mine.cap.rev === "r9 test" && mine.cap.used === null && mine.rows.some(l => l.label === "Pit rim, walked") && !mine.rows.some(l => l.id.endsWith("_divide")) && /^Concept r9 test/.test(mine.card.said) && /^Opened from newer\.json · kept on this device/.test(mine.card.note) && mine.card.pressed === null && mine.kept === "newer.json", JSON.stringify({ ...mine, card: { said: mine.card.said, note: mine.card.note } }));
      // as the page does when it starts; then the design that came with the app again
      const back = await S(() => { SBV2.engine.cap_use("r8"); SBV2.cap.restore(); return SBV2.cap.source(); });
      const again = (await cap()).rev;
      await page.click('#card [data-act="builtin"]');
      await page.waitForFunction(() => document.getElementById("card").dataset.cap === "r7", null, { timeout: 60000 });
      const home = { cap: await cap(), kept: await S(() => localStorage.getItem("sbv2.cap.v1")), source: await S(() => SBV2.cap.source()) };
      check(mode, "what was opened is there at the next visit, until the built-in design is asked for again", again === "r9 test" && back === "Opened from newer.json · kept on this device" && home.cap.rev === "r7" && home.kept === '{"rev":"r7"}' && home.source === "Built in", JSON.stringify({ again, back, home }));

      // the design as a base: an area round all of the cap, its volume to the cap's top is the design's own fill
      const based = await S(async () => {
        await SBV2.cap.use("r8"); await SBV2.cap.info();
        const E = SBV2.engine, lim = Array.from(E.cap_limit()), xs = lim.filter((_, i) => i % 2 === 0), ys = lim.filter((_, i) => i % 2);
        const [a, b, c, d] = [Math.min(...xs) - 40, Math.min(...ys) - 40, Math.max(...xs) + 40, Math.max(...ys) + 40];
        const id = E.work_add("area", new Float64Array([a, b, c, b, c, d, a, d]), "Round the cap"); SBV2.tools.touched(); SBV2.tools.onMade(id);
        const until = async f => { for (const t = performance.now(); performance.now() - t < 90000;) { if (f()) return true; SBV2.kick(); await new Promise(r => setTimeout(r, 100)); } return false; };
        const acts = () => [...document.querySelectorAll("#card .acts button")];
        const card = await until(() => /Round the cap/.test(document.querySelector("#card header b")?.textContent ?? "") && acts().some(b => b.textContent === "Volume") && E.work_sure());
        acts().find(b => b.textContent === "Volume")?.click();
        await until(() => !!document.querySelector('#card .vol select option[value="cap:r8"]'));
        const sel = document.querySelector("#card .vol select"), said = sel?.querySelector('option[value="cap:r8"]')?.textContent;
        if (sel) { sel.value = "cap:r8"; sel.dispatchEvent(new Event("change", { bubbles: true })); }
        await until(() => [...document.querySelectorAll("#card dt")].some(x => /cap design r8/.test(x.textContent)) || [...document.querySelectorAll("#card dd")].some(x => /cap design r8/.test(x.textContent)));
        const rows = Object.fromEntries([...document.querySelectorAll("#card dt")].map(x => [x.textContent, x.nextElementSibling?.textContent ?? ""]));
        E.work_remove(id); SBV2.tools.touched(); document.getElementById("card").hidden = true;
        return { card, said, rows };
      });
      const filled = Object.entries(based.rows).find(([k]) => /^Fill/.test(k))?.[1] ?? "";
      check(mode, "an area's volume is taken against the cap's design by name, as the concept it is: round all of it, the fill is the design's own", based.card && based.said === "cap design r8 (concept)" && /^3[12]0,000 cu yd/.test(filled), JSON.stringify(based));

      // left as it was found
      await S(async w => {
        await SBV2.cap.use("r8");
        if (w.kept === null) localStorage.removeItem("sbv2.cap.v1"); else localStorage.setItem("sbv2.cap.v1", w.kept);
        for (const l of JSON.parse(SBV2.engine.layers()).layers) { const b = w.on[l.id]; if (b && (b[0] !== l.on || b[1] !== l.opacity)) SBV2.engine.set_layer(l.id, b[0], b[1]); }
        SBV2.engine.unmark(); document.getElementById("card").hidden = true; SBV2.tools.touched();
        SBV2.engine.fly(w.cam[0], w.cam[1], w.cam[3], w.cam[4], w.cam[5], 0); SBV2.kick();
      }, was);
      if (was.panel) await page.click("#layersBtn");
      await S(() => SBV2.settled(120000));
      const left = await S(() => Object.fromEntries(JSON.parse(SBV2.engine.layers()).layers.map(l => [l.id, [l.on, l.opacity]])));
      check(mode, "the cap put away: every row as it was found", JSON.stringify(left) === JSON.stringify(was.on), Object.keys(was.on).filter(k => JSON.stringify(left[k]) !== JSON.stringify(was.on[k])).join());
    }

    // ---- a table as ONE layer of one's own; any layer out as a file; contours at any interval kept as a layer
    {
      const csv = fs.readFileSync(path.resolve(HERE, "fixtures/pits.csv"), "utf8");
      const was = await S(() => ({ cam: Array.from(SBV2.engine.camera()), panel: document.getElementById("layers").hidden, made: SBV2.tools.made().length, layers: JSON.parse(SBV2.engine.layers()).layers.length }));
      if (was.panel) await page.click("#layersBtn");
      // the dialog shows the guess and the first rows; the colour column is chosen in it and the layer is added by a click
      await S(t => SBV2.datasets.open(t, "pits.csv"), csv);
      const dlg = await S(() => { const d = document.getElementById("dsdialog"); return { open: !!d, roles: [...d.querySelectorAll("th.role em")].map(e => e.textContent), rows: d.querySelectorAll(".peek tbody tr").length, said: d.querySelector(".said").textContent }; });
      await page.selectOption("#dsdialog label:nth-child(7) select", "Hg (mg/kg)");
      await page.click("#dsdialog button.go");
      await page.waitForFunction(() => !document.getElementById("dsdialog") && SBV2.datasets && JSON.parse(SBV2.engine.own_layers()).length > 0, null, { timeout: 30000 });
      const ds = await S(async () => {
        const E = SBV2.engine, own = JSON.parse(E.own_layers()).at(-1), l = JSON.parse(E.layers()).layers.find(x => x.id === own.layer);
        await SBV2.settled(60000);
        globalThis.__row(own.layer);
        const key = document.querySelector(`#layers .key[data-layer="${own.layer}"]`);
        return { own, features: l?.features, group: l?.group, sub: l?.sub, classes: l?.classes.map(c => c.name), key: key ? [...key.children].map(k => k.textContent) : [], toast: document.getElementById("toast").textContent };
      });
      check(mode, "a CSV becomes ONE layer of one's own: the dialog shows the guess and the first rows, the layer is drawn coloured by a column of numbers with its legend", dlg.open && dlg.roles.join() === "id,E,N,z" && dlg.rows === 5 && /^8 points read as State Plane feet · 1 row without coordinates left out$/.test(dlg.said) && ds.features === 8 && ds.group === "mywork" && ds.sub === "Imported" && ds.own.style.by === "Hg (mg/kg)" && ds.classes.length === 6 && ds.classes[0] === "3.2 – 14.8" && ds.classes[5] === "no value" && ds.key.length === 6 && /^pits: 8 rows as a layer · 1 row without coordinates left out/.test(ds.toast), JSON.stringify({ dlg, ds }));
      // its table: the strip's Table, by clicks
      await S(id => void globalThis.__row(id), ds.own.layer);
      const row = page.locator(`#layers .row[data-layer="${ds.own.layer}"]`);
      await row.locator("button.more").click();
      await page.locator("#layers .strip button", { hasText: "Table" }).first().click();
      await page.waitForFunction(() => document.querySelectorAll("#table tbody tr").length > 0, null, { timeout: 20000 });
      const tab = await S(() => ({ n: document.querySelectorAll("#table tbody tr").length, heads: [...document.querySelectorAll("#table th")].map(t => t.textContent), name: document.querySelector("#table header b").textContent }));
      await page.click("#table .close");
      check(mode, "its table opens in the drawer: a row a point, with every column", tab.n === 8 && tab.name === "pits" && tab.heads.slice(0, 4).join() === "Pit,easting ft,northing ft,Hg (mg/kg)" && tab.heads.includes("Material"), JSON.stringify(tab));
      // a real click on one of its points opens a card with its columns
      const at = await S(async id => {
        const E = SBV2.engine;
        E.fly(NaN, NaN, NaN, 89, NaN, 0);
        E.fly_to_layer(id, 2);
        SBV2.kick();
        await SBV2.settled(60000);
        const [mx, my] = globalThis.__mid(), r = SBV2.canvas.getBoundingClientRect();
        for (let d = 0; d < 60; d += 2) for (let a = 0; a < 16; a++) {
          const x = mx + d * Math.cos(a * Math.PI / 8), y = my + d * Math.sin(a * Math.PI / 8);
          const f = JSON.parse(E.pick_features(x, y));
          if (f[0]?.layer === id) return [r.left + x, r.top + y, f[0].name];
        }
        return null;
      }, ds.own.layer);
      if (at) await page.mouse.click(at[0], at[1]);
      await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dt").length > 0, null, { timeout: 20000 }).catch(() => {});
      const card = await S(() => ({ head: document.querySelector("#card header")?.textContent ?? "", rows: Object.fromEntries([...document.querySelectorAll("#card dl dt")].map(dt => [dt.textContent, dt.nextElementSibling?.textContent])) }));
      await S(() => { document.getElementById("card").hidden = true; });
      check(mode, "a click on one of its points opens a card with that row's columns", !!at && card.head.startsWith(at[2]) && /^TP-\d$/.test(at[2]) && Object.keys(card.rows).some(k => /^Hg/.test(k)) && Object.keys(card.rows).some(k => /^Material/.test(k)), JSON.stringify({ at, card }));

      // ---- a project layer out as a file: the piles, by the strip's GeoJSON button (a download) and as a drawing
      const PILES = "framework/piles";
      const pl = await S(id => { const l = JSON.parse(SBV2.engine.layers()).layers.find(x => x.id === id); SBV2.engine.set_layer(id, true, 1); SBV2.kick(); return { on: l.on, label: l.label.replace(/\s*\(\d+\)$/, "") }; }, PILES);
      doing("the piles' geometry");
      await page.waitForFunction(id => JSON.parse(SBV2.engine.layers()).layers.find(x => x.id === id)?.loaded, PILES, { timeout: 60000 });
      doing("the panel drawn again");
      await S(() => SBV2.tools.touched());
      doing("the row's more button");
      await S(id => void globalThis.__row(id), PILES);
      await page.locator(`#layers .row[data-layer="${PILES}"] button.more`).click();
      doing("the GeoJSON download");
      const [dl] = await Promise.all([page.waitForEvent("download", { timeout: 60000 }), page.locator(`#layers .lout[data-layer="${PILES}"] button`, { hasText: "GeoJSON" }).click()]);
      doing("the download saved");
      const gj = JSON.parse(fs.readFileSync(await savedAt(dl), "utf8"));
      doing("the layer as a drawing and in WGS84");
      const out = await S(async id => { const l = JSON.parse(SBV2.engine.layers()).layers.find(x => x.id === id); const d = await SBV2.layerText(id, "dxf"); const w = await SBV2.layerText(id, "geojson"); return { n: l.features, dxf: d.text, dname: d.name, w: JSON.parse(w.text || "{}") }; }, PILES);
      const polys = (out.dxf.match(/\r\nPOLYLINE\r\n/g) || []).length;
      check(mode, "a project layer leaves as a file: GeoJSON in State Plane feet with every feature's attributes, the same in WGS84, and a drawing with its features as polylines", dl.suggestedFilename().endsWith("_stateplane_6418.geojson") && gj.type === "FeatureCollection" && gj.features.length === out.n && gj.crs?.properties.name.endsWith("6418") && gj.features[0].properties.layer && Object.keys(gj.features[0].properties).length > 3 && gj.features[0].geometry.coordinates.flat(3)[0] > 6.36e6 && out.w.features?.length === out.n && out.w.features[0].geometry.coordinates.flat(3)[0] < -122 && /AC1009/.test(out.dxf) && polys >= out.n && out.dname.endsWith("_stateplane.dxf"), `${out.n} features, ${polys} polylines, ${dl.suggestedFilename()}`);
      await S(p => { SBV2.engine.set_layer("framework/piles", p.on, 1); SBV2.kick(); }, pl);

      // ---- contours at 10 ft over an area of one's own: the Contours… form, by clicks; the layer's lines are the job's
      const ring = [[6371450, 2128450], [6371850, 2128450], [6371850, 2128800], [6371450, 2128800]];
      const area = await S(r => SBV2.tools.keep("Contour test", r, true), ring);
      await S(() => globalThis.__head("work"));
      await page.locator("#layers .own button", { hasText: "Contours…" }).click();
      await page.fill("#ctdialog input >> nth=0", "10");
      await page.selectOption("#ctdialog select", String(area));
      const n0 = await S(() => JSON.parse(SBV2.engine.own_layers()).length);
      await page.click("#ctdialog button.go");
      await page.waitForFunction(n => JSON.parse(SBV2.engine.own_layers()).length > n, n0, { timeout: 120000 });
      const ct = await S(async r => {
        const E = SBV2.engine, own = JSON.parse(E.own_layers()).at(-1), l = JSON.parse(E.layers()).layers.find(x => x.id === own.layer);
        const job = await SBV2.compute.run({ kind: "contours", interval: 10, base: 0, ring: r, over: "Contour test" });
        const dxf = await SBV2.layerText(own.layer, "dxf");
        return { own, features: l.features, lines: job.lines.length, said: job.said, z: (dxf.text.match(/\r\n30\r\n13\d\d\.000000/g) || []).length, cls: l.classes.map(c => c.name) };
      }, ring);
      await page.click("#undo");
      const gone = await S(id => !JSON.parse(SBV2.engine.layers()).layers.some(x => x.id === id), ct.own.layer);
      check(mode, "contours at 10 ft over an area of one's own are ONE layer, as many lines as the job worked out, each at its elevation in a drawing; one undo takes them away", ct.features === ct.lines && ct.lines > 5 && ct.own.kind === "contours" && ct.cls.join() === "contour,index contour" && ct.z > ct.lines && gone, JSON.stringify({ ...ct, gone }));
      // a job too large is refused in words, and nothing is kept
      const big = await S(async () => { const n = JSON.parse(SBV2.engine.own_layers()).length; SBV2.engine.home(); SBV2.kick(); await SBV2.settled(60000); const r = await SBV2.contours.run({ interval: 0.25, over: "view" }); return { ...r, kept: JSON.parse(SBV2.engine.own_layers()).length - n }; });
      check(mode, "contours over the whole site at a quarter foot are refused in words, and nothing is kept", /million cells of the .* at most/.test(big.why ?? "") && big.kept === 0, big.why);

      // the page as it was: the area and the table layer undone, the view back
      await S(async p => {
        const E = SBV2.engine;
        while (SBV2.tools.made().length > p.made && E.work_undo()) {}
        while (JSON.parse(E.own_layers()).length && E.work_undo()) {}
        SBV2.tools.touched();
        E.fly(p.cam[0], p.cam[1], p.cam[3], p.cam[4], p.cam[5], 0);
        SBV2.kick();
        await SBV2.settled(60000);
      }, was);
      if (was.panel) await page.click("#layersBtn");
      const after = await S(() => ({ own: JSON.parse(SBV2.engine.own_layers()).length, layers: JSON.parse(SBV2.engine.layers()).layers.length, made: SBV2.tools.made().length }));
      check(mode, "the page is left as it was found", after.own === 0 && after.layers === was.layers && after.made === was.made, JSON.stringify({ was: { layers: was.layers, made: was.made }, after }));
    }

    // ---- what is made is kept: it is there after a reload, the shape in hand with it; another tab's writing is read;
    // what a newer version made is kept and written back; a browser with no room for it says so; and an earlier version
    // is gone back to
    {
      const ready = () => page.waitForFunction(() => globalThis.SBV2 !== undefined, null, { timeout: 120000 });
      const wait = ms => page.waitForTimeout(ms);
      const names = () => S(() => SBV2.tools.made().map(m => m.name));
      const inDb = () => S(() => new Promise((yes, no) => { const r = indexedDB.open("sbv2", 1); r.onsuccess = () => { const g = r.result.transaction("work").objectStore("work").get("now"); g.onsuccess = () => { r.result.close(); yes(g.result ?? null); }; }; r.onerror = () => no(r.error); }));
      const put = (text, at) => S(([t, a]) => new Promise((yes, no) => { const r = indexedDB.open("sbv2", 1); r.onsuccess = () => { const x = r.result.transaction("work", "readwrite"); x.objectStore("work").put({ text: t, at: a }, "now"); x.oncomplete = () => { r.result.close(); const c = new BroadcastChannel("sbv2.work"); c.postMessage(a); setTimeout(() => { c.close(); yes(true); }, 50); }; }; r.onerror = () => no(r.error); }), [text, at]);
      const cleared = await S(() => { SBV2.tools.stop?.(); const n = SBV2.engine.work_clear(); return n >= 0; });
      await S(() => { for (const [n, x] of [["Kept area", 6371500], ["Kept too", 6371700]]) SBV2.engine.work_add_areas(JSON.stringify([{ name: n, pts: [[x, 2129300], [x + 100, 2129300], [x + 100, 2129400]], attrs: [] }]), n); SBV2.tools.touched(); });
      await wait(400);
      // the small store is emptied, as it is for work too large for it: the database alone has it
      await S(() => { localStorage.removeItem("sbv2.work.v1"); localStorage.removeItem("sbv2.work.v1.at"); document.querySelector('[data-tool="area"]').click(); SBV2.tools.clickWorld(6371520, 2129500, 0); SBV2.tools.clickWorld(6371580, 2129500, 0); });
      await page.reload(); await ready(); await page.waitForFunction(() => SBV2.tools.made().length > 0, null, { timeout: 15000 }).catch(() => {});
      const back = { names: await names(), tool: await S(() => ({ placed: Array.from(SBV2.engine.tool_placed()), said: document.getElementById("toast").textContent, pressed: document.querySelector('[data-tool="area"]').getAttribute("aria-pressed") })) };
      check(mode, "what was made is there after a reload, from the browser's own database, and the shape being drawn is in hand again", cleared && back.names.join() === "Kept area,Kept too" && back.tool.placed.length === 4 && back.tool.pressed === "true" && /still in hand: 2 points/.test(back.tool.said), JSON.stringify(back));
      await S(() => SBV2.tools.stop?.());

      // another tab writes; and what it wrote has a thing in it this version cannot read
      const now = await inDb(), list = JSON.parse(now.text), feats = Array.isArray(list) ? list : list.features;
      const text = JSON.stringify([...feats, { ...feats[0], id: 900, name: "From the other tab" }, { id: 901, kind: "spiral", name: "Next year's" }]);
      await put(text, now.at + 1000); await wait(500);
      const other = { names: await names(), said: await S(() => document.getElementById("toast").textContent) };
      await S(() => { SBV2.engine.work_rename(900, "Renamed here"); SBV2.tools.touched(); }); await wait(400);
      const written = await inDb();
      check(mode, "another tab's writing is read here at once; what a newer version made is said, kept and written back as it was", other.names.join() === "Kept area,Kept too,From the other tab" && /newer version/.test(other.said) && written.text.includes("spiral") && written.text.includes("Renamed here") && written.at > now.at + 1000, JSON.stringify({ ...other, at: written.at - now.at }));

      // no room: said beside undo until there is
      const full = await S(async () => {
        const w = f => new Promise(r => setTimeout(r, f)), P = IDBObjectStore.prototype, was = [P.put, Storage.prototype.setItem];
        P.put = () => { throw new DOMException("full", "QuotaExceededError"); }; Storage.prototype.setItem = () => { throw new DOMException("full", "QuotaExceededError"); };
        SBV2.engine.work_rename(900, "Not kept"); SBV2.tools.touched(); await w(300);
        const b = document.getElementById("unkept"), out = { shown: !b.hidden, said: document.getElementById("toast").textContent };
        [P.put, Storage.prototype.setItem] = was;
        SBV2.engine.work_rename(900, "Kept again"); SBV2.tools.touched(); await w(400);
        return { ...out, after: b.hidden };
      });
      check(mode, "a browser with no room to keep it says so, beside undo and in words, until it has", full.shown && /not being kept/.test(full.said) && full.after, JSON.stringify(full));

      // everything cleared; the version before it is gone back to from the panel
      await S(() => { SBV2.engine.work_clear(); SBV2.tools.touched(); }); await wait(400);
      await page.click('#heads [data-topic="work"]');
      await page.waitForFunction(() => [...document.querySelectorAll("#layers .out.file button")].some(b => b.textContent === "Earlier…"), null, { timeout: 30000 });
      await S(() => { [...document.querySelectorAll("#layers .out.file button")].find(b => b.textContent === "Earlier…").click(); });
      await page.waitForFunction(() => document.querySelector("#layers .earlier"), null, { timeout: 5000 });
      const listed = await S(() => [...document.querySelectorAll("#layers .earlier button")].map(b => b.textContent));
      await S(() => document.querySelector("#layers .earlier button")?.click()); await wait(500);
      const again = await names();
      check(mode, "work cleared by mistake is gone back to: the version before it is listed with when and how much", listed.length > 0 && / · 4 things$/.test(listed[0]) && again.join() === "Kept area,Kept too,Kept again", JSON.stringify({ listed, again }));
      await S(() => { SBV2.engine.work_clear(); SBV2.tools.touched(); }); await wait(300);
    }
    // ---- find or do anything from one box: Ctrl+K; a command by the short name AutoCAD gives it, a boring however its
    // name is typed, a layer switched, a coordinate, borings after "fence", and what the open card can do
    {
      const wait = ms => page.waitForTimeout(ms);
      const seen = () => S(() => ({ up: SBV2.palette.shown(), rows: SBV2.palette.rows(), at: document.querySelector('#palette [aria-selected="true"]')?.id, focus: document.activeElement === document.querySelector("#palette input") }));
      const type = async text => { await page.keyboard.press("Control+k"); await page.keyboard.type(text); await wait(80); return seen(); };
      await S(() => { SBV2.engine.work_clear(); SBV2.tools.touched(); document.getElementById("card").hidden = true; localStorage.removeItem("sbv2.palette.v1"); });
      await page.keyboard.press("Control+k");
      const fresh = await seen();
      await page.screenshot({ path: `${SHOTS}/${mode}_palette.png` });
      await page.keyboard.press("Escape");
      const shut = await seen();
      const di = await type("di");
      await page.keyboard.press("Enter"); await wait(150);
      const armed = await S(() => ({ up: SBV2.palette.shown(), pressed: document.querySelector('#tools [data-tool="distance"]').getAttribute("aria-pressed") }));
      await page.keyboard.press("Escape");
      // a hole, by its name without its dash: gone to, its card open
      await type("sb9");
      const hole = await page.waitForFunction(() => SBV2.palette.rows()[0] === "SB-9", null, { timeout: 30000 }).then(() => true, () => false);
      await page.keyboard.press("Enter");
      const card = await page.waitForFunction(() => { const c = document.getElementById("card"); return !c.hidden && /^SB-9$/.test(c.querySelector("header b")?.textContent ?? ""); }, null, { timeout: 60000 }).then(() => true, () => false);
      // a layer, switched and switched back
      const on = () => S(() => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === "framework/dus").on);
      const o0 = await on();
      const dus = await type("decision u"); await page.keyboard.press("Enter"); await wait(100);
      const o1 = await on();
      await type("decision u"); await page.keyboard.press("Enter"); await wait(100);
      const o2 = await on();
      // a coordinate; what is typed after "fence" is its borings
      const coord = await type("6371500, 2129300"); await page.keyboard.press("Escape");
      const through = await type("fence 9 10 11"); await page.keyboard.press("Enter");
      await page.waitForFunction(() => JSON.parse(SBV2.engine.work()).length === 1, null, { timeout: 60000 }).catch(() => {});
      const made = await S(() => JSON.parse(SBV2.engine.work()).map(m => [m.kind, m.fence?.through?.join() ?? ""]));
      await S(() => { SBV2.section.close(); SBV2.engine.work_clear(); SBV2.tools.touched(); document.getElementById("card").hidden = true; });
      // an operation asked for with nothing picked says where it is; with a line's card open it is done to it
      await type("o"); await page.keyboard.press("Enter"); await wait(100);
      const none = await S(() => document.getElementById("toast").textContent);
      await S(() => { SBV2.engine.work_add("distance", new Float64Array([6371500, 2129300, 6371620, 2129360]), "Line"); SBV2.tools.touched(); });
      await S(() => globalThis.__head("work"));
      await type("line 1"); await page.waitForFunction(() => SBV2.palette.rows()[0] === "Line 1", null, { timeout: 20000 }).catch(() => {});
      await page.keyboard.press("Enter");
      await page.waitForFunction(() => { const c = document.getElementById("card"); return !c.hidden && c.querySelector("header b")?.textContent === "Line 1"; }, null, { timeout: 60000 }).catch(() => {});
      const o = await type("o"); await page.keyboard.press("Enter"); await wait(150);
      const off = await S(() => ({ mode: document.getElementById("mode").textContent, up: SBV2.palette.shown() }));
      await page.keyboard.press("Escape");
      const last = await S(() => JSON.parse(localStorage.getItem("sbv2.palette.v1")));
      check(mode, "one box finds or does anything: a command by its AutoCAD short name, a boring without its dash, a layer switched, a coordinate, a fence through borings named, and what the open card can do", fresh.up && fresh.focus && fresh.rows.length >= 8 && !shut.up && di.rows[0] === "Distance" && !armed.up && armed.pressed === "true" && hole && card && dus.rows[0].startsWith("Decision units") && o1 === !o0 && o2 === o0 && coord.rows[0] === "Go to E 6,371,500 N 2,129,300" && through.rows[0] === "Fence 9 10 11" && made.length === 1 && made[0].join("|") === "fence|SB-9,SB-10,SB-11" && /^Offset is on the card of what you have made/.test(none) && o.rows[0] === "Offset" && /offset/i.test(off.mode) && !off.up && last[0].startsWith("layer:") === false && last.includes("tool:distance"), JSON.stringify({ fresh, di: di.rows.slice(0, 3), armed, hole, card, dus: dus.rows.slice(0, 2), o0, o1, o2, coord: coord.rows[0], through: through.rows[0], made, none, o: o.rows.slice(0, 2), off, last }));
      await S(() => { SBV2.tools.stop(); SBV2.engine.work_clear(); SBV2.tools.touched(); document.getElementById("card").hidden = true; });
    }
    // ---- two engineers on the bench over the impoundment: not to be seen from far off, there when one comes near; they
    // stand still while nothing is to move and go about when it may; a click has them wave, and a tool in hand is not
    // kept from its click
    {
      const said = at => S(a => JSON.parse(SBV2.engine.crew_said(a ?? undefined)), at);
      const wait = ms => page.waitForTimeout(ms);
      const flow = await S(() => SBV2.ground.flow());
      const go = async (...v) => { await S(v => { SBV2.engine.fly(...v, 0); SBV2.kick(); }, v); await S(() => SBV2.settled(90000)); };
      await S(() => { SBV2.engine.set_flow(false); document.getElementById("card").hidden = true; SBV2.tools.stop(); });
      await go(6373353, 2127755, 20, 50, 9000);
      const far = await said();
      const nobody = await S(() => SBV2.engine.crew_over(0).length === 0 && SBV2.crew.at(innerWidth / 2, innerHeight / 2) === null);
      await go(6373356, 2127752, 100, 14, 26);
      const near = await said(8);
      await S(() => { SBV2.kick(); return SBV2.settled(90000); });
      // the drawing's two readers: a lime vest and an orange one, a blue hat and a white, where the engine says the hats are
      const looks = () => S(() => {
        const o = SBV2.canvas, c = document.createElement("canvas"); c.width = o.clientWidth; c.height = o.clientHeight;
        const g = c.getContext("2d", { willReadFrequently: true });
        SBV2.engine.crew_said(8); SBV2.engine.frame(performance.now()); g.drawImage(o, 0, 0, c.width, c.height);
        const n = { blue: 0, lime: 0, orange: 0 };
        const hats = [0, 1].map(i => Array.from(SBV2.engine.crew_over(i)));
        const d = g.getImageData(0, 0, c.width, c.height).data;
        for (let i = 0; i < d.length; i += 4) {
          const [r, gg, b] = [d[i], d[i + 1], d[i + 2]];
          if (b > 110 && b > r * 2.2 && b > gg * 1.25) n.blue++;
          if (gg > 150 && gg > b * 2.5 && gg > r * 1.02) n.lime++;
          if (r > 170 && r > gg * 1.7 && gg > b * 1.4) n.orange++;
        }
        return { n, hats };
      });
      const look = await looks();
      await S(() => { SBV2.kick(); return SBV2.settled(90000); });
      const idle = await S(async () => { const a = SBV2.frames; await new Promise(r => setTimeout(r, 1500)); return SBV2.frames - a; });
      const still = await said();
      // a hand on the glass: named under the pointer, and clicked
      const [mx, my] = look.hats[0];
      await page.mouse.move(mx + 60, my - 60); await page.mouse.move(mx, my + 30); await wait(400);
      const tip = await S(() => { const t = document.getElementById("tip"); return t.hidden ? "" : t.textContent; });
      await page.mouse.click(mx, my + 30);
      await page.screenshot({ path: `${SHOTS}/${mode}_crew.png` });
      const card = await S(() => !document.getElementById("card").hidden);
      const waves = await said();
      // (a wave asked for is seen to its end though nothing else is to move, and then it is still again; from
      // farther back, where a picture without a graphics card is a second's work and not seven)
      await S(() => { SBV2.engine.fly(6373356, 2127752, 100, 60, 400, 0); SBV2.kick(); });
      const waved = await page.waitForFunction(() => !JSON.parse(SBV2.engine.crew_said(undefined)).waves, null, { timeout: 150000 }).then(() => true, () => false);
      const after = (await said()).clock;
      // let things move, and they do: the clock of what they are about goes on, and pictures are asked for
      await S(() => { SBV2.engine.set_flow(true); SBV2.kick(); });
      const c0 = (await said()).clock;
      const went = await page.waitForFunction(c => JSON.parse(SBV2.engine.crew_said(undefined)).clock > c + 0.15, c0, { timeout: 90000 }).then(() => true, () => false);
      const moving = await said();
      await S(() => { SBV2.engine.set_flow(false); SBV2.kick(); });
      // the walk to the water with the drawing rolled up: neither of them where they were, and still side by side
      await said(30); await S(() => { SBV2.kick(); return SBV2.settled(90000); });
      const later = await said();
      const apart = Math.hypot(later.at[0][0] - later.at[1][0], later.at[0][1] - later.at[1][1]) / later.times, off = Math.hypot(later.at[0][0] - near.at[0][0], later.at[0][1] - near.at[0][1]);
      // with a tool in hand the click is the tool's
      await said(8);
      await go(6373356, 2127752, 100, 14, 26);
      await S(() => { document.querySelector('#tools [data-tool="distance"]').click(); });
      await page.mouse.click(mx, my + 30); await wait(300);
      const tool = await S(() => ({ waves: JSON.parse(SBV2.engine.crew_said(undefined)).waves, armed: document.querySelector('#tools [data-tool="distance"]').getAttribute("aria-pressed") }));
      await page.keyboard.press("Escape"); await page.keyboard.press("Escape");
      // found by a word in the box
      await page.keyboard.press("Control+k"); await page.keyboard.type("engineers"); await wait(150);
      const row = await S(() => SBV2.palette.rows()[0]);
      await page.keyboard.press("Escape");
      check(mode, "two engineers stand on the bench over the impoundment with a drawing: not drawn from far off, seen when one comes near, and while nothing is to move they stand still and ask for no picture", !far.seen && nobody && near.seen && !near.acts && near.sheet > 0 && look.n.blue > 60 && look.n.lime > 40 && look.n.orange > 40 && idle === 0 && still.clock === 8, JSON.stringify({ far, near, look, idle, still: still.clock }));
      check(mode, "one of them is named under the pointer; a click has them wave, and opens no card", tip === "Mo" && !card && waves.waves && !still.waves, JSON.stringify({ tip, card, waves: waves.waves }));
      check(mode, "when things may move they go about together, never more than a few feet apart, and a wave comes to an end; a tool in hand has its click; and a word in the box finds them", went && waved && after === 8 && moving.acts && off > 5 && apart > 2 && apart < 6 && !tool.waves && tool.armed === "true" && row === "Mo and John, out on the site", JSON.stringify({ went, waved, after, off, apart, tool, row }));
      await S(f => { SBV2.engine.set_flow(f); SBV2.tools.stop(); SBV2.engine.work_clear(); SBV2.tools.touched(); document.getElementById("card").hidden = true; }, flow);
    }
    // ---- a link to what is on the view: copied from the views panel, and a page opened on it has the same view, the same
    // layers, the same ground and the same card — and leaves what the visitor's own page remembers alone
    if (mode === "gl") {
      await page.context().grantPermissions(["clipboard-read", "clipboard-write"]).catch(() => {});
      const kept = await S(() => localStorage.getItem("sbv2.layers.v2"));
      const url = await S(async () => {
        const E = SBV2.engine;
        E.fly(6371742, 2128411, 30, 40, 900, 0); SBV2.ground.set("slope", false);
        for (const l of JSON.parse(E.layers()).layers) if (!l.id.startsWith("mywork/")) E.set_layer(l.id, ["framework/dus", "framework/piles"].includes(l.id), l.opacity);
        SBV2.kick();
        await SBV2.settled();
        globalThis.__head("start"); document.getElementById("viewLink").click();
        await new Promise(r => setTimeout(r, 400));
        return { text: await navigator.clipboard.readText().catch(() => ""), said: document.getElementById("toast").textContent, eye: Array.from(E.camera()) };
      });
      const cx = await page.context().browser().newContext({ viewport: { width: 1280, height: 800 }, storageState: await page.context().storageState() }), other = await cx.newPage();
      const bare = page.url().split("?")[0], to = `${bare}?gl&noimg&px=6&${url.text.split("?")[1]}&open=${encodeURIComponent("framework/dus|DU-3")}`;
      await other.goto(to);
      await other.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 120000 });
      const card = await other.waitForFunction(() => { const c = document.getElementById("card"); return !c.hidden && /DU-3/.test(c.textContent); }, null, { timeout: 90000 }).then(() => true, () => false);
      const there = await other.evaluate(() => ({ eye: Array.from(SBV2.engine.camera()), on: JSON.parse(SBV2.engine.layers()).layers.filter(l => l.on && !l.id.startsWith("mywork/")).map(l => l.id).sort().join(), wear: SBV2.ground.said().wear, kept: localStorage.getItem("sbv2.layers.v2") }));
      await cx.close();
      const near = [0, 1, 3, 4, 5].every(i => Math.abs(there.eye[i] - url.eye[i]) < (i < 2 ? 1.5 : i === 5 ? 1.5 : 0.1));
      check(mode, "a link copied from the views panel opens on the same view, layers, ground and card, and changes nothing the visitor's page remembers", /view=6371742,2128411,30,40,900&on=framework\/dus,framework\/piles&ground=slope$/.test(url.text) && url.said === "A link to this view is copied." && near && there.on === "framework/dus,framework/piles" && there.wear === "slope" && card && there.kept === kept, JSON.stringify({ url: url.text, said: url.said, there, card, near }));
      await S(k => { SBV2.ground.set("photo", false); if (k) { const was = JSON.parse(k); for (const l of JSON.parse(SBV2.engine.layers()).layers) if (was[l.id]) SBV2.engine.set_layer(l.id, !!was[l.id][0], was[l.id][1]); } else for (const l of JSON.parse(SBV2.engine.layers()).layers) if (["base/place_names", "base/trees", "base/buildings"].includes(l.id)) SBV2.engine.set_layer(l.id, true, l.opacity); SBV2.kick(); }, kept);
    }
    // ---- what was made is measured on the survey's finest ground wherever the eye is: from far off, where the view
    // holds only coarse tiles, a point and a line say what they say from close by; what is outside the survey says so
    {
      const wait = ms => page.waitForTimeout(ms);
      const still = async () => { await wait(300); await page.waitForFunction(() => { const e = SBV2.engine.camera().join(), same = window.__eye === e; window.__eye = e; return same; }, null, { polling: 700, timeout: 60000 }); await S(() => SBV2.settled()); };
      const at = [6371742.4, 2128411.3], to = [6372391.7, 2128902.9], off = [6366900, 2121900];
      await S(() => { SBV2.engine.work_clear(); SBV2.tools.touched(); SBV2.engine.fly(6372500, 2128000, NaN, NaN, 60000, NaN); });
      await still();
      const far = await S(async ([at, to, off]) => {
        const E = SBV2.engine, coarse = E.ground_at(...at);
        E.work_add("point", new Float64Array(at), "Far point"); E.work_add("distance", new Float64Array([...at, ...to]), "Far line"); E.work_add("point", new Float64Array(off), "Off the survey");
        SBV2.tools.touched();
        const first = E.work_sure();
        for (const t = performance.now(); !E.work_sure() && performance.now() - t < 60000;) await new Promise(r => setTimeout(r, 50));
        return { coarse, first, sure: E.work_sure(), csv: E.work_export("csv"), geo: JSON.parse(E.work_export("geojson-6418")).features.map(f => f.properties), eye: E.camera()[5] };
      }, [at, to, off]);
      // from close by: the view itself holds the finest ground there
      await S(([x, y]) => SBV2.engine.fly(x, y, NaN, NaN, 300, NaN), at);
      await still();
      const near = await S(([x, y]) => SBV2.engine.ground_at(x, y), at);
      const again = await S(() => SBV2.engine.work_export("csv"));
      const z = far.geo[0].ground_ft;
      check(mode, "a point and a line made from far off are measured on the survey's finest ground, the same as from close by; a point outside the survey says whose ground it is on", far.eye > 20000 && far.sure && Math.abs(z - near) < 0.011 && far.csv === again && /ground_from$/.test(far.csv.split("\n")[0]) && far.csv.split("\n")[1].endsWith("site lidar") && far.csv.split("\n")[3].endsWith("USGS 3DEP outside the survey") && far.geo[2].ground_from === "USGS 3DEP outside the survey" && far.geo[0].ground_from === undefined && far.geo[1].ground_lowest_ft < far.geo[1].ground_highest_ft, `${z} ft from ${Math.round(far.eye)} ft off (the view there had ${far.coarse.toFixed(2)}), ${near.toFixed(2)} from close by; all in at once: ${far.first}`);
      await S(() => { SBV2.engine.work_clear(); SBV2.tools.touched(); });
      await wait(300);
    }
    // ---- what the page says when the network fails: single requests are failed, held or answered with something else, and
    // what is said in their place, that Try again works, and that nothing wrong is drawn meanwhile, is looked at. On a
    // page of its own, in a browser of its own keeping: nothing here has been fetched before
    if (mode === "gl") {
      const gate = await S(() => localStorage.getItem("sbmm.gate.v1"));
      const cx = await page.context().browser().newContext({ viewport: { width: 1280, height: 800 }, serviceWorkers: "block" });
      await cx.addInitScript(g => { try { localStorage.setItem("sbmm.gate.v1", g); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, gate);
      const url = `${page.url().split("?")[0]}?gl&noimg&px=6`;
      // what the network does to each request: a kind of failure by a part of its address, and how many times
      const faults = new Map();
      const held = [];
      const rule = async route => {
        const at = route.request().url(), f = [...faults].find(([part]) => at.includes(part));
        if (!f || f[1].times === 0) return route.continue();
        f[1].times--;
        if (f[1].hold) { held.push(route); return; }
        return f[1].status ? route.fulfill({ status: f[1].status, contentType: "text/html", body: "<html>no</html>" }) : f[1].body !== undefined ? route.fulfill({ status: 200, contentType: f[1].type ?? "application/octet-stream", body: f[1].body }) : route.abort();
      };
      const fail = (part, how = { status: 503 }, times = Infinity) => faults.set(part, { ...how, times });
      const np = await cx.newPage();
      const errs = [];
      np.on("pageerror", e => errs.push(e.message));
      await np.route("**/*", rule);
      const N = (f, a) => np.evaluate(f, a);
      const until = (f, a, ms = 30000) => np.waitForFunction(f, a, { timeout: ms }).then(() => true, () => false);
      // (no file's name, no hash, nothing of how the app is built)
      const plain = t => !!t && !/[0-9a-f]{12}|\.bin|\.wasm|web ?assembly|fetch|json|undefined|null\b|503/i.test(t);

      // the page's own first file fails once: it is asked for again, and the page opens
      fail("pack/boot.bin", { status: 503 }, 1);
      await np.goto(url);
      const opened = await until(() => globalThis.SBV2 !== undefined, null, 180000);
      check(mode, "the pack's index failing once does not stop the page: it is asked for again", opened && faults.get("pack/boot.bin").times === 0);
      faults.clear();
      await N(() => SBV2.settled(60000));

      // a boring's log and its row
      const sb = await N(() => { const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.logs); return { id: l.id, label: l.label, prefix: l.logs, log: SBV2.engine.chunk_name(l.logs + "SB-12"), log10: SBV2.engine.chunk_name(l.logs + "SB-10"), props: SBV2.engine.chunk_name(l.props) }; });
      fail(sb.log); fail(sb.props);
      await N(() => SBV2.palette.open("SB-12"));
      await until(() => SBV2.palette.rows()[0] === "SB-12");
      await np.locator("#palette li").first().click();
      const cut = await until(() => !!document.querySelector("#card > .failed"));
      const said = await N(() => ({ text: document.querySelector("#card > .failed")?.textContent, strip: !!document.querySelector("#card .log svg"), head: document.querySelector("#card header b")?.textContent }));
      faults.clear();
      await np.click("#card > .failed button");
      const whole = await until(() => !!document.querySelector("#card .log svg") && !document.querySelector("#card > .failed") && !!document.querySelector("#card dt.fold"));
      check(mode, "a boring whose log and attributes did not load says so on its card, in words; Try again brings both", cut && said.head === "SB-12" && !said.strip && /^Its log and its attributes did not load: .+\. Try again$/.test(said.text) && plain(said.text) && whole, JSON.stringify({ said, whole, errs }));

      // a fence through a hole whose log did not load
      fail(sb.log10);
      await N(() => { SBV2.tools.fenceThrough("SB-9 SB-10 SB-11"); });
      const lacks = await until(() => SBV2.section.said()?.lost.length === 1 && !!document.querySelector("#section > .failed"));
      const f1 = await N(() => ({ ...SBV2.section.said(), text: document.querySelector("#section > .failed")?.textContent, drawn: !!document.querySelector('#section .fnlost[data-hole="SB-10"]'), across: document.querySelectorAll("#section .fnband, #section .fncorr").length, card: [...document.querySelectorAll("#card dt")].find(d => d.textContent === "Log not loaded")?.nextElementSibling.textContent, what: document.querySelector("#section .what").textContent }));
      faults.clear();
      // (the section asks once more of itself when the view has come to rest: the button, if it is still there)
      await np.locator("#section > .failed button").click({ timeout: 4000 }).catch(() => {});
      const joined = await until(() => SBV2.section.said()?.lost.length === 0 && SBV2.section.said()?.bands > 0);
      const f2 = await N(() => ({ ...SBV2.section.said(), text: document.querySelector("#section > .failed")?.textContent ?? "" }));
      check(mode, "a fence through a hole whose log did not load draws it as that and joins nothing across it; with the log here it is a section again", lacks && f1.holes.map(h => h.id).join() === "SB-9,SB-10,SB-11" && f1.lost.join() === "SB-10" && f1.bands === 0 && f1.across === 0 && f1.drawn && /^SB-10: its log did not load, and nothing is joined across: .+Try again$/.test(f1.text) && plain(f1.text) && /1 with no log/.test(f1.what) && joined && f2.bands === 5 && f2.text === "", JSON.stringify({ f1, joined, bands: f2.bands }));
      await N(() => { SBV2.section.close(); document.getElementById("card").hidden = true; });

      // a layer that does not come: said at the foot of the page, brought by its button; and one that comes by itself with
      // nobody touching the view
      const row = id => N(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id), id);
      const some = await N(() => { const own = l => { SBV2.engine.set_layer(l.id, true, l.opacity); SBV2.engine.frame(performance.now()); const k = SBV2.engine.wanted().find(w => w.startsWith("v/")); SBV2.engine.set_layer(l.id, false, l.opacity); return k?.split(" ")[1]; }; return JSON.parse(SBV2.engine.layers()).layers.filter(l => !l.on && !l.loaded && l.props && !l.logs && !l.worked && l.picture === null && l.values === null).slice(0, 4).map(l => ({ id: l.id, label: l.label, chunk: own(l), props: SBV2.engine.chunk_name(l.props) })); });
      const [one, other, tabA, tabB] = some;
      fail(one.chunk);
      await N(id => { SBV2.engine.set_layer(id, true, 1); SBV2.kick(); }, one.id);
      const foot = await until(() => /did not load/.test(document.getElementById("net")?.textContent ?? ""));
      const line = await N(() => document.getElementById("net").textContent);
      faults.clear();
      // (pressed at once: left alone it would come by itself, which is the next check)
      await N(() => document.querySelector("#net button")?.click());
      const came = await until(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded && document.getElementById("net").hidden, one.id, 30000);
      check(mode, "a layer that did not load is said in one line at the foot of the page, and Try again brings it", foot && line === "1 layer did not load · Try again" && came, JSON.stringify({ line, came, one }));
      fail(other.chunk, { status: 503 }, 2);
      await N(id => { SBV2.engine.set_layer(id, true, 1); SBV2.kick(); }, other.id);
      await np.waitForTimeout(500);
      const at0 = await N(() => SBV2.frames);
      const alone = await until(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded, other.id, 20000);
      check(mode, "a layer that fails twice comes by itself with the view at rest", alone && (await row(other.id)).loaded, `frames ${at0} to ${await N(() => SBV2.frames)}`);

      // two tables asked for one after the other, the first one's rows coming last; and one that fails
      fail(tabA.props, { hold: true }, 1);
      await N(ids => { for (const id of ids) SBV2.engine.set_layer(id, true, 1); SBV2.kick(); }, [tabA.id, tabB.id]);
      await until(ids => ids.every(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded), [tabA.id, tabB.id]);
      // (the row's own controls: its … and then Table)
      const openTable = async l => {
        await N(id => { SBV2.shell.fold(false); SBV2.panel.showRow(id); }, l.id);
        const r = np.locator(`#layers .row[data-layer="${l.id}"]`);
        if ((await r.locator(".more").getAttribute("aria-expanded")) !== "true") await r.locator(".more").click();
        await np.locator("#layers .strip button", { hasText: "Table" }).first().click();
      };
      await openTable(tabA);
      await openTable(tabB);
      const isB = await until(() => /row/.test(document.querySelector("#table .what").textContent));
      const rowsB = await N(() => document.querySelector("#table table")?.textContent.slice(0, 400));
      for (const r of held.splice(0)) await r.continue();
      await np.waitForTimeout(800);
      const race = await N(() => ({ title: document.querySelector("#table b").textContent, rows: document.querySelector("#table table")?.textContent.slice(0, 400), shown: document.querySelector("#table .what").textContent }));
      await N(() => document.querySelector("#table .close").click());
      const third = await N(ids => { const l = JSON.parse(SBV2.engine.layers()).layers.find(l => !ids.includes(l.id) && l.props && !l.logs && !l.worked && l.picture === null && l.values === null && l.features > 0); SBV2.engine.set_layer(l.id, true, 1); SBV2.kick(); return { id: l.id, label: l.label, props: SBV2.engine.chunk_name(l.props) }; }, some.map(l => l.id));
      fail(third.props);
      await until(id => JSON.parse(SBV2.engine.layers()).layers.find(l => l.id === id).loaded, third.id);
      await openTable(third);
      const none = await until(() => !!document.querySelector("#table .failed"));
      const noTable = await N(() => document.querySelector("#table .failed")?.textContent);
      faults.clear();
      await np.click("#table .failed button");
      const table = await until(() => !!document.querySelector("#table table"));
      check(mode, "the table shows the rows of the layer it is headed by, whichever layer's came last; a table that did not load says so and is brought by Try again", isB && race.title === tabB.label && race.rows === rowsB && none && /^The table did not load: .+Try again$/.test(noTable) && plain(noTable) && table, JSON.stringify({ race: { ...race, rows: race.rows?.slice(0, 60) }, noTable, table }));
      await N(() => document.querySelector("#table .close").click());
      // and the same layer as a file: with its attributes, or not at all
      fail(third.props, { status: 503 }, 1);
      const files = await N(async id => { const a = await SBV2.layerText(id, "geojson-6418"), b = await SBV2.layerText(id, "geojson-6418"); return { why: a.why, none: a.text === "", then: b.why ?? "", props: Object.keys(JSON.parse(b.text).features[0].properties).length }; }, third.id);
      check(mode, "a layer whose attributes did not load is not written without them", files.none && /was not written: its attributes did not load\. The site answered with an error\.$/.test(files.why) && plain(files.why) && files.then === "" && files.props > 2, JSON.stringify(files));

      // two logs side by side, one of which did not come
      const beside = await N(() => { const l = JSON.parse(SBV2.engine.layers()).layers.find(l => l.logs); return { layer: l.id, prefix: l.logs }; });
      const logs = await N(p => Object.fromEntries(JSON.parse(SBV2.engine.feature_names(p.layer)).map(id => [SBV2.engine.chunk_name(p.prefix + id), id])), beside);
      const near = await N(async p => { await SBV2.logsheet.open(p.layer, p.prefix, "SB-40"); return SBV2.logsheet.said().hole; }, beside);
      for (const f in logs) if (logs[f] !== "SB-40" && !/SB-(9|10|11|12)$/.test(logs[f])) fail(f, { status: 503 });
      await np.click('#logsheet .tabs button[data-v="compare"]');
      const alone1 = await until(() => !!document.querySelector("#logsheet .pick .failed"));
      const missed = await N(() => document.querySelector("#logsheet .pick .failed")?.textContent);
      faults.clear();
      await np.click("#logsheet .pick .failed button");
      const four = await until(() => document.querySelectorAll("#logsheet .body text.who").length === 4 && !document.querySelector("#logsheet .pick .failed"));
      check(mode, "a log compared that did not come is named as that beside the ones that did, and is brought by Try again", near === "SB-40" && alone1 && /^SB-.+ did not load: The site answered with an error\. Try again$/.test(missed) && four, JSON.stringify({ missed, four }));
      await np.click("#logsheet .close");

      // the analyses' own engine fails to come once: that analysis is refused in words, and the next one runs
      // (on a page that has not had it yet)
      fail("sbmm_compute_bg", { status: 503 }, 99);
      await np.reload();
      await until(() => globalThis.SBV2 !== undefined, null, 120000);
      const w1 = await N(() => SBV2.compute.run({ kind: "elev", x: 6371500, y: 2129000 }).then(r => String(r.z), e => e.message));
      faults.clear();
      const w2 = await N(() => SBV2.compute.run({ kind: "elev", x: 6371500, y: 2129000 }).then(r => r.z, e => e.message));
      check(mode, "analyses are not dead for the visit because their engine did not come once", w1 === "The site answered with an error" && Math.abs(w2 - 1387.86) < 0.01, JSON.stringify([w1, w2]));

      // the TEM slice's soundings
      const tem = await N(() => SBV2.engine.chunk_name("g/tem"));
      fail(tem);
      await N(() => { SBV2.engine.set_layer("invest/tem_slice", true, 1); SBV2.kick(); SBV2.panel.showRow("invest/tem_slice"); });
      const no = await until(() => !!document.querySelector("#layers .worked .failed"));
      const noSlice = await N(() => ({ text: document.querySelector("#layers .worked .failed")?.textContent, waiting: !!document.querySelector("#layers .worked .failed").closest(".worked").parentElement.querySelector('.row[data-layer="invest/tem_slice"] .wait') }));
      faults.clear();
      await np.locator("#layers .worked .failed button").first().click();
      const sliced = await until(() => !!SBV2.tem.shown() && !document.querySelector("#layers .worked .failed"), null, 60000);
      check(mode, "a TEM slice whose soundings did not come says so under its row and is asked for again there", no && /^No slice: .+Try again$/.test(noSlice.text) && plain(noSlice.text) && !noSlice.waiting && sliced, JSON.stringify({ noSlice, sliced }));
      await N(() => { SBV2.engine.set_layer("invest/tem_slice", false, 1); SBV2.kick(); });

      // a card is of the thing it was opened on: another deleted above it, its own name changed, itself undone
      const own = await N(async () => {
        const wait = ms => new Promise(r => setTimeout(r, ms)), T = SBV2.tools, E = SBV2.engine, card = document.getElementById("card");
        const sq = (x, y, s) => new Float64Array([x, y, x + s, y, x + s, y + s, x, y + s]);
        const from = T.made().length;
        E.work_add("area", sq(6371300, 2129000, 100), "First"); E.work_add("area", sq(6371500, 2129000, 200), "Second"); E.work_add("area", sq(6371900, 2129000, 400), "Third");
        T.touched();
        const [a, b] = T.made().slice(from);
        T.onMade(b.id);
        await wait(200);
        T.remove(a.id);
        // the ring the card's own button asks an analysis of
        const run = SBV2.compute.run.bind(SBV2.compute), jobs = [];
        SBV2.compute.run = j => { jobs.push(j); return run(j); };
        [...card.querySelectorAll(".acts button")].find(x => x.textContent === "Volume").click();
        await wait(50);
        SBV2.compute.run = run;
        const out = { head: card.querySelector("header b").textContent, second: b.name, ring: jobs[0]?.ring?.[0]?.join() };
        T.rename(b.id, "Renamed");
        await wait(100);
        out.renamed = card.hidden ? "" : card.querySelector("header b").textContent;
        document.getElementById("undo").click();
        await wait(100);
        out.back = card.hidden ? "" : card.querySelector("header b").textContent;
        document.getElementById("undo").click();
        await wait(100);
        out.still = card.hidden ? "" : card.querySelector("header b").textContent;
        T.remove(b.id);
        await wait(100);
        out.gone = card.hidden;
        while (T.made().length > from && E.work_undo()) {}
        T.touched();
        return out;
      });
      check(mode, "a card is of the thing it was opened on: one deleted above it does not make it another's, a new name and an undo are shown on it, and it goes when its thing does", own.head === own.second && own.ring === "6371500,2129000" && own.renamed === "Renamed" && own.back === own.second && own.still === own.second && own.gone === true, JSON.stringify(own));

      // a newer version put up while the page is open: a file of this one's is gone, and the list on the site is another's
      const late = await N(() => SBV2.engine.chunk_name("a/runoff"));
      fail(late, { status: 404 });
      fail("shell.json", { body: JSON.stringify({ files: ["assets/index-ZZZZZZZZ.js", "index.html"] }), type: "application/json" });
      await N(() => document.dispatchEvent(new CustomEvent("sbv2:storm")));
      await until(() => !!document.querySelector("#storm .failed"));
      const newer = await N(() => ({ storm: document.querySelector("#storm .failed")?.textContent, foot: document.getElementById("net").textContent, button: document.querySelector("#net button")?.textContent }));
      check(mode, "a file gone because a newer version was put up is said as that, with Reload; the design storms are not said to be missing from the pack", newer.storm === "The design storms did not load: A newer version is out. Try again" && newer.foot === "A newer version is out · Reload" && newer.button === "Reload", JSON.stringify(newer));
      faults.clear();
      check(mode, "none of it raised an error on the page", errs.length === 0, errs.join(" | ").slice(0, 300));

      // the idle lock counts every tab: one left alone is not locked while another is in use, and is once none is
      const idle = await N(async () => {
        const wait = ms => new Promise(r => setTimeout(r, ms));
        localStorage.setItem("sbmm.gate.idle", "0.04");
        for (let k = 0; k < 16; k++) { localStorage.setItem("sbmm.gate.active", String(Date.now())); await wait(500); }
        const used = SBV2.gate.locked;
        for (let k = 0; k < 40 && !SBV2.gate.locked; k++) await wait(250);
        return { used, left: SBV2.gate.locked, forgot: localStorage.getItem("sbmm.gate.v1") === null };
      });
      check(mode, "a tab is not locked while another tab of the app is in use, and is locked once none is", !idle.used && idle.left && idle.forgot, JSON.stringify(idle));

      // whatever is stored, the page starts; a start the network stops says that and not that the browser is too old
      await N(() => { SBV2.engine.work_add("point", new Float64Array([6371500, 2129000]), "Kept"); SBV2.tools.touched(); });
      await cx.addInitScript(() => { if (!sessionStorage.getItem("nasty")) return; const bad = { "sbv2.layers.v2": "null", "sbv2.classes.v1": "{\"base/x\":{\"away\":5},\"design/gis_exc\":null}", "sbv2.ground.v1": "5", "sbv2.sun.v1": "[null,1e999]", "sbv2.tem.v1": "[]", "sbv2.temmap.v1": "\"x\"", "sbv2.water.v1": "[7]", "sbv2.view.v1": "{\"x\":\"far\"}", "sbv2.views.v1": "{}" }; for (const k in bad) localStorage.setItem(k, bad[k]); });
      await N(() => sessionStorage.setItem("nasty", "1"));
      await np.goto(url);
      const nasty = await until(() => globalThis.SBV2 !== undefined, null, 120000);
      const kept = nasty && (await N(() => ({ made: SBV2.tools.made().map(m => m.name).join(), rows: document.querySelectorAll("#layers .group").length, bad: document.getElementById("fatal").hidden })));
      check(mode, "the page starts whatever is stored for its settings, with what was made", nasty && /Kept/.test(kept.made) && kept.rows >= 1 && kept.bad, JSON.stringify(kept));
      await N(() => sessionStorage.removeItem("nasty"));
      fail("pack/boot.bin");
      await np.goto(url);
      const stopped = await until(() => !document.getElementById("fatal").hidden, null, 60000);
      const fatal = await N(() => document.getElementById("fatal").innerText);
      check(mode, "a start the network stops says so, with Reload, and blames nothing else", stopped && /^The site did not load/.test(fatal) && !/WebGL/.test(fatal) && /Reload/.test(fatal) && plain(fatal), JSON.stringify(fatal));
      faults.clear();

      // the password on a page that is given no sum to check it with (a plain http address)
      const gp = await page.context().browser().newContext({ viewport: { width: 1000, height: 700 }, serviceWorkers: "block" }).then(c => c.newPage());
      await gp.addInitScript(() => Object.defineProperty(Crypto.prototype, "subtle", { get: () => undefined }));
      await gp.goto(url);
      await gp.fill("#gatePw", "not the password");
      await gp.keyboard.press("Enter");
      const refused = await gp.waitForFunction(() => /not the password/.test(document.querySelector("#gate .note").textContent), null, { timeout: 60000 }).then(() => true, () => false);
      check(mode, "the password is checked on a plain http address too, and a wrong one is refused", refused && (await gp.evaluate(() => crypto.subtle === undefined && !document.getElementById("gate").hidden && localStorage.getItem("sbmm.gate.v1") === null)));
      await gp.context().close();
      await cx.close();
    }

    // ---- the offline copy (last: it reloads the page): the hosted app is kept on the device when asked, opens with the
    // server gone — the view, a chunk the engine does not ask for itself, an analysis — and is let go again when asked
    if (file) check(mode, "a folder on the disk has no offline copy to keep: it is one", await S(() => SBV2.offline === null && ![...document.querySelectorAll("#keys h3")].some(h => h.textContent === "Offline copy")));
    else if (mode === "gl") {
      const first = await S(async () => { const st = await SBV2.offline.state(); return { st, said: SBV2.offline.said(), section: [...document.querySelectorAll("#keys h3")].some(h => h.textContent === "Offline copy") }; });
      const why = await S(() => SBV2.offline.keep());
      const kept = await S(async () => ({ st: await SBV2.offline.state(), said: SBV2.offline.said(), chunks: (await (await caches.open(SBV2.offline.names().pack)).keys()).length, want: SBV2.engine.chunk_files().length }));
      down = true;
      let off = null;
      try {
        await page.reload();
        await page.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 120000 });
        off = await S(async () => { const still = await SBV2.settled(180000); const b = await SBV2.stream.fetchChunk("g/sheets"); const job = await SBV2.compute.run({ kind: "elev", x: 6371500, y: 2129000 }).catch(e => ({ why: String(e) })); return { still, frames: SBV2.frames, sheets: b ? JSON.parse(new TextDecoder().decode(b)).length : 0, z: job.z ?? null, said: SBV2.offline.said() }; });
      } catch (e) { off = { why: String(e).slice(0, 200) }; }
      down = false;
      const gone = off.why ? null : await S(async () => { await SBV2.offline.drop(); return { st: await SBV2.offline.state(), caches: await caches.keys(), said: SBV2.offline.said() }; });
      check(mode, "an offline copy is kept when asked for and not before: the page's own files and every chunk of the pack", first.section && first.st.kept === null && /^None kept\. A copy is the whole app, 1\d\d MB/.test(first.said) && why === "" && kept.st.kept?.files >= kept.want + 6 && kept.st.missing === 0 && kept.chunks === kept.want && kept.want > 4000 && /^Kept on \d{4}-\d\d-\d\d: this opens with no signal\.$/.test(kept.said), `"${first.said}" → ${JSON.stringify(kept)} ${why}`);
      check(mode, "with the server gone the kept copy opens: the view is drawn, a chunk is read and an analysis runs; asked to, it is let go", !!off && !off.why && off.still && off.frames > 3 && off.sheets === 20 && Math.abs(off.z - 1387.86) < 0.01 && gone?.st.kept === null && gone.caches.length === 0 && /^None kept/.test(gone.said), `${JSON.stringify(off)} → ${JSON.stringify(gone)}`);
    }
  } catch (e) {
    check(mode, "the run completed", false, String(e).slice(0, 300) + " | " + logs.slice(-4).join(" | "));
  }
  await browser.close();
}
srv.close();
console.table(table);
console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
