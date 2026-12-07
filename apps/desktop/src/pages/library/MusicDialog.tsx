// M4 「加入 Apple Music」弹窗（work/apple-music/PLAN.md 1.1）。只在 Mac 版桌面端出现（入口的判断在 music.ts 的 canMusic）。
// 蓝本：项目里的「用 AI 整理」（Organize.tsx：多步、Swap 换步骤、内容高度跟着变）和拼接弹窗的页脚（Batch.tsx ConcatDialog）；
// 确认那一步的版式照 affectUI 免费 Dialog 的示例「Edit agent」（标题、一行一个字段、页脚「取消 + 一个主按钮」），
// 「左边一张图、右边一行一个字段」照 affectUI Settings / Profile（付费，只看了版式，代码没拿）。
// 四步：认歌中 → 确认 → 加入中 → 加好了。已经加过的，第一步换成「这首已经加进「音乐」了」+「改了再加」（S2 实测：「音乐」认得出内容一样的文件，
// 原样再加只会回原来那首，所以不给「再加一份」；改了歌名、歌词，文件就不一样了，会作为新的一首加进去）。出错时停在弹窗里说原因，「再试一次」。
// 加入中：第一次加入时系统会弹窗问能不能控制「音乐」，等用户点的时候「加进「音乐」」那一步右边写「等你在系统窗口里允许」（任务的 wait = "perm"，M2 在核心库加）。
// 不点名按钮：系统窗口上的按钮现在是「不允许 / 允许」（macOS 27 实测），旧系统上是「好」。
// 后端：music_prepare（认歌、找歌词，核心库存一天）、task_music_add、music_reveal（按素材编号）、music_permission、music_open_privacy、pick_image_file，
// 组件的安装 music_pack_install（M3）。字段在 lib/types.ts 的 M4 那一段，和核心库 music/mod.rs 的 serde 一样。
// 动效（docs/MOTION.md 配方 r）：弹窗进出用 affectUI 自带的（g）；步骤之间 Swap（弹簧 0.3s、不回弹）+ 内容高度 270ms --ease-height
// （课 03/05 多步骤组件：量里面那一层、外面那层动过去；高度只在换步骤时动，步骤里展开收起由 Collapse 自己动，两层不叠）；
// 「更多信息」「看看」「改文字」「粘贴歌词」、要装语音识别那一行、「剪掉前后」那一行用 Collapse（e，270 / 200ms）；步骤线描线画勾（e3，只画看着完成的那几步）；
// 进度条匀速（c5）；「认这首歌」那一行扫光（m）。减少动效时只淡入淡出、高度直接到位（这些部件自己处理）。
import { AlertCircleIcon, ArrowDown01Icon, CheckmarkCircle02Icon, Image01Icon, InformationCircleIcon, PencilEdit02Icon } from "@hugeicons/core-free-icons";
import { animate, useReducedMotion } from "motion/react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Popover } from "@/components/ui/popover";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Select, type SelectOption } from "@/components/ui/select";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { Switch } from "@/components/ui/switch";
import { TextArea } from "@/components/ui/text-area";
import { TextField } from "@/components/ui/text-field";
import { ToggleGroup } from "@/components/ui/toggle-group";
import { N_, t } from "@/i18n";
import { errText, fileSrc, invoke, reveal } from "@/lib/bridge";
import { dayLabel, etaText } from "@/lib/format";
import { notify } from "@/lib/notify";
import { REVEAL } from "@/lib/os";
import { getState, loadDeps, setSettings, useApp } from "@/lib/store";
import type { MusicAddOpts, MusicCover, MusicDone, MusicForm, MusicLyricsUse, MusicMeta, MusicPerm, MusicPrep } from "@/lib/types";
import { installWhisper, modelInfo, useWhisper } from "@/lib/whisper";
import { Collapse, Icon, ProgressBar, StepTimeline, Swap } from "@/parts";
import { addToMusic, cancelOp, getOp, revealInMusic, useOp } from "./act";
import type { Asset } from "./model";
import { alignSize, closeMusic, hostMusic, lyricsLine, lyricsResult, musicOpenFor, subsOption, timingName, trimText, useAlignPack, useMusicTarget } from "./music";
import "./music.css";

type Step = "identify" | "confirm" | "adding" | "done" | "added" | "error";
/** 歌词那一行选的：用找到的时间 / 在本机对 / 只放文字 / 不要 / 粘贴 / 用视频自带的字幕（subs:语言） */
type Choice = "timed" | "align" | "text" | "none" | "paste" | `subs:${string}`;

/** 弹窗关掉时还要把内容留着放完退场：记住最后一次的素材 */
function useLast<T>(v: T | null | undefined): T | null {
  const r = useRef<T | null>(null);
  if (v) r.current = v;
  return r.current;
}

/** 素材库页上挂一次；打开给谁由 music.ts 的 openMusic 定 */
export function MusicDialog() {
  const tg = useMusicTarget();
  const a = useLast(tg?.a);
  // 素材库页被换走时弹窗跟着卸掉：把「开给谁」清掉（music.ts 的 hostMusic）
  useEffect(() => hostMusic(), []);
  if (!a) return null;
  return <Flow a={a} open={!!tg} n={tg?.n ?? 0} />;
}

function Flow({ a, open, n }: { a: Asset; open: boolean; n: number }) {
  const settings = useApp((s) => s.settings);
  const whisper = useWhisper();
  const [step, setStep] = useState<Step>("identify");
  const [prep, setPrep] = useState<MusicPrep | null>(null);
  const [meta, setMeta] = useState<MusicMeta | null>(null);
  /** 能选的封面：music_prepare 给的，加上「从文件选…」选的 */
  const [covers, setCovers] = useState<MusicCover[]>([]);
  const [cover, setCover] = useState(0);
  const [form, setForm] = useState<MusicForm>("audio");
  /** 只要音频时剪掉前后多出来的部分（默认剪，用户 12-07 定的） */
  const [trim, setTrim] = useState(true);
  const [choice, setChoice] = useState<Choice>("timed");
  /** 改过或粘贴的歌词文字（null = 用找到的） */
  const [text, setText] = useState<string | null>(null);
  const [peek, setPeek] = useState(false);
  const [editing, setEditing] = useState(false);
  const [more, setMore] = useState(false);
  const [perm, setPerm] = useState<MusicPerm>("ask");
  const [done, setDone] = useState<MusicDone | null>(null);
  const [err, setErr] = useState("");
  const [names, setNames] = useState<string[]>([]);
  /** 这个弹窗发起、还没回来的加入是哪几条素材。按素材记：一首点了「在后台继续」还在加的时候给别的素材打开弹窗，只挡正在加的那一条 */
  const [busy, setBusy] = useState<ReadonlySet<number>>(() => new Set());
  const mine = busy.has(a.id);
  const op = useOp(a.id, "music");
  const tasks = useApp((s) => s.tasks);
  /** 这条素材现在有加入任务在跑（这里发起的，或者别处发起的） */
  const running = op?.st === "run";
  /** 「加入中」那一步看着的任务编号。别处发起的任务一结束 useOp 就不再回它（它只认还在跑的），结果要拿着编号自己去 tasks 里读 */
  const [watch, setWatch] = useState<number | null>(null);
  const liveId = running ? op.task : undefined;
  useEffect(() => {
    if (step === "adding" && liveId != null) setWatch(liveId);
  }, [step, liveId]);
  const taskId = liveId ?? (step === "adding" ? watch : null);
  const task = taskId != null ? tasks[taskId] : undefined;
  /** 这次打开的第几次「准备」：关掉、重开、再试一次以后，前一次晚回来的结果不要 */
  const seq = useRef(0);
  /** music_prepare 还在路上 */
  const preparing = useRef(false);
  /** 能选的封面现在是哪几张（「从文件选…」回来时用：那时候的 covers 可能已经不是点的那一刻的） */
  const coversNow = useRef(covers);
  coversNow.current = covers;
  /** 改文字以前歌词那一行选的是什么：文字改回原样时换回去 */
  const before = useRef<Choice | null>(null);

  // 认歌、找歌词（music_prepare，一般 3–10 秒；结果后端按素材存一天，再开很快）
  const load = () => {
    const me = ++seq.current;
    preparing.current = true;
    setStep("identify");
    setPrep(null);
    // 上一首的歌名、封面不留着：换了一条素材、认歌那一步就出错时，错误页上画的要是这条素材自己（Source0）
    setMeta(null);
    setCovers([]);
    setCover(0);
    setDone(null);
    setErr("");
    setWatch(null);
    // 语音识别装没装（素材库页平时不查）和认歌一起问；默认选哪种歌词要看它，等两样都回来再定。查外部工具失败不挡认歌
    Promise.all([invoke<MusicPrep>("music_prepare", { id: a.id }), loadDeps().catch(() => undefined)])
      .then(([p]) => {
        if (me !== seq.current) return;
        preparing.current = false;
        setPrep(p);
        setMeta({ ...p.meta });
        setCovers(p.covers);
        setCover(0);
        setPerm(p.perm);
        setForm(p.hasVideo ? (settings?.musicForm ?? "audio") : "audio");
        setTrim(true);
        setChoice(firstChoice(p, whisperReady()));
        setText(null);
        before.current = null;
        setPeek(false);
        setEditing(false);
        setMore(false);
        // 这一条正在加（点过「在后台继续」又打开、AI 助手或插件发起的）：直接看步骤。等准备好了再看一次，打开以后才开始的任务也算
        const now = runningTask(a.id);
        if (now) {
          setNames([t("准备音频"), ...(now.steps > 3 ? [t("对歌词时间")] : []), t("写入歌曲信息"), t("加进「音乐」")]);
          // 任务编号当场记下：它要是紧接着就结束了，等下一次渲染再从 useOp 里认就认不到了
          setWatch(now.task);
          setStep("adding");
        } else setStep(p.added ? "added" : "confirm");
      })
      .catch((e) => {
        if (me !== seq.current) return;
        preparing.current = false;
        setErr(errText(e));
        setStep("error");
      });
  };

  // 每次打开从头来
  useEffect(() => {
    if (!open) {
      seq.current++;
      preparing.current = false;
      return;
    }
    load();
  }, [n]); // eslint-disable-line react-hooks/exhaustive-deps

  // 去系统设置里改了权限再回来：窗口回到前面时再问一次（不弹系统的询问）
  useEffect(() => {
    if (!open || step !== "confirm") return;
    const f = () =>
      invoke<MusicPerm>("music_permission")
        .then(setPerm)
        .catch(() => undefined);
    addEventListener("focus", f);
    return () => removeEventListener("focus", f);
  }, [open, step]);

  // 不是这个弹窗这一次发起的任务（打开时已经在跑：别处发起的，或者素材库页换走以前这里发起的）结束了：弹窗跟着换到结果。
  // 成了、没成从任务最后的状态里读（拿着记下的编号：任务一结束 useOp 就不再回它）；
  // 被取消了、结果读不到（没记到编号、事件连接重连时对账去掉了）就重新准备一遍，加没加进去 music_prepare 会说，不停在「加入中」
  const watched = watch != null ? tasks[watch] : undefined;
  useEffect(() => {
    if (!open || step !== "adding" || mine || running) return;
    if (watched?.st === "ok" && watched.result) {
      setDone(watched.result as MusicDone);
      setStep("done");
    } else if (watched?.st === "err") {
      setErr(watched.err ?? "");
      setStep("error");
    } else load();
  }, [open, step, mine, running, watched?.st]); // eslint-disable-line react-hooks/exhaustive-deps

  const L = prep?.lyrics;
  const edited = text != null && choice !== "paste" && !!L && text !== L.text;
  const ready = whisper.state === "ready";
  /** 选了在本机对，语音识别又还没装好：「加入」先不能点（PLAN 1.1：装好以后这一行消失，不用重开弹窗） */
  const needWhisper = choice === "align" && !ready;
  /** 「剪掉前后」那一行：只要音频、核心库算得出要剪的（Shazam 认出来、时间对应画得清楚）才有；音乐视频不剪 */
  const canTrim = !!prep?.trim && form === "audio";

  const use = (): MusicAddOpts["lyrics"] => {
    if (choice.startsWith("subs:")) return { use: "subs", subsLang: choice.slice(5) };
    if (choice === "paste") return text?.trim() ? { use: ready ? "align" : "text", text } : { use: "none" };
    const u = choice as MusicLyricsUse;
    return { use: u, text: edited ? text : null };
  };

  const add = async () => {
    if (!prep || !meta) return;
    const lyr = use();
    const steps = [form === "video" ? t("准备视频") : t("准备音频"), ...(lyr.use === "align" ? [t("对歌词时间")] : []), t("写入歌曲信息"), t("加进「音乐」")];
    setNames(steps);
    setWatch(null);
    setStep("adding");
    setBusy((s) => new Set(s).add(a.id));
    const r = await addToMusic(a, { form, meta, cover: covers[cover]?.src ?? null, lyrics: lyr, trim: canTrim && trim }, steps, () => musicOpenFor(a.id));
    setBusy((s) => {
      const next = new Set(s);
      next.delete(a.id);
      return next;
    });
    if (r === "stopped" || !musicOpenFor(a.id)) return;
    // 这一条加着的时候弹窗关掉又打开过、认歌还没回来：让那一次认歌作废（它晚回来会把这里的结果盖成「确认」那一步，没成的原因就没人说了），
    // 歌名、封面换回点「加入」那一刻的（重开时清掉了；形式、歌词这些要等认歌回来才重填，现在还是那一刻的）
    if (preparing.current) {
      seq.current++;
      preparing.current = false;
      setPrep(prep);
      setMeta(meta);
      setCovers(covers);
      setCover(cover);
    }
    if (r) {
      setDone(r);
      setStep("done");
    } else {
      setErr(getOp(a.id, "music")?.err || t("没有加进去"));
      setStep("error");
    }
  };

  /** 「换一张 › 从文件选…」：选了就加进候选、换成它 */
  const pickFile = () => {
    const me = seq.current;
    invoke<string | null>("pick_image_file")
      .then((p) => {
        // 选的时候弹窗关了、换了一条、重新认了一遍：这张图不是给现在这一首选的，不要
        if (!p || me !== seq.current) return;
        // 候选按现在的算，不按点的那一刻的
        const C = coversNow.current;
        const at = C.findIndex((c) => c.src === p);
        if (at >= 0) return setCover(at);
        setCovers([...C, { kind: "file", src: p }]);
        setCover(C.length);
      })
      .catch((e) => me === seq.current && notify(t("没选上图片"), errText(e)));
  };

  const close = () => closeMusic();
  const stop = () => {
    if (op) cancelOp(a, "music", op);
    closeMusic();
  };

  /** 步骤的名字以后端说的步数为准：选了「在本机对」而后端对不了（组件没装好、M3 以前）时核心库只走 3 步，「对歌词时间」那一步拿掉 */
  const total = task?.step?.[1];
  const shown = total && total < names.length ? names.filter((x) => x !== t("对歌词时间")) : names;

  const coverSrc = fileSrc(covers[cover]?.src);
  const head = meta && <Head cover={coverSrc} meta={meta} />;
  const added = prep?.added;

  const footer =
    step === "identify" ? (
      <Button variant="secondary" className="cp-pill" onClick={close}>
        {t("取消")}
      </Button>
    ) : step === "confirm" ? (
      <>
        <Button variant="secondary" className="cp-pill" onClick={close}>
          {t("取消")}
        </Button>
        <Button className="cp-pill" data-autofocus disabled={!meta?.title.trim() || needWhisper || mine} onClick={add}>
          {t("加入 Apple Music")}
        </Button>
      </>
    ) : step === "adding" ? (
      <>
        {/* 最后一步「加进「音乐」」不能停（PLAN 2.2：已经交给「音乐」了，停下来也收不回） */}
        <Button variant="secondary" className="cp-pill" disabled={!op?.task || op.stopping || (task?.step?.[0] ?? 0) >= shown.length} onClick={stop}>
          {t("停止")}
        </Button>
        <Button className="cp-pill" data-autofocus onClick={close}>
          {t("在后台继续")}
        </Button>
      </>
    ) : step === "done" && done ? (
      done.viaFolder || !done.persistentId ? (
        <>
          {done.path && (
            <Button variant="secondary" className="cp-pill" onClick={() => reveal(done.path!).catch(() => undefined)}>
              {t(REVEAL)}
            </Button>
          )}
          <Button className="cp-pill" data-autofocus onClick={close}>
            {t("好的")}
          </Button>
        </>
      ) : (
        <>
          {done.ttml && (
            <Button variant="secondary" className="cp-pill" onClick={() => reveal(done.ttml!).catch(() => undefined)}>
              {t("在访达中显示歌词文件")}
            </Button>
          )}
          <Button
            className="cp-pill"
            data-autofocus
            onClick={() => {
              revealInMusic(a.id);
              close();
            }}
          >
            {t("在「音乐」中显示")}
          </Button>
        </>
      )
    ) : step === "added" && added ? (
      <>
        <Button variant="secondary" className="cp-pill" onClick={() => setStep("confirm")}>
          {t("改了再加")}
        </Button>
        {added.persistentId ? (
          <Button
            className="cp-pill"
            data-autofocus
            onClick={() => {
              revealInMusic(a.id);
              close();
            }}
          >
            {t("在「音乐」中显示")}
          </Button>
        ) : (
          <Button className="cp-pill" data-autofocus onClick={close}>
            {t("好的")}
          </Button>
        )}
      </>
    ) : (
      <>
        <Button variant="secondary" className="cp-pill" onClick={close}>
          {t("关闭")}
        </Button>
        {/* 准备好了以后出的错（加入那一步）重新加；还没准备好（认歌那一步就出错，比如还没在 Captae 里打开）重新准备 */}
        <Button className="cp-pill" data-autofocus onClick={prep ? add : load}>
          {t("再试一次")}
        </Button>
      </>
    );

  return (
    <Dialog
      className="cp am-dlg"
      open={open}
      onOpenChange={(o) => !o && close()}
      size="md"
      title={t("加入 Apple Music")}
      closeLabel={step === "adding" ? t("关上（加入照常进行）") : t("关闭")}
      closeOnBackdrop={step !== "adding" && step !== "confirm"}
      footer={footer}
    >
      <StepHeight k={step}>
        <Swap k={step}>
          {step === "identify" && <Identify a={a} />}
          {step === "confirm" && prep && meta && L && (
            <div className="am-body">
              <MetaForm a={a} covers={covers} meta={meta} setMeta={setMeta} cover={cover} setCover={setCover} onPickFile={pickFile} more={more} setMore={setMore} />
              <Source by={prep.identifiedBy} />
              <div className="am-opts">
                {prep.hasVideo && (
                  <>
                    <span className="k">{t("形式")}</span>
                    <div className="v">
                      <SegmentedControl
                        size="sm"
                        aria-label={t("形式")}
                        value={form}
                        onChange={(v) => {
                          setForm(v as MusicForm);
                          // 弹窗里改了也改设置里的默认（PLAN 1.2；插件和 AI 助手也用它）
                          setSettings({ musicForm: v as MusicForm });
                        }}
                        options={[
                          { value: "audio", label: t("只要音频") },
                          { value: "video", label: t("音乐视频") },
                        ]}
                      />
                    </div>
                  </>
                )}
                {/* 剪掉前后（用户 12-07 定的，默认开）：挂在「形式」下面，因为只有「只要音频」才剪；选了音乐视频收起来。
                    素材只有声音（没有「形式」那一行）也可能是从 MV 抽出来的，核心库算得出就照样有这一行 */}
                {prep.trim && (
                  <div className="am-trim">
                    <Collapse open={canTrim}>
                      <div className="in">
                        <Switch size="sm" checked={trim} onChange={(e) => setTrim(e.target.checked)} label={trimText(prep.trim)} />
                      </div>
                    </Collapse>
                  </div>
                )}
                <span className="k">{t("歌词")}</span>
                <LyricsRow
                  prep={prep}
                  choice={choice}
                  edited={edited}
                  peek={peek}
                  onPeek={() => setPeek((v) => !v)}
                  onChoice={(c) => {
                    setChoice(c);
                    if (c === "paste" && text == null) setText("");
                  }}
                />
              </div>
              <Collapse open={(peek && !edited) || editing || choice === "paste"}>
                <LyricsBox
                  prep={prep}
                  choice={choice}
                  editing={editing}
                  text={text}
                  ready={ready}
                  onEdit={() => {
                    setEditing(true);
                    setText(L.text);
                  }}
                  onText={(v) => {
                    setText(v);
                    if (choice === "paste") return;
                    const was = text != null && text !== L.text;
                    const now = v !== L.text;
                    if (now && !was) {
                      // 改了文字：原来的时间作废，能在本机对就默认对，对不了只放文字（PLAN 1.1）。改之前选的记着
                      before.current = choice;
                      if (choice === "timed" || choice.startsWith("subs:")) setChoice(ready ? "align" : "text");
                    } else if (!now && was) {
                      // 又改回原样了：找到的时间还能用，歌词那一行选的换回改之前的。
                      // 不换回来的话，这一行已经写回「逐音节时间」，加进去的却是只有文字的歌词
                      setChoice(before.current ?? firstChoice(prep, ready));
                      before.current = null;
                    }
                  }}
                />
              </Collapse>
              <Collapse open={choice === "align"}>
                <AlignSetup />
              </Collapse>
              <Perm perm={perm} />
            </div>
          )}
          {step === "adding" && head && (
            <div className="am-body">
              {head}
              <Adding names={shown} pct={op?.p ?? 0} at={task?.step?.[0] ?? 1} eta={task?.eta} note={task?.note} perm={task?.wait === "perm"} />
            </div>
          )}
          {step === "done" && done && (
            <div className="am-body">
              {head}
              <div className="cp-note am-result" data-tone="ok">
                <Icon icon={CheckmarkCircle02Icon} size={16} />
                <div className="grow">
                  {done.viaFolder ? t("已放进「自动添加到音乐」文件夹") : t("已加进「音乐」的「Captae」播放列表")}
                  <small>{done.viaFolder ? t("「音乐」开着时会自己把它加进资料库，不进「Captae」播放列表") : lyricsResult(done.lyricsTiming, done.ttml)}</small>
                  {done.note && <small>{done.note}</small>}
                </div>
              </div>
            </div>
          )}
          {step === "added" && prep && added && (
            <div className="am-body">
              <Head cover={coverSrc} meta={{ ...prep.meta, title: added.title, artist: added.artist, album: added.album }} />
              <div className="cp-note am-result" data-tone="ok">
                <Icon icon={CheckmarkCircle02Icon} size={16} />
                <div className="grow">
                  {added.persistentId
                    ? t("这首已经加进「音乐」了（{day}）", { day: dayLabel(added.at) })
                    : t("这首已经放进「自动添加到音乐」文件夹了（{day}）", { day: dayLabel(added.at) })}
                  {/* S2、M2 实测：内容一样的文件「音乐」认成同一首，只换封面不会换，也不会多一首 */}
                  <small>{t("改了歌名或歌词再加，会作为新的一首加进去；只换封面，「音乐」会当成同一首")}</small>
                </div>
              </div>
            </div>
          )}
          {step === "error" && (
            <div className="am-body">
              {head ?? <Source0 a={a} />}
              <div className="cp-note" data-tone="err">
                <Icon icon={AlertCircleIcon} size={16} />
                <div className="grow">
                  {prep ? t("没加进 Apple Music") : t("没能开始加入")}
                  <small>{err}</small>
                </div>
              </div>
            </div>
          )}
        </Swap>
      </StepHeight>
    </Dialog>
  );
}

/** 换步骤时内容高度跟着变（课 03/05 多步骤组件：量里面那一层，外面那层从旧高度动到新高度，不写死高度；270ms --ease-height，同「用 AI 整理」）。
 *  只在 k 变了的那一下动：同一步里的展开收起（更多信息、看看、装语音识别那一行）由 Collapse 自己动高度，外面这层平时是 auto、跟着走，
 *  两层高度动画不叠在一起（叠起来外面会落后里面一截、把底下的字裁掉，还多拖 270ms）。动的时候才 overflow: hidden。减少动效时直接到位 */
const EASE_HEIGHT = [0.25, 1, 0.5, 1] as const;
function StepHeight({ k, children }: { k: string; children: ReactNode }) {
  const outer = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  /** 里面那一层上一次量到的高度（换步骤那一刻 DOM 已经是新的了，旧高度只能从这里拿） */
  const last = useRef(0);
  const prev = useRef(k);
  const run = useRef<ReturnType<typeof animate> | null>(null);
  const reduce = useReducedMotion();
  useLayoutEffect(() => {
    const el = inner.current;
    if (!el) return;
    last.current = el.offsetHeight;
    const ro = new ResizeObserver(() => {
      if (!run.current) last.current = el.offsetHeight;
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (prev.current === k) return;
    prev.current = k;
    const o = outer.current;
    const el = inner.current;
    if (!o || !el) return;
    // 上一次还没动完又换了：从现在画着的高度接着走（可打断）
    const from = run.current ? o.offsetHeight : last.current;
    run.current?.stop();
    run.current = null;
    const to = el.offsetHeight;
    last.current = to;
    const settle = () => {
      o.style.height = "";
      o.style.overflow = "";
    };
    if (reduce || !from || Math.abs(from - to) < 1) return settle();
    o.style.overflow = "hidden";
    o.style.height = `${from}px`;
    const a = animate(o, { height: [`${from}px`, `${to}px`] }, { duration: 0.27, ease: EASE_HEIGHT });
    run.current = a;
    a.then(() => {
      if (run.current !== a) return;
      run.current = null;
      last.current = el.offsetHeight;
      settle();
    });
  }, [k, reduce]);
  return (
    <div ref={outer}>
      <div ref={inner}>{children}</div>
    </div>
  );
}

/** 这条素材有没有正在跑的加入任务（这个页面发起的，或者别处发起的）：有就回它一共几步（还不知道时当 4 步）和任务编号（还没认出来时是 null），没有回 null。
 *  在回调里读，不用等下一次渲染 */
function runningTask(id: number): { steps: number; task: number | null } | null {
  const st = getState();
  const own = getOp(id, "music");
  const ext = Object.values(st.tasks)
    .filter((x) => x.st === "run" && x.kind === "music" && x.assetId === id)
    .sort((x, y) => y.id - x.id)[0];
  if (own?.st !== "run" && !ext) return null;
  const t = own?.st === "run" && own.task != null ? st.tasks[own.task] : ext;
  return { steps: t?.step?.[1] ?? 4, task: t?.id ?? (own?.st === "run" ? (own.task ?? null) : null) };
}

/** 语音识别现在能不能用（和 lib/whisper.ts 的 useWhisper 同一个判断，这里在回调里读，不用等下一次渲染） */
function whisperReady(): boolean {
  const st = getState();
  const w = st.deps?.find((d) => d.key === "whisper");
  return !!w?.ok && (w.models ?? []).includes(st.settings?.whisperModel || "small");
}

/** 打开时默认选哪种歌词：有逐字、逐行时间的直接用；只有文字或时间对不上的，语音识别装着就在本机对，没装就只放文字（不默认挡住「加入」）；没找到就不要 */
function firstChoice(p: MusicPrep, ready: boolean): Choice {
  const L = p.lyrics;
  if (L.offsetBad || L.timing === "text") return ready ? "align" : "text";
  if (L.timing === "none") return "none";
  return "timed";
}

/* ---------------- 第 1 步：认歌中 ---------------- */

/** 是哪一条素材（认歌中、认歌那一步就出错时） */
function Source0({ a }: { a: Asset }) {
  return (
    <div className="am-src">
      <span className="th">{a.thumb ? <img src={fileSrc(a.thumb)} alt="" /> : <Icon icon={Image01Icon} size={16} />}</span>
      <div className="grow">
        <b>{a.title}</b>
        <small>{[a.uploader, a.dur].filter(Boolean).join(" · ")}</small>
      </div>
    </div>
  );
}

function Identify({ a }: { a: Asset }) {
  return (
    <div className="am-body am-ident">
      <Source0 a={a} />
      {/* 有字、没有进度数字的等待：字扫光，不放转圈（配方 m） */}
      <ShimmerText className="cp-wait am-wait">{t("正在认这首歌…")}</ShimmerText>
    </div>
  );
}

/* ---------------- 第 2 步：确认 ---------------- */

/** 封面从哪来（显示时 t()） */
const COVER_KIND = { itunes: N_("Apple Music 的封面"), frame: N_("视频画面"), file: N_("你选的图片") };

function MetaForm({
  a,
  covers,
  meta,
  setMeta,
  cover,
  setCover,
  onPickFile,
  more,
  setMore,
}: {
  a: Asset;
  covers: MusicCover[];
  meta: MusicMeta;
  setMeta: (m: MusicMeta) => void;
  cover: number;
  setCover: (i: number) => void;
  onPickFile: () => void;
  more: boolean;
  setMore: (f: (v: boolean) => boolean) => void;
}) {
  const [pick, setPick] = useState(false);
  const set = (k: keyof MusicMeta) => (e: { target: { value: string } }) => setMeta({ ...meta, [k]: e.target.value });
  // 曲序、碟号写成「3 / 10」，一个框（不知道共几张时只写「1」）
  const [pairs, setPairs] = useState({ track: pairText(meta.track), disc: pairText(meta.disc) });
  const pair = (k: "track" | "disc") => (e: { target: { value: string } }) => {
    setPairs((P) => ({ ...P, [k]: e.target.value }));
    setMeta({ ...meta, [k]: parsePair(e.target.value) });
  };
  const src = fileSrc(covers[cover]?.src);
  return (
    <div className="am-meta">
      <div className="am-cover">
        <span className="img">{src ? <img src={src} alt={t("封面")} /> : <Icon icon={Image01Icon} size={20} />}</span>
        <span className="am-pop">
          <Button variant="ghost" size="sm" className="am-change" iconRight={<Icon icon={ArrowDown01Icon} size={13} />} aria-expanded={pick} onClick={() => setPick((v) => !v)}>
            {t("换一张")}
          </Button>
          <Popover open={pick} onClose={() => setPick(false)} side="bottom" align="start" title={t("封面")} className="cp am-covers-pop">
            {covers.length > 0 && (
              <ToggleGroup
                type="single"
                className="am-covers"
                aria-label={t("封面")}
                value={String(cover)}
                onChange={(v) => v != null && setCover(Number(v))}
                items={covers.map((c, i) => ({
                  value: String(i),
                  icon: <img src={fileSrc(c.src)} alt="" />,
                  label: t(COVER_KIND[c.kind] ?? COVER_KIND.file),
                }))}
              />
            )}
            <Button
              variant="ghost"
              size="sm"
              className="am-file"
              onClick={() => {
                setPick(false);
                onPickFile();
              }}
            >
              {t("从文件选…")}
            </Button>
          </Popover>
        </span>
      </div>
      <div className="am-fields">
        <Field label={t("歌名")}>
          <TextField size="sm" aria-label={t("歌名")} value={meta.title} onChange={set("title")} placeholder={a.title} />
        </Field>
        <Field label={t("歌手")}>
          <TextField size="sm" aria-label={t("歌手")} value={meta.artist} onChange={set("artist")} />
        </Field>
        <Field label={t("专辑")}>
          <TextField size="sm" aria-label={t("专辑")} value={meta.album} onChange={set("album")} />
        </Field>
        <Field label={t("年份")}>
          <div className="am-year">
            <TextField size="sm" aria-label={t("年份")} className="am-n4" inputMode="numeric" maxLength={4} value={meta.year} onChange={set("year")} />
            <Button variant="ghost" size="sm" className="am-more" aria-expanded={more} iconRight={<Icon icon={ArrowDown01Icon} size={13} className="chev" />} onClick={() => setMore((v) => !v)}>
              {t("更多信息")}
            </Button>
          </div>
        </Field>
        <div className="am-span">
          <Collapse open={more}>
            {/* 标签在框上面、两列排（照 affectUI Dialog 示例「Edit agent」的字段写法）：这几个名字在德、法文里很长，放左边会把框挤没 */}
            <div className="am-extra">
              <TextField size="sm" label={t("专辑歌手")} value={meta.albumArtist} onChange={set("albumArtist")} />
              <TextField size="sm" label={t("流派")} value={meta.genre} onChange={set("genre")} />
              <TextField size="sm" label={t("曲序")} placeholder="1 / 10" inputMode="numeric" value={pairs.track} onChange={pair("track")} />
              <TextField size="sm" label={t("碟号")} placeholder="1 / 1" inputMode="numeric" value={pairs.disc} onChange={pair("disc")} />
              <TextField size="sm" label={t("作曲")} className="wide" value={meta.composer} onChange={set("composer")} />
            </div>
          </Collapse>
        </div>
      </div>
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="am-field">
      <span className="k">{label}</span>
      {children}
    </label>
  );
}

/** [第几, 共几] ↔「3 / 10」（不知道共几时只写第几） */
const pairText = (p: [number, number] | null) => (!p || !p[0] ? "" : p[1] ? `${p[0]} / ${p[1]}` : String(p[0]));
function parsePair(s: string): [number, number] | null {
  const m = s.match(/(\d+)\s*(?:[/／]\s*(\d+))?/);
  return m ? [Number(m[1]), Number(m[2] ?? 0)] : null;
}

/** 歌名是怎么来的。后两种要用户核对，小图标用提醒色（状态色只上小图标，docs/design/README.md 第 1 节） */
function Source({ by }: { by: MusicPrep["identifiedBy"] }) {
  const warn = by !== "shazam";
  return (
    <div className="cp-note am-from" data-tone={warn ? "warn" : undefined}>
      <Icon icon={warn ? AlertCircleIcon : InformationCircleIcon} size={16} />
      <div className="grow">
        {by === "shazam" ? t("Shazam 认出来的，信息来自 Apple Music 曲库") : by === "title" ? t("按视频标题找到的，请核对一下") : t("没认出来，先用视频标题填上了")}
      </div>
    </div>
  );
}

function LyricsRow({ prep, choice, edited, peek, onPeek, onChoice }: { prep: MusicPrep; choice: Choice; edited: boolean; peek: boolean; onPeek: () => void; onChoice: (c: Choice) => void }) {
  const L = prep.lyrics;
  const subs: SelectOption[] = edited ? [] : (L.subs ?? []).map((s) => ({ value: `subs:${s.lang}`, label: subsOption(s.lang, s.name) }));
  let control: ReactNode;
  // 逐字、逐音节的直接用，右边是「看看」（视频自带的字幕常常是翻译，有了这么细的时间就不在这里给它一项，PLAN 1.1 的表）
  if (!edited && !L.offsetBad && (L.timing === "syllable" || L.timing === "word")) {
    control = (
      <Button variant="ghost" size="sm" className="am-peek-btn" aria-expanded={peek} onClick={onPeek}>
        {peek ? t("收起") : t("看看")}
      </Button>
    );
  } else {
    const opts: SelectOption[] =
      edited || L.offsetBad || L.timing === "text"
        ? [
            { value: "align", label: t("在本机对时间") },
            { value: "text", label: t("只放文字") },
          ]
        : L.timing === "line"
          ? [
              { value: "timed", label: t("只要逐行") },
              { value: "align", label: t("在本机对到每个字") },
            ]
          : L.timing === "none"
            ? [
                { value: "none", label: t("不要歌词") },
                { value: "paste", label: t("粘贴歌词") },
              ]
            : [{ value: "timed", label: timingName(L.timing) }];
    const all = [...opts, ...subs];
    // 下拉列表和触发框一样宽（affectUI Select：至少 180px）：按最长的那一项定触发框的最小宽度，「用视频自带的字幕（日语）」这类不被截
    const sel = (
      <span className="am-lsel-w" style={{ ["--w" as string]: `${Math.min(280, textWidth(all) + 72)}px` }}>
        <Select size="sm" aria-label={t("歌词怎么放")} className="am-lsel" value={choice} onChange={(v) => onChoice(v as Choice)} options={all} />
      </span>
    );
    // 找到了歌词文字（只有文字、逐行、时间对不上）：下拉前面也给「看看」，能看、能改文字（LRCLIB 给错一两句时不用整份不要，12-07 定的）。
    // 没找到歌词、已经改过文字的不给（改过的文本框本来就开着）
    control =
      !edited && L.timing !== "none" && L.lines.length > 0 ? (
        <span className="am-lctl">
          <Button variant="ghost" size="sm" className="am-peek-btn" aria-expanded={peek} onClick={onPeek}>
            {peek ? t("收起") : t("看看")}
          </Button>
          {sel}
        </span>
      ) : (
        sel
      );
  }
  return (
    <div className="v am-lyr">
      <span className="what">{lyricsLine(L, edited)}</span>
      {control}
    </div>
  );
}

/** 几项里最长的那一项有多宽（13px 的界面字体） */
let measurer: CanvasRenderingContext2D | null = null;
function textWidth(opts: SelectOption[]): number {
  measurer ??= document.createElement("canvas").getContext("2d");
  if (!measurer) return 0;
  measurer.font = `13px ${getComputedStyle(document.body).fontFamily}`;
  return Math.max(0, ...opts.map((o) => measurer!.measureText(o.label).width));
}

/** 「看看」展开的前几行（只读）、「改文字」、「粘贴歌词」：同一个位置、同一个文本框 */
function LyricsBox({ prep, choice, editing, text, ready, onEdit, onText }: { prep: MusicPrep; choice: Choice; editing: boolean; text: string | null; ready: boolean; onEdit: () => void; onText: (v: string) => void }) {
  const L = prep.lyrics;
  if (choice === "paste")
    return (
      <div className="am-box">
        <TextArea aria-label={t("歌词")} placeholder={t("把歌词贴在这里，一行一句")} minRows={4} maxRows={8} value={text ?? ""} onChange={(e) => onText(e.target.value)} />
        <p className="am-hint">{ready ? t("贴好的歌词会在本机对上时间") : t("语音识别没装，贴好的歌词只放文字")}</p>
      </div>
    );
  if (editing)
    return (
      <div className="am-box">
        <TextArea aria-label={t("歌词")} minRows={4} maxRows={10} value={text ?? ""} onChange={(e) => onText(e.target.value)} />
        <p className="am-hint">{t("改了文字，原来的时间就不用了，改成在本机对时间（语音识别没装时只放文字）")}</p>
      </div>
    );
  return (
    <div className="am-box">
      <div className="am-lines" aria-label={t("歌词的前几行")}>
        {L.lines.slice(0, 6).map((l, i) => (
          <p key={i}>{l}</p>
        ))}
        {L.lines.length > 6 && <p className="more">…</p>}
      </div>
      <Button variant="ghost" size="sm" className="am-edit" icon={<Icon icon={PencilEdit02Icon} size={14} />} onClick={onEdit}>
        {t("改文字")}
      </Button>
    </div>
  );
}

/** 在本机对时间要的组件（S3 以后只有两个）：语音识别没装 → 安装（进度在原地，装好这一行消失）；
 *  装了语音识别、没装「更准的对时间」→ 一行小字「再装…中文歌会准不少」+「下载」，不挡着「加入」；正在下载时进度在原地 */
function AlignSetup() {
  const { state, model, task } = useWhisper();
  const align = useAlignPack();
  const m = modelInfo(model);
  if (state === "installing")
    return (
      <div className="am-setup">
        <div className="grow">
          <b>{t("正在安装语音识别")}</b>
          <small>{task?.note || t("正在准备…")}</small>
          <div className="cp-tprog">
            <ProgressBar p={(task?.pct ?? 0) / 100} indeterminate={!task || task.pct <= 0} tick={900} label={t("安装语音识别")} />
            <span className="num">{etaText(task?.eta) || `${Math.round(task?.pct ?? 0)}%`}</span>
          </div>
        </div>
      </div>
    );
  if (state !== "ready")
    return (
      <div className="am-setup">
        <div className="grow">
          <b>{t("在本机对时间要先装语音识别（{size}）", { size: m.full })}</b>
          <small>{t("在这台电脑上听一遍，把每句歌词对到它唱的位置，不上传")}</small>
        </div>
        <Button variant="secondary" size="sm" className="cp-pill" onClick={installWhisper}>
          {t("安装")}
        </Button>
      </div>
    );
  if (align.task)
    return (
      <div className="am-more-packs">
        <span className="grow">{align.task.note || t("正在下载「更准的对时间」")}</span>
        {/* 不叫「取消」：页脚的「取消」是关弹窗，同一个弹窗里两个「取消」分不清 */}
        <Button variant="ghost" size="sm" onClick={align.cancel}>
          {t("停止")}
        </Button>
        <div className="cp-tprog">
          <ProgressBar p={align.task.pct / 100} indeterminate={align.task.pct <= 0} tick={900} label={t("下载进度")} />
          <span className="num">{etaText(align.task.eta) || `${Math.round(align.task.pct)}%`}</span>
        </div>
      </div>
    );
  // 装好了、或者后端还不认这个组件（M3 合进来以前）：这一行不出
  if (align.ok || !align.supported) return null;
  return (
    <div className="am-more-packs">
      <span className="grow">{t("再装「更准的对时间」，中文歌会准不少（下载{size}）", { size: alignSize(align.bytes) })}</span>
      <Button variant="ghost" size="sm" onClick={align.install}>
        {t("下载")}
      </Button>
    </div>
  );
}

/** 能不能控制「音乐」。已允许时不显示 */
function Perm({ perm }: { perm: MusicPerm }) {
  if (perm === "yes") return null;
  if (perm === "ask")
    return (
      <div className="cp-note am-perm">
        <Icon icon={InformationCircleIcon} size={16} />
        {/* ask 也可能是「音乐」没开着、查不出来（M2：系统接口查不了，一律回 ask），所以说「可能会问」；真加的时候核心库会查准，没允许就改放进文件夹 */}
        <div className="grow">{t("加入时系统可能会问是否允许 Captae 控制「音乐」，允许就行")}</div>
      </div>
    );
  return (
    <div className="cp-note am-perm" data-tone="warn">
      <Icon icon={AlertCircleIcon} size={16} />
      <div className="grow">
        {t("你没有允许 Captae 控制「音乐」")}
        <small>{t("会改放进「自动添加到音乐」文件夹：加得进去，但不进「Captae」播放列表，也看不到加没加成功。")}</small>
      </div>
      <Button variant="secondary" size="sm" className="cp-pill" onClick={() => invoke("music_open_privacy").catch((e) => notify(t("没能打开系统设置"), errText(e)))}>
        {t("打开系统设置")}
      </Button>
    </div>
  );
}

/* ---------------- 第 3、4 步：加入中、加好了 ---------------- */

/** 上面一行：封面 + 歌名、歌手 · 专辑（加入中、加好了、已经加过了都用它，看得出是哪一首） */
function Head({ cover, meta }: { cover: string; meta: MusicMeta }) {
  return (
    <div className="am-head">
      <span className="img">{cover ? <img src={cover} alt="" /> : <Icon icon={Image01Icon} size={16} />}</span>
      <div className="grow">
        <b>{meta.title}</b>
        <small>{[meta.artist, meta.album].filter(Boolean).join(" · ")}</small>
      </div>
    </div>
  );
}

/** 步骤线上会出现的几个名字（核心库报步骤时说的也是这几句，译文两边一字不差：词表里 music 分册和核心库的 core 分册） */
const stepNames = () => [t("准备音频"), t("准备视频"), t("对歌词时间"), t("写入歌曲信息"), t("加进「音乐」")];

/** perm：系统的询问窗口在等用户点（只会在最后一步「加进「音乐」」）。
 *  描线画勾只给看着它完成的那几步（配方 e：打开时已经完成的直接显示终态），所以记下哪几步在这里「正在做」过 */
function Adding({ names, pct, at, eta, note, perm }: { names: string[]; pct: number; at: number; eta?: number; note?: string; perm?: boolean }) {
  const k = Math.max(0, Math.min(names.length - 1, at - 1));
  const seen = useRef(new Set<number>());
  seen.current.add(k);
  const steps = useMemo(
    () =>
      names.map((label, i) => ({
        label,
        s: (i < k ? "done" : i === k ? "now" : "todo") as "done" | "now" | "todo",
        fresh: seen.current.has(i),
        // 核心库换步时把步骤名也放进 note（Reporter::step）：是步骤名就不再写一遍。
        // 不只和这一行的名字比：做音乐视频时核心库第一步说的也是「准备音频」，这一行叫「准备视频」，照样不写
        sub: i === k && note && note !== label && !stepNames().includes(note) ? note : undefined,
        // 百分比是整个任务的；刚换步、后端还没报新进度时是 0，不写（进行中的那一步有呼吸点）
        trail: i === k ? <span className="num am-trail">{perm ? t("等你在系统窗口里允许") : etaText(eta) || (pct > 0 ? `${Math.round(pct)}%` : "")}</span> : undefined,
      })),
    [names, k, note, perm, eta, pct],
  );
  return (
    <div className="am-steps">
      <StepTimeline steps={steps} />
    </div>
  );
}
