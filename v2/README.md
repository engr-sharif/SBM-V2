# V2 — the new engine

The plan is `docs/v2/PLAN.md`. This directory is a Rust workspace:

| crate | what |
|---|---|
| `crates/sbmm-core` | everything that is not a GPU call: camera, level of detail, height data. Pure, tested natively |
| `crates/sbmm-web` | the engine as the browser sees it (wgpu: WebGPU, falling back to WebGL2) |

```
cargo test -p sbmm-core                                   # the rules, natively, < 1 s
rustup target add wasm32-unknown-unknown                  # once
cargo install wasm-bindgen-cli --version 0.2.130 --locked # once
cargo build -p sbmm-web --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir spike/pkg target/wasm32-unknown-unknown/release/sbmm_web.wasm
node spike/prep.mjs                                       # the real site terrain as raw data
xvfb-run -a node spike/run.mjs                            # both backends: timings + screenshots
```

`spike/` is the proof described in the plan (§3): the whole site in one draw
call. WebGPU draws nothing in headless Chromium on a machine with no GPU; it
needs a window, which is what `xvfb-run` gives it.
