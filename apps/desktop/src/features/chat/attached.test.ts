import { describe, expect, it } from "vitest";
import { attached } from "./attached";

const path = (name: string) => `/h/.local/state/relay/files/abc-1/${"0a".repeat(16)}/${name}`;

describe("fichiers joints d'un message", () => {
  it("montre le nom à la place du chemin ajouté à la fin", () => {
    expect(attached(`Relis ceci\n${path("devis 2.pdf")}\n${path("notes.txt")}`)).toEqual({
      text: "Relis ceci",
      files: ["devis 2.pdf", "notes.txt"],
    });
  });

  it("retire la phrase écrite pour un message sans texte", () => {
    expect(attached(`Fichier joint :\n${path("a.zip")}`)).toEqual({ text: "", files: ["a.zip"] });
    expect(attached(`Fichiers joints :\n${path("a")}\n${path("b")}`).text).toBe("");
  });

  it("laisse tels quels les autres chemins, et ceux cités au milieu", () => {
    const cited = `Ouvre ${path("a.txt")} puis /etc/hosts`;
    expect(attached(cited)).toEqual({ text: cited, files: [] });
    const middle = `${path("a.txt")}\net dis-moi`;
    expect(attached(middle)).toEqual({ text: middle, files: [] });
    expect(attached("/h/files/abc/123/court.txt").files).toEqual([]);
  });
});
