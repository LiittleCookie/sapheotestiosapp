// Ce que le relais accepte de signer : les messages que l'agent sait écrire, et rien d'autre. Aucun texte lisible
// ne passe, seulement des clés que l'app traduit et des contenus chiffrés. Un ajout dans l'agent
// (crates/merja-agent/src/push/mod.rs) se publie donc ici d'abord.
type Check = (value: unknown) => boolean;

const matches =
  (pattern: RegExp): Check =>
  (value) =>
    typeof value === "string" && pattern.test(value);
const is =
  (expected: unknown): Check =>
  (value) =>
    value === expected;
const whole: Check = (value) => Number.isSafeInteger(value) && (value as number) >= 0;

/** Un objet dont chaque champ est connu et conforme. Les champs suivis de « ! » sont obligatoires. */
function only(fields: Record<string, Check>): Check {
  const known = new Map(Object.entries(fields).map(([name, check]) => [name.replace("!", ""), check]));
  const needed = Object.keys(fields).filter((name) => name.endsWith("!")).map((name) => name.slice(0, -1));
  return (value) =>
    typeof value === "object" &&
    value !== null &&
    !Array.isArray(value) &&
    needed.every((name) => Object.hasOwn(value, name)) &&
    Object.entries(value).every(([name, inner]) => known.get(name)?.(inner) === true);
}

const link = matches(/^[\w-]{1,64}$/);
const sealed = matches(/^[A-Za-z0-9+/]*={0,2}$/);
const sound = matches(/^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}$/);
const title = matches(/^push\.(ask|done|limit|working|test)\.title$/);
const body = matches(/^push\.(ask|done|limit|working|test)\.body$/);
const settled: Check = (value) => Array.isArray(value) && value.length <= 64 && value.every(matches(/^[\x21-\x7e]{1,200}$/));

const SHAPES: Record<string, Check> = {
  alert: only({
    "aps!": only({
      "alert!": only({ "title-loc-key!": title, "loc-key!": body }),
      sound,
      "mutable-content": is(1),
      "thread-id": link,
      "interruption-level": is("time-sensitive"),
    }),
    "link!": link,
    note: matches(/^(ask|done|limit|working)$/),
    sealed,
    about: sealed,
  }),
  background: only({
    "aps!": only({ "content-available!": is(1) }),
    "link!": link,
    note: matches(/^(ask|done|limit|working)$/),
    sealed,
    about: sealed,
    silent: is(true),
    settled,
  }),
  liveactivity: only({
    "aps!": only({
      "timestamp!": whole,
      "event!": matches(/^(start|update|end)$/),
      "content-state!": only({ "link!": link, "at!": whole, "sealed!": sealed }),
      "attributes-type": is("AgentsAttributes"),
      attributes: only({ "link!": link }),
      "input-push-token": is(1),
      "stale-date": whole,
      "dismissal-date": whole,
      alert: only({ "title!": only({ "loc-key!": title }), "body!": only({ "loc-key!": body }), sound }),
    }),
  }),
};

const DAY = 86_400;

/** Les en-têtes à transmettre à Apple, ou `null` si la demande n'a pas la forme attendue. */
export function checked(headers: Headers, text: string, bundle: string, now: number): Record<string, string> | null {
  const kind = headers.get("apns-push-type") ?? "";
  const shape = Object.hasOwn(SHAPES, kind) ? SHAPES[kind] : undefined;
  const topic = kind === "liveactivity" ? `${bundle}.push-type.liveactivity` : bundle;
  const priority = headers.get("apns-priority") ?? "";
  const expiration = headers.get("apns-expiration") ?? "";
  const collapse = headers.get("apns-collapse-id");
  if (!shape || headers.get("apns-topic") !== topic || !/^(5|10)$/.test(priority)) return null;
  if (!/^\d{1,12}$/.test(expiration) || Number(expiration) > now / 1000 + DAY) return null;
  if (collapse !== null && !/^[\w-]{1,64}$/.test(collapse)) return null;
  try {
    if (!shape(JSON.parse(text))) return null;
  } catch {
    return null;
  }
  return {
    "apns-push-type": kind,
    "apns-topic": topic,
    "apns-priority": priority,
    "apns-expiration": expiration,
    ...(collapse !== null && { "apns-collapse-id": collapse }),
  };
}
