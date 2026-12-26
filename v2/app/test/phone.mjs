// V2 on a phone: the hosted build on an iPhone's screen, with fingers.
//
//   xvfb-run -a -s "-screen 0 1600x1000x24" node test/phone.mjs
//
// What the desktop suite cannot show: that the page boots from little, cannot
// be scrolled out from under its own chrome, that the layers panel and the
// card fit the screen and stay clear of each other, and that a tap, one finger
// and two fingers do what a hand expects. PASS/FAIL lines; any FAIL exits 1.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const DIST = path.resolve(HERE, "../dist/hosted");
const SHOTS = path.join(HERE, "shots");
fs.mkdirSync(SHOTS, { recursive: true });
const CHROME = process.env.CHROME_BIN || (fs.existsSync("/opt/pw-browsers/chromium") ? "/opt/pw-browsers/chromium" : undefined);
const GATE_HASH = /var\s+HASH\s*=\s*"([0-9a-f]{64})"/.exec(fs.readFileSync(path.resolve(HERE, "../../../js/gate.js"), "utf8"))[1];
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".bin": "application/octet-stream" };
let served = 0;
const srv = http.createServer((q, s) => {
  const f = path.join(DIST, decodeURIComponent(q.url.split("?")[0]).replace(/\/$/, "/index.html"));
  fs.readFile(f, (e, d) => {
    if (e) { s.writeHead(404); s.end(); return; }
    if (f.includes(`${path.sep}pack${path.sep}`)) served += d.length;
    s.writeHead(200, { "content-type": MIME[path.extname(f)] || "application/octet-stream" });
    s.end(d);
  });
});
await new Promise(r => srv.listen(0, r));

let failed = 0;
const check = (name, ok, detail = "") => { if (!ok) failed++; console.log(`${ok ? "PASS" : "FAIL"} [phone] ${name}${detail ? "  " + detail : ""}`); };

const browser = await chromium.launch({ args: ["--use-angle=swiftshader", "--ignore-gpu-blocklist", "--no-sandbox", "--disable-gpu-watchdog"], headless: false, executablePath: CHROME });
const ctx = await browser.newContext({ ...devices["iPhone 14 Pro"] });
const page = await ctx.newPage();
await page.addInitScript(h => { try { localStorage.setItem("sbmm.gate.v1", JSON.stringify({ h, t: Date.now() })); localStorage.setItem("sbmm.gate.idle", "0"); } catch {} }, GATE_HASH);
const errors = [];
page.on("pageerror", e => errors.push(e.message));
page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
const S = (f, a) => page.evaluate(f, a);
const cdp = await ctx.newCDPSession(page);
const touch = (type, pts) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
const rectOf = id => S(id => { const e = document.getElementById(id); if (!e || e.hidden) return null; const r = e.getBoundingClientRect(); return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width, h: r.height }; }, id);

await page.goto(`http://localhost:${srv.address().port}/index.html?gl`);
await page.waitForFunction("globalThis.SBV2 !== undefined", null, { timeout: 180000 });
const atFirst = served;
await S(() => SBV2.settled());

// ---- it boots from little, and the page is the screen: nothing to scroll
const boot = await S(() => { scrollTo(0, 300); document.body.scrollTop = 300; return { inner: [innerWidth, innerHeight], doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight], scrolled: [scrollY, document.body.scrollTop, document.documentElement.scrollTop], panel: document.getElementById("layers").hidden, pressed: document.getElementById("layersBtn").getAttribute("aria-pressed"), trees: SBV2.stats[16] }; });
check("the app is up after under 3 MB of the pack, and settles its first view under 8", atFirst < 3e6 && served < 8e6, `${(atFirst / 1e6).toFixed(2)} MB at the first frame, ${(served / 1e6).toFixed(2)} MB settled`);
check("the page is the screen: it is no bigger and cannot be scrolled", boot.doc[0] === boot.inner[0] && boot.doc[1] === boot.inner[1] && boot.scrolled.every(v => v === 0), JSON.stringify(boot));
check("the layers panel starts closed, the view to itself", boot.panel && boot.pressed === "false");
await page.screenshot({ path: path.join(SHOTS, "phone_home.png") });

// ---- the layers panel: over the view's own buttons, its rows in reach, and away again
await page.touchscreen.tap(...(await S(() => { const r = document.getElementById("layersBtn").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));
await page.waitForTimeout(300);
const panel = await rectOf("layers");
const tools = await rectOf("tools");
const inPanel = await S(() => {
  const p = document.getElementById("layers"), b = p.getBoundingClientRect();
  const rows = [...p.querySelectorAll(".row")].filter(r => { const q = r.getBoundingClientRect(); return q.top >= b.top && q.bottom <= b.bottom && q.height >= 30; }).length;
  const nav = document.getElementById("nav").getBoundingClientRect();
  const over = document.elementFromPoint(nav.left + nav.width / 2, Math.min(nav.top + 20, b.bottom - 10));
  const dome = p.querySelector(".dome").getBoundingClientRect();
  return { rows, over: !!over && p.contains(over), dome: [dome.width, dome.right <= b.right] };
});
check("the panel opens inside the screen, above the tools, with layer rows a finger can hit, over the view's own buttons", !!panel && panel.l >= 0 && panel.r <= boot.inner[0] && panel.t >= 0 && panel.b <= tools.t && inPanel.rows >= 5 && inPanel.over && inPanel.dome[0] >= 44 && inPanel.dome[1], `${JSON.stringify(panel)} · ${inPanel.rows} rows whole`);
await page.screenshot({ path: path.join(SHOTS, "phone_layers.png") });
await page.touchscreen.tap(...(await S(() => { const r = document.querySelector("#layers .close").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));
await page.waitForTimeout(200);
check("and closes", (await rectOf("layers")) === null);

// ---- two fingers zoom about themselves; one finger moves the ground
const cam0 = await S(() => Array.from(SBV2.engine.camera()));
await touch("touchStart", [[150, 330], [240, 330]]);
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[150 - k * 8, 330], [240 + k * 8, 330]]); await page.waitForTimeout(30); }
await touch("touchEnd", []);
await S(() => SBV2.settled());
const cam1 = await S(() => Array.from(SBV2.engine.camera()));
await touch("touchStart", [[200, 330]]);
for (let k = 1; k <= 8; k++) { await touch("touchMove", [[200 - k * 10, 330 + k * 6]]); await page.waitForTimeout(30); }
await touch("touchEnd", []);
await S(() => SBV2.settled());
const cam2 = await S(() => Array.from(SBV2.engine.camera()));
check("two fingers spreading zoom in, and one finger moves the ground under it", cam1[5] < cam0[5] * 0.6 && Math.abs(cam1[3] - cam0[3]) < 1 && cam2[0] > cam1[0] && cam2[1] > cam1[1] && Math.abs(cam2[5] - cam1[5]) < cam1[5] * 0.02, `range ${Math.round(cam0[5])} -> ${Math.round(cam1[5])} ft; moved ${Math.round(cam2[0] - cam1[0])}, ${Math.round(cam2[1] - cam1[1])} ft`);

// ---- a tap on a decision unit: its card is a sheet above the tools
await S(async () => { SBV2.engine.home(); SBV2.kick(); await SBV2.settled(); });
const hit = await S(() => { for (let y = 120; y < innerHeight - 160; y += 6) for (let x = 20; x < innerWidth - 70; x += 6) { const f = JSON.parse(SBV2.engine.pick_features(x, y)); const d = f.find(o => o.layer === "framework/dus"); if (d && d.inside) return { x, y, name: d.name }; } return null; });
if (hit) await page.touchscreen.tap(hit.x, hit.y);
await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
const card = await rectOf("card");
const head = await S(() => document.querySelector("#card header")?.textContent ?? "");
check("a tap on a decision unit opens its card as a sheet inside the screen, above the tools", !!hit && !!card && head.includes(hit.name) && card.l >= 0 && card.r <= boot.inner[0] && card.b <= tools.t && card.t > boot.inner[1] * 0.3, `${head} · ${JSON.stringify(card)}`);
await page.screenshot({ path: path.join(SHOTS, "phone_card.png") });
await page.touchscreen.tap(...(await S(() => { const r = document.querySelector("#card .close").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));

// ---- a tap low on the screen: the card would cover what was tapped, so the view moves it into sight above the card
const low = await S(async () => {
  const E = SBV2.engine;
  document.getElementById("card").hidden = true;
  // the smallest decision unit, put four fifths of the way down the screen
  const boxes = [0, 1, 2, 3, 4, 5].map(i => { const f = E.ring("framework/dus", i), xs = [], ys = []; for (let k = 0; k < f.length; k += 2) { xs.push(f[k]); ys.push(f[k + 1]); } return { i, mid: [(Math.min(...xs) + Math.max(...xs)) / 2, (Math.min(...ys) + Math.max(...ys)) / 2], size: Math.max(...xs) - Math.min(...xs) }; }).filter(b => b.size > 0).sort((a, b) => a.size - b.size);
  const b = boxes[0];
  E.fly(b.mid[0], b.mid[1], 0, 90, 1800, 0); SBV2.kick();
  await SBV2.settled();
  const ftPx = E.camera()[6];
  E.fly(b.mid[0], b.mid[1] + innerHeight * 0.3 * ftPx, 0, 90, 1800, 0); SBV2.kick();
  await SBV2.settled();
  const at = [innerWidth / 2, innerHeight * 0.8];
  const hit = JSON.parse(E.pick_features(at[0], at[1])).find(o => o.layer === "framework/dus" && o.inside);
  return { ...b, x: at[0], y: at[1], name: hit?.name ?? "", feature: hit?.feature ?? -1, ftPx };
});
if (low.name) {
  await page.touchscreen.tap(low.x, low.y);
  await page.waitForFunction(() => !document.getElementById("card").hidden && document.querySelectorAll("#card dd").length > 0, null, { timeout: 30000 }).catch(() => {});
  await page.waitForTimeout(500);
  await S(() => SBV2.settled());
}
const seen = await S(low => {
  // in plan with north up, where a place is on the screen follows from the camera
  const c = SBV2.engine.camera(), top = document.getElementById("card").getBoundingClientRect().top;
  return { head: document.querySelector("#card header")?.textContent ?? "", top, at: [innerWidth / 2 + (low.mid[0] - c[0]) / c[6], innerHeight / 2 - (low.mid[1] - c[1]) / c[6]], range: c[5] };
}, low);
check("a tap low on the screen opens the card, and the view moves what was tapped into sight above it, at the scale it had", !!low.name && low.feature === low.i && seen.head.includes(low.name) && low.y > seen.top && Math.abs(seen.at[0] - boot.inner[0] / 2) < 6 && Math.abs(seen.at[1] - seen.top / 2) < 6 && Math.abs(seen.range - 1800) < 20, `${low.name} tapped at y ${Math.round(low.y)}, the card's top at ${Math.round(seen.top)}; now at ${seen.at.map(Math.round).join(", ")}`);
await S(() => { document.getElementById("card").hidden = true; });

// ---- a boring found by name: the panel steps aside, and the log fits the sheet
await page.touchscreen.tap(...(await S(() => { const r = document.getElementById("layersBtn").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; })));
await page.waitForTimeout(200);
await S(() => document.querySelector("#layers .find input").focus());
await page.keyboard.type("SB-9");
await page.waitForFunction(() => document.querySelectorAll("#layers .place").length > 0, null, { timeout: 30000 }).catch(() => {});
await page.keyboard.press("Enter");
await page.waitForFunction(() => !!document.querySelector("#card dd.log svg"), null, { timeout: 60000 }).catch(() => {});
await S(() => SBV2.settled());
const log = await S(() => { const c = document.getElementById("card"), svg = c.querySelector("dd.log svg"), dl = c.querySelector("dl"); const r = c.getBoundingClientRect(); return { panel: document.getElementById("layers").hidden, under: JSON.parse(SBV2.engine.pick_features(innerWidth / 2, r.top / 2)).map(o => o.name), head: c.querySelector("header")?.textContent ?? "", wide: svg ? svg.getBoundingClientRect().width : 0, room: dl.clientWidth, scrolls: dl.scrollHeight > dl.clientHeight, r: [r.left, r.top, r.right, r.bottom], doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight, scrollY] }; });
check("a boring found by name: the panel steps aside, the hole is in the middle of what the sheet leaves in sight, and its log fits the sheet and scrolls inside it", log.panel && log.under.includes("SB-9") && /SB-9/.test(log.head) && log.wide >= 250 && log.wide <= log.room && log.scrolls && log.r[0] >= 0 && log.r[2] <= boot.inner[0] && log.r[3] <= tools.t && log.doc[0] === boot.inner[0] && log.doc[1] === boot.inner[1] && log.doc[2] === 0, JSON.stringify(log));
await page.screenshot({ path: path.join(SHOTS, "phone_log.png") });

// ---- a fence's section: a drawer across the screen that scrolls across a drawing kept wide enough to read
const sec = await S(async () => {
  const E = SBV2.engine, id = JSON.parse(E.layers()).layers.find(l => l.logs).id;
  const names = JSON.parse(E.feature_names(id)), xy = E.feature_points(id);
  const through = ["SB-9", "SB-10", "SB-11"];
  const pts = through.map(n => { const i = names.indexOf(n); return [xy[i * 2], xy[i * 2 + 1]]; });
  const fid = E.work_add_fence(new Float64Array(pts.flat()), through, "");
  await SBV2.section.open(fid);
  await SBV2.settled();
  const el = document.getElementById("section"), r = el.getBoundingClientRect(), d = el.querySelector(".draw");
  // the fence is in sight above the drawer: the middle of its box is the ground under the middle of what the drawer leaves
  const mid = [0, 1].map(k => (Math.min(...pts.map(p => p[k])) + Math.max(...pts.map(p => p[k]))) / 2);
  const g = E.pick(innerWidth / 2, r.top / 2);
  const under = Math.hypot(g[0] - mid[0], g[1] - mid[1]) / E.camera()[6];
  const out = { said: SBV2.section.said(), box: [r.left, r.top, r.right, r.bottom], scroll: [d.scrollWidth, d.clientWidth], card: getComputedStyle(document.getElementById("card")).display, doc: [document.documentElement.scrollWidth, document.documentElement.scrollHeight, scrollY], under, cam: Array.from(E.camera()) };
  E.work_remove(fid);
  SBV2.section.refresh();
  await new Promise(r => setTimeout(r, 100));
  return { ...out, gone: el.hidden };
});
check("a fence's section is a drawer inside the screen, above the tools, that scrolls across a drawing wide enough to read; the fence is in sight above it", !!sec.said && sec.said.holes.map(h => h.id).join() === "SB-9,SB-10,SB-11" && sec.said.w >= 600 && sec.scroll[0] > sec.scroll[1] && sec.box[0] >= 0 && sec.box[2] <= boot.inner[0] && sec.box[3] <= tools.t && sec.box[1] > 100 && sec.doc[0] === boot.inner[0] && sec.doc[1] === boot.inner[1] && sec.doc[2] === 0 && sec.under < 6 && sec.gone, `${JSON.stringify(sec.box)} · drawing ${sec.said?.w} px in ${sec.scroll[1]} · the fence's middle ${sec.under.toFixed(1)} px from the middle of the view above it`);

// ---- where the device is: a dot where the device says, through the site's affine; a refusal is said, and nothing is made up
const AFF = JSON.parse(fs.readFileSync(path.resolve(HERE, "../../../data/affine.json"), "utf8"));
const STOOD = [6371500, 2128900];
await S(() => { document.getElementById("card").hidden = true; });
await ctx.grantPermissions(["geolocation"]);
await ctx.setGeolocation({ longitude: AFF.lon[0] * STOOD[0] + AFF.lon[1] * STOOD[1] + AFF.lon[2], latitude: AFF.lat[0] * STOOD[0] + AFF.lat[1] * STOOD[1] + AFF.lat[2], accuracy: 6 });
const locateAt = () => S(() => { const r = document.getElementById("locate").getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
const navBox = await rectOf("nav");
await page.touchscreen.tap(...(await locateAt()));
await page.waitForFunction(() => SBV2.locate.last().length === 4, null, { timeout: 30000 }).catch(() => {});
await S(() => SBV2.settled());
const here = await S(() => {
  const E = SBV2.engine, c = document.createElement("canvas");
  c.width = innerWidth; c.height = innerHeight;
  const g = c.getContext("2d", { willReadFrequently: true });
  E.set_flow(SBV2.ground.flow()); E.frame(performance.now());
  g.drawImage(SBV2.canvas, 0, 0, innerWidth, innerHeight);
  const d = g.getImageData(innerWidth / 2 - 3, innerHeight / 2 - 3, 7, 7).data;
  let blue = 0;
  for (let i = 0; i < d.length; i += 4) if (d[i + 2] > 170 && d[i + 2] > d[i] + 50) blue++;
  return { last: SBV2.locate.last(), cam: Array.from(E.camera()), on: SBV2.locate.on(), pressed: document.getElementById("locate").getAttribute("aria-pressed"), said: document.getElementById("toast").textContent, blue };
});
await page.screenshot({ path: path.join(SHOTS, "phone_here.png") });
check("the position button is in reach, and the dot is where the device says: on the ground, in the middle of the view, with how far off it may be", !!navBox && navBox.b <= tools.t && navBox.t >= 0 && here.on && here.pressed === "true" && here.last.length === 4 && Math.hypot(here.last[0] - STOOD[0], here.last[1] - STOOD[1]) < 0.05 && Math.abs(here.last[2] - 6 * 3937 / 1200) < 0.01 && here.last[3] === 0 && Math.hypot(here.cam[0] - STOOD[0], here.cam[1] - STOOD[1]) < 2 && here.cam[5] <= 900.5 && /^Position · within 20 ft\.$/.test(here.said) && here.blue >= 20, `${here.last.map(v => v.toFixed(2)).join(", ")} · eye ${Math.round(here.cam[5])} ft at ${Math.round(here.cam[0])}, ${Math.round(here.cam[1])} · "${here.said}" · ${here.blue} of 49 pixels blue`);
await page.touchscreen.tap(...(await locateAt()));
await page.waitForTimeout(200);
// a device that refuses
await S(() => { navigator.geolocation.watchPosition = (_ok, err) => { setTimeout(() => err({ code: 1, PERMISSION_DENIED: 1, TIMEOUT: 3 }), 20); return 7; }; });
const gone = await S(() => ({ on: SBV2.locate.on(), last: SBV2.locate.last().length, pressed: document.getElementById("locate").getAttribute("aria-pressed") }));
await page.touchscreen.tap(...(await locateAt()));
await page.waitForFunction(() => /refused/.test(document.getElementById("toast").textContent), null, { timeout: 10000 }).catch(() => {});
const refused = await S(() => ({ on: SBV2.locate.on(), last: SBV2.locate.last().length, pressed: document.getElementById("locate").getAttribute("aria-pressed"), said: document.getElementById("toast").textContent }));
check("a second tap takes the dot away; a refusal is said in words and leaves no dot", !gone.on && gone.last === 0 && gone.pressed === "false" && !refused.on && refused.last === 0 && refused.pressed === "false" && /^Position refused/.test(refused.said), refused.said);

check("nothing went wrong on the page", errors.length === 0, errors.slice(0, 3).join(" | "));
await browser.close();
srv.close();
console.log(failed ? `${failed} FAILED` : "all passed");
process.exit(failed ? 1 : 0);
