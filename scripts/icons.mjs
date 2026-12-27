// Dessine le logo et les icônes du Mac, de l'iPhone et de la montre à partir d'une seule forme.
// Usage : . scripts/env.sh && node scripts/icons.mjs (demande npm ci dans apps/desktop et le Chromium de Playwright)
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const desktop = join(root, "apps/desktop");
const mac = join(desktop, "src-tauri/icons");
const phone = join(root, "apps/ios/App/Resources/Assets.xcassets/AppIcon.appiconset");
const watch = join(root, "apps/ios/Watch/Resources/Assets.xcassets/AppIcon.appiconset");

/** Deux gouttes qui fusionnent, dans un carré de 200. Le contour est celui d'un flou suivi d'un seuil, réécrit en courbes. */
const DROPS =
  "M131.72 116.55C122.51 124.06 122.75 137.34 107.36 148.78C96.83 156.62 83.44 159.56 70.58 156.87C57.75 154.17 46.68 146.11 40.18 134.72C33.70 123.35 32.38 109.75 36.56 97.35C40.75 84.93 50.06 74.90 62.13 69.78C79.48 62.43 90.56 69.19 101.74 64.06C111.50 59.59 117.90 48.16 134.95 48.68C145.86 49.01 155.81 54.99 161.21 64.47C166.62 73.95 166.71 85.56 161.45 95.12C153.29 109.93 140.05 109.76 131.72 116.55Z";
/** Le milieu à l'œil, entre le centre de gravité et celui du cercle qui entoure la forme. */
const MIDDLE = [99, 101.5];

const stops = (colors) => colors.map((color, index) => `<stop offset="${index}" stop-color="${color}" />`).join("");

const inks = ([from, to], shine) => `<linearGradient id="eau" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="200" y2="200">${stops([from, to])}</linearGradient>
    <radialGradient id="reflet" gradientUnits="userSpaceOnUse" cx="70" cy="60" r="100"><stop offset="0" stop-color="#fff" stop-opacity="${shine}" /><stop offset="1" stop-color="#fff" stop-opacity="0" /></radialGradient>`;

const drops = `<path fill="url(#eau)" d="${DROPS}" />
  <path fill="url(#reflet)" d="${DROPS}" />`;

const BLUE = ["#7DD3FC", "#2563EB"];
const SHINE = 0.55;

/** Le logo seul, sans fond. */
const logo = `<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200" viewBox="27 30 144 144">
  <defs>
    ${inks(BLUE, SHINE)}
  </defs>
  ${drops}
</svg>
`;

/** La forme au milieu d'une icône de 1024, `scale` fois plus grande. */
const centered = (scale) =>
  `<g transform="translate(${512 - MIDDLE[0] * scale} ${512 - MIDDLE[1] * scale}) scale(${scale})">
  ${drops}
  </g>`;

/** Le Mac affiche l'icône telle quelle : le carré arrondi, sa marge et son ombre en font partie. */
const tile = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    ${inks(BLUE, SHINE)}
    <filter id="ombre" x="-10%" y="-10%" width="120%" height="125%">
      <feDropShadow dx="0" dy="12" stdDeviation="14" flood-color="#0b131b" flood-opacity="0.32" />
    </filter>
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="186" fill="#fff" filter="url(#ombre)" />
  ${centered(4)}
</svg>
`;

/** L'iPhone et la montre découpent eux-mêmes l'icône : elle remplit le carré, sans transparence. */
const full = (paper, ink = BLUE, shine = SHINE) => `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    ${inks(ink, shine)}
    <linearGradient id="fond" x1="0" y1="0" x2="0" y2="1">${stops(paper)}</linearGradient>
  </defs>
  <rect width="1024" height="1024" fill="url(#fond)" />
  ${centered(5)}
</svg>`;

writeFileSync(join(root, "docs/images/logo.svg"), logo);
writeFileSync(join(mac, "icon.svg"), tile);

const folder = mkdtempSync(join(tmpdir(), "icones-"));
try {
  execFileSync(join(desktop, "node_modules/.bin/tauri"), ["icon", join(mac, "icon.svg"), "--output", folder], { cwd: desktop, stdio: "ignore" });
  for (const name of ["32x32.png", "128x128.png", "128x128@2x.png", "icon.icns"]) copyFileSync(join(folder, name), join(mac, name));
} finally {
  rmSync(folder, { recursive: true });
}

const { chromium } = createRequire(join(desktop, "package.json"))("@playwright/test");
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1024, height: 1024 } });
  const white = full(["#fff", "#fff"]);
  for (const [path, image] of [
    [join(phone, "icon.png"), white],
    [join(watch, "icon.png"), white],
    // Les deux autres apparences d'iOS : un fond sombre, et des gris que le système teinte.
    [join(phone, "icon-dark.png"), full(["#1b2733", "#0d141b"])],
    [join(phone, "icon-tinted.png"), full(["#1a1a1a", "#000"], ["#e6e6e6", "#8c8c8c"])],
  ]) {
    await page.setContent(`<style>body{margin:0}svg{display:block}</style>${image}`);
    await page.screenshot({ path });
  }
} finally {
  await browser.close();
}
