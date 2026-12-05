// 登录前那几页共用的外壳：一张和桌面端上手引导一样的卡片（剧照 + 界面片段、标题、导语、内容、底栏），居中放在侧栏那种灰底上。
// 蓝本：项目自己的上手引导卡片（dialogs/onboarding/Tour.tsx）；分步的结构（一步只问一件事、步骤点、底栏右边一个主按钮、最后一页是结果）
// 照 affectUI 的 Stepper Form 和 Onboarding / Website 两个付费模板的版式，只看版式，没有拷代码。
// 卡片的基础样式用 theme.css 和 onboarding.css 里现成的 .cp-ob*，这里只多一层页面（.wb）和手机上的排法，见 ../web.css。
//
// 这几页是独立的页面：不取启动快照、不挂主界面，服务器在没登录时只给这一份。
//
// 动效（docs/MOTION.md 第 3 节 p；课 03/05 多步骤组件、04/03 无障碍）：
// - 卡片进场：打开页面时 200ms，从 .98 起（和上手引导的卡片同一组数，web.css）。手机上卡片铺满整屏，不做。
// - 一步换下一步：卡片是同一张（Frame），不重新进场。内容交叉淡化 300ms ease，带方向的 8px 位移和 4px 模糊（往后走：旧的往左、新的从右来；
//   往回走相反），和上手引导翻页同一组数；卡片的高度跟着变 270ms（量里面那一层，不写死高度）；头图换了才淡，没换的不动；
//   底栏的按钮直接换（马上能点），步骤点 150ms。
// - 头图的高度：内容装不下时先压矮头图、再不够才让正文滚（按内容算，样式在 web.css 的 --wb-art-h）。换页时头图的高度和内容的高度一起动
//   （同一个钟、270ms）；同一页里状态行变高、拖窗口边改高度时直接到位。
// - 一行状态里的内容互换（StatusRow 的 k）：parts 的 Swap，弹簧 0.3s。
// - 减少动态效果：内容只淡入淡出，不位移、不模糊；高度直接到位；头图只有透明度，照常。
import { AlertCircleIcon, CheckmarkCircle02Icon } from "@hugeicons/core-free-icons";
import { animate, AnimatePresence, motion, useIsPresent, useReducedMotion } from "motion/react";
import { createContext, useCallback, useContext, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import "@/dialogs/onboarding/onboarding.css";
import { t } from "@/i18n";
import { CaptaeLogo, Icon, Swap, type HugeIcon } from "@/parts";
import { serverHost } from "../env";
import "../web.css";
import type { Art } from "./scenes";

/** 第一次打开一共几步：认领、通行密钥（含恢复码）、代理、好了 */
export const SETUP_STEPS = 4;

export type ShellProps = {
  art: Art;
  /** 头图上的界面片段要跟着这一页的状态变时传进来（代理测没测、通行密钥创建没有）；不传就用 art 自己的 */
  scene?: ReactNode;
  /** 第一次打开的第几步（从 0 数）；登录页这类不是分步的不传，底栏中间就不画步骤点 */
  step?: number;
  title: string;
  lead?: ReactNode;
  children?: ReactNode;
  /** 底栏左边（返回、先跳过）和右边（主按钮） */
  back?: ReactNode;
  next?: ReactNode;
  /** 内容多的页面：头图压矮，把地方让给内容 */
  low?: boolean;
  /** 提交整张卡片（回车） */
  onSubmit?: () => void;
};

/* ---------------- 常驻的卡片（一步换下一步时不重新挂） ---------------- */

/** 一页交给卡片的东西：头图、这一页的名字（给读屏）、头图压不压矮、第几步、回车提交什么 */
type Claim = { id: string; art: Art; scene?: ReactNode; low: boolean; step?: number; submit?: () => void };
type FrameApi = {
  /** 内容、底栏左边、底栏右边各自的位置：页面的这几块经 createPortal 画进来 */
  body: HTMLElement;
  back: HTMLElement;
  end: HTMLElement;
  /** 这次是往后走（1）还是往回走（-1） */
  dir: number;
  claim: (c: Claim) => void;
};
const FrameCtx = createContext<FrameApi | null>(null);

/** CSS 的 ease（透明度这类小变化用它，上手引导翻页也是它） */
const EASE = [0.25, 0.1, 0.25, 1] as const;
/** 高度变化的曲线（theme.css 的 --ease-height，课 05/04） */
const EASE_HEIGHT = [0.25, 1, 0.5, 1] as const;
/** 内容互换要多久：这段时间里装内容的那一层不出滚动条（退场的那一页是绝对定位的，可能比新的一页高） */
const FLIP_MS = 300;

/** 界面片段各是哪一个：同一个组件算同一个（登录、用恢复码登录、用访问密码登录是同一张头图，换页时不该闪一下） */
const sceneIds = new WeakMap<object, number>();
let sceneSeq = 0;
const sceneId = (f: object) => sceneIds.get(f) ?? (sceneIds.set(f, ++sceneSeq), sceneSeq);

/** 登录前几页共用的那张卡片。里面的页面（Shell）换了，卡片本身不动：头图交叉淡化，内容互换，高度跟着变。
 *  dir：往后走还是往回走（index.tsx 按页面的先后算）。children 是 AnimatePresence 包着的当前页 */
export function Frame({ dir, children }: { dir: number; children: ReactNode }) {
  const reduce = useReducedMotion();
  const [body, setBody] = useState<HTMLElement | null>(null);
  const [back, setBack] = useState<HTMLElement | null>(null);
  const [end, setEnd] = useState<HTMLElement | null>(null);
  const [cur, setCur] = useState<Claim | null>(null);
  const submit = useRef<(() => void) | undefined>(undefined);
  const card = useRef<HTMLFormElement>(null);
  const artBox = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const foot = useRef<HTMLDivElement>(null);
  /** 刚换了页：下一次量到高度变了要动过去（同一页里内容自己变高变矮的，直接到位） */
  const flip = useRef(0);
  const lastId = useRef("");
  /** 换页的那一下头图多高（还是上一页的样子）：头图的高度从这里动到新一页的 */
  const artFrom = useRef<number | null>(null);

  const claim = useCallback((c: Claim) => {
    submit.current = c.submit;
    if (lastId.current && lastId.current !== c.id) {
      const el = box.current;
      if (el) {
        el.scrollTop = 0;
        el.dataset.flip = "";
      }
      // 这时卡片上还是上一页的头图档位和上一页量到的内容高度（下面的 setCur、高度的观察者都还没跑），量到的就是屏幕上现在的头图
      if (artBox.current) artFrom.current = parseFloat(getComputedStyle(artBox.current).height) || null;
      card.current?.setAttribute("data-flip", "");
      window.clearTimeout(flip.current);
      flip.current = window.setTimeout(() => {
        flip.current = 0;
        box.current?.removeAttribute("data-flip");
        card.current?.removeAttribute("data-flip");
      }, FLIP_MS + 40);
    }
    lastId.current = c.id;
    setCur(c);
  }, []);
  useLayoutEffect(() => () => window.clearTimeout(flip.current), []);

  // 高度：量里面那一层（课 03/05 的 useMeasure 做法，这里直接用 ResizeObserver）。平时外面那层不写高度（跟着内容走、装不下时自己滚）；
  // 只有换页的那一下，从上一页的高度动到这一页的，动完把写的高度清掉。
  // 头图（2026-12-05）：这一页的内容加底栏一共要多高写在卡片的 --wb-need 上，头图让出多少由样式算（web.css 的 --wb-art-h：装不下时先压矮头图，
  // 再不够才让正文滚）。头图的高度平时由样式直接到位（同一页里状态行变高、拖窗口边都是）；只有换页的那一下和内容的高度一起动：
  // 两条动画在同一个回调里起、同一组数（270ms、--ease-height），走的是同一个钟，卡片的高度不会先跳一下
  const reduceRef = useRef(reduce);
  reduceRef.current = reduce;
  useLayoutEffect(() => {
    const el = box.current;
    const art = artBox.current;
    const bar = foot.current;
    const host = card.current;
    if (!body || !el || !art || !bar || !host) return;
    let last: number | null = null;
    let run: ReturnType<typeof animate> | null = null;
    let runArt: ReturnType<typeof animate> | null = null;
    // 量布局上的高度（getComputedStyle），不用 getBoundingClientRect：卡片进场时正缩在 .98，那样量到的是缩过的数
    const px = (x: Element) => parseFloat(getComputedStyle(x).height) || 0;
    const ro = new ResizeObserver(() => {
      const to = px(body);
      // 正在动：从屏幕上现在的高度接着走；没在动：从上一页量到的高度起
      const from = run ? px(el) : last;
      last = to;
      // 头图的起点：换页那一下量的（claim）；同一次换页里又量到变化时，就是屏幕上现在的高度（要在改 --wb-need 之前读）
      const artWas = artFrom.current ?? px(art);
      artFrom.current = null;
      runArt?.stop();
      runArt = null;
      art.style.height = "";
      // 往上取整：差零点几像素时宁可头图再矮一点，正文不出滚动条
      host.style.setProperty("--wb-need", `${Math.ceil(to + px(bar))}px`);
      const moving = !!flip.current && !reduceRef.current;
      const opts = { duration: 0.27, ease: [...EASE_HEIGHT] as [number, number, number, number] };
      if (moving) {
        const artTo = px(art);
        if (Math.abs(artWas - artTo) >= 0.5) {
          // 起点先写上去（理由同下面内容的高度）
          art.style.height = `${artWas}px`;
          const mine = animate(art, { height: [`${artWas}px`, `${artTo}px`] }, opts);
          runArt = mine;
          void mine.then(() => {
            if (runArt !== mine) return;
            runArt = null;
            art.style.height = "";
          });
        }
      }
      if (!moving || from == null || Math.abs(from - to) < 0.5) return;
      run?.stop();
      // 起点先写上去：这个回调在这一帧画出来之前，写了就不会先按新高度画一帧再缩回去
      el.style.height = `${from}px`;
      const mine = animate(el, { height: [`${from}px`, `${to}px`] }, opts);
      run = mine;
      void mine.then(() => {
        if (run !== mine) return;
        run = null;
        el.style.height = "";
      });
    });
    ro.observe(body);
    // 底栏的高度也算在里面（窄的时候按钮会折成两行）
    ro.observe(bar);
    return () => {
      ro.disconnect();
      run?.stop();
      runArt?.stop();
      el.style.height = "";
      art.style.height = "";
      host.style.removeProperty("--wb-need");
    };
  }, [body]);

  const api = useMemo<FrameApi | null>(() => (body && back && end ? { body, back, end, dir, claim } : null), [body, back, end, dir, claim]);
  const art = cur?.art;
  return (
    <div className="cp wb">
      <header className="wb-top">
        <span className="wb-brand">
          <CaptaeLogo size={22} />
          Captae
        </span>
      </header>
      <form
        ref={card}
        className="cp-ob wb-card"
        data-art={cur?.low ? "low" : undefined}
        aria-labelledby={cur?.id}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          submit.current?.();
        }}
      >
        <div className="cp-ob-art" ref={artBox}>
          {/* 剧照：新的盖在旧的上面淡入 430ms，旧的等新的盖满了再拿掉（中间不会发白）；同一张不动。
              界面片段：旧的先走 200ms，新的晚 120ms 再来 300ms（减少动态效果时不错开）。都只动透明度，数值和上手引导的头图一样 */}
          <AnimatePresence initial={false}>
            {art && (
              <motion.img
                key={`${art.image}|${art.at ?? ""}`}
                src={art.image}
                alt=""
                draggable={false}
                data-on
                style={art.at ? { objectPosition: art.at } : undefined}
                initial={{ opacity: 0 }}
                animate={{ opacity: 1, transition: { duration: 0.43, ease: EASE } }}
                exit={{ opacity: 0, transition: { duration: 0, delay: 0.43 } }}
              />
            )}
          </AnimatePresence>
          <AnimatePresence initial={false}>
            {art && cur && (
              <motion.div
                key={cur.scene ? `page:${cur.id}` : `art:${sceneId(art.Scene)}`}
                className="cp-ob-scene"
                aria-hidden
                data-on
                initial={{ opacity: 0 }}
                animate={{ opacity: 1, transition: { duration: 0.3, delay: reduce ? 0 : 0.12, ease: EASE } }}
                exit={{ opacity: 0, transition: { duration: 0.2, ease: EASE } }}
              >
                {cur.scene ?? <art.Scene />}
              </motion.div>
            )}
          </AnimatePresence>
        </div>
        <div className="wb-flip" ref={box}>
          <div className="wb-flip-in" ref={setBody} />
        </div>
        {/* 没有步骤点的几页（登录那几页）：底栏左边是换登录方式的链接、右边是主按钮，放不下时上下排（web.css 的 [data-plain]） */}
        <div className="cp-ob-foot" ref={foot} data-plain={cur?.step == null || undefined}>
          <span className="cp-ob-back" ref={setBack} />
          {cur?.step != null ? (
            <div className="cp-dots" role="img" aria-label={t("第{n}步，共{total}步", { n: cur.step + 1, total: SETUP_STEPS })}>
              {Array.from({ length: SETUP_STEPS }, (_, i) => (
                <i key={i} data-on={i === cur.step || undefined} />
              ))}
            </div>
          ) : (
            <span />
          )}
          <div className="end" ref={setEnd} />
        </div>
      </form>
      <footer className="wb-bottom">
        <span className="mono">{serverHost()}</span>
      </footer>
      {/* 三个位置都挂好了才画页面：页面的内容第一次就画在卡片里，不会先空一帧 */}
      {api && <FrameCtx.Provider value={api}>{children}</FrameCtx.Provider>}
    </div>
  );
}

export function Shell(p: ShellProps) {
  const frame = useContext(FrameCtx);
  return frame ? <Paged {...p} frame={frame} /> : <Alone {...p} />;
}

/** 卡片里的一页：标题、导语、内容画进卡片中间，底栏的两头画进底栏；头图、第几步交给卡片。
 *  换页时旧的一页先留着（index.tsx 的 AnimatePresence），内容淡出完了才卸掉；底栏那两头马上换成新一页的 */
function Paged({ frame, art, scene, step, title, lead, children, back, next, low, onSubmit }: ShellProps & { frame: FrameApi }) {
  const id = useId();
  const present = useIsPresent();
  const reduce = useReducedMotion();
  useLayoutEffect(() => {
    if (present) frame.claim({ id, art, scene, low: !!low, step, submit: onSubmit });
  });
  // 位移写成整条 transform 字符串（交给浏览器跑，课 04/02）；它不归 MotionConfig 管，减少动态效果时自己换成只淡入淡出
  const off = (d: number) => (reduce ? { opacity: 0 } : { opacity: 0, transform: `translateX(${8 * d}px)`, filter: "blur(4px)" });
  return (
    <>
      {createPortal(
        <motion.div
          className="cp-ob-body wb-body"
          data-leaving={!present || undefined}
          inert={!present}
          aria-hidden={!present || undefined}
          // 退场的那一页拿到的是它上一次画的时候的方向：这次往哪走要经 custom 同时交给 AnimatePresence 和这里（课 03/05）
          custom={frame.dir}
          variants={{
            from: (d: number) => off(d),
            in: reduce ? { opacity: 1 } : { opacity: 1, transform: "translateX(0px)", filter: "blur(0px)", transitionEnd: { transform: "none", filter: "none" } },
            to: (d: number) => off(-d),
          }}
          initial="from"
          animate="in"
          exit="to"
          transition={{ duration: FLIP_MS / 1000, ease: EASE }}
        >
          <h1 id={id}>{title}</h1>
          {lead && <p className="lead">{lead}</p>}
          {children}
        </motion.div>,
        frame.body,
      )}
      {present && createPortal(back, frame.back)}
      {present && createPortal(next, frame.end)}
    </>
  );
}

/** 不在 Frame 里的单独一页（打开的地址和对外地址对不上的那一页）：整张卡片自己画 */
function Alone({ art, scene, step, title, lead, children, back, next, low, onSubmit }: ShellProps) {
  const id = useId();
  return (
    <div className="cp wb">
      <header className="wb-top">
        <span className="wb-brand">
          <CaptaeLogo size={22} />
          Captae
        </span>
      </header>
      <form
        className="cp-ob wb-card"
        data-art={low ? "low" : undefined}
        aria-labelledby={id}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          onSubmit?.();
        }}
      >
        <div className="cp-ob-art">
          <img src={art.image} alt="" draggable={false} data-on style={art.at ? { objectPosition: art.at } : undefined} />
          <div className="cp-ob-scene" aria-hidden data-on>
            {scene ?? <art.Scene />}
          </div>
        </div>
        <div className="cp-ob-body wb-body">
          <h1 id={id}>{title}</h1>
          {lead && <p className="lead">{lead}</p>}
          {children}
        </div>
        <div className="cp-ob-foot" data-plain={step == null || undefined}>
          <span className="cp-ob-back">{back}</span>
          {step != null ? (
            <div className="cp-dots" role="img" aria-label={t("第{n}步，共{total}步", { n: step + 1, total: SETUP_STEPS })}>
              {Array.from({ length: SETUP_STEPS }, (_, i) => (
                <i key={i} data-on={i === step || undefined} />
              ))}
            </div>
          ) : (
            <span />
          )}
          <div className="end">{next}</div>
        </div>
      </form>
      <footer className="wb-bottom">
        <span className="mono">{serverHost()}</span>
      </footer>
    </div>
  );
}

/** 状态行（docs/design/README.md 规矩 4）：浅灰凹面 + 上了色的小图标 + 右边一个下一步按钮。
 *  和上手引导的「一行操作」是同一块（onboarding.css 的 .cp-ob-do）：左边的方块是这一行讲的东西，状态色只上在说明前面的小图标上。
 *  k：这一行现在是哪个状态（等你点、正在等确认、没成功……）。传了的话，状态换了时标题、说明和右边的按钮一起互换
 *  （parts 的 Swap：新的从上方 8px 带 4px 模糊进来，旧的往下淡出，弹簧 0.3s，和上手引导那一行同一个做法）；左边的方块和这一行本身不动 */
export function StatusRow({ icon, title, sub, tone, end, k }: { icon: HugeIcon; title: ReactNode; sub?: ReactNode; tone?: "ok" | "warn" | "err"; end?: ReactNode; k?: string }) {
  const text = (
    <>
      <b>{title}</b>
      {sub && (
        <div className="sub" data-tone={tone}>
          {tone && <Icon icon={tone === "ok" ? CheckmarkCircle02Icon : AlertCircleIcon} size={14} />}
          <span className="line">{sub}</span>
        </div>
      )}
    </>
  );
  return (
    <div className="cp-ob-do wb-status" role="status">
      <span className="tile">
        <Icon icon={icon} size={18} />
      </span>
      <div className="txt">{k == null ? text : <Swap k={k}>{text}</Swap>}</div>
      {k == null ? (
        <div className="end">
          <div className="acts">{end}</div>
        </div>
      ) : (
        <Swap k={k} className="end">
          <div className="acts">{end}</div>
        </Swap>
      )}
    </div>
  );
}

/** 要点（和上手引导每页的三条要点同一个样子，.cp-ob-item）。d 里可以带代码、链接 */
export function Points({ items }: { items: { icon: HugeIcon; name: string; d: ReactNode }[] }) {
  return (
    <div className="cp-ob-list">
      {items.map((it) => (
        <div className="cp-ob-item" key={it.name}>
          <span className="tile">
            <Icon icon={it.icon} size={19} />
          </span>
          <div>
            <strong>{it.name}</strong>
            <span>{it.d}</span>
          </div>
        </div>
      ))}
    </div>
  );
}

/** 卡片里的注脚（和上手引导每页最下面那句同一个样子） */
export function Note({ children }: { children: ReactNode }) {
  return <p className="cp-ob-note">{children}</p>;
}
