import { Hourglass, X } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { useCan } from "@/app/data";
import { isVisitor, talkOf } from "@/app/layout";
import type { Schemas, Session } from "@/lib/api";
import { api, onChat, useAction, useLink } from "@/lib/server";
import { t } from "@/lib/text";
import type { Failure } from "@/lib/transport";
import { Button, FailureNotice, IconButton } from "@/ui";
import css from "./chat.module.css";

const text = t.chat.recap;

export type Recap = Schemas["Recap"];
type Source = Schemas["RecapSource"];

/** Sous « sessions » : les événements qui relisent la liste relisent aussi la reprise. */
export const recapKey = (server: string, session: string) => [server, "sessions", "recap", session];

export const askRecap = (server: string, session: string, source: Source | null = null) =>
  api<Recap>(server, "POST", `/v1/sessions/${session}/recap`, { source });

/** Une reprise se demande à une conversation que Merja tient, avec un agent qui sait l'écrire. */
export function useContinuable(server: string) {
  const known = useCan(server)("sessions.recap");
  const assistants = useCan(server)("chat.assistants");
  return (session: Session) =>
    known && !isVisitor(session) && talkOf(session, assistants) === "available";
}

/** La reprise d'une session : demandée, attendue, puis relue. */
export function useRecap(server: string, session: Session) {
  const client = useQueryClient();
  const { id } = session;
  const possible = useContinuable(server)(session);
  const online = useLink(server).state === "online";
  const key = recapKey(server, id);
  const kept = client.getQueryData<Recap>(key);
  const enabled = possible && online && (session.recap === true || kept !== undefined);
  const { data, refetch } = useQuery<Recap, Failure>({
    queryKey: key,
    queryFn: () => api<Recap>(server, "GET", `/v1/sessions/${id}/recap`),
    enabled,
    // La liste des sessions dit qu'il y a une reprise : ce qu'on gardait peut dater.
    staleTime: 0,
  });
  const writing = data?.state === "writing";
  useEffect(() => {
    if (!writing || !enabled) return;
    return onChat((from, changed) => {
      if (from === server && (!changed || changed === id)) void refetch({ cancelRefetch: false });
    });
  }, [writing, enabled, server, id, refetch]);

  const put = async (recap: Recap) => {
    await client.cancelQueries({ queryKey: key });
    client.setQueryData(key, recap);
  };
  const ask = useAction(async (source: Source | null) => put(await askRecap(server, id, source)));
  const forget = useAction(async () => {
    await api(server, "DELETE", `/v1/sessions/${id}/recap`);
    await put({ state: "none" });
  });

  return {
    possible,
    recap: possible && data && data.state !== "none" ? data : undefined,
    ask,
    forget,
    put,
  };
}

export type Recapping = ReturnType<typeof useRecap>;

/** Où en est la reprise, au-dessus de la saisie, comme ce que Merja surveille. */
export function RecapLine({
  recapping,
  queued,
  onReview,
}: {
  recapping: Recapping;
  /** La demande de reprise attend la fin du tour en cours. */
  queued: boolean;
  onReview: () => void;
}) {
  const { recap, ask, forget } = recapping;
  const failed = recap?.state === "failed";
  const failure = ask.error ?? forget.error;
  if (!recap && !failure) return null;
  return (
    <section className={`${css.queue} ${css.recap}`} aria-label={text.title}>
      {failure && <FailureNotice failure={failure} />}
      <header>
        <p data-tone={failed || !recap ? "warn" : undefined} role="status">
          <Hourglass size={14} aria-hidden="true" />
          {recap?.state === "writing"
            ? queued
              ? text.later
              : text.writing
            : recap?.state === "ready"
              ? text.ready
              : text.failed}
        </p>
        {recap?.state === "writing" && (
          <Button variant="plain" busy={forget.isPending} onClick={() => forget.mutate(undefined)}>
            {t.common.cancel}
          </Button>
        )}
        {recap?.state === "ready" && (
          <>
            <Button variant="primary" onClick={onReview}>
              {text.review}
            </Button>
            <IconButton
              label={text.forget}
              side="top"
              busy={forget.isPending}
              onClick={() => forget.mutate(undefined)}
            >
              <X size={15} />
            </IconButton>
          </>
        )}
        {(failed || !recap) && (
          <>
            <Button busy={ask.isPending} onClick={() => ask.mutate(null)}>
              {t.common.retry}
            </Button>
            <Button variant="plain" onClick={() => ask.mutate("merja")}>
              {text.without}
            </Button>
          </>
        )}
      </header>
    </section>
  );
}
