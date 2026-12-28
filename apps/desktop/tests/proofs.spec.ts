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
  // La session simulée a lancé `npm test`, puis des sous-agents : rien ne dit ce qu'ils ont fait.
  await setup(page, stage, "done");
  await talk(page, "bonjour");

  const line = page.getByRole("button", { name: /^Preuve de fin : / });
  await expect(line).toContainText("Tests non confirmés", { timeout: 30_000 });
  await shoot(page, "preuve");
  await line.focus();
  await line.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Contrôles depuis la dernière modification" });
  await expect(dialog).toContainText("Peut-être lancé par un script ou un sous-agent");
  await expect(dialog).toContainText("Build non confirmé");
  await shoot(page, "preuve-detail");

  const sent = page.waitForRequest((request) => (request.postData() ?? "").includes("/proofs/run"));
  await dialog.getByRole("button", { name: "Lancer les contrôles" }).click();
  await sent;
  await expect(dialog).toHaveCount(0);
});
