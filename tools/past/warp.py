"""The public photographs that come already in place (NAIP), brought onto the canvas in ONE resampling
from the pixels they were delivered in."""
import cv2
import numpy as np
from pyproj import Transformer

from pastlib import *


def grid_to(epsg, step=64):
    """Canvas pixel centres in another coordinate system: exact every `step` pixels, straight between."""
    T = Transformer.from_crs(6418, epsg, always_xy=True)
    c, r = np.arange(0, W + step, step), np.arange(0, H + step, step)
    x, y = np.meshgrid(OX + (c + 0.5) * FT, TOP - (r + 0.5) * FT)
    a, b = T.transform(x, y)
    m = np.array([[1 / step, 0, 0], [0, 1 / step, 0]], "f8")
    cc, rr = np.meshgrid(np.arange(W) / step, np.arange(H) / step)
    a0, b0 = a.mean(), b.mean()
    f = lambda g: cv2.remap((g).astype("f4"), cc.astype("f4"), rr.astype("f4"), cv2.INTER_LINEAR)
    return f(a - a0).astype("f8") + a0, f(b - b0).astype("f8") + b0


def onto(im, left, top, res, E, N):
    """Read a picture (its outer corner `left`, `top`, `res` units a pixel) at the canvas's places."""
    u, v = (E - left) / res - 0.5, (top - N) / res - 0.5
    out = cv2.remap(im, u.astype("f4"), v.astype("f4"), cv2.INTER_CUBIC, borderMode=cv2.BORDER_CONSTANT, borderValue=(0, 0, 0)).astype("f4")
    bad = (u < 1) | (v < 1) | (u > im.shape[1] - 2) | (v > im.shape[0] - 2)
    out[bad] = np.nan
    return out
