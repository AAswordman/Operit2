import { Zlib } from 'fflate';
import { newId } from './gallery';

export interface Point { x: number; y: number }
export interface Size { width: number; height: number }
export interface Source extends Size { uri: string }
export type Region = Point[];

/** Matches the centered contain transform used by the native image below the canvas. */
export function imageFrame(image: Size, canvas: Size) {
  const scale = Math.min(canvas.width / image.width, canvas.height / image.height);
  const width = image.width * scale, height = image.height * scale;
  return { width, height, left: (canvas.width - width) / 2, top: (canvas.height - height) / 2 };
}

/** Keeps selections normalized across keyboard insets, rotations and window resizing. */
export function inImage(point: Point, frame: ReturnType<typeof imageFrame>, start: boolean): Point | null {
  if (!frame.width || !frame.height) return null;
  const horizontal = (point.x - frame.left) / frame.width, vertical = (point.y - frame.top) / frame.height;
  if (start && (horizontal < 0 || horizontal > 1 || vertical < 0 || vertical > 1)) return null;
  return { x: Math.max(0, Math.min(1, horizontal)), y: Math.max(0, Math.min(1, vertical)) };
}

/** Reads source geometry without retaining a native image handle during drawing. */
export async function inspectImage(uri: string): Promise<Source> {
  const source = await Jimp.read((await Tools.Files.readBinary(uri)).contentBase64);
  try {
    const width = await source.getWidth(), height = await source.getHeight();
    return { uri, width, height };
  } finally { await source.release(); }
}

/** Writes the PNG chunk length and CRC over its type and data. */
function chunk(name: string, bytes: Uint8Array): Uint8Array {
  const output = new Uint8Array(bytes.length + 12), view = new DataView(output.buffer);
  view.setUint32(0, bytes.length);
  output.set(Array.from(name, char => char.charCodeAt(0)), 4);
  output.set(bytes, 8);
  let crc = -1;
  for (let index = 4; index < output.length - 4; index++) {
    crc ^= output[index];
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
  }
  view.setUint32(output.length - 4, ~crc);
  return output;
}

/** Encodes compressed bytes for the VFS bridge without browser or Node globals. */
function encode(parts: Uint8Array[]): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  let value = 0, bits = 0, output = '';
  for (const part of parts) for (const byte of part) {
    value = (value << 8) | byte;
    bits += 8;
    while (bits >= 6) {
      bits -= 6;
      output += alphabet[(value >>> bits) & 63];
    }
  }
  if (bits) output += alphabet[(value << (6 - bits)) & 63];
  return output.padEnd(Math.ceil(output.length / 4) * 4, '=');
}

/** Rasterizes the union of closed lassos as transparent pixels in a grayscale-alpha PNG. */
export async function maskPng({ width, height }: Size, regions: Region[]): Promise<string> {
  if (width <= 0 || height <= 0 || width * height > 33554432) throw new Error('Invalid mask dimensions');
  const header = new Uint8Array(13), view = new DataView(header.buffer);
  view.setUint32(0, width); view.setUint32(4, height); header.set([8, 4], 8);
  const parts = [Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10), chunk('IHDR', header)];
  const stream = new Zlib({ level: 1 }, bytes => { parts.push(chunk('IDAT', bytes)); });
  const stride = width * 2 + 1;
  let selected = false;
  for (let top = 0; top < height; top += 64) {
    const rows = Math.min(64, height - top), pixels = new Uint8Array(rows * stride).fill(255);
    for (let row = 0; row < rows; row++) {
      pixels[row * stride] = 0;
      const scan = (top + row + 0.5) / height;
      for (const region of regions) {
        const cuts: number[] = [];
        let previous = region[region.length - 1];
        for (const point of region) {
          if ((point.y > scan) !== (previous.y > scan)) {
            const cross = previous.x + (scan - previous.y) * (point.x - previous.x) / (point.y - previous.y);
            cuts.push(Math.ceil(cross * width - 0.5));
          }
          previous = point;
        }
        cuts.sort((left, right) => left - right);
        for (let index = 0; index < cuts.length; index += 2) {
          const start = cuts[index], end = cuts[index + 1];
          if (start >= end) continue;
          selected = true;
          pixels.fill(0, row * stride + 1 + start * 2, row * stride + 1 + end * 2);
        }
      }
    }
    stream.push(pixels, top + rows === height);
    if (top + rows < height) await new Promise<void>(resolve => setTimeout(resolve, 0));
  }
  if (!selected) throw new Error('Empty selection');
  parts.push(chunk('IEND', new Uint8Array()));
  return encode(parts);
}

/** Saves a versioned mask for the next chat turn without uploading anything. */
export async function saveMask(source: Source, regions: Region[]): Promise<string> {
  const directory = `${ToolPkg.getSpaceDataDir()}/masks`;
  const created = await Tools.Files.mkdir(directory, true);
  if (!created.successful) throw new Error(created.details);
  const path = `${directory}/${newId()}.png`;
  const written = await Tools.Files.writeBinary(path, await maskPng(source, regions));
  if (!written.successful) throw new Error(written.details);
  return path;
}
