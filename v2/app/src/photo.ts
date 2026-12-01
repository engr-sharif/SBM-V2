// A photograph kept where it was taken.
//
// The picture's own EXIF block says where (its GPS tag, through the site's
// affine) and when; a picture with no position is put where the device is, if
// the device is being followed, else where the view is looking — and its card
// says which, because the three are not equally sure. The picture is kept
// small enough to travel in the session (its long side 1,600 pixels), turned
// the way the camera held it. Nothing here is fabricated: a file that is not a
// picture makes nothing, and says so.

import type { Engine } from "./pkg/sbmm_web.js";
import { readExif } from "./exif.ts";

export type Photos = {
  /** Keep a picture (its file's bytes) as a photograph: its id, or 0. */
  take(bytes: Uint8Array, type?: string): Promise<number>;
  /** Ask for pictures (the camera, on a phone) and keep each. */
  pick(): void;
};

/** The long side a kept picture is made no larger than, pixels. */
export const LONG_SIDE = 1600;

/** Where a picture goes, in the order the three are trusted: its own GPS tag,
 *  the device, the view. `plane` turns a longitude and latitude into world
 *  feet (empty where it cannot). */
export function placeOf(exif: { lat: number | null; lon: number | null } | null, plane: (lon: number, lat: number) => ArrayLike<number>, device: ArrayLike<number> | null, view: ArrayLike<number> | null): { x: number; y: number; source: "exif" | "device" | "tap" } | null {
  if (exif && exif.lat !== null && exif.lon !== null && Number.isFinite(exif.lat) && Number.isFinite(exif.lon)) {
    const p = plane(exif.lon, exif.lat);
    if (p.length >= 2 && Number.isFinite(p[0]!) && Number.isFinite(p[1]!)) return { x: p[0]!, y: p[1]!, source: "exif" };
  }
  if (device && device.length >= 2 && Number.isFinite(device[0]!) && Number.isFinite(device[1]!)) return { x: device[0]!, y: device[1]!, source: "device" };
  if (view && view.length >= 2 && Number.isFinite(view[0]!) && Number.isFinite(view[1]!)) return { x: view[0]!, y: view[1]!, source: "tap" };
  return null;
}

export function attachPhotos(canvas: HTMLCanvasElement, engine: Engine, hooks: { device(): number[]; say(text: string, ms?: number): void; made(id: number): void }): Photos {
  /** The picture as a JPEG no larger than LONG_SIDE, upright: a data URL, or "" if it is not a picture. */
  const small = async (bytes: Uint8Array, type: string): Promise<string> => {
    let bmp: ImageBitmap;
    try { bmp = await createImageBitmap(new Blob([bytes as BlobPart], { type }), { imageOrientation: "from-image" }); } catch { return ""; }
    const k = Math.min(1, LONG_SIDE / Math.max(bmp.width, bmp.height));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(bmp.width * k));
    c.height = Math.max(1, Math.round(bmp.height * k));
    c.getContext("2d")!.drawImage(bmp, 0, 0, c.width, c.height);
    bmp.close();
    return c.toDataURL("image/jpeg", 0.82);
  };
  const take: Photos["take"] = async (bytes, type = "image/jpeg") => {
    const img = await small(bytes, type);
    if (!img) { hooks.say("That file is not a picture."); return 0; }
    const exif = readExif(bytes);
    const dev = hooks.device();
    const mid = engine.pick(canvas.clientWidth / 2, canvas.clientHeight / 2);
    const at = placeOf(exif, (lon, lat) => engine.to_plane(lon, lat), dev.length ? dev : null, mid.length ? mid : null);
    if (!at) { hooks.say("Nowhere to put it: the picture has no position, and the view is not on the ground."); return 0; }
    const id = engine.work_add_photo(at.x, at.y, img, exif?.taken ?? "", at.source);
    if (!id) { hooks.say("That picture could not be kept."); return 0; }
    hooks.say(at.source === "exif" ? "Placed where the photograph's GPS tag says." : at.source === "device" ? "No position in the picture: placed where this device is." : "No position in the picture: placed where the view is looking.", 4200);
    hooks.made(id);
    return id;
  };
  const input = document.createElement("input");
  input.type = "file";
  input.accept = "image/*";
  input.multiple = true;
  input.setAttribute("capture", "environment");
  input.hidden = true;
  document.body.append(input);
  input.onchange = async () => {
    for (const f of [...(input.files ?? [])]) await take(new Uint8Array(await f.arrayBuffer()), f.type || "image/jpeg");
    input.value = "";
  };
  return { take, pick: () => input.click() };
}
