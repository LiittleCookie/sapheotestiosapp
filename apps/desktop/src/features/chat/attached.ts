/** Chemin d'un fichier déposé pour une session, tel que l'agent l'ajoute à un message. */
const KEPT = /^\/.*\/files\/[^/]+\/[0-9a-f]{32}\/([^/]+)$/;
/** Ce que l'agent écrit quand le message n'est fait que de fichiers. */
const ALONE = /^Fichiers? joints? :$/;

/** Sépare le texte d'un message des fichiers joints à sa suite, montrés par leur seul nom. */
export function attached(message: string): { text: string; files: string[] } {
  const lines = message.trimEnd().split("\n");
  const files: string[] = [];
  let name: string | undefined;
  while ((name = KEPT.exec(lines.at(-1) ?? "")?.[1])) {
    files.unshift(name);
    lines.pop();
  }
  if (files.length === 0) return { text: message, files };
  if (ALONE.test(lines.at(-1) ?? "")) lines.pop();
  return { text: lines.join("\n"), files };
}
