import { useState } from "react";
import { useChoices } from "@/app/NewSession";
import { readsAssistant } from "@/app/layout";
import { useCan } from "@/app/data";
import { Effort } from "@/features/effort/Effort";
import { resolve, useLaunchOptions, type Picked } from "@/features/effort/choice";
import { useAccounts } from "@/features/tools/signIn";
import { limitOf } from "@/features/usage/advice";
import { accountOf } from "@/features/usage/quotas";
import type { Session } from "@/lib/api";
import { api, useAction, useLink } from "@/lib/server";
import { t } from "@/lib/text";
import { Button, Dialog, FailureNotice, Notice, Select } from "@/ui";
import css from "./chat.module.css";
import type { Recap } from "./Recap";

const text = t.chat.recap;

interface Kept {
  /** Reprise qui a été retouchée : une nouvelle repart de son propre texte. */
  at: number | null;
  text: string;
}

const draftKey = (server: string, session: string) => `merja:recap:${server}:${session}`;

/** Ce qui a été retouché survit à la fenêtre fermée et à une ouverture qui échoue. */
function keptText(key: string, recap: Recap): string {
  try {
    const kept = JSON.parse(localStorage.getItem(key) ?? "null") as Kept | null;
    if (kept?.at === (recap.created_at_ms ?? null)) return kept.text;
  } catch {
    // Illisible : le texte reçu fait foi.
  }
  return recap.text ?? "";
}

export function RecapDialog({
  server,
  session,
  recap,
  onClose,
  onOpen,
}: {
  server: string;
  session: Session;
  recap: Recap;
  onClose: () => void;
  onOpen: (session: Session) => void;
}) {
  const key = draftKey(server, session.id);
  const [written, setWritten] = useState(() => keptText(key, recap));
  const write = (next: string) => {
    setWritten(next);
    const kept: Kept = { at: recap.created_at_ms ?? null, text: next };
    localStorage.setItem(key, JSON.stringify(kept));
  };

  const assistants = useCan(server)("chat.assistants");
  const choices = useChoices(server).filter(
    ({ kind, assistant, ready }) =>
      ready && (kind === "claude" || kind === "codex" || (assistants && readsAssistant(assistant))),
  );
  const accounts = useAccounts(server).data?.accounts;
  const account = accountOf(session, accounts)?.id;
  const current =
    choices.find(
      (choice) =>
        choice.kind === session.kind &&
        choice.assistant === (session.assistant ?? undefined) &&
        (choice.account === undefined || choice.account === account),
    ) ?? choices[0];
  const [picked, setPicked] = useState<string>();
  const chosen = choices.find((choice) => choice.key === picked) ?? current;
  const own = chosen?.key === current?.key;

  // La session neuve part comme l'actuelle ; changer d'outil efface modèle et réflexion.
  const [pick, setPick] = useState<Picked>({
    model: session.model ?? undefined,
    effort: session.effort ?? undefined,
  });
  const { options, usual } = useLaunchOptions(
    server,
    chosen && {
      kind: chosen.kind,
      assistant: chosen.assistant,
      account: chosen.account,
      cwd: session.cwd,
      model: pick.model,
      text: "",
    },
  );
  // Le modèle de la dernière réponse n'est pas toujours proposé au lancement.
  const model = options?.models.some(({ id }) => id === pick.model) ? pick.model : undefined;

  const limited = session.limited === true && own;
  const spare = limited
    ? choices.find(
        ({ key: other, limits }) =>
          other !== current?.key && !(limits && limitOf(limits.reading, limits.refused)),
      )
    : undefined;

  const choose = (next: string) => {
    if (next === chosen?.key) return;
    setPicked(next);
    setPick(
      next === current?.key
        ? { model: session.model ?? undefined, effort: session.effort ?? undefined }
        : {},
    );
  };

  const offline = useLink(server).state !== "online";
  const start = useAction(async () => {
    if (!chosen) return;
    const effort = resolve(options?.effort, pick.effort).sent;
    // Le mode de permission n'a de sens que pour le même outil.
    const mode =
      chosen.kind === session.kind && chosen.assistant === (session.assistant ?? undefined)
        ? session.permission_mode
        : undefined;
    const next = await api<Session>(server, "POST", "/v1/sessions", {
      kind: chosen.kind,
      assistant: chosen.assistant ?? null,
      cwd: session.cwd,
      copy: null,
      team: false,
      account_id: chosen.account ?? null,
      prompt: written.trim(),
      continues: session.id,
      ...(mode && { permission_mode: mode }),
      ...(model && { model }),
      ...(effort && { effort }),
    });
    localStorage.removeItem(key);
    onClose();
    onOpen(next);
  });

  return (
    <Dialog
      open
      wide
      onClose={onClose}
      title={text.reviewTitle}
      footer={
        <>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button
            variant="primary"
            busy={start.isPending}
            disabled={offline || !chosen || !written.trim()}
            onClick={() => start.mutate(undefined)}
          >
            {t.shell.session.open}
          </Button>
        </>
      }
    >
      <div className={css.review}>
        {recap.source === "merja" && <p className={css.faint}>{text.byMerja}</p>}
        <textarea
          aria-label={text.field}
          rows={9}
          value={written}
          onChange={(event) => write(event.target.value)}
        />
        {spare && (
          <Notice
            tone="warn"
            title={text.limited}
            action={<Button onClick={() => choose(spare.key)}>{text.take}</Button>}
          >
            {text.spare(spare.name)}
          </Notice>
        )}
        <Select label={text.tool} value={chosen?.key ?? ""} onChange={choose}>
          {choices.map((choice) => (
            <option key={choice.key} value={choice.key}>
              {choice.name}
            </option>
          ))}
        </Select>
        {chosen && !own && <p role="status">{text.sentTo(chosen.name)}</p>}
        {chosen && (
          <Effort
            key={chosen.key}
            options={options}
            usual={usual}
            tool={chosen.name}
            picked={{ model, effort: pick.effort }}
            onChange={setPick}
            withModel
          />
        )}
        <p className={css.faint}>
          {text.folder} <code>{session.cwd}</code>. {text.untouched}
        </p>
        {start.error && <FailureNotice failure={start.error} />}
      </div>
    </Dialog>
  );
}
