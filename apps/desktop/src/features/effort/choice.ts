import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useCan } from "@/app/data";
import type { Schemas, SessionKind } from "@/lib/api";
import { api, useLink } from "@/lib/server";
import { t } from "@/lib/text";
import type { Failure } from "@/lib/transport";

export type LaunchOptions = Schemas["LaunchOptions"];
export type LaunchEffort = Schemas["LaunchEffort"];
export type EffortLevel = Schemas["EffortLevel"];
type Step = Schemas["EffortStep"];

const text = t.effort;
const TYPING = 400;

/** Pour le niveau d'une session, que l'agent donne sans sa place. */
const STEPS: Record<string, Step> = {
  off: "off",
  none: "off",
  low: "light",
  medium: "medium",
  high: "strong",
  xhigh: "stronger",
  max: "max",
};
export const stepOf = (id: string): Step | null => STEPS[id] ?? null;

/** Nom clair, sinon le seul nom de l'outil. */
export const levelName = ({ id, step }: EffortLevel) => (step ? text.names[step] : id);

/** Ce que l'utilisateur a choisi lui-même. Rien tant qu'il n'a rien touché. */
export interface Picked {
  model?: string | undefined;
  effort?: string | undefined;
}

/**
 * Ce qui est montré comme choisi, et ce qui part avec l'ouverture. Un réglage enregistré n'est jamais
 * renvoyé : l'outil l'applique lui-même.
 */
export function resolve(effort: LaunchEffort | null | undefined, picked: string | undefined) {
  // Illisible ou pas encore lu : un choix déjà fait n'est pas perdu.
  if (!effort) return { touched: picked, shown: picked, sent: picked };
  const touched = effort.levels.some(({ id }) => id === picked) ? picked : undefined;
  const { level, from } = effort.chosen;
  return {
    touched,
    shown: touched ?? level ?? undefined,
    sent: touched ?? (from === "advice" ? (level ?? undefined) : undefined),
  };
}

/** La ligne sous les niveaux, et le conseil qu'elle propose de prendre. */
export function sentence(
  effort: LaunchEffort,
  picked: string | undefined,
  tool: string,
): { line: string; take?: EffortLevel | undefined } {
  const named = (id: string | null | undefined) => effort.levels.find((one) => one.id === id);
  const { touched } = resolve(effort, picked);
  if (touched) {
    const level = named(touched)!;
    const phrase = level.step ? text.phrases[level.step] : text.other;
    return { line: text.said(levelName(level), phrase) };
  }
  const advised = named(effort.advice?.level);
  const why = effort.advice ? text.reasons[effort.advice.reason] : "";
  if (effort.chosen.from === "saved") {
    return advised && advised.id !== effort.chosen.level
      ? { line: text.savedAdvice(levelName(advised), why), take: advised }
      : { line: text.saved(tool) };
  }
  if (effort.chosen.from === "advice" && advised) {
    return { line: text.said(levelName(advised), why) };
  }
  return { line: text.usual };
}

export interface Wanted {
  kind: SessionKind;
  assistant?: string | undefined;
  account?: string | undefined;
  cwd?: string | undefined;
  model?: string | undefined;
  /** La demande en cours d'écriture. */
  text: string;
}

/** La valeur, une fois que la frappe s'est arrêtée. */
function useSettled(value: string): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), TYPING);
    return () => clearTimeout(timer);
  }, [value]);
  return settled;
}

/** Modèles et niveaux proposés pour la session à ouvrir. `wanted` absent : rien à demander. */
export function useLaunchOptions(server: string, wanted: Wanted | undefined) {
  const known = useCan(server)("sessions.advice");
  const online = useLink(server).state === "online";
  const typed = useSettled(wanted?.text ?? "");
  const tool = [wanted?.kind, wanted?.assistant ?? null];
  const query = useQuery<LaunchOptions, Failure>({
    queryKey: [server, "launch", ...tool, wanted?.account, wanted?.cwd, wanted?.model, typed],
    queryFn: () =>
      api<LaunchOptions>(server, "POST", "/v1/launch-options", {
        kind: wanted?.kind,
        assistant: wanted?.assistant ?? null,
        account_id: wanted?.account ?? null,
        cwd: wanted?.cwd ?? null,
        model: wanted?.model ?? null,
        text: typed || null,
      }),
    enabled: known && online && wanted !== undefined,
    // L'agent garde lui-même ses lectures : à chaque fenêtre, on lui redemande.
    gcTime: 0,
    retry: false,
    // L'ancienne réponse reste pendant la lecture, mais jamais celle d'un autre outil.
    placeholderData: (previous, last) =>
      last?.queryKey[2] === tool[0] && last?.queryKey[3] === tool[1] ? previous : undefined,
  });
  const options = known && wanted ? query.data : undefined;
  // Le nom du modèle pris sans rien demander, gardé quand on en essaie un autre.
  const [usual, setUsual] = useState<string>();
  const found =
    options && !wanted?.model && !query.isPlaceholderData
      ? (options.models.find(({ id }) => id === options.model)?.name ?? options.model ?? undefined)
      : usual;
  if (found !== usual) setUsual(found);
  return { options, usual };
}
