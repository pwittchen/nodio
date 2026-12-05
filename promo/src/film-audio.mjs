// Synthesises the film's soundtrack from cues.json (written by film-render.mjs) into a 48 kHz stereo WAV.
// A low hum and a quiet lo-fi beat under the picture that cut out with it, key clicks, checkbox clicks and subpixel ticks.
// usage: node film-audio.mjs <cues.json> <out.wav>
import { readFileSync, writeFileSync } from "node:fs";

const [cuesPath, outPath] = process.argv.slice(2);
const { duration, cues } = JSON.parse(readFileSync(cuesPath, "utf8"));
const SR = 48000, N = Math.ceil((duration + 0.2) * SR);
const L = new Float32Array(N), R = new Float32Array(N);

let seed = 7;
const rnd = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296);
const white = () => rnd() * 2 - 1;
const smooth = x => { x = Math.min(1, Math.max(0, x)); return x * x * (3 - 2 * x); };

// Biquad band-pass (RBJ), for shaping noise bursts.
function bandpass(f, q) {
  const w = 2 * Math.PI * f / SR, a = Math.sin(w) / (2 * q), c = Math.cos(w), a0 = 1 + a;
  const b0 = a / a0, b2 = -a / a0, a1 = -2 * c / a0, a2 = (1 - a) / a0;
  let x1 = 0, x2 = 0, y1 = 0, y2 = 0;
  return x => { const y = b0 * x + b2 * x2 - a1 * y1 - a2 * y2; x2 = x1; x1 = x; y2 = y1; y1 = y; return y; };
}
const add = (i, v, pan = 0) => { if (i >= 0 && i < N) { L[i] += v * (1 - Math.max(0, pan)); R[i] += v * (1 + Math.min(0, pan)); } };

/* drone: a low hum, cut dead at the black */
const cut = cues.find(c => c.kind === "cut")?.t ?? duration;
const BPM = 80, BEAT = 60 / BPM, BAR = 4 * BEAT, START = 1.9, BAR0 = START + BAR; // music grid: drums land on BAR0, as the camera leaves the subpixels
{
  for (let i = 0; i < N; i++) {
    const t = i / SR;
    if (t > cut + 0.03) break;
    const env = smooth(t / 3) * Math.min(1, (cut + 0.03 - t) / 0.03) * (0.85 + 0.15 * Math.sin(t * 0.9));
    const hum = 0.05 * Math.sin(2 * Math.PI * 55 * t) + 0.03 * Math.sin(2 * Math.PI * 110.3 * t + 0.4 * Math.sin(t * 0.7))
      + 0.012 * Math.sin(2 * Math.PI * 164.8 * t) + 0.008 * Math.sin(2 * Math.PI * 220.6 * t);
    const under = 1 - 0.55 * smooth((t - BAR0) / 3); // the hum steps back once the beat is in
    L[i] += env * hum * under;
    R[i] += env * hum * under;
  }
}

/* music: a quiet lo-fi beat, 80 bpm, Am9 – Fmaj7 – Cmaj7 – G6, cut dead at the black with everything else */
{
  const start = START;
  const ML = new Float32Array(N), MR = new Float32Array(N);
  const madd = (t, v, pan = 0) => { const i = Math.round(t * SR); if (i >= 0 && i < N) { ML[i] += v * (1 - Math.max(0, pan)); MR[i] += v * (1 + Math.min(0, pan)); } };
  const hz = m => 440 * Math.pow(2, (m - 69) / 12);
  const CHORDS = [[55, 59, 60, 64], [52, 57, 60, 64], [52, 55, 59, 62], [52, 55, 59, 62]]; // rootless voicings: G3 B3 C4 E4, ...
  const ROOTS = [45, 41, 48, 43]; // the bass: A2, F2, C3, G2
  const wow = t => 0.0025 * Math.sin(2 * Math.PI * 0.55 * t) + 0.001 * Math.sin(2 * Math.PI * 1.7 * t); // tape wobble

  function keys(at, notes, vel) { // an electric piano: soft fundamental, a little bell on the attack, slow tremolo
    notes.forEach((m, n) => {
      const f = hz(m), pan = (n / (notes.length - 1) - 0.5) * 0.5, strum = n * 0.018;
      let ph = 0;
      for (let k = 0; k < 2.8 * SR; k++) {
        const t = k / SR, T = at + strum + t;
        ph += 2 * Math.PI * f * (1 + wow(T)) / SR;
        const env = smooth(t / 0.006) * Math.exp(-t / 1.1) * Math.min(1, (2.8 - t) / 0.3);
        const v = Math.sin(ph + 0.8 * Math.exp(-t / 0.05) * Math.sin(ph * 7)) + 0.18 * Math.sin(2 * ph);
        madd(T, vel * 0.055 * env * v * (0.85 + 0.15 * Math.sin(2 * Math.PI * 4.2 * t)), pan);
      }
    });
  }
  function bass(at, m, len) {
    const f = hz(m); let ph = 0;
    for (let k = 0; k < len * SR; k++) {
      const t = k / SR; ph += 2 * Math.PI * f / SR;
      const env = smooth(t / 0.01) * Math.min(1, (len - t) / 0.08) * Math.exp(-t / 1.6);
      madd(at + t, 0.16 * env * Math.tanh(1.6 * Math.sin(ph)));
    }
  }
  function kick(at) {
    let ph = 0;
    for (let k = 0; k < 0.35 * SR; k++) {
      const t = k / SR; ph += 2 * Math.PI * (44 + 70 * Math.exp(-t / 0.03)) / SR;
      madd(at + t, 0.42 * Math.sin(ph) * Math.exp(-t / 0.11) * smooth(t / 0.002));
    }
  }
  function snare(at) { // a soft, dusty rimmy snare
    const bp = bandpass(1800, 0.9);
    for (let k = 0; k < 0.22 * SR; k++) {
      const t = k / SR;
      madd(at + t, (0.13 * bp(white()) * Math.exp(-t / 0.05) + 0.07 * Math.sin(2 * Math.PI * 190 * t) * Math.exp(-t / 0.03)) * smooth(t / 0.002), 0.05);
    }
  }
  function hat(at, g) {
    const bp = bandpass(8000, 1.2), pan = -0.25;
    for (let k = 0; k < 0.05 * SR; k++) { const t = k / SR; madd(at + t, g * bp(white()) * Math.exp(-t / 0.012), pan); }
  }

  const bars = Math.ceil((cut - start) / BAR) + 1;
  for (let b = 0; b < bars; b++) {
    const t0 = start + b * BAR, ch = CHORDS[b % 4], drums = b >= 1;
    keys(t0, ch, b === 0 ? 0.6 : 1);
    keys(t0 + 2.5 * BEAT, ch.slice(1), 0.45);                      // a lighter re-strike on the "and" of 2
    if (!drums) continue;
    const root = ROOTS[b % 4];
    bass(t0, root, 1.9 * BEAT); bass(t0 + 2.5 * BEAT, root + 7, 1.3 * BEAT);
    kick(t0); kick(t0 + 2.5 * BEAT); if (b % 2) kick(t0 + 3.5 * BEAT);
    snare(t0 + BEAT); snare(t0 + 3 * BEAT);
    for (let e = 0; e < 8; e++) hat(t0 + e * BEAT / 2 + (e % 2 ? 0.07 : 0), e % 2 ? 0.035 : 0.055); // swung eighths
  }

  // Lo-fi: roll off the top, duck under the kick a touch, then cut with the picture.
  let l1 = 0, l2 = 0, r1 = 0, r2 = 0; const a = 1 - Math.exp(-2 * Math.PI * 3200 / SR);
  let peak = 0;
  for (let i = 0; i < N; i++) {
    l1 += a * (ML[i] - l1); l2 += a * (l1 - l2); r1 += a * (MR[i] - r1); r2 += a * (r1 - r2);
    const t = i / SR, gate = t > cut + 0.03 ? 0 : Math.min(1, (cut + 0.03 - t) / 0.03) * smooth((t - start) / 2.5);
    ML[i] = l2 * gate; MR[i] = r2 * gate; peak = Math.max(peak, Math.abs(ML[i]), Math.abs(MR[i]));
  }
  const g = 0.22 / peak; // well under the key clicks
  for (let i = 0; i < N; i++) { L[i] += ML[i] * g; R[i] += MR[i] * g; }
}

/* one-shots */
const SHOTS = {
  tick(at) { // a subpixel flickering on: tiny, bright, panned somewhere
    const f = 4000 + rnd() * 5000, pan = rnd() * 1.6 - 0.8, g = 0.04 + rnd() * 0.05;
    for (let k = 0; k < 0.012 * SR; k++) add(at + k, g * Math.exp(-k / (0.0018 * SR)) * Math.sin(2 * Math.PI * f * k / SR), pan);
  },
  key(at, big = false) { // a keyboard click: bright press over a low thock
    const bp = bandpass(2600 + rnd() * 1400, 1.4), g = (big ? 0.5 : 0.32) * (0.75 + rnd() * 0.5), pan = rnd() * 0.3 - 0.15;
    for (let k = 0; k < 0.06 * SR; k++) {
      const t = k / SR;
      const click = bp(white()) * Math.exp(-t / 0.004) * 3;
      const release = k > 0.035 * SR ? bp(white()) * Math.exp(-(t - 0.035) / 0.003) * 1.2 : 0;
      const thock = Math.sin(2 * Math.PI * (big ? 150 : 210) * t) * Math.exp(-t / 0.012) * 0.6;
      add(at + k, g * (click + release + thock), pan);
    }
  },
  enter(at) { SHOTS.key(at, true); },
  click(at) { // a checkbox ticked, a theme switching
    const bp = bandpass(1500, 3);
    for (let k = 0; k < 0.03 * SR; k++) add(at + k, 0.22 * bp(white()) * Math.exp(-k / (0.005 * SR)) * 3);
  },
  pop(at) { // a value updating, a task appearing
    for (let k = 0; k < 0.5 * SR; k++) {
      const t = k / SR, f = 660 + 330 * Math.min(1, t / 0.05);
      add(at + k, 0.12 * Math.sin(2 * Math.PI * f * t) * Math.exp(-t / 0.11) * smooth(t / 0.004));
    }
  },
  cut(at) { // the lights going out: a low thump
    for (let k = 0; k < 0.9 * SR; k++) { const t = k / SR; add(at + k, 0.32 * Math.sin(2 * Math.PI * (52 - 14 * t) * t) * Math.exp(-t / 0.22) * smooth(t / 0.003)); }
  },
};
for (const c of cues) SHOTS[c.kind]?.(Math.round(c.t * SR));

/* gentle fade at the very end, normalise to -1.5 dBFS, write 16-bit PCM */
for (let i = 0; i < N; i++) { const g = Math.min(1, (N - i) / (0.4 * SR)); L[i] *= g; R[i] *= g; }
let peak = 0; for (let i = 0; i < N; i++) peak = Math.max(peak, Math.abs(L[i]), Math.abs(R[i]));
const gain = 0.84 / peak;
const buf = Buffer.alloc(44 + N * 4);
buf.write("RIFF", 0); buf.writeUInt32LE(36 + N * 4, 4); buf.write("WAVE", 8); buf.write("fmt ", 12);
buf.writeUInt32LE(16, 16); buf.writeUInt16LE(1, 20); buf.writeUInt16LE(2, 22); buf.writeUInt32LE(SR, 24);
buf.writeUInt32LE(SR * 4, 28); buf.writeUInt16LE(4, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) {
  buf.writeInt16LE(Math.round(Math.max(-1, Math.min(1, L[i] * gain)) * 32767), 44 + i * 4);
  buf.writeInt16LE(Math.round(Math.max(-1, Math.min(1, R[i] * gain)) * 32767), 46 + i * 4);
}
writeFileSync(outPath, buf);
