// Renders brand SVGs to PNGs. Run via `npm run icons` (also runs `tauri icon`).
import { Resvg } from "@resvg/resvg-js";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const svg = (n) => readFileSync(join(root, "assets/icon", n), "utf8");
const render = (src, size, bg) =>
  new Resvg(src, {
    fitTo: { mode: "width", value: size },
    ...(bg ? { background: bg } : {}),
  })
    .render()
    .asPng();
const out = (p, buf) => writeFileSync(join(root, p), buf);

mkdirSync(join(root, "src-tauri/icons/tray"), { recursive: true });
out("assets/icon/heron-1024.png", render(svg("heron.svg"), 1024));
out("src-tauri/icons/tray/idle.png", render(svg("heron-tray.svg"), 44));
out("src-tauri/icons/tray/running.png", render(svg("heron-tray-active.svg"), 44));
// Windows/Linux have no template rendering and panels are often dark: a light
// glyph on a dark rounded square (like the app icon) is visible on any panel.
const darkSquare = (name) => {
  const inner = svg(name)
    .replaceAll("#000", "#F1EFE8")
    .replace(/^<svg[^>]*>/, "")
    .replace(/<\/svg>\s*$/, "");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="44" height="44" viewBox="12 15 80 80"><rect x="12" y="15" width="80" height="80" rx="18" fill="#2C2C2A"/><g transform="translate(52 55) scale(0.8) translate(-52 -55)">${inner}</g></svg>`;
};
out("src-tauri/icons/tray/idle-dark.png", render(darkSquare("heron-tray.svg"), 44));
out("src-tauri/icons/tray/running-dark.png", render(darkSquare("heron-tray-active.svg"), 44));

// Legibility preview: tray glyphs at 16/22/32 on light and dark, app icon at 32/64/128.
const W = 560;
const items = [];
const b64 = (buf) => buf.toString("base64");
const rows = [
  ["#f2f2f2", "#000000"],
  ["#2a2a2a", "#ffffff"],
];
let y = 0;
for (const [bg, fg] of rows) {
  items.push(`<rect x="0" y="${y}" width="${W}" height="70" fill="${bg}"/>`);
  let x = 20;
  for (const name of ["heron-tray.svg", "heron-tray-active.svg"]) {
    const src = svg(name).replaceAll("#000", fg);
    for (const s of [16, 22, 32]) {
      items.push(
        `<image x="${x}" y="${y + (70 - s) / 2}" width="${s}" height="${s}" href="data:image/png;base64,${b64(render(src, s))}"/>`,
      );
      x += s + 24;
    }
    x += 60;
  }
  y += 70;
}
items.push(`<rect x="0" y="${y}" width="${W}" height="170" fill="#808080"/>`);
let ax = 20;
for (const s of [32, 64, 128]) {
  items.push(
    `<image x="${ax}" y="${y + 20 + (128 - s) / 2}" width="${s}" height="${s}" href="data:image/png;base64,${b64(render(svg("heron.svg"), s))}"/>`,
  );
  ax += s + 40;
}
const preview = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${y + 170}">${items.join("")}</svg>`;
out("assets/icon/preview.png", render(preview, W * 2));
