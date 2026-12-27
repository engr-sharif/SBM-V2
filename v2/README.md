# V2 — the new engine

The plan, and what each part is held to, is `docs/v2/PLAN.md`. What the
current app does and where it does it is `docs/v2/INVENTORY.md`; what it
costs, measured, is `docs/v2/BASELINE.md`.

## What is here

A Rust workspace and a page.

| crate | what |
|---|---|
| `crates/sbmm-core` | everything that is not a GPU call and not an analysis: the camera, level of detail, the pack's formats, vector layers, the store of what the user makes (undo, sessions, exports, DXF and CSV in) |
| `crates/sbmm-kernels` | the analyses, ported from the current app's `js/compute.js` and held to it value by value: volumes, isopach, contours, water (raindrop, overtopping, drainage, accumulation, runoff, pipe hydraulics), design pads and sections, the smart boundaries, trees, the TEM kernels |
| `crates/sbmm-compute` | the jobs a web worker runs: a kernel, fed from the pack's own tiles and chunks, answering in JSON. Native too, so its tests run against the pack |
| `crates/sbmm-pack` | builds the data pack from the repository's rasters and tables, and `--verify` reads every tile, chunk and layer back against its source |
| `crates/sbmm-web` | the engine as the browser sees it (wgpu: WebGPU, falling back to WebGL2) |

`app/` is the page: strict TypeScript, no framework, built twice from one
source — `dist/hosted` (the pack streamed over HTTP; can be kept offline) and
`dist/portable` (a folder that opens by double-clicking `index.html`).

## Building and checking

```
rustup target add wasm32-unknown-unknown                    # once
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # once

cd v2
cargo test -p sbmm-core -p sbmm-pack -p sbmm-kernels        # the rules, natively
cargo run --release -p sbmm-pack -- .. pack "$(git log -1 --format=%cs)" --verify   # the pack -> v2/pack (not committed)
cargo test -p sbmm-compute                                  # the jobs, against the pack just built

cd app && npm ci
npm run wasm        # the engine and the worker's module -> src/pkg, src/pkg-compute
npm run check       # tsc, and the page's own modules in node (many against the current app's JavaScript)
npm run build       # dist/hosted and dist/portable

xvfb-run -a -s "-screen 0 1600x1000x24" node test/run.mjs gl,file   # the built app, driven (WebGL2, and from disk)
xvfb-run -a -s "-screen 0 1600x1000x24" node test/phone.mjs         # on a phone's screen, with fingers
xvfb-run -a -s "-screen 0 1600x1000x24" node test/login.mjs         # the login by itself, with a password of the test's own (`shots`: pictures of its moments)
xvfb-run -a -s "-screen 0 1600x1000x24" node test/webgpu.mjs        # the shaders as a WebGPU browser reads them
```

CI (`.github/workflows/v2.yml`) runs all of it: one job builds and runs the
native tests, then the two browser modes run side by side.

To look at it: serve `app/dist/hosted` with any static server, or open
`app/dist/portable/index.html` from the disk. The password is the current
app's. `?gl` forces WebGL2; `` ` `` (or `?perf`) shows the frame's numbers;
`?` lists the keys.

WebGPU draws nothing in headless Chromium on a machine with no GPU; it needs
a window, which is what `xvfb-run` gives it. The build machine has no GPU:
every frame time in `docs/v2` is a software renderer's.

## Publishing

```
v2/identity.sh      # every analysis against the current app's own code (CI runs it too)
v2/publish.sh       # dist/hosted, as it was last built and tested -> app/ at the root
```

GitHub Pages serves the default branch's root, so `app/` there is the site; the root
page sends a visitor to it (`?v1` stays on the current app). The pack's files are named
by what is in them: a build that changes no data adds only the page, the engine and the
pack's index.
