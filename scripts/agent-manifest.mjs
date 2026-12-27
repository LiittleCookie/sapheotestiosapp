#!/usr/bin/env node
// Prépare agent.json, que l'agent d'un serveur lit pour se mettre à jour sans l'app Mac.
//
//   node scripts/agent-manifest.mjs --folder dossier --version 0.7.0 --url https://exemple.org/v0.7.0
//
// Le dossier contient merja-agent-x86_64, merja-agent-aarch64 et leurs .sig. La clé publique vient de
// MERJA_UPDATE_PUBKEY, celle inscrite dans l'agent. Une signature qu'il refuserait arrête la publication.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { checked } from "./minisign.mjs";

const { values } = parseArgs({
  options: { folder: { type: "string" }, version: { type: "string" }, url: { type: "string" } },
});
try {
  const pubkey = process.env.MERJA_UPDATE_PUBKEY?.trim();
  if (!pubkey) throw new Error("MERJA_UPDATE_PUBKEY est vide.");
  if (!values.folder || !values.version || !values.url) throw new Error("Il manque --folder, --version ou --url.");
  if (!values.url.startsWith("https://")) throw new Error("L'agent n'accepte que des adresses https.");
  const builds = {};
  for (const arch of ["x86_64", "aarch64"]) {
    const name = `merja-agent-${arch}`;
    const { signature, file } = checked(join(values.folder, name), pubkey, values.version);
    if (file !== name) throw new Error(`${name} a été signé sous le nom ${file}. L'agent le refuserait.`);
    builds[arch] = { url: `${values.url.replace(/\/$/, "")}/${name}`, signature };
  }
  writeFileSync(join(values.folder, "agent.json"), `${JSON.stringify({ version: values.version, builds }, null, 2)}\n`);
  console.log(`agent.json : version ${values.version}, deux agents signés`);
} catch (error) {
  console.error(error.message);
  process.exit(1);
}
