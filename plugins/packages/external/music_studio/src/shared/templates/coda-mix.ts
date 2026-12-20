import type { Track } from '../model';
import { makeEffect } from '../presets';

// FL playlist order. Match rendered stem levels, including the stereo bias of
// each recording. FL channel faders alone don't account for the instrument gain.
const parts = [
  // preset           gain    pan   cutoff   low  mid high   room   Haas ms
  ['sample-grand',    1.45,  -.40,   3100,    -2,   3,  -2,   .17,    1.3],
  ['sample-low',      1.21,  -.235,  2100,     0,   0,  -2,   .14,    1.1],
  ['sample-violin',    .71,  -.095,  3500,     0,  -2,  -1,   .21,   -8],
  ['sample-viola',    1.08,   .35,   2700,     4,  -3,  -1,   .18,    1],
  ['sample-cello',    1.39,  -.305,  3600,     6,   4,   2,   .15,    4.1],
  ['sample-bass',     1.28,   .075,  1400,     2,  -6,   0,   .15,    1.4],
  ['cinematic-kit',    .72,  -.015,  6500,    -2,   6,   3,   .32,    0],
  ['cinematic-kit',    .81,   .02,   6500,    -1,   7,   1,   .32,    1.5],
  ['cinematic-kit',    .76,  -.065,  6500,     1,   0,  -7,   .33,    0],
] as const;

export function codaPreset(index: number): string {
  return parts[index][0];
}

export function mixCodaTrack(t: Track, index: number): void {
  const [, gain, pan, cutoff, low, mid, high, room, haasMs] = parts[index];
  t.gain = gain;
  t.pan = pan;
  t.synth.haasMs = haasMs;
  if (t.sample) {
    t.synth.cutoff = cutoff;
    t.synth.release = [.92, .74, .52, .45, .17, .16][index];
    if (index >= 2) t.synth.attack = index >= 4 ? .012 : .065;
  } else if (index === 6) {
    // Shorten the sub tail and bring out the orchestral drum's upper resonance.
    t.synth.decay = .09;
    const body = makeEffect('filter');
    body.params = { cutoff: 117, resonance: 5 };
    body.mix = .40;
    t.effects.push(body);
  }
  const eq = makeEffect('eq');
  eq.params = { low, mid, high };
  const reverb = makeEffect('reverb');
  reverb.mix = room;
  reverb.params = { seconds: 1.75, decay: 1.95 };
  t.effects.push(eq, reverb);
}
