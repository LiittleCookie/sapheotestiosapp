import { t } from "@/lib/text";
import { Button, Segments, Select } from "@/ui";
import { levelName, resolve, sentence, type LaunchOptions, type Picked } from "./choice";
import css from "./effort.module.css";

const text = t.effort;

/** « Réflexion de l'IA » avant d'ouvrir : les niveaux, une ligne qui dit pourquoi, et le modèle. */
export function Effort({
  options,
  usual,
  tool,
  picked,
  onChange,
  withModel = false,
}: {
  options: LaunchOptions | undefined;
  usual?: string | undefined;
  /** Nom de l'outil, pour parler de son réglage. */
  tool: string;
  picked: Picked;
  onChange: (picked: Picked) => void;
  withModel?: boolean;
}) {
  const effort = options?.effort;
  // Un modèle choisi sans ce réglage ne doit pas enfermer : son menu reste.
  if (!options || (!effort && !(withModel && picked.model))) return null;
  const { line, take } = effort ? sentence(effort, picked.effort, tool) : { line: undefined };
  const recent = options.models.filter(({ older }) => !older);
  const older = options.models.filter((model) => model.older);
  return (
    <div className={css.effort}>
      {effort && (
        <>
          <span className={css.caption} aria-hidden="true">
            {text.title}
          </span>
          <Segments
            label={text.title}
            className={css.levels}
            value={resolve(effort, picked.effort).shown ?? ""}
            options={effort.levels.map((level) => ({
              value: level.id,
              name: level.step ? `${levelName(level)} (${level.id})` : level.id,
              label: (
                <>
                  {levelName(level)}
                  {level.step && <small>{level.id}</small>}
                </>
              ),
            }))}
            onChange={(id) => onChange({ ...picked, effort: id })}
          />
          <div className={css.why}>
            <p aria-live="polite">{line}</p>
            {take && (
              <Button onClick={() => onChange({ ...picked, effort: take.id })}>
                {text.take(levelName(take))}
              </Button>
            )}
          </div>
        </>
      )}
      {withModel && options.models.length > 0 && (
        <Select
          label={text.model}
          value={picked.model ?? ""}
          // Les niveaux sont ceux du modèle : le choix précédent ne vaut plus.
          onChange={(model) => onChange({ model: model || undefined })}
        >
          <option value="">{text.toolModel(usual)}</option>
          {recent.map((model) => (
            <option key={model.id} value={model.id}>
              {model.name}
            </option>
          ))}
          {older.length > 0 && (
            <optgroup label={text.older}>
              {older.map((model) => (
                <option key={model.id} value={model.id}>
                  {model.name}
                </option>
              ))}
            </optgroup>
          )}
        </Select>
      )}
    </div>
  );
}
