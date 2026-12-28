import { describe, expect, it } from "vitest";
import { countsOf, noteOf, runnable, toneOf, wordsOf, type Proof } from "./proofWords";

const proof = (more: Partial<Proof>): Proof => ({
  kind: "tests",
  state: "passed",
  partial: false,
  ...more,
});

describe("preuve de fin", () => {
  it("accorde chaque état avec son contrôle", () => {
    const states = ["passed", "failed", "not_run", "unconfirmed", "stale", "running"] as const;
    expect(states.map((state) => wordsOf(proof({ state })))).toEqual([
      "Tests réussis",
      "Tests échoués",
      "Tests pas lancés",
      "Tests non confirmés",
      "Tests à relancer",
      "Tests en cours",
    ]);
    expect(states.map((state) => wordsOf(proof({ kind: "lint", state })))).toEqual([
      "Lint réussi",
      "Lint échoué",
      "Lint pas lancé",
      "Lint non confirmé",
      "Lint à relancer",
      "Lint en cours",
    ]);
    expect(wordsOf(proof({ kind: "types" }))).toBe("Types réussis");
    expect(wordsOf(proof({ kind: "build" }))).toBe("Build réussi");
  });

  it("dit qu'une partie seulement a réussi", () => {
    const partly = (["tests", "types", "lint", "build"] as const).map((kind) =>
      wordsOf(proof({ kind, partial: true })),
    );
    expect(partly).toEqual([
      "Une partie des tests réussie",
      "Une partie des types réussie",
      "Lint réussi en partie",
      "Build réussi en partie",
    ]);
    expect(wordsOf(proof({ partial: true, state: "failed" }))).toBe("Tests échoués");
  });

  it("ne lit jamais un état inconnu comme un succès", () => {
    const later = proof({ state: "cancelled" as Proof["state"], partial: true });
    expect(wordsOf(later)).toBe("Tests non confirmés");
    expect(toneOf(later)).toBe("other");
    expect(noteOf(later)).toBe("Mettez Merja à jour pour lire ce résultat");
    expect(runnable([later])).toBe(false);
  });

  it("compte et accorde ce que la sortie disait", () => {
    expect(countsOf(proof({ passed: 212, failed: 1, skipped: 3 }))).toBe(
      "212 réussis, 1 échoué, 3 ignorés",
    );
    expect(countsOf(proof({ passed: 1, failed: 0, skipped: null }))).toBe("1 réussi");
    expect(countsOf(proof({}))).toBeUndefined();
  });

  it("explique le doute et ne propose de lancer que ce qui manque", () => {
    expect(noteOf(proof({ state: "stale" }))).toBe("Code modifié depuis");
    expect(noteOf(proof({ state: "unconfirmed", label: "npm test" }))).toBe(
      "Lancé, mais rien ne prouve son résultat",
    );
    expect(noteOf(proof({ state: "unconfirmed" }))).toBe(
      "Peut-être lancé par un script ou un sous-agent",
    );
    expect(runnable([proof({}), proof({ state: "failed" }), proof({ state: "running" })])).toBe(
      false,
    );
    for (const state of ["not_run", "stale", "unconfirmed"] as const) {
      expect(runnable([proof({}), proof({ state })])).toBe(true);
    }
  });
});
