import { expect, test } from "vitest";
import type { Account, Schemas, Session } from "@/lib/api";
import { amountOf, cutsWith, noteOf, shown, unused, usual, weighed, type Weight } from "./weights";

const item = (name: string, more: Partial<Schemas["WeightItem"]> = {}): Schemas["WeightItem"] => ({
  name,
  amount: { tokens: 500, source: "measured" },
  path: null,
  off: false,
  can_cut: true,
  used: null,
  advice: null,
  ...more,
});
const part = (
  kind: Schemas["WeightKind"],
  tokens: number | null,
  items: Schemas["WeightItem"][] = [],
): Schemas["WeightPart"] => ({
  kind,
  amount: tokens === null ? null : { tokens, source: "estimated" },
  items,
});
const weight = (parts: Schemas["WeightPart"][]): Weight => ({
  tool: "claude",
  account_id: "claude",
  state: "ready",
  total: null,
  first: null,
  sessions: 12,
  measured_at_ms: 1,
  parts,
});

test("une coupure garde toutes les autres", () => {
  const known = weight([
    part("mcp", 900, [item("figma"), item("notes", { off: true })]),
    part("skills", 500, [item("figma", { off: true })]),
  ]);
  expect(cutsWith(known, "mcp", "figma", true)).toEqual({
    mcp: ["notes", "figma"],
    skills: ["figma"],
  });
  expect(cutsWith(known, "mcp", "notes", false)).toEqual({ mcp: [], skills: ["figma"] });
});

test("ce qui est inconnu ou estimé se lit comme tel", () => {
  expect(amountOf(null)).toBe("inconnu");
  expect(amountOf({ tokens: 500, source: "measured" })).toBe("500");
  expect(amountOf({ tokens: 500, source: "estimated" })).toBe("environ 500");
});

test("une part vide disparaît, sauf si tout y est coupé", () => {
  const parts = shown(
    weight([
      part("system", 0),
      part("tools", null),
      part("instructions", 40),
      part("skills", 0, [item("a", { off: true })]),
      part("mcp", null, [item("b", { amount: null })]),
      part("other", 90),
    ]),
  );
  expect(parts.map(({ kind }) => kind)).toEqual(["instructions", "skills", "mcp", "other"]);
});

test("rien n'est conseillé pour ce qui est déjà coupé ou ne se coupe pas", () => {
  const never = { advice: "never_used", used: 0 } as const;
  const known = weight([
    part("mcp", 900, [
      item("a", never),
      item("b", { ...never, off: true }),
      item("c", { ...never, can_cut: false }),
      item("d", { ...never, amount: { tokens: 4000, source: "measured" } }),
      item("e"),
    ]),
  ]);
  expect(unused(known).map((one) => one.item.name)).toEqual(["d", "a"]);
  expect(noteOf(item("a", never), 12)).toBe("Jamais utilisé en 12 sessions");
  expect(noteOf(item("a"), 12)).toBeUndefined();
  expect(noteOf(item("a", { ...never, can_cut: false }), 12)).toBeUndefined();
});

test("seuls les comptes connectés et les outils qui se pèsent sont proposés", () => {
  const account = (id: string, tool: "claude" | "codex", label: string, login: string) =>
    ({ id, tool, label, login }) as Account;
  const choices = weighed(
    [
      account("claude", "claude", "Claude Code", "logged_in"),
      account("pro", "claude", "Pro", "logged_in"),
      account("codex", "codex", "Codex", "logged_out"),
    ],
    [
      { id: "vibe", name: "Mistral Vibe", installed: true, weighs: true },
      { id: "gemini", name: "Gemini CLI", installed: true },
      { id: "autre", name: "Autre", installed: false, weighs: true },
    ] as Schemas["Assistant"][],
  );
  expect(choices.map(({ name }) => name)).toEqual([
    "Claude Code",
    "Claude Code, Pro",
    "Mistral Vibe",
  ]);
  const session = (more: object) => more as Session;
  expect(usual(choices, [])?.key).toBe("claude:claude");
  expect(
    usual(choices, [
      session({ kind: "claude", account_id: "pro", last_activity_ms: 5 }),
      session({ kind: "assistant", assistant: "vibe", last_activity_ms: 9 }),
    ])?.key,
  ).toBe("vibe");
});
