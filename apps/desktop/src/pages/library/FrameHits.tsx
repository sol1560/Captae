// 搜索时「画面相近的」那一组（1.0 设计稿 D1 的骨架）：按画面内容找到的帧，按素材分组，每条素材下面一排小图，每张带时间，点了从那一秒播。
// 图片素材也在这一组里（一张图就是一帧）：后端照样一条素材一组、里面一张（at 不用）；这里把图片收进最后一张卡片「图片」，
// 小图上没有时间，点了选中那张图。
// 和「字幕里说到的」（CueHits.tsx）是同一种卡片，排在它后面：台词命中是精确的，画面是按相似度找的。
// S2 实测：英文的画面结果基本可信；中文的大约一半是对的，库里没有的东西偶尔也会出几张沾边的。
// 所以这一组的名字叫「画面相近的」，标题旁边一直写着「不一定都对」，不加粗、不标「命中」，分数也不显示。
// 模型没下、正在下、素材还在一条条看的时候，这一组的位置上是一行状态（.cp-note：浅灰凹面 + 小图标 + 右边一个按钮），标题和台词照常有结果。
// 模型下好了、但自检没过（这台电脑上算出来的不对，后端 vision/selfcheck.rs）时也是这一行状态，说明用不了和原因，没有按钮。
// 版式参考了 affectUI Folders / Overview（付费，只看版式：小标题 + 数量，下面一排卡片）。
// 动效（docs/MOTION.md j）：搜索结果不动画，小图读到就直接显示（结果跟着打字变；「字幕里说到的」那一组的小图也是直接显示）。
// 那一行状态（要下模型、正在下、正在看素材）跟着后台的进度直接换，进度条是 parts 的 ProgressBar（配方 c5，匀速）。
import { useCallback, useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { errText, fileSrc, invoke } from "@/lib/bridge";
import { mb } from "@/lib/format";
import { notify } from "@/lib/notify";
import { onEvent } from "@/lib/store";
import type { FrameIndex } from "@/lib/types";
import { ProgressBar, SiteIcon } from "@/parts";
import { isImage, siteKey, siteName, type Asset } from "./model";
import { mmss } from "./player/model";

export type { FrameIndex };
/** 一帧：第几秒、小图（电脑上的文件路径，显示时过 fileSrc）、相似度（不显示） */
export type FrameHit = { at: number; thumb: string; score: number };
type Group = { asset: Asset; hits: FrameHit[]; more: number };
type Result = { status: FrameIndex; total: number; groups: Group[] };

/** 状态行左边的小图标：一个取景框里一个点（和「画面」对应，不上色） */
const Eye = () => (
  <svg width="16" height="16" viewBox="0 0 18 18" fill="none" aria-hidden>
    <rect x="2.25" y="3.75" width="13.5" height="10.5" rx="2.5" stroke="currentColor" strokeWidth="1.5" />
    <circle cx="9" cy="9" r="2.1" stroke="currentColor" strokeWidth="1.5" />
  </svg>
);

export function FrameHits({ q, kind, onPlay, onOpen, onCount }: { q: string; kind: string; onPlay: (a: Asset, at: number) => void; onOpen: (a: Asset) => void; onCount?: (n: number, busy: boolean) => void }) {
  const [res, setRes] = useState<Result | null>(null);
  const [all, setAll] = useState(false);
  const [tick, setTick] = useState(0);
  // 视频和图片有画面可搜：类型筛选是别的（音频、网页）时不搜
  const off = !!kind && kind !== "video" && kind !== "image";
  // 状态是后端推过来的（模型下载的进度、看到第几条）：这一行状态跟着动，不用再问一遍
  const [live, setLive] = useState<FrameIndex | null>(null);
  useEffect(() => onEvent("library", () => setTick((n) => n + 1)), []);
  useEffect(() => onEvent("frame_index", (ev) => setLive(ev.status)), []);
  useEffect(() => setAll(false), [q, kind]);
  useEffect(() => {
    if (!q.trim() || off) return setRes(null);
    let on = true;
    invoke<Result>("library_frames_search", { q, kind: kind || null })
      .then((r) => {
        if (!on) return;
        setRes(r);
        setLive(null);
      })
      .catch(() => on && setRes(null));
    return () => {
      on = false;
    };
  }, [q, kind, off, tick]);
  const st = live ?? res?.status;
  // 模型刚下好、又看完了几条素材：结果可能多了，隔一会儿再搜一次（不是每看完一条就搜）
  const stamp = st ? `${st.enabled}/${st.model.have}/${st.indexed}` : "";
  const seen = res ? `${res.status.enabled}/${res.status.model.have}/${res.status.indexed}` : "";
  useEffect(() => {
    if (!stamp || !seen || stamp === seen) return;
    const id = window.setTimeout(() => setTick((n) => n + 1), 1500);
    return () => window.clearTimeout(id);
  }, [stamp, seen]);
  // 模型在这台电脑上用不了（自检没过）：不会再有结果，不算「还在准备」
  const broken = !!st && st.model.have && !!st.model.unusable;
  const busy = !!st && st.enabled && st.available && !broken && (!st.model.have || st.indexed < st.total);
  useEffect(() => onCount?.(res?.total ?? 0, busy), [res, busy, onCount]);
  const act = useCallback((action: string, on?: boolean) => {
    invoke<FrameIndex>("frame_index_set", { action, on })
      .then(setLive)
      .catch((e) => notify(t("没有改成"), errText(e)));
  }, []);
  if (!res || !st || !st.enabled || !st.available) return null;

  const dl = st.model.downloading;
  const note = !st.model.have ? (
    dl ? (
      <div className="cp-note lib-fr-note">
        <Eye />
        <div className="grow">
          {t("正在下载搜画面用的模型")}
          <div className="cp-tprog">
            <ProgressBar p={dl.done / dl.total} tick={500} label={t("下载模型")} />
            <span className="num">{t("{done} / {total}", { done: mb(dl.done / 1e6), total: mb(dl.total / 1e6) })}</span>
          </div>
        </div>
        <Button variant="ghost" size="sm" onClick={() => act("cancel")}>
          {t("取消")}
        </Button>
      </div>
    ) : (
      <div className="cp-note lib-fr-note">
        <Eye />
        <div className="grow">
          {t("搜画面要先下载一个模型，约 {size}", { size: mb(st.model.bytes / 1e6) })}
          <small>{st.model.error ? t("上次没下成：{why}", { why: st.model.error }) : t("只在这台电脑上算，画面不会发给任何人。标题和字幕不用它，照常能搜")}</small>
        </div>
        <Button variant="secondary" size="sm" className="cp-pill" onClick={() => act("download")}>
          {t("下载")}
        </Button>
      </div>
    )
  ) : st.model.unusable ? (
    <div className="cp-note lib-fr-note">
      <Eye />
      <div className="grow">
        {t("搜画面在这台电脑上用不了：{why}", { why: st.model.unusable })}
        <small>{t("标题和字幕不用它，照常能搜")}</small>
      </div>
    </div>
  ) : st.indexed < st.total ? (
    <div className="cp-note lib-fr-note">
      <Eye />
      <div className="grow">
        {st.paused ? t("先不看了 · 看到第 {k} 条，共 {n} 条", { k: st.indexed, n: st.total }) : t("正在看素材里的画面 · 看到第 {k} 条，共 {n} 条", { k: st.indexed, n: st.total })}
        <small>{t("下面只有已经看过的素材里的；没看到的，看完以后再搜就有")}</small>
        <div className="cp-tprog">
          <ProgressBar p={st.indexed / st.total} tone={st.paused ? "paused" : undefined} tick={1000} label={t("看了多少条素材")} />
          <span className="num">{Math.round((st.indexed / st.total) * 100)}%</span>
        </div>
      </div>
      <Button variant="ghost" size="sm" onClick={() => act("pause", !st.paused)}>
        {st.paused ? t("接着看") : t("暂停")}
      </Button>
    </div>
  ) : null;

  if (!note && !res.total) return null;
  const videos = res.groups.filter((g) => !isImage(g.asset));
  const images = res.groups.filter((g) => isImage(g.asset));
  const groups = all ? videos : videos.slice(0, 4);

  return (
    <section className="lib-cues lib-frames-hits" aria-label={t("画面相近的")}>
      <div className="lib-cues-head">
        <span>
          {t("画面相近的")}
          {res.total > 0 && <b>{t("{n}张", { n: res.total })}</b>}
        </span>
        {res.total > 0 && <span className="lib-fr-hint">{t("按画面内容找的，不一定都对")}</span>}
      </div>
      {note}
      {groups.map((g) => (
        <div key={g.asset.id} className="lib-cue-group lib-fr-group">
          <div className="lib-cue-body">
            <button className="lib-cue-title lib-fr-title" onClick={() => onOpen(g.asset)} title={t("看这条素材")}>
              <b>{g.asset.title}</b>
              <span>
                <SiteIcon site={siteKey(g.asset)} size={12} />
                {siteName(g.asset)}
                {g.asset.dur ? ` · ${g.asset.dur}` : ""}
              </span>
            </button>
            <ul className="lib-fr-row">
              {g.hits.map((h) => (
                <li key={h.at}>
                  <button className="lib-fr" onClick={() => onPlay(g.asset, h.at)} title={t("从这里开始播")} aria-label={t("{time} 的画面，从这里开始播", { time: mmss(h.at) })}>
                    <img src={fileSrc(h.thumb)} alt="" draggable={false} loading="lazy" decoding="async" />
                    <span className="dur">{mmss(h.at)}</span>
                  </button>
                </li>
              ))}
            </ul>
            {g.more > 0 && (
              <button className="cp-link lib-cue-more lib-fr-more" onClick={() => onOpen(g.asset)}>
                {t("这条里还有{n}张", { n: g.more })}
              </button>
            )}
          </div>
        </div>
      ))}
      {!all && videos.length > 4 && (
        <button className="cp-link lib-cue-all" onClick={() => setAll(true)}>
          {t("显示全部{n}个素材", { n: videos.length })}
        </button>
      )}
      {images.length > 0 && (
        <div className="lib-cue-group lib-fr-group lib-fr-images">
          <div className="lib-cue-body">
            <div className="lib-cue-title lib-fr-title">
              <b>{t("图片§搜索结果里「画面相近的」那一组，图片素材的小标题")}</b>
              <span>{t("{n}张", { n: images.length })}</span>
            </div>
            <ul className="lib-fr-row" data-wrap>
              {images.map((g) => (
                <li key={g.asset.id}>
                  <button className="lib-fr" onClick={() => onOpen(g.asset)} title={g.asset.title} aria-label={t("图片「{title}」，看这张图", { title: g.asset.title })}>
                    <img src={fileSrc(g.hits[0]?.thumb)} alt="" draggable={false} loading="lazy" decoding="async" />
                  </button>
                </li>
              ))}
            </ul>
          </div>
        </div>
      )}
    </section>
  );
}
