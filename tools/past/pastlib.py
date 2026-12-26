"""What the scripts here share: the lattice, the rasters of the repo, and how two pictures of one
ground are compared.

THE CANVAS is the survey's lattice at 2 ft to a pixel: 4864 x 4608 pixels from the lattice's
south-west corner, row 0 = NORTH, a pixel an area (its centre half a pixel in).
"""
import json
import os

os.environ.setdefault("PROJ_NETWORK", "OFF")
import cv2
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
DATA = os.path.join(REPO, "data")
OX, OY = 6368100.0, 2122800.0
FT = 2.0
W, H = 19 * 256, 18 * 256
TOP = OY + H * FT
US_FT = 3937.0 / 1200.0
UA = "terrain-fetch/1.0"


def centres():
    """World feet of every canvas pixel's centre: two (H, W) arrays."""
    x = OX + (np.arange(W) + 0.5) * FT
    y = TOP - (np.arange(H) + 0.5) * FT
    return np.meshgrid(x, y)


def box_of(name):
    return json.load(open(os.path.join(DATA, name + ".json")))


def photo(name):
    """One of the survey's photographs on the canvas (NaN outside it): BGR, float32."""
    b = box_of(name)
    im = cv2.imread(os.path.join(DATA, name + ".jpg"))
    rx, ry = (b["x1"] - b["x0"]) / im.shape[1], (b["y1"] - b["y0"]) / im.shape[0]
    if FT / rx > 1.5:  # finer than the canvas: averaged down to it before it is read
        k = FT / rx
        im = cv2.GaussianBlur(im, (0, 0), 0.42 * k)
    X, Y = centres()
    u, v = (X - b["x0"]) / rx - 0.5, (b["y1"] - Y) / ry - 0.5
    out = cv2.remap(im, u.astype("f4"), v.astype("f4"), cv2.INTER_LINEAR).astype("f4")
    out[(u < 0) | (v < 0) | (u > im.shape[1] - 1) | (v > im.shape[0] - 1)] = np.nan
    return out


def dem(name):
    """A terrain grid: (feet, row 0 = NORTH, NaN = no data; its box)."""
    b = box_of(name)
    p = cv2.imread(os.path.join(DATA, name + ".png"))[:, :, ::-1].astype(np.int64)
    v = p[:, :, 0] * 256 + p[:, :, 1]
    return np.where(v > 0, b["zmin"] + (v - 1) * b["step"], np.nan), b


def survey_ground():
    """The survey's 2-ft grid on the canvas's pixels: the mean of the four nodes about each centre
    is the ground at the centre (the canvas's pixels are the grid's cells)."""
    z, b = dem("dem_site")
    h, w = z.shape
    c = (z[:-1, :-1] + z[1:, :-1] + z[:-1, 1:] + z[1:, 1:]) / 4
    out = np.full((H, W), np.nan)
    # the grid's south-west node is the lattice's origin; its bottom row of cells is the canvas's
    out[H - (h - 1):, : w - 1] = c
    return out


_country = None


def country_ground(X, Y):
    """The ground anywhere about the site, feet: the public elevation the pack's country is made of
    (8-ft nodes), read between its nodes."""
    global _country
    if _country is None:
        import zlib

        d = os.path.join(DATA, "world")
        j = json.load(open(os.path.join(d, "world.json")))["near"]
        n = j["nodes"]
        v = np.frombuffer(zlib.decompress(open(os.path.join(d, j["elev_file"]), "rb").read()), "<u2").reshape(n["h"], n["w"])
        _country = np.where(v > 0, j["zmin"] + (v.astype("f8") - 1) * j["step"], np.nan).astype("f4"), j
    z, j = _country
    u, w = (np.asarray(X) - j["x0"]) / j["cell"], (np.asarray(Y) - j["y0"]) / j["cell"]
    return cv2.remap(z, np.atleast_2d(u).astype("f4"), np.atleast_2d(w).astype("f4"), cv2.INTER_LINEAR)


def open_ground():
    """Where nothing taller than a man stands or throws its shadow: True on open ground. A crown and its
    shadow lie differently in every photograph — the sun and the camera were elsewhere — so two
    photographs are laid together by what is flat on the ground: roads, banks, bare earth."""
    import base64

    d = json.load(open(os.path.join(DATA, "trees_site.json")))
    col = lambda k, t: np.frombuffer(base64.b64decode(d["cols"][k]), t).astype("f8")
    x, y = d["x0"] + col("x", "<u2") * d["q_xy"], d["y0"] + col("y", "<u2") * d["q_xy"]
    h, r = col("h", "<u2") * d["q_h"], col("r", "u1") * d["q_r"]
    m = np.ones((H, W), "u1")
    for a, b, t, w in zip(x, y, h, r):
        if t < 6:
            continue
        c, q = (a - OX) / FT, (TOP - b) / FT
        w = w / FT + 1.5
        # the crown, and where its shadow falls: north by up to one and a half of its height in winter
        cv2.circle(m, (int(c), int(q)), int(np.ceil(w)), 0, -1)
        cv2.line(m, (int(c), int(q)), (int(c), int(q - 1.6 * t / FT)), 0, int(2 * w) + 1)
        cv2.circle(m, (int(c), int(q)), int(np.ceil(w + 0.35 * t / FT)), 0, -1)
    return m > 0


def grey(im):
    im = np.asarray(im, "f4")
    return im if im.ndim == 2 else im @ np.array([0.114, 0.587, 0.299], "f4")


def even(g, s=1.0, wide=16.0):
    """A picture as its detail: what is finer than `wide` pixels, over how much of it there is about
    each place. Two photographs of one ground in other light and on other film are alike in this."""
    ok = np.isfinite(g).astype("f4")
    g = np.where(ok > 0, g, 0).astype("f4")
    b = lambda a, k: cv2.GaussianBlur(a, (0, 0), k)
    n = np.maximum(b(ok, wide), 1e-3)
    a = b(g, s)
    d = (a - b(g, wide) / n) * ok
    sd = np.sqrt(np.maximum(b(d * d, wide) / n, 1e-3))
    return np.where(ok > 0, d / (sd + 2.0), 0).astype("f4"), ok


def shift_at(a, b, oka, okb, r, c, half, reach, use=None):
    """How far picture `b` lies from picture `a` about pixel (r, c): (dx, dy, peak, margin), in pixels
    east and north. None where either has no picture, or the best match is on the edge of the search."""
    R = half + reach
    if r - R < 0 or c - R < 0 or r + R >= a.shape[0] or c + R >= a.shape[1]:
        return None
    t = a[r - half:r + half + 1, c - half:c + half + 1]
    s = b[r - R:r + R + 1, c - R:c + R + 1]
    if oka[r - half:r + half + 1, c - half:c + half + 1].mean() < 0.98 or okb[r - R:r + R + 1, c - R:c + R + 1].mean() < 0.98 or t.std() < 0.2:
        return None
    if use is None:
        m = cv2.matchTemplate(s, t, cv2.TM_CCOEFF_NORMED)
    else:
        k = use[r - half:r + half + 1, c - half:c + half + 1].astype("f4")
        if k.mean() < 0.45:
            return None
        m = np.nan_to_num(cv2.matchTemplate(s, t, cv2.TM_CCOEFF_NORMED, mask=k), posinf=0, neginf=0)
    _, pk, _, (pc, pr) = cv2.minMaxLoc(m)
    n = m.shape[0]
    if pr < 1 or pc < 1 or pr > n - 2 or pc > n - 2:
        return None
    q = m.copy()
    q[max(0, pr - 4):pr + 5, max(0, pc - 4):pc + 5] = -1
    par = lambda l, m0, h: 0.5 * (l - h) / (l - 2 * m0 + h) if abs(l - 2 * m0 + h) > 1e-9 else 0.0
    dx = pc + par(m[pr, pc - 1], pk, m[pr, pc + 1]) - reach
    dy = -(pr + par(m[pr - 1, pc], pk, m[pr + 1, pc]) - reach)
    return dx, dy, pk, pk - q.max()


def offsets(a, b, half=64, reach=16, step=96, peak=0.35, margin=0.06, use=None):
    """`shift_at` over the canvas: an array of (x, y, dx, dy, peak), world feet and FEET."""
    (ea, oka), (eb, okb) = even(grey(a)), even(grey(b))
    out = []
    for r in range(half + reach, H - half - reach, step):
        for c in range(half + reach, W - half - reach, step):
            s = shift_at(ea, eb, oka, okb, r, c, half, reach, use)
            if s and s[2] > peak and s[3] > margin:
                out.append((OX + (c + 0.5) * FT, TOP - (r + 0.5) * FT, s[0] * FT, s[1] * FT, s[2]))
    return np.array(out).reshape(-1, 5)


def about(o):
    """What the offsets agree on: the median, and the spread about it (1.4826 x the median deviation)."""
    if len(o) == 0:
        return dict(places=0)
    m = np.median(o[:, 2:4], 0)
    s = 1.4826 * np.median(np.abs(o[:, 2:4] - m), 0)
    near = np.hypot(*(o[:, 2:4] - m).T)
    return dict(places=len(o), east_ft=round(float(m[0]), 2), north_ft=round(float(m[1]), 2), spread_ft=[round(float(v), 2) for v in s], within_5ft=round(float((near < 5).mean()), 2))
