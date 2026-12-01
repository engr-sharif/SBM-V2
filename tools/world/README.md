# The country around the survey — public terrain and imagery

`fetch_world.py` fetches public elevation and aerial imagery around the
survey and writes them on the app's own lattice (EPSG:6418, US survey feet,
origin OX 6368100 / OY 2122800) into `data/world/`. `validate_world.py` checks
them against the survey and writes `validation` into `data/world/world.json`
plus `check_alignment_zoom.png` / `check_alignment_zoom.png` here.

## What and from where

| | source | request |
|---|---|---|
| elevation | USGS 3DEP Bare Earth DEM dynamic service, `elevation.nationalmap.gov/arcgis/rest/services/3DEPElevation/ImageServer` | `exportImage`, F32 metres, bilinear, `bboxSR=imageSR=6418`, bbox padded half a cell so pixel centres fall on the nodes; converted m -> ftUS (x 3937/1200) |
| imagery | USGS NAIP Imagery service, `imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPImagery/ImageServer` | `exportImage`, bands 1-3 (RGB), U8, bilinear, one request per 2048-px tile |

Both services reproject server-side, so no GDAL is needed. Every response's
GeoTIFF tags are checked (pixel size, tie point, "California zone 2 (ftUS)").
Requests go through `curl` (Python's own HTTPS stalls through some proxies).

| box | extent from origin | elevation | imagery |
|---|---|---|---|
| near | -8192 .. +24576 ft | 8-ft nodes, 4097 x 4097, `near_elev.u16.zz` (step 0.05 ft) | 4 ft/px, 4 x 4 tiles `near_img_<tx>_<ty>.jpg` |
| far | -65536 .. +65536 ft | 64-ft nodes, 2049 x 2049, `far_elev.u16.zz` (step 0.1 ft) | 32 ft/px, 2 x 2 tiles `far_img_<tx>_<ty>.jpg` |

Elevation files: zlib of little-endian uint16, row 0 = south, row-major;
0 = no data, else `z_ft = zmin + (v - 1) * step` (`zmin`, `step` in
`world.json`). Tile (0,0) is the south-west tile; image pixels are areas.

## Command

```
python3 -m venv /path/outside/repo/venv
/path/outside/repo/venv/bin/pip install numpy tifffile imagecodecs Pillow pyproj
/path/outside/repo/venv/bin/python tools/world/fetch_world.py --cache /path/outside/repo/raw
/path/outside/repo/venv/bin/python tools/world/validate_world.py
```

`--cache` (default `~/.cache/sbmm-world`) keeps the raw GeoTIFFs; a re-run
reuses them, so delete the cache to fetch afresh. `--only near|far` does one
box. Needs `curl` on the path and outbound HTTPS to the two hosts.
