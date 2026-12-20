import { emptyProject, type Project } from '../model';
import { makeTrack, makeEffect } from '../presets';
import { MIDI_DEMOS } from './midi-data';
import { codaPreset, mixCodaTrack } from './coda-mix';
import { FIELD_MIX } from './field-mix';

export const MIDI_DEMO_DESCRIPTION = '游戏配乐、Operit 2 宣传片配乐和巴赫钢琴前奏曲，均可逐轨编辑。';
const GM_NAMES: Record<number, string> = { 0: '钢琴', 1: '明亮钢琴', 8: '钢片琴', 9: '钟琴', 10: '八音盒', 12: '马林巴', 21: '手风琴', 33: '指弹贝斯', 40: '小提琴', 41: '中提琴', 42: '大提琴', 44: '拨弦弦乐', 45: '弦乐颤音', 48: '弦乐群', 66: '次中音萨克斯', 72: '短笛', 75: '排箫', 80: '方波主奏', 82: '汽笛主奏', 119: '反向镲片' };
function presetFor(program: number, drums: boolean): string {
  if (drums) return 'analog-kit';
  if (program <= 3) return 'felt-piano';
  if (program <= 7) return 'fm-keys';
  if (program <= 15) return program === 12 ? 'soft-pluck' : 'starlight-bell';
  if (program <= 23) return 'organ';
  if (program >= 32 && program <= 39) return 'fm-bass';
  if (program >= 40 && program <= 51) return program === 44 ? 'soft-pluck' : 'string-ensemble';
  if (program >= 56 && program <= 71) return 'brass-ensemble';
  if (program >= 72 && program <= 79) return 'soft-pluck';
  if (program >= 80 && program <= 87) return 'neon-lead';
  if (program === 119) return 'aether-air';
  return 'fm-keys';
}
export function midiProject(template: string): Project {
  const source = MIDI_DEMOS.find(d => d.id === template);
  if (!source) throw new Error(`Unknown MIDI demo: ${template}`);
  const p = emptyProject(source.title);
  const score = template === 'operit-coda', bach = template === 'bach-prelude';
  p.bpm = 60_000_000 / source.tempoMicroseconds; p.beatsPerBar = source.beatsPerBar;
  p.bars = Math.ceil(source.endBeat / p.beatsPerBar); p.masterGain = score ? 1 : bach ? .84 : .58;
  p.loop = { enabled: false, start: 0, end: p.bars * p.beatsPerBar };
  p.tracks = source.tracks.map((input, i) => {
    const drums = input.channel === 9;
    const preset = score ? codaPreset(i) : presetFor(input.program, drums);
    const t = makeTrack(preset, i);
    t.id = `midi_t${input.index}`;
    t.name = `${String(i + 1).padStart(2, '0')} / ${input.name || (drums ? '鼓组' : GM_NAMES[input.program] ?? `GM ${input.program + 1}`)}`;
    // Static CC7/CC10 controls map to the studio mixer. GM patches remain an approximation.
    t.gain = (drums ? .52 : input.program >= 32 && input.program <= 39 ? .48 : .32) * input.volume / 100;
    t.pan = Math.max(-1, Math.min(1, (input.pan - 64) / 63));
    if (input.expression) {
      t.automation.push({ target: 'level', points: input.expression.map(([tick, value]) => ({
        beat: tick / source.ppq, value: value / 127,
      })) });
    }
    if (!drums && input.program >= 72 && input.program <= 79) {
      t.synth.wave = 'triangle'; t.synth.waveB = 'sine'; t.synth.blend = .2;
      t.synth.attack = .018; t.synth.sustain = .76; t.synth.decay = .1; t.synth.release = .14;
      t.synth.noiseLevel = .055; t.synth.lfoRate = 4.8; t.synth.lfoDepth = .14;
    }
    if (t.preset === 'string-ensemble' || input.program === 44 && !drums) {
      t.synth.attack = .03; t.synth.release = .12; t.synth.oscBOctave = 0;
    }
    if (t.preset === 'starlight-bell') t.gain *= .74;
    if (t.preset === 'neon-lead') { t.synth.wave = 'square'; t.synth.waveB = 'triangle'; t.synth.unison = t.synth.unisonB = 1; t.synth.release = .08; }
    if (score) {
      mixCodaTrack(t, i);
    } else if (bach) {
      t.name = i ? '02 / 钢琴 · 右手' : '01 / 钢琴 · 左手';
      t.gain = i ? .74 : .64; t.pan = i ? .13 : -.13;
      t.synth.brightness = .54;
      t.synth.release = i ? 1.08 : .6;
    }
    if (!drums && !score) {
      const reverb = makeEffect('reverb');
      reverb.mix = bach ? .26 : .12;
      t.effects.push(reverb);
    }
    t.notes = input.notes.map(([pitch, tick, duration, velocity], j) => ({
      id: `m${input.index}n${j}`, pitch, start: tick / source.ppq,
      // The second source contains zero-length notes: use the editor's minimum gate.
      duration: Math.max(.01, duration / source.ppq), velocity: Math.max(.01, velocity / 127),
    }));
    return t;
  });
  // Navigation blocks only; no inferred verse/drop labels.
  p.sections = Array.from({ length: Math.ceil(p.bars / 16) }, (_, i) => ({
    id: `midi_section_${i}`, name: `MIDI · ${i * 16 + 1}–${Math.min(p.bars, (i + 1) * 16)}`,
    start: i * 16 * p.beatsPerBar, length: Math.min(16, p.bars - i * 16) * p.beatsPerBar,
    color: p.tracks[i % p.tracks.length].color,
  }));
  if (template === 'field-of-hopes-and-dreams') {
    const notes = new Map(p.tracks.map(track => [track.id, track.notes]));
    p.tracks = FIELD_MIX.map(settings => ({ ...JSON.parse(JSON.stringify(settings)), notes: notes.get(settings.id) ?? [] }));
  }
  return p;
}
