import { useEffect } from "react";
import { useCan } from "@/app/data";
import { isVisitor, toolOf } from "@/app/layout";
import { useAccounts } from "@/features/tools/signIn";
import type { Account, Schemas, Session } from "@/lib/api";
import { percent, when } from "@/lib/format";
import { api, useApi } from "@/lib/server";
import { t } from "@/lib/text";
import { advise, rank, readingOf, type Advice, type Candidate } from "./advice";
import { useNow } from "./data";

/**
 * Compte dont une session se sert : le sien, sinon celui par défaut de l'outil. D'un agent lancé à la
 * main, seul le compte que Merja reconnaît est connu.
 */
export function accountOf(session: Session, accounts: Account[] | undefined) {
  const visitor = isVisitor(session);
  const id = visitor ? session.agent?.account_id : session.account_id;
  return accounts?.find((account) =>
    id ? account.id === id : !visitor && account.tool === toolOf(session) && account.default,
  );
}

/**
 * Nom d'un compte à côté des autres du même outil. Celui d'origine porte le nom de l'outil lui-même,
 * tant qu'il n'a pas été renommé.
 */
export const nameOf = (account: Account) =>
  account.default && account.label === t.shell.session.kinds[account.tool]
    ? t.usage.quota.main
    : account.label;

/** Pourquoi ce compte est conseillé, en une phrase. */
export function why({ reason, only }: Advice, now: number): string {
  const words = t.usage.quota;
  if (reason.kind === "blocked") {
    return words.blocked(reason.resetsAt === null ? undefined : when(reason.resetsAt, now));
  }
  if (reason.kind === "expiring") {
    const minutes = Math.ceil((reason.resetsAt - now) / 60_000);
    return words.expiring(words.spans[reason.window], minutes, percent(reason.rest));
  }
  if (only) return words.others;
  if (reason.kind === "unknown") return words.noLimits;
  return words[reason.kind](percent(reason.rest));
}

/**
 * Les comptes du serveur, ce qui reste à chacun et le compte à conseiller. `fresh` relit les limites à
 * l'ouverture, là où un choix en dépend.
 */
export function useQuotas(server: string, fresh = false) {
  const accounts = useAccounts(server).data?.accounts;
  const usage = useApi<Schemas["Usage"]>(server, "usage", "/v1/usage?days=30");
  const sessions = useApi<Session[]>(server, "sessions", "/v1/sessions").data;
  const now = useNow();

  // Une première lecture sans rien trouver ne produit aucun événement : on redemande.
  const { refetch, dataUpdatedAt } = usage;
  const indexing = usage.data?.indexing ?? false;
  useEffect(() => {
    if (!indexing) return;
    const timer = setTimeout(() => void refetch({ cancelRefetch: false }), 3000);
    return () => clearTimeout(timer);
  }, [indexing, refetch, dataUpdatedAt]);

  useEffect(() => {
    if (fresh) void refetch({ cancelRefetch: false });
  }, [fresh, refetch]);
  // Demande aux comptes leurs limites du moment ; un événement d'usage dit quand elles sont là.
  const ask = useCan(server)("usage.limits") && fresh;
  useEffect(() => {
    if (ask) api(server, "POST", "/v1/usage/limits").catch(() => undefined);
  }, [ask, server]);

  const usageOf = (id: string) => usage.data?.accounts.find((entry) => entry.account_id === id);
  const refused = new Set(
    sessions
      ?.filter((session) => session.limited)
      .map((session) => accountOf(session, accounts)?.id),
  );
  const candidates = (tool: string): Candidate[] =>
    (accounts ?? [])
      .filter((account) => account.tool === tool)
      .map(({ id, default: main, login }) => ({
        id,
        default: main,
        login,
        usage: usageOf(id),
        refused: refused.has(id),
      }));

  return {
    accounts,
    now,
    reading: (id: string) => readingOf(usageOf(id), now),
    refused: (id: string) => refused.has(id),
    advice: (tool: string): Advice | undefined => advise(candidates(tool), now),
    /** Place d'un compte dans le conseil. Les déconnectés ferment la liste. */
    order: (tool: string) => {
      const ranked = rank(candidates(tool), now).map((advice) => advice.accountId);
      return (id: string) => {
        const at = ranked.indexOf(id);
        return at < 0 ? ranked.length : at;
      };
    },
    /** Les autres comptes connectés du même outil, le meilleur en premier. */
    others: (tool: string, current: string | undefined): Advice[] =>
      rank(
        candidates(tool).filter((account) => account.id !== current),
        now,
      ),
  };
}

export type Quotas = ReturnType<typeof useQuotas>;
