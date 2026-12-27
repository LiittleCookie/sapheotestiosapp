import { expect } from "@playwright/test";
import { setup, shoot, test } from "./app";

test.use({ demo: true });

test("chaque moment s'entend une fois, selon les réglages", async ({ page, stage }) => {
  // Le pont n'a pas de haut-parleur : il rend la liste de ce que le Mac aurait joué.
  const heard = async () => {
    const answer = await page.request.get(`${stage.url}/demo/sounds`);
    return ((await answer.json()) as { name: string }[]).map((sound) => sound.name);
  };
  await setup(page, stage, "done");
  const nav = page.getByRole("navigation", { name: "Navigation" });
  await nav.getByRole("button", { name: "Nouvelle session dans facturation" }).click();
  await page.getByRole("menuitem", { name: "Claude Code" }).click();
  const field = page.getByRole("textbox", { name: "Message à Claude Code" });
  await field.waitFor();
  // Ni l'ouverture de l'app ni une session neuve ne s'entendent.
  expect(await heard()).toEqual([]);

  await field.fill("question");
  await field.press("Enter");
  await expect.poll(heard).toEqual(["felt-sent", "felt-asks"]);
  await page.waitForTimeout(1500);
  await page.getByRole("button", { name: "Ne pas répondre" }).click();
  await expect.poll(heard).toEqual(["felt-sent", "felt-asks", "felt-done"]);

  await nav.getByRole("button", { name: "Réglages" }).click();
  await page.getByRole("radio", { name: "Verre" }).click();
  await expect.poll(async () => (await heard()).at(-1)).toBe("glass-asks");
  await page.getByLabel("Son : Message envoyé").selectOption("Aucun son");
  await page.getByLabel("Son : Un agent a terminé").selectOption("Mécanique");
  await expect.poll(async () => (await heard()).at(-1)).toBe("clockwork-done");
  await shoot(page, "sons");
  const before = (await heard()).length;

  // Les choix tiennent après une relecture complète.
  await page.reload();
  await nav.getByRole("button", { name: "Réglages" }).click();
  await expect(page.getByRole("radio", { name: "Verre" })).toBeChecked();
  await expect(page.getByLabel("Son : Message envoyé")).toHaveValue("none");
  expect(await heard()).toHaveLength(before);

  await page
    .getByRole("tab", { name: /facturation/ })
    .last()
    .click();
  await field.fill("Que reste-t-il à faire sur la facture de ce mois ?");
  await field.press("Enter");
  await expect.poll(async () => (await heard()).slice(before)).toEqual(["clockwork-done"]);
});
