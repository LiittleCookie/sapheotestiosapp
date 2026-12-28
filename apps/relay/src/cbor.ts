// CBOR, réduit à l'enveloppe d'une attestation : entiers, octets, textes, listes et dictionnaires de taille connue.
import type { Bytes } from "./bytes.ts";

export type Cbor = number | string | Bytes | Cbor[] | Map<Cbor, Cbor>;

const DEPTH = 8;

export function decode(data: Bytes): Cbor {
  let at = 0;
  const take = (size: number): Bytes => {
    if (!(at + size <= data.length)) throw new Error("cbor: truncated");
    at += size;
    return data.subarray(at - size, at);
  };
  const number = (low: number): number => {
    if (low < 24) return low;
    if (low > 26) throw new Error("cbor: length");
    return take(2 ** (low - 24)).reduce((sum, byte) => sum * 256 + byte, 0);
  };
  const value = (depth: number): Cbor => {
    if (depth > DEPTH) throw new Error("cbor: depth");
    const head = take(1)[0] ?? 0;
    const size = number(head & 0x1f);
    switch (head >> 5) {
      case 0:
        return size;
      case 2:
        return take(size);
      case 3:
        return new TextDecoder("utf-8", { fatal: true }).decode(take(size));
      case 4: {
        const list: Cbor[] = [];
        for (let index = 0; index < size; index += 1) list.push(value(depth + 1));
        return list;
      }
      case 5: {
        const map = new Map<Cbor, Cbor>();
        for (let index = 0; index < size; index += 1) map.set(value(depth + 1), value(depth + 1));
        return map;
      }
      default:
        throw new Error("cbor: type");
    }
  };
  const result = value(0);
  if (at !== data.length) throw new Error("cbor: trailing bytes");
  return result;
}
