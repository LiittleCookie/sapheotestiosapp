import { expect, type Page } from "@playwright/test";
import { mkdir, writeFile } from "node:fs/promises";
import { setup, shoot, test } from "./app";

test.use({ demo: true });

const ASKED = "corrige une faute dans le titre";

async function newSession(page: Page) {
  await page.getByRole("button", { name: "Nouvelle session", exact: true }).first().click();
  const dialog = page.getByRole("dialog", { name: "Nouvelle session" });
  const levels = dialog.getByRole("radiogroup", { name: "Réflexion de l’IA" });
  return { dialog, levels };
}

/** Ce que l'interface envoie pour ouvrir la session. */
const opening = (page: Page) =>
  page
    .waitForRequest((request) => {
      const sent = request.postData() ?? "";
      return request.url().endsWith("/call/api") && sent.includes('"path":"/v1/sessions"');
    })
    .then((request) => (request.postDataJSON() as { body?: object }).body);

test("réflexion : un débutant décrit sa demande, puis change de niveau en route", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  const { dialog, levels } = await newSession(page);
  await dialog.getByRole("radio", { name: "Terminal", exact: true }).click();
  await expect(levels).toHaveCount(0);
  await dialog.getByRole("radio", { name: /^Claude Code/ }).click();
  await expect(levels.getByRole("radio", { name: "Moyen (medium)" })).toBeChecked();
  await expect(dialog.getByText("Le niveau habituel de ce modèle.")).toBeVisible();

  await dialog.getByLabel("Première demande, facultative").fill(ASKED);
  await expect(dialog.getByText("Léger : un petit changement.")).toBeVisible();
  await expect(levels.getByRole("radio", { name: "Léger (low)" })).toBeChecked();
  await shoot(page, "effort-conseil");
  const sent = opening(page);
  await dialog.getByRole("button", { name: "Ouvrir la session" }).click();
  expect(await sent).toMatchObject({ effort: "low", prompt: ASKED });

  const pill = page.getByRole("button", { name: /^Réflexion :/ });
  await expect(pill).toHaveText("Réflexion : Léger");
  const thread = page.getByRole("log", { name: "Conversation" });
  await expect(thread).toContainText(ASKED);
  // La réponse finie : on ne change rien pendant que l'outil travaille.
  await expect(page.getByRole("button", { name: "Envoyer" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Interrompre" })).toHaveCount(0);
  await pill.click();
  const menu = page.getByRole("dialog", { name: "Réflexion de l’IA" });
  await expect(menu.getByRole("button", { name: "Léger (low)" })).toHaveAttribute(
    "aria-current",
    "true",
  );
  await shoot(page, "effort-session");
  await menu.getByRole("button", { name: "Poussé (high)", exact: true }).click();
  await expect(menu).toHaveCount(0);
  await expect(pill).toHaveText("Réflexion : Poussé");
});

test("réflexion : le réglage enregistré reste choisi, le conseil s'affiche à côté", async ({
  page,
  stage,
}) => {
  // Avant la première lecture : l'agent la garde ensuite cinq minutes.
  await mkdir(`${stage.vps.home}/.demo`, { recursive: true });
  await writeFile(`${stage.vps.home}/.demo/saved-effort`, "xhigh");
  await setup(page, stage, "done");
  const { dialog, levels } = await newSession(page);
  await dialog.getByLabel("Première demande, facultative").fill(ASKED);
  await expect(
    dialog.getByText("Votre réglage. Merja conseillerait Léger : un petit changement."),
  ).toBeVisible();
  await expect(levels.getByRole("radio", { name: "Très poussé (xhigh)" })).toBeChecked();
  await expect(dialog.getByRole("button", { name: "Prendre Léger" })).toBeVisible();
  await shoot(page, "effort-reglage");
  const sent = opening(page);
  await dialog.getByRole("button", { name: "Ouvrir la session" }).click();
  // L'outil applique lui-même son réglage : rien n'est envoyé.
  expect(await sent).not.toHaveProperty("effort");
  await expect(page.getByRole("log", { name: "Conversation" })).toContainText(ASKED);
});
