import assert from "node:assert/strict";
import test from "node:test";
import { loadModule, plain } from "./runtime.mjs";
import { cardPng } from "./png-fixture.mjs";
const codec = loadModule("src/png-card.ts");
const v2 = { spec: "chara_card_v2", spec_version: "2.0", data: { name: "测试 Русский 😀", description: "说明" } };
const v3 = { spec: "chara_card_v3", spec_version: "3.0", data: { ...v2.data, name: "新版角色" } };

for (const entries of [[["chara", v2]], [["ccv3", v3]], [["chara", v2], ["ccv3", v3]], [["ccv3", v3], ["chara", v2]]]) {
  test("reads real PNG and chooses metadata independently of order: " + entries.map(([key]) => key), () => {
    const expected = entries.some(([key]) => key === "ccv3") ? v3 : v2;
    assert.deepEqual(JSON.parse(codec.extractTavernJsonFromPng(cardPng(entries))), expected);
  });
}
test("rejects broken structure, checksum, duplicate metadata and invalid encodings", () => {
  const png = cardPng([["chara", v2]]), corrupt = Buffer.from(png); corrupt[20] ^= 1;
  for (const bytes of [Buffer.from("{}"), png.subarray(0, -1), corrupt, cardPng([]), cardPng([["chara", v2], ["chara", v2]]),
    cardPng([["chara", Buffer.from("====")]]), cardPng([["chara", Buffer.from(Buffer.from([0xc2, 0x41]).toString("base64"))]])]) {
    assert.throws(() => codec.extractTavernJsonFromPng(bytes));
  }
});
test("extracts large metadata without spreading bytes onto the JS call stack", () => {
  const card = { ...v2, data: { ...v2.data, description: "长文本".repeat(50000) } };
  assert.deepEqual(JSON.parse(codec.extractTavernJsonFromPng(cardPng([["chara", card]]))), card);
});
test("character files use signatures on extensionless VFS paths and preserve PNG avatar bytes", async () => {
  for (const [bytes, format] of [[cardPng([["chara", v2]]), "tavern"], [Buffer.from("\uFEFF" + JSON.stringify(v2)), "operit"]]) {
    const api = loadModule("src/import-source.ts", { Tools: { Files: { async readBinary(path) { assert.equal(path, "/picked/opaque"); return { size: bytes.length, contentBase64: bytes.toString("base64") }; } } } });
    const input = plain(await api.readCharacterImport({ kind: "file", path: "/picked/opaque" }, "operit"));
    assert.equal(input.format, format); assert.deepEqual(JSON.parse(input.content), v2);
    assert.equal(input.avatarBase64, format === "tavern" ? bytes.toString("base64") : undefined);
  }
});
