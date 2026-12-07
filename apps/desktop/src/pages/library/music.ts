// M4 加入 Apple Music（work/apple-music/PLAN.md 1.1）：谁能加、弹窗开给哪一条、歌词那一行和步骤的说法、「更准的对时间」装没装。
// 弹窗本身在 MusicDialog.tsx，挂在素材库页上一次（Library.tsx）；右键菜单、「更多」、详情的音符按钮、插件的「在 Captae 里重试」都调 openMusic。
import { useMemo, useSyncExternalStore } from "react";
import { decimal, lang, N_, t, type Key } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { dur } from "@/lib/format";
import { notify } from "@/lib/notify";
import { isMac } from "@/lib/os";
import { loadDeps, useApp } from "@/lib/store";
import type { LyricsSource, LyricsTiming, MusicLyrics, MusicTrim, TaskStatus } from "@/lib/types";
import { WEB } from "@/web/env";
import { isMedia, type Asset } from "./model";

/** 入口只在 Mac 版桌面端、素材有声音、文件还在时出现（网页版在 Mac 的浏览器里打开也不出现；PLAN 1.1 的 isMac && !WEB && isMedia(a)） */
export const canMusic = (a: Asset) => isMac && !WEB && isMedia(a) && a.exists;

/* ---------------- 弹窗开给哪一条 ---------------- */

let target: { a: Asset; n: number } | null = null;
const subs = new Set<() => void>();
const ping = () => subs.forEach((f) => f());

/** 打开「加入 Apple Music」弹窗。n 每次不同：同一条再点一次也会重新开始 */
export function openMusic(a: Asset) {
  target = { a, n: Date.now() };
  ping();
}
export function closeMusic() {
  if (!target) return;
  target = null;
  ping();
}
/** 弹窗现在开着吗（加好了以后用弹窗说还是用提示条说，看它） */
export const musicOpenFor = (id: number) => target?.a.id === id;

/** 挂着的弹窗有几个（素材库页上那一个） */
let hosts = 0;
/** 弹窗挂上时叫一次，返回卸掉时要叫的函数（MusicDialog 的 useEffect）。
 *  素材库页被换走（插件、命令行让 Captae 跳到下载页）时弹窗跟着卸掉，这时把「开给谁」清掉：
 *  不清的话，还在加的那一首做完时以为弹窗开着、不出提示条，结果没人说；回到素材库弹窗还会自己再打开。
 *  换语言时整个窗口重新挂一次（main.tsx 的 Root）：旧的卸掉、新的紧跟着挂上是同一轮里的事，所以等这一轮过了再看，那种不算换走 */
export function hostMusic(): () => void {
  hosts++;
  return () => {
    hosts--;
    queueMicrotask(() => {
      if (!hosts) closeMusic();
    });
  };
}

export function useMusicTarget() {
  return useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => {
        subs.delete(f);
      };
    },
    () => target,
  );
}

/* ---------------- 说法 ---------------- */

/** 歌词来源的名字（AMLL、LRCLIB 不翻译） */
export function sourceName(src: LyricsSource | null | undefined, author?: string | null): string {
  if (src === "amll") return author ? t("AMLL 歌词库（作者 {author}）", { author }) : t("AMLL 歌词库");
  if (src === "lrclib") return "LRCLIB";
  if (src === "subs") return t("视频自带的字幕");
  if (src === "user") return t("你改过的");
  return "";
}

const TIMING: Record<LyricsTiming, Key> = {
  syllable: N_("逐音节时间"),
  word: N_("逐字时间"),
  line: N_("逐行时间"),
  text: N_("只有歌词文字"),
  none: N_("没找到歌词"),
};
export const timingName = (x: LyricsTiming) => t(TIMING[x]);

/** 歌词那一行左边的那句：找到了什么、从哪来（「逐音节时间 · AMLL 歌词库（作者 xxx）」） */
export function lyricsLine(L: MusicLyrics, edited: boolean): string {
  if (edited) return `${t("只有歌词文字")} · ${t("你改过的")}`;
  if (L.offsetBad) return t("找到了歌词，但这段音频和原曲长度不一样，时间要在本机重新对");
  if (L.timing === "none") return t("没找到歌词");
  const src = sourceName(L.source, L.author);
  return src ? `${timingName(L.timing)} · ${src}` : timingName(L.timing);
}

/** 加好了以后那一行小字：歌词怎么样了 */
export function lyricsResult(timing: LyricsTiming, ttml: string | null | undefined): string {
  const file = ttml ? ttml.split("/").pop() ?? ttml : "";
  if (timing === "none") return t("没有歌词");
  if (timing === "text") return t("歌词：只有文字");
  if (timing === "line") return file ? t("歌词：逐行时间存在 {file}", { file }) : t("歌词：逐行时间");
  return file ? t("歌词：逐字时间存在 {file}", { file }) : t("歌词：逐字时间");
}

/** 视频自带字幕那一项：「用视频自带的字幕（日语）」。语言名按界面语言写 */
export function subsOption(code: string, name?: string): string {
  let n = name || code;
  try {
    n = new Intl.DisplayNames([lang()], { type: "language" }).of(code) || n;
  } catch {
    /* 认不得的代码照原样 */
  }
  return t("用视频自带的字幕（{lang}）", { lang: n });
}

/** 「2.6 GB」「84 MB」（德、法、西文的小数点是逗号） */
export function sizeText(bytes: number): string {
  const mbs = bytes / 1e6;
  return mbs >= 1000 ? decimal(mbs / 1000, 1) + " GB" : Math.round(mbs) + " MB";
}
/** 「约 2.6 GB」（和 lib/whisper.ts 的说法一样） */
export const approx = (bytes: number) => t("约{size}", { size: sizeText(bytes) });

/** 「去掉前面 14 秒、后面 11 秒」（只有一头要剪时只写那一头；整秒，过一分钟写「2 分 29 秒」） */
export function trimText(x: MusicTrim): string {
  const head = Math.round(x.head);
  const tail = Math.round(x.tail);
  if (head && tail) return t("去掉前面 {head}、后面 {tail}", { head: dur(head), tail: dur(tail) });
  if (head) return t("去掉前面 {head}", { head: dur(head) });
  return t("去掉后面 {tail}", { tail: dur(tail) });
}

/* ---------------- 更准的对时间（人声分离 + 精确对齐，一个组件；M3 加的 deps_status 键 musicAlign、命令 music_pack_install / remove） ---------------- */

/** M3 实测：要下载约 2.1 GB（依赖挑过以后 wheel 0.17 GB + 两个模型 1.9 GB），装好占约 2.8 GB。
 *  平时用 deps_status 的 musicAlign.bytes（没装时是要下载多大、装了是占多大）；它没给时才用这个数 */
const ALIGN_DOWNLOAD = 2.1e9;
export const alignSize = (bytes?: number) => approx(bytes || ALIGN_DOWNLOAD);

/** 「更准的对时间」装没装、在不在下载。supported：后端认不认这个组件（deps_status 里有 musicAlign 这个键；M3 合进来以前没有，界面上不出这一行） */
export function useAlignPack(): { supported: boolean; ok: boolean; bytes?: number; task?: TaskStatus; install: () => void; remove: () => void; cancel: () => void } {
  const deps = useApp((s) => s.deps);
  const tasks = useApp((s) => s.tasks);
  const dep = deps?.find((d) => d.key === "musicAlign");
  const task = useMemo(
    () =>
      Object.values(tasks)
        .filter((x) => x.kind === "music_pack" && x.pack === "align" && x.st === "run")
        .sort((a, b) => b.id - a.id)[0],
    [tasks],
  );
  const act = (cmd: "music_pack_install" | "music_pack_remove") => () =>
    void invoke(cmd, { key: "align" })
      // 自己点了「取消」的（后端回 CANCELLED，没装完的部分它已经删了）不算出错，不弹提示
      .catch((e) => errText(e) !== "CANCELLED" && notify(cmd === "music_pack_install" ? t("「更准的对时间」没有装好") : t("「更准的对时间」没有删掉"), errText(e)))
      .finally(() => loadDeps().catch(() => undefined));
  // 下载中途取消（2.1 GB，同设置里「搜画面」的模型下载那样给「取消」）
  const cancel = () => {
    if (task) void invoke<boolean>("task_cancel", { id: task.id }).catch((e) => notify(t("没能取消"), errText(e)));
  };
  return { supported: !!dep, ok: !!dep?.ok, bytes: dep?.bytes, task, install: act("music_pack_install"), remove: act("music_pack_remove"), cancel };
}
