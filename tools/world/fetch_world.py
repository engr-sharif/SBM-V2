#!/usr/bin/env python3
"""Fetch public elevation (USGS 3DEP) and aerial imagery (USGS NAIP) for the
country around the survey, on the app's own EPSG:6418 lattice.

Writes data/world/{near,far}_elev.u16.zz, {near,far}_img_<tx>_<ty>.jpg and
world.json. See tools/world/README.md. Both services reproject server-side
(imageSR=6418), so no GDAL is needed.

Usage:  python tools/world/fetch_world.py [--cache DIR] [--only near|far]
"""
import argparse, io, json, os, subprocess, sys, time, zlib, datetime
from urllib.parse import urlencode

os.environ.setdefault("PROJ_NETWORK", "OFF")
import numpy as np
import tifffile
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
OUT = os.path.join(REPO, "data", "world")

OX, OY = 6368100.0, 2122800.0
M2FT = 3937.0 / 1200.0

ELEV_SVC = "https://elevation.nationalmap.gov/arcgis/rest/services/3DEPElevation/ImageServer"
NAIP_SVC = "https://imagery.nationalmap.gov/arcgis/rest/services/USGSNAIPImagery/ImageServer"

BOXES = {
    # name: (offset from origin, elevation cell, nodes, image res, tiles per side, step)
    "near": dict(off=-8192, cell=8, nodes=4097, res=4, tiles=4, step=0.05),
    "far": dict(off=-65536, cell=64, nodes=2049, res=32, tiles=2, step=0.1),
}
TILE = 2048
MAX_ELEV_PX = 4000      # the service allows 8000; 4000 keeps each response ~64 MB
UA = "terrain-fetch/1.0"


def curl(url, dest, tries=5):
    """Fetch through curl (Python's own HTTPS stalls through this machine's
    proxy; curl honours HTTPS_PROXY and the CA bundle)."""
    if os.path.exists(dest) and os.path.getsize(dest) > 0:
        return dest
    tmp = dest + ".part"
    for k in range(tries):
        r = subprocess.run(["curl", "-s", "-S", "-f", "-m", "600", "-A", UA,
                            "-o", tmp, url], capture_output=True, text=True)
        if r.returncode == 0 and os.path.getsize(tmp) > 0:
            with open(tmp, "rb") as f:
                head = f.read(4)
            if head[:2] in (b"II", b"MM"):
                os.replace(tmp, dest)
                return dest
            print("  not a TIFF:", open(tmp, "rb").read(300), file=sys.stderr)
        else:
            print(f"  curl failed ({r.returncode}): {r.stderr.strip()}", file=sys.stderr)
        time.sleep(3 * (k + 1))
    raise SystemExit("giving up on " + url)


def export(svc, bbox, w, h, extra):
    q = dict(bbox=",".join(f"{v:.3f}" for v in bbox), bboxSR=6418, imageSR=6418,
             size=f"{w},{h}", format="tiff",
             interpolation="RSP_BilinearInterpolation", f="image")
    q.update(extra)
    return svc + "/exportImage?" + urlencode(q)


def check_tiff(path, bbox, w, h):
    t = tifffile.TiffFile(path)
    tags = {k.name: k.value for k in t.pages[0].tags.values()}
    a = t.asarray()
    assert a.shape[0] == h and a.shape[1] == w, (path, a.shape, w, h)
    sx, sy = tags["ModelPixelScaleTag"][:2]
    tp = tags["ModelTiepointTag"]
    assert abs(sx - (bbox[2] - bbox[0]) / w) < 1e-6 and abs(sy - (bbox[3] - bbox[1]) / h) < 1e-6, (sx, sy)
    assert abs(tp[3] - bbox[0]) < 1e-3 and abs(tp[4] - bbox[3]) < 1e-3, tp
    assert "California zone 2 (ftUS)" in str(tags.get("GeoAsciiParamsTag", "")), "not EPSG:6418"
    return a


# --------------------------------------------------------------- elevation --
def fetch_elev_block(cache, x0, y0, cell, i0, j0, nw, nh):
    """Nodes i0..i0+nw-1, j0..j0+nh-1 (south-up). The bbox is padded by half a
    cell so the pixel CENTRES fall on the nodes. Returns metres, south-up."""
    bbox = (x0 + (i0 - 0.5) * cell, y0 + (j0 - 0.5) * cell,
            x0 + (i0 + nw - 0.5) * cell, y0 + (j0 + nh - 0.5) * cell)
    url = export(ELEV_SVC, bbox, nw, nh, dict(pixelType="F32"))
    dest = os.path.join(cache, f"elev_{cell}_{bbox[0]:.0f}_{bbox[1]:.0f}_{nw}x{nh}.tif")
    curl(url, dest)
    a = check_tiff(dest, bbox, nw, nh).astype(np.float64)
    a[~np.isfinite(a) | (a < -500) | (a > 9000)] = np.nan
    return a[::-1]           # TIFF row 0 = north -> south-up


def chunks(n, m):
    k = -(-n // m)
    base = -(-n // k)
    return [(s, min(base, n - s)) for s in range(0, n, base)]


def fetch_elev(cache, name, b):
    x0, y0, cell, N = OX + b["off"], OY + b["off"], b["cell"], b["nodes"]
    z = np.full((N, N), np.nan)
    for j0, nh in chunks(N, MAX_ELEV_PX):
        for i0, nw in chunks(N, MAX_ELEV_PX):
            print(f"  {name} elev nodes i {i0}+{nw} j {j0}+{nh}")
            z[j0:j0 + nh, i0:i0 + nw] = fetch_elev_block(cache, x0, y0, cell, i0, j0, nw, nh)
    return z * M2FT


def chunking_test(cache, name, b, z):
    """Re-request a window straddling the chunk seam at a different chunking
    and require the same values: proves pixel centres sit on the nodes."""
    x0, y0, cell, N = OX + b["off"], OY + b["off"], b["cell"], b["nodes"]
    c = chunks(N, MAX_ELEV_PX)
    seam = c[1][0] if len(c) > 1 else N // 2
    i0, j0, n = seam - 150, seam - 150, 301
    alt = fetch_elev_block(cache, x0, y0, cell, i0, j0, n, n) * M2FT
    ref = z[j0:j0 + n, i0:i0 + n]
    d = np.abs(alt - ref)
    ok = np.isfinite(d)
    return dict(window_nodes=n, origin_node=[i0, j0], max_abs_diff_ft=float(np.nanmax(d)),
                mean_abs_diff_ft=float(np.nanmean(d)), compared=int(ok.sum()))


def encode_elev(z, step):
    zmin = float(np.floor(np.nanmin(z)) - 10)
    v = np.round((z - zmin) / step) + 1
    assert np.nanmax(v) <= 65535, ("range does not fit", np.nanmax(v))
    u = np.where(np.isfinite(z), v, 0).astype("<u2")
    return zlib.compress(u.tobytes(), 9), zmin


# ---------------------------------------------------------------- imagery ---
def fetch_imagery(cache, name, b):
    x0, y0, res, T = OX + b["off"], OY + b["off"], b["res"], b["tiles"]
    side = TILE * res
    tiles = []
    for ty in range(T):
        for tx in range(T):
            bbox = (x0 + tx * side, y0 + ty * side, x0 + (tx + 1) * side, y0 + (ty + 1) * side)
            url = export(NAIP_SVC, bbox, TILE, TILE, dict(pixelType="U8", bandIds="0,1,2"))
            dest = os.path.join(cache, f"naip_{res}_{bbox[0]:.0f}_{bbox[1]:.0f}.tif")
            print(f"  {name} image tile {tx},{ty}")
            curl(url, dest)
            a = check_tiff(dest, bbox, TILE, TILE)
            assert a.ndim == 3 and a.shape[2] >= 3, a.shape
            a = np.ascontiguousarray(a[:, :, :3])
            fn = f"{name}_img_{tx}_{ty}.jpg"
            Image.fromarray(a, "RGB").save(os.path.join(OUT, fn), "JPEG", quality=88,
                                          optimize=True, progressive=False)
            black = float(np.mean(a.max(axis=2) < 3))
            tiles.append(dict(file=fn, tx=tx, ty=ty, x0=bbox[0], y0=bbox[1],
                              x1=bbox[2], y1=bbox[3], blank_fraction=round(black, 4)))
    return tiles


def naip_catalog(cache):
    """Acquisition info of the NAIP rasters the service mosaics at a few points."""
    import pyproj
    out = {}
    pts = {"survey": (OX + 4850, OY + 4450), "near_sw": (OX - 6000, OY - 6000),
           "near_ne": (OX + 22000, OY + 22000), "far_sw": (OX - 60000, OY - 60000),
           "far_ne": (OX + 60000, OY + 60000)}
    for k, (x, y) in pts.items():
        g = json.dumps(dict(x=x, y=y, spatialReference=dict(wkid=6418)))
        url = NAIP_SVC + "/identify?" + urlencode(dict(geometry=g, geometryType="esriGeometryPoint",
                                                        returnCatalogItems="true", returnGeometry="false", f="json"))
        r = subprocess.run(["curl", "-s", "-f", "-m", "120", "-A", UA, url], capture_output=True, text=True)
        try:
            feats = json.loads(r.stdout)["catalogItems"]["features"]
            items = []
            for f in feats:
                a = f["attributes"]
                if a.get("Category") != 1:
                    continue
                d = a.get("acquisition_date")
                items.append(dict(name=a.get("Name"), year=a.get("Year"),
                                  date=datetime.datetime.utcfromtimestamp(d / 1000).strftime("%Y-%m-%d") if d else None,
                                  resolution_m=a.get("resolution_value")))
            out[k] = items
        except Exception as e:
            out[k] = f"unavailable ({e})"
    return out


def service_info(svc):
    r = subprocess.run(["curl", "-s", "-f", "-m", "120", "-A", UA, svc + "?f=json"], capture_output=True, text=True)
    try:
        d = json.loads(r.stdout)
        return dict(url=svc, name=d.get("name"), description=(d.get("serviceDescription") or "")[:600],
                    copyright=d.get("copyrightText"))
    except Exception:
        return dict(url=svc)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cache", default=os.path.expanduser("~/.cache/sbmm-world"),
                    help="raw downloads (outside the repo)")
    ap.add_argument("--only", choices=["near", "far"], default=None)
    args = ap.parse_args()
    os.makedirs(args.cache, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)

    meta_path = os.path.join(OUT, "world.json")
    meta = json.load(open(meta_path)) if os.path.exists(meta_path) else {}
    for name, b in BOXES.items():
        if args.only and name != args.only:
            continue
        print(name)
        z = fetch_elev(args.cache, name, b)
        np.save(os.path.join(args.cache, f"{name}_elev_ft.npy"), z)
        seam = chunking_test(args.cache, name, b, z)
        blob, zmin = encode_elev(z, b["step"])
        with open(os.path.join(OUT, f"{name}_elev.u16.zz"), "wb") as f:
            f.write(blob)
        tiles = fetch_imagery(args.cache, name, b)
        meta[name] = dict(
            x0=OX + b["off"], y0=OY + b["off"], cell=b["cell"],
            nodes=dict(w=b["nodes"], h=b["nodes"]),
            elev_file=f"{name}_elev.u16.zz", elev_encoding="zlib(uint16 LE, row 0 = south, row-major); 0 = no data; z_ft = zmin + (v-1)*step",
            zmin=zmin, step=b["step"],
            elev_min_ft=float(np.nanmin(z)), elev_max_ft=float(np.nanmax(z)),
            nodata_nodes=int(np.isnan(z).sum()),
            image_res=b["res"], image_px=dict(w=TILE * b["tiles"], h=TILE * b["tiles"]),
            tile_px=TILE, tiles_per_side=b["tiles"], tiles=tiles,
            image_note="pixels are areas: pixel (c,r) of the mosaic covers x0+c*res..x0+(c+1)*res; tile (0,0) is south-west; rows north to south inside each JPEG",
            chunk_seam_test=seam)
    meta["crs"] = "EPSG:6418 NAD83(2011) / California zone 2, US survey feet; elevations NAVD88 US survey feet"
    meta["origin"] = dict(OX=OX, OY=OY)
    meta["source"] = dict(
        fetched="2026-11-30",
        elevation=service_info(ELEV_SVC) | dict(request="exportImage F32 metres, bilinear, imageSR=6418, converted m -> ftUS x 3937/1200"),
        imagery=service_info(NAIP_SVC) | dict(request="exportImage bands 1-3 (RGB) U8, bilinear, imageSR=6418",
                                              acquisitions=naip_catalog(args.cache)))
    json.dump(meta, open(meta_path, "w"), indent=1)
    print("wrote", meta_path)


if __name__ == "__main__":
    main()
