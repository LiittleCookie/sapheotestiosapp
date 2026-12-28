import { Check } from "@phosphor-icons/react";
import { useState } from "react";
import type { Schemas, Session } from "@/lib/api";
import { api, client, useAction, useApi } from "@/lib/server";
import { t } from "@/lib/text";
import { Button, FailureNotice, Popover, Spinner } from "@/ui";
import { levelName, stepOf } from "./choice";
import css from "./effort.module.css";

const text = t.effort;

/** Le niveau réel d'une session ouverte, près de la saisie. Il s'y change. */
export function SessionEffort({
  server,
  session,
  tool,
  busy,
  className,
}: {
  server: string;
  session: Session;
  tool: string;
  busy: boolean;
  className: string;
}) {
  const current = session.effort;
  if (!current) return null;
  return (
    <Popover
      label={text.title}
      className={css.popover}
      trigger={
        <Button className={className}>
          {text.pill(levelName({ id: current, step: stepOf(current) }))}
        </Button>
      }
    >
      {(close) => (
        <Levels server={server} session={session.id} tool={tool} busy={busy} close={close} />
      )}
    </Popover>
  );
}

function Levels({
  server,
  session,
  tool,
  busy,
  close,
}: {
  server: string;
  session: string;
  tool: string;
  busy: boolean;
  close: () => void;
}) {
  const path = `/v1/sessions/${session}/effort`;
  // Relu à chaque ouverture : il se change aussi depuis le terminal.
  const known = useApi<Schemas["SessionEffort"]>(server, "sessions", path, {
    refetchOnMount: "always",
  });
  /** Niveau qui attend un accord : il deviendrait aussi le réglage de l'outil. */
  const [asked, setAsked] = useState<string>();
  const change = useAction(async (wanted: Schemas["SetEffort"]) => {
    await api(server, "POST", path, wanted);
    await client.invalidateQueries({ queryKey: [server, "sessions"] });
    close();
  });
  const effort = known.data;
  if (!effort) {
    return (
      <div className={css.menu}>
        {known.error ? (
          <FailureNotice failure={known.error} />
        ) : (
          <p role="status">
            <Spinner /> {text.reading}
          </p>
        )}
      </div>
    );
  }
  const waiting = effort.levels.find(({ id }) => id === asked);
  const pick = (level: string) => {
    if (level === effort.current) close();
    else if (effort.scope === "default") setAsked(level);
    else change.mutate({ level, as_default: false });
  };
  return (
    <div className={css.menu}>
      <strong>{text.title}</strong>
      {effort.cache === "lost" && <p>{text.lost}</p>}
      {waiting ? (
        <>
          <p role="alert">
            {levelName(waiting)}. {text.keep(tool)}
          </p>
          <div className={css.confirm}>
            <Button onClick={() => setAsked(undefined)}>{t.common.cancel}</Button>
            <Button
              variant="primary"
              autoFocus
              busy={change.isPending}
              disabled={busy}
              onClick={() => change.mutate({ level: waiting.id, as_default: true })}
            >
              {text.change}
            </Button>
          </div>
        </>
      ) : (
        <ul>
          {effort.levels.map((level) => (
            <li key={level.id}>
              <button
                type="button"
                aria-current={level.id === effort.current || undefined}
                disabled={busy || change.isPending}
                onClick={() => pick(level.id)}
              >
                <span>{levelName(level)}</span>
                {level.step && <small>({level.id})</small>}
                {change.isPending && change.variables.level === level.id ? (
                  <Spinner />
                ) : (
                  level.id === effort.current && <Check size={14} aria-hidden="true" />
                )}
              </button>
            </li>
          ))}
        </ul>
      )}
      {busy && <p>{text.busy}</p>}
      {change.error && <FailureNotice failure={change.error} />}
    </div>
  );
}
