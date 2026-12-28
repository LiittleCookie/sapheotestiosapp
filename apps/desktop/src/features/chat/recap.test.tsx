import { QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { resumesAlone } from "@/app/layout";
import type { Session } from "@/lib/api";
import { client, handle } from "@/lib/server";
import { Failure, setTransport, type Transport } from "@/lib/transport";
import { RecapDialog } from "./RecapDialog";
import { TopicCard } from "./Topic";

const session = (more: Partial<Session> = {}): Session => ({
  id: "one",
  name: "atelier",
  kind: "claude",
  account_id: "perso",
  cwd: "/home/demo/atelier",
  cols: 80,
  rows: 24,
  created_at_ms: 0,
  state: "running",
  viewers: 0,
  ...more,
});

const account = (id: string, label: string, main: boolean) => ({
  id,
  label,
  tool: "claude",
  default: main,
  config_dir: `/home/demo/.${id}`,
  login: "signed_in",
});

let posted: { path: string; body: unknown }[] = [];
let refused = true;

beforeEach(() => {
  posted = [];
  refused = true;
  localStorage.clear();
  act(() => handle({ type: "link", server: "s", status: { state: "online", via: "tunnel" } }));
  const replies: Record<string, unknown> = {
    "/v1/health": { capabilities: ["sessions.recap", "sessions.topic"] },
    "/v1/tools": [
      { id: "claude", installed: true },
      { id: "codex", installed: true },
    ],
    "/v1/assistants": [],
    "/v1/accounts": {
      accounts: [account("perso", "Perso", true), account("travail", "Travail", false)],
      detected: [],
    },
    "/v1/usage?days=30": { accounts: [], sessions: [], indexing: false },
    "/v1/sessions": [],
    "/v1/sessions/one/topic": {
      topic: {
        title: "La facture",
        request: "Voir [ceci](https://exemple.test)",
        created_at_ms: 1,
      },
    },
  };
  setTransport({
    call: (_: string, args: { method: string; path: string; body?: unknown }) => {
      if (args.method === "GET") return Promise.resolve(replies[args.path]);
      posted.push({ path: args.path, body: args.body });
      if (args.path === "/v1/sessions") {
        return refused
          ? Promise.reject(new Failure("unreachable"))
          : Promise.resolve(session({ id: "two", continues: "one" }));
      }
      if (args.path.endsWith("/topic")) {
        return Promise.resolve({ session: session({ id: "three" }) });
      }
      return Promise.resolve({});
    },
  } as unknown as Transport);
});

afterEach(() => {
  cleanup();
  client.clear();
});

const shown = (node: ReactNode) =>
  render(<QueryClientProvider client={client}>{node}</QueryClientProvider>);

const recap = {
  state: "ready" as const,
  source: "agent" as const,
  text: "But : finir",
  created_at_ms: 5,
};

test("le texte retouché survit à une ouverture qui échoue, et part avec l'origine", async () => {
  const user = userEvent.setup();
  const opened = vi.fn();
  const dialog = () => (
    <RecapDialog
      server="s"
      session={session({ permission_mode: "plan" })}
      recap={recap}
      onClose={vi.fn()}
      onOpen={opened}
    />
  );
  const view = shown(dialog());
  await screen.findByRole("option", { name: /Perso/ });
  await user.type(screen.getByRole("textbox", { name: "Texte de la reprise" }), " demain");
  await user.click(screen.getByRole("button", { name: "Ouvrir la session" }));
  await screen.findByRole("alert");

  view.unmount();
  shown(dialog());
  await screen.findByRole("option", { name: /Perso/ });
  expect(screen.getByRole("textbox", { name: "Texte de la reprise" })).toHaveProperty(
    "value",
    "But : finir demain",
  );
  refused = false;
  await user.click(screen.getByRole("button", { name: "Ouvrir la session" }));
  await waitFor(() => expect(opened).toHaveBeenCalled());
  expect(posted.at(-1)?.body).toMatchObject({
    kind: "claude",
    account_id: "perso",
    cwd: "/home/demo/atelier",
    prompt: "But : finir demain",
    continues: "one",
    permission_mode: "plan",
  });
});

test("limite atteinte : un autre compte est proposé, jamais choisi d'office", async () => {
  const user = userEvent.setup();
  shown(
    <RecapDialog
      server="s"
      session={session({ limited: true, permission_mode: "plan" })}
      recap={recap}
      onClose={vi.fn()}
      onOpen={vi.fn()}
    />,
  );
  await screen.findByText("Claude Code, Travail est disponible.");
  const tool = screen.getByRole<HTMLSelectElement>("combobox", { name: "Ouvrir avec" });
  expect(tool.value).toBe("perso");
  expect(screen.queryByText(/Ce texte sera envoyé/)).toBeNull();
  await user.click(screen.getByRole("button", { name: "Le choisir" }));
  expect(tool.value).toBe("travail");
  screen.getByText("Ce texte sera envoyé à Claude Code, Travail.");

  // Un autre outil ne reprend pas le mode de permission de celui-ci.
  await user.selectOptions(tool, "codex");
  refused = false;
  await user.click(screen.getByRole("button", { name: "Ouvrir la session" }));
  await waitFor(() => expect(posted).toHaveLength(1));
  expect(posted[0]?.body).toMatchObject({ kind: "codex" });
  expect(posted[0]?.body).not.toHaveProperty("permission_mode");
});

test("changement de sujet : texte tel quel, et la carte reste si la copie échoue", async () => {
  const user = userEvent.setup();
  const opened = vi.fn();
  shown(<TopicCard server="s" session={session({ topic: true })} onOpen={opened} />);
  await screen.findByText("Voir [ceci](https://exemple.test)");
  expect(screen.queryByRole("link")).toBeNull();

  const write = vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("refus"));
  await user.click(screen.getByRole("button", { name: "Copier" }));
  await screen.findByRole("alert");
  expect(posted).toEqual([]);
  screen.getByRole("heading", { name: "La facture" });

  write.mockRestore();
  await user.click(screen.getByRole("button", { name: "Ouvrir une nouvelle session" }));
  await waitFor(() => expect(opened).toHaveBeenCalled());
  expect(posted).toEqual([{ path: "/v1/sessions/one/topic", body: { action: "open" } }]);
});

test("un sujet en attente vous attend : la session ne reprendra pas seule", () => {
  expect(resumesAlone(session({ waits: 1, working: false }))).toBe(true);
  expect(resumesAlone(session({ waits: 1, working: false, topic: true }))).toBe(false);
});
