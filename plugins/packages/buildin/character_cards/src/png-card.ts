const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/** Decodes canonical Base64 without relying on browser-only globals. */
export function base64Bytes(value: string): Uint8Array {
  if (value.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(value)) throw new Error("Invalid Base64");
  const bytes = new Uint8Array(value.length / 4 * 3); let buffer = 0, bits = 0, written = 0;
  for (const character of value.replace(/=+$/, "")) {
    buffer = (buffer << 6) | alphabet.indexOf(character); bits += 6;
    if (bits >= 8) { bits -= 8; bytes[written++] = (buffer >>> bits) & 255; }
  }
  if ((buffer & ((1 << bits) - 1)) !== 0) throw new Error("Invalid Base64 padding");
  return bytes.subarray(0, written);
}

/** Rejects malformed UTF-8 rather than silently changing character-card text. */
export function utf8Text(bytes: Uint8Array): string {
  const parts: string[] = [];
  for (let start = 0; start < bytes.length;) {
    let end = Math.min(start + 4096, bytes.length);
    while (end < bytes.length && end < start + 4100 && (bytes[end] & 0xc0) === 0x80) end++;
    parts.push(decodeURIComponent(Array.from(bytes.subarray(start, end), byte => "%" + byte.toString(16).padStart(2, "0")).join("")));
    start = end;
  }
  return parts.join("");
}

/** Reads PNG text metadata, validates chunk integrity and selects CCv3 explicitly when present. */
export function extractTavernJsonFromPng(bytes: Uint8Array): string {
  const crcTable = Uint32Array.from({ length: 256 }, (_, value) => {
    for (let bit = 0; bit < 8; bit++) value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
    return value >>> 0;
  });
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const cards = new Map<string, Uint8Array>(); let offset = 8, imageData = false;
  if (bytes.length < 33 || view.getUint32(0) !== 0x89504e47 || view.getUint32(4) !== 0x0d0a1a0a) throw new Error("Invalid PNG signature");
  while (offset + 12 <= bytes.length) {
    const length = view.getUint32(offset), start = offset + 8, end = start + length;
    if (end + 4 > bytes.length) throw new Error("Truncated PNG chunk");
    const type = String.fromCharCode(...bytes.subarray(offset + 4, start));
    let crc = 0xffffffff;
    for (let index = offset + 4; index < end; index++) crc = crcTable[(crc ^ bytes[index]) & 255] ^ (crc >>> 8);
    if (((crc ^ 0xffffffff) >>> 0) !== view.getUint32(end)) throw new Error("Invalid PNG CRC");
    if (offset === 8 && (type !== "IHDR" || length !== 13)) throw new Error("Missing PNG header");
    if (type === "IDAT") imageData = true;
    if (type === "tEXt") {
      const data = bytes.subarray(start, end), separator = data.indexOf(0);
      const key = separator > 0 && separator <= 79 ? String.fromCharCode(...data.subarray(0, separator)) : "";
      if (key === "chara" || key === "ccv3") {
        if (cards.has(key)) throw new Error("Duplicate PNG card metadata: " + key);
        cards.set(key, data.subarray(separator + 1));
      }
    }
    if (type === "IEND") {
      if (length !== 0 || end + 4 !== bytes.length || !imageData) throw new Error("Invalid PNG ending");
      const key = cards.has("ccv3") ? "ccv3" : "chara", encoded = cards.get(key);
      if (encoded === undefined) throw new Error("PNG has no Tavern character card");
      return utf8Text(base64Bytes(utf8Text(encoded)));
    }
    offset = end + 4;
  }
  throw new Error("Missing PNG ending");
}
