#!/usr/bin/env node
// Claude Code lancé à la main : aucun hook, seulement ce qu'il note de lui-même et ce qu'il affiche.
// Écrans et fichiers relevés sur les versions 2.1.220 et 2.1.358. Selon le message : « autorisation »,
// « enchaînées » (deux demandes d'un sous-agent), « départ » (quitte pendant la réponse),
// « questions », « tardive » (la question n'arrive au journal qu'après la réponse), « avertissement »
// (menu que Relay ne connaît pas), « travail » (jusqu'à Échap), sinon « Reçu : … ».
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const cwd = process.cwd();
const config = process.env.CLAUDE_CONFIG_DIR || path.join(process.env.HOME, ".claude");
const started = fs.readFileSync("/proc/self/stat", "utf8").replace(/^.*\) /, "").split(" ")[19];
const state = path.join(config, "sessions", `${process.pid}.json`);
const folder = path.join(config, "projects", cwd.replace(/[^a-zA-Z0-9]/g, "-"));
fs.mkdirSync(path.dirname(state), { recursive: true });
fs.mkdirSync(folder, { recursive: true });

const RULE = "─".repeat(60);
let session = randomUUID();
let keys = null;
let typed = "";
let pasting = false;

function status(status, waitingFor) {
  const now = Date.now();
  const note = { pid: process.pid, sessionId: session, cwd, startedAt: now, procStart: started, kind: "interactive", entrypoint: "cli", status, updatedAt: now, statusUpdatedAt: now, waitingFor };
  fs.writeFileSync(`${state}.new`, JSON.stringify(note));
  fs.renameSync(`${state}.new`, state);
}
function write(type, content) {
  const message = { id: `msg_${randomUUID()}`, role: type, model: "claude-sonnet-5-6", content };
  const line = { type, uuid: randomUUID(), timestamp: new Date().toISOString(), sessionId: session, cwd, message, ...(typeof content === "string" && { origin: { kind: "human" } }) };
  fs.appendFileSync(path.join(folder, `${session}.jsonl`), `${JSON.stringify(line)}\n`);
}
const show = (lines) => process.stdout.write(`\x1b[2J\x1b[H${lines.join("\r\n")}`);
const key = () => new Promise((done) => (keys = done));
const rest = () => {
  show(["Claude Code", "", RULE, "❯ ", RULE]);
  status("idle");
};
const use = (name, input) => ({ type: "tool_use", id: `toolu_${randomUUID().slice(0, 8)}`, name, input });
const result = (id, content, refused) => write("user", [{ type: "tool_result", tool_use_id: id, content, is_error: refused }]);

async function approval() {
  // Déjà permise, la première tourne encore quand la seconde est demandée.
  const [before, call] = [use("Bash", { command: "sleep 99" }), use("Bash", { command: "touch essai.txt" })];
  write("assistant", [before]);
  write("assistant", [call]);
  status("waiting", "permission prompt");
  show([RULE, " Bash command", "", "   touch essai.txt", "   Crée un fichier", "", " Do you want to proceed?", " ❯ 1. Yes", "   2. Yes, and don't ask again for: touch *", "   3. No", "", " Esc to cancel"]);
  const pressed = await key();
  status("busy");
  result(before.id, "fini");
  result(call.id, pressed === "3" ? "refusé" : "fait", pressed === "3");
  write("assistant", [{ type: "text", text: `Touche ${pressed}` }]);
}

// Un sous-agent demande deux commandes de suite : le journal principal n'a que son appel, et l'attente
// ne change pas entre les deux.
async function chained() {
  const call = use("Task", { description: "Chercher des fichiers", prompt: "Cherche" });
  write("assistant", [call]);
  status("waiting", "permission prompt");
  const pressed = [];
  for (const command of ["rm -r premier", "rm -r second"]) {
    show([RULE, " Bash command", "", `   ${command}`, "   Fait le ménage", "", " Do you want to proceed?", " ❯ 1. Yes", "   2. No", "", " Esc to cancel"]);
    pressed.push(await key());
  }
  status("busy");
  result(call.id, "fini");
  write("assistant", [{ type: "text", text: `Touches ${pressed.join(" puis ")}` }]);
}

// L'outil s'arrête dès que la réponse libre est choisie.
async function leaving() {
  const asked = [{ question: "Quel nom ?", header: "Nom", multiSelect: false, options: [{ label: "Velo", description: "" }] }];
  write("assistant", [use("AskUserQuestion", { questions: asked })]);
  status("waiting", "input needed");
  show([RULE, " ☐ Nom", "", "Quel nom ?", "", "❯ 1. Velo", "  2. Type something", "", "Enter to select"]);
  await key();
  quit();
}

async function questions(late) {
  const asked = [
    { question: "Quelle taille ?", header: "Taille", multiSelect: false, options: [{ label: "Petite", description: "Moins chère" }, { label: "Grande", description: "Plus chère" }] },
    { question: "Quelles garnitures ?", header: "Garnitures", multiSelect: true, options: [{ label: "Noix", description: "" }, { label: "Miel", description: "" }, { label: "Crème", description: "" }] },
  ];
  const call = use("AskUserQuestion", { questions: asked });
  if (!late) write("assistant", [call]);
  status("waiting", "input needed");
  const answers = {};
  const tabs = "←  ☐ Taille  ☐ Garnitures  ✔ Submit  →";
  for (const { question, multiSelect, options } of asked) {
    const chosen = new Set();
    for (;;) {
      const box = (label) => (multiSelect ? `[${chosen.has(label) ? "✔" : " "}] ` : "");
      const lines = options.flatMap(({ label, description }, at) => [`${at ? " " : "❯"} ${at + 1}. ${box(label)}${label}`, `     ${description}`]);
      const free = options.length + 1;
      show([RULE, tabs, "", question, "", ...lines, `  ${free}. ${multiSelect ? "[ ] " : ""}Type something`, RULE, `  ${free + 1}. Chat about this`, "", "Enter to select"]);
      const pressed = await key();
      if (pressed === "\x1b") {
        if (late) write("assistant", [call]);
        return result(call.id, "écartées", true);
      }
      if (multiSelect && pressed === "\x1b[C") break;
      const option = options[Number(pressed) - 1]?.label;
      if (!option) continue;
      if (!chosen.delete(option)) chosen.add(option);
      if (!multiSelect) break;
    }
    answers[question] = [...chosen].join(", ");
  }
  show([RULE, "←  ☒ Taille  ☒ Garnitures  ✔ Submit  →", "", "Ready to submit your answers?", "", "❯ 1. Submit answers", "  2. Cancel"]);
  while ((await key()) !== "1");
  status("busy");
  if (late) write("assistant", [call]);
  result(call.id, "répondu");
  write("assistant", [{ type: "text", text: Object.values(answers).join(" ; ") }]);
}

async function answer(line) {
  if (line === "/exit") return quit();
  if (line === "/clear") {
    session = randomUUID();
    return rest();
  }
  write("user", line);
  status("busy");
  if (line === "autorisation") await approval();
  else if (line === "enchaînées") await chained();
  else if (line === "départ") await leaving();
  else if (line === "questions") await questions(false);
  else if (line === "tardive") await questions(true);
  else if (line === "avertissement") {
    status("waiting", "dialog open");
    show([RULE, " Une nouveauté est disponible", "", " Voyez ce menu"]);
    await key();
  } else if (line === "travail") {
    show(["✻ En cours… (esc to interrupt)"]);
    while ((await key()) !== "\x1b");
    write("user", [{ type: "text", text: "[Request interrupted by user]" }]);
  } else write("assistant", [{ type: "text", text: `Reçu : ${line}` }]);
  rest();
}

function quit() {
  fs.rmSync(state, { force: true });
  process.stdout.write("\x1b[?2004l\x1b[2J\x1b[H");
  process.exit(0);
}

process.stdin.setRawMode(true);
process.stdin.setEncoding("utf8");
process.stdin.on("data", (data) => {
  for (const [part] of data.matchAll(/\x1b\[20[01]~|\x1b\[[A-D]|[^]/gu)) {
    if (part === "\x1b[200~" || part === "\x1b[201~") pasting = part === "\x1b[200~";
    else if (keys && !pasting) {
      const done = keys;
      keys = null;
      done(part);
    } else if (part === "\x03") quit();
    else if (part === "\r" && !pasting) {
      const line = typed;
      typed = "";
      answer(line);
    } else typed += part === "\r" ? "\n" : part;
  }
});
process.stdout.write("\x1b[?2004h");
rest();
if (process.argv[2]) answer(process.argv[2]);
