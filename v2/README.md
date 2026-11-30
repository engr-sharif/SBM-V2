# V2 — the new engine

The plan is `docs/v2/PLAN.md`. This directory is a Rust workspace:

| crate | what |
|---|---|
| `crates/sbmm-core` | everything that is not a GPU call: camera, level of detail, the page table, the data pack's formats. Pure, tested natively |
| `crates/sbmm-pack` | builds the data pack from the repository's own rasters, and checks every height against its source |
| `crates/sbmm-web` | the engine as the browser sees it (wgpu: WebGPU, falling back to WebGL2) |

```
cargo test -p sbmm-core -p sbmm-pack                      # the rules, natively, < 1 s
cargo run --release -p sbmm-pack -- .. pack 2026-11-30 --verify   # the data pack -> v2/pack (not committed)
rustup target add wasm32-unknown-unknown                  # once
cargo install wasm-bindgen-cli --version 0.2.130 --locked # once
cargo build -p sbmm-web --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir spike/pkg target/wasm32-unknown-unknown/release/sbmm_web.wasm
cd spike && xvfb-run -a -s "-screen 0 1600x1000x24" node run.mjs   # both backends: timings + screenshots
```

`spike/` is the test page for the engine described in the plan (§3): it boots
from `pack/http/boot.bin` and streams the rest. WebGPU draws nothing in headless
Chromium on a machine with no GPU; it needs a window, which is what `xvfb-run`
gives it. `?gl=1` forces WebGL2, `?aniso=8` turns anisotropic filtering on.
