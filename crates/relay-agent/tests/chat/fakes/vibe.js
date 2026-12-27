#!/usr/bin/env node
// Mistral Vibe : une conversation verrouillée, un journal de changements, des dialogues à chiffres.
// Relevé sur la version 3.2.9. « autorisation » demande avant de lancer une commande.
"use strict";
const fs = require("node:fs");
const path = require("node:path");

const option = (name) => (process.argv.includes(name) ? process.argv[process.argv.indexOf(name) + 1] : undefined);
if (process.argv.includes("--help")) {
  console.log("--approval-policy <NAME>  --session-id <UUID>  --resume [<RESUME>]  --thinking <LEVEL>");
  process.exit(0);
}
const session = option("--resume") || option("--session-id");
const logs = path.join(process.env.HOME, ".vibe/logs/session");
const folder = path.join(logs, "unified", session);
fs.mkdirSync(path.join(folder, "journal"), { recursive: true });
fs.mkdirSync(path.join(logs, "active"), { recursive: true });
fs.appendFileSync(path.join(process.env.HOME, "vibe-args"), `${process.argv.slice(2).join(" ")}\n`);
fs.openSync(path.join(logs, "active", `${session}.lock`), "w");

let number = 0;
let keys = null;
let typed = "";
let pasting = false;
const note = (type, payload) => fs.appendFileSync(path.join(folder, "journal/0000000000000001.jsonl"), `${JSON.stringify({ type, payload })}\n`);
const entry = (op, id, type, fields) => note("projection_delta", { delta: [{ op, entry: { id, type, createdAt: Date.now(), updatedAt: Date.now(), generationStatus: "completed", ...fields } }] });
const said = (role, text) => entry("append_entry", `m${process.pid}-${++number}`, "message", { role, content: [{ type: "text", text }] });
const status = (type) => note("projection_delta", { delta: [{ op: "set_envelope", state: { session: { status: { type } } } }] });
const show = (lines) => process.stdout.write(`\x1b[2J\x1b[H${lines.join("\r\n")}`);
const key = () => new Promise((done) => (keys = done));

async function answer(line) {
  said("user", line);
  status("running");
  if (line === "autorisation") {
    const [id, detail] = [`e${++number}`, { toolName: "file_system.bash", input: { command: "touch essai.txt" } }];
    entry("append_entry", id, "effect", { detail, state: { status: "running" } });
    note("callback_registered", { callback_id: `c${number}`, kind: "approval", routing: { createdAt: Date.now(), detail: { kind: "approval", effect: detail } } });
    show(["│ Permission for the file_system.bash tool (touch *) │", "│ touch essai.txt │", "│   1. Allow once │", '│   2. Allow for remainder of this session (commands starting with "touch") │', '│   3. Always allow (commands starting with "touch") │', "│   4. Deny │", "│ Enter select  Esc reject │"]);
    const pressed = await key();
    note("callback_resolved", { callback_id: `c${number}` });
    entry("replace_entry", id, "effect", { detail, state: { status: "completed", outputText: "" } });
    said("assistant", `Touche ${pressed}`);
  } else if (line === "menu") {
    // Ouvert au clavier : le journal n'en dit rien.
    status("idle");
    show(["│ Choose a model │", "│   1. Large │", "│   2. Small │", "│ ↑↓ navigate  Enter select  Esc cancel │"]);
    said("assistant", `Choix ${JSON.stringify(await key())}`);
  } else said("assistant", `Reçu : ${line}`);
  status("idle");
  show(["> "]);
}

process.stdin.setRawMode(true);
process.stdin.setEncoding("utf8");
process.stdin.on("data", (data) => {
  for (const [part] of data.matchAll(/\x1b\[20[01]~|[^]/gu)) {
    if (part === "\x1b[200~" || part === "\x1b[201~") pasting = part === "\x1b[200~";
    else if (keys && !pasting) {
      const done = keys;
      keys = null;
      done(part);
    } else if (part === "\x03") process.exit(0);
    else if (part === "\r" && !pasting) {
      const line = typed;
      typed = "";
      answer(line);
    } else typed += part === "\r" ? "\n" : part;
  }
});
process.stdout.write("\x1b[?2004h");
show(["Mistral Vibe", "> "]);
