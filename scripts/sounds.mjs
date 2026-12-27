// Écrit les sons des apps dans sounds/, d'après scripts/sounds/recipes.mjs. Les deux apps prennent ces fichiers.
//   node scripts/sounds.mjs           réécrit tout
//   node scripts/sounds.mjs --check   échoue si un fichier livré ne sort pas des recettes
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { MOMENTS, STYLES, recipe } from "./sounds/recipes.mjs";
import { render, wav } from "./sounds/render.mjs";

const folder = join(import.meta.dirname, "../sounds");
const made = new Map(
  Object.keys(STYLES).flatMap((style) =>
    MOMENTS.map((moment) => [`${style}-${moment}.wav`, wav(render(recipe(style, moment)))]),
  ),
);
mkdirSync(folder, { recursive: true });
const present = readdirSync(folder).filter((name) => name.endsWith(".wav"));

if (process.argv.includes("--check")) {
  const wrong = [
    ...present.filter((name) => !made.has(name)),
    ...[...made].filter(([name, data]) => !present.includes(name) || !data.equals(readFileSync(join(folder, name)))).map(([name]) => name),
  ];
  if (wrong.length) {
    console.error(`Sons à refaire avec node scripts/sounds.mjs : ${wrong.join(", ")}`);
    process.exit(1);
  }
  console.log(`${made.size} sons conformes aux recettes.`);
} else {
  for (const name of present) if (!made.has(name)) rmSync(join(folder, name));
  for (const [name, data] of made) writeFileSync(join(folder, name), data);
  const size = [...made.values()].reduce((sum, data) => sum + data.length, 0);
  console.log(`${made.size} sons, ${Math.round(size / 1024)} Kio.`);
}
