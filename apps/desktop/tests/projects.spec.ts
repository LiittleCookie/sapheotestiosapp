import { expect } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { setup, test } from "./app";

test.use({ demo: true });

const OUT = process.env.SHOTS;

test("barre latérale : les projets actifs en haut, les autres derrière un bouton", async ({
  page,
  stage,
}) => {
  for (let at = 1; at <= 12; at += 1) {
    const path = `${stage.vps.home}/projets/site-${at}`;
    mkdirSync(path, { recursive: true });
    execFileSync("git", ["init", "--quiet", path]);
  }
  await setup(page, stage, "done");
  const nav = page.getByRole("navigation", { name: "Navigation" });
  const project = (name: string) => nav.getByRole("button", { name: new RegExp(`^${name}( |$)`) });
  const others = nav.getByRole("button", { name: /^Autres projets/ });

  // Rien ne sert encore : tous les projets se voient, sans bouton.
  await expect(project("site-12")).toBeVisible();
  await expect(others).toHaveCount(0);

  await nav.getByRole("button", { name: "Nouvelle session dans facturation" }).click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(nav.getByRole("heading", { name: "Projets actifs" })).toBeVisible();
  await expect(project("facturation")).toBeVisible();
  await expect(others).toHaveAttribute("aria-expanded", "false");
  await expect(project("site-12")).toHaveCount(0);
  if (OUT) await page.screenshot({ path: `${OUT}/projets-replies.png` });

  // Déplié au clavier. Le projet choisi reste visible une fois la liste repliée.
  await others.focus();
  await page.keyboard.press("Enter");
  await expect(others).toHaveAttribute("aria-expanded", "true");
  if (OUT) await page.screenshot({ path: `${OUT}/projets-deplies.png` });
  await project("site-3").click();
  await others.click();
  await expect(project("site-3")).toBeVisible();
  await expect(project("site-12")).toHaveCount(0);
  if (OUT) {
    await page.emulateMedia({ colorScheme: "dark" });
    await page.screenshot({ path: `${OUT}/projets-choisi-sombre.png` });
  }

  // Le choix tient au rechargement.
  await others.click();
  await page.reload();
  await expect(project("site-12")).toBeVisible();
});
