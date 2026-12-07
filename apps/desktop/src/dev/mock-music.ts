// 演示后端 · 加入 Apple Music（work/apple-music/PLAN.md；第 0 阶段设计稿写的，M4 照核心库 music/mod.rs 的真字段改过）。
// 命令名照 PLAN 2.9（music_prepare、task_music_add、music_reveal、music_permission、music_open_privacy、music_pack_install、music_pack_remove、pick_image_file），
// 返回的形状在 lib/types.ts 的 M4 那一段，和真后端 serde 出来的一样。
//
// 网址参数（带 &music 才有这些；和 mock.ts、mock-library.ts 的一起用）：
//   &music=shazam|title|none   认歌的结果：Shazam 认出来的（默认）/ 按视频标题找到的 / 没认出来；&music=wait 一直停在「正在认这首歌…」；
//                              &music=nohost 认歌那一步就报核心库的「打开 Captae 再试」（没有登记 MusicHost 时的说法）
//   &lyrics=syllable|word|line|text|none|offset   找到的歌词（默认 syllable）；offset 是找到了带时间的，但这段音频和原曲长度不一样
//   &subs        视频还带着人工上传的日语字幕（歌词那一行的下拉里多一项）
//   &perm=yes|ask|no   能不能控制「音乐」（默认 ask：还没问过）
//   &packs=none|installing|whisper|more|all   在本机对时间的组件：都没装（默认）/ 语音识别正在装 / 只装了语音识别 / 「更准的对时间」正在下 / 都装了
//   &trim=none|long   131 号只要音频时剪掉前后：默认「前面 14 秒、后面 11 秒」；none 不剪（核心库没算出来）；long 前面 2 分 29 秒（Havana 那种）
//   &note        加好了以后多一句后端的说明（「还不能在本机对歌词时间，只放了歌词文字」）
//   &added       131 号已经加过了（详情的音符带小对勾，弹窗第一步是「这首已经加进「音乐」了」）
//   &adding      点了「加入」以后停在「对歌词时间」那一步（截图用）；&adding=perm 停在最后一步、系统窗口在问能不能控制「音乐」
//   &busy        一打开 131 号就有一个在加的任务（卡片底边的进度、详情的转圈）
//   &fail        最后一步失败（和素材库的 &fail 是同一个参数）
//   &slowadd     带 &still 时「加入」也照样一步 0.7 秒（截「在后台继续」以后的提示条用）
//   &long        歌名换成 60 个字的日文（看会不会挤坏）
// 演示素材：带 &music 时素材库最前面多两条，131「周杰伦【晴天】MV」（视频）、132「Judy Collins - Amazing Grace」（只有声音）。
// 封面一律是 dev/img/ 的开放电影剧照裁成正方形（docs/design/README.md：图片用真的，不用色块）。
// 歌词：晴天的歌词有版权，演示里不放，「看看」只写一句说明；Amazing Grace（John Newton 1779 年的词，公有领域）放真的前两段。
import type { LyricsTiming, MusicCover, MusicDone, MusicLyrics, MusicMeta, MusicPrep, TaskStatus } from "@/lib/types";
import type { MockCtx, MockHandler } from "./mock";
import { LONG } from "./mock-long";
import { libOf, libraryHandlers } from "./mock-library";

const qs = new URLSearchParams(location.search);
/** 带 &music 才挂上这些（mock.ts 把这张表排在最前面，同名的盖掉别处的，比如 deps_status） */
export const MUSIC_ON = qs.has("music");
const MODE = qs.get("music") || "shazam";
const LYRICS = (qs.get("lyrics") || "syllable") as LyricsTiming | "offset";
const PERM = (qs.get("perm") || "ask") as "yes" | "ask" | "no";
const PACKS = qs.get("packs") || "none";
const ADDED = qs.has("added");
const ADDING = qs.has("adding");
const ADDING_PERM = qs.get("adding") === "perm";
const FAIL = qs.has("fail");
const SLOW = qs.has("slowadd");
const TRIM = qs.get("trim") || "";
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const T0 = Date.now();

/* ---------------- 剧照裁成正方形（专辑封面、视频画面） ---------------- */

const cache = new Map<string, Promise<string>>();
function square(src: string, cx: number, cy: number, frac: number, out = 600): Promise<string> {
  const k = [src, cx, cy, frac].join("|");
  let p = cache.get(k);
  if (!p) {
    p = new Promise((ok, bad) => {
      const im = new Image();
      im.onload = () => {
        const side = Math.min(im.naturalHeight, im.naturalWidth) * frac;
        const x = Math.max(0, Math.min(im.naturalWidth - side, im.naturalWidth * cx - side / 2));
        const y = Math.max(0, Math.min(im.naturalHeight - side, im.naturalHeight * cy - side / 2));
        const c = document.createElement("canvas");
        c.width = c.height = out;
        c.getContext("2d")!.drawImage(im, x, y, side, side, 0, 0, out, out);
        ok(c.toDataURL("image/jpeg", 0.86));
      };
      im.onerror = () => bad(new Error("剧照没读到"));
      im.src = src;
    });
    cache.set(k, p);
  }
  return p;
}

/* ---------------- 演示素材 ---------------- */

const MOV = "/Users/demo/Movies/Captae/";
const MUS = "/Users/demo/Music/Captae/";
const MV_TITLE = "周杰伦 Jay Chou【晴天 Sunny Day】Official MV";
const AG_TITLE = "Judy Collins - Amazing Grace (Official Audio)";
/** 60 个字的日文歌名（&long） */
const LONG_JA = "夜明けと蛍とさよならの歌（劇場版オリジナルサウンドトラック収録・弾き語りアコースティックバージョン完全版）";

let seeded = false;
/** 素材库最前面加两条。素材库是第一次用到时才生成的（mock-library.ts 的 lib），这里在每个命令之前补一次 */
function seed(ctx: MockCtx) {
  if (seeded || !MUSIC_ON) return;
  const db = libOf(ctx);
  seeded = true;
  const base = { desc: "", has_transcript: false, tags: [], exists: true, parent_id: null, day: 0, when: "今天 10:12" };
  db.set(131, {
    ...base,
    id: 131,
    type: "video",
    title: MV_TITLE,
    url: "https://www.youtube.com/watch?v=DYptgVvkVLQ",
    page: "https://www.youtube.com/watch?v=DYptgVvkVLQ",
    src: "YouTube",
    uploader: "杰威尔音乐 JVR Music",
    path: MOV + MV_TITLE + ".mp4",
    fmt: "MP4",
    width: 1920,
    height: 1080,
    durS: 269,
    bytes: 86e6,
    thumb: ctx.img.sintel3,
    created_at: T0 - 60_000,
    res: "1920×1080",
    dur: "4:29",
    size: "86 MB",
    when: "刚刚",
    tags: ["音乐"],
    music: ADDED ? { at: new Date(2026, 10, 28, 21, 40).getTime(), persistentId: "8F1C2A7E6B4D3F10" } : null,
  });
  db.set(132, {
    ...base,
    id: 132,
    type: "audio",
    title: AG_TITLE,
    url: "https://www.youtube.com/watch?v=HsCp5LG_zNE",
    page: "https://www.youtube.com/watch?v=HsCp5LG_zNE",
    src: "YouTube",
    uploader: "Judy Collins",
    path: MUS + AG_TITLE + ".m4a",
    fmt: "M4A",
    durS: 243,
    bytes: 4.1e6,
    thumb: null,
    created_at: T0 - 5 * 60_000,
    res: "—",
    dur: "4:03",
    size: "4 MB",
    when: "今天 10:07",
  });
  ctx.state.libraryCount = Math.max(ctx.state.libraryCount, 132);
  if (qs.has("busy")) {
    const t: TaskStatus = { id: 640, kind: "music", title: `晴天 → Apple Music`, assetId: 131, pct: 46, st: "run", step: [2, 4], eta: 70 };
    ctx.state.tasks.set(t.id, t);
    setTimeout(() => ctx.emit({ type: "task", task: t }), 0);
  }
  // 语音识别正在装（&packs=installing）、另外两个组件正在下（&packs=more）：一打开就在跑
  const run: TaskStatus[] = [];
  if (PACKS === "installing") run.push({ id: 900, kind: "setup", title: "语音转文字", pct: 46, st: "run", note: "正在下载「均衡」模型", eta: 70 });
  if (PACKS === "more") {
    run.push({ id: 911, kind: "music_pack", pack: "align", title: "更准的对时间", pct: 28, st: "run", note: "正在下载模型 · 0.6 / 2.1 GB", eta: 260 });
  }
  for (const t of run) {
    ctx.state.tasks.set(t.id, t);
    setTimeout(() => ctx.emit({ type: "task", task: t }), 0);
  }
}

/* ---------------- 认歌、歌词 ---------------- */

function metaOf(id: number): MusicMeta {
  if (id === 132)
    return {
      title: "Amazing Grace",
      artist: "Judy Collins",
      album: "Whales & Nightingales",
      albumArtist: "Judy Collins",
      year: "1970",
      genre: "Folk",
      composer: "John Newton",
      track: null,
      disc: null,
    };
  if (MODE === "none")
    // 没认出来：按标题拆出来的（PLAN 2.3 第 4 条），专辑、年份空着
    return { title: LONG ? LONG_JA : "晴天 Sunny Day", artist: "周杰伦 Jay Chou", album: "", albumArtist: "", year: "", genre: "", composer: "", track: null, disc: null };
  return {
    title: LONG ? LONG_JA : "晴天",
    artist: "周杰伦",
    album: "叶惠美",
    albumArtist: "周杰伦",
    year: "2003",
    genre: "华语流行",
    // 按标题搜到的没有 ISRC，拿不到作曲（PLAN 2.3 第 3 条只在有 ISRC 时查）
    composer: MODE === "title" ? "" : "周杰伦",
    track: [3, 11],
    disc: [1, 1],
    explicit: false,
  };
}

const AMAZING = [
  "Amazing grace, how sweet the sound",
  "That saved a wretch like me",
  "I once was lost, but now am found",
  "Was blind, but now I see",
  "",
  "'Twas grace that taught my heart to fear",
  "And grace my fears relieved",
  "How precious did that grace appear",
  "The hour I first believed",
];

function lyricsOf(id: number): MusicLyrics {
  const lines = id === 132 ? AMAZING.filter(Boolean) : ["（演示数据：这首歌的歌词有版权，这里不放。真的会是歌词的前几行）"];
  const text = id === 132 ? AMAZING.join("\n") : lines.join("\n");
  // 只给语言代码，名字由界面按界面语言写（Intl.DisplayNames）
  const subs = qs.has("subs") ? [{ lang: "ja", name: "" }] : [];
  switch (LYRICS) {
    case "syllable":
      return { timing: "syllable", source: "amll", author: "@demo-ttml", lines, text, subs };
    case "word":
      return { timing: "word", source: "lrclib", lines, text, subs };
    case "line":
      return { timing: "line", source: "lrclib", lines, text, subs };
    case "text":
      return { timing: "text", source: "lrclib", lines, text, subs };
    case "offset":
      return { timing: "line", source: "lrclib", offsetBad: true, lines, text, subs };
    default:
      return { timing: "none", source: null, lines: [], text: "", subs };
  }
}

const whisperOk = () => PACKS === "whisper" || PACKS === "more" || PACKS === "all";
/** 「更准的对时间」：没装时是要下载多大，装了是占多大（M3 实测：下载约 2.10 GB、装好占约 2.83 GB） */
const ALIGN_BYTES = () => (PACKS === "all" ? 2.83e9 : 2.1e9);

async function prepare(id: number, ctx: MockCtx): Promise<MusicPrep> {
  seed(ctx);
  const a = libOf(ctx).get(id);
  if (!a) throw new Error("素材不存在");
  if (MODE === "wait") await new Promise(() => undefined);
  await sleep(ctx.still ? 0 : 1400);
  if (MODE === "nohost") throw new Error("加入 Apple Music 要在 Captae 里做：打开 Captae 再试");
  const covers: MusicCover[] = [];
  if (MODE !== "none" || id === 132) covers.push({ kind: "itunes", src: await square(id === 132 ? ctx.img.edEmo : ctx.img.bbb, id === 132 ? 0.42 : 0.55, 0.45, 0.92) });
  covers.push({ kind: "frame", src: await square(a.thumb || ctx.img.tos1, 0.5, 0.5, 1) });
  return {
    assetId: id,
    identifiedBy: id === 132 ? "shazam" : (MODE as MusicPrep["identifiedBy"]),
    meta: metaOf(id),
    covers,
    lyrics: lyricsOf(id),
    hasVideo: a.type === "video",
    perm: PERM,
    packs: [
      { key: "whisper", ok: whisperOk() },
      { key: "align", ok: PACKS === "all" },
    ],
    added:
      ADDED && id === 131
        ? { persistentId: "8F1C2A7E6B4D3F10", at: new Date(2026, 10, 28, 21, 40).getTime(), form: "audio", title: "晴天", artist: "周杰伦", album: "叶惠美", timing: "syllable", ttml: MOV + MV_TITLE + ".ttml", viaFolder: false }
        : null,
    // 剪掉前后：核心库只在 Shazam 认出来、时间对应画得清楚时给（music::trim_of）
    trim: id === 131 && MODE === "shazam" && TRIM !== "none" ? (TRIM === "long" ? { start: 149, end: 258, head: 149, tail: 11 } : { start: 14, end: 258, head: 14, tail: 11 }) : null,
  };
}

/* ---------------- 加入 ---------------- */

let seq = 650;
const cancelled = new Set<number>();

// eslint-disable-next-line @typescript-eslint/no-explicit-any
async function add(args: Record<string, any>, ctx: MockCtx): Promise<MusicDone> {
  const id = Number(args.id);
  const opts = args.opts as { form: "audio" | "video"; meta: MusicMeta; cover?: string | null; lyrics: { use: string }; trim: boolean };
  const align = opts.lyrics.use === "align";
  const n = align ? 4 : 3;
  const tid = ++seq;
  const send = (k: number, pct: number, st: TaskStatus["st"], extra: Partial<TaskStatus> = {}) => {
    const t: TaskStatus = { id: tid, kind: "music", title: `${opts.meta.title} → Apple Music`, assetId: id, pct, st, step: [k, n], ...extra };
    ctx.state.tasks.set(tid, t);
    ctx.emit({ type: "task", task: t });
  };
  send(1, 0, "run");
  await sleep(60);
  if (ADDING) {
    // 停在第 2 步（要对时间就是「对歌词时间」，不然是「写入歌曲信息」），等点「停止」；&adding=perm 停在最后一步等系统窗口
    if (ADDING_PERM) send(n, 92, "run", { wait: "perm" });
    else send(2, align ? 38 : 64, "run", { eta: align ? 70 : undefined });
    while (!cancelled.has(tid)) await sleep(200);
    send(2, 38, "cancel", { err: "CANCELLED" });
    throw new Error("CANCELLED");
  }
  for (let k = 1; k <= n; k++) {
    if (cancelled.has(tid)) {
      send(k, 0, "cancel", { err: "CANCELLED" });
      throw new Error("CANCELLED");
    }
    send(k, Math.round(((k - 0.5) / n) * 100), "run");
    await sleep(ctx.still && !SLOW ? 0 : 700);
  }
  if (FAIL) {
    const err = "「音乐」没有回应（可能正弹着别的窗口）。把「音乐」切到前面看一眼，再试一次";
    send(n, 96, "err", { err });
    throw new Error(err);
  }
  const via = PERM === "no";
  const L = lyricsOf(id);
  const timing: LyricsTiming = opts.lyrics.use === "none" ? "none" : opts.lyrics.use === "text" ? "text" : align ? "word" : L.timing;
  const file = (id === 131 ? MV_TITLE : AG_TITLE) + ".ttml";
  const r: MusicDone = {
    persistentId: via ? null : "8F1C2A7E6B4D3F10",
    title: opts.meta.title,
    artist: opts.meta.artist,
    album: opts.meta.album,
    identifiedBy: id === 132 ? "shazam" : (MODE as MusicDone["identifiedBy"]),
    lyricsSource: L.source,
    lyricsTiming: timing,
    ttml: timing === "syllable" || timing === "word" || timing === "line" ? (id === 131 ? MOV : MUS) + file : null,
    viaFolder: via,
    trimmed: opts.form === "audio" && opts.trim && id === 131 && MODE === "shazam" ? [TRIM === "long" ? 149 : 14, 258] : null,
    note: qs.has("note") ? "还不能在本机对歌词时间，只放了歌词文字" : null,
    path: via ? `/Users/demo/Music/Music/Media.localized/Automatically Add to Music.localized/${opts.meta.artist} - ${opts.meta.title}.m4a` : "/Users/demo/Music/Music/Media.localized/Music/周杰伦/叶惠美/03 晴天.m4a",
  };
  send(n, 100, "ok", { result: r });
  return r;
}

/* ---------------- 命令表 ---------------- */

export const musicHandlers: Record<string, MockHandler> = {
  music_prepare: ({ id }, ctx) => prepare(Number(id), ctx),
  task_music_add: (args, ctx) => add(args, ctx),
  // 侧栏的素材数（带 &music 时多了两条）
  library_count: (_a, ctx) => (seed(ctx), ctx.state.libraryCount),
  music_reveal: () => undefined,
  music_permission: (_a, ctx) => (seed(ctx), PERM),
  music_open_privacy: () => undefined,
  music_pack_install: () => undefined,
  music_pack_remove: () => undefined,
  pick_image_file: () => null,
  // 取消加入（停止）：自己的任务停下；别的照旧交给素材库那张表
  task_cancel: ({ id }, ctx) => {
    const n = Number(id);
    if (n > 650 && n <= seq) {
      cancelled.add(n);
      return true;
    }
    const t = ctx.state.tasks.get(n);
    if (t && (t.kind === "music" || t.kind === "music_pack") && t.st === "run") {
      const c = { ...t, st: "cancel" as const, err: "CANCELLED" };
      ctx.state.tasks.set(n, c);
      ctx.emit({ type: "task", task: c });
      return true;
    }
    return libraryHandlers.task_cancel({ id }, ctx);
  },
  // 外部工具：语音识别照 &packs，「更准的对时间」是 deps_status 新加的键 musicAlign（PLAN 2.5，M3）
  deps_status: (_a, ctx) => (seed(ctx), [
    { key: "ytdlp", ok: true, version: "2026.10.26" },
    { key: "ffmpeg", ok: true, version: "8.0.1" },
    { key: "aria2", ok: true, version: "aria2 version 1.37.0" },
    { key: "deno", ok: true, version: "deno 2.9.8 (stable, release, aarch64-apple-darwin)", source: "bundled" },
    whisperOk() ? { key: "whisper", ok: true, version: "1.2.0", models: ["small"] } : { key: "whisper", ok: false, models: [] },
    { key: "musicAlign", ok: PACKS === "all", bytes: ALIGN_BYTES() },
  ]),
};

/** 素材库的命令先把两条演示素材补进去（素材库是第一次用到时才生成的） */
export function wrapLibrary(lib: Record<string, MockHandler>) {
  if (!MUSIC_ON) return;
  for (const k of ["library_query", "library_get"]) {
    const h = lib[k];
    if (h) lib[k] = (args, ctx) => (seed(ctx), h(args, ctx));
  }
}
