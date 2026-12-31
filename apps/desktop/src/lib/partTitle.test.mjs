// partTitle.ts 的测试（例子和核心库 sites/bilibili.rs 的 part_names 一样）。
// 运行：node --test apps/desktop/src/lib/partTitle.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { splitPart } from "./partTitle.ts";

const u = "https://www.bilibili.com/video/BV1LpD3YsETa?p=2";

test("拆出分集名", () => {
  assert.deepEqual(splitPart("一套课 p02 第二讲", u), ["一套课", "p02 第二讲"]);
  assert.deepEqual(splitPart("一套课 p02", u), ["一套课", "p02"]);
  assert.deepEqual(splitPart("一套课 p02 第二讲", "", "https://www.bilibili.com/video/BV1LpD3YsETa/?spm_id_from=333&p=2"), ["一套课", "p02 第二讲"]);
  assert.deepEqual(splitPart("一套课 p120 第 120 讲", "https://www.bilibili.com/video/BV1LpD3YsETa?p=120"), ["一套课", "p120 第 120 讲"]);
});

test("对不上的、别的网站的不拆", () => {
  assert.equal(splitPart("一套课 p03 第三讲", u), null);
  assert.equal(splitPart("一套课 p022", u), null);
  assert.equal(splitPart("一个视频 p02 花絮", "https://www.bilibili.com/video/BV1LpD3YsETa"), null);
  assert.equal(splitPart("A p02 b", "https://example.com/video/x?p=2"), null);
  assert.equal(splitPart("本地文件", "", null, undefined), null);
});
