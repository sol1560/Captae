// 演示后端 · 1.0 桌面端设计稿（D1）：libmpv 播放器、剪辑方案、关键帧、搜画面、Captae Engine 的演示命令。
// 只有界面的骨架，没有真后端：命令名和返回结构是给正式实现留的口子（PLAN 第 3 节 C、D、E），做真后端时照着接。
// 画面用 dev/img/ 的开放电影剧照顶替：同一张剧照按不同的位置裁出几张，当成不同镜头的帧。
//
// 网址参数（和 mock.ts、mock-library.ts 的一起用）：
//   &mpv=loading    播放器一直停在「还没出第一帧」
//   &mpv=cant       这台电脑上原生播放器不可用（Linux 上的退路）
//   &edl=3          124 号（Sintel · 完整版短片）已经标了 3 段；&edl=cut3 是按字幕删掉了 3 句
//   &exp=run        导出停在 47%；&exp=done 一点导出马上做完
//   &vis=nomodel    搜画面的模型还没下；downloading 下载到 38%；indexing 看到第 37 条；off 关着；unusable 模型自检没过（不带就是都看完了）
//   &eng=update     yt-dlp 有新版；updating 正在更新；rolledback 新版自检没过、已经退回
// 命令挂到素材库那张表上（mock-library.ts 的 libraryHandlers），同名的以这里为准（逐句字幕换成更全的一份）。
import type { Asset } from "@/pages/library/model";
import { cutLines, NO_EDL, type Edl } from "@/pages/library/player/edl";
import type { MockCtx, MockHandler } from "./mock";
import { libOf, libraryHandlers } from "./mock-library";
import { mockAppVersion } from "./mock-update";
import { MOCK_SERVER_VERSION } from "./mock-web";

const qs = new URLSearchParams(location.search);
const MPV = qs.get("mpv");
const EDL = qs.get("edl");
const EXP = qs.get("exp");
const VIS = qs.get("vis") ?? "ready";
const ENG = qs.get("eng");
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/* ---------------- 剧照裁成几张，当不同镜头的帧 ---------------- */

const loaded = new Map<string, Promise<HTMLImageElement>>();
function load(src: string): Promise<HTMLImageElement> {
  let p = loaded.get(src);
  if (!p) {
    p = new Promise((ok, bad) => {
      const im = new Image();
      im.onload = () => ok(im);
      im.onerror = () => bad(new Error("剧照没读到"));
      im.src = src;
    });
    loaded.set(src, p);
  }
  return p;
}

/** 从一张剧照里裁一块 16:9：cx、cy 是中心（0..1），w 是占原图宽度的比例 */
async function crop(src: string, cx: number, cy: number, w: number, out = 320): Promise<string> {
  const im = await load(src);
  const cw = Math.min(im.naturalWidth * w, (im.naturalHeight * 16) / 9);
  const ch = (cw * 9) / 16;
  const x = Math.max(0, Math.min(im.naturalWidth - cw, im.naturalWidth * cx - cw / 2));
  const y = Math.max(0, Math.min(im.naturalHeight - ch, im.naturalHeight * cy - ch / 2));
  const c = document.createElement("canvas");
  c.width = out;
  c.height = Math.round((out * 9) / 16);
  c.getContext("2d")!.drawImage(im, x, y, cw, ch, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.82);
}

/** 每张剧照裁 5 个位置 */
const SPOTS: [number, number, number][] = [
  [0.5, 0.5, 0.74],
  [0.3, 0.45, 0.52],
  [0.68, 0.5, 0.5],
  [0.42, 0.55, 0.62],
  [0.6, 0.4, 0.66],
];
const shotCache = new Map<string, Promise<string[]>>();
function shots(srcs: string[]): Promise<string[]> {
  const k = srcs.join("|");
  let p = shotCache.get(k);
  if (!p) {
    p = Promise.all(srcs.flatMap((s) => SPOTS.map(([x, y, w]) => crop(s, x, y, w))));
    shotCache.set(k, p);
  }
  return p;
}

/** 这条素材是哪一部片子的：用它那一部的剧照 */
function stillsOf(a: Asset, ctx: MockCtx): string[] {
  const i = ctx.img;
  const t = a.title;
  if (/Sintel/i.test(t)) return [i.sintel1, i.sintel3];
  if (/Big Buck/i.test(t)) return [i.bbb];
  if (/Tears/i.test(t) || /夜景/.test(t)) return [i.tos1, i.tos5];
  if (/Elephants/i.test(t)) return [i.edEmo, i.edPlat];
  return a.thumb ? [a.thumb] : [i.tos1];
}

/** 一条视频大约分成多少个镜头（演示用）：同一个镜头里的帧是同一张图 */
const shotLen = (a: Asset) => Math.max(3, (a.durS ?? 60) / 22);
const shotIndex = (a: Asset, at: number, n: number) => (Math.floor(at / shotLen(a)) * 7 + a.id) % n;

async function frameAt(a: Asset, at: number, ctx: MockCtx): Promise<string> {
  const L = await shots(stillsOf(a, ctx));
  return L[shotIndex(a, at, L.length)];
}

/* ---------------- 逐句字幕（比 mock-library.ts 的那份全：124 号是整片的，逐句剪用） ---------------- */

type Line = [number, number, string];
const LINES: Record<number, Line[]> = {
  128: [
    [12, 16, "清晨的草地上，露水还没有干。"],
    [83, 88, "大兔子从树洞里钻出来，伸了一个很长的懒腰。"],
    [131, 136, "一只蝴蝶落在他的鼻尖上，他屏住呼吸不敢动。"],
    [185, 190, "三只捣蛋鬼躲在石头后面，拿松果瞄准了蝴蝶。"],
    [305, 310, "兔子看着被打落的蝴蝶，终于生气了。"],
    [402, 407, "他削好一根树枝，做成了一把弓。"],
    [512, 517, "陷阱一个接一个，捣蛋鬼们被吊在了树上。"],
    [601, 606, "最后，兔子又躺回草地上，蝴蝶飞了回来。"],
  ],
  117: [
    [8, 12, "一只兔子，三个捣蛋鬼，和一只蝴蝶。"],
    [24, 28, "这个夏天，兔子决定不再忍了。"],
  ],
  124: [
    [12, 16.4, "这场雪下了三天，路早就看不见了。"],
    [21, 25.2, "你一个人上山，是来找什么的？"],
    [40, 45.1, "我在找一条龙，小小的，翅膀上有一道伤。"],
    [52, 56.3, "龙？这一带很多年没人见过龙了。"],
    [63, 68.2, "它叫 Scales，是我在城里的屋顶上捡到的。"],
    [96, 101, "那时候它还不会飞，连墙头都爬不上去。"],
    [118, 123.4, "我给它包好翅膀，它就一直跟着我。"],
    [150, 155.6, "后来有一天，一条大龙把它从我手里叼走了。"],
    [212, 217.2, "她背着刀穿过雪山，一路打听那条龙的下落。"],
    [248, 252, "Sintel，你不该一个人来这里。"],
    [301, 306.3, "集市上的人说，往北走，过了那座吊桥。"],
    [365, 370, "桥早就断了，只剩几根绳子。"],
    [430, 433.5, "那就从绳子上过去。"],
    [488, 493.2, "老人说，龙往北边的山谷飞去了。"],
    [540, 545, "山谷里有一个洞，夜里会亮。"],
    [612, 617.4, "我走了这么远，不会在这里停下。"],
    [690, 695.5, "洞口很窄，她把刀咬在嘴里爬了进去。"],
    [760, 766, "洞穴深处传来熟悉的叫声。"],
    [801, 806, "是你吗？你长这么大了。"],
    [838, 843.2, "对不起，我没有认出你。"],
  ],
  122: [
    [55, 60, "阿姆斯特丹的老教堂，现在是我们的实验室。"],
    [301, 306, "如果机器人赢了，这座城市就没有明天。"],
    [655, 660, "我们只有一次机会，把那段记忆找回来。"],
  ],
  113: [
    [95, 101, "开放电影的素材全都公开，谁都可以拿去重新剪。"],
    [420, 426, "兔子那一部是 Blender 基金会的第二部开放电影。"],
    [1310, 1317, "Sintel 是第三部，主角是一个找龙的女孩。"],
  ],
};

function searchCues(ctx: MockCtx, q: string, limitPer = 3, kind?: string | null) {
  const text = q.trim().toLowerCase();
  if (!text) return { total: 0, assets: 0, groups: [] };
  const groups: { asset: Asset; lines: { start: number; end: number; text: string }[]; more: number }[] = [];
  let total = 0;
  for (const [id, L] of Object.entries(LINES)) {
    const a = libOf(ctx).get(Number(id));
    if (!a || (kind && a.type !== kind)) continue;
    const hit = L.filter(([, , x]) => x.toLowerCase().includes(text)).map(([start, end, x]) => ({ start, end, text: x }));
    if (!hit.length) continue;
    total += hit.length;
    groups.push({ asset: { ...a, tags: [...a.tags] }, lines: hit.slice(0, limitPer), more: Math.max(0, hit.length - limitPer) });
  }
  groups.sort((x, y) => y.asset.created_at - x.asset.created_at);
  return { total, assets: groups.length, groups };
}

/* ---------------- 关键帧、剪辑方案 ---------------- */

/** 关键帧的位置（秒）：间隔 2–8 秒不等，像真的片子 */
function keyframes(a: Asset): number[] {
  const d = a.durS ?? 0;
  const gaps = [4, 2, 6, 4, 8, 2, 4, 4, 6, 2];
  const out: number[] = [];
  for (let t = 0, i = a.id; t < d; t += gaps[i++ % gaps.length]) out.push(t);
  return out;
}
const snap = (L: number[], t: number) => L.reduce((b, x) => (Math.abs(x - t) < Math.abs(b - t) ? x : b), L[0] ?? 0);

// 剪辑方案：结构和真后端一样（核心库 edl.rs，带版本号 v）；按字幕删句子用界面那份算法（edl.ts，和核心库同一套规则）
const edls = new Map<number, Edl>();
function edlOf(a: Asset): Edl {
  let e = edls.get(a.id);
  if (!e) {
    e = { ...NO_EDL };
    if (a.id === 124 && EDL === "3") {
      const K = keyframes(a);
      e.segments = [
        { id: 1, start: snap(K, 38), end: 68.4 },
        { id: 2, start: snap(K, 208), end: 232 },
        { id: 3, start: snap(K, 752), end: 774.5 },
      ];
    }
    if (a.id === 124 && EDL === "cut3")
      e = cutLines(
        a.durS ?? 0,
        e,
        [52, 63, 96],
        (LINES[a.id] ?? []).map(([start, end]) => ({ start, end })),
      );
    edls.set(a.id, e);
  }
  return e;
}

/* ---------------- 搜画面 ---------------- */

type FrameHit = { at: number; thumb: string; score: number };
/** 演示的画面命中：查询里的字 → 哪条素材的哪几秒。分数是 S2 实测的量级（英文 0.17–0.26，中文 0.10–0.22） */
const FRAME_HITS: { test: RegExp; hits: [number, number[], number][] }[] = [
  {
    test: /sintel/i,
    hits: [
      [124, [40, 212, 488, 690, 801, 838], 0.23],
      [127, [7, 21, 38], 0.21],
    ],
  },
  {
    test: /猫/,
    hits: [
      [128, [131, 185, 305, 512], 0.14],
      [115, [4], 0.13],
    ],
  },
  { test: /蝴蝶/, hits: [[128, [131, 601], 0.16]] },
  { test: /兔子/, hits: [[128, [83, 305, 402, 601], 0.19], [117, [8, 24], 0.17]] },
  { test: /龙/, hits: [[124, [150, 760, 801], 0.18]] },
  // 图片素材也进画面搜索（一张图就是一帧，at 写 0、不显示）：119、118 是图片
  {
    test: /机器人|robot/i,
    hits: [
      [126, [31, 96, 150], 0.2],
      [119, [0], 0.19],
      [122, [210, 455], 0.18],
      [118, [0], 0.13],
    ],
  },
];

const index = {
  enabled: VIS !== "off",
  have: VIS !== "nomodel" && VIS !== "downloading",
  downloading: VIS === "downloading" ? { done: 157e6, total: 412354647 } : null,
  indexed: VIS === "indexing" ? 37 : 128,
  paused: false,
};
function indexStatus(ctx: MockCtx) {
  // 要看画面的素材：视频和图片（真后端 vision/store.rs 的 ELIGIBLE）
  const total = [...libOf(ctx).values()].filter((a) => (a.type === "video" || a.type === "image") && a.exists).length || 128;
  const all = Math.max(128, total);
  return {
    enabled: index.enabled,
    // 真后端：这个程序算不算得了（Linux、Windows 上找不到 ONNX Runtime 的库时是 false，界面上不出现搜画面）
    available: true,
    // bytes 是 macOS 的数（int8 的 412 MB）；真后端在 Linux、Windows 上是 fp16 的 785 MB。
    // unusable：模型在、但自检没过（这台电脑上算出来的不对）时的原因；演示用 ?vis=unusable 看那一行说明
    model: {
      name: "SigLIP 2 base",
      bytes: 412354647,
      have: index.have,
      downloading: index.downloading,
      error: null as string | null,
      unusable: index.have && VIS === "unusable" ? "模型自检没过（图片 0.846，文字 0.930）" : (null as string | null),
    },
    indexed: index.have && VIS !== "unusable" ? Math.min(index.indexed, all) : 0,
    total: all,
    frames: index.have && VIS !== "unusable" ? (index.indexed >= all ? 4312 : 1260) : 0,
    paused: index.paused,
  };
}

async function searchFrames(ctx: MockCtx, q: string, kind?: string | null) {
  const st = indexStatus(ctx);
  const text = q.trim();
  const empty = { status: st, total: 0, groups: [] as { asset: Asset; hits: FrameHit[]; more: number }[] };
  if (!text || !st.enabled || !st.model.have || st.model.unusable || (kind && kind !== "video" && kind !== "image")) return empty;
  const found = FRAME_HITS.find((x) => x.test.test(text));
  if (!found) return empty;
  const groups: { asset: Asset; hits: FrameHit[]; more: number }[] = [];
  let total = 0;
  for (const [id, ats, score] of found.hits) {
    const a = libOf(ctx).get(id);
    if (!a || (kind && a.type !== kind)) continue;
    // 图片：整张图就是那一帧
    if (a.type === "image") {
      if (!a.thumb) continue;
      total += 1;
      groups.push({ asset: { ...a, tags: [...a.tags] }, hits: [{ at: 0, thumb: a.thumb, score }], more: 0 });
      continue;
    }
    // 还在一条条看的时候：只有看过的素材里的（演示：编号大的先看过）
    if (st.indexed < st.total && id < 126) continue;
    const hits: FrameHit[] = [];
    for (const [k, at] of ats.entries()) hits.push({ at, thumb: await frameAt(a, at, ctx), score: Math.round((score - k * 0.008) * 1000) / 1000 });
    total += hits.length;
    groups.push({ asset: { ...a, tags: [...a.tags] }, hits: hits.slice(0, 6), more: Math.max(0, hits.length - 6) });
  }
  return { status: st, total, groups };
}

/* ---------------- Captae Engine ---------------- */

function engineParts(ctx: MockCtx) {
  const ytNew = "2026.11.20";
  const yt = "2026.10.26";
  // Captae Engine 没有自己的版本号，跟着 Captae 走：桌面端是这个 Captae 的版本，网页版是服务器的版本（真后端给编译时的版本号）
  const version = qs.has("web") ? MOCK_SERVER_VERSION : mockAppVersion();
  return {
    version,
    autoUpdate: ctx.state.settings.autoUpdate ?? true,
    lastCheck: Date.now() - 47 * 60_000,
    checking: false,
    updating: ENG === "updating" ? { key: "ytdlp", to: ytNew, progress: 0.42 } : null,
    rolledBack: ENG === "rolledback" ? { key: "ytdlp", from: ytNew, to: yt, at: Date.now() - 12 * 60_000 } : null,
    parts: [
      { key: "sites", version, license: "AGPL-3.0-or-later", holder: "Captae", bundled: true },
      { key: "ytdlp", version: yt, latest: ENG === "update" || ENG === "updating" ? ytNew : null, license: "Unlicense", holder: "yt-dlp contributors", selfUpdate: true },
      { key: "ffmpeg", version: "9.0.2", license: "GPL-3.0-or-later", holder: "FFmpeg developers" },
      { key: "aria2", version: "1.37.0", license: "GPL-2.0-or-later", holder: "Tatsuhiro Tsujikawa" },
      { key: "deno", version: "2.9.8", license: "MIT", holder: "Deno Land Inc." },
    ],
  };
}

/* ---------------- 命令 ---------------- */

let taskSeq = 900;
function need(ctx: MockCtx, id: unknown): Asset {
  const a = libOf(ctx).get(Number(id));
  if (!a) throw new Error("素材不存在");
  return a;
}

const d1Handlers: Record<string, MockHandler> = {
  // 逐句字幕：比 mock-library.ts 的全
  library_cues_search: ({ q, per, kind }, ctx) => searchCues(ctx, String(q ?? ""), Number(per ?? 3), kind),
  library_cues: ({ id }) => ({ lang: "zh", langs: LINES[Number(id)] ? ["zh"] : [], cues: (LINES[Number(id)] ?? []).map(([start, end, text]) => ({ start, end, text })) }),

  // 打开播放器（真后端：libmpv 加载文件，出第一帧以后回来）。stills 只有没有原生画面层时才有（演示构建、网页版）
  player_open: async ({ id }, ctx) => {
    const a = need(ctx, id);
    if (MPV === "loading") await new Promise(() => undefined);
    await sleep(ctx.still ? 0 : 350);
    if (MPV === "cant") return { status: "cant", kind: a.type, dur: a.durS ?? 0, subs: [], audio: [], sid: null, aid: null };
    const video = a.type === "video";
    const hasLines = !!LINES[a.id];
    const subs = video || hasLines ? [...(a.src === "哔哩哔哩" || a.src === "YouTube" ? [{ id: 1, source: "embedded", lang: "英文" }] : []), ...(hasLines ? [{ id: 2, source: "captae", lang: "中文" }] : [])] : [];
    const src = stillsOf(a, ctx);
    const n = Math.max(1, Math.ceil((a.durS ?? 60) / shotLen(a)));
    return {
      status: "ready",
      kind: video ? "video" : "audio",
      dur: a.durS ?? 0,
      subs,
      audio: video ? [{ id: 1, label: "英语 · 立体声" }, ...(a.id === 124 ? [{ id: 2, label: "英语 · 5.1 环绕声" }] : [])] : [{ id: 1, label: "立体声" }],
      sid: hasLines ? 2 : null,
      aid: 1,
      // 帧率：标题里写着 60fps 的那两条是 60，其余按电影的 24
      ...(video ? { fps: /60fps/.test(a.title) ? 60 : 24 } : {}),
      // 演示：每个镜头一张整幅剧照（不裁，画面两边带黑边，像真的宽银幕片子）
      stills: video ? Array.from({ length: n }, (_, k) => ({ at: k * shotLen(a), src: src[(k * 7 + a.id) % src.length] })) : [],
    };
  },
  // 截一帧存进素材库，挂在原素材下面
  player_shot: async ({ id, at }, ctx) => {
    const a = need(ctx, id);
    const nid = ++ctx.state.libraryCount;
    const stem = a.path.replace(/\.[^./]+$/, "").replace("/Movies/", "/Pictures/");
    const sec = Math.round(Number(at) || 0);
    const stamp = `${Math.floor(sec / 60)}.${String(sec % 60).padStart(2, "0")}`;
    libOf(ctx).set(nid, {
      ...a,
      id: nid,
      type: "image",
      title: `${a.title} · ${stamp}`,
      path: `${stem} ${stamp}.png`,
      fmt: "PNG",
      durS: null,
      dur: "",
      bytes: 2.1e6,
      size: "2 MB",
      thumb: await frameAt(a, Number(at) || 0, ctx),
      parent_id: a.id,
      created_at: Date.now(),
      when: "刚刚",
      day: 0,
      has_transcript: false,
      tags: [...a.tags],
    });
    ctx.emit({ type: "library" });
    return { assetId: nid };
  },

  // 关键帧：{keys, total, from, to}。不带范围是整条的；带 from / to 是那一截里的，两头各多带一个（真后端太多时才分段给）
  library_keyframes: ({ id, from, to }, ctx) => {
    const a = need(ctx, id);
    const all = keyframes(a);
    if (from == null && to == null) return { keys: all, total: all.length, from: 0, to: a.durS ?? 0 };
    const f = Number(from ?? 0);
    const e = Number(to ?? a.durS ?? 0);
    const i = Math.max(0, all.findIndex((k) => k >= f) - 1);
    const j = all.findIndex((k) => k > e);
    return { keys: all.slice(i, j < 0 ? all.length : j + 1), total: all.length, from: f, to: e };
  },
  // 胶片条：这一段里均匀取 n 帧（按缩放分级、按需生成，PLAN D）
  library_frames_at: async ({ id, from = 0, to, n = 12 }, ctx) => {
    const a = need(ctx, id);
    const end = Number(to ?? a.durS ?? 0);
    // n = 0：这条时间轴（lane）不要了，真后端借它停掉还没取的；演示里没有东西可停
    if (Number(n) === 0) return [];
    const k = Math.max(1, Math.min(40, Number(n)));
    const out: string[] = [];
    for (let i = 0; i < k; i++) out.push(await frameAt(a, Number(from) + ((end - Number(from)) * (i + 0.5)) / k, ctx));
    return out;
  },

  edl_get: ({ id }, ctx) => edlOf(need(ctx, id)),
  // 存：真后端先校验（段在片长以内、起点小于终点），回存下的那一份
  edl_set: ({ id, edl }, ctx) => {
    const e = { ...NO_EDL, ...(edl as Edl) };
    edls.set(need(ctx, id).id, e);
    return e;
  },
  // 导出剪辑方案：进度走 task 事件（kind = export，step 是 [第几段, 共几段]）；结果进素材库、挂在原素材下面。
  // 回 {assetId, assetIds, files, secs}：拼成一条时一个文件，各自导出时一段一个
  task_export_edl: async ({ id, opts = {} }, ctx) => {
    const a = need(ctx, id);
    const e = edlOf(a);
    const tid = ++taskSeq;
    const segs = opts.only != null ? e.segments.filter((x) => x.id === opts.only) : e.segments;
    if (!segs.length) throw new Error("还没有标出要留的片段");
    const n = segs.length;
    const send = (pct: number, st: "run" | "ok", k = n) => {
      const t = { id: tid, kind: "export", title: `导出「${a.title}」的 ${n} 段`, assetId: a.id, pct, st, note: n > 1 ? `正在导出第 ${k} 段，共 ${n} 段` : "正在导出", step: [k, n] as [number, number] };
      ctx.state.tasks.set(tid, t);
      ctx.emit({ type: "task", task: t });
    };
    if (EXP === "run") {
      send(47, "run", Math.min(n, 2));
      await new Promise(() => undefined);
    }
    for (const pct of EXP === "done" || ctx.still ? [] : [12, 34, 58, 81]) {
      send(pct, "run", Math.min(n, 1 + Math.floor((pct / 100) * n)));
      await sleep(300);
    }
    send(100, "ok");
    const ext = a.path.split(".").pop() ?? "mp4";
    const stem = a.path.replace(/\.[^./]+$/, "");
    const made = (name: string, secs: number) => {
      const nid = ++ctx.state.libraryCount;
      libOf(ctx).set(nid, {
        ...a,
        id: nid,
        title: `${a.title} ${name}`,
        path: `${stem} ${name}.${ext}`,
        durS: secs,
        dur: `${Math.floor(secs / 60)}:${String(Math.round(secs % 60)).padStart(2, "0")}`,
        bytes: (a.bytes * secs) / Math.max(1, a.durS ?? secs),
        size: Math.round((a.bytes * secs) / Math.max(1, a.durS ?? secs) / 1e6) + " MB",
        parent_id: a.id,
        created_at: Date.now(),
        when: "刚刚",
        day: 0,
        tags: [...a.tags],
      });
      return nid;
    };
    const total = segs.reduce((x, y) => x + (y.end - y.start), 0);
    const join = opts.join !== false && n > 1;
    const ids = join || n === 1 ? [made(n > 1 ? "(剪辑)" : "片段", total)] : segs.map((x, i) => made(`片段 ${i + 1}`, x.end - x.start));
    ctx.emit({ type: "library" });
    return { assetId: ids[0], assetIds: ids, files: ids.length, secs: total };
  },

  library_frames_search: ({ q, kind }, ctx) => searchFrames(ctx, String(q ?? ""), kind),
  frame_index_status: (_a, ctx) => indexStatus(ctx),
  // 搜画面的开关和几个动作：enable / pause / download / cancel / delete / rebuild
  frame_index_set: ({ action, on }, ctx) => {
    if (action === "enable") index.enabled = !!on;
    if (action === "pause") index.paused = !!on;
    if (action === "download") index.downloading = { done: 0, total: 412354647 };
    if (action === "cancel") index.downloading = null;
    if (action === "delete") Object.assign(index, { have: false, downloading: null, indexed: 0 });
    if (action === "rebuild") index.indexed = 0;
    return indexStatus(ctx);
  },

  engine_parts: (_a, ctx) => engineParts(ctx),
};

Object.assign(libraryHandlers, d1Handlers);
