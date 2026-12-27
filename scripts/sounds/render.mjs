// Une recette devient un son : calcul pur, sans navigateur, sans bibliothèque et sans enregistrement. Le même calcul
// rend toujours les mêmes octets, ce qui permet de vérifier que les fichiers livrés viennent bien d'ici.

export const RATE = 44100;
const TAU = 2 * Math.PI;
/** Place laissée à la réverbération avant de couper le silence. */
const TAIL = 0.9;
/** Fin d'un son : 60 dB sous sa crête, plus personne ne l'entend. */
const SILENCE = 0.001;
/** Au-delà de ce seuil, les pointes s'arrondissent au lieu d'être coupées. */
const KNEE = 0.5;
const ROUND = 0.32;

const hertz = (note) => 440 * 2 ** ((note - 69) / 12);

/** Même suite à chaque rendu (mulberry32). */
function random(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 2147483648 - 1;
  };
}

/** Filtre du second ordre (formules de Robert Bristow-Johnson) dont la fréquence peut bouger en route. */
function biquad(kind, frequency, q, gainDb = 0) {
  let b0, b1, b2, a1, a2;
  let [x1, x2, y1, y2] = [0, 0, 0, 0];
  const tune = (hz) => {
    const w = (TAU * Math.min(hz, RATE * 0.45)) / RATE;
    const [cos, alpha] = [Math.cos(w), Math.sin(w) / (2 * q)];
    let a0 = 1 + alpha;
    [a1, a2] = [-2 * cos, 1 - alpha];
    if (kind === "low") [b0, b1, b2] = [(1 - cos) / 2, 1 - cos, (1 - cos) / 2];
    else if (kind === "high") [b0, b1, b2] = [(1 + cos) / 2, -(1 + cos), (1 + cos) / 2];
    else if (kind === "band") [b0, b1, b2] = [alpha, 0, -alpha];
    else {
      const A = 10 ** (gainDb / 40);
      const s = 2 * Math.sqrt(A) * alpha;
      b0 = A * (A + 1 + (A - 1) * cos + s);
      b1 = -2 * A * (A - 1 + (A + 1) * cos);
      b2 = A * (A + 1 + (A - 1) * cos - s);
      a0 = A + 1 - (A - 1) * cos + s;
      a1 = 2 * (A - 1 - (A + 1) * cos);
      a2 = A + 1 - (A - 1) * cos - s;
    }
    [b0, b1, b2, a1, a2] = [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0];
  };
  tune(frequency);
  const run = (x) => {
    const y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
    [x2, x1, y2, y1] = [x1, x, y1, y];
    return y;
  };
  return { run, tune };
}

/** Dent de scie ou carré sans repliement : seules les harmoniques audibles sont additionnées. */
function harmonics(wave, frequency) {
  if (wave === "sine") return [[1, 1]];
  const list = [];
  for (let n = 1; n * frequency < 12000; n += wave === "saw" ? 1 : 2) list.push([n, 1 / n]);
  return list;
}

/** Ajoute une voix : ses partiels (sinusoïdes qui s'éteignent chacune à son rythme), puis son bruit. */
function voice(out, v, seed) {
  const start = Math.round(v.at * RATE);
  const length = Math.round(v.dur * RATE);
  const attack = Math.max(1, (v.attack ?? 0.004) * RATE);
  const release = 0.02 * RATE;
  const mono = new Float64Array(length);
  if (v.note !== undefined) {
    const [from, to] = Array.isArray(v.note) ? v.note : [v.note, v.note];
    const [f0, f1] = [hertz(from), hertz(to)];
    const glide = Math.max(1, (v.glide ?? 0) * RATE);
    for (const cents of v.detune ? [-v.detune, v.detune] : [0]) {
      const shift = 2 ** (cents / 1200);
      for (const [ratio, gain, decay] of v.partials ?? [[1, 1, 1]]) {
        for (const [n, level] of harmonics(v.wave ?? "sine", Math.max(f0, f1) * ratio)) {
          // -60 dB après `decay` fois la durée de la voix.
          const fall = Math.log(SILENCE) / (decay * length);
          let phase = 0;
          for (let i = 0; i < length; i++) {
            const t = Math.min(1, i / glide);
            phase += (TAU * f0 * (f1 / f0) ** t * ratio * n * shift) / RATE;
            mono[i] += Math.sin(phase) * gain * level * Math.exp(fall * i);
          }
        }
      }
    }
  }
  if (v.noise) {
    const { gain, hz, q = 1, dur, swell = 0 } = v.noise;
    const [from, to] = Array.isArray(hz) ? hz : [hz, hz];
    const next = random(seed);
    const band = biquad("band", from, q);
    const count = Math.min(length, Math.round(dur * RATE));
    for (let i = 0; i < count; i++) {
      const t = i / count;
      if (from !== to && i % 32 === 0) band.tune(from * (to / from) ** t);
      const shape = swell ? Math.sin(Math.PI * t ** swell) : Math.exp(Math.log(SILENCE) * t);
      mono[i] += band.run(next()) * gain * shape * Math.sqrt(8000 / from);
    }
  }
  if (v.filter) {
    const { from, to, q = 0.7, time = v.dur } = v.filter;
    const low = biquad("low", from, q);
    for (let i = 0; i < length; i++) {
      if (i % 32 === 0) low.tune(from * (to / from) ** Math.min(1, i / (time * RATE)));
      mono[i] = low.run(mono[i]);
    }
  }
  for (let i = 0; i < length && start + i < out.length; i++) {
    // Demi-cosinus à l'attaque et à la fin : ni choc ni coupure.
    const rise = i < attack ? (1 - Math.cos((Math.PI * i) / attack)) / 2 : 1;
    const left = length - i;
    const end = left < release ? (1 - Math.cos((Math.PI * left) / release)) / 2 : 1;
    out[start + i] += mono[i] * (v.gain ?? 1) * rise * end;
  }
}

/** Petite pièce : quatre échos amortis, puis deux passe-tout qui les fondent. */
function room(dry, size, tone) {
  const wet = new Float64Array(dry.length);
  for (const ms of [29.7, 37.1, 41.1, 43.7]) {
    const line = new Float64Array(Math.round((ms / 1000) * RATE));
    const feedback = SILENCE ** (ms / 1000 / size);
    const damp = Math.exp((-TAU * tone) / RATE);
    let [at, kept] = [0, 0];
    for (let i = 0; i < dry.length; i++) {
      const heard = line[at];
      kept = heard * (1 - damp) + kept * damp;
      line[at] = dry[i] + kept * feedback;
      at = (at + 1) % line.length;
      wet[i] += heard / 4;
    }
  }
  for (const ms of [5, 1.7]) {
    const line = new Float64Array(Math.round((ms / 1000) * RATE));
    let at = 0;
    for (let i = 0; i < wet.length; i++) {
      const heard = line[at];
      line[at] = wet[i] + heard * 0.6;
      wet[i] = heard - 0.6 * line[at];
      at = (at + 1) % line.length;
    }
  }
  return wet;
}

/** Force perçue du passage le plus fort (pondération K de la norme BS.1770, sur 100 ms), en décibels. */
export function loudness(samples) {
  const shelf = biquad("shelf", 1681.97, 0.7072, 4);
  const high = biquad("high", 38.14, 0.5003);
  const span = Math.round(0.1 * RATE);
  const power = Float64Array.from(samples, (x) => high.run(shelf.run(x)) ** 2);
  let [sum, best] = [0, 0];
  for (let i = 0; i < power.length; i++) {
    sum += power[i] - (i >= span ? power[i - span] : 0);
    best = Math.max(best, sum);
  }
  return 10 * Math.log10(best / span + 1e-12);
}

export const peak = (samples) => samples.reduce((top, x) => Math.max(top, Math.abs(x)), 0);

const rounded = (x) => {
  const over = Math.abs(x) - KNEE;
  return over <= 0 ? x : Math.sign(x) * (KNEE + ROUND * Math.tanh(over / ROUND));
};

/** Une recette rendue en échantillons, à la force demandée et sans silence à la fin. */
export function render({ voices, wet = 0.15, size = 0.6, tone = 2500, warmth = 9000, loud }) {
  const seconds = Math.max(...voices.map((v) => v.at + v.dur)) + TAIL;
  const dry = new Float64Array(Math.ceil(seconds * RATE));
  voices.forEach((v, i) => voice(dry, v, 11 + i * 17));
  const echo = room(dry, size, tone);
  const soft = biquad("low", warmth, 0.6);
  // Rien d'utile sous 120 Hz : aucun de ces haut-parleurs ne le rend, et cela mange la marge.
  const cut = biquad("high", 120, 0.7);
  const mixed = dry.map((x, i) => cut.run(soft.run(x + echo[i] * wet)));
  // Un claquement a des pointes hautes et peu de force : on remonte, on arrondit, et on recommence.
  let [gain, loudest] = [1, mixed];
  for (let i = 0; i < 6; i++) {
    gain *= 10 ** ((loud - loudness(loudest)) / 20);
    loudest = mixed.map((x) => rounded(x * gain));
  }
  const top = peak(loudest) * SILENCE;
  const last = loudest.findLastIndex((x) => Math.abs(x) > top);
  const fade = Math.round(0.03 * RATE);
  const kept = loudest.slice(0, Math.min(loudest.length, last + fade));
  return kept.map((x, i) => x * Math.min(1, (kept.length - 1 - i) / fade));
}

/** WAV, PCM 16 bits, une voie : lu tel quel par macOS, par iOS et par ses notifications. */
export function wav(samples) {
  const data = Buffer.alloc(44 + samples.length * 2);
  data.write("RIFF", 0);
  data.writeUInt32LE(36 + samples.length * 2, 4);
  data.write("WAVEfmt ", 8);
  data.writeUInt32LE(16, 16);
  data.writeUInt16LE(1, 20);
  data.writeUInt16LE(1, 22);
  data.writeUInt32LE(RATE, 24);
  data.writeUInt32LE(RATE * 2, 28);
  data.writeUInt16LE(2, 32);
  data.writeUInt16LE(16, 34);
  data.write("data", 36);
  data.writeUInt32LE(samples.length * 2, 40);
  samples.forEach((x, i) => data.writeInt16LE(Math.round(Math.max(-1, Math.min(1, x)) * 32767), 44 + i * 2));
  return data;
}
