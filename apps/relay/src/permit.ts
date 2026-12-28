// Permis et demandes se vérifient par leur signature : le relais n'a ni base de données, ni liste d'appareils.
import { type Bytes, sha256, toBase64Url, toHex, utf8 } from "./bytes.ts";

/** Le temps, pour l'iPhone, de faire attester sa clé par Apple. */
const CHALLENGE_MS = 5 * 60_000;

async function key(secret: string): Promise<CryptoKey> {
  // Un secret absent signerait des permis que n'importe qui saurait refaire.
  if (secret.length < 32) throw new Error("PERMIT_SECRET is missing");
  return crypto.subtle.importKey("raw", utf8(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);
}

async function stamp(secret: string, text: string): Promise<string> {
  return `${text}.${toBase64Url(new Uint8Array(await crypto.subtle.sign("HMAC", await key(secret), utf8(text))))}`;
}

/** Le texte signé, ou `null`. La comparaison des signatures est celle de WebCrypto, à temps constant. */
async function open(secret: string, stamped: string): Promise<string | null> {
  const [, text, mark] = /^([\w.]{1,64})\.([\w-]{43})$/.exec(stamped) ?? [];
  if (text === undefined || mark === undefined) return null;
  const signature = Uint8Array.from(atob(mark.replaceAll("-", "+").replaceAll("_", "/")), (letter) => letter.charCodeAt(0));
  return (await crypto.subtle.verify("HMAC", await key(secret), signature, utf8(text))) ? text : null;
}

export const challenge = (secret: string, now: number): Promise<string> => stamp(secret, `challenge.${now}`);

export async function isFresh(secret: string, given: string, now: number): Promise<boolean> {
  const at = Number(/^challenge\.(\d+)$/.exec((await open(secret, given)) ?? "")?.[1] ?? Number.NaN);
  return now >= at && now - at <= CHALLENGE_MS;
}

/** Le même appareil garde le même numéro : c'est lui qu'on limite, ou qu'on bloque. */
export async function permit(secret: string, device: Bytes): Promise<string> {
  return stamp(secret, `permit.${toHex((await sha256(device)).subarray(0, 16))}`);
}

export async function holder(secret: string, given: string): Promise<string | null> {
  return /^permit\.([0-9a-f]{32})$/.exec((await open(secret, given)) ?? "")?.[1] ?? null;
}
