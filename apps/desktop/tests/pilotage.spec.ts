import { chmodSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, type Page } from "@playwright/test";
import { expectScreen, setup, shoot, test } from "./app";

test.use({ demo: true });

const nav = (page: Page) => page.getByRole("navigation", { name: "Navigation" });
const field = (page: Page) => page.getByRole("textbox", { name: "Message à Claude Code" });
const thread = (page: Page) => page.getByRole("log", { name: "Conversation" });
const modes = (page: Page) => page.getByRole("radiogroup", { name: "Affichage de la session" });
const chat = (page: Page) => modes(page).getByRole("radio", { name: "Mode chat" });
const terminal = (page: Page) => modes(page).getByRole("radio", { name: "Mode terminal" });

/** Un terminal simple, où l'on tape `claude` à la main. */
async function byHand(page: Page) {
  await nav(page).getByRole("button", { name: "Nouvelle session dans facturation" }).click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm-helper-textarea:focus")).toBeAttached();
  await expect(modes(page)).toHaveCount(0);
  // Par son chemin : la machine d'essai peut avoir un vrai `claude` sur son PATH.
  await page.keyboard.type("~/.local/bin/claude\n");
  await expectScreen(page, "faux agent");
  await expect(chat(page)).toBeVisible({ timeout: 30_000 });
  await expect(chat(page)).not.toHaveAttribute("aria-disabled", "true", { timeout: 30_000 });
}

test("claude tapé dans un terminal se lit aussi en conversation, et le choix est retenu", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  await byHand(page);
  // Le terminal reste l'affichage tant qu'on n'a rien choisi.
  await expect(terminal(page)).toBeChecked();
  // Son titre de conversation peut déjà le nommer : l'outil reste lu avec lui.
  await expect(
    nav(page)
      .getByRole("button", { name: /Claude Code/ })
      .first(),
  ).toBeVisible();
  await shoot(page, "visiteur-terminal");

  // Au clavier : le bouton se prend au focus, comme à la souris.
  await chat(page).focus();
  await page.keyboard.press("Enter");
  await expect(chat(page)).toBeChecked();
  await field(page).fill("Ajoute la TVA à la facture");
  await field(page).press("Enter");
  await expect(thread(page)).toContainText("Reçu : Ajoute la TVA à la facture", {
    timeout: 20_000,
  });
  await shoot(page, "visiteur-chat");

  await terminal(page).click();
  await expectScreen(page, "Reçu : Ajoute la TVA");
  await chat(page).click();
  await page.reload();
  await expect(chat(page)).toBeChecked({ timeout: 30_000 });
  await expect(thread(page)).toContainText("Reçu : Ajoute la TVA à la facture");

  // L'agent quitté, le terminal revient de lui-même et le bouton s'en va.
  await field(page).fill("/exit");
  await field(page).press("Enter");
  await expect(modes(page)).toHaveCount(0, { timeout: 30_000 });
  await expect(page.locator("[data-shown]").last()).toBeVisible();
});

test("une demande que seul le terminal règle y mène, sans bouton de réponse", async ({
  page,
  stage,
}) => {
  await setup(page, stage, "done");
  await byHand(page);
  await chat(page).click();
  await field(page).fill("avertissement");
  await field(page).press("Enter");
  const asked = page.getByRole("group", { name: "À régler dans le terminal" });
  await expect(asked).toBeVisible({ timeout: 30_000 });
  await expect(asked.getByRole("button")).toHaveCount(1);
  await shoot(page, "demande-terminal");
  await asked.getByRole("button", { name: "Répondre dans le terminal" }).click();
  await expect(terminal(page)).toBeChecked();
  await expectScreen(page, "Voyez ce menu");
});

test("un fichier se joint au message et s'y lit par son nom", async ({ page, stage }) => {
  await setup(page, stage, "done");
  await nav(page).getByRole("button", { name: "Nouvelle session dans facturation" }).click();
  await page.getByRole("menuitem", { name: "Claude Code" }).click();
  await expect(field(page)).toBeFocused({ timeout: 20_000 });
  const pdf = (name: string) => readFileSync(`../../crates/merja-agent/tests/pdf/${name}.pdf`);
  const mimeType = "application/pdf";
  await page.locator('input[type="file"]').setInputFiles([
    { name: "devis atelier.pdf", mimeType, buffer: pdf("facture") },
    { name: "plan.pdf", mimeType, buffer: pdf("scan") },
  ]);
  const tray = page.getByRole("list", { name: "Pièces jointes" });
  await expect(tray).toContainText("devis atelier.pdf");
  await expect(tray).toContainText("1 Ko");
  // Le serveur lit le premier ; le second est une image.
  await expect(tray).toContainText("Texte extrait", { timeout: 15_000 });
  await expect(tray).toContainText("Pas de texte à extraire, l’original est envoyé");
  // La goutte d'ouverture reste dans la page, transparente : on attend qu'elle se soit effacée,
  // sinon la capture ne montre qu'elle.
  const drop = page.locator("[data-done]", { hasText: /s’ouvre dans facturation$/ });
  await expect(drop).toHaveCSS("opacity", "0");
  await shoot(page, "fichier-joint");
  await field(page).fill("Relis ce devis");
  await field(page).press("Enter");
  const sent = thread(page).getByRole("list", { name: "Pièces jointes" });
  await expect(sent.getByRole("listitem")).toHaveText(
    ["devis atelier.pdf Texte extrait", "plan.pdf"],
    { timeout: 20_000 },
  );
  // Le fil nomme sa liste comme le plateau : il ne reste que la sienne.
  await expect(tray).toHaveCount(1);
  await expect(thread(page)).not.toContainText("/files/");
  await shoot(page, "fichier-envoye");
});

test("un compte se renomme, celui d'origine compris, et un dossier trouvé s'ajoute", async ({
  page,
  stage,
}) => {
  mkdirSync(join(stage.vps.home, ".claude-travail"), { recursive: true });
  // L'agent reconnaît un dossier de compte à ce que la CLI y écrit elle-même.
  writeFileSync(join(stage.vps.home, ".claude-travail/.claude.json"), "{}");
  await setup(page, stage, "done");
  await nav(page).getByRole("button", { name: "Réglages" }).click();
  await page.getByRole("button", { name: "Actions du compte Claude Code" }).click();
  await page.getByRole("menuitem", { name: "Renommer" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Nom du compte").fill("Maison");
  await dialog.getByRole("button", { name: "Enregistrer" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Actions du compte Maison" })).toBeVisible();

  await page.getByRole("button", { name: "Ajouter le compte travail" }).click();
  await expect(page.getByRole("button", { name: "Actions du compte travail" })).toBeVisible();
  await shoot(page, "comptes");
});

test("une autre version de l'agent en place n'est remplacée qu'avec l'accord", async ({
  page,
  stage,
}) => {
  // La forme d'une vraie installation : c'est à elle que l'app reconnaît un agent.
  const at = (path: string) => join(stage.vps.home, path);
  const old = at(".local/share/merja/versions/ancienne/merja-agent");
  for (const folder of [dirname(old), at(".local/bin"), at(".config/merja")])
    mkdirSync(folder, { recursive: true });
  writeFileSync(old, '#!/bin/sh\n[ "$1" = self-check ] && echo \'{"version":"0.0.1"}\'\n');
  chmodSync(old, 0o755);
  symlinkSync(old, at(".local/bin/merja-agent"));
  writeFileSync(at(".config/merja/devices.json"), "[]");
  await setup(page, stage, "network");
  await page.getByRole("button", { name: "Continuer avec SSH" }).click();
  await expect(page.getByText("Une autre version de l’agent est déjà installée")).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByText(/En place : version 0\.0\.1\. Proposée par ce Mac/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Installer l’agent" })).toHaveCount(0);
  await expect(page.getByText("Un agent est déjà présent")).toHaveCount(0);
  await shoot(page, "remplacer-agent");
  await page.getByRole("button", { name: /^Remplacer par la version / }).click();
  await expect(page.getByRole("button", { name: "Continuer", exact: true })).toBeVisible({
    timeout: 60_000,
  });
});
