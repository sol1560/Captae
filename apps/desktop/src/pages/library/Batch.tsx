// 多选：网格底部浮着的工具条（磨砂玻璃）——已选几项、全选、转成 MP4、拼接、加标签、移到废纸篓（issue #21）、完成；以及拼接的确认弹窗。
// 工具条进出照课程 03/06 的工具栏：从下面 20px 浮上来 + 淡入，弹簧 0.3s、不回弹；退场原路回去。
// 工具条本身是磨砂玻璃，不给它加 blur 滤镜（filter 会让 backdrop-filter 失效，也不给 backdrop-filter 做动画，BRIEF-v2）。
import { ArrowDown01Icon, ArrowUp01Icon, CheckmarkSquare02Icon, Copy01Icon, Delete02Icon, Exchange01Icon, FolderLibraryIcon, GitMergeIcon, Tag01Icon } from "@hugeicons/core-free-icons";
import { motion, useReducedMotion } from "motion/react";
import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { DropdownMenu } from "@/components/ui/dropdown-menu";
import { Popover } from "@/components/ui/popover";
import { TextField } from "@/components/ui/text-field";
import { Tooltip } from "@/components/ui/tooltip";
import { t, tx } from "@/i18n";
import { COPY_FILES_TIP } from "@/lib/os";
import { fileSrc } from "@/lib/bridge";
import { clock } from "@/lib/format";
import { useApp } from "@/lib/store";
import { Icon, TipIcon } from "@/parts";
import { concat, convertMany, copyFiles, moveToTrash, tagMany } from "./act";
import { setCategoryMany } from "./categories";
import { concatable, concatInfo, isWeb, needMp4, type Asset } from "./model";

/** 用鼠标的才说「拖动框选」：触屏上拖是滚动 */
const MOUSE = matchMedia("(hover: hover) and (pointer: fine)").matches;

/** onTrash：选中的一起移到废纸篓（Library.tsx 先弹确认）；选中的文件全都不在了时是从素材库移除。
 *  allPicked：符合筛选条件的已经全选上了；onAll：全选 / 取消全选 */
export function BatchBar({ picked, tags, allPicked, onAll, onClear, onDone, onTrash }: { picked: Asset[]; tags: [string, number][]; allPicked: boolean; onAll: () => void; onClear: () => void; onDone: () => void; onTrash: () => void }) {
  const reduce = useReducedMotion();
  const cats = useApp((s) => s.categories);
  const [catOpen, setCatOpen] = useState(false);
  const [tagOpen, setTagOpen] = useState(false);
  const vids = concatable(picked);
  const toMp4 = needMp4(picked);
  const n = picked.length;
  const allGone = n > 0 && picked.every((a) => !a.exists);
  // 用字符串写 transform（硬件加速，课程 04/02）；减少动效时只淡入淡出
  const off = reduce ? { opacity: 0 } : { opacity: 0, transform: "translateY(20px)" };
  const bar = useRef<HTMLDivElement>(null);
  const hasCats = cats.length > 0;
  // 放不下时谁让位（docs/design/README.md 第 7 节）：按钮上的字不截。一档一档试——整条一行 → 去掉按钮上的小图标 → 折成两行。
  // 按内容量，不写死宽度（别的语言里按钮上的字比中文长得多）。标记直接打在元素上：量的时候要连着改几次，都在画出来之前（同 Topbar 的 fit）。
  // 跟着窗口宽度变的版式直接换，不做过渡（docs/MOTION.md 1.4，和顶栏换两行同一个取舍）
  useLayoutEffect(() => {
    const el = bar.current;
    const host = el?.parentElement;
    if (!el || !host) return;
    const fits = () => el.scrollWidth <= el.clientWidth + 1;
    const measure = () => {
      // 按钮换字（全选 ↔ 取消全选、移到回收站 ↔ 从素材库移除）时 affectUI 的宽度是从旧的慢慢变过去的，这时量到的是旧宽度，
      // 变完就伸到工具条外面去了：直接到新宽度，按最后的样子量
      for (const b of el.querySelectorAll(".ui-button")) for (const an of b.getAnimations()) if (an.effect instanceof KeyframeEffect && an.effect.getKeyframes().some((k) => "width" in k)) an.finish();
      el.removeAttribute("data-noicon");
      el.removeAttribute("data-wrap");
      if (fits()) return;
      el.setAttribute("data-noicon", "");
      if (fits()) return;
      el.setAttribute("data-wrap", "");
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(host);
    // 字体是后到的（Geist 随程序打包，异步加载）：到了以后宽度会变
    let live = true;
    void document.fonts?.ready.then(() => live && measure());
    return () => {
      live = false;
      ro.disconnect();
    };
  }, [n, hasCats, allPicked, allGone]);

  const startConvert = () => {
    const videos = picked.filter((a) => a.type === "video" && a.exists);
    // 两句独立的说明，各自翻译，中间按语言用「，」或「, 」隔开
    const notes = [
      picked.length - videos.length ? t("{n}项不是视频，跳过了", { n: picked.length - videos.length }) : "",
      videos.length - toMp4.length ? t("{n}个已经是 MP4", { n: videos.length - toMp4.length }) : "",
    ]
      .filter(Boolean)
      .join(t("，§两句说明之间的分隔"));
    convertMany(toMp4, notes);
    onDone();
  };

  return (
    <>
      <motion.div
        ref={bar}
        className="lib-batch"
        role="toolbar"
        aria-label={t("多选的操作")}
        initial={off}
        animate={{ opacity: 1, transform: "translateY(0px)" }}
        exit={off}
        transition={{ type: "spring", duration: 0.3, bounce: 0 }}
      >
        <span className="n" aria-live="polite">
          {n ? tx("已选 <b>{n}</b> 项", { n, b: (s) => <b className="num">{s}</b> }) : MOUSE ? t("点素材来选，也可以按住拖动框选") : t("点素材来选")}
        </span>
        <Button size="sm" variant="ghost" icon={<Icon icon={CheckmarkSquare02Icon} size={14} />} onClick={onAll}>
          {allPicked ? t("取消全选") : t("全选")}
        </Button>
        <Tooltip content={toMp4.length ? t("{n}个视频会一个接一个转", { n: toMp4.length }) : t("选中的视频都已经是 MP4")}>
          <Button size="sm" variant="ghost" icon={<Icon icon={Exchange01Icon} size={14} />} disabled={!toMp4.length} onClick={startConvert}>
            {t("转成 MP4")}
          </Button>
        </Tooltip>
        <Tooltip content={vids.length < 2 ? t("选两段以上的视频") : t("按选中的先后顺序拼成一个视频")}>
          <Button size="sm" variant="ghost" icon={<Icon icon={GitMergeIcon} size={14} />} disabled={vids.length < 2} onClick={() => setCatOpen(true)}>
            {t("拼接")}
          </Button>
        </Tooltip>
        <Tooltip content={t(COPY_FILES_TIP)}>
          <Button size="sm" variant="ghost" icon={<Icon icon={Copy01Icon} size={14} />} disabled={!picked.some((a) => a.exists && !isWeb(a))} onClick={() => copyFiles(picked.filter((a) => !isWeb(a)))}>
            {t("复制文件")}
          </Button>
        </Tooltip>
        <span className="lib-anchor">
          <Button size="sm" variant="ghost" icon={<Icon icon={Tag01Icon} size={14} />} disabled={!n} aria-haspopup="dialog" aria-expanded={tagOpen} onClick={() => setTagOpen((o) => !o)}>
            {t("加标签")}
          </Button>
          <TagPopover open={tagOpen} n={n} tags={tags} onClose={() => setTagOpen(false)} onPick={(tag) => tagMany(picked, tag).then((ok) => ok && onDone())} />
        </span>
        {cats.length > 0 && (
          <DropdownMenu
            side="top"
            aria-label={t("放进分类")}
            items={[
              ...cats.map((c) => ({ label: c.name, description: t("{n}项", { n: c.count }), onSelect: () => void setCategoryMany(picked.map((a) => a.id), c.id).then((ok) => ok && onDone()) })),
              { label: t("未分类"), divider: true, onSelect: () => void setCategoryMany(picked.map((a) => a.id), null).then((ok) => ok && onDone()) },
            ]}
            trigger={({ triggerProps }) => (
              <Button size="sm" variant="ghost" icon={<Icon icon={FolderLibraryIcon} size={14} />} disabled={!n} {...triggerProps}>
                {t("放进分类")}
              </Button>
            )}
          />
        )}
        {/* 和右键菜单里的「移到废纸篓」同一句（网页版是「删除」）、同一个图标；放在最后、分隔线前面，离常用的几样远一点 */}
        <Button size="sm" variant="ghost" icon={<Icon icon={Delete02Icon} size={14} />} disabled={!n} onClick={onTrash}>
          {allGone ? t("从素材库移除") : moveToTrash()}
        </Button>
        <span className="sep" aria-hidden />
        <Button size="sm" variant="secondary" className="cp-pill" onClick={onClear}>
          {t("完成")}
        </Button>
      </motion.div>
      <ConcatDialog
        open={catOpen}
        initial={vids}
        skipped={picked.length - vids.length}
        onClose={() => setCatOpen(false)}
        onGo={(L) => {
          setCatOpen(false);
          concat(L);
          onDone();
        }}
      />
    </>
  );
}

/** 给选中的几项加同一个标签：输入新的，或者点一个常用的 */
function TagPopover({ open, n, tags, onClose, onPick }: { open: boolean; n: number; tags: [string, number][]; onClose: () => void; onPick: (tag: string) => void }) {
  const [text, setText] = useState("");
  const go = (tag: string) => {
    if (!tag.trim()) return;
    onPick(tag.trim());
    setText("");
    onClose();
  };
  return (
    <Popover open={open} onClose={onClose} side="top" align="center" width={280} title={t("给{n}项加标签", { n })} className="cp lib-tagpop">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          go(text);
        }}
      >
        <TextField size="sm" aria-label={t("标签名")} placeholder={t("新标签，回车加上")} value={text} maxLength={24} onChange={(e) => setText(e.target.value)} />
      </form>
      {tags.length > 0 && (
        <div className="lib-sugg" aria-label={t("常用的标签")}>
          {tags.slice(0, 10).map(([tag]) => (
            <button key={tag} type="button" className="lib-chip" onClick={() => go(tag)}>
              {tag}
            </button>
          ))}
        </div>
      )}
    </Popover>
  );
}

/** 拼接确认：按选中的先后顺序，可以上下调；画面大小一样时直接接起来，不一样时以第一段为准重新编码 */
function ConcatDialog({ open, initial, skipped, onClose, onGo }: { open: boolean; initial: Asset[]; skipped: number; onClose: () => void; onGo: (L: Asset[]) => void }) {
  const [list, setList] = useState<Asset[]>(initial);
  const [wasOpen, setWasOpen] = useState(open);
  // 每次打开都从当前选中的顺序开始
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) setList(initial);
  }
  const { total, sameRes } = concatInfo(list);
  const move = (k: number, d: number) =>
    setList((L) => {
      const j = k + d;
      if (j < 0 || j >= L.length) return L;
      const next = L.slice();
      [next[k], next[j]] = [next[j], next[k]];
      return next;
    });
  return (
    <Dialog
      className="cp"
      open={open}
      onOpenChange={(o) => !o && onClose()}
      title={t("拼成一个视频")}
      description={t("按下面的顺序接起来，一共{time}", { time: clock(total) })}
      closeLabel={t("关闭")}
      footer={
        <>
          <Button variant="secondary" className="cp-pill" onClick={onClose}>
            {t("取消")}
          </Button>
          <Button className="cp-pill" icon={<Icon icon={GitMergeIcon} size={14} />} onClick={() => onGo(list)}>
            {t("开始拼接")}
          </Button>
        </>
      }
    >
      <ol className="lib-cat">
        {list.map((a, k) => (
          // 上下调顺序：让位用布局动画（偶尔用、能看出谁和谁换了位置）；减少动效时 MotionConfig 会关掉
          <motion.li key={a.id} layout="position" transition={{ type: "spring", duration: 0.3, bounce: 0 }}>
            <span className="k num">{k + 1}</span>
            <span className="th">{a.thumb ? <img src={fileSrc(a.thumb)} alt="" /> : null}</span>
            <span className="t">{a.title}</span>
            <span className="d num">{a.dur}</span>
            <TipIcon size="sm" icon={ArrowUp01Icon} label={t("往前挪")} disabled={k === 0} onClick={() => move(k, -1)} />
            <TipIcon size="sm" icon={ArrowDown01Icon} label={t("往后挪")} disabled={k === list.length - 1} onClick={() => move(k, 1)} />
          </motion.li>
        ))}
      </ol>
      <p className="cp-dnote lib-catnote">
        {sameRes ? t("画面大小一样，会直接接起来，很快；原来的几段都不变。") : t("画面大小不一样，会以第一段为准统一以后重新编码，要多等一会儿。")}
        {/* 独立的一句，前面空一格和上一句隔开 */}
        {skipped > 0 && " " + t("选中的里面有{n}项不是视频或文件不在了，不拼。", { n: skipped })}
      </p>
    </Dialog>
  );
}
