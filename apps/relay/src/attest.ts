// App Attest : la preuve, signée par Apple, que la demande vient de l'app sur un vrai appareil.
// Étapes de « Attestation Object Validation Guide », dans l'ordre.
import { type Bytes, fromBase64, join, same, sha256, utf8 } from "./bytes.ts";
import { type Cbor, decode } from "./cbor.ts";
import { certificate, nonce, point, signedBy } from "./der.ts";

/** Clé publique de « Apple App Attestation Root CA », certificat 1CB9823B…42C932, valable jusqu'en 2045. */
const APPLE = fromBase64(
  "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAERTHhmLW07ATaFQIEVwTtT4dyctdhNbJhFs/Ii2FdCgAHGbpphY3+d8qjuDngIN3WVhQUBHAoMeQ/cLiP1sOUtgjqK9auYen1mMEvRq9Sk3Jm5X8U62H+xTD3FE9TgS41",
);
const PLACES = ["appattest\0\0\0\0\0\0\0", "appattestdevelop"].map(utf8);

export interface Claim {
  /** Équipe et identifiant de l'app : `ABCDE12345.fr.exemple.app`. */
  app: string;
  /** Empreinte de la clé créée par l'appareil. */
  key: Bytes;
  attestation: Bytes;
  /** Ce que l'app a fait signer : l'empreinte de la demande reçue du relais. */
  client: Bytes;
}

const field = (map: Cbor | undefined, name: string): Cbor | undefined => (map instanceof Map ? map.get(name) : undefined);

/** Vrai si Apple atteste cette clé, pour cette app et cette demande. Toute forme inattendue est un refus. */
export async function attested(claim: Claim, now: number): Promise<boolean> {
  try {
    return await check(claim, now);
  } catch {
    return false;
  }
}

async function check({ app, key, attestation, client }: Claim, now: number): Promise<boolean> {
  const envelope = decode(attestation);
  const chain = field(field(envelope, "attStmt"), "x5c");
  const proof = field(envelope, "authData");
  if (field(envelope, "fmt") !== "apple-appattest" || !Array.isArray(chain) || chain.length !== 2) return false;
  const [first, second] = chain;
  if (!(first instanceof Uint8Array) || !(second instanceof Uint8Array) || !(proof instanceof Uint8Array)) return false;

  const leaf = certificate(first);
  const middle = certificate(second);
  if ([leaf, middle].some(({ from, until }) => now < from || now > until)) return false;
  if (!(await signedBy(middle, APPLE)) || !(await signedBy(leaf, middle.spki))) return false;

  if (!same(nonce(leaf), await sha256(join(proof, client)))) return false;
  if (!same(await sha256(point(leaf.spki)), key)) return false;

  // rpIdHash (32), drapeaux (1), compteur (4), aaguid (16), taille (2), identifiant.
  const counter = proof.subarray(33, 37);
  const size = (proof[53] ?? 0) * 256 + (proof[54] ?? 0);
  return (
    same(proof.subarray(0, 32), await sha256(utf8(app))) &&
    counter.length === 4 &&
    counter.every((byte) => byte === 0) &&
    PLACES.some((place) => same(proof.subarray(37, 53), place)) &&
    same(proof.subarray(55, 55 + size), key)
  );
}
