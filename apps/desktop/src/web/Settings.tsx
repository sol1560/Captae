// 网页版的设置（1.0 设计稿 D2）：还是系统设置式的分组、白卡里一行一项（dialogs/Settings.tsx 的写法），只是组不一样。
// 网页版特有或变了的：保存位置（只读）、通行密钥、已登录的网站（上传 cookies.txt、插件交上来）、网络（代理带测试）、手机（不在同一个 Wi-Fi 也能用）、关于（镜像版本，怎么更新）。
// 和桌面端一样的直接用桌面端的那几块：语言、同时下载、下载加速、文件名、Captae Engine、AI 模型。
// 桌面端有、这里没有的：复制链接时问我（剪贴板在用户的电脑上）、更改保存位置、用显卡加速转换、也读取浏览器里的登录状态、
// AI 助手的总开关、自动更新 Captae、上手引导（换成「上手清单 › 重新查看」，把侧栏关掉的清单放回来）。
// 字幕 › 语音转文字：默认镜像不带（要 Python，做成可选的镜像变体）。服务器说没有（server_status 的 whisper）时只写一句
// 「这台服务器没装语音转文字」和怎么换成带它的镜像；说有时照桌面端的样子。
// 设计稿编号：W7-settings-storage、-storage-r2、-passkeys、-cookies、-proxy、-phone、-about。
//
// 动效：行的增删直接换，不做动画（低频、只有几行，下面有提示条交代发生了什么，同「设置 › 手机」）；
// 「怎么更新」展开收起用 parts 的 Collapse（配方 e：270ms / 200ms）；测试代理时那一句的标题用 ShimmerText 扫光（配方 m；
// 测一次要一两秒，不等 300ms），结果出来直接换成结果（这一句在按钮旁边、只有一行，不做互换）。
import { Add01Icon, AlertCircleIcon, ArrowUpRight01Icon, CheckmarkCircle02Icon, Delete02Icon, Key01Icon, Upload04Icon } from "@hugeicons/core-free-icons";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { AlertDialog, Dialog } from "@/components/ui/dialog";
import { Select } from "@/components/ui/select";
import { ShimmerText } from "@/components/ui/shimmer-loader";
import { Switch } from "@/components/ui/switch";
import { TextField } from "@/components/ui/text-field";
import { lang, t, tAny } from "@/i18n";
import { errText, invoke, openUrl } from "@/lib/bridge";
import { dayLabel } from "@/lib/format";
import { notify } from "@/lib/notify";
import { go } from "@/lib/route";
import { setSettings } from "@/lib/store";
import type { Settings } from "@/lib/types";
import { Collapse, Icon, SiteIcon } from "@/parts";
import { showChecklist } from "@/dialogs/onboarding/state";
import { SetAiModel, SetAppearance, SetLanguage, SetRow as Row, SetWhisper } from "@/dialogs/Settings";
import { FileNameSettings } from "@/dialogs/SettingsFileName";
import { SponsorSettings } from "@/dialogs/SettingsSponsor";
import { EngineCard } from "@/dialogs/SettingsEngine";
import { Phones } from "@/dialogs/SettingsPhones";
import { PHONES_ENABLED } from "@/lib/phones";
import { openDialog } from "@/shell/actions";
import { deployDoc } from "./docs";
import { MOCK, webParam } from "./env";
import { createCredential, deviceName, maskProxy, placed, type ProxyResult } from "./first/api";
import { CopyButton } from "./CopyButton";
import { when } from "./MainParts";
import { ProxyField, proxyText, proxyValid } from "./ProxyField";
import { lowSpace, size, takeWebSettingsAt, useServer } from "./server";
import type { Passkey, PasskeyStart, RecoveryStatus, ServerAbout, ServerCookie, ServerStatus } from "./types";
import "@/dialogs/settings-login.css";
import "./web.css";

export function WebSettingsBody({ s, open }: { s: Settings; open: boolean }) {
  // 从侧栏底部、上手清单跳过来：滚到那一组。演示构建可以用 &at=storage 之类直接到位（截图用）
  useEffect(() => {
    if (!open) return;
    const at = takeWebSettingsAt() ?? webParam("at");
    if (!at) return;
    // 有几组要等服务器回了数据才画出来（通行密钥、已登录的网站……），画出来以前上面的高度还会变：隔一会儿再对一次位置
    const timers = [60, 300, 700].map((ms) => window.setTimeout(() => document.getElementById(`set-${at}`)?.scrollIntoView({ block: "start" }), ms));
    return () => timers.forEach((id) => window.clearTimeout(id));
  }, [open]);
  return (
    <div className="cp-set">
      <h3 className="cp-set-h">{t("通用")}</h3>
      <div className="cp-group">
        <SetLanguage s={s} />
        <SetAppearance s={s} />
      </div>

      <h3 className="cp-set-h">{t("下载§设置里的一组")}</h3>
      <div className="cp-group">
        <Row title={t("同时下载")} sub={t("最多同时下载几个")}>
          <Select
            size="sm"
            aria-label={t("同时下载")}
            className="cp-set-select"
            value={String(s.concurrency)}
            onChange={(v) => setSettings({ concurrency: Number(v) })}
            options={[1, 2, 3, 4, 5, 6].map((n) => ({ value: String(n), label: t("{n} 个§同时下载几个", { n }) }))}
          />
        </Row>
        <Row title={t("下载加速")} sub={t("大文件分成几段同时下，网速好时更快")}>
          <Select
            size="sm"
            aria-label={t("下载加速")}
            className="cp-set-select"
            value={String(s.threads)}
            onChange={(v) => setSettings({ threads: Number(v) })}
            options={[
              { value: "4", label: t("标准") },
              { value: "8", label: t("较快") },
              { value: "16", label: t("最快") },
            ]}
          />
        </Row>
        <FileNameSettings s={s} />
        <SponsorSettings s={s} />
      </div>

      <Storage />
      <Passkeys open={open} />
      <Cookies open={open} />

      <h3 className="cp-set-h" id="set-proxy">
        {t("网络")}
      </h3>
      <div className="cp-group">
        <ProxySet s={s} />
        {/* 服务器默认不读自己和内网里的地址（别人拿一个链接让它去读内网）。只有主人能改，改了对之后加的任务生效；浏览器插件交来的地址不看这个开关，一律不读 */}
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("也下内网里的东西")}
            description={t("默认不读这台服务器自己和它所在内网里的地址（路由器、NAS、云平台的内部接口）。要下自己内网里的文件时才打开")}
            checked={(s as Settings & { blockInternal?: boolean | null }).blockInternal === false}
            onChange={(e) => setSettings({ blockInternal: !e.target.checked } as Partial<Settings>)}
          />
        </div>
      </div>

      <EngineCard s={s} open={open} />

      <h3 className="cp-set-h" id="set-ai">
        {t("AI 模型")}
      </h3>
      <div className="cp-group">
        <SetAiModel s={s} open={open} />
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("新下载的自动放进分类")}
            description={t("素材库用 AI 整理过以后，下载完在后台放进已有的分类")}
            checked={s.aiAutoCategorize ?? true}
            onChange={(e) => setSettings({ aiAutoCategorize: e.target.checked })}
          />
        </div>
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("看不出内容时附上封面")}
            description={t("标题只有账号名这类，整理时把封面发给模型看；模型看不了图时不发")}
            checked={s.aiSendCovers ?? true}
            onChange={(e) => setSettings({ aiSendCovers: e.target.checked })}
          />
        </div>
      </div>

      <Speech />

      {/* 手机 App 发布以前不显示（lib/phones.ts） */}
      {PHONES_ENABLED && (
        <>
          <span id="set-phone" />
          <Phones open={open} />
        </>
      )}

      <About open={open} />

      <h3 className="cp-set-h">{t("帮助")}</h3>
      <div className="cp-group">
        <Row title={t("上手清单")} sub={t("侧栏里那张清单关掉以后，从这里放回来")}>
          <Button
            variant="secondary"
            size="sm"
            className="cp-pill"
            onClick={() => {
              showChecklist();
              openDialog(null);
            }}
          >
            {t("重新查看")}
          </Button>
        </Row>
      </div>
    </div>
  );
}

/* ---------------- 字幕：语音转文字（默认镜像不带） ---------------- */

/** 部署说明里讲镜像变体的那一节（docs/DEPLOY.md 第 6 节；按界面语言指到中文或英文那份，见 ./docs.ts） */
const DOC_WHISPER = () => deployDoc("speech-to-text");

function Speech() {
  const s = useServer();
  // 还没问到服务器：先不画这一组，免得先闪一下「没装」
  if (!s) return null;
  return (
    <>
      <h3 className="cp-set-h">{t("字幕")}</h3>
      <div className="cp-group">
        {s.whisper ? (
          <SetWhisper />
        ) : (
          <Row title={t("这台服务器没装语音转文字")} sub={t("默认的镜像不带它（要多装一套 Python，镜像会大不少）。换成带语音转文字的镜像重新部署一次就有，素材和设置都不动。网站自带的字幕不受影响")}>
            <Button variant="secondary" size="sm" className="cp-pill" iconRight={<Icon icon={ArrowUpRight01Icon} size={14} />} onClick={() => openUrl(DOC_WHISPER()).catch(() => undefined)}>
              {t("怎么换")}
            </Button>
          </Row>
        )}
      </div>
    </>
  );
}

/* ---------------- 保存位置：只读 ---------------- */

function Storage() {
  const s = useServer();
  if (!s) return null;
  const st = s.storage;
  const local = st.kind === "local";
  const low = lowSpace(s);
  return (
    <>
      <h3 className="cp-set-h" id="set-storage">
        {t("保存位置")}
      </h3>
      <p className="cp-set-p">{t("下载的东西都存在服务器上。存在哪是部署时定的，这里改不了。")}</p>
      <div className="cp-group">
        <Row
          title={local ? t("服务器上的本地盘") : t("对象存储 · {provider}", { provider: st.provider ?? "S3" })}
          sub={
            <>
              <span className="mono">{st.path}</span>
              {" · "}
              {t("{n}个文件", { n: st.files })}
            </>
          }
        />
        <div className="wb-usage">
          {local && st.total ? (
            <div className="bar" role="img" aria-label={t("用了{used}，还剩{free}", { used: size(st.used), free: size(st.free) })}>
              <i style={{ width: `${Math.min(100, (st.used / st.total) * 100)}%` }} />
            </div>
          ) : null}
          <div className="nums num">
            <span>{t("用了{size}", { size: size(st.used) })}</span>
            {local ? <span>{t("还剩{free}，一共{total}", { free: size(st.free), total: size(st.total) })}</span> : <span>{t("对象存储按用量算钱，没有上限")}</span>}
          </div>
          {low && (
            <p className="wb-warn">
              <Icon icon={AlertCircleIcon} size={14} />
              <span>{t("空间快满了，再下大文件可能会失败。删掉一些素材，或者给服务器换一块大一点的盘。")}</span>
            </p>
          )}
        </div>
        {!local && (
          <Row
            title={t("服务器的临时盘")}
            sub={t("下载、合并、转换先在临时盘上做，做完传到对象存储。还剩{free}，单个文件不能比它大", { free: size(st.scratchFree) })}
          />
        )}
      </div>
    </>
  );
}

/* ---------------- 通行密钥 ---------------- */

function Passkeys({ open }: { open: boolean }) {
  const server = useServer();
  const [keys, setKeys] = useState<Passkey[] | null>(null);
  const [rec, setRec] = useState<RecoveryStatus | null>(null);
  const [adding, setAdding] = useState(false);
  const [askRegen, setAskRegen] = useState(webParam("ask") === "regen");
  const [codes, setCodes] = useState<string[] | null>(null);
  const [askPassword, setAskPassword] = useState(false);
  useEffect(() => {
    if (!open) return;
    invoke<Passkey[]>("passkey_list")
      .then(setKeys)
      .catch(() => setKeys(null));
    invoke<RecoveryStatus>("recovery_status")
      .then(setRec)
      .catch(() => setRec(null));
  }, [open]);
  if (!keys) return null;
  // 再加一把：向服务器要创建参数 → 浏览器弹系统的窗口 → 把凭据交回去
  const add = async () => {
    setAdding(true);
    try {
      const st = await invoke<PasskeyStart>("passkey_add_start");
      const credential = st.options ? await createCredential(st.options) : null;
      setKeys(await invoke<Passkey[]>("passkey_add_finish", { ticket: st.ticket, credential, name: deviceName() }));
      notify(t("通行密钥加好了"), t("以后这台设备也能登录"));
    } catch (e) {
      // 在系统的窗口里点了取消：不算出错，不提示
      if (!(e instanceof DOMException && e.name === "NotAllowedError")) notify(t("没有加上"), errText(e));
    } finally {
      setAdding(false);
    }
  };
  // 设过访问密码时，最后一把通行密钥也能删（还有密码能登录）
  const lastOne = keys.length <= 1 && !server?.password?.set;
  const remove = (k: Passkey) =>
    invoke<Passkey[]>("passkey_remove", { id: k.id })
      .then((x) => {
        setKeys(x);
        notify(t("已删除「{name}」的通行密钥", { name: k.name }), t("那台设备要重新加一把才能登录"));
      })
      .catch((e) => notify(t("没有删除"), errText(e)));
  const regen = () =>
    invoke<{ status: RecoveryStatus; codes: string[] }>("recovery_regen").then((r) => {
      setRec(r.status);
      setCodes(r.codes);
    });
  return (
    <>
      <h3 className="cp-set-h" id="set-passkeys">
        {t("通行密钥")}
      </h3>
      <p className="cp-set-p">{t("用设备的指纹、面容或屏幕锁登录这台服务器。换了设备就再加一把。")}</p>
      {/* Cloudflare 上一开始用的是 workers.dev 的地址，以后多半会换成自己的域名：通行密钥是绑在域名上的，先说清楚 */}
      {server?.deploy === "cloudflare" && <p className="cp-set-p">{t("通行密钥只在现在这个域名下能用。把 workers.dev 的地址换成自己的域名以后，先用恢复码登录，再在新域名下加一把。")}</p>}
      <div className="cp-group">
        {keys.map((k) => (
          <div className="cp-set-row cp-site cp-phone" key={k.id}>
            <div className="who">
              <span className="ico" aria-hidden>
                <Icon icon={Key01Icon} size={16} />
              </span>
              <div>
                <b>
                  {k.name}
                  {k.current && <span className="st on">{t("这次登录用的")}</span>}
                </b>
                <small>{[t("{day}添加", { day: dayLabel(k.addedAt) }), k.lastUsed ? t("上次使用：{when}", { when: when(k.lastUsed) }) : t("还没用过")].join(" · ")}</small>
              </div>
            </div>
            <Button variant="ghost" size="sm" icon={<Icon icon={Delete02Icon} size={14} />} disabled={lastOne} title={lastOne ? t("最后一把不能删") : undefined} onClick={() => remove(k)}>
              {t("删除")}
            </Button>
          </div>
        ))}
        <div className="cp-site-more">
          <Button variant="ghost" size="sm" loading={adding} icon={<Icon icon={Add01Icon} size={14} />} onClick={add}>
            {t("加一把通行密钥")}
          </Button>
        </div>
      </div>
      <div className="cp-group cp-group-next">
        {rec && (
          <Row
            title={t("恢复码")}
            sub={
              rec.left
                ? t("还有{n}个没用过 · {day}生成。通行密钥都丢了时用它登录", { n: rec.left, day: dayLabel(rec.at) })
                : t("已经用完了。重新生成一组存好，通行密钥都丢了时要用")
            }
          >
            <Button variant="secondary" size="sm" className="cp-pill" onClick={() => setAskRegen(true)}>
              {t("重新生成")}
            </Button>
          </Row>
        )}
        {(server?.password?.allowed ?? server?.auth === "password") && (
          <Row title={t("访问密码")} sub={t("这台服务器打开了访问密码。配上 https 以后建议换成通行密钥")}>
            <Button variant="secondary" size="sm" className="cp-pill" onClick={() => setAskPassword(true)}>
              {server?.password?.set === false ? t("设置§设一个访问密码") : t("修改")}
            </Button>
          </Row>
        )}
        <Row title={t("退出登录")} sub={t("只退出这个浏览器，别的设备不受影响")}>
          <Button variant="secondary" size="sm" className="cp-pill" onClick={() => invoke("session_logout").then(() => location.reload())}>
            {t("退出登录")}
          </Button>
        </Row>
      </div>

      <PasswordDialog open={askPassword} has={server?.password?.set ?? true} onClose={() => setAskPassword(false)} />
      <AlertDialog
        className="cp"
        open={askRegen}
        onOpenChange={(o) => !o && setAskRegen(false)}
        title={t("重新生成恢复码？")}
        confirmLabel={t("重新生成")}
        cancelLabel={t("取消")}
        onConfirm={() => regen().then(() => setAskRegen(false))}
      >
        <p className="cp-dlg-p">{rec?.left ? t("原来还没用过的{n}个会马上作废，存在别处的那一份就不能用了。新的一组生成以后只显示一次。", { n: rec.left }) : t("新的一组生成以后只显示一次，记得存好。")}</p>
      </AlertDialog>
      <Dialog
        className="cp"
        open={!!codes}
        onOpenChange={(o) => !o && setCodes(null)}
        size="sm"
        title={t("新的恢复码")}
        closeLabel={t("关闭")}
        footer={
          <Button className="cp-pill" onClick={() => setCodes(null)}>
            {t("存好了")}
          </Button>
        }
      >
        <p className="cp-dlg-p">{t("每个只能用一次。关掉以后不会再显示。")}</p>
        <div className="wb-codes">
          <ol className="mono">{codes?.map((c) => <li key={c}>{c}</li>)}</ol>
          <div className="acts">
            <CopyButton text={(codes ?? []).join("\n")} />
          </div>
        </div>
      </Dialog>
    </>
  );
}

/** 改访问密码（还没设过的就是设一个）。设过的要先输原来的；新的至少 12 位、输两次 */
function PasswordDialog({ open, has, onClose }: { open: boolean; has: boolean; onClose: () => void }) {
  const [old, setOld] = useState("");
  const [a, setA] = useState("");
  const [b, setB] = useState("");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!open) return;
    setOld("");
    setA("");
    setB("");
    setErr("");
  }, [open]);
  const ok = a.length >= 12 && a === b && (!has || !!old);
  const save = () => {
    if (!ok || busy) return;
    setBusy(true);
    invoke("password_change", { old: has ? old : undefined, password: a })
      .then(() => {
        notify(t("访问密码改好了"), t("下次登录用新的密码"));
        onClose();
      })
      .catch((e) => setErr(errText(e)))
      .finally(() => setBusy(false));
  };
  return (
    <Dialog
      className="cp"
      open={open}
      onOpenChange={(o) => !o && onClose()}
      size="sm"
      title={has ? t("修改访问密码") : t("设一个访问密码")}
      closeLabel={t("关闭")}
      footer={
        <Button className="cp-pill" disabled={!ok} loading={busy} onClick={save}>
          {t("保存")}
        </Button>
      }
    >
      <div className="wb-field wb-stack">
        {has && <TextField type="password" label={t("原来的密码")} value={old} error={err || undefined} autoComplete="current-password" onChange={(e) => (setOld(e.target.value), setErr(""))} />}
        <TextField
          type="password"
          label={t("新的密码")}
          hint={t("至少 12 位。用密码管理器生成一个最省事")}
          error={(!has && err) || (a && a.length < 12 ? t("太短了，至少 12 位") : undefined)}
          value={a}
          autoComplete="new-password"
          onChange={(e) => setA(e.target.value)}
        />
        <TextField type="password" label={t("再输一次")} error={b && a !== b ? t("两次输入的不一样") : undefined} value={b} autoComplete="new-password" onChange={(e) => setB(e.target.value)} />
      </div>
      <p className="cp-dlg-p">{t("访问密码没有恢复码。忘了的话这里找不回来，只能到部署这台服务器的地方改环境变量，重新设一个。")}</p>
    </Dialog>
  );
}

/* ---------------- 已登录的网站：上传 cookies.txt，或者用浏览器插件交上来 ---------------- */

/** 以后的某一天（登录状态什么时候过期）：「5 月 2 日」「2027 年 1 月 8 日」。lib/format 的 dayLabel 是给过去的日子用的，将来的一律算成「今天」 */
function futureDay(ms: number): string {
  const d = new Date(ms);
  const thisYear = d.getFullYear() === new Date().getFullYear();
  if (lang() !== "zh-CN") return new Intl.DateTimeFormat(lang(), thisYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short", day: "numeric" }).format(d);
  return `${thisYear ? "" : `${d.getFullYear()} 年 `}${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}

function cookieNote(c: ServerCookie): string {
  const day = dayLabel(c.at);
  const from = c.via === "extension" ? (c.from ? t("{day}从{from}的插件交上", { day, from: c.from }) : t("{day}从浏览器插件交上", { day })) : t("{day}上传的 cookies.txt", { day });
  const exp = c.expires ? (c.expires < Date.now() ? "" : t("{day}前后过期", { day: futureDay(c.expires) })) : "";
  return [from, exp].filter(Boolean).join(" · ");
}

function Cookies({ open }: { open: boolean }) {
  const [list, setList] = useState<ServerCookie[] | null>(null);
  const [busy, setBusy] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (open)
      invoke<ServerCookie[]>("cookies_list")
        .then(setList)
        .catch(() => setList(null));
  }, [open]);
  if (!list) return null;
  const remove = (c: ServerCookie) =>
    invoke<ServerCookie[]>("cookies_remove", { site: c.site })
      .then((x) => {
        setList(x);
        notify(t("已删除{site}的登录状态", { site: tAny(c.name) }), t("服务器上存的那一份已经删掉"));
      })
      .catch((e) => notify(t("没有删除"), errText(e)));
  const upload = async (f?: File | null) => {
    if (!f) return;
    // 同一个文件改过以后再选一次也要能触发
    if (file.current) file.current.value = "";
    // 浏览器导出的整份一般几百 KB；再大多半选错了文件（服务器那头的上限也是 2 MB）
    if (f.size > 2 * 1024 * 1024) return notify(t("这个文件用不了"), t("太大了，cookies.txt 一般只有几百 KB"));
    setBusy(true);
    try {
      // 把文件的内容发给服务器，它按网站拆开存下。演示里只看文件名
      const text = MOCK ? "" : await f.text();
      setList(await invoke<ServerCookie[]>("cookies_upload", { name: f.name, text }));
      notify(t("登录状态已经交上"), f.name);
    } catch (e) {
      notify(t("这个文件用不了"), errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <h3 className="cp-set-h" id="set-cookies">
        {t("已登录的网站")}
      </h3>
      <p className="cp-set-p">{t("交到这台服务器上的登录状态，只在下载要登录才能看的视频时用。服务器没有登录窗口，要从你的浏览器里交上来。")}</p>
      <div className="cp-group">
        {list.length === 0 && <div className="wb-none">{t("还没有。要登录才能看的视频现在下不了")}</div>}
        {list.map((c) => {
          const expired = !!c.expires && c.expires < Date.now();
          return (
            <div className="cp-set-row cp-site" key={c.site}>
              <div className="who">
                <SiteIcon site={c.site} size={16} />
                <div>
                  <b>
                    {tAny(c.name)}
                    <span className={`st${expired ? " wb-exp" : " on"}`}>{expired ? t("过期了，要重新交") : t("已交上")}</span>
                  </b>
                  <small>{cookieNote(c)}</small>
                </div>
              </div>
              <Button variant="ghost" size="sm" icon={<Icon icon={Delete02Icon} size={14} />} onClick={() => remove(c)}>
                {t("删除")}
              </Button>
            </div>
          );
        })}
        <div className="cp-site-more">
          <input ref={file} type="file" accept=".txt,text/plain" hidden onChange={(e) => upload(e.target.files?.[0])} />
          <Button variant="ghost" size="sm" loading={busy} icon={<Icon icon={Upload04Icon} size={14} />} onClick={() => file.current?.click()}>
            {t("上传 cookies.txt")}
          </Button>
        </div>
      </div>
      <div className="cp-group cp-group-next">
        <Row title={t("用浏览器插件交上来")} sub={t("在浏览器里打开那个网站并登录，点 Captae 插件面板里的「把这个网站的登录状态交给服务器」。每个网站单独确认一次")}>
          <Button
            variant="secondary"
            size="sm"
            className="cp-pill"
            onClick={() => {
              openDialog(null);
              go("extension");
            }}
          >
            {t("看看插件")}
          </Button>
        </Row>
      </div>
    </>
  );
}

/* ---------------- 网络：代理，带测试 ---------------- */

function ProxySet({ s }: { s: Settings }) {
  const saved = s.proxyMode === "manual" ? (s.proxyUrl ?? "") : "";
  const [url, setUrl] = useState(saved || webParam("proxyurl"));
  const preset = webParam("proxy");
  const [r, setR] = useState<ProxyResult>(
    preset === "ok" ? { st: "ok", ip: "203.0.113.24", place: "日本 · 东京", ms: 1800 } : preset === "verify" ? { st: "verify", ip: "198.51.100.42", place: "美国 · 阿什本", datacenter: true } : preset === "connect" ? { st: "connect", why: "proxy.example.net:1080" } : { st: "idle" },
  );
  useEffect(() => setUrl((v) => v || saved), [saved]);
  const v = url.trim();
  const save = () => {
    if (v && !proxyValid(v)) return;
    if (v !== saved) setSettings(v ? { proxyMode: "manual", proxyUrl: v } : { proxyMode: "none", proxyUrl: "" });
  };
  const test = () => {
    setR({ st: "run" });
    invoke<ProxyResult>("proxy_test", { url: v })
      .then((x) => setR(placed(x)))
      .catch((e) => setR({ st: "connect", why: errText(e) }));
  };
  const line = proxyText(r, !v);
  return (
    <>
      <Row title={t("代理")} sub={v ? t("服务器读取和下载视频时走 {url}", { url: maskProxy(v) }) : t("没有填，服务器直接连。机房的 IP 读 YouTube 多半要验证")} />
      <div className="cp-set-fields wb-proxyset">
        <ProxyField
          size="sm"
          value={url}
          onChange={(x) => {
            setUrl(x);
            setR({ st: "idle" });
          }}
          busy={r.st === "run"}
          onTest={test}
          onCommit={save}
        />
        <div className="cp-set-test-r wb-testline" data-tone={line.tone} aria-live="polite">
          {line.tone && <Icon icon={line.tone === "ok" ? CheckmarkCircle02Icon : AlertCircleIcon} size={14} />}
          <span>
            <b>{r.st === "run" ? <ShimmerText className="cp-wait">{line.title}</ShimmerText> : line.title}</b>
            {line.sub}
          </span>
        </div>
      </div>
    </>
  );
}

/* ---------------- 关于：镜像的版本、有没有新版、怎么更新（重新部署，不是应用内更新） ---------------- */

/** 各家平台怎么换成新镜像 */
function HowToUpdate({ deploy }: { deploy: ServerStatus["deploy"] }) {
  const cmd = deploy === "docker" ? "docker compose pull && docker compose up -d" : deploy === "cloudflare" ? "npx wrangler deploy" : "";
  return (
    <div className="wb-howto">
      <p>
        {deploy === "railway"
          ? t("在 Railway 里打开这个服务，点 Deployments › Redeploy，它会拉最新的镜像重新启动。")
          : deploy === "docker"
            ? t("在放着 docker-compose.yml 的那个目录里运行下面这一行，拉新镜像并重新启动。")
            : t("在部署用的那个目录里运行下面这一行，重新部署一次。")}
        {/* 两句是各自的词条：中文、日文句号后面不空，别的语言两句之间要一个空格（原来英文显示成「…restart.Your items…」） */}
        {/^(zh|ja)/.test(lang()) ? null : " "}
        {t("素材、设置、通行密钥都在数据卷里，不会丢。")}
      </p>
      {cmd && (
        <div className="wb-env">
          <code className="mono">{cmd}</code>
          <CopyButton text={cmd} />
        </div>
      )}
    </div>
  );
}

function About({ open }: { open: boolean }) {
  const [a, setA] = useState<ServerAbout | null>(null);
  const [checking, setChecking] = useState(false);
  const [how, setHow] = useState(webParam("how") === "open");
  useEffect(() => {
    if (open)
      invoke<ServerAbout>("server_about")
        .then(setA)
        .catch(() => setA(null));
  }, [open]);
  if (!a) return null;
  const check = () => {
    setChecking(true);
    invoke<ServerAbout>("server_check_update")
      .then((x) => {
        setA(x);
        if (!x.latest) notify(t("已经是最新的"), `Captae ${x.version}`);
      })
      .catch((e) => notify(t("没有检查成"), errText(e)))
      .finally(() => setChecking(false));
  };
  return (
    <>
      <h3 className="cp-set-h" id="set-about">
        {t("关于")}
      </h3>
      <div className="cp-group">
        <div className="cp-set-row">
          <div>
            <b>{t("Captae 服务器 {version}", { version: a.version })}</b>
            <small>{a.latest ? t("有新版本 {version}，重新部署一次就能换上", { version: a.latest }) : t("已经是最新的 · 上次检查：{when}", { when: when(a.lastCheck) })}</small>
            <small className="mono wb-image">
              {a.image} · {a.arch}
            </small>
          </div>
          <Button variant="secondary" size="sm" className="cp-pill" loading={checking} onClick={check}>
            {t("检查更新")}
          </Button>
        </div>
        {/* 事件连接什么时候断：web/events.ts。按用量计费、没人用就休眠的平台（Cloudflare）上，页面一直连着服务器就一直不睡 */}
        <Row title={t("这一页不在眼前时会断开")} sub={t("切到别的标签页、把浏览器收起来以后，这一页不再连着服务器，回来时自动连上、补上这段时间的变化。下载照常在服务器上进行。按用量计费的平台上，这样没人看的时候服务器才能休眠")} />
        <div className="cp-set-notes">
          <button className="cp-link" aria-expanded={how || !!a.latest} onClick={() => setHow((o) => !o)}>
            {how || a.latest ? t("怎么更新") : t("怎么更新到新版本")}
          </button>
          <Collapse open={how || !!a.latest}>
            <HowToUpdate deploy={a.deploy} />
          </Collapse>
        </div>
      </div>
    </>
  );
}
