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

// --- Verre : un doigt sur le bord d'un verre fin. Aigu, clair, bref, avec les rapports réels d'une coupe.

const glassy = (note, at, dur, gain, more = {}) => ({
  note, at, dur, gain, attack: 0.002, detune: 2,
  partials: [[1, 1, 1], [2.32, 0.42, 0.55], [4.25, 0.2, 0.28], [6.63, 0.08, 0.12]],
  noise: { gain: 0.05, hz: 7500, q: 1.2, dur: 0.012 },
  ...more,
});

const glass = {
  base: { wet: 0.2, size: 0.9, tone: 5000, warmth: 11000 },
  sent: [glassy(G(5) + 7, 0, 0.45, 0.8), ...seq([G(6), G(6) + 2], 0.09, (note, at, i) => glassy(note, 0.1 + at, 0.35, 0.22 - i * 0.1))],
  asks: [glassy(G(5), 0, 0.8, 0.7), glassy(G(5) + 9, 0.13, 1.5, 0.85)],
  done: seq([G(6), G(5) + 7, G(5) + 4, G(5)], 0.085, (note, at, i) => glassy(note, at, i === 3 ? 1.8 : 0.7, 0.45 + i * 0.14)),
  // Deux verres voisins d'un demi-ton : ils frottent, étouffés aussitôt.
  error: seq([0, 0.16], 1, (at) => [glassy(G(5) - 3, at, 0.22, 0.7), glassy(G(5) - 2, at + 0.006, 0.22, 0.6)]).flat(),
};

// --- Cloche douce : une grande cloche lointaine, frappée au maillet de laine. Tierce majeure, pour rester claire.

const chime = (note, at, dur, gain, third = 1.25, more = {}) => ({
  note, at, dur, gain, attack: 0.01, detune: 1.5,
  partials: [[0.5, 0.35, 1], [1, 1, 0.8], [third, 0.34, 0.55], [1.5, 0.22, 0.45], [2, 0.5, 0.4], [3, 0.14, 0.2], [4.2, 0.07, 0.1]],
  ...more,
});

const bell = {
  base: { wet: 0.4, size: 1.5, tone: 3000, warmth: 5500 },
  sent: [chime(G(5) - 5, 0, 1, 0.8), chime(G(5), 0.24, 0.9, 0.2)],
  asks: [chime(G(4) + 5, 0, 1.4, 0.6), chime(G(5), 0.3, 2.4, 0.8)],
  done: [chime(G(5) - 3, 0, 1.6, 0.55), chime(G(4) + 5, 0.3, 1.8, 0.6), chime(G(4), 0.6, 2.9, 0.9)],
  // La main posée sur le bronze : tierce mineure, deux coups qui ne sonnent pas.
  error: [chime(G(4) + 1, 0, 0.34, 0.9, 1.2), chime(G(4) + 1, 0.26, 0.6, 0.9, 1.2)],
};

// --- Synthé : dent de scie, filtre qui s'ouvre ou se ferme, deux oscillateurs à peine désaccordés.

const saw = (note, at, dur, gain, from, to, more = {}) => ({
  note, at, dur, gain, wave: "saw", detune: 7, attack: 0.004,
  partials: [[1, 1, 1.1]],
  filter: { from, to, q: 1.6, time: dur * 0.7 },
  ...more,
});
/** Écho : la même voix, plus loin et plus sourde. */
const echoed = (voices, delay, level) => [
  ...voices,
  ...[1, 2].flatMap((n) => voices.map((v) => ({ ...v, at: v.at + delay * n, gain: v.gain * level ** n }))),
];

const synth = {
  base: { wet: 0.12, size: 0.8, tone: 4000, warmth: 8000 },
  sent: echoed([saw([G(4), G(5)], 0, 0.2, 0.7, 700, 4200, { glide: 0.09 })], 0.15, 0.36),
  asks: echoed(seq([G(4), G(4) + 7, G(5) + 2], 0.1, (note, at, i) => saw(note, at, i === 2 ? 0.7 : 0.22, 0.6, 900, 3200 + i * 800)), 0.27, 0.28),
  done: [
    ...seq([G(5) + 2, G(5) - 5], 0.1, (note, at) => saw(note, at, 0.24, 0.5, 3200, 900)),
    ...[G(4) - 12, G(4), G(4) + 4, G(4) + 7].map((note) => saw(note, 0.21, 1.3, 0.32, 3000, 350, { attack: 0.008 })),
  ],
  error: seq([0, 0.17], 1, (at, _, i) => saw([G(4) - 4, G(4) - 10], at, i ? 0.42 : 0.15, 0.8, 1500, 380, { wave: "square", glide: 0.12 })),
};

// --- Mécanique : pas de notes, des pièces. Cliquet, loquet, ressort.

/** Un petit choc : un claquement, puis le corps de la pièce qui résonne quelques centièmes de seconde. */
const tick = (at, gain, body = 1, bright = 1) => ({
  note: 81, at, dur: 0.09 / body ** 0.7, gain, attack: 0.0006,
  partials: [[body, 0.7, 0.55], [1.83 * body, 0.45, 0.38], [2.9 * body, 0.3 * bright, 0.24], [4.7 * body, 0.18 * bright, 0.12]],
  noise: { gain: 0.5 * bright, hz: 4200 * body ** 0.5, q: 0.8, dur: 0.02 },
});
const spring = (at, dur, gain) => ({
  note: 88, at, dur, gain, attack: 0.002, detune: 9,
  partials: [[1, 0.5, 1], [1.59, 0.35, 0.7], [2.71, 0.2, 0.4]],
});

const clockwork = {
  base: { wet: 0.1, size: 0.35, tone: 3500, warmth: 10000 },
  // Une touche enfoncée, puis le mouvement qui se met en marche et s'éloigne.
  sent: [tick(0, 1, 0.8), tick(0.07, 0.6, 1.3), ...seq([0.3, 0.2, 0.12], 0.13, (gain, at, i) => tick(0.26 + at, gain, i % 2 ? 1.25 : 1.05, 0.6))],
  // On frappe à la porte, deux fois, et la seconde est plus haute.
  asks: [tick(0, 0.8, 0.75), tick(0.11, 0.9, 0.75), tick(0.34, 0.8, 1.2), tick(0.45, 1, 1.2), spring(0.45, 0.5, 0.1)],
  // Le cliquet accélère, le loquet tombe, le ressort finit de vibrer.
  done: [...[0, 0.075, 0.14, 0.195].map((at, i) => tick(at, 0.35 + i * 0.08, 1.35 - i * 0.05)), tick(0.29, 1, 0.42, 0.7), tick(0.315, 0.7, 0.6, 0.8), spring(0.3, 0.9, 0.16)],
  // La pièce force et reste bloquée.
  error: [...seq(Array(5).fill(0.45), 0.028, (gain, at) => tick(at, gain, 0.7, 0.8)), tick(0.17, 1, 0.33, 0.35), tick(0.36, 1, 0.33, 0.35)],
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

/** Force visée, en décibels : les styles s'entendent autant les uns que les autres, sauf celui qui doit s'effacer. */
const LOUD = { sent: -21, asks: -15, done: -15, error: -16 };
const QUIETER = { clockwork: 2, hush: 10 };

export const STYLES = { felt, glass, bell, synth, clockwork, hush };

export const recipe = (style, moment) => ({
  ...STYLES[style].base,
  voices: STYLES[style][moment],
  loud: LOUD[moment] - (QUIETER[style] ?? 0),
});
