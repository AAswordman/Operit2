const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const CARD_KEYWORDS = ["chara", "ccv3"];
const BASE64_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function base64ToBytes(value: string): Uint8Array {
  const clean = value.replace(/[\s=]/g, "");
  const bytes = new Uint8Array(Math.floor((clean.length * 3) / 4));
  let buffer = 0;
  let bits = 0;
  let written = 0;
  for (const character of clean) {
    const digit = BASE64_ALPHABET.indexOf(character);
    if (digit < 0) throw new Error("角色卡中的 base64 数据无效");
    buffer = (buffer << 6) | digit;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes[written++] = (buffer >>> bits) & 0xff;
    }
  }
  return bytes.subarray(0, written);
}

function latin1(bytes: Uint8Array): string {
  let text = "";
  for (let start = 0; start < bytes.length; start += 4096) {
    text += String.fromCharCode(...bytes.subarray(start, Math.min(start + 4096, bytes.length)));
  }
  return text;
}

function utf8(bytes: Uint8Array): string {
  let text = "";
  let index = 0;
  while (index < bytes.length) {
    const lead = bytes[index++];
    if (lead < 0x80) {
      text += String.fromCharCode(lead);
      continue;
    }
    let code = 0;
    let extra = 0;
    if (lead >= 0xf0) {
      code = lead & 0x07;
      extra = 3;
    } else if (lead >= 0xe0) {
      code = lead & 0x0f;
      extra = 2;
    } else if (lead >= 0xc0) {
      code = lead & 0x1f;
      extra = 1;
    } else {
      throw new Error("角色卡文本编码无效");
    }
    for (let offset = 0; offset < extra; offset++) {
      if (index >= bytes.length) throw new Error("角色卡文本编码不完整");
      code = (code << 6) | (bytes[index++] & 0x3f);
    }
    text += String.fromCodePoint(code);
  }
  return text;
}

function readUint32(bytes: Uint8Array, offset: number): number {
  return (
    ((bytes[offset] << 24) | (bytes[offset + 1] << 16) | (bytes[offset + 2] << 8) | bytes[offset + 3]) >>> 0
  );
}

export function extractTavernJsonFromPng(base64: string): string {
  const bytes = base64ToBytes(base64);
  if (bytes.length < 8 || PNG_SIGNATURE.some((value, index) => bytes[index] !== value)) {
    throw new Error("所选文件不是有效的 PNG 图片");
  }
  let offset = 8;
  while (offset + 8 <= bytes.length) {
    const length = readUint32(bytes, offset);
    const type = latin1(bytes.subarray(offset + 4, offset + 8));
    const start = offset + 8;
    const end = start + length;
    if (end + 4 > bytes.length) break;
    if (type === "tEXt") {
      const data = bytes.subarray(start, end);
      const separator = data.indexOf(0);
      if (separator > 0 && CARD_KEYWORDS.includes(latin1(data.subarray(0, separator)))) {
        const text = utf8(base64ToBytes(latin1(data.subarray(separator + 1))));
        try {
          JSON.parse(text);
        } catch (error) {
          throw new Error("PNG 中的角色卡 JSON 无法解析：" + String(error));
        }
        return text;
      }
    }
    if (type === "IEND") break;
    offset = end + 4;
  }
  throw new Error("这张 PNG 里没有酒馆角色卡数据");
}
