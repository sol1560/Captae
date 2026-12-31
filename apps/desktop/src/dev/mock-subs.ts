// 演示后端：订阅（第 8 批的设计稿）。三个订阅：两个只提醒、一个播客自动下载只要声音；?subs=empty 时一个都没有。
// 真后端：crates/captae-core/src/subs.rs（素材库同一个 SQLite 里的 subs、sub_items 两张表），命令名和这里一样。
import type { MockCtx, MockHandler } from "./mock";
// 图片直接导入（不从 mock.ts 拿 IMG：mock.ts 导入这个文件时 IMG 还没定义）
import bbb from "./img/bbb-frank.jpg";
import edEmo from "./img/ed-emo-proog.jpg";
import edPlat from "./img/ed-platform.jpg";
import sintel1 from "./img/sintel-1.jpg";
import sintel3 from "./img/sintel-3.jpg";
import tos1 from "./img/tos-01.jpg";
import tos5 from "./img/tos-05.jpg";

const IMG = { bbb, edEmo, edPlat, sintel1, sintel3, tos1, tos5 };

const qs = new URLSearchParams(location.search);
const MIN = 60_000;
const H = 60 * MIN;
const NOW = Date.now();

export type MockSub = {
  id: number;
  title: string;
  url: string;
  plat: string;
  kind: "channel" | "playlist" | "podcast" | "live";
  live?: boolean;
  thumb?: string;
  mode: "notify" | "auto";
  fmt: string;
  lastCheck: number;
  error?: string;
};
export type MockSubItem = {
  id: number;
  sub: number;
  title: string;
  url: string;
  thumb?: string;
  dur?: string;
  at: number;
  state: "new" | "queued" | "done" | "failed" | "skipped" | "over";
  onAir?: boolean;
  jobId?: number;
  assetId?: number;
};

const subs: MockSub[] = qs.get("subs") === "empty"
  ? []
  : [
      { id: 1, title: "Blender Studio", url: "https://www.youtube.com/@BlenderStudio/videos", plat: "youtube", kind: "channel", thumb: IMG.bbb, mode: "notify", fmt: "best", lastCheck: NOW - 12 * MIN },
      { id: 2, title: "开放电影幕后", url: "https://space.bilibili.com/12345678/video", plat: "bilibili", kind: "channel", thumb: IMG.sintel1, mode: "notify", fmt: "best", lastCheck: NOW - 12 * MIN },
      { id: 3, title: "开放电影是怎么做出来的", url: "https://example.org/podcast/feed.xml", plat: "", kind: "podcast", thumb: IMG.edPlat, mode: "auto", fmt: "mp3", lastCheck: NOW - 12 * MIN },
      { id: 5, title: "开放电影放映厅", url: "https://live.douyin.com/80000001", plat: "douyin", kind: "live", thumb: IMG.tos5, mode: "auto", fmt: "best", lastCheck: NOW - 30_000, live: true },
      { id: 6, title: "三维课堂", url: "https://live.bilibili.com/1000001", plat: "bilibili", kind: "live", thumb: IMG.edEmo, mode: "notify", fmt: "mp3", lastCheck: NOW - 30_000, live: true },
      ...(qs.has("suberr") ? [{ id: 4, title: "已经不在的播放列表", url: "https://www.youtube.com/playlist?list=PLx", plat: "youtube", kind: "playlist" as const, mode: "notify" as const, fmt: "best", lastCheck: NOW - 3 * H, error: "这个播放列表已经没有了，或者变成了私密的" }] : []),
    ];

const items: MockSubItem[] = qs.get("subs") === "empty"
  ? []
  : [
      { id: 101, sub: 1, title: "Sprite Fright · 幕后：怎么做毛茸茸的蘑菇", url: "https://www.youtube.com/watch?v=sf1", thumb: IMG.tos1, dur: "14:20", at: NOW - 2 * H, state: "new" },
      { id: 102, sub: 2, title: "Sintel 十五周年：重新调色以后的版本", url: "https://www.bilibili.com/video/BV1sintel15", thumb: IMG.sintel3, dur: "15:02", at: NOW - 5 * H, state: "new" },
      { id: 107, sub: 5, title: "今晚连放三部，边看边聊", url: "https://live.douyin.com/80000001", thumb: IMG.tos5, at: NOW - 40 * MIN, state: "queued", jobId: 21, onAir: true },
      { id: 108, sub: 6, title: "从零开始做一个角色", url: "https://live.bilibili.com/1000001", thumb: IMG.edEmo, at: NOW - 70 * MIN, state: "new", onAir: true },
      { id: 109, sub: 5, title: "午间场：Sintel 幕后", url: "https://live.douyin.com/80000001", thumb: IMG.sintel3, dur: "1:42:08", at: NOW - 28 * H, state: "done", assetId: 128 },
      { id: 110, sub: 6, title: "答疑：灯光怎么打", url: "https://live.bilibili.com/1000001", thumb: IMG.edEmo, at: NOW - 29 * H, state: "over" },
      { id: 103, sub: 1, title: "Charge · 开放电影正片", url: "https://www.youtube.com/watch?v=charge1", thumb: IMG.tos5, dur: "4:12", at: NOW - 9 * H, state: "queued", jobId: 21 },
      { id: 104, sub: 3, title: "第 42 期：配乐是怎么写出来的", url: "https://example.org/podcast/42.mp3", thumb: IMG.edPlat, dur: "52:10", at: NOW - 20 * H, state: "done", assetId: 113 },
      { id: 105, sub: 1, title: "Big Buck Bunny 4K 重制花絮", url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ", thumb: IMG.bbb, dur: "10:34", at: NOW - 30 * H, state: "done", assetId: 128 },
      { id: 106, sub: 2, title: "开放电影里的十个彩蛋", url: "https://www.bilibili.com/video/BV1eggs", thumb: IMG.edEmo, dur: "8:45", at: NOW - 50 * H, state: "skipped" },
    ];

const view = () => ({
  subs: subs.map((s) => ({ ...s, fresh: items.filter((i) => i.sub === s.id && i.state === "new").length })),
  items: [...items].sort((a, b) => b.at - a.at),
  every: 6,
});
const changed = (ctx: MockCtx) => ctx.emit({ type: "subs" } as never);

export const subsHandlers: Record<string, MockHandler> = {
  subs_list: () => view(),
  sub_add: ({ url, mode, fmt }, ctx) => {
    const id = Math.max(0, ...subs.map((s) => s.id)) + 1;
    const room = String(url).includes("live.");
    subs.push({ id, title: room ? "新订阅的直播间" : "新订阅的频道", url: String(url), plat: room ? "douyin" : "youtube", kind: room ? "live" : "channel", mode: mode === "auto" ? "auto" : "notify", fmt: String(fmt ?? "best"), lastCheck: Date.now() });
    changed(ctx);
    return view();
  },
  sub_update: ({ id, mode, fmt }, ctx) => {
    const s = subs.find((x) => x.id === Number(id));
    if (s) {
      if (mode) s.mode = mode;
      if (fmt) s.fmt = fmt;
    }
    changed(ctx);
    return view();
  },
  sub_remove: ({ id }, ctx) => {
    const i = subs.findIndex((x) => x.id === Number(id));
    if (i >= 0) subs.splice(i, 1);
    changed(ctx);
    return view();
  },
  sub_check: (_a, ctx) => {
    for (const s of subs) s.lastCheck = Date.now();
    changed(ctx);
    return view();
  },
  sub_item: ({ id, act }, ctx) => {
    const it = items.find((x) => x.id === Number(id));
    if (it) it.state = act === "skip" ? "skipped" : act === "new" ? "new" : "queued";
    changed(ctx);
    return view();
  },
};
