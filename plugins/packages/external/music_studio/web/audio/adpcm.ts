// IMA differential PCM. Interleaved channels have independent predictor state.
// Every clip starts at zero, low nibble first. No container or block headers.
const steps = [7,8,9,10,11,12,13,14,16,17,19,21,23,25,28,31,34,37,41,45,50,55,60,66,73,
  80,88,97,107,118,130,143,157,173,190,209,230,253,279,307,337,371,408,449,494,544,
  598,658,724,796,876,963,1060,1166,1282,1411,1552,1707,1878,2066,2272,2499,2749,
  3024,3327,3660,4026,4428,4871,5358,5894,6484,7132,7845,8630,9493,10442,11487,
  12635,13899,15289,16818,18500,20350,22385,24623,27086,29794,32767];
const adjust = [-1,-1,-1,-1,2,4,6,8];
class Predictor {
  value = 0;
  index = 0;
  advance(code: number): number {
    const step = steps[this.index];
    const delta = (step >> 3) + (code & 4 ? step : 0) + (code & 2 ? step >> 1 : 0) + (code & 1 ? step >> 2 : 0);
    this.value = Math.max(-32768, Math.min(32767, this.value + (code & 8 ? -delta : delta)));
    this.index = Math.max(0, Math.min(88, this.index + adjust[code & 7]));
    return this.value / 32768;
  }
}
export function packClip(pcm: Float32Array, channels: number): Uint8Array {
  const out = new Uint8Array(Math.ceil(pcm.length / 2)), states = [new Predictor(), new Predictor()];
  for (let i=0; i<pcm.length; i++) {
    const state = states[i%channels], diff = Math.round(pcm[i]*32767) - state.value;
    const code = (diff < 0 ? 8 : 0) | Math.min(7, Math.floor(4*Math.abs(diff)/steps[state.index]));
    state.advance(code);
    out[i>>1] |= code << ((i&1)*4);
  }
  return out;
}
export function unpackClip(data: string, frames: number, channels: number): Float32Array {
  const raw = atob(data), out = new Float32Array(frames*channels), states = [new Predictor(), new Predictor()];
  if (raw.length !== Math.ceil(out.length/2)) throw Error("采样数据不完整");
  for (let i=0; i<out.length; i++) out[i] = states[i%channels].advance((raw.charCodeAt(i>>1) >> ((i&1)*4)) & 15);
  return out;
}
