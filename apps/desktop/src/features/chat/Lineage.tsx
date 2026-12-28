import { useApi } from "@/lib/server";
import { labelOf } from "@/app/layout";
import type { Session } from "@/lib/api";
import { t } from "@/lib/text";
import { Button } from "@/ui";
import css from "./chat.module.css";

const text = t.chat.recap;

/** D'où vient la conversation, et où elle continue. Une session fermée n'a plus de lien. */
export function Lineage({
  server,
  session,
  onOpen,
}: {
  server: string;
  session: Session;
  onOpen: (session: Session) => void;
}) {
  const sessions = useApi<Session[]>(server, "sessions", "/v1/sessions").data ?? [];
  const links = [
    ...sessions.filter(({ id }) => id === session.continues).map((other) => [other, text.from]),
    ...sessions
      .filter(({ continues }) => continues === session.id)
      .map((other) => [other, text.into]),
  ] as [Session, (name: string) => string][];
  if (!links.length) return null;
  return (
    <p className={css.lineage}>
      {links.map(([other, phrase]) => (
        <Button key={other.id} variant="plain" onClick={() => onOpen(other)}>
          {phrase(labelOf(other))}
        </Button>
      ))}
    </p>
  );
}
