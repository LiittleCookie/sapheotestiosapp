import { SpeakerHigh } from "@phosphor-icons/react";
import { useRef, useState } from "react";
import { Section } from "@/app/Page";
import { Toggle } from "@/features/settings/Toggle";
import type { AppState, SoundChoice, SoundMoment, Sounds, SoundStyle } from "@/lib/api";
import { percent } from "@/lib/format";
import { client, refreshState, useAction, useAppState } from "@/lib/server";
import { t } from "@/lib/text";
import { call } from "@/lib/transport";
import { Button, FailureNotice, Segments, Select } from "@/ui";
import css from "./sounds.module.css";

const text = t.shell.sounds;
const STYLES = Object.keys(text.styles) as SoundStyle[];
const MOMENTS = Object.keys(text.moments) as SoundMoment[];
const LOOKS = STYLES.map((value) => ({ value, label: text.styles[value] }));
/** Valeur d'un moment qui suit le style général : le cœur ne l'enregistre pas. */
const SAME = "same";

interface Change {
  sounds: Sounds;
  /** À faire entendre une fois le choix enregistré, à son nouveau volume. */
  hear?: { style: SoundStyle; moment: SoundMoment };
}

export function SoundSetting() {
  const sounds = useAppState().data?.sounds;
  const save = useAction(async ({ sounds, hear }: Change) => {
    // Le choix se voit tout de suite ; l'état relu fait foi, même après un échec.
    client.setQueryData<AppState>(["state"], (old) => old && { ...old, sounds });
    await call("sounds", { sounds }).finally(refreshState);
    if (hear) await call("sound_play", hear);
  });
  const play = useAction((hear: { style: SoundStyle; moment: SoundMoment }) =>
    call("sound_play", hear),
  );
  if (!sounds) return null;
  const change = (next: Partial<Sounds>, hear?: Change["hear"]) =>
    save.mutate({ sounds: { ...sounds, ...next }, ...(hear && { hear }) });

  const pick = (moment: SoundMoment, value: string) => {
    const moments = { ...sounds.moments };
    if (value === SAME) delete moments[moment];
    else moments[moment] = value as SoundChoice;
    const heard = moments[moment] ?? sounds.style;
    change({ moments }, heard === "none" ? undefined : { style: heard, moment });
  };

  return (
    <Section title={text.title}>
      <Toggle
        label={text.on}
        body={text.onBody}
        checked={sounds.on}
        error={null}
        onChange={(on) => change({ on })}
      />
      {sounds.on && (
        <>
          <Volume
            value={sounds.volume}
            onChange={(volume) => change({ volume }, { style: sounds.style, moment: "done" })}
          />
          <div className={css.styles}>
            <Segments
              label={text.style}
              value={sounds.style}
              options={LOOKS}
              onChange={(style) => change({ style }, { style, moment: "asks" })}
            />
          </div>
          <ul className={css.moments}>
            {MOMENTS.map((moment) => {
              const choice = sounds.moments[moment];
              const name = text.moments[moment];
              return (
                <li key={moment}>
                  <span>{name}</span>
                  <Select
                    label={text.soundOf(name)}
                    hiddenLabel
                    value={choice ?? SAME}
                    onChange={(value) => pick(moment, value)}
                  >
                    <option value={SAME}>{text.same(text.styles[sounds.style])}</option>
                    {STYLES.map((style) => (
                      <option key={style} value={style}>
                        {text.styles[style]}
                      </option>
                    ))}
                    <option value="none">{text.none}</option>
                  </Select>
                  <Button
                    variant="plain"
                    aria-label={text.hear(name)}
                    disabled={choice === "none"}
                    onClick={() =>
                      choice !== "none" && play.mutate({ style: choice ?? sounds.style, moment })
                    }
                  >
                    <SpeakerHigh size={16} aria-hidden="true" />
                  </Button>
                </li>
              );
            })}
          </ul>
        </>
      )}
      {(save.error ?? play.error) && <FailureNotice failure={(save.error ?? play.error)!} />}
    </Section>
  );
}

/** Le volume s'enregistre, et s'entend, quand le curseur est relâché. */
function Volume({ value, onChange }: { value: number; onChange: (value: number) => void }) {
  const [moving, setMoving] = useState<number | null>(null);
  const latest = useRef(value);
  const shown = moving ?? value;
  const settle = () => {
    if (moving === null) return;
    setMoving(null);
    if (latest.current !== value) onChange(latest.current);
  };
  return (
    <label className={css.volume}>
      {text.volume}
      <input
        type="range"
        min={0}
        max={100}
        step={5}
        value={shown}
        aria-valuetext={percent(shown)}
        onChange={(event) => {
          latest.current = Number(event.target.value);
          setMoving(latest.current);
        }}
        onPointerUp={settle}
        onKeyUp={settle}
        onBlur={settle}
      />
      <output>{percent(shown)}</output>
    </label>
  );
}
