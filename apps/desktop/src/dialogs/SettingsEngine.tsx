// 设置里的「Captae Engine」卡和「搜索」那一组（1.0 设计稿 D1 的骨架）。
// Captae Engine：原来的「下载引擎」那块（Settings.tsx 的 Engines）改成一张卡。用户的原话：「自己做的国内站点解析，加上 yt-dlp、FFmpeg、aria2 等，
//   powered by many things」。卡片第一行是 Captae Engine + 版本和「检查更新」，下面一行一个组成部分：名字、版本、一句是做什么的、许可证；
//   再下面是「自动更新」开关和「许可证」（点开在卡片里展开，不另开弹窗：设置本身已经是弹窗，不叠第二层）。
// 搜索：搜画面的开关、模型占多少空间、已经看了多少条素材、暂停、重新来过、删掉模型（PLAN 第 3 节 C）。
// 版式照现有的设置（.cp-group 里一行一项）；组成部分那几行参考了 affectUI Settings / Models（付费，只看版式：一张卡里一行一个，右边是它的属性）。
// 状态色只上小字（「有新版」）和状态行的小图标；不挂彩色标签。
// 动效：展开收起用现成的 Collapse（270 / 200ms），进度条用 ProgressBar（配方 c5）。
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { N_, t, type Key } from "@/i18n";
import { errText, invoke, openUrl } from "@/lib/bridge";
import { mb, whenLabel } from "@/lib/format";
import { notify } from "@/lib/notify";
import { loadDeps, onEvent, setSettings } from "@/lib/store";
import type { FrameIndex, Settings } from "@/lib/types";
import { Collapse, ProgressBar } from "@/parts";
import { WEB } from "@/web/env";
import "./settings-engine.css";

/* ---------------- Captae Engine ---------------- */

type PartKey = "sites" | "ytdlp" | "ffmpeg" | "aria2" | "deno";
type Part = { key: PartKey; version: string; latest?: string | null; license: string; holder: string };
/** engine_parts 的结果（1.0 的新命令，替代 engine_status + deps_status 在这张卡上的用法） */
type Engine = {
  version: string;
  autoUpdate: boolean;
  lastCheck: number | null;
  checking: boolean;
  /** 正在更新哪一个 */
  updating: { key: PartKey; to: string; progress: number | null } | null;
  /** 新版自检没过，已经退回上一版 */
  rolledBack: { key: PartKey; from: string; to: string; at: number } | null;
  parts: Part[];
};

/** 每个组成部分：名字、一句是做什么的。站点解析的名字要翻译，其余是程序自己的名字 */
const PARTS: Record<PartKey, { name: Key | null; plain?: string; about: Key }> = {
  sites: { name: N_("站点解析"), about: N_("抖音、小红书、微信视频号、哔哩哔哩。Captae 自己做的") },
  ytdlp: { name: null, plain: "yt-dlp", about: N_("上千个网站。网站改版了，它能自己更新") },
  ffmpeg: { name: null, plain: "FFmpeg", about: N_("转换、合并、字幕") },
  aria2: { name: null, plain: "aria2", about: N_("直接是文件的链接，分成几段同时下") },
  deno: { name: null, plain: "deno", about: N_("读 YouTube、读抖音时算签名") },
};
const partName = (k: PartKey) => (PARTS[k].name ? t(PARTS[k].name!) : PARTS[k].plain!);

const RELEASES = "https://github.com/sol1560/Captae/releases";

export function EngineCard({ s, open }: { s: Settings; open: boolean }) {
  // undefined：还没查；null：后端没有这个命令
  const [eng, setEng] = useState<Engine | null | undefined>(undefined);
  const [busy, setBusy] = useState(false);
  const [lic, setLic] = useState(false);
  const load = () =>
    invoke<Engine>("engine_parts")
      .then(setEng)
      .catch(() => setEng(null));
  useEffect(() => {
    if (open) load();
    else setLic(false);
  }, [open]);
  if (!eng) return null;

  const fresh = eng.parts.find((x) => x.latest && x.latest !== x.version);
  const up = eng.updating;
  const check = () => {
    setBusy(true);
    invoke<{ result: string; message: string; active?: string | null; latest?: string | null; current?: string | null }>("engine_update")
      .then((r) => {
        if (r.result === "updated") notify(t("yt-dlp 已更新到{version}", { version: r.active ?? r.latest ?? "" }), t("之后的下载都用新版本"));
        else if (r.result === "latest") notify(t("都是最新的"), `Captae Engine ${eng.version}`);
        else notify(r.result === "skipped" ? t("这次没有检查") : t("没有更新"), r.message);
      })
      .catch((e) => notify(t("没有检查成"), errText(e)))
      .finally(() => {
        setBusy(false);
        load();
        loadDeps();
      });
  };

  const sub = up
    ? t("正在把 {name} 更新到 {version}…", { name: partName(up.key), version: up.to })
    : eng.checking || busy
      ? t("正在检查更新…")
      : fresh
        ? t("{name} 有新版 {version}", { name: partName(fresh.key), version: fresh.latest ?? "" })
        : eng.rolledBack && eng.lastCheck
          ? t("上次检查：{when}", { when: whenLabel(eng.lastCheck) })
          : eng.lastCheck
            ? t("都是最新的 · 上次检查：{when}", { when: whenLabel(eng.lastCheck) })
            : t("下载、转换、读网站都靠它");

  return (
    <>
      <h3 className="cp-set-h">Captae Engine</h3>
      <p className="cp-set-p">{t("下载和处理都靠它：Captae 自己做的国内站点解析，加上下面几个开源工具。")}</p>
      <div className="cp-group cp-eng">
        <div className="cp-set-row">
          <div>
            <b>
              Captae Engine <span className="v num">{eng.version}</span>
            </b>
            <small>{sub}</small>
            {up && (
              <div className="cp-tprog">
                <ProgressBar p={up.progress ?? 0} indeterminate={up.progress == null} tick={300} label={t("更新进度")} />
                <span className="num">{up.progress != null ? `${Math.round(up.progress * 100)}%` : ""}</span>
              </div>
            )}
          </div>
          {!up && (
            <Button variant="secondary" size="sm" className="cp-pill" loading={busy || eng.checking} onClick={check}>
              {fresh ? t("更新") : t("检查更新")}
            </Button>
          )}
        </div>

        {eng.rolledBack && (
          <div className="cp-eng-note">
            <div className="cp-note" data-tone="warn">
              <svg width="16" height="16" viewBox="0 0 18 18" fill="none" aria-hidden>
                <path d="M9 2.6l6.6 11.6a.6.6 0 0 1-.52.9H2.92a.6.6 0 0 1-.52-.9L9 2.6z" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" />
                <path d="M9 7.2v3.4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
                <circle cx="9" cy="12.6" r=".9" fill="currentColor" />
              </svg>
              <div className="grow">
                {t("{name} {from} 自检没过，已经换回 {to}", { name: partName(eng.rolledBack.key), from: eng.rolledBack.from, to: eng.rolledBack.to })}
                <small>{t("下载不受影响。等它出了下一版再换，也可以现在再试一次")}</small>
              </div>
              <Button variant="secondary" size="sm" className="cp-pill" loading={busy} onClick={check}>
                {t("再试一次")}
              </Button>
            </div>
          </div>
        )}

        <ul className="cp-eng-parts" aria-label={t("Captae Engine 由这些组成")}>
          {eng.parts.map((x) => {
            const isNew = x.latest && x.latest !== x.version;
            return (
              <li key={x.key}>
                <div>
                  <b>
                    {partName(x.key)}
                    <span className="v num">{x.key === "sites" ? t("跟着 Captae {version}", { version: x.version }) : x.version}</span>
                    {isNew && <span className="new num">{up?.key === x.key ? t("正在换成 {version}", { version: x.latest ?? "" }) : t("有新版 {version}", { version: x.latest ?? "" })}</span>}
                  </b>
                  <small>{t(PARTS[x.key].about)}</small>
                </div>
                <span className="lic">{x.license}</span>
              </li>
            );
          })}
        </ul>

        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("自动更新")}
            description={t("网站改版后旧版本会读不到视频。每天查一次 yt-dlp，核对官方签名后才换，新版出问题会自动换回旧版。站点解析跟着 Captae 的版本走")}
            checked={s.autoUpdate ?? true}
            onChange={(e) => setSettings({ autoUpdate: e.target.checked })}
          />
        </div>

        {/* 自己写的替代品，和原来的并排放着，测稳了再换（docs/DESIGN.md 4.15）。默认都关 */}
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("直链用 Captae 自己的下载器（测试中）")}
            description={t("不用 aria2。从下一个任务开始算，下到一半的还用原来的；自己写了 aria2 参数的任务照旧用 aria2")}
            checked={s.ownDirect ?? false}
            onChange={(e) => setSettings({ ownDirect: e.target.checked })}
          />
        </div>
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("由 Captae 自己装成 MP4（测试中）")}
            description={t("把分开的画面和声音合在一起、把 M3U8 装成 MP4 时不用 FFmpeg。碰到自己装不了的，自动换回 FFmpeg")}
            checked={s.ownMux ?? false}
            onChange={(e) => setSettings({ ownMux: e.target.checked })}
          />
        </div>

        <div className="cp-set-notes">
          <button className="cp-link" aria-expanded={lic} onClick={() => setLic((v) => !v)}>
            {lic ? t("收起许可证") : t("许可证")}
          </button>
          <Collapse open={lic}>
            <div className="cp-eng-lic">
              <dl>
                {eng.parts.map((x) => (
                  <div key={x.key}>
                    <dt>{partName(x.key)}</dt>
                    <dd>
                      {x.license}
                      <small>© {x.holder}</small>
                    </dd>
                  </div>
                ))}
              </dl>
              <p>
                {WEB
                  ? t("这几个工具是各自独立的程序，原样放在镜像里，Captae 只是调用它们。许可证全文和它们一起放在镜像里；FFmpeg、aria2、yt-dlp 的源码和每个版本的发布放在一起。")
                  : t("这几个工具是各自独立的程序，原样随 Captae 一起装，Captae 只是调用它们。许可证全文装在这台电脑上；FFmpeg、aria2、yt-dlp 的源码和每个版本的安装包放在一起。")}
              </p>
              <div className="acts">
                {/* 网页版：许可证全文在服务器上，没有「在这台电脑上打开文件夹」这回事 */}
                {!WEB && (
                  <Button variant="secondary" size="sm" className="cp-pill" onClick={() => invoke("open_licenses").catch((e) => notify(t("没有打开"), errText(e)))}>
                    {t("看许可证全文")}
                  </Button>
                )}
                <Button variant="ghost" size="sm" onClick={() => openUrl(RELEASES).catch(() => undefined)}>
                  {t("去拿源码")}
                </Button>
              </div>
            </div>
          </Collapse>
        </div>
      </div>
    </>
  );
}

/* ---------------- 搜索 ---------------- */

export function SearchSettings({ open }: { open: boolean }) {
  const [st, setSt] = useState<FrameIndex | null>(null);
  useEffect(() => {
    if (open)
      invoke<FrameIndex>("frame_index_status")
        .then(setSt)
        .catch(() => setSt(null));
  }, [open]);
  // 下载的进度、看到第几条：后端推过来
  useEffect(() => (open ? onEvent("frame_index", (ev) => setSt(ev.status)) : undefined), [open]);
  // 这个程序算不了（没带 ONNX Runtime 的库）时不出这一组。模型在、但自检没过（model.unusable）时照样出：「模型」那一行说明原因，下面两行（看过的素材、重新来过）不出
  if (!st || !st.available) return null;
  const act = (action: string, on?: boolean) =>
    invoke<FrameIndex>("frame_index_set", { action, on })
      .then(setSt)
      .catch((e) => notify(t("没有改成"), errText(e)));
  const dl = st.model.downloading;
  const size = mb(st.model.bytes / 1e6);
  const done = st.indexed >= st.total;
  return (
    <>
      <h3 className="cp-set-h">{t("搜索")}</h3>
      <div className="cp-group">
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("搜画面")}
            description={t("在素材库的搜索框里写一句话，找出画面里有它的镜头。只在这台电脑上算，画面不会发给任何人")}
            checked={st.enabled}
            onChange={(e) => act("enable", e.target.checked)}
          />
        </div>
        <Collapse open={st.enabled}>
          <div className="cp-set-row cp-set-in">
            <div>
              <b>{t("模型")}</b>
              <small>
                {st.model.have
                  ? st.model.unusable
                    ? t("搜画面在这台电脑上用不了：{why}", { why: st.model.unusable })
                    : t("{name} · 占 {size}", { name: st.model.name, size })
                  : dl
                    ? t("正在下载 · {done} / {total}", { done: mb(dl.done / 1e6), total: mb(dl.total / 1e6) })
                    : st.model.error
                      ? t("上次没下成：{why}", { why: st.model.error })
                      : t("还没下载 · 约 {size}，第一次搜画面时也会问", { size })}
              </small>
              {dl && (
                <div className="cp-tprog">
                  <ProgressBar p={dl.done / dl.total} tick={500} label={t("下载模型")} />
                  <span className="num">{Math.round((dl.done / dl.total) * 100)}%</span>
                </div>
              )}
            </div>
            {st.model.have ? (
              <Button variant="ghost" size="sm" onClick={() => act("delete")}>
                {t("删掉模型")}
              </Button>
            ) : dl ? (
              <Button variant="ghost" size="sm" onClick={() => act("cancel")}>
                {t("取消")}
              </Button>
            ) : (
              <Button variant="secondary" size="sm" className="cp-pill" onClick={() => act("download")}>
                {t("下载")}
              </Button>
            )}
          </div>
          {st.model.have && !st.model.unusable && (
            <>
              <div className="cp-set-row cp-set-in">
                <div>
                  <b>{t("看过的素材")}</b>
                  <small>
                    {done
                      ? t("{n}条素材都看过了 · 新下载的会自动看", { n: st.total })
                      : st.paused
                        ? t("先不看了 · 看到第 {k} 条，共 {n} 条", { k: st.indexed, n: st.total })
                        : t("看到第 {k} 条，共 {n} 条 · 电脑空闲时在后台接着看", { k: st.indexed, n: st.total })}
                  </small>
                  {!done && (
                    <div className="cp-tprog">
                      <ProgressBar p={st.indexed / st.total} tone={st.paused ? "paused" : undefined} tick={1000} label={t("看了多少条素材")} />
                      <span className="num">{Math.round((st.indexed / st.total) * 100)}%</span>
                    </div>
                  )}
                </div>
                {!done && (
                  <Button variant="secondary" size="sm" className="cp-pill" onClick={() => act("pause", !st.paused)}>
                    {st.paused ? t("接着看") : t("暂停")}
                  </Button>
                )}
              </div>
              <div className="cp-set-row cp-set-in">
                <div>
                  <b>{t("重新来过")}</b>
                  <small>{t("清掉记下的画面，从头再看一遍。搜出来的总是不对时可以试试")}</small>
                </div>
                <Button variant="ghost" size="sm" onClick={() => act("rebuild")}>
                  {t("重新来过")}
                </Button>
              </div>
            </>
          )}
        </Collapse>
      </div>
    </>
  );
}
