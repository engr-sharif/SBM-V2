// Build the app twice from one source.
//
//   dist/hosted    ES modules; the pack is fetched over HTTP (a web host, or `npx serve`)
//   dist/portable  a folder that opens by double-clicking index.html: one classic
//                  script, the engine and every chunk of the pack as script files
//
// The pack (../pack, from `cargo run -p sbmm-pack`) is copied in when it exists.

import { build } from "vite";
import fs from "node:fs";
import crypto from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sumOf } from "./src/load.ts";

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
  // the page's own files, for the offline copy (public/sw.js keeps them; the page names the pack's chunks itself)
  const files = fs.readdirSync(out, { recursive: true, withFileTypes: true }).filter(e => e.isFile()).map(e => path.relative(out, path.join(e.parentPath, e.name)).split(path.sep).join("/")).filter(f => !f.startsWith("pack/") && f !== "shell.json").sort();
  const packDir = path.join(out, "pack");
  // (the stamp is what the page's files are: a copy kept of another build's page says it is an older one; `boot` is what
  // the pack's index sums to: with it a page can tell that the build on the site is no longer its own)
  const stamp = crypto.createHash("sha256");
  for (const f of files) stamp.update(f).update(fs.readFileSync(path.join(out, f)));
  fs.writeFileSync(path.join(out, "shell.json"), JSON.stringify({ built: new Date().toISOString().slice(0, 10), stamp: stamp.digest("hex").slice(0, 16), ...(fs.existsSync(path.join(packDir, "boot.bin")) ? { boot: sumOf(fs.readFileSync(path.join(packDir, "boot.bin"))) } : {}), files, bytes: size(out) - (fs.existsSync(path.join(out, "shell.json")) ? fs.statSync(path.join(out, "shell.json")).size : 0), pack_files: fs.existsSync(packDir) ? fs.readdirSync(packDir).length : 0 }));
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
  // (nor is there an offline copy of a folder that is already on the disk)
  for (const f of fs.readdirSync(out)) if (f.endsWith(".wasm") || f === "sw.js") fs.rmSync(path.join(out, f));
  // module scripts and cross-origin links do not load over file://
  let html = fs.readFileSync(path.join(out, "index.html"), "utf8");
  html = html.replace(/<script type="module" crossorigin src="([^"]+)"><\/script>/, '<script defer src="./engine.js"></script>\n<script defer src="$1"></script>').replace(/ crossorigin/g, "");
  if (/type="module"/.test(html)) throw new Error("the portable page still has a module script");
  fs.writeFileSync(path.join(out, "index.html"), html);
  if (fs.existsSync(PACK)) fs.cpSync(path.join(PACK, "file"), path.join(out, "pack"), { recursive: true });
  console.log(`portable  ${mb(size(out))}  ${path.relative(process.cwd(), out)}`);
}
