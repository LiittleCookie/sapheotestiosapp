// Lit et vérifie une signature de `tauri signer sign`, comme le feront l'app et l'agent.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readFileSync } from "node:fs";

// Tauri emballe en base64 les fichiers texte de minisign : un commentaire, puis la donnée utile.
const lines = (text) => Buffer.from(text, "base64").toString("utf8").split("\n");

/** Rend la signature de `archive`, lue dans le `.sig` voisin, ou lève une erreur qui dit ce qui ne va pas. */
export function checked(archive, pubkey, version) {
  const signature = readFileSync(`${archive}.sig`, "utf8").trim();
  const [, encoded, comment, sealed] = lines(signature);
  const key = Buffer.from(lines(pubkey)[1] ?? "", "base64");
  const detail = Buffer.from(encoded ?? "", "base64");
  if (key.length !== 42 || detail.length !== 74) throw new Error("Clé publique ou signature illisible.");
  if (!key.subarray(2, 10).equals(detail.subarray(2, 10))) {
    throw new Error("L'archive est signée par une autre clé que celle inscrite dans l'app.");
  }
  const ed25519 = createPublicKey({
    key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]),
    format: "der",
    type: "spki",
  });
  const content = readFileSync(archive);
  const hashed = detail.subarray(0, 2).toString() === "ED";
  const message = hashed ? createHash("blake2b512").update(content).digest() : content;
  const trusted = Buffer.from((comment ?? "").replace(/^trusted comment: /, ""));
  const whole = Buffer.concat([detail.subarray(10), trusted]);
  const valid =
    verify(null, message, ed25519, detail.subarray(10)) &&
    verify(null, whole, ed25519, Buffer.from(sealed ?? "", "base64"));
  if (!valid) throw new Error("Signature invalide : l'archive a changé depuis sa signature.");
  const said = `${trusted}`.split("\t");
  if (!said.includes(`version:${version}`)) {
    throw new Error(`L'archive n'a pas été signée pour la version ${version}. L'app la refuserait.`);
  }
  return { signature, file: said.find((part) => part.startsWith("file:"))?.slice(5) };
}
