import assert from "node:assert/strict";
import test from "node:test";
import { loadModule } from "./runtime.mjs";

function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "latin1");
  return Buffer.concat([head, data, Buffer.alloc(4)]);
}

function pngWithText(keyword, value) {
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const text = Buffer.concat([Buffer.from(keyword + "\0", "latin1"), Buffer.from(value, "latin1")]);
  return Buffer.concat([signature, chunk("tEXt", text), chunk("IEND", Buffer.alloc(0))]);
}

test("extracts a tavern card from a PNG tEXt chunk", () => {
  const card = { spec: "chara_card_v2", spec_version: "2.0", data: { name: "测试角色", description: "说明" } };
  const encoded = Buffer.from(JSON.stringify(card), "utf8").toString("base64");
  const png = pngWithText("chara", encoded);
  const { extractTavernJsonFromPng } = loadModule("src/png-card.ts");
  assert.deepEqual(JSON.parse(extractTavernJsonFromPng(png.toString("base64"))), card);
});

test("accepts the ccv3 keyword", () => {
  const card = { spec: "chara_card_v3", spec_version: "3.0", data: { name: "v3" } };
  const encoded = Buffer.from(JSON.stringify(card), "utf8").toString("base64");
  const png = pngWithText("ccv3", encoded);
  const { extractTavernJsonFromPng } = loadModule("src/png-card.ts");
  assert.deepEqual(JSON.parse(extractTavernJsonFromPng(png.toString("base64"))), card);
});

test("rejects a PNG without card data", () => {
  const png = pngWithText("Software", "Operit");
  const { extractTavernJsonFromPng } = loadModule("src/png-card.ts");
  assert.throws(() => extractTavernJsonFromPng(png.toString("base64")), /没有酒馆角色卡数据/);
});

test("rejects a file that is not a PNG", () => {
  const { extractTavernJsonFromPng } = loadModule("src/png-card.ts");
  assert.throws(() => extractTavernJsonFromPng(Buffer.from("{}").toString("base64")), /不是有效的 PNG/);
});