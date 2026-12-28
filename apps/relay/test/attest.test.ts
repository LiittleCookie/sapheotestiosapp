import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { type Claim, attested } from "../src/attest.ts";
import { fromBase64, utf8 } from "../src/bytes.ts";

/** L'attestation publiée par Apple dans son guide : vraie signature, vraie racine, app imaginaire. */
const sample = JSON.parse(readFileSync(new URL("fixtures/apple-sample.json", import.meta.url), "utf8"));
const at = Date.parse(sample.at);
const claim = (): Claim => ({
  app: sample.app,
  key: fromBase64(sample.key),
  attestation: fromBase64(sample.attestation),
  client: utf8(sample.client),
});

test("l'attestation d'Apple est reconnue", async () => {
  assert.equal(await attested(claim(), at), true);
});

test("elle ne vaut ni pour une autre app, ni pour une autre demande, ni pour une autre clé", async () => {
  assert.equal(await attested({ ...claim(), app: "1234567890.com.example.other" }, at), false);
  assert.equal(await attested({ ...claim(), client: utf8("another_challenge") }, at), false);
  const key = fromBase64(sample.key);
  key[0] = (key[0] ?? 0) ^ 1;
  assert.equal(await attested({ ...claim(), key }, at), false);
});

test("elle ne vaut plus une fois son certificat périmé, ni avant", async () => {
  assert.equal(await attested(claim(), at + 30 * 86_400_000), false);
  assert.equal(await attested(claim(), at - 30 * 86_400_000), false);
});

test("un octet changé, n'importe où dans la partie signée, la rend fausse", async () => {
  const { attestation } = claim();
  const text = new TextDecoder("latin1").decode(attestation);
  // Le reçu, destiné à Apple seul, n'entre pas dans la vérification.
  const [from, until] = [text.indexOf("receipt"), text.indexOf("authData")];
  const spots = Array.from({ length: 400 }, (_, index) => Math.floor((index * attestation.length) / 400)).filter((spot) => spot < from || spot > until);
  assert.ok(spots.length > 100, `${spots.length} endroits essayés`);
  for (const spot of spots) {
    const bent = attestation.slice();
    bent[spot] = (bent[spot] ?? 0) ^ 0x01;
    assert.equal(await attested({ ...claim(), attestation: bent }, at), false, `octet ${spot}`);
  }
});

test("une chaîne qui ne remonte pas à Apple est refusée", async () => {
  const { attestation } = claim();
  // L'intermédiaire à la place de la feuille, et l'inverse : deux vrais certificats, dans le mauvais rôle.
  const heads = [...attestation.keys()].filter((index) => attestation[index] === 0x59 && attestation[index + 3] === 0x30 && attestation[index + 4] === 0x82);
  const [one, two] = heads as [number, number];
  const size = (head: number) => 3 + (attestation[head + 1] ?? 0) * 256 + (attestation[head + 2] ?? 0);
  const swapped = new Uint8Array([
    ...attestation.subarray(0, one),
    ...attestation.subarray(two, two + size(two)),
    ...attestation.subarray(one, one + size(one)),
    ...attestation.subarray(two + size(two)),
  ]);
  assert.equal(swapped.length, attestation.length);
  assert.equal(await attested({ ...claim(), attestation: swapped }, at), false);
});

test("des octets quelconques sont un refus, pas une panne", async () => {
  for (const size of [0, 1, 2, 60, 5000]) {
    assert.equal(await attested({ ...claim(), attestation: crypto.getRandomValues(new Uint8Array(size)) }, at), false);
  }
  assert.equal(await attested({ ...claim(), attestation: claim().attestation.subarray(0, 3000) }, at), false);
  // Des listes emboîtées sans fin.
  assert.equal(await attested({ ...claim(), attestation: new Uint8Array(9000).fill(0x81) }, at), false);
});
