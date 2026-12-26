#!/usr/bin/env python3
"""Fetch the public photographs `sources.py` names, and the 2016 public lidar, to a folder outside the repo.

    python tools/past/fetch_past.py --raw DIR

Everything goes through `curl` or GDAL's own reader with a plain client name; what is asked for is a
file, or the rectangle about the site. Read-only windows are taken of the large files.
"""
import argparse
import subprocess
from urllib.parse import urlencode

os_env = dict(GDAL_DISABLE_READDIR_ON_OPEN="EMPTY_DIR", CPL_VSIL_CURL_ALLOWED_EXTENSIONS=".tif", GDAL_HTTP_MAX_RETRY="6", GDAL_HTTP_RETRY_DELAY="3")
from pastlib import *
from sources import CDFW, FILMS, NAIP

os.environ.update(os_env, GDAL_HTTP_USERAGENT=UA)
if os.environ.get("SSL_CERT_FILE"):
    os.environ.setdefault("CURL_CA_BUNDLE", os.environ["SSL_CERT_FILE"])
DEM_1M = "/vsicurl/https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/1m/Projects/{p}/TIFF/USGS_1M_10_{t}_{p}.tif"


def curl(url, dest):
    if os.path.exists(dest) and os.path.getsize(dest):
        return
    subprocess.run(["curl", "-s", "-S", "-f", "--retry", "4", "-m", "900", "-A", UA, "-o", dest + ".part", url], check=True)
    os.replace(dest + ".part", dest)


def about_site(epsg, pad=300.0):
    from pyproj import Transformer

    T = Transformer.from_crs(6418, epsg, always_xy=True)
    x, y = np.meshgrid(np.linspace(OX - pad, OX + W * FT + pad, 9), np.linspace(OY - pad, TOP + pad, 9))
    a, b = T.transform(x, y)
    return a.min(), b.min(), a.max(), b.max()


def window(href, box, dest, bands):
    """The part of a remote raster about the site, as it is."""
    import rasterio
    from rasterio.windows import Window, from_bounds

    if os.path.exists(dest):
        return
    with rasterio.open(href) as s:
        w = from_bounds(*box, s.transform).round_offsets().round_lengths().intersection(Window(0, 0, s.width, s.height))
        a = s.read(bands, window=w)
        p = dict(driver="GTiff", width=a.shape[2], height=a.shape[1], count=len(bands), dtype=a.dtype, crs=s.crs, transform=s.window_transform(w), compress="deflate", nodata=s.nodata)
    with rasterio.open(dest + ".part", "w", **p) as o:
        o.write(a)
    os.replace(dest + ".part", dest)


def service(y, dest):
    """A state image service, in pieces it will give, each asked for pixel on pixel."""
    import tifffile

    if os.path.exists(dest + ".npy"):
        return
    b = about_site(3857, 0)
    x0, y0, w, h = int(b[0]) - 1, int(b[1]) - 1, int(b[2] - b[0]) + 3, int(b[3] - b[1]) + 3
    out = np.zeros((h, w, 3), "u1")
    for r in range(0, h, 2000):
        for c in range(0, w, 2050):
            hh, ww = min(2000, h - r), min(2050, w - c)
            q = dict(bbox=f"{x0 + c},{y0 + h - r - hh},{x0 + c + ww},{y0 + h - r}", bboxSR=3857, imageSR=3857, size=f"{ww},{hh}", format="tiff", pixelType="U8", interpolation="RSP_NearestNeighbor", f="image")
            part = f"{dest}_{r}_{c}.tif"
            curl(f"{CDFW}NAIP_{y['label']}/ImageServer/exportImage?" + urlencode(q), part)
            t = tifffile.TiffFile(part).pages[0]
            tie = t.tags["ModelTiepointTag"].value
            assert t.shape[:2] == (hh, ww) and abs(tie[3] - x0 - c) < 0.01 and abs(tie[4] - (y0 + h - r)) < 0.01, (part, t.shape, tie)
            out[r:r + hh, c:c + ww] = t.asarray()[:, :, :3]
            os.remove(part)
    np.save(dest + ".npy", out)
    json.dump(dict(left=x0, top=y0 + h, res=1.0), open(dest + ".json", "w"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    raw = ap.parse_args().raw
    for d in ("frames", "naip", "lidar"):
        os.makedirs(os.path.join(raw, d), exist_ok=True)
    for f in FILMS:
        for n, u in zip(f["frames"], f["urls"]):
            print(n)
            curl(u, os.path.join(raw, "frames", n + ".tif"))
    token = None
    for y in NAIP:
        print(y["id"], y["date"])
        dest = os.path.join(raw, "naip", y["id"])
        if y["host"] == "cdfw":
            service(y, dest)
            continue
        for q, u in zip(("se", "ne"), y["urls"]):
            if not os.path.exists(f"{dest}_{q}.tif"):
                token = token or json.loads(subprocess.run(["curl", "-s", "-f", "-A", UA, "https://planetarycomputer.microsoft.com/api/sas/v1/token/naip"], capture_output=True, text=True, check=True).stdout)["token"]
                window("/vsicurl/" + u + "?" + token, about_site(26910), f"{dest}_{q}.tif", [1, 2, 3])
    for t in ("x52y432", "x53y432"):
        window(DEM_1M.format(p="CA_LakeCounty_C16", t=t), about_site(26910), os.path.join(raw, "lidar", f"C16_{t}.tif"), [1])


if __name__ == "__main__":
    main()
