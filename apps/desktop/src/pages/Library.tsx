// 素材库页（第二版界面规范见 docs/design/README.md）。
// 顶栏（毛玻璃）：标题和数量、类型分段控件、搜索、筛选（来源 / 时间 / 标签）、多选；下面是网格；右边一张详情浮卡。
// 主区不到 900px 宽时，详情改成盖在网格右边的浮卡，点了素材才出来（和下载页一样）。
// 功能和旧界面（ui/js/page-library.js、app-library.html）逐条对齐：分页读取、筛选和搜索、空库和没有匹配的说明、
// 文件不在了、详情（播放、胶片条、波形、信息、标签、在访达中显示、打开、复制来源链接、发给 AI、移除、移到废纸篓）、
// 转换 / 字幕 / 剪辑、多选后批量转换 / 拼接 / 加标签、后台任务的进度、#/library?asset= 和 ?search 跳转。
// 多选：点选、Shift 连选、按住拖动框选（library/marquee.ts）、全选（没读到的几页也算）；「只看文件不在了的」可以一次从素材库里清掉。
// 键盘：方向键换素材（不动画）、空格选上 / 取消（多选）、⌘A 全选、⌘⌫ 移到废纸篓（多选时选中的一起，issue #21）、⌘F 搜索、Esc 退出多选或收起详情、Shift F10 右键菜单。
import { Album02Icon, ArrowDown01Icon, CheckmarkSquare02Icon, Search01Icon, Cancel01Icon, Download04Icon, SparklesIcon, FolderLibraryIcon, Tag01Icon, Settings02Icon, GitMergeIcon } from "@hugeicons/core-free-icons";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { Button } from "@/components/ui/button";
import { ContextMenu } from "@/components/ui/context-menu";
import { AlertDialog } from "@/components/ui/dialog";
import { DropdownMenu, type DropdownMenuItem } from "@/components/ui/dropdown-menu";
import { EmptyState } from "@/components/ui/empty-state";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { TextField } from "@/components/ui/text-field";
import { Tooltip } from "@/components/ui/tooltip";
import { t, tAny } from "@/i18n";
import { errText } from "@/lib/bridge";
import { home } from "@/lib/format";
import { useDelayed, useWideEnough } from "@/lib/hooks";
import { notify } from "@/lib/notify";
import { isMac, modKey } from "@/lib/os";
import { getPref, setPref } from "@/lib/prefs";
import { clearParams, go, useRoute } from "@/lib/route";
import { onEvent, setState, useApp } from "@/lib/store";
import { Icon, SiteIcon, TipIcon } from "@/parts";
import { Topbar } from "@/shell/Topbar";
import { moveToTrash, openFile, removeFromLibrary, removeMissing, TRASH, trash, trashMany, useOps } from "./library/act";
// D2 网页版：删除前的确认换一句说法
import { WEB } from "@/web/env";
import { serverPath } from "@/web/MainParts";
import { BatchBar } from "./library/Batch";
import { allMatching, fetchAsset, knownAsset, useHidden, useLibrary } from "./library/data";
import { CueHits } from "./library/CueHits";
import { FrameHits } from "./library/FrameHits";
import { useMarquee } from "./library/marquee";
import type { SideTab } from "./library/player/Side";
import { Workspace, type BigMode } from "./library/player/Workspace";
import { Detail } from "./library/Detail";
import { GridSkeleton, Tile } from "./library/Grid";
import { assetMenu, type Tool } from "./library/menu";
import { clearAiTags, fileRest } from "./library/categories";
import { OrganizeDialog, type OrganizeMode } from "./library/Organize";
// 加入 Apple Music 的弹窗（只在 Mac 版桌面端有入口，work/apple-music/PLAN.md 1.1）
import { MusicDialog } from "./library/MusicDialog";
import { canMusic, openMusic } from "./library/music";
import { openSettingsAt } from "@/shell/actions";
import { anyFilter, DAYS, emptyText, extraFilters, filterLabel, gridColumns, isMedia, NO_FILTERS, siteKeyOf, type Asset, type Filters, type KindFilter } from "./library/model";
import "./library/library.css";
import "./library/search.css";

const EASE = [0.23, 1, 0.32, 1] as const;

/** 移到废纸篓的键：macOS ⌘⌫；Windows、Linux 照文件管理器的习惯，单按 Delete 也是（Ctrl+Delete、Ctrl+Backspace 也认） */
const isTrashKey = (e: { key: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean; shiftKey: boolean }) =>
  ((e.key === "Backspace" || e.key === "Delete") && modKey(e)) || (!isMac && e.key === "Delete" && !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey);

/** 回到素材库时还是上次的筛选和搜索（只在这次打开 Captae 期间记住） */
let lastFilters: Filters = NO_FILTERS;

export function Library() {
  const route = useRoute();
  const tasks = useApp((s) => s.tasks);
  const ops = useOps();
  const hidden = useHidden();
  const reduce = useReducedMotion();

  const [filters, setFilters] = useState<Filters>(lastFilters);
  const [qText, setQText] = useState(lastFilters.q);
  const lib = useLibrary(filters);

  const [selId, setSelId] = useState<number | null>(() => getPref<number | null>("libSel", null));
  /** 选中的素材不在当前列表里（跳转过来、被筛掉、在后面的页）：单独问来的那一条 */
  const [extra, setExtra] = useState<Asset | null>(null);
  /** 这次换选中是键盘触发的：详情直接换，不淡入淡出（配方 e2） */
  const [instant, setInstant] = useState(false);
  const [sheet, setSheet] = useState(false);
  // 搜台词时点了一句：详情里的播放器从那一秒开始播
  const [seek, setSeek] = useState<{ id: number; at: number; n: number } | null>(null);
  // 字幕里搜到了几句：网格是空的、字幕里搜到了时不说「没有找到」
  const [cueN, setCueN] = useState(0);
  // 画面相近的搜到了几张；busy = 那一组的位置上有一行状态（模型没下、正在下、还在一条条看）
  const [frameN, setFrameN] = useState(0);
  const [frameBusy, setFrameBusy] = useState(false);
  const onFrames = useCallback((n: number, busy: boolean) => {
    setFrameN(n);
    setFrameBusy(busy);
  }, []);
  /** 搜索时标题和标签那一组先只列两行，点「显示全部」才全列出来 */
  const [allTitles, setAllTitles] = useState(false);
  const [cols, setCols] = useState(3);
  /** 放大后的预览（1.0）：哪一条、预览还是剪辑、右边看片段还是逐句、从第几秒开始。layer = 另一种版式（主区里盖一层，对照用） */
  const [big, setBig] = useState<{ id: number; mode: BigMode; tab: SideTab; at?: number; layer?: boolean } | null>(null);
  const [tool, setToolState] = useState<Tool>(() => getPref<Tool>("libTool", "convert"));
  /** 从菜单里点了某个处理：详情里「处理」那一节收着也要打开 */
  const [toolBump, setToolBump] = useState(0);
  const [picked, setPicked] = useState<number[]>([]);
  /** 最近一次选上 / 取消是键盘做的（空格、⌘A、Shift+方向键）：勾直接出现，不放大淡入 */
  const [kbdPick, setKbdPick] = useState(false);
  const [selectMode, setSelectMode] = useState(false);
  const [trashing, setTrashing] = useState<Asset | null>(null);
  /** 多选以后一起移到废纸篓：确认弹窗里的这一批（issue #21） */
  const [trashingMany, setTrashingMany] = useState<Asset[] | null>(null);
  /** 打开多选「移到废纸篓」的确认。文件可能在 Captae 外面被删了、网格里那份还没刷新：先按编号重读一遍（本机调用，几百条也很快），
   *  确认框里「其中 N 项的文件已经不在了」才算得对（2026-12-18 Devin macOS 实测：终端里删掉的那条，这一句没出来）。重读不到的照原来的。
   *  全选能一下选上几千条：多了就整库一页一页地读，不一条一条问 */
  const askTrashMany = useCallback((L: Asset[]) => {
    if (!L.length) return;
    const fresh = L.length > 300 ? allMatching(NO_FILTERS).then((all) => new Map(all.map((a) => [a.id, a]))).then((m) => L.map((a) => m.get(a.id) ?? a)) : Promise.all(L.map((a) => fetchAsset(a.id).then((x) => x ?? a)));
    void fresh.catch(() => L).then(setTrashingMany);
  }, []);
  /** 「用 AI 整理」/「管理分类」弹窗 */
  const [org, setOrg] = useState<OrganizeMode | null>(null);
  const lastOrg = useRef<OrganizeMode>("organize");
  if (org) lastOrg.current = org;
  const cats = useApp((s) => s.categories);
  const uncategorized = useApp((s) => s.uncategorized);
  const [hintOff, setHintOff] = useState(() => getPref<boolean>("orgHintOff", false));

  const mainRef = useRef<HTMLElement>(null);
  const colRef = useRef<HTMLDivElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  /** 框选的那个框 */
  const boxRef = useRef<HTMLDivElement>(null);
  /** Shift 点选的起点 */
  const anchor = useRef<number | null>(null);
  /** 选中以后要滚到它（跳转过来的）；scrollTick 让同一页里再跳一次时也会滚 */
  const scrollTo = useRef<number | null>(null);
  const [scrollTick, setScrollTick] = useState(0);

  // 搜索：打字时只改输入框，停 200ms 再查（和旧界面一样）
  useEffect(() => {
    const timer = setTimeout(() => setFilters((f) => (f.q === qText ? f : { ...f, q: qText })), 200);
    return () => clearTimeout(timer);
  }, [qText]);
  useEffect(() => {
    lastFilters = filters;
    // 侧栏据此标出选中的分类
    setState({ libCat: filters.cat });
  }, [filters]);
  useEffect(() => () => setState({ libCat: "" }), []);
  // 按着的分类被删掉了：回到全部
  useEffect(() => {
    if (filters.cat && filters.cat !== "none" && cats.length >= 0 && !cats.some((c) => String(c.id) === filters.cat)) {
      const t0 = setTimeout(() => setFilters((f) => (f.cat && f.cat !== "none" && !cats.some((c) => String(c.id) === f.cat) ? { ...f, cat: "" } : f)), 300);
      return () => clearTimeout(t0);
    }
  }, [cats, filters.cat]);

  const items = useMemo(() => lib.items.filter((a) => !hidden.has(a.id)), [lib.items, hidden]);
  // 后面还有：底下那一行「正在读取更多」等 300ms 才出现、文字扫光（配方 m）；位置先留着，出现时列表不跳
  const hasMore = lib.loaded && !lib.done && items.length > 0;
  const moreSlow = useDelayed(hasMore, 300);
  // 藏起来（等着真删、还能撤销）的那几条不算数；真删以后列表刷新、它已经不在 lib.items 里了，也就不会多减一次
  const hiddenInList = lib.items.length - items.length;
  const total = Math.max(0, lib.total - hiddenInList);
  const all = Math.max(0, lib.all - hiddenInList);

  /** 正在单独问的那一条：问到之前详情先留着上一条，不闪一下第一条 */
  const [fetching, setFetching] = useState<number | null>(null);
  const prevSel = useRef<Asset | null>(null);
  const inList = items.find((a) => a.id === selId);
  const selected: Asset | null =
    inList ?? (extra && extra.id === selId && !hidden.has(extra.id) ? extra : null) ?? (fetching != null && fetching === selId ? prevSel.current : lib.loaded ? (items[0] ?? null) : null);
  prevSel.current = selected;
  const selecting = selectMode || picked.length > 0;
  const pickedAssets = useMemo(() => {
    const m = new Map(items.map((a) => [a.id, a]));
    return picked.map((id) => m.get(id) ?? knownAsset(id)).filter(Boolean) as Asset[];
  }, [picked, items]);
  /** 素材 → 多选的第几个（1 开始） */
  const pickNo = useMemo(() => new Map(picked.map((id, i) => [id, i + 1])), [picked]);
  /** 「全选」已经把没读到的几页也选上了，是按这份筛选条件选的 */
  const [allOf, setAllOf] = useState<Filters | null>(null);
  /** 符合筛选条件的全都选上了。还有没读到的页时光看张数不行：换过筛选的话，选中的里有不符合现在条件的 */
  const allPicked = lib.loaded && !lib.resetting && items.length > 0 && items.every((a) => pickNo.has(a.id)) && (lib.done || (allOf === filters && picked.length >= total));

  // 主区 900px 以上才把详情放在右边一列（和下载页同一个分界）；窄了改成点开才出来的浮卡
  const wide = useWideEnough(mainRef, 900, [], () => innerWidth - 16 - (innerWidth <= 760 || getPref("sideOff", false) ? 0 : 244) >= 900);

  // 回调里要拿到最新的列表和状态，又不想每次都换函数（卡片是 memo 的）
  const live = useRef({ items, selected, selecting, picked, pickedAssets, wide, filters, done: lib.done, resetting: lib.resetting });
  live.current = { items, selected, selecting, picked, pickedAssets, wide, filters, done: lib.done, resetting: lib.resetting };

  /* ---------------- 选中 ---------------- */

  /** how：mouse 点的（详情淡入淡出，窄窗口打开浮卡）；key 回车（不动画，打开浮卡）；nav 方向键（不动画，浮卡开关不变） */
  const select = useCallback((id: number, how: "mouse" | "key" | "nav" = "mouse") => {
    setSelId(id);
    setPref("libSel", id);
    setInstant(how !== "mouse");
    if (how !== "nav") setSheet(true);
  }, []);

  /** 单独问一条（不在当前列表里的） */
  const fetchOne = useCallback((id: number, loud: boolean) => {
    setFetching(id);
    fetchAsset(id).then((a) => {
      setFetching((f) => (f === id ? null : f));
      if (a) setExtra(a);
      else if (loud) notify(t("找不到这个素材"), t("可能已经从素材库里移除了"));
    });
  }, []);

  /** 按 id 选中（跳转、「原素材」、提示条上的「查看」）：列表里没有就单独问一次 */
  const selectById = useCallback(
    (id: number) => {
      select(id);
      scrollTo.current = id;
      setScrollTick((n) => n + 1);
      if (!live.current.items.some((a) => a.id === id)) fetchOne(id, true);
    },
    [select, fetchOne],
  );

  // 打开素材库时，上次选的那一条不在第一页里：问一次；问不到就算了（选第一条）。只在刚打开时做——
  // 之后换了筛选、搜索，选中的不在结果里就换成结果的第一条，不再单独去问（访达、照片也是这样）
  const restored = useRef(false);
  useEffect(() => {
    if (!lib.loaded || restored.current) return;
    restored.current = true;
    if (selId != null && !inList && !(extra && extra.id === selId) && fetching !== selId) fetchOne(selId, false);
  }, [lib.loaded, selId, inList, extra, fetching, fetchOne]);

  // 单独问来的那一条，素材库变了也要跟着刷新（标签改了、文件没了）
  useEffect(
    () =>
      onEvent("library", () => {
        const x = live.current.selected;
        if (x && !live.current.items.some((a) => a.id === x.id)) fetchAsset(x.id).then((a) => a && setExtra(a));
      }),
    [],
  );

  // 选中的滚进可视区（跳转过来时）；只在需要时滚。它不在已经读到的几页里就算了——
  // 不能留着等，否则用户往下翻、读到它那一页时会突然跳过去
  useEffect(() => {
    const id = scrollTo.current;
    if (id == null || !lib.loaded) return;
    scrollTo.current = null;
    if (items.some((a) => a.id === id)) requestAnimationFrame(() => gridRef.current?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.scrollIntoView({ block: "nearest" }));
  }, [items, lib.loaded, scrollTick]);

  /* ---------------- 跳转参数：?asset=<id>（下载完成的提示条、下载页、插件）、?search（侧栏搜索、⌘K） ---------------- */

  useEffect(() => {
    if (route.page !== "library") return;
    const p = route.params;
    let used = false;
    const id = Number(p.get("asset"));
    if (p.has("asset") && id) {
      used = true;
      selectById(id);
      // ?tool=subtitle|convert|trim：顺便打开详情里「处理」的那一页（下载页完成那一行的「生成字幕」）
      const tl = p.get("tool");
      if (tl === "subtitle" || tl === "convert" || tl === "trim") {
        setTool(tl);
        setToolBump((n) => n + 1);
      }
      // ?then=music：选中以后打开「加入 Apple Music」（浏览器插件的「在 Captae 里重试」，PLAN 2.9）
      if (p.get("then") === "music") {
        const a = knownAsset(id);
        if (a && canMusic(a)) openMusic(a);
        else fetchAsset(id).then((x) => x && canMusic(x) && openMusic(x));
      }
      // ?view=big：直接放大（&mode=edit 进剪辑，&tab=lines 逐句，&at=40 从第 40 秒，&as=layer 另一种版式）
      if (p.get("view") === "big") setBig({ id, mode: p.get("mode") === "edit" ? "edit" : "view", tab: p.get("tab") === "lines" ? "lines" : "segs", at: p.has("at") ? Number(p.get("at")) : undefined, layer: p.get("as") === "layer" });
      else setBig(null);
    }
    // ?org=manage（侧栏「分类」旁边的「管理」）/ organize
    if (p.has("org")) {
      used = true;
      setOrg(p.get("org") === "manage" ? "manage" : "organize");
    }
    // ?cat=<id> / none / 空（侧栏点了某个分类、「未分类」、或者「素材库」本身）
    if (p.has("cat")) {
      used = true;
      const c = p.get("cat") ?? "";
      setFilters((f) => (f.cat === c ? f : { ...f, cat: c }));
    }
    if (p.has("search")) {
      used = true;
      requestAnimationFrame(() => {
        searchRef.current?.focus();
        searchRef.current?.select();
      });
    }
    if (used) clearParams();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- setTool 是稳定的回调，写在后面
  }, [route, selectById]);

  /* ---------------- 翻页：滚到底附近要下一页；一页不够一屏时接着要 ---------------- */

  const fill = useCallback(() => {
    const el = colRef.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 600) lib.loadMore();
  }, [lib.loadMore]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (lib.loaded && !lib.done) requestAnimationFrame(fill);
    // 看 lib.items：全选以后一起移走，读到的几页可能全藏着，网格里的张数不变，也要接着往后读
  }, [lib.loaded, lib.done, items.length, lib.items.length, fill]);

  // 换了筛选条件：回到顶上
  const fkey = JSON.stringify(filters);
  const firstKey = useRef(fkey);
  useEffect(() => {
    if (fkey === firstKey.current) return;
    firstKey.current = fkey;
    colRef.current?.scrollTo({ top: 0 });
    setAllTitles(false);
    // 单独问来的那一条（跳转过来的）不再留着：选中的不在新结果里就换成第一条
    setExtra(null);
  }, [fkey]);

  /* ---------------- 多选 ---------------- */

  const togglePick = useCallback((id: number, kbd = false) => {
    setKbdPick(kbd);
    setPicked((L) => (L.includes(id) ? L.filter((x) => x !== id) : [...L, id]));
  }, []);
  const clearPicks = useCallback(() => {
    setPicked([]);
    setSelectMode(false);
  }, []);

  const onPick = useCallback((a: Asset) => togglePick(a.id), [togglePick]);
  /** 全选：符合筛选条件的全部，不只是已经读到的几页。读到的马上选上，后面几页读回来再加（这期间又点过别的、换了筛选就不加了）。
   *  刚换了筛选、新的还没回来时，网格里还是上一次的，不拿来选，等新的回来一起选 */
  const pickAll = useCallback((kbd = false) => {
    const L = live.current;
    const first = L.resetting ? L.picked : L.items.map((a) => a.id);
    setKbdPick(kbd);
    setPicked(first);
    setAllOf(null);
    if (L.done && !L.resetting) return;
    allMatching(L.filters).then(
      (all) => {
        // 这期间改了选中的、换了筛选：不加了
        if (live.current.picked !== first || live.current.filters !== L.filters) return;
        setPicked(all.map((a) => a.id));
        setAllOf(L.filters);
      },
      (e) => notify(t("素材库没有读出来"), errText(e)),
    );
  }, []);
  const onMarquee = useMarquee(colRef, gridRef, boxRef, {
    selecting: () => live.current.selecting,
    picked: () => live.current.picked,
    setPicked: (ids) => {
      setKbdPick(false);
      setPicked(ids);
    },
  });

  const onPress = useCallback(
    (a: Asset, e: MouseEvent) => {
      const L = live.current;
      if (e.shiftKey && anchor.current != null) {
        // Shift 点：从上次点的到这一个，全部选上
        const i = L.items.findIndex((x) => x.id === anchor.current);
        const j = L.items.findIndex((x) => x.id === a.id);
        if (i >= 0 && j >= 0) {
          const range = L.items.slice(Math.min(i, j), Math.max(i, j) + 1).map((x) => x.id);
          setKbdPick(false);
          setPicked((P) => [...P, ...range.filter((id) => !P.includes(id))]);
          return;
        }
      }
      anchor.current = a.id;
      if (modKey(e) || L.selecting) togglePick(a.id);
      else select(a.id);
    },
    [select, togglePick],
  );

  /** 双击：用默认程序打开（访达也是这样）；多选的时候双击只是选两下，不打开 */
  const onOpen = useCallback((a: Asset) => {
    if (!live.current.selecting) openFile(a);
  }, []);

  /* ---------------- 键盘（网格里） ---------------- */

  const onTileKey = useCallback(
    (a: Asset, e: KeyboardEvent<HTMLDivElement>) => {
      if (e.target !== e.currentTarget) return;
      const L = live.current;
      const i = L.items.findIndex((x) => x.id === a.id);
      const cols = gridColumns(gridRef.current);
      const step: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols };
      let next: number | null = null;
      if (e.key in step) next = Math.max(0, Math.min(L.items.length - 1, i + step[e.key]));
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = L.items.length - 1;
      if (next != null) {
        e.preventDefault();
        const b = L.items[next];
        if (!b) return;
        // 键盘换选中：即时，不做任何动画（配方 1.10）；Shift+方向键顺手选上（多选）
        if (e.shiftKey) {
          setKbdPick(true);
          setPicked((P) => (P.includes(b.id) ? P : [...P, b.id]));
        }
        select(b.id, "nav");
        requestAnimationFrame(() => gridRef.current?.querySelector<HTMLElement>(`[data-id="${b.id}"]`)?.focus());
        return;
      }
      if (e.key === " ") {
        e.preventDefault();
        togglePick(a.id, true);
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (L.selecting) togglePick(a.id, true);
        else select(a.id, "key");
      } else if (isTrashKey(e)) {
        // macOS ⌘⌫；Windows、Linux 照文件管理器的习惯，单按 Delete 也是移到回收站（都先弹确认）
        e.preventDefault();
        // 多选着、选了东西：选中的一起（不只是焦点所在的这一张；访达也是这样）
        if (L.selecting && L.pickedAssets.length) askTrashMany(L.pickedAssets);
        else if (a.exists) setTrashing(a);
        else askRemove(a);
      }
    },
    [select, togglePick], // eslint-disable-line react-hooks/exhaustive-deps
  );

  // 页面级的快捷键：⌘F 搜索、⌘A 全选（Windows、Linux 是 Ctrl，lib/os.ts 的 modKey）、Esc 退出多选 / 收起浮卡
  useEffect(() => {
    const f = (e: globalThis.KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      const typing = !!el?.closest("input, textarea, select, [contenteditable]");
      const inLayer = !!el?.closest("dialog, [popover], [role=menu]");
      if (modKey(e) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      } else if (modKey(e) && e.key.toLowerCase() === "a" && !typing && !inLayer) {
        e.preventDefault();
        pickAll(true);
      } else if (isTrashKey(e) && !typing && !inLayer && !e.defaultPrevented && live.current.pickedAssets.length) {
        // 多选时焦点不在网格里（刚点了工具条上的按钮、点了空白处）：选中的一起移到废纸篓。网格里按的在 onTileKey 里已经处理过（defaultPrevented）
        e.preventDefault();
        askTrashMany(live.current.pickedAssets);
      } else if (e.key === "Escape" && !typing && !inLayer && !e.defaultPrevented) {
        if (live.current.picked.length || selectMode) clearPicks();
        else if (!live.current.wide) setSheet(false);
      }
    };
    addEventListener("keydown", f);
    return () => removeEventListener("keydown", f);
  }, [selectMode, clearPicks, pickAll]);

  /* ---------------- 移除、移到废纸篓 ---------------- */

  /** 选中的那一条要被藏起来了：先换到下一条（和旧界面一样，下一条没有就上一条） */
  const stepAway = useCallback(
    (a: Asset) => {
      const L = live.current.items;
      const k = L.findIndex((x) => x.id === a.id);
      setPicked((P) => P.filter((id) => id !== a.id));
      if (live.current.selected?.id !== a.id) return;
      const next = L[k + 1] ?? L[k - 1];
      if (next) select(next.id, "nav");
      else setSheet(false);
    },
    [select],
  );
  const askRemove = useCallback(
    (a: Asset) => {
      stepAway(a);
      removeFromLibrary(a, () => select(a.id));
    },
    [stepAway, select],
  );
  const askTrash = useCallback((a: Asset) => setTrashing(a), []);
  const lastTrash = useRef<Asset | null>(null);
  if (trashing) lastTrash.current = trashing;
  const tj = lastTrash.current;
  // 弹窗关掉时内容还要留到退场画完
  const lastTrashMany = useRef<Asset[]>([]);
  if (trashingMany) lastTrashMany.current = trashingMany;
  const tm = lastTrashMany.current;
  const tmGone = tm.filter((a) => !a.exists).length;
  /** 这一批的文件全都不在了：只是从素材库里去掉记录，确认框不提废纸篓 */
  const tmAllGone = tm.length > 0 && tmGone === tm.length;
  /** 多选的一批确认了：退出多选；选中的（详情里那一条）也在这一批里时，换到这一批以外最近的一条。撤销时选中的原样选回来 */
  const confirmTrashMany = useCallback(() => {
    const L = lastTrashMany.current;
    if (!L.length) return;
    const ids = new Set(L.map((a) => a.id));
    const all = live.current.items;
    const sel = live.current.selected;
    if (sel && ids.has(sel.id)) {
      const k = all.findIndex((x) => x.id === sel.id);
      const next = all.slice(k + 1).find((x) => !ids.has(x.id)) ?? all.slice(0, Math.max(0, k)).reverse().find((x) => !ids.has(x.id));
      if (next) select(next.id, "nav");
      else setSheet(false);
    }
    // 没在多选（点的是「全部从素材库移除」）时撤销只是放回来，不进多选
    const back = live.current.picked;
    clearPicks();
    // 和确认框里说的是同一件事：说了「不会删文件」的，走只去记录的那条命令
    (L.every((a) => !a.exists) ? removeMissing : trashMany)(L, () => {
      setKbdPick(false);
      setPicked(back);
    });
  }, [select, clearPicks]);

  /* ---------------- 处理：右键菜单里点「转换…」之类 ---------------- */

  const setTool = useCallback((tl: Tool) => {
    setToolState(tl);
    setPref("libTool", tl);
    setPref("lsec:tools", true);
  }, []);
  const openTool = useCallback(
    (a: Asset, tl: Tool) => {
      select(a.id);
      setTool(tl);
      setToolBump((n) => n + 1);
    },
    [select, setTool],
  );

  /* ---------------- 进度：后台任务（转换、字幕……，包括 AI 助手发起的）按素材画在卡片上 ---------------- */

  const progressOf = useMemo(() => {
    const m = new Map<number, number>();
    for (const task of Object.values(tasks)) if (task.st === "run" && task.assetId != null) m.set(task.assetId, Math.max(m.get(task.assetId) ?? 0, task.pct));
    for (const [k, op] of Object.entries(ops)) {
      const id = Number(k.split(":")[0]);
      if (op.st === "queued" && !m.has(id)) m.set(id, -1);
      if (op.st === "run" && !m.has(id)) m.set(id, op.p);
    }
    return m;
  }, [tasks, ops]);

  /* ---------------- 顶栏 ---------------- */

  const catTitle = filters.cat === "none" ? t("未分类") : filters.cat ? (cats.find((c) => String(c.id) === filters.cat)?.name ?? "") : "";
  const setF = (patch: Partial<Filters>) => setFilters((f) => ({ ...f, ...patch }));
  const clearFilters = () => {
    setQText("");
    // 正在看某个分类时，「清除筛选和搜索」不把分类也清掉（分类是侧栏选的，回到「素材库」才是全部）
    setFilters((f) => ({ ...NO_FILTERS, cat: f.cat }));
  };
  /** 只看文件已经不在了的（详情里那句说明旁边的入口）：别的筛选都放开，看到的是全部 */
  const showGone = useCallback(() => {
    setQText("");
    setFilters({ ...NO_FILTERS, gone: true });
  }, []);
  /** 一次清掉现在筛出来的全部失效素材：先确认 */
  const clearGone = () => {
    allMatching(filters).then(
      (L) => L.length && live.current.filters === filters && setTrashingMany(L),
      (e) => notify(t("素材库没有读出来"), errText(e)),
    );
  };
  const sub = !lib.loaded ? "" : anyFilter(filters) ? t("{total} / {n}项", { total, n: all }) : t("{n}项", { n: all });

  // 站点名是存下来的中文原文（「哔哩哔哩」「本地」），显示时 tAny；筛选条件里照旧存原文
  const filterItems: DropdownMenuItem[] = useMemo(() => {
    const top = lib.sites.slice(0, 7);
    const rest = lib.sites.slice(7);
    const siteItem = ([s, n]: [string, number]): DropdownMenuItem => ({
      label: tAny(s),
      description: t("{n}项", { n }),
      logo: <SiteIcon site={siteKeyOf(s)} size={14} />,
      checked: filters.site === s,
      onSelect: () => setF({ site: filters.site === s ? "" : s }),
    });
    const L: DropdownMenuItem[] = [{ label: t("全部来源"), checked: !filters.site, onSelect: () => setF({ site: "" }) }, ...top.map(siteItem)];
    if (rest.length) L.push({ label: t("更多来源"), description: rest.some(([s]) => s === filters.site) ? tAny(filters.site) : undefined, submenu: rest.map(siteItem) });
    DAYS.forEach((d, i) => L.push({ label: t(d.label), divider: i === 0, checked: filters.days === d.v, onSelect: () => setF({ days: d.v }) }));
    L.push({ label: t("只看文件不在了的"), divider: true, checked: filters.gone, onSelect: () => setF({ gone: !filters.gone }) });
    if (lib.tags.length)
      L.push({
        label: t("标签"),
        description: filters.tag || t("全部"),
        divider: true,
        submenu: [
          { label: t("全部标签"), checked: !filters.tag, onSelect: () => setF({ tag: "" }) },
          ...lib.tags.slice(0, 40).map(([tag, n]) => ({ label: tag, description: t("{n}项", { n }), checked: filters.tag === tag, onSelect: () => setF({ tag }) })),
        ],
      });
    if (cats.length)
      L.push({
        label: t("分类"),
        description: catTitle || t("全部"),
        divider: !lib.tags.length,
        submenu: [
          { label: t("全部分类"), checked: !filters.cat, onSelect: () => setF({ cat: "" }) },
          ...cats.map((c) => ({ label: c.name, description: t("{n}项", { n: c.count }), checked: filters.cat === String(c.id), onSelect: () => setF({ cat: String(c.id) }) })),
          { label: t("未分类"), description: t("{n}项", { n: uncategorized }), divider: true, checked: filters.cat === "none", onSelect: () => setF({ cat: "none" }) },
        ],
      });
    if (extraFilters(filters)) L.push({ label: t("清除筛选"), icon: Cancel01Icon, divider: true, onSelect: () => setF({ site: "", days: 0, tag: "", gone: false }) });
    return L;
  }, [lib.sites, lib.tags, filters, cats, uncategorized, catTitle]); // eslint-disable-line react-hooks/exhaustive-deps

  // 「用 AI 整理」的菜单（已经有分类时）；还没有分类时按钮直接打开整理
  const orgItems: DropdownMenuItem[] = [
    { label: t("给未分类的归类"), icon: FolderLibraryIcon, description: uncategorized ? t("{n}项", { n: uncategorized }) : undefined, disabled: !uncategorized, onSelect: () => void fileRest() },
    { label: t("重新整理…"), icon: SparklesIcon, onSelect: () => setOrg("organize") },
    { label: t("管理分类…"), icon: GitMergeIcon, onSelect: () => setOrg("manage") },
    { label: t("清除 AI 加的标签"), icon: Tag01Icon, divider: true, onSelect: () => void clearAiTags() },
    { label: t("AI 模型设置…"), icon: Settings02Icon, onSelect: () => openSettingsAt("ai") },
  ];

  const topbar = (
    <Topbar
      title={catTitle || t("素材库")}
      sub={sub}
      fit
      fitKey={`${filterLabel(filters)}|${cats.length ? 1 : 0}`}
      mid={
        <SegmentedControl
          aria-label={t("素材类型")}
          size="sm"
          value={filters.kind || "all"}
          onChange={(v) => setF({ kind: (v === "all" ? "" : v) as KindFilter })}
          options={[
            { value: "all", label: t("全部") },
            { value: "video", label: t("视频§顶栏按类型筛选的分段控件") },
            { value: "audio", label: t("音频§顶栏按类型筛选的分段控件") },
            { value: "image", label: t("图片§顶栏按类型筛选的分段控件") },
            { value: "web", label: t("网页§顶栏按类型筛选的分段控件") },
          ]}
        />
      }
      end={
        <>
          <TextField
            ref={searchRef}
            size="sm"
            type="search"
            aria-label={t("搜索素材")}
            placeholder={t("搜标题、标签、字幕里的话")}
            prefix={<Icon icon={Search01Icon} size={15} />}
            className="cp-libsearch lib-search"
            value={qText}
            clearable
            onChange={(e) => setQText(e.target.value)}
            onKeyDown={(e) => {
              // 搜索框里按 ↓：到网格里第一张
              if (e.key === "ArrowDown" && items.length) {
                e.preventDefault();
                const id = live.current.selected?.id ?? items[0].id;
                gridRef.current?.querySelector<HTMLElement>(`[data-id="${id}"]`)?.focus();
              }
            }}
          />
          <DropdownMenu
            align="end"
            aria-label={t("筛选素材")}
            items={filterItems}
            trigger={({ triggerProps }) => (
              <Button variant="ghost" size="sm" className="lib-filter" data-on={extraFilters(filters) || undefined} iconRight={<Icon icon={ArrowDown01Icon} size={14} />} {...triggerProps}>
                {filterLabel(filters)}
              </Button>
            )}
          />
          {cats.length ? (
            <DropdownMenu
              align="end"
              aria-label={t("用 AI 整理")}
              items={orgItems}
              trigger={({ triggerProps }) => (
                <Tooltip content={t("用 AI 整理")}>
                  <button className="cp-round lib-org" aria-label={t("用 AI 整理")} {...triggerProps}>
                    <Icon icon={SparklesIcon} size={16} />
                  </button>
                </Tooltip>
              )}
            />
          ) : (
            <Tooltip content={t("用 AI 整理：按内容分好类")}>
              <button className="cp-round lib-org" aria-label={t("用 AI 整理")} onClick={() => setOrg("organize")}>
                <Icon icon={SparklesIcon} size={16} />
              </button>
            </Tooltip>
          )}
          <Tooltip content={selecting ? t("退出多选") : t("多选：批量转换、拼接、加标签、删除")}>
            <button
              className="cp-round lib-multi"
              aria-label={selecting ? t("退出多选") : t("多选")}
              aria-pressed={selecting}
              onClick={() => (selecting ? clearPicks() : setSelectMode(true))}
            >
              <Icon icon={CheckmarkSquare02Icon} size={16} />
            </button>
          </Tooltip>
        </>
      }
    />
  );

  /* ---------------- 网格 ---------------- */

  const numbered = picked.length > 1;
  // 搜索时：标题和标签搜到的这一组排最前（最确定的），先只列两行；后面是字幕里说到的、画面相近的
  const searching = !!filters.q.trim();
  useEffect(() => {
    if (searching) setCols(gridColumns(gridRef.current) || 3);
  }, [searching, items.length, wide]); // eslint-disable-line react-hooks/exhaustive-deps
  // 字幕、画面也搜到了：标题这一组只列一行，三组在一屏里都露头；只有标题搜到时照常全列
  const others = cueN > 0 || frameN > 0 || frameBusy;
  const capped = searching && others && !allTitles && items.length > cols;
  const shown = capped ? items.slice(0, cols) : items;
  const focusId = selected && items.some((a) => a.id === selected.id) ? selected.id : (items[0]?.id ?? null);
  const empty = emptyText(lib.all, filters);

  const grid = !lib.loaded ? (
    <GridSkeleton />
  ) : items.length ? (
    <ContextMenu
      aria-label={t("素材的操作")}
      onOpenChange={(open, el) => {
        // 右键点在哪一张上，就先选中哪一张（访达也是这样）
        const id = Number(el?.closest<HTMLElement>("[data-id]")?.dataset.id);
        if (open && id && !live.current.selecting) select(id);
      }}
      items={(el) => {
        const id = Number(el.closest<HTMLElement>("[data-id]")?.dataset.id);
        const a = live.current.items.find((x) => x.id === id);
        if (!a) return [];
        return assetMenu(a, { tool: openTool, pick: (x) => togglePick(x.id), picked: live.current.picked.includes(a.id), askTrash, askRemove });
      }}
    >
      <div ref={gridRef} className="cp-grid lib-grid" role="listbox" aria-label={t("素材")} aria-multiselectable={selecting} data-selecting={selecting || undefined} data-kbd={kbdPick || undefined}>
        {shown.map((a) => (
          <Tile
            key={a.id}
            a={a}
            selected={selecting ? pickNo.has(a.id) : selected?.id === a.id}
            pick={pickNo.get(a.id) ?? 0}
            numbered={numbered}
            progress={progressOf.get(a.id) ?? null}
            focusable={a.id === focusId}
            onPress={onPress}
            onPick={onPick}
            onOpen={onOpen}
            onKey={onTileKey}
          />
        ))}
      </div>
    </ContextMenu>
  ) : filters.q && (cueN > 0 || frameN > 0 || frameBusy) ? null : (
    <div className="cp-listempty">
      <EmptyState
        bare
        tall
        icon={lib.all || anyFilter(filters) ? Search01Icon : Album02Icon}
        title={empty.title}
        text={searching && !extraFilters(filters) && !filters.kind ? t("标题、标签、字幕里都没有这个词，画面里也没找到相近的。换个词试试") : empty.text}
        action={
          empty.clear ? (
            <Button variant="secondary" size="sm" className="cp-pill" onClick={clearFilters}>
              {t("清除筛选和搜索")}
            </Button>
          ) : !lib.all ? (
            <Button variant="secondary" size="sm" className="cp-pill" icon={<Icon icon={Download04Icon} size={14} />} onClick={() => go("downloads")}>
              {t("去下载")}
            </Button>
          ) : undefined
        }
      />
    </div>
  );

  const detail = (onClose?: () => void) =>
    selected && (
      <Detail
        a={selected}
        instant={instant}
        tool={isMedia(selected) ? tool : "convert"}
        onTool={setTool}
        onAskTrash={askTrash}
        onAskRemove={askRemove}
        onOpenAsset={selectById}
        onShowGone={filters.gone ? undefined : showGone}
        openTools={toolBump}
        onClose={onClose}
        seek={seek}
        onSeeked={() => setSeek(null)}
        onBig={(a, at, mode) => setBig({ id: a.id, mode: mode ?? "view", tab: "segs", at })}
      />
    );

  /** 点了搜索结果里的一句台词、一张小图：选中那条素材，右栏的小预览从那一秒播 */
  const playAt = useCallback(
    (a: Asset, at: number) => {
      selectById(a.id);
      setSheet(true);
      setSeek({ id: a.id, at, n: Date.now() });
    },
    [selectById],
  );

  const bigAsset = big && selected?.id === big.id ? selected : null;
  // 进放大后的预览时侧栏自动收起，出来时放回去（Window.tsx 读 bigView）；另一种对照用的版式（盖一层）不收
  const bigOn = !!(big && bigAsset && !big.layer);
  useEffect(() => {
    setState({ bigView: bigOn }, true);
  }, [bigOn]);
  useEffect(() => () => setState({ bigView: false }, true), []);
  const workspace = (w: boolean) =>
    big &&
    bigAsset && (
      <Workspace
        key={bigAsset.id}
        a={bigAsset}
        mode={big.mode}
        onMode={(mode) => setBig((b) => b && { ...b, mode })}
        tab={big.tab}
        onTab={(tab) => setBig((b) => b && { ...b, tab })}
        at={big.at}
        wide={w}
        onClose={() => setBig(null)}
      />
    );
  // 放大后的预览：主区换成这一页（素材库的筛选、搜索、滚到哪都留着，回来还在）
  if (big && bigAsset && !big.layer)
    return (
      <main ref={mainRef} className={`cp-main cp-lib ws-main${wide ? "" : " solo"}`}>
        {workspace(wide)}
      </main>
    );

  return (
    <main ref={mainRef} className={`cp-main cp-lib${wide && selected ? "" : " solo"}`}>
      {big && bigAsset && big.layer && (
        <div className="ws-layer">
          <div className={`ws-layer-card${wide ? "" : " solo"}`}>{workspace(wide)}</div>
        </div>
      )}
      <div className="cp-listwrap">
        <div className="cp-col lib-col" ref={colRef} onScroll={fill} onPointerDown={onMarquee} data-batch={selecting || undefined}>
          {topbar}
          <div ref={boxRef} className="lib-marquee" hidden aria-hidden />
          {lib.loaded && !cats.length && !hintOff && lib.all >= 8 && !filters.cat && !filters.gone && !searching && (
            <div className="cp-note lib-orghint">
              <Icon icon={SparklesIcon} size={16} />
              <div className="grow">
                {t("素材多了不好找？让 AI 按内容分好类")}
                <small>{t("用你自己的模型服务，分好以后可以改，新下载的会自动放进去")}</small>
              </div>
              <Button variant="secondary" size="sm" className="cp-pill" onClick={() => setOrg("organize")}>
                {t("用 AI 整理")}
              </Button>
              <TipIcon
                size="sm"
                variant="ghost"
                icon={Cancel01Icon}
                label={t("不再提示")}
                onClick={() => {
                  setHintOff(true);
                  setPref("orgHintOff", true);
                }}
              />
            </div>
          )}
          {filters.gone && lib.loaded && items.length > 0 && (
            <div className="cp-note lib-orghint">
              <div className="grow">
                {t("这{n}项的文件已经不在原来的地方了", { n: total })}
                <small>{t("可能被移走、改名或删掉了。文件在外置硬盘或网络盘上的，先把盘接上再看")}</small>
              </div>
              <Button variant="secondary" size="sm" className="cp-pill" onClick={clearGone}>
                {t("全部从素材库移除")}
              </Button>
            </div>
          )}
          {searching && lib.loaded && items.length > 0 && (
            <div className="lib-cues-head lib-sec-head">
              <span>
                {t("标题和标签里有「{q}」的", { q: filters.q.trim() })}
                <b>{t("{n}项", { n: total })}</b>
              </span>
            </div>
          )}
          {grid}
          {capped && (
            <button className="cp-link lib-cue-all lib-sec-all" onClick={() => setAllTitles(true)}>
              {t("显示全部{n}项", { n: total })}
            </button>
          )}
          {filters.q && (
            <CueHits
              q={filters.q}
              kind={filters.kind}
              onCount={setCueN}
              onOpen={(a) => {
                selectById(a.id);
                setSheet(true);
              }}
              // 点一句：在右栏的小预览里从那一秒播（和 0.5.0 一样，方便连着看几条结果）；要放大再点预览上的「放大」
              onPlay={playAt}
            />
          )}
          {filters.q && (
            <FrameHits
              q={filters.q}
              kind={filters.kind}
              onCount={onFrames}
              onOpen={(a) => {
                selectById(a.id);
                setSheet(true);
              }}
              onPlay={playAt}
            />
          )}
          {hasMore && (
            <div className="lib-more" aria-live="polite">
              {moreSlow && <ShimmerText className="cp-wait">{t("正在读取更多")}</ShimmerText>}
            </div>
          )}
        </div>
        <div className="lib-batch-wrap">
          <AnimatePresence>{selecting && <BatchBar key="batch" picked={pickedAssets} tags={lib.tags} allPicked={allPicked} onAll={() => (allPicked ? (setSelectMode(true), setPicked([])) : pickAll())} onClear={clearPicks} onDone={clearPicks} onTrash={() => askTrashMany(pickedAssets)} />}</AnimatePresence>
        </div>
      </div>

      {selected && wide && (
        <aside className="cp-detail" aria-label={t("素材详情")}>
          {detail()}
        </aside>
      )}
      {!wide && (
        <AnimatePresence>
          {sheet && selected && (
            // 窄窗口的详情浮卡：从右边滑进来 200ms ease-out-quart，收起 150ms（配方 e1，和下载页同样的数值）。
            // 打开的同时详情在画图、读波形，主线程忙：写成 transform 字符串走合成层（课程 04/02），不用 Motion 的 x；
            // 字符串 transform 不归 MotionConfig 管，减少动效时自己换成只淡入淡出
            <motion.aside
              key="sheet"
              className="cp-detail float"
              aria-label={t("素材详情")}
              initial={reduce ? { opacity: 0 } : { transform: "translateX(110%)", opacity: 0 }}
              animate={{ transform: "translateX(0%)", opacity: 1, transition: { duration: 0.2, ease: [0.165, 0.84, 0.44, 1] } }}
              exit={reduce ? { opacity: 0, transition: { duration: 0.15, ease: EASE } } : { transform: "translateX(110%)", opacity: 0, transition: { duration: 0.15, ease: EASE } }}
            >
              {detail(() => setSheet(false))}
            </motion.aside>
          )}
        </AnimatePresence>
      )}

      <OrganizeDialog open={!!org} mode={org ?? lastOrg.current} onClose={() => setOrg(null)} onMode={setOrg} />
      <MusicDialog />

      <AlertDialog
        className="cp"
        open={!!trashing}
        onOpenChange={(o) => !o && setTrashing(null)}
        title={WEB ? t("删除这个文件？") : t("把这个文件移到{trash}？", { trash: t(TRASH) })}
        description={tj?.title}
        confirmLabel={moveToTrash()}
        cancelLabel={t("先不删")}
        danger
        onConfirm={() => {
          const a = tj;
          if (!a) return;
          stepAway(a);
          trash(a, () => select(a.id));
        }}
      >
        <p className="cp-dlg-p">
          {WEB
            ? t("文件会从服务器上删掉，素材库里也不再显示。几秒内可以撤销；服务器上没有废纸篓，之后就找不回来了。")
            : t("文件会移到{trash}，素材库里也不再显示。几秒内可以撤销，之后想找回的话，可以去{trash}里拿。", { trash: t(TRASH) })}
          {tj && <span className="lib-dlg-path">{WEB ? serverPath(tj.path) : home(tj.path)}</span>}
        </p>
      </AlertDialog>

      {/* 多选以后一起移到废纸篓（issue #21）：确认一次，写清几项；文件已经不在了的只从素材库里去掉 */}
      <AlertDialog
        className="cp"
        open={!!trashingMany}
        onOpenChange={(o) => !o && setTrashingMany(null)}
        title={tmAllGone ? t("从素材库里移除这{n}项？", { n: tm.length }) : WEB ? t("删除选中的{n}项？", { n: tm.length }) : t("把选中的{n}项移到{trash}？", { n: tm.length, trash: t(TRASH) })}
        confirmLabel={tmAllGone ? t("从素材库移除") : moveToTrash()}
        cancelLabel={tmAllGone ? t("取消") : t("先不删")}
        danger
        onConfirm={confirmTrashMany}
      >
        <p className="cp-dlg-p">
          {tmAllGone
            ? t("它们的文件已经不在原来的地方了，这里只去掉素材库里的记录，不会删任何文件。几秒内可以撤销。文件在外置硬盘或网络盘上的，先不要移除，把盘接上就又能用了。")
            : WEB
            ? t("这些文件会从服务器上删掉，素材库里也不再显示。几秒内可以撤销；服务器上没有废纸篓，之后就找不回来了。")
            : t("这些文件会移到{trash}，素材库里也不再显示。几秒内可以撤销，之后想找回的话，可以去{trash}里拿。", { trash: t(TRASH) })}
          {/* 独立的一句，前面空一格和上一句隔开 */}
          {tmGone > 0 && !tmAllGone && " " + t("其中{n}项的文件已经不在了，只从素材库里去掉。", { n: tmGone })}
        </p>
      </AlertDialog>
    </main>
  );
}
