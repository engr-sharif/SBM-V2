# Performance baseline (v1 app)

- Date: 2026-11-30
- Commit: `9495049` (NW Pit cap: built in designs are now r8 and r7 (mid bench ditch) (#80))
- Box: 4 cores, software GL — ANGLE / Vulkan 1.3.0 / SwiftShader Device (Subzero), headless Chromium (`/usr/bin/google-chrome`), harness timeout 180 s
- Folder build loaded over `file://`. Raw logs: `test/.logs/baseline_*.log` (gitignored).

## 1. Boot, folder build

Command: `node test/boot_time.mjs /home/user/sbm-v2/index.html 3` (log `baseline_boot_folder.log`, exit 0, 23 s wall)

| measure | run 1 | run 2 | run 3 | median |
|---|---|---|---|---|
| wall to first interaction | 6.57 s | 6.10 s | 8.03 s | 6.57 s |
| boot-done mark | 3.11 s | 2.63 s | 4.07 s | 3.11 s |

App's own share (build-layers + wire-modules + tail): 0.86 s

Stage table (as printed):

| stage | at_ms | delta_ms |
|---|---|---|
| document | 0 | 0 |
| vendor-js | 881.4 | 881.4 |
| data-vectors | 936.1 | 54.7 |
| data-rasters | 936.7 | 0.6 |
| data-design-png | 937.3 | 0.6 |
| data-sheet-jpg | 1170 | 232.7 |
| app-js | 1182.9 | 12.9 |
| boot-start | 1195 | 12.1 |
| wasm-ready | 1393.6 | 198.6 |
| dem-res | 2032 | 638.4 |
| dem-abp | 2348.5 | 316.5 |
| chm | 2503.8 | 155.3 |
| dem-site | 3128.3 | 624.5 |
| wire-shell | 3209.3 | 81 |
| init-map | 3212.1 | 2.8 |
| build-layers | 3553.8 | 341.7 |
| wire-modules | 3914.1 | 360.3 |
| boot-done | 4072.1 | 158 |

## 2. 3D / memory / interaction, folder build

Command: `node test/perf.mjs /home/user/sbm-v2/index.html folder` (log `baseline_perf_folder.log`, exit 0, 401 s wall)

### Boot and memory

| measure | value |
|---|---|
| TTI (wall, nav → loader hidden) | 10993 ms |
| boot-done mark (this run) | 4123.3 ms |
| JS heap after boot | used 410 MB / total 435 MB |
| decoded data-URL `<img>` in DOM after boot | 6 images, 116.2 MP |
| Leaflet layers on map | 1192 |
| JS heap after everything (3D opened, all layers on, toggle cycles) | used 410 MB |

Boot stages in this run: vendor-js 981.3, data-vectors 1073.9, data-rasters 1074.4, data-design-png 1075.2, data-sheet-jpg 1242.4, app-js 1269.6, boot-start 1282.4, wasm-ready 1568.7, dem-res 2276.4, chm 2833, dem-abp 2914.1, dem-site 3030.7, wire-shell 3083.1, init-map 3087.1, build-layers 3419.2, wire-modules 3877.9, boot-done 4123.3 (ms).

### 2D interaction

| measure | value |
|---|---|
| status-bar lookups x500 | 0.5 ms |
| contours 10 ft (site) ON | already on |
| contours 10 ft (site) OFF | 55.3 ms |
| contours 2 ft (ABP) OFF | already off |
| contours 2 ft (ABP) ON | 43.9 ms |
| snap static index build | 44 ms (60,862 segs, 1,677 pts) |
| snap query x500 | 409.9 ms |
| dataset table render, 95 wells | 8.4 ms (51 rows) |
| sheet viewer open | 22.9 ms |
| sheet viewer close | ok |

### 3D

| measure | value |
|---|---|
| 3D open | 5883 ms; 66,049 verts; GPU geometries 408 / textures 66 / programs 11; 4 renders, 4 frames |
| 3D idle 2 s | 0 renders, 90 rAF |
| everything-on frame cost | 4675.5 ms (first frame after switch-on: 51.9 ms); GPU geometries 653 / textures 123 / programs 22; sheetDrapes 0; contourVerts 254,142 |
| 10x toggle cycles (canopy/contours/sheets) | before: geometries 937 / textures 128 / programs 28; after: geometries 970 / textures 182 / programs 29 |

Hitch after a camera move (four moves):

| at (E, N) | buildBlockMs | buildCpuMs | buildWallMs | builtTiles | geomCache hits/misses | longTaskMs | tasksOver100 | frameGapMs | tiles | verts |
|---|---|---|---|---|---|---|---|---|---|---|
| 6371700, 2128900 | 179.2 | 292.4 | 5418.2 | 27 | 0 / 28 | 9617 | 3 | 9293.7 | 27 | 1,783,323 |
| 6371150, 2129650 | 179.2 | 292.4 | 5418.2 | 27 | 0 / 28 | 5159 | 2 | 5144.7 | 27 | 1,783,323 |
| 6372250, 2128350 | 179.2 | 292.4 | 5418.2 | 27 | 0 / 28 | 7688 | 1 | 7639.1 | 27 | 1,783,323 |
| 6371700, 2128900 | 179.2 | 292.4 | 5418.2 | 27 | 0 / 28 | 8930 | 2 | 8912.1 | 27 | 1,783,323 |

Longest synchronous terrain-build span over the four moves: 179.2 ms (median 179.2 ms).

perf.mjs does not print a per-quality (std / high) frame time or a separate heap reading after 3D open.

## 3. Boot, single-file build

Commands: `python3 tools/build_dist.py` (log `baseline_build_dist.log`, exit 0, 2 s, output `dist/SBMM_Site_Explorer.html` 144.3 MB = 144,265,301 bytes), then `node test/boot_time.mjs /home/user/sbm-v2/dist/SBMM_Site_Explorer.html 3` (log `baseline_boot_dist.log`, exit 0, 22 s wall)

| measure | run 1 | run 2 | run 3 | median |
|---|---|---|---|---|
| wall to first interaction | 7.29 s | 7.14 s | 6.85 s | 7.14 s |
| boot-done mark | 4.61 s | 4.61 s | 4.33 s | 4.61 s |

App's own share: 0.50 s

| stage | at_ms | delta_ms |
|---|---|---|
| document | 0 | 0 |
| vendor-js | 265.9 | 265.9 |
| data-vectors | 390.4 | 124.5 |
| data-rasters | 1214.4 | 824 |
| data-design-png | 1468.4 | 254 |
| data-sheet-jpg | 2609.9 | 1141.5 |
| app-js | 2765.9 | 156 |
| boot-start | 2771.9 | 6 |
| wasm-ready | 2915.6 | 143.7 |
| dem-res | 3418.5 | 502.9 |
| dem-abp | 3580.6 | 162.1 |
| chm | 3635.1 | 54.5 |
| dem-site | 3798.2 | 163.1 |
| wire-shell | 3822.6 | 24.4 |
| init-map | 3824.9 | 2.3 |
| build-layers | 3977.8 | 152.9 |
| wire-modules | 4189.4 | 211.6 |
| boot-done | 4328.5 | 139.1 |

## 4. Kernels, JS vs WASM (node, no browser)

### 4a. WASM A/B

Command: `node test/kernels.mjs --only wasm` (log `baseline_kernels_wasm.log`, exit 0, 28 s wall; section 27.6 s; wasm core v0.1.0, 116,587 bytes; every result bit-identical)

| job | JS | WASM | speed-up |
|---|---|---|---|
| fillDem 1757x1208 | 575 ms | 349 ms | 1.65x |
| fillDem, 134 conduit sinks | 572 ms | 381 ms | 1.50x |
| flowpath, section 9.1 drop | 533 ms | 322 ms | 1.66x |
| flowpath, chained + storm | 2333 ms | 1301 ms | 1.79x |
| flowpath, blocked ring | 738 ms | 488 ms | 1.51x |
| overtop, Herman | 1735 ms | 1110 ms | 1.56x |
| overtop, 20 conduits | 2238 ms | 888 ms | 2.52x |
| contours, 400x400 cone | 76 ms | 14 ms | 5.43x |
| contours, 1001x1001 at 10 ft | 50 ms | 5 ms | 10.00x |
| drainage, 2425x2225 at 4 ft | 2402 ms | 1224 ms | 1.96x |
| volume, Pile 1 TIN 107x81 | 10 ms | 3 ms | 3.33x |
| volume, fixed base | 2 ms | 1 ms | 2.00x |
| volume, least-squares plane | 2 ms | 0 ms | (printed "Infinityx") |

### 4b. Drainage section

Command: `node test/kernels.mjs --only drainage` (log `baseline_kernels_drainage.log`, exit 0, 155 checks passed in 290.2 s, 291 s wall)

| job | JS | WASM | budget |
|---|---|---|---|
| drainage, 2-ft site grid (4850x4450, 21.6 M cells) | 6581 ms | 5764 ms | 20 s |
| drainage, 4-ft site grid | 1422 ms | 905 ms | 6 s |
| drainage, drains off (2 ft) | 5795 ms | 3842 ms | 20 s |
| 100 raindrops (flowpath, chained) | 102755 ms | 74306 ms | 240 s |
| accum, D8, 2-ft site grid | 5684 ms | 4569 ms | 20 s |
| accum, D-infinity, 2-ft site grid | 8733 ms | 8550 ms | 20 s |
| where the water goes, 2-ft site grid | 5717 ms | 4024 ms | 20 s |

JS backend section wall: 165.5 s.

## 5. Sizes

Commands: `find <dir> -type f -printf '%s\n'` summed; `python3 tools/stamp_sizes.py` (log `baseline_stamp_sizes.log`; it modified no file).

| path | files | bytes | MB (10^6) |
|---|---|---|---|
| `datajs/` excluding `datajs/tiles/` | 79 | 139,745,673 | 139.7 |
| `datajs/tiles/` | 3,135 | 64,232,318 | 64.2 |
| `js/` | 90 | 3,186,259 | 3.2 |
| `vendor/` | 13 | 961,918 | 0.96 |
| `css/` | 2 | 350,826 | 0.35 |
| `dist/SBMM_Site_Explorer.html` | 1 | 144,265,301 | 144.3 |

`stamp_sizes.py` output: `stamped 171 scripts into js/loader.js — boot 84.2 MB, after boot 59.6 MB`

## 6. Quick loop

Command: `node test/run.mjs --quick` (log `baseline_quick.log`, exit 0, 129 s wall)

| step | wall | result |
|---|---|---|
| check | 5.1 s | PASS |
| touch_unit | 3.0 s | PASS |
| tiles | 3.4 s | PASS |
| kernels:quick | 117.2 s (1125 checks) | PASS |
| total | 4 steps, 4 passed, 2.1 min | |

## Failures

None. Every command exited 0.
