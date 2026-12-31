// 设置弹窗（第二版）：旧界面的设置项全部保留，新增「已登录的网站」「网络」「Captae Engine」（1.0 以前叫「下载引擎」，卡片在 SettingsEngine.tsx）。
// 分组用浅灰圆角块装设置行（macOS 系统设置的写法），不用彩色标签。
// 弹窗用 affectUI 的 Dialog，进退场用它自带的（退场曲线在 theme.css 里换成了 ease-out）。
// 「已登录的网站」「检查更新」「代理现状」的命令由第一、第二阶段提供：后端还没有这些命令时，对应的那一块不显示。
import { Add01Icon, FileImportIcon, Logout01Icon } from "@hugeicons/core-free-icons";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Select } from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { TextField } from "@/components/ui/text-field";
import { Tooltip } from "@/components/ui/tooltip";
import { joinList, lang, LANGS, N_, t, tAny } from "@/i18n";
import { errText, invoke, openUrl, platform } from "@/lib/bridge";
import { normalizeUrl } from "@/lib/detect";
import { hasCommunity, openCommunity } from "@/lib/community";
import { bare, dayLabel, etaText, home, whenLabel } from "@/lib/format";
import { LLM_PRESETS, llmState, presetOf } from "@/lib/llm";
import { notify } from "@/lib/notify";
import { blockedText, checkUpdate, downloadUpdate, openRelease, requestRestart } from "@/lib/appUpdate";
import { effectiveLang, getSystemLang, loadDeps, onEvent, setSettings, useApp } from "@/lib/store";
import { parseTheme, setWebTheme, webTheme } from "@/lib/theme";
import { notesOf, upcomingNotes } from "@/lib/releaseNotes";
import type { AppUpdateStatus, LoginSite, ProxyStatus, Settings } from "@/lib/types";
import { installWhisper, modelInfo, useWhisper, WHISPER_MODELS } from "@/lib/whisper";
import { Collapse, Icon, ProgressBar, SiteIcon } from "@/parts";
import { restartOnboarding } from "@/dialogs/Onboarding";
import { Phones } from "@/dialogs/SettingsPhones";
import { PHONES_ENABLED } from "@/lib/phones";
import { EngineCard, SearchSettings } from "@/dialogs/SettingsEngine";
import { FileNameSettings } from "@/dialogs/SettingsFileName";
import { SponsorSettings } from "@/dialogs/SettingsSponsor";
import { MusicSettings } from "@/dialogs/SettingsMusic";
import { isMac } from "@/lib/os";
import { NoteList } from "@/shell/AppUpdate";
import { openSiteLogin, takeSettingsAt } from "@/shell/actions";
import "./settings-login.css";
// D2 网页版：设置里的组换成网页版的（web/Settings.tsx）
import { WEB } from "@/web/env";
import { WebSettingsBody } from "@/web/Settings";

/** 换了界面语言以后整个窗口重新挂一次（main.tsx），设置弹窗也是新挂的：焦点放回语言这一栏，不跳到「完成」。
 *  语言那一栏挂好时把它的下拉框放进 langFocus，弹窗打开时按 initialFocus 把焦点给它，用完清掉 */
let refocusLanguage = false;
const langFocus: { current: HTMLElement | null } = { current: null };

export function SettingsDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const s = useApp((st) => st.settings);
  useEffect(() => {
    if (open) loadDeps();
  }, [open]);
  return (
    <Dialog
      className="cp"
      open={open}
      onOpenChange={(o) => !o && onClose()}
      size="lg"
      title={t("设置")}
      closeLabel={t("关闭")}
      initialFocus={langFocus}
      footer={
        <Button className="cp-pill" data-autofocus onClick={onClose}>
          {t("完成")}
        </Button>
      }
    >
      {s && (WEB ? <WebSettingsBody s={s} open={open} /> : <Body s={s} open={open} />)}
    </Dialog>
  );
}

function Body({ s, open }: { s: Settings; open: boolean }) {
  return (
    <div className="cp-set">
      <h3 className="cp-set-h">{t("通用")}</h3>
      <div className="cp-group">
        <Language s={s} />
        <Appearance s={s} />
        <OnClose s={s} />
      </div>

      <h3 className="cp-set-h">{t("下载§设置里的一组")}</h3>
      <div className="cp-group">
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("复制链接时问我要不要下载")}
            description={t("复制了视频链接、1 分钟内回到 Captae 时，在输入框上方问一句")}
            checked={s.clipboard}
            onChange={(e) => setSettings({ clipboard: e.target.checked })}
          />
        </div>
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
        <SaveDir s={s} />
        <FileNameSettings s={s} />
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("每次下载都问我存到哪")}
            description={t("在 Captae 里或者浏览器里点下载时，先弹出窗口选文件夹；订阅和 AI 助手加的不问，存到上面的位置")}
            checked={!!s.askDir}
            onChange={(e) => setSettings({ askDir: e.target.checked })}
          />
        </div>
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("用显卡加速转换")}
            description={t("转换格式、把字幕嵌进画面时用显卡编码，快很多，文件稍大；显卡编不了时自动换回普通编码")}
            checked={s.hwEncode ?? true}
            onChange={(e) => setSettings({ hwEncode: e.target.checked })}
          />
        </div>
        <SponsorSettings s={s} />
      </div>

      <LoginSites s={s} open={open} />

      <h3 className="cp-set-h">{t("网络")}</h3>
      <div className="cp-group">
        <Proxy s={s} open={open} />
      </div>

      {/* 1.0：原来的「下载引擎」换成「Captae Engine」卡（SettingsEngine.tsx） */}
      <EngineCard s={s} open={open} />

      <h3 className="cp-set-h" id="set-ai">
        {t("AI 模型")}
      </h3>
      <div className="cp-group">
        <AiModel s={s} open={open} />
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

      <h3 className="cp-set-h" id="set-subs">
        {t("字幕")}
      </h3>
      <div className="cp-group">
        <Whisper />
      </div>

      {/* 加入 Apple Music 的两组（只在 Mac 版桌面端，work/apple-music/PLAN.md 1.2）：放在「字幕」后面，「在本机对歌词时间」用的就是那里的语音识别 */}
      {isMac && <MusicSettings s={s} open={open} />}

      <SearchSettings open={open} />

      <h3 className="cp-set-h">{t("AI 助手")}</h3>
      <div className="cp-group">
        <div className="cp-set-sw">
          <Switch placement="end" label={t("让 AI 助手使用 Captae")} description={t("Claude、Cursor 等可以帮你下载和找素材")} checked={s.mcpOn} onChange={(e) => setSettings({ mcpOn: e.target.checked })} />
        </div>
      </div>

      {/* 手机 App 发布以前不显示（lib/phones.ts） */}
      {PHONES_ENABLED && <Phones open={open} />}

      <AboutCaptae s={s} />

      <h3 className="cp-set-h">{t("帮助")}</h3>
      <div className="cp-group">
        <Row title={t("上手引导")} sub={t("再看一遍第一次打开时的介绍，侧栏的上手清单也会回来")}>
          <Button variant="secondary" size="sm" className="cp-pill" onClick={restartOnboarding}>
            {t("重新查看")}
          </Button>
        </Row>
      </div>
    </div>
  );
}

/** 界面语言。行标题在英文以外的语言里后面带「· Language」：万一切到看不懂的语言，还找得回来。
 *  下拉框的值「system」= 设置里存空（跟随系统） */
function Language({ s }: { s: Settings }) {
  const wrap = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!refocusLanguage) return;
    refocusLanguage = false;
    langFocus.current = wrap.current?.querySelector<HTMLElement>("button") ?? null;
  }, []);
  useEffect(() => {
    langFocus.current = null;
  }, []);
  const sys = LANGS.find((l) => l.code === getSystemLang())?.name ?? "English";
  // 网页版：跟的是浏览器的语言（服务器在容器里，它的系统语言没有意义）
  const options = [{ value: "system", label: WEB ? t("跟随浏览器（{lang}）", { lang: sys }) : t("跟随系统（{lang}）", { lang: sys }) }, ...LANGS.map((l) => ({ value: l.code, label: l.name }))];
  return (
    <Row
      title={
        <>
          {t("语言")}
          {lang() !== "en" && <span className="cp-set-en"> · Language</span>}
        </>
      }
      sub={t("界面、提示和命令行用的语言")}
    >
      <div ref={wrap} style={{ display: "contents" }}>
        <Select
          size="sm"
          aria-label={lang() === "en" ? "Language" : `${t("语言")} · Language`}
          className="cp-set-select lang"
          value={s.language || "system"}
          onChange={(v) => {
            const language = v === "system" ? "" : v;
            // 真的换了语言才会重新挂载
            refocusLanguage = effectiveLang({ ...s, language }) !== lang();
            setSettings({ language });
          }}
          options={options}
        />
      </div>
    </Row>
  );
}

/** 外观。桌面端存进设置（窗口、菜单和登录窗口也跟着变，src-tauri/src/theme.rs）；网页版只管这个浏览器（lib/theme.ts） */
function Appearance({ s }: { s: Settings }) {
  const [web, setWeb] = useState(webTheme);
  return (
    <Row title={t("外观")} sub={t("浅色、深色，或者跟着系统变")}>
      <Select
        size="sm"
        aria-label={t("外观")}
        className="cp-set-select"
        value={WEB ? web : parseTheme(s.theme)}
        onChange={(v) => {
          const next = parseTheme(v);
          if (WEB) {
            setWeb(next);
            setWebTheme(next);
          } else setSettings({ theme: next === "system" ? "" : next });
        }}
        options={[
          { value: "system", label: t("跟随系统§外观") },
          { value: "light", label: t("浅色") },
          { value: "dark", label: t("深色") },
        ]}
      />
    </Row>
  );
}

/** 点主窗口的关闭以后做什么（src-tauri/src/tray.rs）。没选过时存空，点关闭会问一句（shell/CloseAsk.tsx） */
function OnClose({ s }: { s: Settings }) {
  return (
    <Row title={t("关闭窗口时")} sub={platform === "mac" ? t("留在后台时下载不停，图标还在程序坞里") : t("留在后台时下载不停，窗口收进系统托盘")}>
      <Select
        size="sm"
        aria-label={t("关闭窗口时")}
        className="cp-set-select"
        value={s.onClose === "background" || s.onClose === "quit" ? s.onClose : "ask"}
        onChange={(v) => setSettings({ onClose: v === "ask" ? "" : v })}
        options={[
          { value: "ask", label: t("先问我") },
          { value: "background", label: t("留在后台") },
          { value: "quit", label: t("退出 Captae") },
        ]}
      />
    </Row>
  );
}

function Row({ title, sub, children }: { title: ReactNode; sub?: ReactNode; children?: ReactNode }) {
  return (
    <div className="cp-set-row">
      <div>
        <b>{title}</b>
        {sub && <small>{sub}</small>}
      </div>
      {children ?? <span />}
    </div>
  );
}

/* ---------------- 保存位置 ---------------- */

function SaveDir({ s }: { s: Settings }) {
  const choose = () =>
    invoke<string | null>("choose_save_dir")
      .then((d) => d && notify(t("保存位置已更改"), home(d)))
      .catch((e) => notify(t("没有更改"), errText(e)));
  return (
    <Row title={t("保存位置")} sub={s.saveDir ? home(s.saveDir) : platform === "mac" ? t("按类型存到 影片 / 音乐 / 图片 › Captae") : t("按类型存到 视频 / 音乐 / 图片 › Captae")}>
      <div className="acts">
        {s.saveDir && (
          <Button variant="ghost" size="sm" onClick={() => setSettings({ saveDir: "" })}>
            {t("恢复默认")}
          </Button>
        )}
        <Button variant="secondary" size="sm" className="cp-pill" onClick={choose}>
          {t("更改")}
        </Button>
      </div>
    </Row>
  );
}

/* ---------------- 已登录的网站（第二阶段，后端见 src-tauri/src/login.rs） ---------------- */

/** yt-dlp --cookies-from-browser 读得了的浏览器（Arc 读不了：它的钥匙串项 yt-dlp 解不开）。Safari 只有 macOS 有 */
const BROWSERS = [
  { value: "chrome", label: "Chrome" },
  { value: "safari", label: "Safari" },
  { value: "edge", label: "Edge" },
  { value: "brave", label: "Brave" },
  { value: "firefox", label: "Firefox" },
  { value: "vivaldi", label: "Vivaldi" },
  { value: "opera", label: "Opera" },
  { value: "chromium", label: "Chromium" },
].filter((b) => platform === "mac" || b.value !== "safari");

/** Windows 上的 Chrome、Edge（127 起）给登录信息加了只有它自己能解开的加密（app-bound），yt-dlp 读不了 */
const SEALED = (b: string) => platform === "win" && (b === "chrome" || b === "edge");

/** 读这个浏览器的时候用户要做什么 */
function browserHint(b: string): string {
  if (b === "safari") return t("先在「系统设置 › 隐私与安全性 › 完全磁盘访问权限」里打开 Captae");
  if (b === "firefox") return t("直接读，不用授权");
  if (SEALED(b)) return t("Windows 上读不了：它给登录信息加了只有它自己能解开的加密。建议改读 Firefox");
  if (platform === "win") return t("读的时候要先关掉这个浏览器，它开着时不让别的程序读");
  if (platform === "linux") return t("要用系统的密钥环（GNOME Keyring / KWallet）解密，密钥环锁着时会请你解锁");
  return t("第一次读会弹出钥匙串授权，点「始终允许」");
}

/** 开关下面那句说明：各系统读浏览器登录状态时要注意的不一样 */
const COOKIES_NOTE =
  platform === "mac"
    ? N_("在 Captae 里没登录的网站，用浏览器里的登录状态下载。读 Chrome 会弹出钥匙串授权，读 Safari 要在系统设置里给「完全磁盘访问权限」。YouTube 也只在需要时才带")
    : platform === "win"
      ? N_("在 Captae 里没登录的网站，用浏览器里的登录状态下载。Windows 上的 Chrome、Edge 读不了（加了只有它们自己能解开的加密），建议读 Firefox。YouTube 也只在需要时才带")
      : N_("在 Captae 里没登录的网站，用浏览器里的登录状态下载。读 Chrome 这类浏览器要用系统的密钥环（GNOME Keyring / KWallet）。YouTube 也只在需要时才带");

/** 每一行的第二行字：什么时候登录的、登录以后有什么用（gain、note 是后端按当时的语言写好的） */
function siteNote(x: LoginSite): string {
  const day = dayLabel(x.at);
  if (x.state === "in") return [day && t("{day}登录", { day }), x.gain].filter(Boolean).join(" · ");
  if (x.state === "verified") return day ? t("{day}验证过", { day }) : t("验证过");
  return x.note || x.gain || "";
}

const siteState = (x: LoginSite) => (x.state === "in" ? t("已登录") : x.state === "verified" ? t("验证过") : t("没有登录"));

/** 导入 cookies.txt 的结果（src-tauri/src/login.rs 的 login_import_cookies）：导进了哪几个网站各几个、几个网站不认得没导入、重试了几个下载 */
type CookieImport = { sites: { site: string; name: string; count: number; state: "in" | "verified" }[]; others: number; expired: number; retried: number };

/** 导入以后提示条上的说明：哪几个网站各几个；另外几个网站没导入；几个过期的没导入；几个下载接着下了。几句独立的话，按语言用「，」或「, 」隔开 */
function importNote(r: CookieImport): string {
  return [
    joinList(r.sites.map((x) => t("{site} {n} 个§导入 cookies.txt 以后：这个网站导入了几个 cookie", { site: tAny(x.name), n: x.count }))),
    r.others ? t("另外{n}个网站 Captae 不认得，没有导入", { n: r.others }) : "",
    r.expired ? t("{n}个过期的 cookie 没有导入", { n: r.expired }) : "",
    r.retried ? t("{n}个任务接着下载", { n: r.retried }) : "",
  ]
    .filter(Boolean)
    .join(t("，§两句说明之间的分隔"));
}

function LoginSites({ s, open }: { s: Settings; open: boolean }) {
  const [sites, setSites] = useState<LoginSite[] | null>(null);
  const [other, setOther] = useState(false);
  const [url, setUrl] = useState("");
  const [importing, setImporting] = useState(false);
  const load = () =>
    invoke<LoginSite[]>("login_sites")
      .then(setSites)
      .catch(() => setSites(null));
  useEffect(() => {
    if (open) load();
    else setOther(false);
  }, [open]);
  // 在登录窗口里登录好了、清除了、关了：刷新这一组
  useEffect(() => onEvent("login", (ev) => void (open && ev.state !== "open" && load())), [open]);
  if (!sites) return null;
  // 网站名存的是中文原文（哔哩哔哩），显示时翻译；YouTube 这类没有译文的原样显示
  const logout = (x: LoginSite) =>
    invoke("login_logout", { site: x.site })
      .then(() => {
        notify(x.state === "verified" ? t("已清除{site}的验证", { site: tAny(x.name) }) : t("已退出{site}", { site: tAny(x.name) }), t("这台电脑上存的登录状态已经删掉"));
        return load();
      })
      .catch((e) => notify(t("没有退出"), errText(e)));
  // 导入 cookies.txt（issue #17）：选文件、解析、写进登录存储都在后端；没选文件回 null
  const importFile = () => {
    setImporting(true);
    invoke<CookieImport | null>("login_import_cookies")
      .then((r) => {
        if (!r) return;
        notify(t("导入了{n}个网站的登录状态", { n: r.sites.length }), importNote(r));
        return load();
      })
      .catch((e) => notify(t("没有导入"), errText(e)))
      .finally(() => setImporting(false));
  };
  const typed = normalizeUrl(url);
  const openOther = () => {
    if (!typed) return;
    openSiteLogin({ url: typed }).then((ok) => {
      if (ok) {
        setUrl("");
        setOther(false);
      }
    });
  };
  const browser = s.cookiesFromBrowser ?? "";
  // 打开开关时先用上手引导里选的浏览器（Arc 读不了，换成 Chrome）；Windows 上 Chrome、Edge 读不了，先用 Firefox
  const picked = BROWSERS.some((b) => b.value === s.browser) ? s.browser : "chrome";
  const firstBrowser = SEALED(picked) ? "firefox" : picked;
  return (
    <>
      <h3 className="cp-set-h">{t("已登录的网站")}</h3>
      <p className="cp-set-p">{t("在 Captae 里登录过的网站。登录状态只存在这台电脑上；AI 助手看不到，它让 Captae 下载时和你自己下载一样会带上。")}</p>
      <div className="cp-group">
        {sites.map((x) => (
          <div className="cp-set-row cp-site" key={x.site}>
            <div className="who">
              <SiteIcon site={x.site} size={16} />
              <div>
                <b>
                  {tAny(x.name)}
                  <span className={`st${x.state !== "out" ? " on" : ""}`}>{siteState(x)}</span>
                </b>
                {siteNote(x) && <small>{siteNote(x)}</small>}
              </div>
            </div>
            {x.state === "out" ? (
              <Button variant="secondary" size="sm" className="cp-pill" onClick={() => openSiteLogin({ site: x.site })}>
                {t("登录")}
              </Button>
            ) : (
              <Button variant="ghost" size="sm" icon={<Icon icon={Logout01Icon} size={14} />} onClick={() => logout(x)}>
                {x.state === "verified" ? t("清除") : t("退出")}
              </Button>
            )}
          </div>
        ))}
        <div className="cp-site-more">
          <Button variant="ghost" size="sm" icon={<Icon icon={Add01Icon} size={14} />} aria-expanded={other} onClick={() => setOther(!other)}>
            {t("登录其他网站")}
          </Button>
          <Tooltip content={t("选一个 Netscape 格式的 cookies.txt（浏览器扩展、yt-dlp 导出的都行）。只导入 Captae 认得的网站，登录状态只存在这台电脑上")}>
            <Button variant="ghost" size="sm" loading={importing} icon={<Icon icon={FileImportIcon} size={14} />} onClick={importFile}>
              {t("导入 cookies.txt…")}
            </Button>
          </Tooltip>
        </div>
        <Collapse open={other}>
          <div className="cp-site-other">
            <TextField
              size="sm"
              aria-label={t("要登录的网站")}
              placeholder={t("网址，比如 https://www.example.com")}
              value={url}
              inputClassName="mono"
              onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && openOther()}
              error={url.trim() && !typed ? t("这不像一个网址") : undefined}
            />
            <Button variant="secondary" size="sm" className="cp-pill" disabled={!typed} onClick={openOther}>
              {t("打开")}
            </Button>
          </div>
        </Collapse>
      </div>
      <div className="cp-group cp-group-next">
        <div className="cp-set-sw">
          <Switch
            placement="end"
            label={t("也读取浏览器里的登录状态")}
            description={t(COOKIES_NOTE)}
            checked={!!browser}
            onChange={(e) => setSettings({ cookiesFromBrowser: e.target.checked ? firstBrowser : "" })}
          />
        </div>
        <Collapse open={!!browser}>
          <Row title={t("从哪个浏览器读")} sub={browserHint(browser)}>
            <Select size="sm" aria-label={t("从哪个浏览器读")} className="cp-set-select" value={browser || firstBrowser} onChange={(v) => setSettings({ cookiesFromBrowser: v })} options={BROWSERS} />
          </Row>
        </Collapse>
      </div>
    </>
  );
}

/* ---------------- 网络 ---------------- */

// 认带用户名密码的写法（socks5://user:pass@host:1080），后端是认的；和网页版的 web/first/api.ts 同一条
const PROXY_RE = /^(https?|socks5h?):\/\/([^\s:@/]+(:[^\s@/]*)?@)?[^\s:@/]+:\d{2,5}\/?$/i;

function Proxy({ s, open }: { s: Settings; open: boolean }) {
  const mode = s.proxyMode ?? "system";
  const [net, setNet] = useState<ProxyStatus | null>(null);
  useEffect(() => {
    if (open)
      invoke<ProxyStatus>("proxy_status")
        .then(setNet)
        .catch(() => setNet(null));
  }, [open, mode, s.proxyUrl]);
  const sys = net?.system;
  const sysAddr = sys?.https || sys?.http || (sys?.socks ? `socks5://${sys.socks}` : "");
  const sub =
    mode === "none"
      ? t("不经过代理，直接连接")
      : mode === "manual"
        ? t("用下面填的地址")
        : !net
          ? t("跟随系统设置")
          : sys?.pac
            ? t("跟随系统：系统用的是自动代理配置（PAC），Captae 按直连处理")
            : sysAddr
              ? t("跟随系统：{addr}", { addr: sysAddr })
              : t("跟随系统：系统里没有设代理");
  return (
    <>
      <Row title={t("代理")} sub={sub}>
        <Select
          size="sm"
          aria-label={t("代理")}
          className="cp-set-select wide"
          value={mode}
          onChange={(v) => setSettings({ proxyMode: v as Settings["proxyMode"] })}
          options={[
            { value: "system", label: t("跟随系统") },
            { value: "none", label: t("不用代理") },
            { value: "manual", label: t("手动填写") },
          ]}
        />
      </Row>
      <Collapse open={mode === "manual"}>
        <div className="cp-set-fields">
          <LazyField
            k="proxyUrl"
            value={s.proxyUrl ?? ""}
            label={t("代理地址")}
            placeholder={t("http://127.0.0.1:7890 或 socks5://127.0.0.1:1080")}
            check={(v) => (v && !PROXY_RE.test(v) ? t("要写成 协议://地址:端口，比如 http://127.0.0.1:7890") : undefined)}
          />
        </div>
      </Collapse>
      {/* socks 代理下哪些不一样（后端 net.rs 的 status.through）：直链不交给 aria2，只下一段、录部分直播用不了 */}
      <Collapse open={!!net?.socks && net.through?.ffmpeg === false}>
        <p className="cp-set-foot">{t("socks 代理下，直链用 Captae 自己的下载器（不走 aria2 加速）；「只下一段」和录一部分直播不支持 socks，要用的话换成 http 代理")}</p>
      </Collapse>
    </>
  );
}

/* ---------------- 关于 Captae：版本和 Captae 自己的更新（lib/appUpdate.ts，后端 src-tauri/src/app_update.rs） ---------------- */

/** 「关于 Captae」下面的说明：有新版（能下、下载中、下好了）时看新版本有什么，平时看这一版有什么。点了才展开（Collapse，低频，MOTION.md 1.2） */
function AboutNotes({ st }: { st: AppUpdateStatus }) {
  const [open, setOpen] = useState(false);
  const next = !!st.latest && (st.state === "available" || st.state === "downloading" || st.state === "ready");
  const items = next ? upcomingNotes(st.notes) : notesOf(st.current);
  if (!items.length) return null;
  return (
    <div className="cp-set-notes">
      <button className="cp-link" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        {open ? t("收起说明") : next ? t("{version} 有什么新内容", { version: st.latest ?? "" }) : t("这一版有什么新内容")}
      </button>
      <Collapse open={open}>
        <NoteList items={items} />
      </Collapse>
    </div>
  );
}

function AboutCaptae({ s }: { s: Settings }) {
  const st = useApp((x) => x.appUpdate);
  // 后端没有这个命令（演示数据没开、老版本）时整组不显示
  if (!st) return null;
  const v = st.latest ?? "";
  const failed = st.error && st.state !== "checking" && st.state !== "downloading" && st.state !== "installing";
  let sub: ReactNode;
  let action: ReactNode = null;
  const pill = (label: string, run: () => void, loading = false) => (
    <Button variant="secondary" size="sm" className="cp-pill" loading={loading} onClick={run}>
      {label}
    </Button>
  );
  if (st.state === "checking") {
    sub = t("正在检查…");
    action = pill(t("检查更新"), checkUpdate, true);
  } else if (st.state === "downloading") {
    sub = t("正在下载 {version}", { version: v });
  } else if (st.state === "installing") {
    sub = t("正在安装 {version}…", { version: v });
  } else if (st.state === "ready") {
    sub = st.error?.step === "install" ? t("{version} 已下载好，上次没装成：{error}", { version: v, error: st.error.message }) : t("{version} 已下载好，重新打开就是新版", { version: v });
    action = pill(t("重新打开§装上新版、重新打开 Captae 的按钮，要短"), requestRestart);
  } else if (st.blocked && st.blocked !== "unsupported" && st.state === "available") {
    sub = `${t("有新版本 {version}", { version: v })} · ${blockedText(st.blocked)}`;
    action = pill(t("去下载页"), () => openRelease(v));
  } else if (st.state === "available") {
    sub = failed && st.error?.step !== "check" ? t("有新版本 {version} · 上次没更新成：{error}", { version: v, error: st.error!.message }) : t("有新版本 {version}", { version: v });
    action = pill(failed ? t("再试一次") : t("下载并更新"), () => void downloadUpdate());
  } else if (st.blocked) {
    // 装不了的版本：只说现在是什么版本、为什么不能自动更新，检查和下载交给 Release 页
    sub = blockedText(st.blocked);
    action = pill(t("去下载页"), () => openRelease(null));
  } else {
    sub =
      st.error?.step === "check"
        ? t("上次没检查成：{error}", { error: st.error.message })
        : st.lastCheck
          ? t("已经是最新的 · 上次检查：{when}", { when: whenLabel(st.lastCheck) })
          : t("还没有检查过更新");
    action = pill(t("检查更新"), checkUpdate);
  }
  return (
    <>
      <h3 className="cp-set-h">{t("关于 Captae")}</h3>
      <div className="cp-group">
        <div className="cp-set-row">
          <div>
            <b>Captae {st.current}</b>
            <small>{sub}</small>
            {st.state === "downloading" && (
              <div className="cp-tprog">
                <ProgressBar p={st.progress ?? 0} indeterminate={st.progress == null} tick={250} label={t("下载新版本")} />
                <span className="num">{st.progress != null ? `${Math.round(st.progress * 100)}%` : ""}</span>
              </div>
            )}
          </div>
          {action ?? <span />}
        </div>
        <AboutNotes st={st} />
        {hasCommunity() && <CommunityRow />}
        {st.blocked !== "unsupported" && st.blocked !== "test" && (
          <div className="cp-set-sw">
            <Switch
              placement="end"
              label={t("自动更新 Captae")}
              description={
                st.kind === "deb"
                  ? t("有新版本时在后台下载好，点「重新打开」装上（要输入密码）。只连接 GitHub 查版本，不发送任何个人信息")
                  : t("有新版本时在后台下载好，下次打开 Captae 就是新版。只连接 GitHub 查版本，不发送任何个人信息")
              }
              checked={s.appAutoUpdate ?? true}
              onChange={(e) => {
                const on = e.target.checked;
                // 打开时已经知道有新版：设置存好以后马上开始下载（后端按 settings.json 里的开关决定下不下）
                void setSettings({ appAutoUpdate: on }).then(() => {
                  if (on && st.state === "available" && !st.blocked) void checkUpdate();
                });
              }}
            />
          </div>
        )}
      </div>
    </>
  );
}

/** 用户交流群：打开时邀请过一次，之后从这里找二维码（lib/community.ts） */
function CommunityRow() {
  const [busy, setBusy] = useState(false);
  return (
    <Row title={t("用户交流群")} sub={t("微信群和 QQ 群，问问题、提建议、聊用法")}>
      <Button variant="secondary" size="sm" className="cp-pill" loading={busy} onClick={() => (setBusy(true), void openCommunity().finally(() => setBusy(false)))}>
        {t("看二维码")}
      </Button>
    </Row>
  );
}

/* ---------------- 下载引擎 ---------------- */

/* ---------------- 字幕：语音转文字、翻译 ---------------- */

function Whisper() {
  const { state, model, task } = useWhisper();
  const m = modelInfo(model);
  const sub =
    state === "checking"
      ? t("正在检查…")
      : state === "ready"
        ? t("可以用 · 在这台电脑上识别，不上传")
        : state === "need_model"
          ? t("「{name}」模型还没下载 · {size}", { name: m.label, size: m.model })
          : state === "installing"
            ? task?.note || t("正在准备…")
            : t("给没有字幕的视频生成字幕 · 要下载 {size}", { size: m.full });
  return (
    <div className="cp-set-row">
      <div>
        <b>{t("语音转文字")}</b>
        <small>{sub}</small>
        {/* 群里有人下了识别模型，以为就能翻译了（2026-12-30） */}
        <small>{t("只把声音转成原文，不翻译；翻译用的是设置里的 AI 模型")}</small>
        {state === "installing" && (
          <div className="cp-tprog">
            <ProgressBar p={(task?.pct ?? 0) / 100} indeterminate={!task || task.pct <= 0} tick={900} label={t("安装语音识别")} />
            <span className="num">{etaText(task?.eta) || `${Math.round(task?.pct ?? 0)}%`}</span>
          </div>
        )}
      </div>
      <div className="acts">
        <Select
          size="sm"
          aria-label={t("识别模型")}
          className="cp-set-select"
          value={model}
          disabled={state === "installing"}
          onChange={(v) => setSettings({ whisperModel: v })}
          options={WHISPER_MODELS.map((x) => ({ value: x.value, label: x.label, description: x.model }))}
        />
        {(state === "need_model" || state === "need_install") && (
          <Button variant="secondary" size="sm" className="cp-pill" onClick={installWhisper}>
            {state === "need_model" ? t("下载") : t("安装")}
          </Button>
        )}
      </div>
    </div>
  );
}

/* ---------------- AI 模型（字幕翻译、素材库整理共用；core llm.rs） ---------------- */

/** 不加密的 http、又不是这台电脑：密钥和发过去的内容在网络上是明文。照样能用（局域网里的 Ollama 常这样），给一句提示 */
const plainRemote = (url: string) => {
  try {
    const u = new URL(url.trim());
    const h = u.hostname.replace(/^\[|\]$/g, "");
    return u.protocol === "http:" && !(h === "localhost" || h.endsWith(".localhost") || /^127\./.test(h) || h === "::1");
  } catch {
    return false;
  }
};

type LlmTest = { st: "idle" | "run" } | { st: "ok"; ms: number; vision: boolean } | { st: "err"; msg: string };

function AiModel({ s, open }: { s: Settings; open: boolean }) {
  const [fields, setFields] = useState(false);
  const [test, setTest] = useState<LlmTest>({ st: "idle" });
  const preset = presetOf(s.llmBaseUrl);
  const set = !!(s.llmBaseUrl && s.llmModel);
  // 要密钥的那几家选好了、密钥还空着：用不了，说出来（原来这一行和填好了的一样，翻译时才报 401）
  const noKey = llmState(s) === "key";
  const plain = plainRemote(s.llmBaseUrl);
  // 从「用 AI 整理」跳过来：滚到这一组、把填写的地方打开
  useEffect(() => {
    if (!open || takeSettingsAt() !== "ai") return;
    setFields(true);
    requestAnimationFrame(() => document.getElementById("set-ai")?.scrollIntoView({ block: "start" }));
  }, [open]);
  // 填写的地方展开以后（Collapse 270ms）整块滚到看得见：这一组在设置靠下的位置，原来密钥那一栏留在弹窗下沿外面，选好服务就像填完了
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open || !fields) return;
    const id = window.setTimeout(() => box.current?.scrollIntoView({ block: "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" }), 300);
    return () => clearTimeout(id);
  }, [open, fields]);
  // 换了地址、模型、密钥：上次测的结果不算了
  useEffect(() => setTest({ st: "idle" }), [s.llmBaseUrl, s.llmModel, s.llmKeyHint]);

  const vision = s.llmVision === "yes" ? t("能看图") : s.llmVision === "no" ? t("不能看图") : "";
  const sub = set
    ? [preset?.name ?? bare(s.llmBaseUrl).slice(0, 40), s.llmModel, noKey ? t("还没填密钥") : vision].filter(Boolean).join(" · ")
    : t("用你自己的模型服务和密钥：字幕翻译、素材库整理会用到");

  const runTest = () => {
    setTest({ st: "run" });
    invoke<{ ms: number; vision: boolean }>("llm_test")
      .then((r) => setTest({ st: "ok", ms: r.ms, vision: r.vision }))
      .catch((e) => setTest({ st: "err", msg: errText(e) }));
  };

  return (
    <>
      <Row title={t("模型服务")} sub={sub}>
        <div className="acts">
          <Select
            size="sm"
            aria-label={t("模型服务")}
            className="cp-set-select"
            value={preset?.id ?? (s.llmBaseUrl ? "custom" : "")}
            placeholder={t("选一个")}
            onChange={(v) => {
              setFields(true);
              const p = LLM_PRESETS.find((x) => x.id === v);
              if (p) setSettings({ llmBaseUrl: p.url, llmModel: p.model || (presetOf(s.llmBaseUrl)?.id === p.id ? s.llmModel : "") });
            }}
            options={[...LLM_PRESETS.map((p) => ({ value: p.id, label: p.name, description: p.local ? t("在这台电脑上跑") : undefined })), { value: "custom", label: t("其他（自己填）") }]}
          />
          <Button variant="secondary" size="sm" className="cp-pill" aria-expanded={fields} onClick={() => setFields(!fields)}>
            {fields ? t("收起") : set ? t("修改") : t("填写")}
          </Button>
        </div>
      </Row>
      <Collapse open={fields}>
        <div className="cp-set-fields" ref={box}>
          <LazyField k="llmBaseUrl" value={s.llmBaseUrl} label={t("接口地址")} placeholder="https://api.deepseek.com" />
          <LazyField k="llmModel" value={s.llmModel} label={t("模型")} placeholder={preset?.placeholder ?? "deepseek-flash"} />
          <KeyField hint={s.llmKeyHint ?? ""} local={!!preset?.local} />
          {preset?.keyUrl && !s.llmKeyHint && (
            <p className="cp-set-keyhelp">
              <button className="cp-link" onClick={() => openUrl(preset.keyUrl!).catch((e) => notify(t("没有打开网页"), errText(e)))}>
                {t("去 {name} 的网站申请密钥", { name: preset.name })}
              </button>
            </p>
          )}
          <div className="cp-set-test">
            <Button variant="secondary" size="sm" className="cp-pill" disabled={!set || noKey || test.st === "run"} onClick={runTest}>
              {test.st === "run" ? t("正在测试") : t("测试连接")}
            </Button>
            <span className="cp-set-test-r" data-tone={test.st === "err" ? "err" : test.st === "idle" && plain ? "warn" : undefined} aria-live="polite">
              {test.st === "ok"
                ? test.vision
                  ? t("连上了 · {s} 秒 · 能看图", { s: (test.ms / 1000).toFixed(1) })
                  : t("连上了 · {s} 秒 · 不能看图，整理时只看文字", { s: (test.ms / 1000).toFixed(1) })
                : test.st === "err"
                  ? test.msg
                  : plain
                    ? t("这个地址不加密（http），密钥和发过去的内容在网络上别人看得到")
                    : t("密钥只存在这台电脑上，只发给上面这个地址")}
            </span>
          </div>
        </div>
      </Collapse>
    </>
  );
}

/** 密钥：后端不把它发给界面，这里只显示「已设置 …3f9a」。填了新的离开输入框（或回车）才保存；「清除」删掉 */
function KeyField({ hint, local }: { hint: string; local: boolean }) {
  const [v, setV] = useState("");
  const save = () => {
    const val = v.trim();
    if (!val) return;
    setSettings({ llmApiKey: val });
    setV("");
  };
  return (
    <div className="cp-set-key">
      <TextField
        size="sm"
        label={local ? t("密钥（本地的可以不填）") : t("密钥")}
        placeholder={hint ? t("已设置 {hint}，填新的会换掉", { hint }) : "sk-…"}
        type="password"
        value={v}
        inputClassName="mono"
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setV(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => e.key === "Enter" && save()}
      />
      {hint && (
        <Button variant="ghost" size="sm" onClick={() => setSettings({ llmApiKey: "" })}>
          {t("清除")}
        </Button>
      )}
    </div>
  );
}

/** 输入框：打字时只改本地，离开输入框（或回车）才保存，免得每个字都写一次设置 */
function LazyField({
  k,
  value,
  label,
  placeholder,
  type,
  check,
}: {
  k: "llmBaseUrl" | "llmModel" | "proxyUrl";
  value: string;
  label: string;
  placeholder?: string;
  type?: string;
  check?: (v: string) => string | undefined;
}) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  const err = check?.(v.trim());
  const save = () => {
    const val = v.trim();
    if (!err && val !== value) setSettings({ [k]: val } as Partial<Settings>);
  };
  return (
    <TextField
      size="sm"
      label={label}
      placeholder={placeholder}
      type={type}
      value={v}
      error={err}
      inputClassName="mono"
      spellCheck={false}
      autoComplete="off"
      onChange={(e) => setV(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && save()}
    />
  );
}

// —— D2 网页版 开始：网页版的设置（web/Settings.tsx）直接用这里的几块（语言、AI 模型、语音转文字、一行的版式），不另抄一份
export { AiModel as SetAiModel, Appearance as SetAppearance, Language as SetLanguage, Row as SetRow, Whisper as SetWhisper };
// —— D2 网页版 结束
