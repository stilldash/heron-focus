// The accent follows the macOS accent setting, like native apps: Heron's own
// steel blue shows only when that setting is Multicolor (Apple HIG, Color ›
// App accent colors). Every window re-reads it when it gains focus, so a
// change in System Settings shows up the next time the panel opens.
import { invoke } from "@tauri-apps/api/core";

type Rgb = [number, number, number];
/** [light, dark] fill colors. */
type Pair = [string, string];

/** Heron's own accent, shown under Multicolor and on Windows/Linux. */
const BRAND: Pair = ["#3f6a8a", "#8fb4d3"];

/** macOS accent colors by `AppleAccentColor` index. */
const SYSTEM: Record<number, Pair> = {
  [-1]: ["#8c8c8c", "#989898"], // graphite
  0: ["#e0383e", "#ff5257"], // red
  1: ["#f7821b", "#f7821b"], // orange
  2: ["#ffc600", "#ffc600"], // yellow
  3: ["#62ba46", "#62ba46"], // green
  4: ["#007aff", "#0a84ff"], // blue
  5: ["#953d96", "#a550a7"], // purple
  6: ["#f74f9e", "#f74f9e"], // pink
};

/** Surfaces accent text sits on; keep in sync with style.css. */
const SURFACES = { light: ["#f1f1f2", "#ffffff"], dark: ["#1c1c1e", "#2a2a2d"] };
const INK = { light: "#1d1d1f", dark: "#f2f2f4" };

const hex = (h: string): Rgb => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) as Rgb;
const css = ([r, g, b]: Rgb, a = 1) =>
  a === 1 ? `rgb(${r} ${g} ${b})` : `rgb(${r} ${g} ${b} / ${a})`;
const mix = (a: Rgb, b: Rgb, t: number): Rgb =>
  a.map((v, i) => Math.round(v + (b[i] - v) * t)) as Rgb;

function luminance(c: Rgb): number {
  const [r, g, b] = c.map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: Rgb, b: Rgb): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** Text on a filled accent button: white or near-black, whichever reads better. */
function onFill(fill: Rgb, dark: Rgb): Rgb {
  const white: Rgb = [255, 255, 255];
  return contrast(fill, white) >= contrast(fill, dark) ? white : dark;
}

/** Accent used as text: pull it toward the text color until it reaches 4.5:1 on every surface. */
function inkFor(fill: Rgb, toward: Rgb, surfaces: Rgb[]): Rgb {
  for (let t = 0; t <= 1; t += 0.05) {
    const c = mix(fill, toward, t);
    if (surfaces.every((s) => contrast(c, s) >= 4.5)) return c;
  }
  return toward;
}

export function accentVars(index: number | null, dark: boolean): Record<string, string> {
  const pair = (index !== null && SYSTEM[index]) || BRAND;
  const scheme = dark ? "dark" : "light";
  const surfaces = SURFACES[scheme].map(hex);
  const black: Rgb = [0, 0, 0];
  const white: Rgb = [255, 255, 255];
  // System blue and red carry white labels at ~4.2:1; deepen them just enough for 4.5:1.
  let fill = hex(pair[dark ? 1 : 0]);
  const label = onFill(fill, hex("#1d1d1f"));
  for (let t = 0.04; contrast(fill, label) < 4.5 && t <= 0.5; t += 0.04) {
    fill = mix(hex(pair[dark ? 1 : 0]), label[0] === 255 ? black : white, t);
  }
  const ink = inkFor(fill, hex(INK[scheme]), surfaces);
  return {
    "--accent": css(fill),
    "--accent-hover": css(mix(fill, dark ? white : black, 0.1)),
    "--accent-press": css(mix(fill, black, 0.18)),
    "--accent-fg": css(label),
    "--accent-soft": dark ? css(fill, 0.16) : css(mix(fill, white, 0.86)),
    "--accent-soft-hover": dark ? css(fill, 0.24) : css(mix(fill, white, 0.78)),
    "--accent-ink": css(ink),
    "--ring": css(fill, dark ? 0.55 : 0.45),
  };
}

const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let current: number | null = null;

function apply() {
  const vars = accentVars(current, darkQuery.matches);
  for (const [k, v] of Object.entries(vars)) document.documentElement.style.setProperty(k, v);
}

async function refresh() {
  try {
    current = await invoke<number | null>("system_accent");
  } catch {
    current = null;
  }
  apply();
}

/** Call once per window. */
export function followSystemAccent() {
  apply();
  void refresh();
  window.addEventListener("focus", () => void refresh());
  darkQuery.addEventListener("change", apply);
}
