// Le jeton qu'Apple demande à l'éditeur de l'app, signé avec sa clé.
import { fromBase64, toBase64Url, utf8 } from "./bytes.ts";

export interface Keys {
  APNS_KEY: string;
  APNS_KEY_ID: string;
  APNS_TEAM_ID: string;
}

/** Apple refuse un jeton de plus d'une heure, et qu'on en change plus d'une fois par vingt minutes. */
const KEPT_MS = 45 * 60_000;
interface Token {
  text: string;
  /** Identifiant de la clé qui l'a signé : une clé remplacée ne doit plus servir. */
  by: string;
  made: number;
}

/** Où ranger le jeton : `at` est une adresse du relais, qui y répond 404. Seul ce code la lit. */
export interface Shelf {
  cache: Cache;
  at: string;
}

let held: Token | null = null;

const isGood = (token: Token | null, keys: Keys, now: number): token is Token =>
  token !== null && token.by === keys.APNS_KEY_ID && now >= token.made && now - token.made < KEPT_MS;

async function sign(keys: Keys, now: number): Promise<Token> {
  const pem = fromBase64(keys.APNS_KEY.replace(/-----[^-]+-----|\s/g, ""));
  const key = await crypto.subtle.importKey("pkcs8", pem, { name: "ECDSA", namedCurve: "P-256" }, false, ["sign"]);
  const part = (value: object) => toBase64Url(utf8(JSON.stringify(value)));
  const text = `${part({ alg: "ES256", kid: keys.APNS_KEY_ID })}.${part({ iss: keys.APNS_TEAM_ID, iat: Math.floor(now / 1000) })}`;
  const signature = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, utf8(text));
  return { text: `${text}.${toBase64Url(new Uint8Array(signature))}`, by: keys.APNS_KEY_ID, made: now };
}

/** Partagé entre les copies du relais d'un même centre, qui se partagent aussi leurs liaisons avec Apple. */
export async function providerToken(keys: Keys, { cache, at }: Shelf, now: number): Promise<string> {
  if (isGood(held, keys, now)) return held.text;
  const stored = await cache.match(at);
  const found = stored ? ((await stored.json()) as Token) : null;
  if (isGood(found, keys, now)) {
    held = found;
    return found.text;
  }
  const token = await sign(keys, now);
  held = token;
  // Sans ce partage, chaque copie signe le sien : l'envoi en cours, lui, peut partir.
  await cache.put(at, Response.json(token, { headers: { "cache-control": `max-age=${KEPT_MS / 1000}` } })).catch(() => undefined);
  return token.text;
}

/** Apple n'en veut plus : le suivant sera neuf. */
export async function dropToken({ cache, at }: Shelf): Promise<void> {
  held = null;
  await cache.delete(at);
}
