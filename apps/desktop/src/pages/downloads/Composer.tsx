// 粘贴链接的输入框。一个任务都没有时在页面中间，有任务时浮在列表底部（毛玻璃），是同一个组件。
// 认链接、选保存格式、输入 @ 选预设、只下一段（issue #4）都在这里；加任务交给页面（onSubmit）。
// 菜单都是 affectUI 的 DropdownMenu：在代码里打开时焦点会进到第一项，选完回到触发按钮，所以 @ 预设不用另写弹层。
import {
  AlertCircleIcon,
  ArrowDown01Icon,
  CheckmarkCircle02Icon,
  ArrowUp02Icon,
  Cancel01Icon,
  ClipboardIcon,
  FileVideoIcon,
  Globe02Icon,
  MegaphoneOffIcon,
  PlayListIcon,
  PlusSignIcon,
  ScissorIcon,
  Settings02Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
} from "@hugeicons/core-free-icons";
import { useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu, type DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { IconButton } from "@/components/ui/icon-button";
import { Popover } from "@/components/ui/popover";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { TextField } from "@/components/ui/text-field";
import { joinList, t } from "@/i18n";
import { invoke } from "@/lib/bridge";
import { detect, linkTime, pickLinks, type Detected } from "@/lib/detect";
import { useDelayed } from "@/lib/hooks";
import { notify } from "@/lib/notify";
import { shortcut } from "@/lib/os";
import { go } from "@/lib/route";
import { getState, useApp } from "@/lib/store";
import { stepLabel } from "@/pages/agent/model";
import { Icon, IconSwap, SiteIcon } from "@/parts";
import { openDialog } from "@/shell/actions";
import type { Section } from "@/lib/types";
import { StreamPopover, type Picked } from "./Streams";
import { fmtLabel, MAIN_FMTS, MORE_FMTS, parseTime, sectionLabel, timeText, type FmtChoice } from "./model";

/** 输入框末尾的「@」「@抖」：要选预设 */
export const AT = /(^|\s)@\S*$/;

export type ComposerProps = {
  value: string;
  onChange: (v: string) => void;
  fmt: FmtChoice;
  onFmt: (f: FmtChoice) => void;
  /** 「选清晰度和格式」里点的那一路（只对 pick.url 那条链接管用） */
  pick: Picked | null;
  onPick: (p: Picked) => void;
  preset: string;
  onPreset: (name: string) => void;
  /** 只下一段：null 是整个下载 */
  section: Section | null;
  onSection: (s: Section | null) => void;
  /** 去掉赞助片段：null 是照设置里的（只有 YouTube 链接有这一项） */
  sponsors: boolean | null;
  onSponsors: (on: boolean) => void;
  busy: boolean;
  onSubmit: () => void;
  onPaste: () => void;
  /** 往输入框里粘贴了一段文字：里面有链接时由页面换成链接（分享文案、几条链接），返回 true 表示换过了 */
  onPasteText?: (text: string) => boolean;
  /** 输入框里的链接是从分享的文字里取出来的（换掉以后提示一句，免得用户奇怪字怎么变了） */
  fromShare?: boolean;
  /** 这个链接素材库里已经有了（页面查的，只查库、不联网） */
  known?: { id: number; title: string } | null;
  onOpenKnown?: (id: number) => void;
  inputRef: RefObject<HTMLInputElement | null>;
  autoFocus?: boolean;
};

export function Composer({ value, onChange, fmt, onFmt, pick, onPick, preset, onPreset, section, onSection, sponsors, onSponsors, busy, onSubmit, onPaste, onPasteText, fromShare, known, onOpenKnown, inputRef, autoFocus }: ComposerProps) {
  const presets = useApp((s) => s.presets);
  const skipDefault = useApp((s) => !!s.settings?.skipSponsors);
  const [atOpen, setAtOpen] = useState(false);
  const [secOpen, setSecOpen] = useState(false);
  // 从链接里的时间点打开「只下一段」时预先填好的那一段（开始 = 时间点，结束 = 往后 60 秒）
  const [secInit, setSecInit] = useState<Section | null>(null);
  const [listOpen, setListOpen] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);
  const latest = useRef(value);
  latest.current = value;

  const clean = value.replace(AT, "").trim();
  // 几条链接（一次粘了好几条、分享文字里有几条）：回车全部加进下载；只下一段只给一条链接用
  const links = useMemo(() => (clean ? pickLinks(clean) : []), [clean]);
  const multi = links.length > 1 ? links : null;
  // 一条：认取出来的那条（拖进来的分享文字、粘贴后又打了字的，和提交时用的是同一条）
  const det = clean ? detect(links[0] ?? clean) : null;
  const okMulti = multi ? multi.filter((l) => { const d = detect(l); return d && !d.unsupported; }).length : 0;
  const time = det && !multi && !section ? linkTime(det.url) : null;
  // 只下一段时时间是自己选的，不再去掉里面的赞助片段
  const youtube = multi ? multi.some((l) => detect(l)?.site === "youtube") : det?.site === "youtube";
  const skip = sponsors ?? skipDefault;
  const canSend = (multi ? okMulti > 0 : !!det && !det.unsupported) && !busy;
  // 有几档可选的：一条网页链接（直链就一个文件，M3U8 读到以后再选，视频号只有一档）
  const canList = !!det && !multi && det.kind === "page" && !det.unsupported && !det.channels;
  const picked = canList && pick?.url === det.url ? pick : null;
  // 换成没得选的链接：列表收起来，不然再换回来时它会自己弹开
  useEffect(() => {
    if (!canList) setListOpen(false);
  }, [canList]);
  const openSection = (init: Section | null) => {
    setSecInit(init);
    setSecOpen(true);
  };
  const slow = useDelayed(busy, 300);
  const focusInput = () => requestAnimationFrame(() => inputRef.current?.focus());

  const change = (v: string) => {
    // 刚打出「@」时打开预设菜单；网址里的 @（tiktok.com/@某人）前面不是空格，不算
    if (presets.length && AT.test(v) && !AT.test(latest.current)) setAtOpen(true);
    onChange(v);
  };
  const dropAt = () => {
    if (AT.test(latest.current)) onChange(latest.current.replace(AT, "").trimEnd());
  };
  const pickPreset = (name: string) => {
    onPreset(name);
    dropAt();
    focusInput();
    checkPreset(name);
  };

  // 预设的名字是用户自己起的（或者生成时就按当时的语言写好），原样显示
  const presetItems: DropdownMenuItem[] = [
    ...presets.map((p) => ({ label: p.name, description: t("{n}步", { n: p.steps.length }), icon: SparklesIcon, checked: preset === p.name, onSelect: () => pickPreset(p.name) })),
    ...(preset ? [{ label: t("不用预设"), icon: Cancel01Icon, divider: true, onSelect: () => onPreset("") }] : []),
    { label: t("管理预设…"), icon: Settings02Icon, divider: !preset, onSelect: () => go("agent", { tab: "presets" }) },
  ];

  return (
    <div className="cp-composer" ref={boxRef}>
      <input
        ref={inputRef}
        value={value}
        onChange={(e) => change(e.target.value)}
        onPaste={(e) => {
          // 粘的是一段带空白的文字（分享文案、几条链接）：交给页面换成链接；只是一条链接就照常粘
          const text = e.clipboardData.getData("text");
          if (/\s/.test(text.trim()) && onPasteText?.(text)) e.preventDefault();
        }}
        onKeyDown={(e) => {
          // 中文输入法选字时的回车不算
          if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          if (canSend) onSubmit();
        }}
        placeholder={t("粘贴视频、音乐或图片的链接")}
        aria-label={t("链接")}
        spellCheck={false}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        autoFocus={autoFocus}
      />
      <div className="cp-composer-bar">
        <DropdownMenu
          side="top"
          aria-label={t("更多选项")}
          items={[
            { label: t("粘贴剪贴板里的链接"), icon: ClipboardIcon, shortcut: shortcut("V"), onSelect: onPaste },
            ...(presets.length ? [{ label: t("用预设…"), icon: SparklesIcon, onSelect: () => setTimeout(() => setAtOpen(true), 0) }] : []),
            // 菜单关掉时焦点回到「+」，等它回去了再打开（同上面的「用预设…」）
            { label: section ? t("改要下的那一段…") : t("只下一段…"), icon: ScissorIcon, disabled: !!multi, onSelect: () => setTimeout(() => openSection(null), 0) },
            ...(youtube ? [{ label: t("去掉赞助片段"), icon: MegaphoneOffIcon, type: "checkbox" as const, checked: skip && !section, disabled: !!section, onSelect: () => onSponsors(!skip) }] : []),
            { label: t("下载设置"), icon: Settings02Icon, divider: true, onSelect: () => openDialog("settings") },
          ]}
          trigger={({ triggerProps }) => <IconButton icon={PlusSignIcon} label={t("更多选项")} size="sm" title="" {...triggerProps} />}
        />
        <Hint
          det={det}
          empty={!clean}
          slow={slow}
          hasPresets={presets.length > 0}
          multi={multi ? { n: multi.length, ok: okMulti } : null}
          known={!multi ? known ?? null : null}
          time={time}
          fromShare={!!fromShare && !multi}
          onTime={() => time != null && openSection({ start: time, end: time + 60, precise: false })}
          onOpenKnown={(id) => onOpenKnown?.(id)}
        />
        <div className="end">
          {section && !multi && (
            <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={ScissorIcon} size={14} />} aria-haspopup="dialog" aria-expanded={secOpen} onClick={() => setSecOpen((o) => !o)}>
              {t("只下 {range}", { range: sectionLabel(section) })}
            </Button>
          )}
          {presets.length > 0 && (
            <DropdownMenu
              align="end"
              side="top"
              title={t("用预设")}
              open={atOpen}
              onOpenChange={(o) => {
                setAtOpen(o);
                if (!o) {
                  dropAt();
                  focusInput();
                }
              }}
              items={presetItems}
              trigger={({ triggerProps }) =>
                preset ? (
                  <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={SparklesIcon} size={14} />} {...triggerProps}>
                    {preset}
                  </Button>
                ) : (
                  <Button variant="ghost" size="sm" {...triggerProps}>
                    {t("@ 预设")}
                  </Button>
                )
              }
            />
          )}
          {det?.kind === "hls" ? (
            <Button variant="ghost" size="sm" disabled title={t("M3U8 读到以后再选清晰度，最后存成 MP4")}>
              {t("读到后选清晰度")}
            </Button>
          ) : (
            <DropdownMenu
              align="end"
              side="top"
              title={t("保存成")}
              items={[
                ...MAIN_FMTS.map((k) => ({ label: fmtLabel(k), description: k === "best" ? t("推荐，哪里都能播") : undefined, checked: !picked && fmt === k, onSelect: () => onFmt(k) })),
                // 菜单关掉、焦点回到按钮以后再打开（同「只下一段…」）
                { label: t("选清晰度和格式…"), description: canList ? t("列出每一档的大小和码率") : t("先粘贴一个视频链接"), icon: SlidersHorizontalIcon, divider: true, disabled: !canList, checked: picked ? true : undefined, onSelect: () => setTimeout(() => setListOpen(true), 0) },
                { label: t("其他格式"), submenu: MORE_FMTS.map((k) => ({ label: fmtLabel(k), checked: !picked && fmt === k, onSelect: () => onFmt(k) })) },
              ]}
              trigger={({ triggerProps }) => (
                <Button variant="ghost" size="sm" iconRight={<Icon icon={ArrowDown01Icon} size={14} />} {...triggerProps}>
                  {picked ? picked.label : fmtLabel(fmt)}
                </Button>
              )}
            />
          )}
          <button className="cp-send" aria-label={slow ? t("正在识别链接") : t("开始下载")} aria-busy={busy || undefined} disabled={!canSend} onClick={onSubmit}>
            <IconSwap k={slow ? "busy" : "go"}>{slow ? <Spinner size={14} /> : <Icon icon={ArrowUp02Icon} size={16} stroke={2} />}</IconSwap>
          </button>
        </div>
      </div>
      {canList && (
        <StreamPopover
          open={listOpen}
          anchor={boxRef}
          url={det.url}
          picked={picked}
          onClose={() => {
            setListOpen(false);
            focusInput();
          }}
          onPick={onPick}
          onAudio={() => onFmt("mp3")}
        />
      )}
      <SectionPopover
        open={secOpen}
        anchor={boxRef}
        value={section ?? secInit}
        isNew={!section}
        onClose={() => {
          setSecOpen(false);
          focusInput();
        }}
        onDone={onSection}
      />
    </div>
  );
}

/** 只下一段：填开始、结束时间（结束不填就下到最后），可以开精确剪切。从输入框的「+」菜单或「只下 …」那颗按钮打开。
 *  弹层用 affectUI 的 Popover（自带进场、从触发的那一边长出来，见 docs/MOTION.md 第 3 节 f），回车就是「好」 */
function SectionPopover({ open, anchor, value, isNew, onClose, onDone }: { open: boolean; anchor: RefObject<HTMLDivElement | null>; value: Section | null; isNew?: boolean; onClose: () => void; onDone: (s: Section | null) => void }) {
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [precise, setPrecise] = useState(false);
  const [tried, setTried] = useState(false);
  const [wasOpen, setWasOpen] = useState(open);
  // 每次打开都从现在选的那一段开始
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) {
      setStart(value && value.start > 0 ? timeText(value.start) : "");
      setEnd(value?.end != null ? timeText(value.end) : "");
      setPrecise(!!value?.precise);
      setTried(false);
    }
  }
  const s = start.trim() ? parseTime(start) : 0;
  const e = end.trim() ? parseTime(end) : null;
  const badStart = s == null;
  const badEnd = !!end.trim() && e == null;
  const order = s != null && e != null && e <= s;
  const whole = !badStart && !badEnd && s === 0 && e == null;
  const startErr = badStart ? t("写成 1:23 或秒数") : undefined;
  const endErr = badEnd ? t("写成 4:56 或秒数") : order ? t("要晚于开始时间") : undefined;

  const done = () => {
    setTried(true);
    if (startErr || endErr || s == null) return;
    // 两个都空着（或者从 0 下到结尾）就是整个下载
    onDone(whole ? null : { start: s, end: e, precise });
    onClose();
  };
  return (
    <Popover open={open} onClose={onClose} anchor={anchor} side="top" align="start" offset={8} width={300} title={t("只下一段")} description={t("网页视频只下这一段；直链和 M3U8 先整个下完，再截出这一段")} className="cp cp-secpop">
      <form
        onSubmit={(ev) => {
          ev.preventDefault();
          done();
        }}
      >
        <div className="cp-secpop-times">
          <TextField size="sm" label={t("开始§时间段")} placeholder="0:00" value={start} onChange={(ev) => setStart(ev.target.value)} error={tried ? startErr : undefined} inputMode="decimal" spellCheck={false} autoComplete="off" />
          <TextField size="sm" label={t("结束§时间段")} placeholder={t("结尾")} value={end} onChange={(ev) => setEnd(ev.target.value)} error={tried ? endErr : undefined} inputMode="decimal" spellCheck={false} autoComplete="off" />
        </div>
        <Switch size="sm" label={t("精确剪切")} description={t("精确到帧，要重新编码，慢一些；不开时按关键帧切，开头可能早一点")} checked={precise} onChange={(ev) => setPrecise(ev.target.checked)} />
        <div className="cp-secpop-foot">
          {value && !isNew && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                onDone(null);
                onClose();
              }}
            >
              {t("改回整个下载")}
            </Button>
          )}
          <Button type="submit" size="sm" className="cp-pill">
            {t("完成")}
          </Button>
        </div>
      </form>
    </Popover>
  );
}

/** 输入框下面那一小行：认出来是什么、会怎么下；不像链接时提醒一下。它跟着打字变，按课程的规矩不做动画，直接换 */
type HintProps = {
  det: Detected | null;
  empty: boolean;
  slow: boolean;
  hasPresets: boolean;
  multi: { n: number; ok: number } | null;
  known: { id: number; title: string } | null;
  time: number | null;
  fromShare: boolean;
  onTime: () => void;
  onOpenKnown: (id: number) => void;
};
function Hint({ det, empty, slow, hasPresets, multi, known, time, fromShare, onTime, onOpenKnown }: HintProps) {
  let k: string;
  let tone: "warn" | "ok" | undefined;
  let body: ReactNode;
  if (slow) {
    k = "busy";
    body = (
      <>
        <Spinner size={13} />
        <span>{t("正在识别链接…")}</span>
      </>
    );
  } else if (empty) {
    k = "idle";
    // 两句分开写：窄的时候后一句整句不显示（theme.css 的 .cp-hint[data-k="idle"]），不留半句带省略号的；旁边的「@ 预设」按钮说的是同一件事
    body = hasPresets ? (
      <>
        <span>{t("回车开始§输入框下面的提示，后面可能跟着「· 输入 @ 选预设」")}</span>
        <span className="more">
          {" · "}
          {t("输入 @ 选预设§输入框下面的提示，接在「回车开始 ·」后面；放不下时整句不显示")}
        </span>
      </>
    ) : (
      <span>{t("回车开始下载")}</span>
    );
  } else if (multi) {
    // 几条链接：回车全部加进下载（认不出、暂不支持的跳过，说一句）
    k = "multi";
    body = (
      <>
        <Icon icon={PlayListIcon} size={14} />
        <b>{t("{n}个链接", { n: multi.n })}</b>
        <span className="note">{multi.ok < multi.n ? t("回车开始下载其中{n}个，其余的认不出", { n: multi.ok }) : t("回车全部开始下载")}</span>
      </>
    );
  } else if (det && known) {
    // 下过了：说一声，给一个「打开」；照样可以回车再下一次（和插件按钮的「下载过了」一样）
    k = "known";
    tone = "ok";
    body = (
      <>
        <Icon icon={CheckmarkCircle02Icon} size={14} />
        <b>{t("素材库里已有")}</b>
        <span className="note">{known.title}</span>
        <button className="cp-link" onClick={() => onOpenKnown(known.id)}>
          {t("打开")}
        </button>
      </>
    );
  } else if (!det) {
    k = "bad";
    tone = "warn";
    body = (
      <>
        <Icon icon={AlertCircleIcon} size={14} />
        <span className="note">{t("链接好像不完整，检查一下有没有复制全")}</span>
      </>
    );
  } else {
    k = det.label;
    tone = det.unsupported ? "warn" : undefined;
    body = (
      <>
        {det.unsupported ? (
          <Icon icon={AlertCircleIcon} size={14} />
        ) : det.site ? (
          <SiteIcon site={det.site} size={14} />
        ) : (
          <Icon icon={det.kind === "hls" ? PlayListIcon : det.kind === "file" ? FileVideoIcon : Globe02Icon} size={14} />
        )}
        <b>{det.label}</b>
        {time != null ? (
          <>
            <span className="note">{t("链接从{time}开始", { time: timeText(time) })}</span>
            <button className="cp-link" onClick={onTime}>
              {t("只下这一段")}
            </button>
          </>
        ) : (
          <span className="note">{fromShare && !det.unsupported ? t("从分享的文字里取出了链接") : det.note}</span>
        )}
      </>
    );
  }
  return (
    <div className="cp-hint" data-k={k}>
      <span className="cp-hint-row" data-tone={tone}>
        {body}
      </span>
    </div>
  );
}

/** 预设里有后端认不出的步骤时，选的时候就说清楚，不要等下载完才悄悄跳过（旧界面的 preset_check） */
function checkPreset(name: string) {
  const p = getState().presets.find((x) => x.name === name);
  if (!p) return;
  invoke<boolean[]>("preset_check", { preset: p })
    .then((ok) => {
      const bad = p.steps.filter((_, k) => !ok[k]);
      // 步骤存的是中文原文，显示时按当前语言（stepLabel）
      if (bad.length) notify(t("预设里有{n}步做不了", { n: bad.length }), t("{steps}，会跳过这几步，可以在「AI 助手 › 预设」里改", { steps: joinList(bad.map(stepLabel)) }));
    })
    .catch(() => undefined);
}
