import { useQueries } from "@tanstack/react-query";
import { useCan, useProjects, useSessions } from "@/app/data";
import { homeOf } from "@/app/layout";
import type { Schemas, Session } from "@/lib/api";
import { api, useLink } from "@/lib/server";

export type Tree = Schemas["WorktreeDetail"];

/** Les noms choisis pour les dossiers de travail. Sans nom, rien n'est rendu : l'écran garde le sien. */
export interface Names {
  /** Dossier de travail qui contient celui-ci : le plus profond l'emporte. */
  at: (folder: string) => Tree | undefined;
  folder: (folder: string) => string | undefined;
  session: (session: Pick<Session, "id" | "cwd">) => string | undefined;
}

export function naming(trees: Tree[]): Names {
  const at = (folder: string) =>
    trees
      .filter(({ path }) => folder === path || folder.startsWith(`${path}/`))
      .sort((left, right) => right.path.length - left.path.length)[0];
  return {
    at,
    folder: (folder) => at(folder)?.name ?? undefined,
    // L'agent suit les liens symboliques, pas nous : ce qu'il dit d'une session passe d'abord.
    session: ({ id, cwd }) =>
      (trees.find(({ sessions }) => sessions?.includes(id)) ?? at(cwd))?.name ?? undefined,
  };
}

/**
 * Les noms des projets où une session est ouverte, et de ceux de `also`. Pas de tous : l'agent lit
 * l'état Git de chaque dossier, et GitHub, pour répondre. L'événement `projects` les fait relire.
 */
export function useNames(server: string, also: (string | undefined)[] = []): Names {
  const known = useCan(server)("projects.worktrees");
  const online = useLink(server).state === "online";
  const sessions = useSessions(server).data;
  const projects = useProjects(server).data;
  const used = new Set([
    ...(sessions ?? []).map((session) => homeOf(session, projects)?.id),
    ...also,
  ]);
  const ids = known ? [...used].filter((id) => id !== undefined).sort() : [];
  const trees = useQueries({
    queries: ids.map((id) => {
      const path = `/v1/projects/${id}/worktrees`;
      return {
        queryKey: [server, "projects", path],
        queryFn: () => api<Schemas["Worktrees"]>(server, "GET", path),
        enabled: online,
      };
    }),
    combine: (lists) => lists.flatMap(({ data }) => data?.worktrees ?? []),
  });
  return naming(trees);
}
