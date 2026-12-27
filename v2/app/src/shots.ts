// The pictures in the panel: small views of the app itself, taken from it
// (tools/shots.mjs) and carried with it. One that is not there is not shown.

const FILES = import.meta.glob("./shots/*.webp", { eager: true, query: "?url", import: "default" }) as Record<string, string>;
export const shot = (id: string): string => FILES[`./shots/${id}.webp`] ?? "";
