// 浏览器插件的工具栏面板（界面规范见 docs/design/README.md）：
// 顶上 logo + 连接状态 + 设置；这个网页的卡片；类型分段；能下载的一条条（清晰度、下载、进度环点一下停止、下载过了）；
// 全部下载；三个开关；底部「打开 Captae」。没开、没装、连不上 Captae 时，中间换成说明和按钮。
// 这个网页的卡片右边「存下」：存成网页（lib/snapshot.js）、存成 Markdown，交给网页部件做、面板关掉；用不到 Captae，没开、没装时也有。
//
// 动效（配方 l4）：面板是浏览器自己画的窗口，打开不加动画；行里的状态直接换，不做布局动画；
// 只有按钮按下（affectUI 自带）、悬停底色（150ms ease）、读到缩略图（150ms 淡入，已经在缓存里的直接显示）。
// 「带上这个网站的登录状态」：按网站记（主域名），默认开；关掉的网站下载、读取信息时不读 cookies（后台 background.js 的「登录状态」一节）。
// 录直播的那一行：不放进度环，写「正在录制 · 已录 12:34」（按秒走，等宽数字，不做动画），底下一行「取消录制」「停止并保存」；
// 取消会删掉录到的，先在这一行里问一句（照桌面端的说法），再点一次「取消录制」才生效。
import {
  AiBrain01Icon,
  AlertCircleIcon,
  ArrowDown01Icon,
  ArrowRight01Icon,
  CheckmarkCircle02Icon,
  Download04Icon,
  FileDownloadIcon,
  Globe02Icon,
  Html5Icon,
  Image01Icon,
  Note01Icon,
  Link01Icon,
  MusicNote01Icon,
  PlayListIcon,
  RefreshIcon,
  Settings02Icon,
  StopIcon,
  Video01Icon,
} from "@hugeicons/core-free-icons";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { DropdownMenu } from "@/components/ui/dropdown-menu";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Tooltip } from "@/components/ui/tooltip";
import { N_, t, tx } from "@/i18n";
import { host, mb } from "@/lib/format";
import { CaptaeLogo, Elapsed, Icon, type HugeIcon } from "@/parts";
import { closePopup, inExtension, send, tellPage } from "./bridge";
import {
  chosen,
  cleanTitle,
  KIND,
  metaBits,
  options,
  plainSize,
  rowView,
  type Check,
  type Choice,
  type Conn,
  type Dl,
  type Fail,
  type Item,
  type JobLite,
  type Opt,
  type PopupError,
  type Probe,
  type RowView,
  type State,
} from "./model";
import "./popup.css";
// D2「我的 Captae 服务器」：面板里多出来的几块（Server.tsx）
import { CookiesAsk, CookiesRow, normalizeServer, ServerAdd, ServerCard, ServerEntry, ServerPending, type View } from "./Server";
import type { Dest, ServerLink } from "./model";

type Filter = "all" | Item["kind"];
const NONE: Item[] = [];
const HOST_DOWN = /HOST_MISSING|HOST_BROKEN|APP_NOT_RUNNING|HOST_GONE|TIMEOUT/;
/** 交给我的服务器没成：连不上、服务器上撤销了这个浏览器（extension/lib/server.js 的 srvError） */
const SRV_DOWN = /SRV_OFFLINE|SRV_REVOKED/;

/** 连接要哪几个源的权限：填的那个；填的是 http 时再加上同一个主机的 https（不限端口）。
 *  服务器前面的反向代理常把 http 转到 https：后台核对地址时跟着跳过去，之后取令牌、交任务都发给 https 那个源
 *  （extension/lib/server.js 的 begin）。只申请了 http 的话，发给 https 的请求没有主机权限、服务器又不回跨域的头，都被浏览器拦住。
 *  IPv6 的字面地址（http://[::1]:8787）不加：没有人给它配转到 https 的反向代理，方括号的写法浏览器认不认也没验过 */
function accessOrigins(origin: string): string[] {
  const out = [`${origin}/*`];
  try {
    const u = new URL(origin);
    if (u.protocol === "http:" && !u.hostname.startsWith("[")) out.push(`https://${u.hostname}/*`);
  } catch {
    /* 不像网址：照旧只申请填的那个 */
  }
  return out;
}

/** 连接前按填的那个地址单独要主机权限。插件装上时已经有所有网站的权限，一般这里什么都不会弹；
 *  用户在浏览器里把「网站访问权限」收紧过（只在点击时、只在指定网站）时，后台去连这台服务器会被拦，这里对着这一个源申请（http 的连同 https，见 accessOrigins）。
 *  要在用户点按钮的那一下里调（浏览器的规定），所以放在面板里。回 false = 用户没同意 */
async function hostAccess(origin: string): Promise<boolean> {
  if (!inExtension || typeof chrome === "undefined" || !chrome.permissions) return true;
  const want = { origins: accessOrigins(origin) };
  try {
    if (await chrome.permissions.contains(want)) return true;
    return await chrome.permissions.request(want);
  } catch {
    return true;
  }
}

/** 电脑是什么系统：去哪里打开 Captae、怎么装，说法不一样（macOS「应用程序」，Windows 开始菜单、安装程序，Linux 应用列表、deb / AppImage）。
 *  面板不走桌面端的 lib/bridge（那里带着 Tauri 的接口），这里自己看；演示构建可以用 `&os=win` / `&os=linux` 换 */
const OS = (() => {
  const forced = inExtension ? null : new URLSearchParams(location.search).get("os");
  if (forced === "mac" || forced === "win" || forced === "linux") return forced;
  return /Mac/.test(navigator.platform) ? "mac" : /Win/.test(navigator.platform) ? "win" : "linux";
})();
const WAKE_FAILED = OS === "mac" ? N_("没能打开 Captae。在「应用程序」里打开它，再点一次。") : OS === "win" ? N_("没能打开 Captae。从开始菜单打开它，再点一次。") : N_("没能打开 Captae。从应用列表里打开它，再点一次。");
const OPEN_APP = OS === "mac" ? N_("打开 Captae（在「应用程序」里）。") : OS === "win" ? N_("打开 Captae（在开始菜单里）。") : N_("打开 Captae（在应用列表里）。");
/** 下载安装包的地方（GitHub 上最新的 Release） */
const RELEASES_URL = "https://github.com/sol1560/Captae/releases/latest";
const INSTALL_APP = OS === "mac" ? N_("打开 Captae 的安装包，把 Captae 拖进「Applications」。") : OS === "win" ? N_("运行 Captae 的安装程序。") : N_("安装 Captae（.deb 包或 AppImage）。");

export function Popup() {
  const [st, setSt] = useState<State | null>(null);
  const [fatal, setFatal] = useState("");
  const [dl, setDl] = useState<Record<string, Dl>>({});
  const [jobs, setJobs] = useState<Record<number, JobLite>>({});
  const [checks, setChecks] = useState<Record<string, Check>>({});
  const [qual, setQual] = useState<Record<string, Choice>>({});
  const [rowErr, setRowErr] = useState<Record<string, string>>({});
  const [filter, setFilter] = useState<Filter>("all");
  const [waking, setWaking] = useState<"" | "busy" | "fail">("");
  const [hello, setHello] = useState(false);
  // D2「我的 Captae 服务器」：面板现在画哪一块（演示构建可以用 &view=add|cookies 直接打开）、连接中、没连上的原因、办成以后顶上的一句
  const demo = inExtension ? null : new URLSearchParams(location.search);
  const [view, setView] = useState<View>((demo?.get("view") as View) || "main");
  const [srvBusy, setSrvBusy] = useState(false);
  const [srvErr, setSrvErr] = useState(() => (demo?.has("adderr") ? t("这个地址上没有找到 Captae 服务器。检查一下地址，或者在浏览器里先打开它看看") : ""));
  /** 填地址那一块里先填上的地址（服务器上撤销了这个浏览器以后点「重新连接」：还是原来那台） */
  const [srvUrl, setSrvUrl] = useState("");
  const [note, setNote] = useState<{ text: string; warn?: boolean } | null>(null);

  /** 第几次读后台的状态：补问服务器的回话回来时，只有它还是最新的那一次才用 */
  const loads = useRef(0);
  /** 读一次后台的状态：连接、这个页面的条目、进行中的下载、开关 */
  const load = useCallback(async () => {
    const seq = ++loads.current;
    const s = await send<State>({ t: "state" });
    setSt(s);
    setDl(s.dl || {});
    setQual(s.qual || {});
    // 服务器一时没回话（连不上而且是超时那种）：后台先给了记着的那一份，面板照它画出来、不空着等；
    // 这里接着等服务器的回话（最多几秒），到了只换服务器那几样（样子、去向、登录状态交没交过），别的不动
    if (s.srvWait)
      void send<Partial<State>>({ t: "server-state" })
        .then((f) => {
          if (seq === loads.current) setSt((x) => x && { ...x, ...f, cookies: f.cookies, note: x.note });
        })
        .catch(() => undefined);
    // 上一次连服务器的结果（后台只说一次）：连上了、主人点了「不允许」、等太久了
    const n = s.note;
    if (n)
      setNote(
        n.kind === "connected"
          ? { text: t("服务器连上了，可以把下载交给它") }
          : n.kind === "denied"
            ? { text: t("你在 {host} 的页面上点了「不允许」，没有连接", { host: n.host }), warn: true }
            : { text: t("等了 10 分钟没有等到「允许」，这一次连接作废了", { host: n.host }), warn: true },
      );
    return s;
  }, []);

  // 正在等主人在服务器的页面上点「允许」：这一块开着时每 2 秒看一次，连上了（或者被拒绝了）自己换回主界面
  const pending = st?.server?.st === "pending" && st.server.opened;
  useEffect(() => {
    if (!pending) return;
    const timer = setInterval(() => void load().catch(() => undefined), 2000);
    return () => clearInterval(timer);
  }, [pending, load]);

  useEffect(() => {
    load().catch((e: Error) => setFatal(e.message));
  }, [load]);

  const conn: Conn | null = st?.conn ?? null;
  /** 小图片：默认不列，只写有多少张；点了「显示」和别的一起列、一起全部下载，下次打开还记得 */
  const small = st?.small ?? NONE;
  const showSmall = !!st?.settings.small;
  const items = useMemo(() => [...(st?.items ?? []), ...(showSmall ? small : [])], [st, small, showSmall]);
  /** 下载现在交给我的服务器（后台算好的） */
  const toServer = st?.dest === "server" && st.server?.st === "ok";
  /** 有地方可以下：这台电脑上的 Captae 连着，或者去向是服务器 */
  const usable = conn === "ok" || toServer;

  // 补信息：整页的问下载引擎（各清晰度多大，几秒），每一条查一下素材库里有没有，图片读一下尺寸
  const asked = useRef(new Set<string>());
  useEffect(() => {
    if (!usable) return;
    for (const it of items) {
      if (asked.current.has(it.id)) continue;
      asked.current.add(it.id);
      // 小图片一页能有上百张，不一张张查素材库
      if (it.small) continue;
      send<Check>({ t: "check", itemId: it.id })
        .then((c) => c.found && setChecks((m) => ({ ...m, [it.id]: c })))
        .catch(() => undefined);
      if (it.src === "page" && !it.probe)
        send<Probe>({ t: "probe", itemId: it.id })
          .then((p) => setSt((s) => s && { ...s, items: s.items.map((x) => (x.id === it.id ? { ...x, probe: p, name: p.title || x.name, img: x.img || p.thumbnail || undefined } : x)) }))
          .catch(() => undefined);
    }
  }, [usable, items]); // eslint-disable-line react-hooks/exhaustive-deps

  // 进度：有下载在进行就每 800ms 问一次；在 Captae 里取消了的任务不再回来，那一行回到可以下载
  const ids = useMemo(() => Object.values(dl).map((d) => d.job).filter((x): x is number => typeof x === "number" && x > 0), [dl]);
  const idKey = ids.join(",");
  const srvOk = st?.server?.st === "ok";
  useEffect(() => {
    // 这台电脑上的任务问 Captae，服务器上的问服务器（后台按编号分）：有一边连着就问
    if (!(conn === "ok" || srvOk) || !ids.length) return;
    let alive = true;
    const tick = async () => {
      // 这一次问的是哪几个任务：回复回来以前，「全部下载」可能又开始了新的一条（dl 里多了它，ids 里还没有）
      const asked = ids;
      try {
        const list = await send<JobLite[]>({ t: "jobs", ids: asked });
        if (!alive) return;
        setJobs((m) => {
          const next = { ...m };
          for (const j of list) next[j.id] = j;
          return next;
        });
        const live = new Set(list.map((j) => j.id));
        setDl((d) => {
          // 只把这一次问到、回复里却没有的当成「在 Captae 里取消了」；没问到的新任务等下一轮
          // （原来按最新的 dl 判断，刚开始的那一条会被误删、悄悄回到「可以下载」：第三轮插件回归 t4 的偶发问题）
          const gone = Object.entries(d).filter(([, v]) => v.job > 0 && asked.includes(v.job) && !live.has(v.job));
          if (!gone.length) return d;
          const n = { ...d };
          for (const [k] of gone) delete n[k];
          return n;
        });
      } catch {
        /* Captae 刚关掉：下一次 state 会说清楚 */
      }
    };
    tick();
    const timer = setInterval(tick, 800);
    return () => {
      alive = false;
      clearInterval(timer);
    };
    // ids 用 idKey 比较，避免每次渲染都重新开计时器
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [conn, srvOk, idKey]);

  /** 和 Captae 断开了（中途关掉、卸载）：重新读一次状态，界面换成对应的说明。
   *  Captae 还开着、只是这一次没交出去（等太久没回话、连接程序中途断了）：这一行写清楚，不悄悄回到「可以下载」 */
  const failed = useCallback(
    (it: Item | null, e: unknown) => {
      const err = e as PopupError;
      const code = err.code || err.message || "";
      // 交给服务器没成（连不上、被撤销了）：重新读一次状态（去向会退回这台电脑，服务器那一块写清楚），这一行写原因
      if (SRV_DOWN.test(code)) {
        load().catch(() => undefined);
        if (it) setRowErr((m) => ({ ...m, [it.id]: err.message }));
        return;
      }
      if (HOST_DOWN.test(code)) {
        load().catch(() => undefined);
        if (it && /TIMEOUT|HOST_GONE/.test(code))
          setRowErr((m) => ({ ...m, [it.id]: /TIMEOUT/.test(code) ? t("Captae 一直没回话，可能已经收下了：先看看 Captae 的下载列表") : t("和 Captae 的连接断了一下，没交出去，再点一次下载") }));
        return;
      }
      if (it) setRowErr((m) => ({ ...m, [it.id]: err.fail?.message || err.message || t("没办成") }));
    },
    [load],
  );

  const choiceOf = useCallback(
    (it: Item): Choice => {
      const o = options(it);
      const k = chosen(it, o, qual, st?.settings.qpref);
      return k >= 0 ? o[k].ch : {};
    },
    [qual, st?.settings.qpref],
  );

  const download = useCallback(
    async (it: Item) => {
      const ch = choiceOf(it);
      setRowErr((m) => {
        const n = { ...m };
        delete n[it.id];
        return n;
      });
      setDl((d) => ({ ...d, [it.id]: { job: 0, ch } }));
      try {
        const job = await send<JobLite>({ t: "download", itemId: it.id, ch });
        setDl((d) => ({ ...d, [it.id]: { job: job.id, ch } }));
        setJobs((m) => ({ ...m, [job.id]: job }));
      } catch (e) {
        setDl((d) => {
          const n = { ...d };
          delete n[it.id];
          return n;
        });
        failed(it, e);
      }
    },
    [choiceOf, failed],
  );

  /** 点进度环：停止这个下载，那一行回到可以下载的样子 */
  const stop = useCallback(
    async (it: Item) => {
      const d = dl[it.id];
      setDl((m) => {
        const n = { ...m };
        delete n[it.id];
        return n;
      });
      try {
        await send({ t: "stop", itemId: it.id, job: d?.job || undefined });
      } catch (e) {
        failed(it, e);
      }
    },
    [dl, failed],
  );

  /** 录直播「停止并保存」：录到的部分整理好放进素材库；点了马上显示「正在保存」，不等下一轮 */
  const save = useCallback(
    async (it: Item) => {
      const d = dl[it.id];
      if (!d?.job) return;
      try {
        await send({ t: "save", itemId: it.id, job: d.job });
        setJobs((m) => {
          const j = m[d.job];
          return j?.rec ? { ...m, [d.job]: { ...j, phase: "merge", rec: { ...j.rec, stopping: true, until: Date.now() } } } : m;
        });
      } catch (e) {
        // 刚好直播自己结束了（已经在保存）：下一轮会显示真实的样子
        const pe = e as PopupError;
        if (pe.code !== "NOT_RECORDING" && !/只有正在录制/.test(pe.message || "")) failed(it, e);
      }
    },
    [dl, failed],
  );

  const open = useCallback(
    (target: Record<string, unknown>) => {
      send({ t: "open", target })
        .then(() => closePopup())
        .catch((e) => failed(null, e));
    },
    [failed],
  );

  const pick = useCallback((it: Item, o: Opt) => {
    setQual((m) => ({ ...m, [it.id]: o.ch }));
    send({ t: "qual", itemId: it.id, ch: o.ch }).catch(() => undefined);
  }, []);

  /** 发给 AI：进度在网页角落的卡片里显示，面板可以关掉；网页里没有 Captae（浏览器自己的页面）就直接交给 Captae */
  const toAI = useCallback((it: Item) => {
    tellPage({ t: "share-item", itemId: it.id, name: it.name, img: it.img, dur: it.dur })
      .catch(() => send({ t: "share", itemId: it.id }))
      .finally(() => closePopup());
  }, []);

  const setOpt = useCallback(
    (k: "inj" | "small", v: boolean) => {
      setSt((s) => s && { ...s, settings: { ...s.settings, [k]: v } });
      send({ t: "settings", patch: { [k]: v } }).catch(() => undefined);
    },
    [setSt],
  );

  /** 「带上这个网站的登录状态」：只记这个网站 */
  const setLogin = useCallback((on: boolean) => {
    setSt((s) => (s && s.login ? { ...s, login: { ...s.login, on } } : s));
    send({ t: "login", on }).catch(() => undefined);
  }, []);

  /** 失败了再试一次：先把 Captae 里那条失败的去掉（不留两条），再下载（会带上现在的登录状态） */
  const retry = useCallback(
    async (it: Item) => {
      const d = dl[it.id];
      if (d?.job) await send({ t: "stop", itemId: it.id, job: d.job }).catch(() => undefined);
      download(it);
    },
    [dl, download],
  );

  /** 打开 Captae：宿主会去启动它；之后每 0.8 秒看一次，最多 10 秒 */
  const wake = useCallback(async () => {
    setWaking("busy");
    await send({ t: "open", target: {} }).catch(() => undefined);
    for (let i = 0; i < 12; i++) {
      const s = await load().catch(() => null);
      if (s?.conn === "ok") {
        setWaking("");
        setHello(true);
        setTimeout(() => setHello(false), 3000);
        return;
      }
      await new Promise((r) => setTimeout(r, 800));
    }
    setWaking("fail");
  }, [load]);

  /* ---- D2「我的 Captae 服务器」 ---- */
  /** 连服务器的第一步：核对地址上是不是 Captae 服务器，后台算好配对码（面板换成显示配对码的那一块）。还不打开服务器的页面 */
  const connectServer = useCallback(
    async (url: string) => {
      setSrvBusy(true);
      setSrvErr("");
      setNote(null);
      try {
        if (!(await hostAccess(url))) throw new Error(t("浏览器没有让插件访问这个地址，连不了"));
        const begun = await send<{ url?: string } | null>({ t: "server-begin", url });
        // 后台核对时地址被转到了别处，用的是转过去的那个源：http → https 上面已经一起申请了；转到别的主机名的这里补一次。
        // 没有那个源的权限，之后取令牌的请求都发不出去：这一次不连了，说清楚
        if (begun?.url && begun.url !== url && !(await hostAccess(begun.url))) {
          await send({ t: "server-cancel" }).catch(() => undefined);
          throw new Error(t("浏览器没有让插件访问这个地址，连不了"));
        }
        await load();
        setView("main");
      } catch (e) {
        setSrvErr((e as Error).message || t("没办成"));
      } finally {
        setSrvBusy(false);
      }
    },
    [load],
  );
  /** 第二步：打开服务器的页面（主人在那里登录、核对配对码、点「允许」）。新标签页一开，面板就被浏览器关了 */
  const openApprove = useCallback(() => {
    setSrvBusy(true);
    send({ t: "server-open" })
      .then(() => load())
      .catch((e) => setSrvErr((e as Error).message || t("没办成")))
      .finally(() => setSrvBusy(false));
  }, [load]);
  const cancelServer = useCallback(() => {
    send({ t: "server-cancel" })
      .catch(() => undefined)
      .then(() => load().catch(() => undefined));
  }, [load]);
  const forgetServer = useCallback(() => {
    send({ t: "server-forget" })
      .catch(() => undefined)
      .then(() => load().catch(() => undefined))
      .then(() => setNote({ text: t("已经断开这台服务器。服务器的「浏览器插件」页里还留着这个浏览器，可以在那里撤销") }));
  }, [load]);
  const setDest = useCallback(
    (dest: Dest) => {
      setSt((s) => s && { ...s, dest });
      send({ t: "dest", dest })
        .catch(() => undefined)
        .then(() => load().catch(() => undefined));
    },
    [load],
  );
  const retryServer = useCallback(() => {
    send({ t: "server-retry" })
      .then(() => load())
      .catch(() => undefined);
  }, [load]);
  /** 把这个网站的登录状态交给服务器（确认过才调）。带上确认页上写的那个网站：面板开着的时候标签页换了网站的话，后台对不上就不交 */
  const sendCookies = useCallback(async () => {
    setSrvBusy(true);
    try {
      await send({ t: "cookies-send", site: st?.cookies?.site ?? "" });
      const s = await load();
      setView("main");
      setNote({ text: t("{site} 的登录状态已经交给服务器", { site: s.cookies?.site ?? "" }) });
    } catch (e) {
      setView("main");
      setNote({ text: (e as Error).message || t("没办成"), warn: true });
      load().catch(() => undefined);
    } finally {
      setSrvBusy(false);
    }
  }, [load, st?.cookies?.site]);

  const views = useMemo(() => {
    const v: Record<string, RowView> = {};
    for (const it of items) v[it.id] = rowView(it, dl, jobs, checks, toServer);
    return v;
  }, [items, dl, jobs, checks, toServer]);

  if (fatal) return <Shell conn={null} onGear={() => undefined}><EmptyState bare icon={null} title={t("出了点问题")} text={fatal} /></Shell>;
  if (!st) return <Shell conn={null} onGear={() => undefined} loading />;

  // D2：服务器连没连着、这台电脑上的 Captae 用不用得了、下载交给谁（后台算好的：电脑上没有 Captae 时只有服务器，服务器连不上时退回这台电脑）
  const srv: ServerLink = st.server ?? { st: "none" };
  const local = st.conn === "ok";
  /** 这台电脑上的 Captae 能不能选成去向（装了没开也算：点下载时会先把它打开） */
  const localPick = st.localUsable ?? local;
  const remote = srv.st === "ok";
  const dest: Dest = remote && st.dest === "server" ? "server" : "local";
  const openServer = () => "url" in srv && window.open(srv.url, "_blank", "noopener");
  const reconnect = () => {
    if (!("url" in srv)) return;
    setSrvUrl(srv.url);
    setSrvErr("");
    setView("add");
  };
  // 正在连服务器：显示配对码的那一块（填地址那一块点了「连接」以后，和等「允许」的这段时间再点开面板，都是它）
  if (srv.st === "pending")
    return (
      <Shell conn={st.conn} onGear={() => open({ page: "extension" })} foot={null}>
        <ServerPending srv={srv} busy={srvBusy} onOpen={openApprove} onCancel={cancelServer} />
        {srvErr && <p className="xp-p xp-err">{srvErr}</p>}
      </Shell>
    );
  if (view === "add")
    return (
      <Shell conn={st.conn} onGear={() => open({ page: "extension" })} foot={null}>
        <ServerAdd initial={srvUrl || (demo?.has("adderr") ? "captae.example.co" : "")} error={srvErr || undefined} busy={srvBusy} onBack={() => setView("main")} onConnect={connectServer} />
      </Shell>
    );
  if (view === "cookies" && remote && st.cookies)
    return (
      <Shell conn={st.conn} onGear={() => open({ page: "extension" })} foot={null}>
        <CookiesAsk site={st.cookies.site} count={st.cookies.count} host={srv.host} busy={srvBusy} onBack={() => setView("main")} onSend={sendCookies} />
      </Shell>
    );
  const card = srv.st !== "none" && (
    <ServerCard srv={srv} dest={dest} local={localPick} onDest={setDest} onRetry={retryServer} onOpen={openServer} onReconnect={reconnect} onForget={forgetServer} />
  );

  // 连服务器、交登录状态办完以后顶上的一句（没办成的用提醒色的图标）
  const noteLine = note && (
    <div className={note.warn ? "xp-hello xp-stale" : "xp-hello"} role="status">
      <Icon icon={note.warn ? AlertCircleIcon : CheckmarkCircle02Icon} size={15} />
      <span>{note.text}</span>
    </div>
  );
  const host_ = host(st.page.url || "");
  const title = cleanTitle(st.page.title) || host_;
  const counts: Record<Filter, number> = { all: items.length, video: 0, audio: 0, image: 0 };
  for (const it of items) counts[it.kind]++;
  const kinds = (["video", "audio", "image"] as const).filter((k) => counts[k]);
  const shown = items.filter((i) => filter === "all" || i.kind === filter);
  const idle = items.filter((i) => views[i.id]?.k === "idle");
  const running = items.filter((i) => views[i.id]?.k === "run").length;
  // 正在录直播、正在保存录到的部分：按钮不说「都在 Captae 里了」
  const recs = items.filter((i) => views[i.id]?.k === "rec" || views[i.id]?.k === "saving").length;

  return (
    <Shell
      conn={dest === "server" ? "ok" : st.conn}
      label={dest === "server" && !local ? t("服务器已连上") : undefined}
      onGear={() => (local ? open({ page: "extension" }) : openServer())}
      onOpen={() => open({})}
      foot={
        dest === "server" ? (
          <>
            <span>{t("下载的东西在你的服务器上")}</span>
            <button type="button" className="xp-link" onClick={openServer}>
              {t("打开服务器")}
              <Icon icon={ArrowRight01Icon} size={13} />
            </button>
          </>
        ) : undefined
      }
    >
      {!local && dest !== "server" ? (
        <>
          {noteLine}
          {/^https?:/.test(st.page.url || "") && <PageCard title={title} sub={host_} canClone={false} />}
          <Offline conn={st.conn} reason={st.reason} waking={waking} onWake={wake} onRetry={() => load().catch(() => undefined)} />
          {/* D2：电脑上的 Captae 用不了时，也可以改连自己的服务器；连过但现在连不上的（或者被撤销了的），写清楚是哪台 */}
          {srv.st === "none" ? <ServerEntry onAdd={() => setView("add")} /> : card}
        </>
      ) : (
        <>
          {noteLine}
          {hello && (
            <div className="xp-hello" role="status">
              <Icon icon={CheckmarkCircle02Icon} size={15} />
              {t("Captae 已连上，现在可以下载了")}
            </div>
          )}
          {st.stale && (
            <div className="xp-hello xp-stale" role="status">
              <Icon icon={AlertCircleIcon} size={15} />
              <span>{t("插件比 Captae {version} 旧，到扩展程序页面点「重新加载」", { version: st.stale })}</span>
              <button type="button" className="xp-link" onClick={openExtensionsPage}>
                {t("打开")}
              </button>
            </div>
          )}
          {/* 复刻整站、存进素材库要这台电脑上的 Captae：只有服务器时「复刻整站」那一项点不了 */}
          <PageCard title={title} sub={host_} found={items.length ? t("在这个页面找到{n}个", { n: items.length }) : undefined} canClone={local} />
          {items.length ? (
            <>
              {kinds.length > 1 && (
                <div className="xp-seg">
                  <SegmentedControl<Filter>
                    aria-label={t("按类型看")}
                    size="sm"
                    fullWidth
                    value={filter}
                    onChange={setFilter}
                    options={[{ value: "all", label: t("全部"), count: counts.all }, ...kinds.map((k) => ({ value: k as Filter, label: t(KIND[k]), count: counts[k] }))]}
                  />
                </div>
              )}
              <ul className="xp-rows" aria-label={t("这个页面能下载的")}>
                {shown.map((it) => (
                  <Row
                    key={it.id}
                    it={it}
                    view={views[it.id]}
                    err={rowErr[it.id]}
                    loginOff={dest !== "server" && st.login?.on === false}
                    canAI={local}
                    qual={qual}
                    qpref={st.settings.qpref}
                    onDownload={download}
                    onRetry={retry}
                    onStop={stop}
                    onSave={save}
                    onPick={pick}
                    onAI={toAI}
                    onOpen={open}
                  />
                ))}
              </ul>
              {small.length > 0 && (filter === "all" || filter === "image") && <SmallLine n={small.length} on={showSmall} onToggle={() => setOpt("small", !showSmall)} />}
              <div className="xp-all">
                <Button
                  className="cp-pill"
                  disabled={!idle.length}
                  icon={idle.length ? <Icon icon={Download04Icon} size={15} /> : running || recs ? <Spinner size={14} /> : <Icon icon={CheckmarkCircle02Icon} size={15} />}
                  onClick={async () => {
                    for (const it of idle) await download(it);
                  }}
                >
                  {idle.length ? t("全部下载（{n}）", { n: idle.length }) : running ? t("正在下载{n}个…", { n: running }) : recs ? t("正在录直播…") : dest === "server" ? t("都在服务器上了") : t("都在 Captae 里了")}
                </Button>
              </div>
            </>
          ) : (
            <>
              <EmptyState
                className="xp-empty"
                bare
                icon={Video01Icon}
                title={small.length ? t("这个页面只找到小图片") : t("这个页面没找到能下载的视频或图片")}
                text={local ? t("有的网站要先点播放，视频才会出现。手上有链接的话，也可以直接交给 Captae。") : t("有的网站要先点播放，视频才会出现。手上有链接的话，也可以打开服务器的网页，粘贴进去下载。")}
                action={
                  local ? (
                    <Button variant="secondary" size="sm" icon={<Icon icon={Link01Icon} size={15} />} onClick={() => open({ paste: true })}>
                      {t("粘贴链接下载")}
                    </Button>
                  ) : undefined
                }
              />
              {small.length > 0 && <SmallLine n={small.length} on={showSmall} onToggle={() => setOpt("small", !showSmall)} />}
            </>
          )}
          {/* D2：连着服务器（或者连过）时，这里是服务器的名字、状态和下载去向 */}
          {card}
          <div className="xp-opts cp-group" role="group" aria-label={t("插件设置")}>
            <div className="cp-set-sw">
              <Switch size="sm" placement="end" label={t("在网页上显示下载按钮")} checked={st.settings.inj} onChange={(e) => setOpt("inj", e.target.checked)} />
            </div>
            {/* 下载交给服务器时，这个开关换成「把登录状态交给服务器」那一行：服务器读不到这个浏览器里的登录状态，要交上去才有 */}
            {dest === "server" && st.cookies?.site && <CookiesRow site={st.cookies.site} given={st.cookies.given} onAsk={() => setView("cookies")} />}
            {dest !== "server" && st.login?.site && (
              <div className="cp-set-sw">
                <Switch
                  size="sm"
                  placement="end"
                  label={t("带上这个网站的登录状态")}
                  description={t("要登录才能看的视频也能下")}
                  checked={st.login.on}
                  onChange={(e) => setLogin(e.target.checked)}
                />
              </div>
            )}
          </div>
          {/* D2：还没连过服务器时的一行入口 */}
          {srv.st === "none" && <ServerEntry onAdd={() => setView("add")} />}
        </>
      )}
    </Shell>
  );
}

/** 这个网页：标题、网站名，右边「存下」菜单（交给网页部件做，面板关掉，进度在网页右下角的卡片里）。
 *  复刻整站要 Captae 开着（录下的文件交给它、打开时由它回放），没开时那一项不能点 */
function PageCard({ title, sub, found, canClone }: { title: string; sub: string; found?: string; canClone: boolean }) {
  const run = (cmd: "ctx-page" | "ctx-md" | "ctx-clone") => {
    tellPage({ t: cmd }).catch(() => undefined);
    closePopup();
  };
  // 这台电脑上有 magpie（本机的模型网关）：多一项「用 AI 复刻成可改的工程」，打开插件里的 ai.html
  const [ai, setAi] = useState(false);
  useEffect(() => {
    send({ t: "magpie" }).then(() => setAi(true), () => undefined);
  }, []);
  return (
    <section className="xp-page" aria-label={t("这个网页")}>
      <div className="xp-page-t">
        <strong title={title}>{title}</strong>
        {/* 网站名可以省略，「找到几个」那句不截：放不下时折到下一行（popup.css） */}
        <span>
          <span className="h">{sub}</span>
          {found && <span className="n">{found}</span>}
        </span>
      </div>
      <DropdownMenu
        align="end"
        aria-label={t("存下这个网页")}
        items={[
          { label: t("存成网页"), description: t("一个 .html，断网也能打开"), icon: Html5Icon, onSelect: () => run("ctx-page") },
          { label: t("存成 Markdown"), description: t("只要正文和图片"), icon: Note01Icon, onSelect: () => run("ctx-md") },
          {
            label: t("复刻整站…"),
            description: canClone ? t("录下每个请求，在这台电脑上回放") : t("要 Captae 开着"),
            icon: Globe02Icon,
            divider: true,
            disabled: !canClone,
            onSelect: () => run("ctx-clone"),
          },
          ...(ai
            ? [
                {
                  label: t("用 AI 复刻成可改的工程…"),
                  description: canClone ? t("经 magpie 重写成 HTML / CSS") : t("要 Captae 开着"),
                  icon: AiBrain01Icon,
                  disabled: !canClone,
                  onSelect: () => {
                    send({ t: "ai-open" }).catch(() => undefined);
                    closePopup();
                  },
                },
              ]
            : []),
        ]}
        trigger={({ triggerProps }) => (
          <Button size="sm" variant="secondary" icon={<Icon icon={FileDownloadIcon} size={14} />} {...triggerProps}>
            {t("存下")}
          </Button>
        )}
      />
    </section>
  );
}

/** 打开这个浏览器的扩展程序页面、定位到 Captae 插件（Edge、Brave 等也认 chrome:// 的写法） */
function openExtensionsPage() {
  if (typeof chrome === "undefined" || !chrome.runtime?.id) return;
  chrome.tabs.create({ url: `chrome://extensions/?id=${chrome.runtime.id}` }).catch(() => undefined);
}

/** 面板外框：顶上 logo + 状态 + 设置，底下「打开 Captae」 */
function Shell({
  conn,
  onGear,
  onOpen,
  loading,
  children,
  label: labelOver,
  foot,
}: {
  conn: Conn | null;
  onGear: () => void;
  onOpen?: () => void;
  loading?: boolean;
  children?: ReactNode;
  /** D2：下载交给服务器时顶上那句状态、底下那一行换掉；foot 传 null 是不要底下那一行（填地址、交登录状态那两块） */
  label?: string;
  foot?: ReactNode | null;
}) {
  const label = labelOver ?? (conn === "ok" ? t("已连上") : conn === "off" ? t("没有打开") : conn === "nohost" ? t("没有安装") : conn === "broken" ? t("连不上") : "");
  return (
    <div className="xp" data-conn={conn ?? undefined}>
      <header className="xp-head">
        <CaptaeLogo size={20} />
        <b>Captae</b>
        <span className="st">
          {loading ? <Spinner size={12} label={t("正在连接 Captae")} /> : conn && <span className="cp-live" data-off={conn !== "ok" || undefined} data-tone={conn === "ok" ? undefined : "warn"} />}
          {label}
          {conn === "ok" && (
            <Tooltip content={t("在 Captae 里打开「浏览器插件」页")} side="bottom" align="end">
              <IconButton icon={Settings02Icon} label={t("插件设置")} title="" size="sm" onClick={onGear} />
            </Tooltip>
          )}
        </span>
      </header>
      {children}
      {foot === null ? null : foot ? (
        <footer className="xp-foot">{foot}</footer>
      ) : (
        <footer className="xp-foot">
          <span>{t("下载的东西都在 Captae 里")}</span>
          {onOpen && conn === "ok" && (
            <button type="button" className="xp-link" onClick={onOpen}>
              {t("打开 Captae")}
              <Icon icon={ArrowRight01Icon} size={13} />
            </button>
          )}
        </footer>
      )}
    </div>
  );
}

/** 没开、没装、连不上：说清楚是哪一种，给能做的那一步 */
function Offline({ conn, reason, waking, onWake, onRetry }: { conn: Conn; reason?: string; waking: "" | "busy" | "fail"; onWake: () => void; onRetry: () => void }) {
  if (conn === "off")
    return (
      <EmptyState
        className="xp-off"
        bare
        icon={<CaptaeLogo size={36} />}
        title={t("Captae 没有打开")}
        text={waking === "fail" ? t(WAKE_FAILED) : t("下载都由电脑上的 Captae 完成，打开它就能用。")}
        action={
          <Button size="sm" loading={waking === "busy"} onClick={onWake}>
            {waking === "busy" ? t("正在打开…") : waking === "fail" ? t("再试一次") : t("打开 Captae")}
          </Button>
        }
      />
    );
  const broken = conn === "broken";
  return (
    <div className="xp-off">
      <EmptyState
        bare
        icon={<CaptaeLogo size={36} />}
        title={broken ? t("连不上 Captae") : t("电脑上还没有 Captae")}
        text={
          broken
            ? reason === "forbidden"
              ? t("Captae 没认出这个插件（插件的身份对不上）。")
              : t("Captae 的连接程序没能启动，可能被移动或删掉了。")
            : t("下载都由电脑上的 Captae 完成，装好就能用。")
        }
        action={
          <>
            {!broken && (
              <Button size="sm" variant="secondary" onClick={() => window.open(RELEASES_URL, "_blank", "noopener")}>
                {t("下载 Captae")}
              </Button>
            )}
            <Button size="sm" variant="secondary" icon={<Icon icon={RefreshIcon} size={14} />} onClick={onRetry}>
              {t("再检查一次")}
            </Button>
          </>
        }
      />
      <ol className="xp-steps">
        {broken ? (
          <>
            <li>{t(OPEN_APP)}</li>
            <li>{t("到 Captae 的「浏览器插件」页，点「修复」。")}</li>
            <li>{t("回到这里点「再检查一次」。")}</li>
          </>
        ) : (
          <>
            <li>{t(INSTALL_APP)}</li>
            <li>{t("打开一次 Captae，它会自己连上这个浏览器。")}</li>
            <li>{t("已经装了还连不上：到 Captae 的「浏览器插件」页点「修复」。")}</li>
          </>
        )}
      </ol>
    </div>
  );
}

type RowProps = {
  it: Item;
  view: RowView;
  err?: string;
  /** 这个网站的「带上登录状态」关着：要登录的失败提示去打开它 */
  loginOff?: boolean;
  /** 能不能「发给 AI」：要这台电脑上的 Captae 连着（只有服务器时没有这个按钮） */
  canAI?: boolean;
  qual: Record<string, Choice>;
  qpref?: string;
  onDownload: (it: Item) => void;
  onRetry: (it: Item) => void;
  onStop: (it: Item) => void;
  onSave: (it: Item) => void;
  onPick: (it: Item, o: Opt) => void;
  onAI: (it: Item) => void;
  onOpen: (target: Record<string, unknown>) => void;
};

/** 一行：缩略图、名字、小字（类型 · 时长 · 清晰度 · 大小，或者状态），右边一个按钮 */
/** 失败的一句话；要登录、要验证而这个网站的开关关着时，告诉用户去打开它（msg 是 Captae 按当时的语言写好的说法） */
function failLine(f: Fail | null | undefined, fallback: string, loginOff?: boolean) {
  const msg = f?.message || fallback;
  return loginOff && (f?.code === "need_login" || f?.code === "need_verify") ? t("{msg}（下面「带上这个网站的登录状态」关着）", { msg }) : msg;
}

function Row({ it, view, err, loginOff, canAI = true, qual, qpref, onDownload, onRetry, onStop, onSave, onPick, onAI, onOpen }: RowProps) {
  const opts = options(it);
  const k = chosen(it, opts, qual, qpref);
  const cur = k >= 0 ? opts[k] : null;
  const bits = metaBits(it);
  // 「取消录制」点了一次：这一行先问一句，再点一次才取消（录完了、开始保存了就不再问）
  const [asking, setAsking] = useState(false);
  const isRec = view.k === "rec";
  useEffect(() => {
    if (!isRec) setAsking(false);
  }, [isRec]);

  let meta: ReactNode;
  let act: ReactNode;
  switch (view.k) {
    case "rec": {
      const got = view.job.got > 0 ? mb(view.job.got) : "";
      meta = asking ? (
        <span className="bad">
          {got ? t("取消这次录制？已经录的{size}会被删掉。想留下录到的部分，点「停止并保存」。", { size: got }) : t("取消这次录制？已经录到的会被删掉。想留下录到的部分，点「停止并保存」。")}
        </span>
      ) : (
        <span className="num">
          <span className="cp-rec-dot" aria-hidden />
          {tx("正在录制 · 已录 {time}", { time: <Elapsed from={view.job.rec!.since} asClock /> })}
          {got && ` · ${got}`}
        </span>
      );
      act = asking ? (
        <>
          <Button variant="ghost" size="sm" onClick={() => setAsking(false)} autoFocus>
            {t("继续录")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => onSave(it)}>
            {t("停止并保存")}
          </Button>
          <Button variant="destructive" size="sm" onClick={() => onStop(it)}>
            {t("取消录制")}
          </Button>
        </>
      ) : (
        <>
          <Button variant="ghost" size="sm" onClick={() => setAsking(true)}>
            {t("取消录制")}
          </Button>
          <Button size="sm" icon={<Icon icon={StopIcon} size={14} />} onClick={() => onSave(it)}>
            {t("停止并保存")}
          </Button>
        </>
      );
      break;
    }
    case "saving":
      meta = (
        <span className="num">
          {view.job.rec?.interrupted ? t("正在整理上次录到的部分") : t("正在保存录到的部分")}
          {view.job.got > 0 ? ` · ${mb(view.job.got)}` : ""}
        </span>
      );
      act = <Spinner size={14} label={t("正在保存录到的部分")} />;
      break;
    case "run":
      meta = <span className="num">{`${t(KIND[it.kind])} · ${view.text}`}</span>;
      act = (
        <Tooltip content={t("停止下载")} side="left">
          <button type="button" className="xp-ring" aria-label={t("{status}，点一下停止", { status: view.text })} onClick={() => onStop(it)}>
            <Ring p={view.p} busy={view.busy} />
          </button>
        </Tooltip>
      );
      break;
    case "done":
    case "got":
      meta = (
        <span>
          {bits.join(" · ")} · <span className="ok">{view.k === "done" && view.job.rec ? t("录好了") : t("下载过了")}</span>
        </span>
      );
      act = (
        <IconButton
          icon={CheckmarkCircle02Icon}
          label={view.k === "done" && view.job.rec ? t("录好了，在 Captae 里打开") : t("下载过了，在 Captae 里打开")}
          size="sm"
          className="xp-got"
          onClick={() =>
            onOpen(
              view.k === "got"
                ? { asset: view.check.assetId, srv: !!view.check.srv }
                : view.job.assetId != null
                  ? { asset: view.job.assetId, srv: !!view.job.srv }
                  : { page: "library", srv: !!view.job.srv },
            )
          }
        />
      );
      break;
    case "failed":
      meta = <span className="bad">{failLine(view.job.fail, view.job.err || t("没下载成功"), loginOff)}</span>;
      act = <IconButton icon={RefreshIcon} label={t("再试一次")} variant="secondary" size="sm" onClick={() => onRetry(it)} />;
      break;
    case "choose":
      meta = <span>{(view.job.entries || []).length ? t("{n}个视频，在 Captae 里选", { n: view.job.entries!.length }) : t("播放列表，在 Captae 里选")}</span>;
      act = <IconButton icon={PlayListIcon} label={t("在 Captae 里选要下的")} variant="secondary" size="sm" onClick={() => onOpen({ page: "downloads", job: view.job.id })} />;
      break;
    default: {
      const size = cur?.size || plainSize(it);
      const chip = opts.length > 1 && !!cur;
      meta = (
        <>
          <span>{bits.join(" · ") + (!chip && size ? " · " + size : "")}</span>
          {chip ? (
            <DropdownMenu
              align="start"
              title={t("清晰度")}
              width={200}
              items={opts.map((o, i) => ({ label: o.label, description: [o.size, o.rec ? t("推荐") : ""].filter(Boolean).join(" · ") || undefined, checked: i === k, onSelect: () => onPick(it, o) }))}
              trigger={({ triggerProps }) => (
                <button type="button" className="xp-q" aria-label={t("{name} 的清晰度：{quality}", { name: it.name, quality: cur.label })} {...triggerProps}>
                  {cur.label}
                  <Icon icon={ArrowDown01Icon} size={11} />
                </button>
              )}
            />
          ) : null}
          {chip && size && <span className="num">{size}</span>}
        </>
      );
      if (err) meta = <span className="bad">{err}</span>;
      act = (
        <>
          {it.kind === "video" && canAI && (
            <Tooltip content={t("发给 AI")} side="left">
              <IconButton icon={AiBrain01Icon} label={t("把「{name}」发给 AI", { name: it.name })} title="" size="sm" className="xp-ai" onClick={() => onAI(it)} />
            </Tooltip>
          )}
          <Tooltip content={t("下载")} side="left">
            <IconButton icon={Download04Icon} label={t("下载「{name}」", { name: it.name })} title="" variant="secondary" size="sm" onClick={() => onDownload(it)} />
          </Tooltip>
        </>
      );
    }
  }

  return (
    <li className="xp-row" data-v={view.k} data-ask={asking || undefined}>
      <Thumb it={it} />
      <div className="body">
        <strong title={it.name}>{it.name}</strong>
        <div className="m">{meta}</div>
      </div>
      <div className="act">{act}</div>
    </li>
  );
}

/** 列表下面的一行：网页上还有多少张小图片，点「显示」和别的一起列 */
function SmallLine({ n, on, onToggle }: { n: number; on: boolean; onToggle: () => void }) {
  return (
    <div className="xp-small">
      <span>{on ? t("列出了{n}张小图片", { n }) : t("还有{n}张小图片没列出来", { n })}</span>
      <button type="button" className="xp-link" aria-pressed={on} onClick={onToggle}>
        {on ? t("收起") : t("显示")}
      </button>
    </div>
  );
}

const GLYPH: Record<Item["kind"], HugeIcon> = { video: Video01Icon, audio: MusicNote01Icon, image: Image01Icon };

/** 缩略图：已经在缓存里的直接显示；要等的读到后 150ms 淡入（面板里取下限，配方 l4） */
function Thumb({ it }: { it: Item }) {
  const src = it.kind === "image" ? it.url : it.img || it.probe?.thumbnail || "";
  const ref = useRef<HTMLImageElement>(null);
  const [ok, setOk] = useState<"" | "now" | "fade">("");
  const [bad, setBad] = useState(false);
  useLayoutEffect(() => {
    setBad(false);
    setOk(ref.current?.complete && ref.current.naturalWidth ? "now" : "");
  }, [src]);
  return (
    <span className="xp-th" data-kind={it.kind}>
      <Icon icon={GLYPH[it.kind]} size={16} />
      {src && !bad && (
        <img
          ref={ref}
          src={src}
          alt=""
          loading="lazy"
          referrerPolicy="no-referrer"
          data-ok={ok || undefined}
          onLoad={(e) => {
            setOk((v) => v || "fade");
            // 图片：读到了顺便记下尺寸，面板和网页上都显示
            const im = e.currentTarget;
            if (it.kind === "image" && !it.dims && im.naturalWidth) send({ t: "dims", itemId: it.id, dims: [im.naturalWidth, im.naturalHeight] }).catch(() => undefined);
          }}
          onError={() => setBad(true)}
        />
      )}
    </span>
  );
}

/** 进度环（16px）：p 0–1；busy 时是一个呼吸的点 */
function Ring({ p, busy }: { p: number; busy: boolean }) {
  return (
    <svg width="18" height="18" viewBox="0 0 16 16" aria-hidden className="xp-ringsvg">
      <circle cx="8" cy="8" r="6" fill="none" stroke="var(--ring-track)" strokeWidth="2" />
      {busy ? (
        <circle className="cp-pulse" cx="8" cy="8" r="2.5" fill="var(--ink-3)" />
      ) : (
        <circle cx="8" cy="8" r="6" fill="none" stroke="var(--accent)" strokeWidth="2" pathLength={100} strokeDasharray={`${Math.max(0, Math.min(1, p)) * 100} 100`} strokeLinecap="round" transform="rotate(-90 8 8)" />
      )}
      {/* 悬停时环里出现一个小方块：点一下就是停止 */}
      <rect className="sq" x="5.6" y="5.6" width="4.8" height="4.8" rx="1" fill="var(--ink)" />
    </svg>
  );
}
