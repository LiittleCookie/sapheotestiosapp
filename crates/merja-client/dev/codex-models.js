#!/usr/bin/env node
// Faux `codex app-server` pour la démonstration et les tests : seulement ce que Merja demande avant
// d'ouvrir une session. Avec `~/.demo/saved-effort`, ce niveau est celui enregistré.
"use strict";
const fs = require("node:fs");
const path = require("node:path");

const saved = path.join(process.env.HOME, ".demo", "saved-effort");
const efforts = ["low", "medium", "high", "xhigh"].map((reasoningEffort) => ({ reasoningEffort }));
const model = (id, displayName, isDefault) => ({ id, model: id, displayName, description: "Modèle de démonstration", hidden: false, isDefault, defaultReasoningEffort: "medium", supportedReasoningEfforts: efforts });
const results = {
  initialize: () => ({ userAgent: "demo" }),
  "model/list": () => ({ data: [model("gpt-demo", "GPT Demo", true), model("gpt-demo-mini", "GPT Demo Mini", false)] }),
  "config/read": () => ({ config: fs.existsSync(saved) ? { model_reasoning_effort: fs.readFileSync(saved, "utf8").trim() } : {} }),
};

require("node:readline").createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method } = JSON.parse(line);
  if (id !== undefined && results[method]) console.log(JSON.stringify({ id, result: results[method]() }));
});
