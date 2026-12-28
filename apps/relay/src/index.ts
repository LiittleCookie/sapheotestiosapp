// Relais des notifications de Merja. Le serveur d'un utilisateur écrit et chiffre son message ; Apple n'en veut
// que signé par l'éditeur de l'app. Ce relais signe et transmet. Il ne garde rien et ne journalise rien.
//
//   GET  /v1/challenge                une demande à faire attester, valable cinq minutes
//   POST /v1/permit                   une attestation d'Apple contre un permis
//   POST [/sandbox]/3/device/<jeton>  la requête d'Apple, avec le permis à la place du jeton de l'éditeur
import { type Keys, dropToken, providerToken } from "./apple.ts";
import { attested } from "./attest.ts";
import { fromBase64, sha256, utf8 } from "./bytes.ts";
import { challenge, holder, isFresh, permit } from "./permit.ts";
import { checked } from "./shape.ts";

interface Limit {
  limit(options: { key: string }): Promise<{ success: boolean }>;
}

export interface Env extends Keys {
  BUNDLE: string;
  PERMIT_SECRET: string;
  /** Numéros de permis refusés, séparés par des espaces. */
  BLOCKED?: string;
  SENDS: Limit;
  ASKS: Limit;
}

/** Limite d'Apple pour une notification et pour une activité. */
const MESSAGE_LIMIT = 4096;
const ATTESTATION_LIMIT = 16_384;
const APPLE_MS = 15_000;

const refuse = (status: number, reason: string): Response => Response.json({ reason }, { status });

/** Le corps, s'il annonce une taille permise. */
async function text(request: Request, limit: number): Promise<string | null> {
  const size = Number(request.headers.get("content-length") ?? Number.NaN);
  if (!(size <= limit)) return null;
  const body = await request.text();
  return body.length <= limit ? body : null;
}

async function grant(request: Request, env: Env, now: number): Promise<Response> {
  const body = await text(request, ATTESTATION_LIMIT);
  if (body === null) return refuse(413, "PayloadTooLarge");
  let asked: Record<"key" | "attestation" | "challenge", unknown>;
  try {
    asked = JSON.parse(body);
    if (typeof asked.key !== "string" || typeof asked.attestation !== "string" || typeof asked.challenge !== "string") throw new Error("shape");
    if (!(await isFresh(env.PERMIT_SECRET, asked.challenge, now))) return refuse(403, "BadChallenge");
    const key = fromBase64(asked.key);
    const claim = {
      app: `${env.APNS_TEAM_ID}.${env.BUNDLE}`,
      key,
      attestation: fromBase64(asked.attestation),
      client: await sha256(utf8(asked.challenge)),
    };
    if (!(await attested(claim, now))) return refuse(403, "NotAttested");
    return Response.json({ permit: await permit(env.PERMIT_SECRET, key) });
  } catch {
    return refuse(400, "BadRequest");
  }
}

async function send(request: Request, env: Env, sandbox: boolean, device: string, now: number): Promise<Response> {
  const given = /^bearer (.+)$/i.exec(request.headers.get("authorization") ?? "")?.[1] ?? "";
  const id = await holder(env.PERMIT_SECRET, given);
  if (id === null || env.BLOCKED?.split(" ").includes(id)) return refuse(403, "BadPermit");
  if (!(await env.SENDS.limit({ key: id })).success) return refuse(429, "TooManyRequests");
  const body = await text(request, MESSAGE_LIMIT);
  if (body === null) return refuse(413, "PayloadTooLarge");
  const headers = checked(request.headers, body, env.BUNDLE, now);
  if (!headers) return refuse(400, "BadShape");

  const shelf = { cache: (caches as unknown as { default: Cache }).default, at: new URL("/provider-token", request.url).href };
  const attempt = async (): Promise<Response> => {
    const token = await providerToken(env, shelf, now);
    const answer = await fetch(`https://api.${sandbox ? "sandbox." : ""}push.apple.com/3/device/${device}`, {
      method: "POST",
      headers: { ...headers, authorization: `bearer ${token}` },
      body,
      signal: AbortSignal.timeout(APPLE_MS),
    });
    if (answer.ok) return new Response(null, { status: 200 });
    const said = (await answer.json().catch(() => null)) as { reason?: unknown } | null;
    return refuse(answer.status, typeof said?.reason === "string" ? said.reason : String(answer.status));
  };
  try {
    const answer = await attempt();
    if (answer.status !== 403) return answer;
    const { reason } = (await answer.clone().json()) as { reason: string };
    if (reason !== "ExpiredProviderToken") return answer;
    await dropToken(shelf);
    return await attempt();
  } catch {
    return refuse(502, "AppleUnreachable");
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(request.url);
    const now = Date.now();
    const [, sandbox, device] = /^(\/sandbox)?\/3\/device\/([0-9a-f]{2,512})$/i.exec(pathname) ?? [];
    if (request.method === "POST" && device !== undefined) return send(request, env, sandbox !== undefined, device, now);

    const asks = request.method === "GET" && pathname === "/v1/challenge";
    const claims = request.method === "POST" && pathname === "/v1/permit";
    if (!asks && !claims) return refuse(404, "NotFound");
    const from = request.headers.get("cf-connecting-ip") ?? "";
    if (!(await env.ASKS.limit({ key: from })).success) return refuse(429, "TooManyRequests");
    return asks ? Response.json({ challenge: await challenge(env.PERMIT_SECRET, now) }) : grant(request, env, now);
  },
};
