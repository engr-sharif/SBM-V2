// Spike data: the 2-ft site DEM as raw little-endian u16, row 0 = SOUTH.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { decodePNG } from "../../test/lib/png.mjs";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const R = path.resolve(HERE, "..", "..");
const meta = JSON.parse(fs.readFileSync(path.join(R, "data/dem_site.json"), "utf8"));
const png = decodePNG(fs.readFileSync(path.join(R, "data/dem_site.png")));
const { w, h } = png, c = png.channels, out = new Uint16Array(w * h);
for (let j = 0; j < h; j++) {
  const src = (h - 1 - j) * w * c;            // PNG row 0 is north
  for (let i = 0; i < w; i++) out[j * w + i] = png.data[src + i * c] * 256 + png.data[src + i * c + 1];
}
fs.mkdirSync(path.join(HERE, "data"), { recursive: true });
fs.writeFileSync(path.join(HERE, "data/site.u16"), Buffer.from(out.buffer));
fs.writeFileSync(path.join(HERE, "data/site.json"), JSON.stringify(meta));
fs.copyFileSync(path.join(R, "data/ortho_site.jpg"), path.join(HERE, "data/ortho_site.jpg"));
fs.copyFileSync(path.join(R, "data/ortho_site.json"), path.join(HERE, "data/ortho_site.json"));
console.log("site", w, h, "->", (out.byteLength / 1e6).toFixed(1), "MB");
