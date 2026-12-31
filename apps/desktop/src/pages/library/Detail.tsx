// 右侧详情浮卡（和下载页同一张卡：照 m4 右上角「来源 / 用量」）：预览（能在这里直接播）、标题、简介、操作，
// 下面分节：信息（来源、格式、分辨率、时长、大小、时间、位置、标签）、处理（转换 / 字幕 / 剪辑）。
// 动效：换素材是高频操作，鼠标点只做 120ms 透明度交叉淡化，键盘上下键直接换、不动画（配方 e2）；分节展开收起用 Collapse。
// 拼接按第一段记：第一段的「处理」最上面是拼接的进度和「取消」（Steps.tsx ConcatOp）。
import {
  ArrowExpand01Icon,
  AiBrain01Icon,
  ArrowDown01Icon,
  Cancel01Icon,
  Delete02Icon,
  Download04Icon,
  File01Icon,
  FolderCodeIcon,
  Folder01Icon,
  Link01Icon,
  MoreHorizontalIcon,
  MusicNote03Icon,
  PlayIcon,
  PlusSignIcon,
  SparklesIcon,
  SquareArrowUpRight02Icon,
} from "@hugeicons/core-free-icons";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DropdownMenu } from "@/components/ui/dropdown-menu";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Select } from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { TextField } from "@/components/ui/text-field";
import { t } from "@/i18n";
import { fileSrc, invoke, native, platform } from "@/lib/bridge";
import { bare, home } from "@/lib/format";
import { getPref, setPref } from "@/lib/prefs";
import { onEvent, useApp } from "@/lib/store";
import { Tooltip } from "@/components/ui/tooltip";
import { Collapse, Icon, IconSwap, TipIcon } from "@/parts";
import { addTag, convert, copyLink, moveToTrash, openFile, openProject, openSnapshot, openSource, redownload, removeTag, REVEAL, revealFile, revealProject, shareToAI, useOp } from "./act";
import { Convert } from "./Convert";
import { fetchAsset, knownAsset } from "./data";
import { setCategory } from "./categories";
import { Cover } from "./Grid";
import { ConcatOp } from "./Steps";
import { assetMenu, type Tool } from "./menu";
import { fullTime, isAudio, isImage, isMedia, isSite, isVideo, isWeb, placeOf, sitePages, sourceUrl, type Asset } from "./model";
import { Subtitle } from "./Subtitle";
import { canMusic, openMusic } from "./music";
import { Trim } from "./Trim";
import { BACKEND, LAZY_MEDIA, MEDIA_PRELOAD, WEBKIT_GTK } from "./player/engine";
import { MiniPreview } from "./player/Mini";
// 网页版：下载到这台设备、放不了的编码、位置写服务器上的（web/MainParts.tsx）
import { WEB } from "@/web/env";

/** 画面是网页下面的原生层（macOS 桌面端的 libmpv）：预览固定在详情卡上面，不跟着卡片里的内容滚 */
const PIN = !WEB && BACKEND === "native";
import { CantPlay, placeOnServer, SaveButton } from "@/web/MainParts";
import { usePlayable } from "@/web/playable";

const EASE = [0.23, 1, 0.32, 1] as const;

export type DetailProps = {
  a: Asset;
  /** 换素材是键盘触发的：直接换，不淡入淡出 */
  instant: boolean;
  tool: Tool;
  onTool: (t: Tool) => void;
  onAskTrash: (a: Asset) => void;
  onAskRemove: (a: Asset) => void;
  /** 点「原素材」：选中那一条 */
  onOpenAsset: (id: number) => void;
  /** 每变一次，「处理」那一节就打开一次（右键菜单里点了「字幕…」之类） */
  openTools?: number;
  /** 文件不在了的说明旁边：只看这样的素材（已经在只看了就不给） */
  onShowGone?: () => void;
  /** 窄窗口的浮卡有关闭按钮 */
  onClose?: () => void;
  /** 从某一秒开始播（搜台词时点了一句）：n 每次不同，同一句再点一次也会再跳过去。用完调 onSeeked 清掉，
   *  免得换了素材再换回来、窄窗口宽窗口来回切（播放器重新挂上）时又从那一秒自己播起来 */
  seek?: { id: number; at: number; n: number } | null;
  onSeeked?: () => void;
  /** 放大（1.0）：at 是现在播到的秒数；mode = edit 直接进剪辑 */
  onBig?: (a: Asset, at?: number, mode?: "view" | "edit") => void;
};

/** 换素材的交叉淡化：鼠标点 120ms，键盘直接换。退场的那张拿不到新 props，
 *  所以「这次是不是键盘」要经 custom 同时传给 AnimatePresence 和卡片（配方 1.4 第 7 条，课 03/05） */
const SWAP = {
  hide: { opacity: 0 },
  show: (instant: boolean) => ({ opacity: 1, transition: { duration: instant ? 0 : 0.12, ease: EASE } }),
  gone: (instant: boolean) => ({ opacity: 0, transition: { duration: instant ? 0 : 0.12, ease: EASE } }),
};

export function Detail(p: DetailProps) {
  const { a } = p;
  return (
    <AnimatePresence mode="popLayout" initial={false} custom={p.instant}>
      {/* lib-dpin（1.0 播放器）：画面是原生层时，预览固定在卡片上面、下面那一截（lib-dscroll）自己滚，见 player/hole.ts */}
      <motion.div key={a.id} className={`cp-dcard lib-dcard${PIN ? " lib-dpin" : ""}`} custom={p.instant} variants={SWAP} initial="hide" animate="show" exit="gone">
        {p.onClose && (
          <div className="cp-dclose">
            <TipIcon size="sm" variant="secondary" icon={Cancel01Icon} label={t("关上详情")} onClick={p.onClose} />
          </div>
        )}
        {WEB || BACKEND === "video" ? (
          // 网页版用浏览器的 <video>（PLAN 第 3 节 D：libmpv 只在桌面端）；Windows、Linux 桌面端这一版也是（没有原生画面层），多一个「放大」
          <LegacyPreview
            a={a}
            // 网页版也能放大、进剪辑（1.0 第 3 阶段 D）：那一页的播放器同样是浏览器的 <video>
            onBig={p.onBig}
            seek={p.seek && p.seek.id === a.id ? p.seek : null}
            onSeeked={p.onSeeked}
            // 「转一份能放的」：直接转成浏览器都能放的 MP4（H.264 + AAC），进度在下面「处理 › 转换」里
            onConvert={() => {
              p.onTool("convert");
              void convert(a, "MP4", null, null);
            }}
          />
        ) : (
          <MiniPreview a={a} seek={p.seek && p.seek.id === a.id ? p.seek : null} onSeeked={p.onSeeked} onBig={p.onBig} />
        )}
        <div className="lib-dscroll">
        <div className="cp-dtitle lib-dtitle">{a.title}</div>
        {a.desc && <p className="cp-desc lib-desc">{a.desc}</p>}
        {!a.exists && (
          <div className="cp-note lib-missing" data-tone="err">
            <svg width="16" height="16" viewBox="0 0 18 18" fill="none" aria-hidden>
              <circle cx="9" cy="9" r="7.25" stroke="currentColor" strokeWidth="1.5" />
              <path d="M9 5.6v4" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" />
              <circle cx="9" cy="12.3" r="1" fill="currentColor" />
            </svg>
            <div className="grow">
              {t("文件已经不在了")}
              {/* 路径以「~」开头不会自动空格，原文里的空格要留着 */}
              <small>{t("原来放在 {path}，可能被移走或删掉了", { path: home(a.path) })}</small>
              {p.onShowGone && (
                <button className="cp-link" onClick={p.onShowGone}>
                  {t("看看还有哪些文件不在了")}
                </button>
              )}
            </div>
          </div>
        )}
        <Actions {...p} />

        <Section id="info" title={t("信息")}>
          <Info a={a} onOpenAsset={p.onOpenAsset} />
          <Tags a={a} />
        </Section>
        {a.exists && (isMedia(a) || isImage(a)) && (
          <Section id="tools" title={isImage(a) ? t("转换格式") : t("处理")} openSignal={p.openTools}>
            {isVideo(a) && <ConcatOp a={a} />}
            {isMedia(a) && (
              <SegmentedControl
                aria-label={t("处理")}
                size="sm"
                fullWidth
                className="lib-tools"
                value={p.tool}
                onChange={(v) => p.onTool(v as Tool)}
                options={[
                  { value: "convert", label: t("转换") },
                  { value: "subtitle", label: t("字幕") },
                  { value: "trim", label: t("剪辑") },
                ]}
              />
            )}
            {/* 换处理是点分段控件，一下子换，不做动画（高频、功能性，配方 j1「筛选不动」同理） */}
            {!isMedia(a) || p.tool === "convert" ? <Convert a={a} /> : p.tool === "subtitle" ? <Subtitle a={a} /> : <Trim a={a} />}
          </Section>
        )}
        </div>
      </motion.div>
    </AnimatePresence>
  );
}

/* ---------------- 预览：能在这里直接播（本地文件用 fileSrc 转成 asset: 地址） ---------------- */

/** 点了播放以后多久还没有画面就算放不了。实测（Captae 窗口，2026-11-24）：本地 MP4、MP3 一秒内就开始；
 *  VP9 的 WebM 只读到尺寸就停住（readyState 1），不报错、play() 也不返回，靠这个退回「用默认程序打开」 */
const STALL_MS = 4000;

/** 播放用的地址。Linux 上 WebKitGTK 放不了 asset 协议的视频，要先问 Captae 要一个本机小服务的地址（media_server.rs）；
 *  别的系统直接用 fileSrc。要不到（文件不在放行范围里）时是空的，靠下面的「放不了」兜住 */
function useMediaSrc(path: string, want: boolean): string {
  const direct = platform !== "linux" || !native;
  const [src, setSrc] = useState("");
  useEffect(() => {
    if (direct || !want) return;
    let live = true;
    setSrc("");
    invoke<string>("media_src", { path })
      .then((u) => live && setSrc(u))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [direct, want, path]);
  return direct ? fileSrc(path) : src;
}

/** 1.0 以前的小预览：系统的 <video>。桌面端换成 libmpv（player/Mini.tsx）以后，网页版和 Linux 上原生播放器不可用时还用它（PLAN 第 3 节 D） */
export function LegacyPreview({ a, seek, onSeeked, onConvert, onBig }: { a: Asset; seek?: { at: number; n: number } | null; onSeeked?: () => void; onConvert?: () => void; onBig?: (a: Asset, at?: number) => void }) {
  const [play, setPlay] = useState(false);
  const [bad, setBad] = useState(false);
  const media = useRef<HTMLMediaElement | null>(null);
  // 要跳到的那一秒：播放器还没挂上、还没读到时长时先记着，读到了再跳（loadedmetadata）
  const pending = useRef<number | null>(null);
  const keep = (el: HTMLMediaElement | null) => {
    media.current = el;
    if (el && pending.current != null && el.readyState >= HTMLMediaElement.HAVE_METADATA) {
      el.currentTime = pending.current;
      pending.current = null;
    }
  };
  useEffect(() => {
    if (!seek) return;
    const m = media.current;
    if (m && m.readyState >= HTMLMediaElement.HAVE_METADATA) {
      m.currentTime = seek.at;
      void m.play().catch(() => undefined);
    } else {
      pending.current = seek.at;
      setPlay(true);
    }
    onSeeked?.();
  }, [seek?.n]); // eslint-disable-line react-hooks/exhaustive-deps
  // 主窗口藏到后台了（shell/CloseAsk.tsx）：放着的停下；还没读出来的退回封面，免得读好了又放起来
  useEffect(
    () =>
      onEvent("window_hidden", () => {
        const m = media.current;
        if (m && m.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA) m.pause();
        else setPlay(false);
      }),
    [],
  );
  const onMeta = (e: { currentTarget: HTMLMediaElement }) => {
    if (pending.current != null) {
      e.currentTarget.currentTime = pending.current;
      pending.current = null;
    }
  };
  // Linux 桌面端不用 autoPlay（等于 preload="auto"，有的 MP4 一放就停住，见 engine.ts 的 WEBKIT_GTK）：读出第一帧再放
  const auto = WEBKIT_GTK
    ? { preload: MEDIA_PRELOAD, onLoadedData: (e: { currentTarget: HTMLMediaElement }) => void e.currentTarget.play().catch(() => undefined) }
    : { autoPlay: true };
  // D2 网页版：服务器先看过编码，这台浏览器放不了的（HEVC、AC3）不给播放按钮，直接说明（浏览器自己不报错，等不到 onError）。
  // 列表里来的素材可能还没带着结论（服务器在后台看），这里补问一次；问到以前先不给播放按钮（一两百毫秒的事）
  const verdict = usePlayable(a);
  const cant = WEB && a.exists && !!verdict && !verdict.ok;
  const canPlay = a.exists && (isVideo(a) || isAudio(a)) && !!verdict && !cant;
  const src = useMediaSrc(a.path, play);
  useEffect(() => {
    if (!play || bad) return;
    const timer = window.setTimeout(() => {
      const m = media.current;
      if (!m || m.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA) return;
      // iPhone、iPad：点系统控件上的播放之前不取数据，只读到时长（player/engine.ts 的 LAZY_MEDIA）。读到了时长、还没开始播的是在等人点，不算放不了
      if (LAZY_MEDIA && m.paused && m.readyState >= HTMLMediaElement.HAVE_METADATA) return;
      setBad(true);
    }, STALL_MS);
    return () => window.clearTimeout(timer);
  }, [play, bad]);
  return (
    <div className="cp-preview lib-preview" data-kind={a.type} data-gone={!a.exists || undefined} data-playing={(play && !bad) || undefined}>
      {play && isVideo(a) && !bad ? (
        // 系统自带的播放控件：键盘、全屏、画中画都有；放不了（MKV 这类 WebKit 不认的报错，WebM 停住不动）就退回「用默认程序打开」
        <video ref={keep} src={src || undefined} controls {...auto} playsInline onLoadedMetadata={onMeta} onError={() => setBad(true)} />
      ) : (
        <Cover a={a} bars={44} />
      )}
      {play && isAudio(a) && !bad && <audio ref={keep} className="lib-audio" src={src || undefined} controls {...auto} onLoadedMetadata={onMeta} onError={() => setBad(true)} />}
      {canPlay && !play && (
        <button className="cp-play lib-play" aria-label={t("在这里播放")} title="" onClick={() => setPlay(true)}>
          <Icon icon={PlayIcon} size={15} />
        </button>
      )}
      {/* Windows、Linux 桌面端：进放大后的预览（那里是 <video> 版的播放器壳）。按钮和 Mini.tsx 里的是同一个 */}
      {canPlay && !play && onBig && (
        <Tooltip content={t("放大")}>
          <button className="cp-play lib-play lib-bigbtn" aria-label={t("放大")} onClick={() => onBig(a)}>
            <Icon icon={ArrowExpand01Icon} size={15} />
          </button>
        </Tooltip>
      )}
      {!play && a.dur && <span className="dur">{a.dur}</span>}
      {bad && (
        <div className="lib-unplayable">
          <span>{t("这个文件在这里放不了")}</span>
          <Button size="sm" variant="secondary" className="cp-pill" onClick={() => openFile(a)}>
            {WEB ? t("在新标签页打开") : t("用默认程序打开")}
          </Button>
        </div>
      )}
      {cant && <CantPlay a={a} p={verdict} onConvert={() => onConvert?.()} />}
    </div>
  );
}

/* ---------------- 操作 ---------------- */

function Actions({ a, onAskTrash, onAskRemove, onTool }: DetailProps) {
  const url = sourceUrl(a);
  const more = (
    <DropdownMenu
      align="end"
      aria-label={t("素材的更多操作")}
      items={assetMenu(a, { askTrash: onAskTrash, askRemove: onAskRemove, tool: (_x, tl) => onTool(tl) })}
      trigger={({ triggerProps }) => <TipIcon size="sm" variant="secondary" icon={MoreHorizontalIcon} label={t("更多")} {...triggerProps} />}
    />
  );
  if (!a.exists)
    return (
      <div className="cp-dactions">
        {url && (
          <Button size="sm" className="cp-pill" icon={<Icon icon={Download04Icon} size={14} />} onClick={() => redownload(a)}>
            {t("重新下载")}
          </Button>
        )}
        {url && <TipIcon size="sm" variant="secondary" icon={Link01Icon} label={t("复制来源链接")} onClick={() => copyLink(a)} />}
        <span className="end">
          <Button variant="ghost" size="sm" icon={<Icon icon={Delete02Icon} size={14} />} onClick={() => onAskRemove(a)}>
            {t("从素材库移除")}
          </Button>
        </span>
      </div>
    );
  return (
    <div className="cp-dactions">
      {/* 网页版：复刻的整站先不给「打开」（回放服务挂到服务器上是第 3 阶段的事），定格版是单个文件，照样能看 */}
      {!(WEB && isSite(a)) && (
        <TipIcon size="sm" variant="secondary" icon={SquareArrowUpRight02Icon} label={isWeb(a) ? t("在浏览器中打开") : WEB ? t("在新标签页打开") : t("用默认程序打开")} onClick={() => openFile(a)} />
      )}
      {/* 网页版：复刻的整站是服务器上的一个文件夹，没有「下载到这台设备」；有定格版时下载定格版（下面 SiteButtons 里） */}
      {WEB ? !isSite(a) && <SaveButton a={a} /> : <TipIcon size="sm" variant="secondary" icon={Folder01Icon} label={t(REVEAL)} onClick={() => revealFile(a)} />}
      {isSite(a) && <SiteButtons a={a} />}
      {!isImage(a) && !isWeb(a) && !WEB && <ShareButton a={a} />}
      {canMusic(a) && <MusicButton a={a} />}
      {url && <TipIcon size="sm" variant="secondary" icon={Link01Icon} label={t("复制来源链接")} onClick={() => copyLink(a)} />}
      {more}
      <span className="end">
        <Button variant="ghost" size="sm" icon={<Icon icon={Delete02Icon} size={14} />} onClick={() => onAskTrash(a)}>
          {moveToTrash()}
        </Button>
      </span>
    </div>
  );
}

/** 复刻的整站：第一页的定格版存成了才给「打开定格版」；有 AI 写的工程（插件里「用 AI 复刻成可改的工程」写的）才给预览、在访达中显示。
 *  网页版只有定格版（在新标签页打开）；AI 复刻的工程要回放服务，先藏着 */
function SiteButtons({ a }: { a: Asset }) {
  const [snap, setSnap] = useState<string | null>(null);
  const [dir, setDir] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setSnap(null);
    setDir(null);
    invoke<string | null>("site_snapshot", { id: a.id })
      .then((p) => live && setSnap(p))
      .catch(() => undefined);
    // 网页版不问：预览和「在访达中显示」都要这台电脑上的回放服务和文件夹，服务器上没有（按钮本来就不出现）
    if (!WEB)
      invoke<string | null>("site_project_dir", { id: a.id })
        .then((d) => live && setDir(d))
        .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [a.id]);
  return (
    <>
      {snap && <TipIcon size="sm" variant="secondary" icon={File01Icon} label={WEB ? t("在新标签页打开定格版") : t("打开定格版（原网站的代码回放不了时看它）")} onClick={() => openSnapshot(snap)} />}
      {snap && WEB && <TipIcon size="sm" variant="secondary" icon={Download04Icon} label={t("把定格版下载到这台设备")} onClick={() => revealFile(a)} />}
      {dir && !WEB && (
        <>
          <TipIcon size="sm" variant="secondary" icon={AiBrain01Icon} label={t("预览 AI 复刻的工程")} onClick={() => openProject(a)} />
          <TipIcon size="sm" variant="secondary" icon={FolderCodeIcon} label={t("在访达中显示 AI 复刻的工程")} onClick={() => revealProject(dir)} />
        </>
      )}
    </>
  );
}

/** 发给 AI：整理文字稿和关键帧放进剪贴板；整理的时候图标换成转圈（图标互换 100ms，配方 c7），提示里写进度 */
function ShareButton({ a }: { a: Asset }) {
  const op = useOp(a.id, "share");
  const busy = op?.st === "run";
  return (
    <TipIcon
      size="sm"
      variant="secondary"
      label={busy ? t("正在整理{pct}%", { pct: Math.round(op?.p ?? 0) }) : t("发给 AI：文字稿和关键帧放进剪贴板")}
      aria-busy={busy || undefined}
      icon={
        <IconSwap k={busy ? "busy" : "idle"}>
          {busy ? <Spinner size={14} /> : <Icon icon={AiBrain01Icon} size={16} />}
        </IconSwap>
      }
      onClick={() => !busy && shareToAI(a)}
    />
  );
}

/** 加入 Apple Music（work/apple-music/PLAN.md 1.1）：右键菜单「加入 Apple Music…」在详情里看得见的入口。
 *  三种样子：平时；正在加（照 ShareButton，图标换成转圈，配方 c7 的 IconSwap 100ms）；加过了（音符右下角一个小对勾）。
 *  正在加时点它打开弹窗看步骤（弹窗认得这个任务，直接是「加入中」那一步）；加过了点它是「这首已经加进「音乐」了」 */
function MusicButton({ a }: { a: Asset }) {
  const op = useOp(a.id, "music");
  const busy = op?.st === "run";
  const added = !busy && (!!a.music || op?.st === "ok");
  return (
    <TipIcon
      size="sm"
      variant="secondary"
      label={busy ? t("正在加入 Apple Music {pct}%", { pct: Math.round(op?.p ?? 0) }) : added ? t("已在 Apple Music 里") : t("加入 Apple Music")}
      aria-busy={busy || undefined}
      icon={
        <IconSwap k={busy ? "busy" : added ? "added" : "idle"}>
          {busy ? (
            <Spinner size={14} />
          ) : (
            <span className="lib-am-ico" data-added={added || undefined}>
              <Icon icon={MusicNote03Icon} size={16} />
              {added && (
                <svg className="ok" viewBox="0 0 10 10" aria-hidden>
                  <circle cx="5" cy="5" r="5" />
                  <path d="M2.9 5.1l1.4 1.4 2.8-3" />
                </svg>
              )}
            </span>
          )}
        </IconSwap>
      }
      onClick={() => openMusic(a)}
    />
  );
}

/* ---------------- 分节（和下载页的详情同一个写法，收起状态记在界面偏好里） ---------------- */

function Section({ id, title, openSignal, children }: { id: string; title: string; openSignal?: number; children: ReactNode }) {
  const [open, setOpen] = useState(() => getPref(`lsec:${id}`, true));
  useEffect(() => {
    if (openSignal) setOpen(true);
  }, [openSignal]);
  const toggle = () =>
    setOpen((v) => {
      setPref(`lsec:${id}`, !v);
      return !v;
    });
  return (
    <section className="cp-dsec" data-open={open || undefined}>
      <div className="cp-dsec-h">
        <button className="t" aria-expanded={open} onClick={toggle}>
          {title}
          <Icon icon={ArrowDown01Icon} size={14} className="chev" />
        </button>
      </div>
      <Collapse open={open}>
        <div className="cp-dsec-b">{children}</div>
      </Collapse>
    </section>
  );
}

/* ---------------- 信息 ---------------- */

function Info({ a, onOpenAsset }: { a: Asset; onOpenAsset: (id: number) => void }) {
  const url = sourceUrl(a);
  const parent = useParent(a.parent_id ?? null);
  const cats = useApp((s) => s.categories);
  return (
    <dl className="cp-kv lib-kv">
      {cats.length > 0 && (
        <>
          <dt className="lib-cat-dt">{t("分类")}</dt>
          <dd className="lib-cat-dd">
            <CategorySelect a={a} />
          </dd>
        </>
      )}
      <dt>{t("来源")}</dt>
      <dd>
        {url ? (
          <button className="lib-src" title={t("在浏览器里打开{url}", { url })} onClick={() => openSource(a)}>
            {bare(url)}
          </button>
        ) : (
          <span className="lib-muted">{t("本地文件")}</span>
        )}
      </dd>
      <dt>{isSite(a) ? t("页数") : t("格式")}</dt>
      <dd>{isSite(a) ? sitePages(a) : a.fmt || "—"}</dd>
      {a.res && a.res !== "—" && (
        <>
          <dt>{isImage(a) ? t("尺寸") : t("分辨率")}</dt>
          <dd className="num">{a.res}</dd>
        </>
      )}
      {a.dur && (
        <>
          <dt>{t("时长")}</dt>
          <dd className="num">{a.dur}</dd>
        </>
      )}
      <dt>{t("大小")}</dt>
      <dd className="num">{a.size}</dd>
      <dt>{isWeb(a) ? t("存于") : t("下载于")}</dt>
      <dd className="num">{fullTime(a.created_at) || a.when}</dd>
      <dt>{t("位置")}</dt>
      <dd>
        {a.exists ? (
          <button className="lib-place" title={t("{action}：{path}", { action: t(REVEAL), path: home(a.path) })} onClick={() => revealFile(a)}>
            {WEB ? placeOnServer(a.path) : placeOf(a.path)}
          </button>
        ) : (
          <span className="lib-muted" title={home(a.path)}>
            {placeOf(a.path)}
          </span>
        )}
      </dd>
      {parent && (
        <>
          <dt>{t("原素材")}</dt>
          <dd>
            <button className="lib-place" title={t("看原来那一条")} onClick={() => onOpenAsset(parent.id)}>
              {parent.title}
            </button>
          </dd>
        </>
      )}
    </dl>
  );
}

/** 详情里的「分类」：选了就是用户亲手放的（之后自动整理不再动它）。先在本地换上，后端回来再跟着素材库刷新 */
function CategorySelect({ a }: { a: Asset }) {
  const cats = useApp((s) => s.categories);
  const [v, setV] = useState(a.category_id != null ? String(a.category_id) : "");
  useEffect(() => setV(a.category_id != null ? String(a.category_id) : ""), [a.id, a.category_id]);
  return (
    <Select
      size="sm"
      aria-label={t("分类")}
      className="lib-cat-select"
      value={v}
      onChange={(x) => {
        setV(x);
        setCategory([a.id], x ? Number(x) : null);
      }}
      options={[...cats.map((c) => ({ value: String(c.id), label: c.name })), { value: "", label: t("未分类") }]}
    />
  );
}

/** 转换、剪辑出来的新文件：找到原来那一条（列表里没有时问一次后端） */
function useParent(id: number | null): Asset | null {
  const [p, setP] = useState<Asset | null>(() => (id != null ? (knownAsset(id) ?? null) : null));
  useEffect(() => {
    if (id == null) return setP(null);
    const k = knownAsset(id);
    if (k) return setP(k);
    let live = true;
    fetchAsset(id).then((x) => live && setP(x));
    return () => {
      live = false;
    };
  }, [id]);
  return p;
}

/* ---------------- 标签 ---------------- */

/** 标签：每个是一个小胶囊，右边的 × 去掉；「+ 标签」点开变成输入框，回车加上，Esc 不加了 */
function Tags({ a }: { a: Asset }) {
  const [tags, setTags] = useState(a.tags);
  const [adding, setAdding] = useState(false);
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const plus = useRef<HTMLButtonElement>(null);
  /** 回车或 Esc 已经收起了：随后的 blur 不再算一次 */
  const closed = useRef(false);
  const sig = a.tags.join("\n");
  useEffect(() => setTags(a.tags), [a.id, sig]); // eslint-disable-line react-hooks/exhaustive-deps

  const done = (keep: boolean) => {
    if (closed.current) return;
    closed.current = true;
    const name = text.trim();
    setAdding(false);
    setText("");
    if (keep && name && !tags.includes(name)) {
      setTags((L) => [...L, name]);
      addTag({ ...a, tags }, name).then((r) => r && setTags(r));
    }
    requestAnimationFrame(() => plus.current?.focus({ preventScroll: true }));
  };

  return (
    <div className="cp-tags lib-tags">
      {tags.map((tag) => (
        <Badge
          key={tag}
          size="md"
          className="lib-tag"
          data-ai={a.ai_tags?.includes(tag) || undefined}
          title={a.ai_tags?.includes(tag) ? t("AI 加的标签") : undefined}
          icon={a.ai_tags?.includes(tag) ? <Icon icon={SparklesIcon} size={11} /> : undefined}
        >
          {tag}
          <button
            className="x"
            aria-label={t("去掉标签「{tag}」", { tag })}
            onClick={() => {
              setTags((L) => L.filter((x) => x !== tag));
              removeTag(a, tag).then((r) => r && setTags(r));
            }}
          >
            <Icon icon={Cancel01Icon} size={10} stroke={2.2} />
          </button>
        </Badge>
      ))}
      {adding ? (
        <TextField
          ref={input}
          size="sm"
          autoFocus
          aria-label={t("新标签")}
          placeholder={t("标签名，回车加上")}
          className="lib-tagin"
          value={text}
          maxLength={24}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              done(true);
            } else if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              done(false);
            }
          }}
          onBlur={() => done(true)}
        />
      ) : (
        <Button
          ref={plus}
          variant="ghost"
          size="sm"
          className="lib-tagadd"
          icon={<Icon icon={PlusSignIcon} size={13} />}
          onClick={() => {
            closed.current = false;
            setAdding(true);
          }}
        >
          {t("标签§详情里加标签的按钮")}
        </Button>
      )}
    </div>
  );
}
