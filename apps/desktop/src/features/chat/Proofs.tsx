import { Check, CircleDashed, XCircle } from "@phosphor-icons/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useCan } from "@/app/data";
import { talkOf } from "@/app/layout";
import type { Chat, Schemas, Session } from "@/lib/api";
import { moment } from "@/lib/format";
import { api, useAction, useLink } from "@/lib/server";
import { t } from "@/lib/text";
import type { Failure } from "@/lib/transport";
import { Button, Dialog, FailureNotice } from "@/ui";
import css from "./chat.module.css";
import { countsOf, noteOf, runnable, toneOf, wordsOf, type Proof, type Tone } from "./proofWords";

const text = t.chat.proofs;

const ICONS = { passed: Check, failed: XCircle, other: CircleDashed } satisfies Record<
  Tone,
  unknown
>;

/**
 * La preuve de fin, lue quand l'outil a rendu la main. `quiet` : rien en route ni en attente de
 * réponse.
 */
export function useProofs(
  server: string,
  session: Session,
  chat: Chat | undefined,
  quiet: boolean,
) {
  const client = useQueryClient();
  const known = useCan(server)("sessions.proofs");
  const assistants = useCan(server)("chat.assistants");
  const online = useLink(server).state === "online";
  const enabled =
    known &&
    online &&
    quiet &&
    chat !== undefined &&
    !chat.busy &&
    talkOf(session, assistants) === "available";
  const key = [server, "proofs", session.id];
  const { data, error, refetch } = useQuery<Schemas["Proofs"], Failure>({
    queryKey: key,
    queryFn: () => api(server, "GET", `/v1/sessions/${session.id}/proofs`),
    enabled,
    // Ce qu'on gardait peut précéder une modification : rien n'est resservi d'un écran à l'autre.
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });

  // Un tour commence : l'ancienne preuve ne doit pas reparaître à sa fin.
  const busy = chat?.busy === true;
  useEffect(() => {
    if (busy) client.removeQueries({ queryKey: [server, "proofs", session.id] });
  }, [busy, client, server, session.id]);

  // La conversation a changé alors que l'outil est au repos. La première lecture part d'elle-même.
  const changed = chat && `${chat.epoch}:${chat.revision}`;
  const seen = useRef(changed);
  useEffect(() => {
    if (seen.current === changed) return;
    const first = seen.current === undefined;
    seen.current = changed;
    if (enabled && !first) void refetch();
  }, [changed, enabled, refetch]);

  useEffect(() => {
    if (!enabled) return;
    const back = () => void refetch({ cancelRefetch: false });
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, [enabled, refetch]);

  // Une lecture manquée ne montre rien.
  return { items: enabled && !error ? (data?.items ?? []) : [], reread: refetch };
}

/** La ligne sous la dernière réponse, et son détail. Rien, pas même une place, s'il n'y a rien. */
export function ProofLine({
  server,
  session,
  chat,
  quiet,
}: {
  server: string;
  session: Session;
  chat: Chat | undefined;
  quiet: boolean;
}) {
  const client = useQueryClient();
  const { items, reread } = useProofs(server, session, chat, quiet);
  const [open, setOpen] = useState(false);
  const run = useAction(async () => {
    try {
      const queue = await api<Schemas["Queue"]>(
        server,
        "POST",
        `/v1/sessions/${session.id}/proofs/run`,
      );
      const key = [server, "queue", session.id];
      await client.cancelQueries({ queryKey: key });
      client.setQueryData(key, queue);
      setOpen(false);
    } catch (failure) {
      if ((failure as Failure).code !== "nothing_to_run") throw failure;
      await reread();
    }
  });
  if (items.length === 0) return null;
  const button = runnable(items) && (
    <Button variant="plain" busy={run.isPending} onClick={() => run.mutate(undefined)}>
      {text.run}
    </Button>
  );
  return (
    <div className={css.proofs}>
      <div>
        <button
          type="button"
          aria-haspopup="dialog"
          aria-label={text.spoken(items.map(wordsOf))}
          onClick={() => setOpen(true)}
        >
          {items.map((item, index) => (
            <span key={item.kind} data-tone={toneOf(item)}>
              <Mark item={item} />
              {wordsOf(item)}
              {index < items.length - 1 && <i aria-hidden="true">·</i>}
            </span>
          ))}
        </button>
        {button && <span className={css.proofsRun}>{button}</span>}
      </div>
      {run.error && !open && <FailureNotice failure={run.error} />}
      {open && (
        <Dialog
          open
          onClose={() => setOpen(false)}
          title={text.title}
          footer={
            <>
              <Button onClick={() => setOpen(false)}>{t.common.close}</Button>
              {button}
            </>
          }
        >
          <ul className={css.proofList}>
            {items.map((item) => (
              <Detail key={item.kind} item={item} />
            ))}
          </ul>
          {run.error && <FailureNotice failure={run.error} />}
        </Dialog>
      )}
    </div>
  );
}

function Mark({ item }: { item: Proof }) {
  const Icon = ICONS[toneOf(item)];
  return <Icon size={14} aria-hidden="true" />;
}

function Detail({ item }: { item: Proof }) {
  const note = noteOf(item);
  const facts = [item.at_ms != null && moment(item.at_ms), countsOf(item)].filter(Boolean);
  return (
    <li data-tone={toneOf(item)}>
      <Mark item={item} />
      <div>
        <p>{wordsOf(item)}</p>
        {note && <p className={css.faint}>{note}</p>}
        {item.label && <code>{item.label}</code>}
        {facts.length > 0 && <p className={css.faint}>{facts.join(" · ")}</p>}
      </div>
    </li>
  );
}
