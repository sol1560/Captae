// fileName.ts 的测试：设置里的文件名预览要和核心库起的名字一样（同一组例子：crates/captae-core/src/naming_cases.json，
// 核心库那边是 naming.rs 的 shared_cases）。
// 运行：node --test apps/desktop/src/lib/fileName.test.mjs（Node 22.18 以上能直接读 .ts；不用装任何东西）
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { renderName } from "./fileName.ts";

const { fields, cases } = JSON.parse(readFileSync(new URL("../../../../crates/captae-core/src/naming_cases.json", import.meta.url), "utf8"));

test("和核心库共用的例子", () => {
  assert.ok(cases.length >= 20);
  for (const c of cases) assert.equal(renderName(c.template, { ...fields, ...c.fields }, c.tail ?? "").join("/"), c.want, JSON.stringify(c));
});

test("标题太长时先截标题，编号留着", () => {
  const [name] = renderName("{title} [{id}]", { ...fields, title: "中".repeat(200) });
  assert.ok(new TextEncoder().encode(name).length <= 150 && name.endsWith("中 [aqz-KE-bpKQ]"), name);
});
