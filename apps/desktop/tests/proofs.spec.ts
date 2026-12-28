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
}

test("preuve de fin : ce qui a tourné, son détail, puis lancer ce qui manque", async ({
  page,
  stage,
}) => {
  // La session simulée arrive avec une modification et `npm test` notés il y a six minutes, et des
  // fichiers plus récents sur le disque : ses tests sont dépassés.
  await setup(page, stage, "done");
  await talk(page, "bonjour");

  const line = page.getByRole("button", { name: /^Preuve de fin : / });
  await expect(line).toContainText("Tests à relancer", { timeout: 30_000 });
  await shoot(page, "preuve");
  await line.focus();
  await line.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Contrôles depuis la dernière modification" });
  await expect(dialog).toContainText("Code modifié depuis");
  await expect(dialog).toContainText("npm test");
  await shoot(page, "preuve-detail");

  const sent = page.waitForRequest((request) => (request.postData() ?? "").includes("/proofs/run"));
  await dialog.getByRole("button", { name: "Lancer les contrôles" }).click();
  await sent;
  await expect(dialog).toHaveCount(0);
});
