// Where the sun is, and the sky it is in. The photograph was taken with the
// sun in the south, a third of the way up; the view is lit the same way until
// the sun is moved, and then the photograph is relit, the relief and the solids
// are lit, and the sky follows.
//
// ONE SUN, TWO HANDS ON IT. The dome is the sky seen from above, north up: the
// middle is overhead, the rim is the horizon, and the dot is the sun. The clock
// puts it where it stands over the site at a date and an hour. A sun put by the
// dome belongs to no hour, so the clock lets go of it; a sun put by the clock
// is on the dome like any other.
//
// The clouds are a choice of their own. They are in the sky and in the water,
// never on the map: a plan view is the same under all of them.

import type { Engine } from "./pkg/sbmm_web.js";

const STORE = "sbv2.sun.v1";
const SKIES = "sbv2.sky.v1";
const PHOTO: [number, number] = [180, 33];
const WINDS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
/** The hours the slider runs over, minutes: first light in June to the last of it. */
const FROM = 5 * 60, TO = 21.5 * 60;
/** How long the day takes to play, ms. */
const PLAY = 20000;
const CLOUDS: [Clouds, string, string][] = [["clear", "Clear", "No clouds"], ["few", "A few", "Fair-weather clouds"], ["overcast", "Overcast", "One layer of cloud, and the light under it"], ["rain", "Rain", "Rain, for the look of it"]];

export type Clouds = "clear" | "few" | "overcast" | "rain";
/** A date (`2026-06-21`) and minutes after midnight, by the site's clock. */
export type Hour = { date: string; min: number };
export type Sun = {
  said(): { az: number; el: number; photo: boolean };
  set(az: number, el: number): void;
  /** The hour the sun was put at, or null when it was put by hand or is as photographed. */
  hour(): Hour | null;
  at(date: string, min: number): void;
  play(on?: boolean): void;
  playing(): boolean;
  sky(): { clouds: Clouds; shadows: boolean };
  setSky(clouds: Clouds, shadows?: boolean): void;
};
type Ask = { sun_at(y: number, m: number, d: number, min: number): Float64Array; sun_day(y: number, m: number, d: number): Float64Array };

const clockOf = (min: number): string => {
  const m = Math.round(min);
  const h = Math.floor(m / 60) % 24;
  return `${h % 12 || 12}:${String(m % 60).padStart(2, "0")} ${h < 12 ? "am" : "pm"}`;
};
const partsOf = (date: string): [number, number, number] | null => {
  const k = /^(\d{4})-(\d\d)-(\d\d)$/.exec(date);
  if (!k) return null;
  const [y, m, d] = [Number(k[1]), Number(k[2]), Number(k[3])];
  const real = new Date(Date.UTC(y, m - 1, d));
  return y >= 1900 && y <= 2100 && real.getUTCMonth() === m - 1 && real.getUTCDate() === d ? [y, m, d] : null;
};
const today = (): string => { const t = new Date(); return `${t.getFullYear()}-${String(t.getMonth() + 1).padStart(2, "0")}-${String(t.getDate()).padStart(2, "0")}`; };

/** `clouds`: the sky there is until one is chosen. */
export function attachSun(engine: Engine, kick: () => void, clouds: Clouds): Sun {
  const ask = engine.constructor as unknown as Ask;
  const host = document.getElementById("ground")!;
  const row = document.createElement("div");
  row.className = "sun";
  row.innerHTML = `<div class="dome" role="slider" tabindex="0" aria-label="Where the sun is"><i></i></div><div class="st"><b></b><button type="button">As photographed</button></div>`;
  const hours = document.createElement("div");
  hours.className = "hours";
  hours.innerHTML = `<div class="when"><button type="button" class="play" aria-pressed="false" aria-label="Play the day"></button><output></output><input type="date" aria-label="The date" min="1900-01-01" max="2100-12-31"></div>
<div class="track"><div class="day"></div><input type="range" min="${FROM}" max="${TO}" step="5" aria-label="The hour"><div class="t"><span></span><span></span></div></div>
<div class="pick sky" role="radiogroup" aria-label="Clouds"></div><label class="ct sh"><input type="checkbox"><span>Cloud shadows</span></label>`;
  // on a small glass the hour and the clouds are kept folded (style.css); elsewhere this button is not shown
  const more = document.createElement("button");
  more.type = "button";
  more.className = "more";
  more.textContent = "The hour and the clouds";
  more.setAttribute("aria-expanded", "false");
  more.onclick = () => more.setAttribute("aria-expanded", String(more.getAttribute("aria-expanded") !== "true"));
  host.append(row, more, hours);
  const dome = row.querySelector<HTMLElement>(".dome")!;
  const dot = row.querySelector<HTMLElement>(".dome i")!;
  const text = row.querySelector<HTMLElement>("b")!;
  const back = row.querySelector<HTMLButtonElement>("button")!;
  const playBtn = hours.querySelector<HTMLButtonElement>(".play")!;
  const time = hours.querySelector<HTMLOutputElement>("output")!;
  const dateBox = hours.querySelector<HTMLInputElement>("input[type=date]")!;
  const slide = hours.querySelector<HTMLInputElement>("input[type=range]")!;
  const day = hours.querySelector<HTMLElement>(".day")!;
  const ends = hours.querySelectorAll<HTMLElement>(".t span");
  const picks = hours.querySelector<HTMLElement>(".pick")!;
  const shade = hours.querySelector<HTMLInputElement>(".sh input")!;
  dome.title = "The sky from above, north up: drag the sun. Arrow keys turn and raise it";
  back.title = "The sun where it was when the photograph was taken: the south, 33 degrees up";
  slide.title = "The hour at the site, Pacific time";
  shade.parentElement!.title = "The clouds' own shadows on the ground, once the sun is moved from where the photograph has it";

  let hour: Hour | null = null;
  // the date a clock that is not running shows: the last one used, or today's
  let date = today();

  const said = () => {
    const [az, el, photo] = engine.sun() as unknown as [number, number, number];
    return { az, el, photo: photo === 1 };
  };
  const draw = () => {
    const s = said();
    const r = ((90 - Math.max(s.el, 0)) / 90) * 50;
    const a = (s.az * Math.PI) / 180;
    dot.style.left = `${50 + r * Math.sin(a)}%`;
    dot.style.top = `${50 - r * Math.cos(a)}%`;
    dot.classList.toggle("set", s.el < -0.833);
    const az = Math.round(s.az) % 360;
    const up = Math.round(s.el);
    text.textContent = `${WINDS[Math.round(az / 45) % 8]} ${az}° · ${up < 0 ? `${-up}° down` : `${up}° up`}`;
    dome.setAttribute("aria-valuetext", text.textContent);
    back.hidden = s.photo;
    // the clock: the hour, and the day it is in, marked on the slider from sunrise to sunset
    hours.classList.toggle("free", !hour);
    time.textContent = hour ? clockOf(hour.min) : "No hour";
    if (dateBox.value !== date && document.activeElement !== dateBox) dateBox.value = date;
    const [rise, noon, set] = ask.sun_day(...(partsOf(date) ?? partsOf(today())!)) as unknown as [number, number, number];
    slide.value = String(hour ? hour.min : noon);
    slide.setAttribute("aria-valuetext", time.textContent);
    const at = (m: number) => `${(((m - FROM) / (TO - FROM)) * 100).toFixed(2)}%`;
    day.style.left = at(rise);
    day.style.right = `calc(100% - ${at(set)})`;
    ends[0]!.textContent = clockOf(rise);
    ends[1]!.textContent = clockOf(set);
    ends[0]!.style.left = at(rise);
    ends[1]!.style.left = at(set);
    ends[0]!.title = "Sunrise";
    ends[1]!.title = "Sunset";
  };
  const keep = () => {
    const s = said();
    try {
      if (s.photo && !hour) localStorage.removeItem(STORE);
      else localStorage.setItem(STORE, JSON.stringify(hour ? { date: hour.date, min: Math.round(hour.min) } : [Math.round(s.az * 10) / 10, Math.round(s.el * 10) / 10]));
    } catch { /* not kept */ }
  };

  // ---- by the dome
  const put = (az: number, el: number) => {
    stop();
    hour = null;
    engine.set_sun(((az % 360) + 360) % 360, Math.max(0, Math.min(90, el)));
    keep();
    draw();
    kick();
  };

  // ---- by the clock
  const place = (d: string, min: number): boolean => {
    const p = partsOf(d);
    if (!p) return false;
    const [az, el] = ask.sun_at(...p, min) as unknown as [number, number];
    hour = { date: d, min };
    date = d;
    engine.set_sun(az, el);
    draw();
    kick();
    return true;
  };
  const at = (d: string, min: number) => { stop(); if (place(d, Math.max(0, Math.min(1439, min)))) keep(); };
  slide.oninput = () => at(date, Number(slide.value));
  dateBox.onchange = () => {
    if (!partsOf(dateBox.value)) { dateBox.value = date; return; }
    if (hour) at(dateBox.value, hour.min);
    else { date = dateBox.value; draw(); }
  };
  dateBox.addEventListener("blur", () => draw());

  // ---- the day played: from sunrise to sunset once, and it stops there. Where motion is unwelcome the sun goes
  // an hour at a time, each a still picture, and no frame is asked for in between
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  let run = 0;
  let raf = 0;
  let wait = 0;
  const stop = () => {
    if (!run) return;
    run = 0;
    cancelAnimationFrame(raf);
    clearTimeout(wait);
    playBtn.setAttribute("aria-pressed", "false");
    playBtn.setAttribute("aria-label", "Play the day");
    playBtn.title = "The day from sunrise to sunset";
    keep();
  };
  const play = (on = !run) => {
    if (!on || run) { stop(); return; }
    const d = date;
    const [rise, , set] = ask.sun_day(...partsOf(d)!) as unknown as [number, number, number];
    // from the hour it is at, or from the beginning when there is none or the day is over
    const first = hour && hour.min > rise && hour.min < set - 15 ? hour.min : rise;
    const long = PLAY * ((set - first) / (set - rise));
    const t0 = performance.now();
    run = 1;
    playBtn.setAttribute("aria-pressed", "true");
    playBtn.setAttribute("aria-label", "Stop the day");
    playBtn.title = "Stop where it is";
    const still = calm.matches;
    const step = () => {
      if (!run) return;
      const k = Math.min((performance.now() - t0) / long, 1);
      const m = first + (set - first) * k;
      place(d, still && k < 1 ? Math.max(first, Math.floor(m / 60) * 60) : m);
      if (k >= 1) stop();
      else if (still) wait = window.setTimeout(step, (60 - (m % 60)) / (set - first) * long + 20);
      else raf = requestAnimationFrame(step);
    };
    step();
  };
  playBtn.title = "The day from sunrise to sunset";
  playBtn.onclick = () => play();

  const over = (e: PointerEvent) => {
    const b = dome.getBoundingClientRect();
    const x = (e.clientX - b.left) / b.width - 0.5;
    const y = (e.clientY - b.top) / b.height - 0.5;
    put((Math.atan2(x, -y) * 180) / Math.PI, 90 - Math.min(1, Math.hypot(x, y) * 2) * 90);
  };
  // the drag is the dome's own until the button comes up, wherever the pointer goes
  let held = -1;
  dome.addEventListener("pointerdown", e => {
    held = e.pointerId;
    try { dome.setPointerCapture(e.pointerId); } catch { /* a pointer that cannot be held still sets the sun where it pressed */ }
    over(e);
  });
  dome.addEventListener("pointermove", e => { if (e.pointerId === held) over(e); });
  for (const end of ["pointerup", "pointercancel", "lostpointercapture"]) dome.addEventListener(end, () => { held = -1; });
  dome.addEventListener("keydown", e => {
    const s = said();
    const step = e.shiftKey ? 15 : 5;
    if (e.key === "ArrowLeft") put(s.az - step, s.el);
    else if (e.key === "ArrowRight") put(s.az + step, s.el);
    else if (e.key === "ArrowUp") put(s.az, s.el + step);
    else if (e.key === "ArrowDown") put(s.az, s.el - step);
    else if (e.key === "Home") put(...PHOTO);
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  back.onclick = () => put(...PHOTO);

  // ---- the clouds
  let sky = { clouds, shadows: false };
  const showSky = () => {
    for (const b of picks.querySelectorAll<HTMLButtonElement>("button")) b.setAttribute("aria-checked", String(b.dataset["sky"] === sky.clouds));
    shade.checked = sky.shadows;
    shade.parentElement!.hidden = sky.clouds !== "few";
  };
  const setSky = (c: Clouds, shadows = sky.shadows) => {
    if (!engine.set_clouds(c, shadows)) return;
    sky = { clouds: c, shadows };
    try { localStorage.setItem(SKIES, JSON.stringify(sky)); } catch { /* not kept */ }
    showSky();
    kick();
  };
  for (const [c, label, title] of CLOUDS) {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.title = title;
    b.dataset["sky"] = c;
    b.setAttribute("role", "radio");
    b.onclick = () => setSky(c);
    picks.append(b);
  }
  shade.onchange = () => setSky(sky.clouds, shade.checked);

  // where they were left
  try {
    const was = JSON.parse(localStorage.getItem(STORE) ?? "null") as unknown;
    if (Array.isArray(was) && Number.isFinite(was[0]) && Number.isFinite(was[1])) engine.set_sun(was[0], was[1]);
    else if (was && typeof was === "object") {
      const { date: d, min } = was as Partial<Hour>;
      if (typeof d === "string" && Number.isFinite(min)) place(d, Math.max(0, Math.min(1439, min!)));
    }
  } catch { /* nothing kept */ }
  try {
    const was = JSON.parse(localStorage.getItem(SKIES) ?? "null") as { clouds?: unknown; shadows?: unknown } | null;
    const c = CLOUDS.find(k => k[0] === was?.clouds);
    if (c) sky = { clouds: c[0], shadows: was!.shadows === true };
  } catch { /* nothing kept */ }
  engine.set_clouds(sky.clouds, sky.shadows);
  showSky();
  draw();
  kick();
  return { said, set: put, hour: () => (hour ? { ...hour } : null), at, play, playing: () => run === 1, sky: () => ({ ...sky }), setSky };
}
