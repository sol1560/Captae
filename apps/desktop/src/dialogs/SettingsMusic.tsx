// M4 设置里的「Apple Music」两组（work/apple-music/PLAN.md 1.2；只在 Mac 版桌面端，Settings.tsx 按 isMac 挂）。
// 第一组：加入时默认（musicForm）、用 Shazam 认歌（musicShazam）、能不能控制「音乐」。
// 第二组「在本机对歌词时间」（S3 以后只有两行）：语音识别（就是「字幕」那一组的语音转文字，这里只写状态、点了跳过去）、
// 更准的对时间（人声分离 + 精确对齐，一个组件，M3 加的；下载 / 删除，装着的时候进度在原地；后端还不认这个组件时这一行不出）。
// 版式照现有的设置（.cp-group 里一行一项，名字 + 一句说明 + 右边一个按钮），参考了 affectUI Settings / Models（付费，只看版式）。
// 状态色只上小字（「已允许」）；没允许时右边一个「打开系统设置」。动效：没有新加的，进度条匀速（配方 c5）。
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import { errText, invoke } from "@/lib/bridge";
import { etaText } from "@/lib/format";
import { notify } from "@/lib/notify";
import { setSettings } from "@/lib/store";
import type { MusicPerm, Settings } from "@/lib/types";
import { modelInfo, useWhisper } from "@/lib/whisper";
import { ProgressBar } from "@/parts";
import { alignSize, sizeText, useAlignPack } from "@/pages/library/music";
import "./settings-music.css";

export function MusicSettings({ s, open }: { s: Settings; open: boolean }) {
  const [perm, setPerm] = useState<MusicPerm | null>(null);
  useEffect(() => {
    if (!open) return;
    const f = () =>
      invoke<MusicPerm>("music_permission")
        .then(setPerm)
        .catch(() => setPerm(null));
    f();
    // 去系统设置里改了再回来：窗口回到前面时再问一次
    addEventListener("focus", f);
    return () => removeEventListener("focus", f);
  }, [open]);
  return (
    <>
      <h3 className="cp-set-h">Apple Music</h3>
      <div className="cp-group">
        <div className="cp-set-row">
          <div>
            <b>{t("加入时默认")}</b>
            <small>{t("素材库、浏览器插件和 AI 助手加入时都按这个；弹窗里改了也会改这里")}</small>
          </div>
          <Select
            size="sm"
            aria-label={t("加入时默认")}
            className="cp-set-select"
            value={s.musicForm ?? "audio"}
            onChange={(v) => setSettings({ musicForm: v as Settings["musicForm"] })}
            options={[
              { value: "audio", label: t("只要音频") },
              { value: "video", label: t("音乐视频") },
            ]}
          />
        </div>
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("用 Shazam 认歌")}
            description={t("会把几段声音的指纹发给 Apple，用来认出歌名。关掉以后只按视频标题搜")}
            checked={s.musicShazam ?? true}
            onChange={(e) => setSettings({ musicShazam: e.target.checked })}
          />
        </div>
        <div className="cp-set-row">
          <div>
            <b>{t("控制「音乐」")}</b>
            <small className={perm === "yes" ? "am-on" : undefined}>
              {perm === "yes"
                ? t("已允许")
                : perm === "no"
                  ? t("没允许 · 会改放进「自动添加到音乐」文件夹，不进「Captae」播放列表")
                  : t("还没问过，或者「音乐」没开着查不出来 · 加入时会再查一次")}
            </small>
          </div>
          {perm === "no" ? (
            <Button variant="secondary" size="sm" className="cp-pill" onClick={() => invoke("music_open_privacy").catch((e) => notify(t("没能打开系统设置"), errText(e)))}>
              {t("打开系统设置")}
            </Button>
          ) : (
            <span />
          )}
        </div>
      </div>

      <h3 className="cp-set-h">{t("在本机对歌词时间")}</h3>
      <p className="cp-set-p">{t("歌词只有文字、或者时间对不上这段音频时用。都在这台电脑上做，不上传")}</p>
      <div className="cp-group">
        <WhisperRow />
        <AlignRow />
      </div>
    </>
  );
}

/** 语音识别：就是「字幕」那一组的语音转文字。这里只写装没装，点了跳过去 */
function WhisperRow() {
  const { state, model, task } = useWhisper();
  const m = modelInfo(model);
  return (
    <div className="cp-set-row">
      <div>
        <b>{t("语音识别")}</b>
        <small>
          {state === "ready"
            ? t("已装好 · 「{name}」模型", { name: m.label })
            : state === "installing"
              ? task?.note || t("正在准备…")
              : state === "checking"
                ? t("正在检查…")
                : t("还没装 · {size}，在「字幕」那一组装", { size: m.full })}
        </small>
        {state === "installing" && (
          <div className="cp-tprog">
            <ProgressBar p={(task?.pct ?? 0) / 100} indeterminate={!task || task.pct <= 0} tick={900} label={t("安装语音识别")} />
            <span className="num">{etaText(task?.eta) || `${Math.round(task?.pct ?? 0)}%`}</span>
          </div>
        )}
      </div>
      <Button variant="ghost" size="sm" onClick={() => document.getElementById("set-subs")?.scrollIntoView({ block: "start", behavior: "smooth" })}>
        {t("去看看")}
      </Button>
    </div>
  );
}

/** 更准的对时间：人声分离 + 精确对齐（S3：主要让中文歌更准）。大小用 deps_status 的 bytes（M3 实测：下载约 2.1 GB、装好占约 2.8 GB） */
function AlignRow() {
  const align = useAlignPack();
  const task = align.task;
  if (!align.supported) return null;
  return (
    <div className="cp-set-row">
      <div>
        <b>{t("更准的对时间")}</b>
        <small>
          {task
            ? task.note || t("正在下载…")
            : align.ok
              ? align.bytes
                ? t("已下载 · 占 {size}", { size: sizeText(align.bytes) })
                : t("已下载")
              : `${t("人声分离 + 精确对齐，主要让中文歌更准")} · ${t("下载{size}", { size: alignSize(align.bytes) })}`}
        </small>
        {task && (
          <div className="cp-tprog">
            <ProgressBar p={task.pct / 100} indeterminate={task.pct <= 0} tick={900} label={t("下载进度")} />
            <span className="num">{etaText(task.eta) || `${Math.round(task.pct)}%`}</span>
          </div>
        )}
      </div>
      {task ? (
        <Button variant="ghost" size="sm" onClick={align.cancel}>
          {t("取消")}
        </Button>
      ) : align.ok ? (
        <Button variant="ghost" size="sm" onClick={align.remove}>
          {t("删除")}
        </Button>
      ) : (
        <Button variant="secondary" size="sm" className="cp-pill" onClick={align.install}>
          {t("下载")}
        </Button>
      )}
    </div>
  );
}
