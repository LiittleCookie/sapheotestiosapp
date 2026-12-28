import { describe, expect, test } from "vitest";
import type { Schemas } from "@/lib/api";
import { sentence } from "./Waits";

const now = new Date(2026, 11, 28, 16, 0).getTime();
const wait = (event: string, target: string, day = 28) =>
  ({
    id: "w",
    event,
    target,
    created_at_ms: now,
    until_ms: new Date(2026, 11, day, 17, 40).getTime(),
    note: null,
  }) as Schemas["Wait"];
const said = (event: string, target: string, day?: number) =>
  sentence(wait(event, target, day), now).join("");

describe("attentes", () => {
  test("une phrase par événement", () => {
    expect(said("checks", "12")).toBe("Attend la fin des contrôles de la PR 12, jusqu’à 17:40");
    expect(said("port", "3000")).toBe("Attend que le port 3000 réponde, jusqu’à 17:40");
    expect(said("session", "Relecture")).toBe("Attend que « Relecture » ait fini, jusqu’à 17:40");
    expect(said("command", "npm test")).toBe("Attend la fin de « npm test », jusqu’à 17:40");
  });

  test("une échéance de demain le dit, un événement inconnu reste lisible", () => {
    expect(said("port", "3000", 29)).toBe(
      "Attend que le port 3000 réponde, jusqu’à demain à 17:40",
    );
    expect(said("deploy", "prod")).toBe("Attend un signal, jusqu’à 17:40");
  });
});
