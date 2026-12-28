import { expect } from "@playwright/test";
import { setup, shoot, test } from "./app";

test.use({ demo: true });

test("une session qui attend le dit, reprendra seule, et peut ne plus attendre", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  const nav = page.getByRole("navigation", { name: "Navigation" });
  await nav.getByRole("button", { name: "Nouvelle session dans atelier-velo" }).click();
  await page.getByRole("menuitem", { name: "Claude Code" }).click();
  const field = page.getByRole("textbox", { name: /^Message à/ });
  await expect(field).toBeFocused({ timeout: 15_000 });
  await field.fill("attends");
  await field.press("Enter");

  const waits = page.getByRole("region", { name: "En attente" });
  await expect(waits.getByRole("listitem")).toHaveText(
    /^Attend que le port 4321 réponde, jusqu’à (demain à )?\d\d:\d\d$/,
    { timeout: 20_000 },
  );
  await expect(nav.getByText("Reprendra seul")).toBeVisible({ timeout: 20_000 });
  await waits.getByRole("listitem").hover();
  await shoot(page, "attente");

  await waits.getByRole("button", { name: "Ne plus attendre" }).click();
  await expect(waits).toHaveCount(0);
  await expect(nav.getByText("Reprendra seul")).toHaveCount(0);
});
