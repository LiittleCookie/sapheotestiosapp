import { ChatCircle, TerminalWindow } from "@phosphor-icons/react";
import { useId } from "react";
import { t } from "@/lib/text";
import { IconButton } from "@/ui";
import { Drop } from "@/ui/Water";
import type { Mode, Talk } from "./layout";
import css from "./shell.module.css";

const text = t.shell.session;

/**
 * Conversation ou terminal. Une conversation impossible reste à sa place, grisée : l'option garde le
 * focus et dit pourquoi.
 */
export function Modes({
  mode,
  talk,
  onMode,
}: {
  mode: Mode;
  talk: Talk;
  onMode: (mode: Mode) => void;
}) {
  const reason = useId();
  const why = talk === "available" ? undefined : text.noChat[talk];
  return (
    <div className={`glass ${css.tools} ${css.modes}`} role="radiogroup" aria-label={text.mode}>
      <Drop selector="[aria-checked=true]" />
      {(["chat", "terminal"] as Mode[]).map((option) => {
        const off = option === "chat" && why !== undefined;
        return (
          <IconButton
            key={option}
            label={text.modes[option]}
            hint={off ? why : undefined}
            combo={option === mode || why ? undefined : "mod+j"}
            role="radio"
            aria-checked={option === mode}
            aria-disabled={off || undefined}
            aria-describedby={off ? reason : undefined}
            onClick={() => !off && onMode(option)}
          >
            {option === "chat" ? <ChatCircle size={17} /> : <TerminalWindow size={17} />}
          </IconButton>
        );
      })}
      {why && (
        <span id={reason} className="visually-hidden">
          {why}
        </span>
      )}
    </div>
  );
}
