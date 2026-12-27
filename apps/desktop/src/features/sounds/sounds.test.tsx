import { QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { Sounds } from "@/lib/api";
import { client } from "@/lib/server";
import { setTransport, type Transport } from "@/lib/transport";
import { SoundSetting } from "./SoundSetting";

let sounds: Sounds;
let calls: [string, unknown][];

beforeEach(() => {
  sounds = { on: true, volume: 60, style: "felt", moments: { done: "none" } };
  calls = [];
  setTransport({
    call: (name: string, args: { sounds: Sounds }) => {
      if (name === "state") return Promise.resolve({ servers: [], sounds });
      calls.push([name, args]);
      if (name === "sounds") sounds = args.sounds;
      return Promise.resolve(null);
    },
  } as unknown as Transport);
  render(
    <QueryClientProvider client={client}>
      <SoundSetting />
    </QueryClientProvider>,
  );
});

afterEach(() => {
  cleanup();
  client.clear();
});

const heard = () => calls.filter(([name]) => name === "sound_play").map(([, hear]) => hear);

test("un style choisi s'enregistre, puis s'entend", async () => {
  fireEvent.click(await screen.findByRole("radio", { name: "Goutte" }));
  await waitFor(() => expect(heard()).toEqual([{ style: "water", moment: "asks" }]));
  expect(calls[0]).toEqual(["sounds", { sounds: { ...sounds, style: "water" } }]);
});

test("un moment prend un autre son, aucun, ou revient au style général", async () => {
  const asks = await screen.findByLabelText("Son : Un agent attend votre réponse");
  fireEvent.change(asks, { target: { value: "velvet" } });
  await waitFor(() => expect(heard()).toEqual([{ style: "velvet", moment: "asks" }]));
  expect(sounds.moments).toEqual({ done: "none", asks: "velvet" });

  fireEvent.change(asks, { target: { value: "none" } });
  await waitFor(() => expect(sounds.moments).toEqual({ done: "none", asks: "none" }));
  const listen = screen.getByRole("button", { name: "Écouter : Un agent attend votre réponse" });
  await waitFor(() => expect(listen.getAttribute("aria-disabled")).toBe("true"));
  fireEvent.click(listen);
  expect(heard()).toHaveLength(1);

  fireEvent.change(asks, { target: { value: "same" } });
  await waitFor(() => expect(heard()).toHaveLength(2));
  expect(sounds.moments).toEqual({ done: "none" });
});

test("le volume ne s'enregistre qu'une fois le curseur relâché", async () => {
  const slider = await screen.findByRole("slider", { name: /Volume/ });
  fireEvent.change(slider, { target: { value: "40" } });
  fireEvent.change(slider, { target: { value: "30" } });
  expect(calls).toEqual([]);
  fireEvent.pointerUp(slider);
  await waitFor(() => expect(heard()).toHaveLength(1));
  expect(sounds.volume).toBe(30);
});

test("sons coupés : il ne reste que l'interrupteur", async () => {
  fireEvent.click(await screen.findByRole("checkbox", { name: "Jouer des sons" }));
  await waitFor(() => expect(screen.queryByRole("slider")).toBeNull());
  expect(sounds).toEqual({ on: false, volume: 60, style: "felt", moments: { done: "none" } });
  expect(heard()).toEqual([]);
});
