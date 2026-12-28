import { describe, expect, it } from "vitest";
import type { Project, Session } from "@/lib/api";
import {
  closeTab,
  families,
  homeOf,
  inMode,
  isVisitor,
  KEPT_MODES,
  labelOf,
  resumesAlone,
  modeOf,
  setMode,
  talkOf,
  projectOf,
  shelve,
  show,
  stepTab,
  type Layout,
  type Talk,
} from "./layout";

const layout = (tabs: string[], id?: string): Layout => ({
  tabs,
  view: id ? { kind: "session", id } : { kind: "home" },
  sidebar: true,
  inspector: true,
  mode: "chat" as const,
  modes: {},
});

describe("onglets", () => {
  it("n'ouvre jamais deux fois la même session", () => {
    const once = show(layout([]), { kind: "session", id: "a" });
    expect(show(once, { kind: "session", id: "a" }).tabs).toEqual(["a"]);
  });

  it("montre le voisin de l'onglet fermé", () => {
    expect(closeTab(layout(["a", "b", "c"], "b"), "b").view).toEqual({ kind: "session", id: "c" });
    expect(closeTab(layout(["a", "b"], "b"), "b").view).toEqual({ kind: "session", id: "a" });
    expect(closeTab(layout(["a"], "a"), "a").view).toEqual({ kind: "home" });
    expect(closeTab(layout(["a", "b"], "a"), "b").view).toEqual({ kind: "session", id: "a" });
  });

  it("passe d'un onglet à l'autre en boucle", () => {
    expect(stepTab(layout(["a", "b"], "b"), 1).view).toEqual({ kind: "session", id: "a" });
    expect(stepTab(layout(["a", "b"], "a"), -1).view).toEqual({ kind: "session", id: "b" });
    expect(stepTab(layout(["a", "b"]), 1).view).toEqual({ kind: "session", id: "a" });
  });
});

describe("projet d'une session", () => {
  const project = (path: string): Project => ({ id: path, name: path, path, git: null });

  it("choisit le dossier le plus profond et ignore les noms voisins", () => {
    const projects = [project("/h/p"), project("/h/p/sous"), project("/h/p-autre")];
    expect(projectOf("/h/p/sous/src", projects)?.path).toBe("/h/p/sous");
    expect(projectOf("/h/p-autre", projects)?.path).toBe("/h/p-autre");
    expect(projectOf("/h", projects)).toBeUndefined();
  });

  it("range une copie avec le projet d'où elle vient", () => {
    const projects = [project("/h/p"), project("/h/p/sous")];
    const copy = "/h/worktrees/p-tarifs";
    expect(homeOf({ cwd: copy, project_path: "/h/p/sous" }, projects)?.path).toBe("/h/p/sous");
    expect(homeOf({ cwd: copy, project_path: null }, projects)).toBeUndefined();
    // Projet retiré de la liste : le dossier de travail décide.
    expect(homeOf({ cwd: "/h/p", project_path: "/ailleurs" }, projects)?.path).toBe("/h/p");
  });
});

describe("rangement des projets", () => {
  const project = (name: string): Project => ({ id: name, name, path: `/h/${name}`, git: null });

  it("sépare ceux qui servent, chaque liste par ordre alphabétique", () => {
    const projects = ["site 10", "écran", "site 2", "atelier"].map(project);
    const { active, others } = shelve(projects, (id) => id.startsWith("site"));
    expect(active.map(({ name }) => name)).toEqual(["site 2", "site 10"]);
    expect(others.map(({ name }) => name)).toEqual(["atelier", "écran"]);
  });
});

describe("équipe d'une session", () => {
  const session = (id: string, lead: string | null = null) => ({ id, lead }) as Session;
  const read = (sessions: Session[]) =>
    families(sessions).map(({ session: { id }, team }) => [id, team.map((member) => member.id)]);

  it("range chaque agent sous celle qui le dirige", () => {
    expect(
      read([session("a", "tete"), session("tete"), session("seule"), session("b", "tete")]),
    ).toEqual([
      ["tete", ["a", "b"]],
      ["seule", []],
    ]);
  });

  it("montre seul un agent dont la tête est fermée", () => {
    expect(read([session("a", "partie")])).toEqual([["a", []]]);
  });
});

describe("conversation ou terminal", () => {
  const session = (kind: Session["kind"], more: Partial<Session> = {}) =>
    ({ id: "a", name: "Terminal", kind, ...more }) as Session;
  const live = (tool: string, chat: Talk = "available") => ({
    agent: { tool, chat, name: tool === "claude" ? "Claude Code" : tool },
  });

  it("se décide sur ce qui tient le terminal, quelle que soit son ouverture", () => {
    expect(talkOf(session("shell"), true)).toBeNull();
    expect(talkOf(session("shell", live("claude")), true)).toBe("available");
    for (const chat of ["pending", "ambiguous", "unsupported"] as const) {
      expect(talkOf(session("shell", live("codex", chat)), true)).toBe(chat);
    }
  });

  it("garde la conversation des sessions de Claude Code et Codex sans agent reconnu", () => {
    expect(talkOf(session("claude"), false)).toBe("available");
    expect(talkOf(session("codex", { state: "interrupted" }), false)).toBe("available");
  });

  it("la donne à Vibe et Gemini si l'agent sait les lire, jamais aux autres", () => {
    for (const assistant of ["vibe", "gemini"]) {
      expect(talkOf(session("assistant", { assistant }), true)).toBe("available");
      expect(talkOf(session("assistant", { assistant }), false)).toBeNull();
    }
    expect(talkOf(session("assistant", { assistant: "opencode" }), true)).toBeNull();
  });

  it("suit l'agent quand il reconnaît qui tient le terminal", () => {
    expect(talkOf(session("codex", live("codex", "pending")), true)).toBe("pending");
    expect(talkOf(session("codex", live("codex", "ambiguous")), true)).toBe("ambiguous");
  });

  it("ouvre un terminal simple en terminal jusqu'au choix, et l'y ramène quand l'agent part", () => {
    const running = session("shell", live("claude"));
    const start = layout(["a"], "a");
    expect(modeOf(start, running, true)).toBe("terminal");
    const chosen = setMode(start, running, "chat");
    expect(modeOf(chosen, running, true)).toBe("chat");
    expect(modeOf(chosen, session("shell"), true)).toBe("terminal");
    // Ce choix ne change pas celui des prochaines sessions.
    expect(setMode({ ...start, mode: "chat" }, running, "terminal").mode).toBe("chat");
    expect(setMode(start, session("claude"), "terminal").mode).toBe("terminal");
  });

  it("retient le choix d'une session sans onglet, dans une limite", () => {
    let kept = setMode(layout([]), session("claude"), "terminal");
    kept = setMode(kept, { id: "b", kind: "claude" }, "chat");
    expect(modeOf(kept, session("claude"), true)).toBe("terminal");
    for (let n = 0; n < KEPT_MODES; n++) kept = inMode(kept, `s${n}`, "chat");
    expect(Object.keys(kept.modes)).toHaveLength(KEPT_MODES);
    expect(kept.modes.a).toBeUndefined();
  });

  it("nomme un terminal d'après l'agent reconnu, sauf s'il a son propre nom", () => {
    const visitor = session("shell", live("claude"));
    expect(isVisitor(visitor)).toBe(true);
    expect(isVisitor(session("claude", live("claude")))).toBe(false);
    // L'outil quitté, le même relancé à la main n'est plus celui que Merja a ouvert.
    expect(isVisitor(session("claude", { ...live("claude"), tool_left: true }))).toBe(true);
    expect(isVisitor(session("claude", { tool_left: true }))).toBe(false);
    expect(isVisitor(session("shell", live("claude")))).toBe(true);
    expect(labelOf(visitor)).toBe("Claude Code");
    expect(labelOf({ ...visitor, name: "Serveur" })).toBe("Serveur");
    expect(labelOf({ ...visitor, title: "Tarifs" })).toBe("Tarifs");
  });
});

it("une session au repos avec une attente reprendra seule, sauf si l’on a besoin de vous", () => {
  const rest = { state: "running", working: false, waits: 1, last_activity_ms: 0 } as Session;
  expect(resumesAlone(rest)).toBe(true);
  expect(resumesAlone({ ...rest, waits: 0 })).toBe(false);
  expect(resumesAlone({ ...rest, working: true })).toBe(false);
  expect(resumesAlone({ ...rest, waiting: true })).toBe(false);
  expect(resumesAlone({ ...rest, limited: true })).toBe(false);
  expect(resumesAlone({ ...rest, state: "interrupted" })).toBe(false);
  // Un outil suivi au seul terminal ne dit pas s'il travaille.
  expect(resumesAlone({ ...rest, working: null, last_activity_ms: 1000 }, 2000)).toBe(false);
  expect(resumesAlone({ ...rest, working: null }, 60_000)).toBe(true);
});
