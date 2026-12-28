import { expect } from "@playwright/test";
import { readFileSync } from "node:fs";
import { request } from "node:http";
import { setup, test } from "./app";

test.use({ demo: true });

const SHOTS = process.env.SHOTS;

/** Ce que fait un autre programme : il parle à l'agent par sa socket locale. */
function ask(home: string, method: string, path: string, body?: object): Promise<string> {
  return new Promise((resolve, reject) => {
    const call = request(
      {
        socketPath: `${home}/.local/state/merja/agent.sock`,
        method,
        path,
        headers: { host: "merja", "content-type": "application/json" },
      },
      (response) => {
        let text = "";
        response.on("data", (part) => (text += String(part)));
        response.on("end", () =>
          (response.statusCode ?? 500) < 300
            ? resolve(text)
            : reject(new Error(`${method} ${path} : ${response.statusCode} ${text}`)),
        );
      },
    );
    call.on("error", reject);
    // Un GET avec un corps part sans sa longueur : l'agent refuse le reste, et la requête suivante
    // peut recevoir ce refus.
    call.end(body && JSON.stringify(body));
  });
}

test("le nom d'une copie se choisit, se voit partout et suit un changement fait ailleurs", async ({
  page,
  stage,
}) => {
  const { home } = stage.vps;
  const shot = async (name: string) => {
    if (!SHOTS) return;
    for (const colorScheme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme });
      await page.waitForTimeout(500);
      await page.screenshot({ path: `${SHOTS}/${name}-${colorScheme}.png` });
    }
    await page.emulateMedia({ colorScheme: "light" });
  };
  const copy = `${home}/copies/entretien-hiver`;
  const saved = () =>
    (
      JSON.parse(readFileSync(`${home}/.config/merja/projects.json`, "utf8")) as {
        worktrees: Record<string, object>;
      }
    ).worktrees;

  await setup(page, stage, "done");
  await ask(home, "POST", "/v1/sessions", { kind: "shell", name: "Essais", cwd: copy });
  const nav = page.getByRole("navigation", { name: "Navigation" });
  const session = nav.getByRole("button", { name: /^Essais/ });
  await session.click();
  const tab = page.getByRole("tab", { name: /^Essais/ });
  const panel = page.getByRole("complementary", { name: "Modifications du projet" });
  // Sans nom choisi, la branche et le projet, comme avant.
  await expect(tab).toContainText("atelier-velo");
  await expect(panel.getByText("entretien-hiver", { exact: true }).first()).toBeVisible();

  await nav.getByRole("button", { name: /^atelier-velo/ }).click();
  const main = page.getByRole("main");
  await main.getByRole("button", { name: "Actions de la copie entretien-hiver" }).click();
  await shot("noms-1-menu");
  await page.getByRole("menuitem", { name: "Nom et note" }).click();
  const dialog = page.getByRole("dialog", { name: "Nom et note de « entretien-hiver »" });
  await dialog.getByLabel("Nom", { exact: true }).fill("Offre d’hiver");
  await dialog.getByLabel("Note").fill("Attendre l’accord du client\navant de publier");
  await shot("noms-2-choix");
  await dialog.getByRole("button", { name: "Enregistrer" }).click();
  await expect(dialog).toBeHidden();

  const row = main.getByRole("listitem").filter({ hasText: "Offre d’hiver" });
  await expect(row).toContainText("Attendre l’accord du client");
  await expect(row).toContainText("entretien-hiver");
  await expect(session).toContainText("Offre d’hiver");
  await expect(tab).toContainText("Offre d’hiver");
  await row.scrollIntoViewIfNeeded();
  await shot("noms-3-projet");
  // Le fichier et sa forme sont lus par d'autres programmes.
  expect(saved()).toEqual({
    [copy]: { name: "Offre d’hiver", note: "Attendre l’accord du client\navant de publier" },
  });
  await session.click();
  await expect(panel.getByText("Offre d’hiver", { exact: true })).toBeVisible();
  await expect(panel.getByText(/^entretien-hiver, /)).toBeVisible();
  await shot("noms-4-session");

  // Le nom change ailleurs : l'écran suit sans qu'on y touche.
  const projects = JSON.parse(await ask(home, "GET", "/v1/projects")) as {
    id: string;
    name: string;
  }[];
  const { id } = projects.find(({ name }) => name === "atelier-velo")!;
  const place = `/v1/projects/${id}/worktrees/label?path=${encodeURIComponent(copy)}`;
  await ask(home, "PUT", place, { name: "Révisions", note: "À relire" });
  await expect(tab).toContainText("Révisions");
  await expect(session).toContainText("Révisions");
  await expect(panel.getByText("Révisions", { exact: true })).toBeVisible();

  await nav.getByRole("button", { name: /^atelier-velo/ }).click();
  await main.getByRole("button", { name: "Actions de la copie Révisions" }).click();
  await page.getByRole("menuitem", { name: "Revenir au nom automatique" }).click();
  await expect(tab).toContainText("atelier-velo");
  await expect(session).not.toContainText("Révisions");
  expect(saved()).toEqual({ [copy]: { name: null, note: "À relire" } });
});
