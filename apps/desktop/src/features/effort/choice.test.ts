import { describe, expect, test } from "vitest";
import { resolve, sentence, type LaunchEffort } from "./choice";

const offered = (
  saved: string | null,
  advised: LaunchEffort["advice"] = { level: "low", reason: "small_change" },
): LaunchEffort => ({
  levels: [
    { id: "low", step: "light" },
    { id: "medium", step: "medium" },
    { id: "xhigh", step: "stronger" },
  ],
  current: saved ?? "medium",
  saved,
  advice: advised,
  chosen: saved
    ? { level: saved, from: "saved" }
    : advised
      ? { level: advised.level, from: "advice" }
      : { level: "medium", from: "model" },
});

describe("ce qui part avec l'ouverture", () => {
  test("un réglage enregistré reste choisi et n'est pas renvoyé", () => {
    const effort = offered("medium");
    expect(resolve(effort, undefined)).toMatchObject({ shown: "medium", sent: undefined });
    expect(resolve(effort, "low")).toMatchObject({ shown: "low", sent: "low" });
  });

  test("le conseil part seul, le défaut du modèle jamais", () => {
    expect(resolve(offered(null), undefined)).toMatchObject({ shown: "low", sent: "low" });
    expect(resolve(offered(null, null), undefined)).toMatchObject({
      shown: "medium",
      sent: undefined,
    });
  });

  test("un niveau que le modèle n'a pas est oublié, un réglage illisible ne l'efface pas", () => {
    expect(resolve(offered(null, null), "max").sent).toBeUndefined();
    expect(resolve(undefined, "max").sent).toBe("max");
  });
});

describe("la ligne sous les niveaux", () => {
  const line = (effort: LaunchEffort, picked?: string) => sentence(effort, picked, "Claude Code");

  test("dit d'où vient le niveau choisi", () => {
    expect(line(offered(null)).line).toBe("Léger : un petit changement.");
    expect(line(offered(null, null)).line).toBe("Le niveau habituel de ce modèle.");
    expect(line(offered("low")).line).toBe("Votre réglage dans Claude Code.");
    expect(line(offered("low", null)).line).toBe("Votre réglage dans Claude Code.");
    expect(line(offered("low"), "xhigh").line).toBe("Très poussé : plus lent, consomme davantage.");
  });

  test("montre le conseil à côté du réglage, sans le prendre", () => {
    const shown = line(offered("medium"));
    expect(shown.line).toBe("Votre réglage. Merja conseillerait Léger : un petit changement.");
    expect(shown.take?.id).toBe("low");
  });
});
