import { readFileSync } from "node:fs";
const image = readFileSync(new URL("../resources/operit-avatar.png", import.meta.url));

/** Inserts standards-compliant text chunks into the existing real PNG resource. */
export function cardPng(entries) {
  return Buffer.concat([image.subarray(0, -12), ...entries.map(([key, value]) => {
    const data = Buffer.concat([Buffer.from(key + "\0"), Buffer.isBuffer(value) ? value : Buffer.from(Buffer.from(JSON.stringify(value)).toString("base64"))]);
    const chunk = Buffer.alloc(data.length + 12); chunk.writeUInt32BE(data.length); chunk.write("tEXt", 4); data.copy(chunk, 8);
    let crc = -1;
    for (const byte of chunk.subarray(4, -4)) {
      crc ^= byte;
      for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
    }
    chunk.writeUInt32BE((crc ^ -1) >>> 0, chunk.length - 4); return chunk;
  }), image.subarray(-12)]);
}
