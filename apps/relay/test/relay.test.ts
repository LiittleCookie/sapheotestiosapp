import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { beforeEach, test } from "node:test";
import relay, { type Env } from "../src/index.ts";
import { challenge, holder, isFresh, permit } from "../src/permit.ts";

const SECRET = "un secret d'essai, assez long pour servir";
const BUNDLE = "app.test";
const HOST = "https://push.example";
/** Écrits par l'agent : `cargo test -p merja-agent --lib push` échoue si les siens en diffèrent. */
const messages: { type: string; body: Record<string, unknown> }[] = JSON.parse(readFileSync(new URL("fixtures/messages.json", import.meta.url), "utf8"));

const pair = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign", "verify"]);
const pem = Buffer.from(await crypto.subtle.exportKey("pkcs8", pair.privateKey)).toString("base64");
const allowed = await permit(SECRET, new Uint8Array(32).fill(7));

let sent: { url: string; headers: Headers; body: string }[];
let answers: [number, string][];
let counts: Map<string, number>;

const limit = (most: number) => ({
  limit: async ({ key }: { key: string }) => {
    counts.set(key, (counts.get(key) ?? 0) + 1);
    return { success: (counts.get(key) ?? 0) <= most };
  },
});
const env = (more: Partial<Env> = {}): Env => ({
  APNS_KEY: `-----BEGIN PRIVATE KEY-----\n${pem}\n-----END PRIVATE KEY-----\n`,
  APNS_KEY_ID: "ABC123DEFG",
  APNS_TEAM_ID: "DEF123GHIJ",
  BUNDLE,
  PERMIT_SECRET: SECRET,
  SENDS: limit(100),
  ASKS: limit(3),
  ...more,
});

const shelf = new Map<string, Response>();
Object.assign(globalThis, {
  caches: {
    default: {
      match: async (at: string) => shelf.get(at)?.clone(),
      put: async (at: string, response: Response) => void shelf.set(at, response),
      delete: async (at: string) => shelf.delete(at),
    },
  },
  fetch: async (url: string, init: { headers: Record<string, string>; body: string }) => {
    sent.push({ url, headers: new Headers(init.headers), body: init.body });
    const [status, reason] = answers.shift() ?? [200, ""];
    return status === 200 ? new Response(null, { status }) : Response.json({ reason }, { status });
  },
});

beforeEach(() => {
  sent = [];
  answers = [];
  counts = new Map();
});

interface Post {
  path?: string;
  type?: string;
  body?: unknown;
  headers?: Record<string, string>;
}

function post({ path = "/3/device/abcd", type = "alert", body = messages[0]?.body, headers = {} }: Post = {}) {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  return new Request(HOST + path, {
    method: "POST",
    headers: {
      authorization: `bearer ${allowed}`,
      "apns-push-type": type,
      "apns-topic": type === "liveactivity" ? `${BUNDLE}.push-type.liveactivity` : BUNDLE,
      "apns-priority": "10",
      "apns-expiration": String(Math.floor(Date.now() / 1000) + 3600),
      "content-length": String(Buffer.byteLength(text)),
      ...headers,
    },
    body: text,
  });
}

const outcome = async (request: Request, on = env()): Promise<[number, string]> => {
  const response = await relay.fetch(request, on);
  return [response.status, ((await response.json().catch(() => ({}))) as { reason?: string }).reason ?? ""];
};

test("chaque message de l'agent passe, tel quel, signé par l'éditeur", async () => {
  assert.ok(messages.length >= 7);
  for (const { type, body } of messages) assert.deepEqual(await outcome(post({ type, body })), [200, ""], JSON.stringify(body));
  assert.deepEqual(sent.map(({ body }) => JSON.parse(body)), messages.map(({ body }) => body));
  const [first] = sent;
  assert.equal(first?.url, "https://api.push.apple.com/3/device/abcd");
  const [head, claims, signature] = first?.headers.get("authorization")?.replace("bearer ", "").split(".") ?? [];
  assert.deepEqual(JSON.parse(Buffer.from(head ?? "", "base64url").toString()), { alg: "ES256", kid: "ABC123DEFG" });
  assert.equal(JSON.parse(Buffer.from(claims ?? "", "base64url").toString()).iss, "DEF123GHIJ");
  const signed = await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, pair.publicKey, Buffer.from(signature ?? "", "base64url"), Buffer.from(`${head}.${claims}`));
  assert.ok(signed);
  // Un seul jeton d'éditeur pour tous : Apple refuse qu'on en change sans cesse.
  assert.equal(new Set(sent.map(({ headers }) => headers.get("authorization"))).size, 1);
  assert.ok(!sent.some(({ headers }) => headers.get("authorization")?.includes("permit")));
});

test("une app lancée par Xcode passe par le service d'essai d'Apple", async () => {
  await outcome(post({ path: "/sandbox/3/device/abcd" }));
  assert.equal(sent[0]?.url, "https://api.sandbox.push.apple.com/3/device/abcd");
});

test("sans permis valable, rien ne part", async () => {
  const forged = [
    "",
    "bearer ",
    `bearer ${allowed.slice(0, -2)}AA`,
    `bearer ${allowed.replace(/permit\.\w/, (start) => `permit.${start.endsWith("0") ? "1" : "0"}`)}`,
    `bearer ${await permit("un autre secret d'essai, assez long aussi", new Uint8Array(32))}`,
    // Une demande est signée avec le même secret : elle ne doit pas servir de permis.
    `bearer ${await challenge(SECRET, Date.now())}`,
  ];
  for (const authorization of forged) assert.deepEqual(await outcome(post({ headers: { authorization } })), [403, "BadPermit"], authorization);
  const id = await holder(SECRET, allowed);
  assert.deepEqual(await outcome(post(), env({ BLOCKED: `autre ${id}` })), [403, "BadPermit"]);
  assert.equal(sent.length, 0);
});

test("aucun texte lisible ne se glisse dans un message", async () => {
  const alert = messages.find(({ type }) => type === "alert")?.body as { aps: Record<string, unknown> };
  const activity = messages.find(({ type }) => type === "liveactivity")?.body as { aps: Record<string, unknown> };
  const bent: Post[] = [
    { body: { ...alert, aps: { ...alert.aps, alert: "Votre compte est bloqué" } } },
    { body: { ...alert, aps: { ...alert.aps, alert: { title: "Votre compte", body: "est bloqué" } } } },
    { body: { ...alert, aps: { ...alert.aps, alert: { "title-loc-key": "Votre compte", "loc-key": "push.ask.body" } } } },
    { body: { ...alert, aps: { ...alert.aps, badge: 12 } } },
    { body: { ...alert, url: "https://example.com" } },
    { body: { ...alert, sealed: "en clair, avec des espaces" } },
    { body: { ...alert, about: "Payer la facture !" } },
    { body: { aps: alert.aps } },
    { type: "background", body: alert },
    { type: "liveactivity", body: { aps: { ...activity.aps, "content-state": { link: "a", at: 1, sealed: "AAAA", note: "lisible" } } } },
    { type: "voip" },
    { type: "constructor" },
    { headers: { "apns-topic": "app.autre" } },
    { headers: { "apns-topic": `${BUNDLE}.voip` } },
    { headers: { "apns-priority": "1" } },
    { headers: { "apns-expiration": String(Math.floor(Date.now() / 1000) + 30 * 86_400) } },
    { headers: { "apns-collapse-id": "deux mots" } },
    { body: "pas du JSON" },
    { body: [] },
    { body: '{"__proto__":{"aps":1}}' },
  ];
  for (const request of bent) assert.deepEqual(await outcome(post(request)), [400, "BadShape"], JSON.stringify(request));
  assert.deepEqual(await outcome(post({ body: { ...alert, sealed: "A".repeat(4096) } })), [413, "PayloadTooLarge"]);
  assert.equal(sent.length, 0);
});

test("un appareil trop bavard est freiné, les autres non", async () => {
  const on = env({ SENDS: limit(2) });
  const other = await permit(SECRET, new Uint8Array(32).fill(8));
  const results = [];
  for (let index = 0; index < 3; index += 1) results.push((await outcome(post(), on))[0]);
  assert.deepEqual(results, [200, 200, 429]);
  assert.equal((await outcome(post({ headers: { authorization: `bearer ${other}` } }), on))[0], 200);
});

test("la réponse d'Apple revient au serveur, qui sait quoi en faire", async () => {
  answers = [[410, "Unregistered"]];
  assert.deepEqual(await outcome(post()), [410, "Unregistered"]);
  // Un jeton d'éditeur périmé se remplace sans que le serveur le sache.
  answers = [[403, "ExpiredProviderToken"]];
  assert.deepEqual(await outcome(post()), [200, ""]);
  const [, old, renewed] = sent.map(({ headers }) => headers.get("authorization"));
  assert.notEqual(old, renewed);
  answers = [[403, "ExpiredProviderToken"], [403, "ExpiredProviderToken"]];
  assert.deepEqual(await outcome(post()), [403, "ExpiredProviderToken"]);
});

test("une clé d'Apple remplacée sert aussitôt", async () => {
  await outcome(post());
  await outcome(post(), env({ APNS_KEY_ID: "NEUVE12345" }));
  const ids = sent.map(({ headers }) => JSON.parse(Buffer.from(headers.get("authorization")?.split(/[ .]/)[1] ?? "", "base64url").toString()).kid);
  assert.deepEqual(ids, ["ABC123DEFG", "NEUVE12345"]);
});

test("une demande vaut cinq minutes, pour ce relais seulement", async () => {
  const now = 1_800_000_000_000;
  const asked = await challenge(SECRET, now);
  assert.equal(await isFresh(SECRET, asked, now + 299_000), true);
  assert.equal(await isFresh(SECRET, asked, now + 301_000), false);
  assert.equal(await isFresh(SECRET, asked, now - 1), false);
  assert.equal(await isFresh(SECRET, asked.replace("18", "19"), now + 100_000_000_000), false);
  assert.equal(await isFresh("un autre secret d'essai, assez long aussi", asked, now), false);
  assert.equal(await isFresh(SECRET, allowed, now), false);
  await assert.rejects(challenge("", now));
});

test("un permis se demande avec une attestation, et pas sans cesse", async () => {
  const on = env();
  const asked = (await (await relay.fetch(new Request(`${HOST}/v1/challenge`), on)).json()) as { challenge: string };
  const claim = (body: object | string) => {
    const text = typeof body === "string" ? body : JSON.stringify(body);
    return new Request(`${HOST}/v1/permit`, { method: "POST", headers: { "content-length": String(text.length) }, body: text });
  };
  const real = JSON.parse(readFileSync(new URL("fixtures/apple-sample.json", import.meta.url), "utf8"));
  // Vraie attestation, mais d'une autre app et pour une autre demande.
  assert.deepEqual(await outcome(claim({ key: real.key, attestation: real.attestation, challenge: asked.challenge }), on), [403, "NotAttested"]);
  assert.deepEqual(await outcome(claim({ key: real.key, attestation: real.attestation, challenge: "challenge.1.x" }), on), [403, "BadChallenge"]);
  assert.deepEqual(await outcome(claim("{"), on), [429, "TooManyRequests"]);
  assert.deepEqual(await outcome(claim("{"), env({ ASKS: limit(100) })), [400, "BadRequest"]);
});

test("le reste n'existe pas, le jeton de l'éditeur non plus", async () => {
  for (const path of ["/", "/provider-token", "/3/device/", "/3/device/../../v1", "/3/device/abcd"]) {
    assert.deepEqual(await outcome(new Request(HOST + path)), [404, "NotFound"], path);
  }
});
