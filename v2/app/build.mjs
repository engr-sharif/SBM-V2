// Build the app twice from one source.
//
//   dist/hosted    ES modules; the pack is fetched over HTTP (a web host, or `npx serve`)
//   dist/portable  a folder that opens by double-clicking index.html: one classic
//                  script, the engine and every chunk of the pack as script files
//
// The pack (../pack, from `cargo run -p sbmm-pack`) is copied in when it exists.

import { build } from "vite";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PACK = path.resolve(HERE, "../pack");
const only = process.argv[2];
const size = dir => fs.readdirSync(dir, { recursive: true, withFileTypes: true }).filter(e => e.isFile()).reduce((n, e) => n + fs.statSync(path.join(e.parentPath, e.name)).size, 0);
const mb = n => (n / 1e6).toFixed(1) + " MB";

if (!fs.existsSync(path.join(HERE, "src/pkg/sbmm_web_bg.wasm"))) {
  console.error("src/pkg is missing: run `npm run wasm` first");
  process.exit(1);
}

if (only !== "portable") {
  await build({ root: HERE, mode: "production", logLevel: "warn" });
  const out = path.join(HERE, "dist/hosted");
  if (fs.existsSync(PACK)) fs.cpSync(path.join(PACK, "http"), path.join(out, "pack"), { recursive: true });
  console.log(`hosted    ${mb(size(out))}  ${path.relative(process.cwd(), out)}`);
}

if (only !== "hosted") {
  await build({ root: HERE, mode: "portable", logLevel: "warn" });
  const out = path.join(HERE, "dist/portable");
  // the engine as a script: nothing can be fetched from a folder on disk
  const wasm = fs.readFileSync(path.join(HERE, "src/pkg/sbmm_web_bg.wasm"));
  fs.writeFileSync(path.join(out, "engine.js"), `__sbwasm="${wasm.toString("base64")}";\n`);
  // and the analyses' engine, read by the page the first time a job is asked for and handed to its worker
  fs.writeFileSync(path.join(out, "compute.js"), `__sbcompute="${fs.readFileSync(path.join(HERE, "src/pkg-compute/sbmm_compute_bg.wasm")).toString("base64")}";\n`);
  for (const f of fs.readdirSync(out)) if (f.endsWith(".wasm")) fs.rmSync(path.join(out, f));
  // module scripts and cross-origin links do not load over file://
  let html = fs.readFileSync(path.join(out, "index.html"), "utf8");
  html = html.replace(/<script type="module" crossorigin src="([^"]+)"><\/script>/, '<script defer src="./engine.js"></script>\n<script defer src="$1"></script>').replace(/ crossorigin/g, "");
  if (/type="module"/.test(html)) throw new Error("the portable page still has a module script");
  fs.writeFileSync(path.join(out, "index.html"), html);
  if (fs.existsSync(PACK)) fs.cpSync(path.join(PACK, "file"), path.join(out, "pack"), { recursive: true });
  console.log(`portable  ${mb(size(out))}  ${path.relative(process.cwd(), out)}`);
}
