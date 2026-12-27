#!/usr/bin/env node
// Prépare le fichier latest.json lu par l'app, après avoir vérifié la signature de l'archive.
//
//   node scripts/update-manifest.mjs --archive Merja.app.tar.gz --version 0.2.0 \
//     --url https://exemple.org/merja/Merja_0.2.0.app.tar.gz --arch universal --out latest.json
//
// La clé publique vient de MERJA_UPDATE_PUBKEY, celle inscrite dans l'app. La signature est lue à côté
// de l'archive (.sig). Une signature qui ne correspond pas serait refusée par toutes les apps installées.
import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { checked } from "./minisign.mjs";

const { values } = parseArgs({
  options: {
    archive: { type: "string" },
    version: { type: "string" },
    url: { type: "string" },
    arch: { type: "string", default: "aarch64" },
    notes: { type: "string", default: "" },
    out: { type: "string", default: "latest.json" },
  },
});

function stop(message) {
  console.error(message);
  process.exit(1);
}

const TARGETS = {
  aarch64: ["darwin-aarch64"],
  x86_64: ["darwin-x86_64"],
  universal: ["darwin-aarch64", "darwin-x86_64"],
};
const pubkey = process.env.MERJA_UPDATE_PUBKEY?.trim();
if (!pubkey) stop("MERJA_UPDATE_PUBKEY est vide.");
if (!values.archive || !values.version || !values.url) stop("Il manque --archive, --version ou --url.");
if (!/^\d+\.\d+\.\d+$/.test(values.version)) stop(`Version invalide : ${values.version}`);
if (!values.url.startsWith("https://")) stop("L'app n'accepte que des adresses https.");
if (!(values.arch in TARGETS)) stop(`Architecture inconnue : ${values.arch}`);

let signature;
try {
  ({ signature } = checked(values.archive, pubkey, values.version));
} catch (error) {
  stop(error.message);
}

const entry = { signature, url: values.url };
const manifest = {
  version: values.version,
  notes: values.notes,
  pub_date: new Date().toISOString(),
  platforms: Object.fromEntries(TARGETS[values.arch].map((target) => [target, entry])),
};
writeFileSync(values.out, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`${values.out} : version ${values.version}, signature vérifiée`);
