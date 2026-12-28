import { expect, type Page } from "@playwright/test";
import { setup, shoot, test } from "./app";

test.use({ demo: true });

async function talk(page: Page, message: string) {
  const nav = page.getByRole("navigation", { name: "Navigation" });
  await nav.getByRole("button", { name: "Nouvelle session dans atelier-velo" }).click();
  await page.getByRole("menuitem", { name: "Claude Code" }).click();
  const field = page.getByRole("textbox", { name: /^Message à/ });
  await expect(field).toBeFocused({ timeout: 15_000 });
  await field.fill(message);
  await field.press("Enter");
  await expect(page.getByRole("log", { name: "Conversation" })).toContainText(message);
  return nav;
}

/** Ce que l'interface envoie pour ouvrir la session. */
const opening = (page: Page) =>
  page
    .waitForRequest((request) => {
      const sent = request.postData() ?? "";
      return request.url().endsWith("/call/api") && sent.includes('"path":"/v1/sessions"');
    })
    .then((request) => (request.postDataJSON() as { body?: object }).body);

test("reprise : écrite par l'agent, relue, puis une session neuve la continue", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  // Les sous-agents de la démonstration finissent d'abord : sinon la demande attend son tour.
  const nav = await talk(page, "relectures");
  await expect(page.getByRole("log", { name: "Conversation" })).toContainText(
    "sans rien modifier",
    {
      timeout: 15_000,
    },
  );
  const current = nav.getByRole("listitem").filter({ has: page.locator("[aria-current=page]") });
  await current
    .getByRole("button", { name: /^Actions de la session/ })
    .first()
    .click();
  await page.getByRole("menuitem", { name: "Continuer dans une nouvelle session" }).click();

  const line = page.getByRole("region", { name: "Reprise" });
  await expect(line).toContainText("Reprise prête à relire", { timeout: 40_000 });
  await shoot(page, "reprise-prete");
  await line.getByRole("button", { name: "Relire", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Relisez la reprise" });
  const written = dialog.getByRole("textbox", { name: "Texte de la reprise" });
  await expect(written).toHaveValue(/## But/);
  await written.fill("## But\nFinir la page des horaires");
  await shoot(page, "reprise-relecture");

  const sent = opening(page);
  await dialog.getByRole("button", { name: "Ouvrir la session" }).click();
  expect(await sent).toMatchObject({ prompt: "## But\nFinir la page des horaires" });
  expect(await sent).toHaveProperty("continues");

  const thread = page.getByRole("log", { name: "Conversation" }).filter({ visible: true });
  // Dans la session neuve, ils travaillent encore : le texte attend en tête de la suite.
  await expect(page.getByRole("region", { name: "À la suite" })).toContainText(
    "Finir la page des horaires",
  );
  await thread.getByRole("button", { name: /^Suite de « / }).click();
  await expect(thread.getByRole("button", { name: /^Continuée dans « / })).toBeVisible();
  await expect(page.getByRole("region", { name: "Reprise" })).toHaveCount(0);
});

test("changement de sujet : une session à part, ou continuer ici", async ({ page, stage }) => {
  await setup(page, stage, "done");
  const nav = await talk(page, "sujet");
  const card = page.getByRole("region", { name: "Cette demande porte sur autre chose" });
  await expect(card.getByRole("heading", { name: "Refonte de la page contact" })).toBeVisible({
    timeout: 30_000,
  });
  await expect(nav.getByText("à répondre")).toBeVisible();
  await expect(page.getByRole("textbox", { name: /^Message à/ })).toBeEditable();
  await shoot(page, "sujet");

  await card.getByRole("button", { name: "Ouvrir une nouvelle session" }).click();
  const thread = page.getByRole("log", { name: "Conversation" }).filter({ visible: true });
  await expect(page.getByRole("region", { name: "À la suite" })).toContainText(
    "Refais la page contact avec un plan d'accès",
  );
  await expect(thread.getByRole("button", { name: /^Suite de « / })).toBeVisible();
  await expect(card).toHaveCount(0);

  await talk(page, "sujet");
  await card.getByRole("button", { name: "Continuer ici" }).click({ timeout: 30_000 });
  await expect(card).toHaveCount(0);
  await expect(nav.getByText("à répondre")).toHaveCount(0);
});
