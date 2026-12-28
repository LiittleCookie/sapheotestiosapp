// Lecture de certificats X.509, réduite à ce que porte une attestation d'Apple. Tout écart lève une erreur.
import { type Bytes, same } from "./bytes.ts";

export interface Node {
  tag: number;
  body: Bytes;
  /** L'élément entier, en-tête compris : c'est lui qui est signé. */
  whole: Bytes;
}

export function read(data: Bytes, at = 0): Node {
  const tag = data[at];
  const first = data[at + 1];
  if (tag === undefined || first === undefined) throw new Error("der: truncated");
  let size = first;
  let start = at + 2;
  if (first >= 0x80) {
    const count = first & 0x7f;
    if (count === 0 || count > 3) throw new Error("der: length");
    size = 0;
    for (let index = 0; index < count; index += 1) size = size * 256 + (data[start + index] ?? Number.NaN);
    start += count;
  }
  const end = start + size;
  if (!(end <= data.length)) throw new Error("der: truncated");
  return { tag, body: data.subarray(start, end), whole: data.subarray(at, end) };
}

export function children(node: Node): Node[] {
  const found: Node[] = [];
  for (let at = 0; at < node.body.length; ) {
    const child = read(node.body, at);
    found.push(child);
    at += child.whole.length;
  }
  return found;
}

function pick(nodes: Node[], index: number, tag: number): Node {
  const node = nodes[index];
  if (node?.tag !== tag) throw new Error("der: shape");
  return node;
}

const SEQUENCE = 0x30;
const INTEGER = 0x02;
const BITS = 0x03;
const OCTETS = 0x04;
const OID = 0x06;

const oid = (...bytes: number[]): Bytes => Uint8Array.from(bytes);
const CURVES = [
  { name: "P-256", size: 32, oid: oid(0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07) },
  { name: "P-384", size: 48, oid: oid(0x2b, 0x81, 0x04, 0x00, 0x22) },
];
const HASHES = [
  { name: "SHA-256", oid: oid(0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02) },
  { name: "SHA-384", oid: oid(0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x03) },
];
/** 1.2.840.113635.100.8.2 : l'empreinte de la demande. */
const NONCE = oid(0x2a, 0x86, 0x48, 0x86, 0xf7, 0x63, 0x64, 0x08, 0x02);

export interface Certificate {
  signed: Bytes;
  hash: string;
  signature: Node;
  /** Clé publique, prête à importer. */
  spki: Bytes;
  from: number;
  until: number;
  extensions: Node[];
}

function time(node: Node): number {
  const text = String.fromCharCode(...node.body);
  // UTCTime a deux chiffres d'année, GeneralizedTime quatre.
  const full = node.tag === 0x17 ? `${Number(text.slice(0, 2)) < 50 ? "20" : "19"}${text}` : text;
  const parts = /^(\d{4})(\d\d)(\d\d)(\d\d)(\d\d)(\d\d)Z$/.exec(full);
  if (!parts) throw new Error("der: time");
  const [year, month, day, hour, minute, second] = parts.slice(1).map(Number) as [number, number, number, number, number, number];
  return Date.UTC(year, month - 1, day, hour, minute, second);
}

export function certificate(data: Bytes): Certificate {
  const top = read(data);
  if (top.tag !== SEQUENCE || top.whole.length !== data.length) throw new Error("der: certificate");
  const parts = children(top);
  const body = pick(parts, 0, SEQUENCE);
  const algorithm = pick(children(pick(parts, 1, SEQUENCE)), 0, OID);
  const hash = HASHES.find((known) => same(known.oid, algorithm.body));
  if (!hash) throw new Error("der: algorithm");
  const fields = children(body);
  // [0] version, numéro, algorithme, émetteur, validité, sujet, clé publique, puis [3] extensions.
  pick(fields, 0, 0xa0);
  const [from, until] = children(pick(fields, 4, SEQUENCE));
  if (!from || !until) throw new Error("der: validity");
  const extensions = fields.find((field) => field.tag === 0xa3);
  return {
    signed: body.whole,
    hash: hash.name,
    signature: pick(parts, 2, BITS),
    spki: pick(fields, 6, SEQUENCE).whole,
    from: time(from),
    until: time(until),
    extensions: extensions ? children(read(extensions.body)) : [],
  };
}

function curve(spki: Bytes) {
  const named = pick(children(pick(children(read(spki)), 0, SEQUENCE)), 1, OID);
  const known = CURVES.find((one) => same(one.oid, named.body));
  if (!known) throw new Error("der: curve");
  return known;
}

/** Le point de la clé publique, tel qu'Apple en prend l'empreinte. */
export const point = (spki: Bytes): Bytes => pick(children(read(spki)), 1, BITS).body.subarray(1);

/** WebCrypto attend r et s à taille fixe, un certificat les porte en entiers DER. */
function rawSignature(node: Node, size: number): Bytes {
  const parts = children(read(node.body.subarray(1)));
  const raw = new Uint8Array(size * 2);
  for (const index of [0, 1]) {
    let number = pick(parts, index, INTEGER).body;
    while (number.length > size && number[0] === 0) number = number.subarray(1);
    if (number.length > size) throw new Error("der: signature");
    raw.set(number, size * (index + 1) - number.length);
  }
  return raw;
}

export async function signedBy(child: Certificate, spki: Bytes): Promise<boolean> {
  const { name, size } = curve(spki);
  const key = await crypto.subtle.importKey("spki", spki, { name: "ECDSA", namedCurve: name }, false, ["verify"]);
  return crypto.subtle.verify({ name: "ECDSA", hash: child.hash }, key, rawSignature(child.signature, size), child.signed);
}

export function nonce(leaf: Certificate): Bytes {
  for (const extension of leaf.extensions) {
    const parts = children(extension);
    if (!same(pick(parts, 0, OID).body, NONCE)) continue;
    // SEQUENCE { [1] { OCTET STRING } }, emballé dans la valeur de l'extension.
    const value = parts.at(-1);
    if (value?.tag !== OCTETS) break;
    return pick(children(pick(children(read(value.body)), 0, 0xa1)), 0, OCTETS).body;
  }
  throw new Error("der: no nonce");
}
