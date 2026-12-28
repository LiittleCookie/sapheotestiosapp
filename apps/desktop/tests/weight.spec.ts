import { expect } from "@playwright/test";
import { setup, shoot, test } from "./app";

test.use({ demo: true });

test("poids de départ : mesurer, couper un serveur pour ce projet, puis le rétablir", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  const nav = page.getByRole("navigation", { name: "Navigation" });
  await nav
    .getByRole("button", { name: /^atelier-velo/ })
    .first()
    .click();
  const section = page.locator("section", {
    has: page.getByRole("heading", { name: "Au départ d’une session" }),
  });
  await expect(section).toContainText("sans rien dépenser");
  await expect(section).toContainText("Claude Code");
  await section.getByRole("button", { name: "Mesurer" }).click();
  await expect(section).toContainText(/tokens avant tout travail/, { timeout: 30_000 });
  const total = section.getByText(/tokens avant tout travail/);
  // Après un changement, la somme redevient une estimation : seul le nombre se compare.
  const tokens = async () =>
    /[\d,.]+\sk/.exec((await total.count()) ? await total.innerText() : "")?.[0];
  const before = await tokens();
  expect(before).toBeDefined();
  await section.scrollIntoViewIfNeeded();
  await shoot(page, "poids");

  const servers = section.locator("details", { hasText: "Serveurs MCP" });
  await servers.locator("summary").click();
  const figma = servers.getByRole("switch", { name: "Charger figma dans ce projet" });
  await expect(figma).toBeChecked();
  // Les outils de Merja restent : aucun interrupteur ne les retire.
  await expect(servers.getByRole("switch", { name: /merja/ })).toHaveCount(0);
  await figma.click();
  await expect(figma).not.toBeChecked();
  await expect(servers).toContainText("Coupé pour ce projet");
  await expect.poll(tokens, { timeout: 30_000 }).toMatch(/k/);
  expect(await tokens()).not.toBe(before);
  await shoot(page, "poids-coupe");

  await figma.click();
  await expect(figma).toBeChecked();
  await expect.poll(tokens, { timeout: 30_000 }).toBe(before);
});
