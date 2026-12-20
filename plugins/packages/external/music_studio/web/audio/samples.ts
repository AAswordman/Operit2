import type { Project, Sample } from "../../src/shared/model";
import { BANK } from "./sample-bank";
import { unpackClip } from "./adpcm";

// Resolve the compact bank only in the UI bundle. Neither worker embeds a copy
// or decodes compressed audio on its realtime thread.
export function clipPcm(sample: Sample): Float32Array {
  return unpackClip(sample.data ?? BANK[sample.source], sample.frames, sample.channels);
}
export function sampleBuffers(project: Project): (Float32Array|null)[] {
  return project.tracks.map(track => track.sample ? clipPcm(track.sample) : null);
}
