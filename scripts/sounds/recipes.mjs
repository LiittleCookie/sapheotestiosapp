// Les sons de Merja, écrits note par note. Tout est inventé ici : aucun enregistrement, aucun son venu d'ailleurs.
//
// Chaque moment garde le même geste d'un style à l'autre, pour se reconnaître sans regarder : `sent` part et
// s'éloigne, `asks` monte et reste en suspens, `done` redescend et se pose, `error` bute deux fois au même endroit.
// Le reste change : matière, registre, rythme.

export const MOMENTS = ["sent", "asks", "done", "error"];

/** Sol de l'octave donnée. Sous 300 Hz, le haut-parleur d'un iPhone ne rend presque rien. */
const G = (octave) => 12 * (octave + 1) + 7;

const seq = (notes, step, make) => notes.map((note, i) => make(note, i * step, i));

// --- Bois feutré : une lame de bois frappée au feutre, dans le registre d'une voix.

const wood = (note, at, dur, gain, more = {}) => ({
  note, at, dur, gain, attack: 0.014,
  partials: [[1, 1, 1], [2, 0.24, 0.42], [4, 0.06, 0.09]],
  ...more,
});
const hum = (note, at, dur, gain) => wood(note, at, dur, gain, { attack: 0.05, partials: [[1, 1, 1], [2, 0.12, 0.3]] });

const felt = {
  base: { wet: 0.22, size: 0.7, tone: 1500, warmth: 2600 },
  sent: [
    wood([G(4) - 5, G(4) + 2], 0, 0.42, 0.8, { glide: 0.06, noise: { gain: 0.02, hz: 700, q: 0.5, dur: 0.24, swell: 0.7 } }),
    ...seq([G(4) - 5, G(4) - 3, G(4)], 0.17, (note, at, i) => hum(note, 0.32 + at, 0.4, 0.3 - i * 0.07)),
  ],
  asks: [wood(G(4), 0, 0.6, 0.6), wood([G(4) + 2, G(4) + 7], 0.17, 1.3, 0.75, { glide: 0.1 }), hum(G(4) - 5, 0.17, 1.1, 0.25)],
  done: [
    wood(G(4) + 4, 0, 0.6, 0.6),
    wood([G(4) + 2, G(4)], 0.16, 1.4, 0.8, { glide: 0.09 }),
    hum(G(3), 0.16, 1.2, 0.3),
    hum(G(4) - 5, 0.2, 1.1, 0.22),
  ],
  error: [wood([G(4) - 1, G(4) - 4], 0, 0.35, 0.9, { glide: 0.07 }), wood([G(4) - 1, G(4) - 5], 0.19, 0.6, 0.9, { glide: 0.09 })],
};

// --- Goutte : une goutte d'eau qui tombe dans une vasque. Une bulle d'air se referme, sa note monte et s'éteint.

const drop = (note, at, dur, gain, rise = 5, more = {}) => ({
  note: [note, note + rise], at, dur, gain, attack: 0.004, glide: dur * 0.45,
  partials: [[1, 1, 1], [2, 0.05, 0.4]],
  noise: { gain: 0.03, hz: 2200, q: 0.8, dur: 0.012 },
  ...more,
});
/** L'eau qui bouge encore un peu après. */
const ripple = (note, at, dur, gain) => ({ note, at, dur, gain, attack: 0.07, detune: 6, partials: [[1, 1, 1]] });

const water = {
  base: { wet: 0.3, size: 0.8, tone: 2200, warmth: 3400 },
  sent: [drop(G(5) - 5, 0, 0.17, 0.8, 7), drop(G(5) + 2, 0.12, 0.13, 0.22, 7)],
  asks: [drop(G(4) + 2, 0, 0.2, 0.6), drop(G(4) + 9, 0.17, 0.3, 0.85), ripple(G(5) + 2, 0.24, 0.7, 0.13)],
  done: [drop(G(5) + 2, 0, 0.15, 0.4), drop(G(5) - 3, 0.12, 0.17, 0.5), drop(G(4) - 3, 0.27, 0.4, 0.9, 3), ripple(G(4), 0.33, 0.9, 0.16)],
  // Deux gouttes lourdes, dont la note retombe.
  error: seq([0, 0.19], 1, (at, _, i) => drop(G(4), at, i ? 0.32 : 0.2, 0.85, -5)),
};

// --- Velours : deux notes qui s'ouvrent ensemble, sans coup ni bord. Le seul style qui parle en accords.

const velour = (note, at, dur, gain, more = {}) => ({
  note, at, dur, gain, attack: 0.045, detune: 4,
  partials: [[1, 1, 1], [2, 0.16, 0.5], [3, 0.04, 0.25]],
  ...more,
});
const both = (notes, at, dur, gain, more) => notes.map((note) => velour(note, at, dur, gain, more));

const velvet = {
  base: { wet: 0.28, size: 1, tone: 1600, warmth: 2600 },
  sent: [...both([G(4), G(4) + 7], 0, 0.42, 0.6), ...both([G(4) + 7, G(4) + 12], 0.17, 0.4, 0.17)],
  asks: [...both([G(4) - 5, G(4)], 0, 0.5, 0.45), ...both([G(4) + 2, G(4) + 9], 0.24, 1.1, 0.6)],
  done: [...both([G(4), G(4) + 5, G(4) + 9], 0, 0.6, 0.38), ...both([G(4) - 5, G(4), G(4) + 4], 0.27, 1.4, 0.55)],
  error: seq([0, 0.21], 1, (at, _, i) => both([G(4) - 4, G(4) - 1], at, i ? 0.45 : 0.2, 0.7, { attack: 0.018 })).flat(),
};

// --- Papier : le bout du doigt sur une feuille, et la feuille qui glisse. Aucune note.

const tap = (at, gain, body = 1) => ({
  note: 70 + 12 * Math.log2(body), at, dur: 0.13, gain, attack: 0.009,
  partials: [[1, 0.5, 0.8], [1.72, 0.12, 0.4]],
  noise: { gain: 0.2, hz: 950 * body, q: 0.8, dur: 0.075 },
});
const sheet = (at, dur, gain, from, to) => ({ at, dur, gain, noise: { gain: 0.3, hz: [from, to], q: 0.7, dur, swell: 0.6 } });

const paper = {
  base: { wet: 0.14, size: 0.35, tone: 1800, warmth: 2800 },
  sent: [sheet(0, 0.26, 0.6, 800, 2100), tap(0.22, 0.25, 1.4)],
  // Deux petits coups sur le bord de la feuille, le second plus haut.
  asks: [tap(0, 0.75), tap(0.13, 1, 1.5), sheet(0.17, 0.3, 0.2, 1200, 2100)],
  // La feuille glisse, puis se pose.
  done: [sheet(0, 0.26, 0.55, 2100, 800), tap(0.23, 1, 0.8), tap(0.27, 0.4, 1.05)],
  error: [tap(0, 1, 0.8), tap(0.17, 1, 0.8)],
};

// --- Murmure : presque rien. Un souffle et une voix fermée, pour travailler à côté de quelqu'un.

const breath = (note, at, dur, gain, more = {}) => ({
  note, at, dur, gain, attack: 0.05,
  partials: [[1, 1, 1.3], [2, 0.08, 0.6]],
  noise: { gain: 0.012, hz: 1100, q: 0.6, dur: Math.min(dur, 0.3), swell: 0.8 },
  ...more,
});

const hush = {
  base: { wet: 0.12, size: 0.5, tone: 1800, warmth: 3000 },
  sent: [{ at: 0, dur: 0.3, gain: 1, noise: { gain: 0.05, hz: [600, 1900], q: 0.9, dur: 0.28, swell: 0.6 } }, breath(G(4) + 5, 0.03, 0.2, 0.3)],
  asks: [breath([G(4) + 2, G(4) + 9], 0, 0.5, 0.8, { glide: 0.2 })],
  done: [breath([G(4) + 7, G(4)], 0, 0.6, 0.8, { glide: 0.2 })],
  error: seq([0, 0.17], 1, (at) => breath(G(4) - 2, at, 0.2, 0.8, { attack: 0.02 })),
};

/** Force visée, en décibels. Tous restent discrets ; Murmure s'efface plus que les autres. */
const LOUD = { sent: -21, asks: -15, done: -15, error: -16 };
const QUIETER = { water: 4, velvet: 4, paper: 7, hush: 10 };

export const STYLES = { felt, hush, water, velvet, paper };

export const recipe = (style, moment) => ({
  ...STYLES[style].base,
  voices: STYLES[style][moment],
  loud: LOUD[moment] - (QUIETER[style] ?? 0),
});
