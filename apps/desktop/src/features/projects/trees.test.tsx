import { QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test } from "vitest";
import type { Project, Schemas } from "@/lib/api";
import { client, handle } from "@/lib/server";
import { setTransport, type Transport } from "@/lib/transport";
import { Copies } from "./Copies";
import { naming, useNames, type Tree } from "./trees";

const HOME = "/home/camille";
const project = { id: "p1", name: "site", path: `${HOME}/site` } as Project;
const tree = (path: string, more: Partial<Tree> = {}): Tree => ({
  path: `${HOME}/${path}`,
  branch: path.split("/").at(-1)!,
  main: false,
  sessions: [],
  ...more,
});

afterEach(() => {
  cleanup();
  client.clear();
});

test("un nom vaut pour son dossier de travail, pas pour ses voisins ni pour ceux qu'il contient", () => {
  const names = naming([
    tree("site", { main: true, name: "En ligne" }),
    tree("site/.copies/essai"),
    tree("copies/menu", { name: "Menu d’hiver", sessions: ["lien"] }),
  ]);
  expect(names.folder(`${HOME}/site`)).toBe("En ligne");
  expect(names.folder(`${HOME}/site/src/pages`)).toBe("En ligne");
  expect(names.folder(`${HOME}/site-2`)).toBeUndefined();
  expect(names.folder(`${HOME}/site/.copies/essai/src`)).toBeUndefined();
  expect(names.session({ id: "a", cwd: `${HOME}/copies/menu/src` })).toBe("Menu d’hiver");
  // Ouverte par un lien symbolique : seul l'agent sait où elle travaille.
  expect(names.session({ id: "lien", cwd: `${HOME}/raccourci` })).toBe("Menu d’hiver");
});

/** Un agent qui garde les noms, et prévient quand ils changent. */
function agent(trees: Tree[], capabilities = ["projects.worktrees", "projects.labels"]) {
  const world = { trees, asked: [] as string[], written: [] as unknown[], refuses: false };
  const changed = () =>
    act(() =>
      handle({ type: "agent", server: "s", event: { type: "changed", topic: "projects" } }),
    );
  setTransport({
    call: (_: string, args: { method: string; path: string; body?: Schemas["WorktreeLabel"] }) => {
      if (args.method === "PUT") {
        if (world.refuses) return Promise.reject(Object.assign(new Error(), { code: "offline" }));
        const path = new URLSearchParams(args.path.split("?")[1]).get("path");
        world.written.push({ path, ...args.body });
        world.trees = world.trees.map((one) =>
          one.path === path ? { ...one, name: null, note: null, ...args.body } : one,
        );
        changed();
        return Promise.resolve(null);
      }
      world.asked.push(args.path);
      const replies: Record<string, unknown> = {
        "/v1/health": { capabilities },
        "/v1/projects": [project, { ...project, id: "p2", path: `${HOME}/autre` }],
        "/v1/sessions": [],
        "/v1/projects/p1/worktrees": { worktrees: world.trees },
      };
      return Promise.resolve(replies[args.path] ?? null);
    },
  } as unknown as Transport);
  act(() => handle({ type: "link", server: "s", status: { state: "online", via: "tunnel" } }));
  return Object.assign(world, { changed });
}

const apps = {
  list: [],
  open: () => undefined,
  opening: undefined,
  error: null,
  reset: () => undefined,
};

function Shown({ list }: { list: Schemas["Worktree"][] }) {
  const names = useNames("s", ["p1"]);
  return (
    <Copies
      server="s"
      project={project}
      list={list}
      names={names}
      apps={apps}
      onReview={() => undefined}
    />
  );
}

const show = (trees: Tree[]) =>
  render(
    <QueryClientProvider client={client}>
      <Shown list={trees.map(({ path, branch, main }) => ({ path, branch: branch!, main }))} />
    </QueryClientProvider>,
  );

const menu = async (name: string, item: string) => {
  await userEvent.click(await screen.findByRole("button", { name: `Actions de la copie ${name}` }));
  await userEvent.click(await screen.findByRole("menuitem", { name: item }));
};

test("nommer une copie n'écrase pas la note écrite ailleurs pendant ce temps", async () => {
  const trees = [tree("site", { main: true }), tree("copies/menu", { note: "ancienne" })];
  const world = agent(trees);
  show(trees);
  await menu("menu", "Nom et note");
  const dialog = await screen.findByRole("dialog", { name: "Nom et note de « menu »" });
  await userEvent.type(within(dialog).getByLabelText("Nom"), "Carte d’hiver");

  world.trees = world.trees.map((one) => (one.main ? one : { ...one, note: "nouvelle" }));
  world.changed();
  await expect
    .poll(() => within(dialog).getByLabelText<HTMLTextAreaElement>("Note").value)
    .toBe("nouvelle");
  await userEvent.click(within(dialog).getByRole("button", { name: "Enregistrer" }));

  expect(await screen.findByText("Carte d’hiver")).toBeTruthy();
  expect(world.written).toEqual([
    { path: `${HOME}/copies/menu`, name: "Carte d’hiver", note: "nouvelle" },
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("revenir au nom automatique garde la note, et un refus se voit", async () => {
  const trees = [
    tree("site", { main: true }),
    tree("copies/menu", { name: "Carte", note: "à relire" }),
  ];
  const world = agent(trees);
  show(trees);
  world.refuses = true;
  await menu("Carte", "Revenir au nom automatique");
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.getByText("Carte")).toBeTruthy();

  world.refuses = false;
  await menu("Carte", "Revenir au nom automatique");
  expect(await screen.findByRole("button", { name: "Actions de la copie menu" })).toBeTruthy();
  expect(world.written).toEqual([{ path: `${HOME}/copies/menu`, name: null, note: "à relire" }]);
  expect(screen.getByText("à relire")).toBeTruthy();
});

test("sans la capacité, rien n'est demandé ; avec, seuls les projets utiles le sont", async () => {
  const trees = [tree("site", { main: true }), tree("copies/menu")];
  const old = agent(trees, []);
  show(trees);
  await expect.poll(() => old.asked).toContain("/v1/projects");
  expect(await screen.findByText("menu")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /^Actions/ })).toBeNull();
  expect(old.asked.filter((path) => path.endsWith("/worktrees"))).toEqual([]);

  cleanup();
  client.clear();
  const recent = agent(trees);
  show(trees);
  await screen.findByRole("button", { name: "Actions de la copie menu" });
  await expect.poll(() => recent.asked).toContain("/v1/projects/p1/worktrees");
  expect(recent.asked).not.toContain("/v1/projects/p2/worktrees");
});
