// 和后端（crates/captae-core）序列化出来的 JSON 一一对应。
// 后端只加字段、不改旧字段，所以这一轮新加的字段（fail、choose、entries……）都写成可选，旧数据也能显示。

export type JobState = "queue" | "run" | "pause" | "done" | "failed";
export type Phase = "probe" | "pick" | "dl" | "merge" | "post" | "done";
export type Engine = "yt-dlp" | "aria2" | "M3U8";
/** 分片状态：0 还没开始 / 1 正在下载 / 2 已下载 / 3 正在重新下载 / 4 没下载成功 */
export type SegState = 0 | 1 | 2 | 3 | 4;
/** [时间戳毫秒, 文字, 级别] */
export type LogLine = [number, string, "" | "warn" | "err"];
/** M3U8 的一档清晰度 */
export type Variant = { r: string; p: string; b: number; mb: number };

export type ErrorCode =
  | "need_login"
  | "need_verify"
  | "drm"
  | "geo"
  | "blocked"
  | "unavailable"
  | "unsupported"
  | "no_media"
  | "live_upcoming"
  | "live"
  | "rate_limited"
  | "network"
  | "disk"
  | "tool"
  | "unknown";

/** 一次失败：错误码 + 给人看的一句话 + 原文（第一阶段加的，见 errors.rs 的 Failure::to_json） */
/** site：后端说法里用的网站名字（「芒果TV」「哔哩哔哩」），按钮「登录芒果TV」用同一个；认不出的网站没有，界面退回主机名 */
/** reason：同一个错误码下的细分（image_post 图片帖、radio 电台流）；brief：去掉「可以用浏览器插件在网页里下」的短说法（errors.rs）。
 *  message 跟着界面语言变，判断情况用 code、reason，不要看 message 里的字 */
export type Failure = { code: ErrorCode; message: string; raw?: string; action?: string; next?: string; startsAt?: number; site?: string; reason?: string; brief?: string };

/** 播放列表、多视频帖子里的一条（model.rs 的 Entry）。选好以后把 id 传给 choose_entries */
export type Entry = { id: string; title: string; dur?: number | null; thumb?: string | null; url: string; n: number; item?: number };

export type Job = {
  id: number;
  title: string;
  /** 标题还是读取前的占位（「youtube.com · 正在读取标题…」，跟着界面语言变），真标题还没拿到 */
  untitled?: boolean;
  /** 这一次读取信息从什么时候开始（毫秒） */
  probeAt?: number;
  /** 不带协议的地址，显示用 */
  src: string;
  url: string;
  plat?: string;
  eng: Engine;
  fmt: string;
  dur: string;
  thumb?: string;
  audio: boolean;
  /** MB */
  size: number;
  got: number;
  /** MB/s */
  speed: number;
  state: JobState;
  phase: Phase;
  pri: number;
  /** 用户手动开始的，不排队 */
  boost: boolean;
  err?: string;
  when?: string;
  doneAt?: number;
  log: LogLine[];
  segs?: SegState[];
  tries?: number[];
  vars?: Variant[];
  vIdx: number;
  /** 清晰度倒计时结束的时刻（毫秒） */
  pickUntil?: number;
  /** 合并 / 后处理进度 0–100 */
  merge: number;
  /** 网页版、存到对象存储时：下好了，正在传到对象存储（这时 merge 是传的百分比） */
  storing?: boolean;
  path?: string;
  assetId?: number;
  fail?: Failure;
  /** 只下一段（任务的 fmt 后面也写着「只下 1:23–4:56」） */
  section?: Section;
  /** 图集（小红书图文、抖音图集）：一共几张、下好几张、其中几张实况、几张没下成 */
  gallery?: { n: number; done: number; live?: number; failed?: number };
  /** 停在选条目时，这个列表是什么：频道、播放列表、播客能订阅；多视频帖子是 post */
  listKind?: "channel" | "playlist" | "podcast" | "post";
  /** 播放列表 / 多视频帖子：停在 state=pause、phase=probe，等用户选条目 */
  choose?: boolean;
  entries?: Entry[];
  /** 这个视频属于哪个播放列表（YouTube watch?v=…&list=…，默认只下这一个）。B 站分 P：index 是第几 P，count 是一共几 P（读不到就没有） */
  playlist?: { id: string; url: string; count?: number; index?: number };
  /** 读取时认出来是正在进行的直播，而且要从现在开始录（record_live） */
  live?: boolean;
  /** 录直播（model.rs 的 Rec）：since 开始录的时刻；until 停下的时刻；secs 录了几秒（整理好以后才有）；
   *  stopping 点了「停止并保存」、正在保存；interrupted 录制被中断（Captae 退出时还在录，下次打开才整理好） */
  rec?: { since: number; until?: number; raw?: string; out?: string; secs?: number; stopping?: boolean; interrupted?: boolean; max?: number; full?: boolean };
  /** 网站要求放慢（rate_limited）时，什么时候自动重试（毫秒） */
  retryAt?: number;
  /** 从哪台手机加的（手机名，「iPhone」）：任务行上写「来自 iPhone」（crates/captae-remote，model.rs 的 from） */
  from?: string;
};

export type Settings = {
  concurrency: number;
  threads: number;
  clipboard: boolean;
  mcpOn: boolean;
  adv: boolean;
  toolsOff: string[];
  pickSeconds: number;
  whisperModel: string;
  /** 「AI 模型」（OpenAI 兼容接口，字幕翻译和素材库分类共用，core llm.rs） */
  llmBaseUrl: string;
  llmModel: string;
  /** 密钥后端不发给界面（存在 secrets.json）；只在填新的时候往回发 */
  llmApiKey?: string;
  /** 密钥的提示「…3f9a」，空 = 没填 */
  llmKeyHint?: string;
  /** 这个模型能不能看图：空 = 不知道 / yes / no（「测试连接」测出来） */
  llmVision?: string;
  /** 素材库整理过以后，新下载的自动放进分类 */
  aiAutoCategorize?: boolean;
  /** 分类时，看不出内容的素材附上封面给模型看 */
  aiSendCovers?: boolean;
  /** 重新编码成 H.264 时先用显卡（转换、嵌字幕、精确剪、拼接），默认开；显卡编不了自动换回普通编码 */
  hwEncode?: boolean;
  /** 看过「下载微信视频号之前」的说明（会用元宝账号、画质是预览档），以后不再问 */
  channelsAck?: boolean;
  ytdlpPath: string;
  ffmpegPath: string;
  aria2Path?: string;
  pythonPath: string;
  ytdlpUseAria2?: boolean;
  saveDir: string;
  browser: string;
  jsRuntimePath?: string;
  autoUpdate?: boolean;
  /** 自动更新 Captae 本身（和上面下载引擎的 autoUpdate 是两回事，后端 app_update.rs） */
  appAutoUpdate?: boolean;
  proxyMode?: "system" | "none" | "manual";
  proxyUrl?: string;
  /** 也读取浏览器里的登录状态（yt-dlp --cookies-from-browser）：空 = 不读；chrome / safari / edge / brave / firefox / vivaldi / opera / chromium */
  cookiesFromBrowser?: string;
  /** 界面语言：空 = 跟随系统；zh-CN / en / zh-TW / ja / ko / es / fr / de（i18n/index.ts 的 LANGS） */
  language?: string;
};

/** 浏览器插件发现的资源 */
export type Sniffed = {
  t: string;
  m: string;
  host: string;
  url: string;
  /** 图标：list(m3u8) / film / music / image */
  i: string;
  page_url: string;
  page_title: string;
  size?: number | null;
  content_type?: string | null;
  variants: string[];
  headers: Record<string, string>;
  at: number;
};

export type Preset = { name: string; steps: string[]; agent: boolean; dir?: string };

export type AddRequest = {
  url: string;
  quality?: string | null;
  format?: string | null;
  audio_only?: boolean;
  preset?: string | null;
  output_dir?: string | null;
  page_url?: string | null;
  page_title?: string | null;
  headers?: Record<string, string>;
  from_sniff?: boolean;
  origin?: string;
  /** 正在进行的直播：从现在开始录（失败码 live 的「从现在开始录」按钮用；字段名等第一阶段日志确认） */
  record_live?: boolean;
  /** 浏览器插件带来的 cookies（chrome.cookies.getAll 的结果）和 User-Agent。只给这一次下载用，桌面端界面自己不用 */
  cookies?: unknown[];
  user_agent?: string | null;
  /** 只下一段（issue #4） */
  section?: Section | null;
};

/** 只下视频里的一段（秒）：end 不写就下到最后；precise 精确到帧（重新编码，慢） */
export type Section = { start: number; end?: number | null; precise?: boolean };

/** 后台任务（转换、字幕、剪辑、预设、安装语音识别）的进度 */
export type TaskStatus = {
  id: number;
  kind: string;
  title: string;
  assetId?: number;
  pct: number;
  st: "run" | "ok" | "err" | "cancel";
  result?: unknown;
  err?: string;
  note?: string;
  eta?: number;
  /** 对哪个网页做的（插件按网址下字幕的 subs 任务有） */
  src?: string;
  /** 分成几步做的任务现在在第几步：[第几步, 共几步]（按剪辑方案导出：第几段、共几段） */
  step?: [number, number];
};

/** AI 助手调用记录 */
export type CallRecord = { id: number; at: number; who: string; tool: string; args: unknown; st: "run" | "ok" | "err"; res?: unknown; ms?: number | null };

/** 素材库的一个分类和它下面有几条（core library.rs 的 Category） */
export type Category = { id: number; name: string; desc: string; sort: number; by: "ai" | "user" | string; count: number };

export type Boot = {
  /** 系统的首选语言里第一个支持的（都不支持时 en）；settings.language 为空时用它 */
  systemLang?: string;
  /** 后端现在用的语言（测试时环境变量 CAPTAE_LANG 能改它） */
  lang?: string;
  settings: Settings;
  jobs: Job[];
  sniffed: Sniffed[];
  presets: Preset[];
  libraryCount: number;
  /** 素材库的分类（core library.rs 的 Category） */
  categories?: Category[];
  tools: { name: string; label: string }[];
  calls: CallRecord[];
  mcpCommand: unknown;
};

export type CaptaeEvent =
  | { type: "job"; job: Job }
  | { type: "job_removed"; id: number }
  | { type: "subs"; fresh: number; news: { id: number; title: string; n: number; held?: boolean }[] }
  | { type: "finished"; id: number; title: string; path: string; asset_id?: number | null }
  | { type: "library" }
  | { type: "agent_call"; call: CallRecord }
  | { type: "sniffed"; item: Sniffed }
  | { type: "clipboard"; url: string }
  | { type: "task"; task: TaskStatus }
  | { type: "settings"; settings: Settings }
  /** 预设试运行的一步（agent_cmds.rs preset_trial；step 是 presets.rs StepResult） */
  | { type: "preset_step"; task: number; step: { index: number; step: string; status: "run" | "ok" | "skip" | "err"; detail: string; output?: string } }
  /** 登录窗口：开始等（open）、登录好了 / 点了完成（done，retried 是重试了几个任务）、关了（closed）。jobs 是等着这个网站的任务 */
  | { type: "login"; state: "open" | "done" | "closed"; site: string; name: string; kind: "login" | "verify"; jobs: number[]; retried: number; how?: "login" | "verify" | null }
  /** 只提示一次的事（比如第一次用 YouTube 账号下载） */
  | { type: "notice"; key: string; title: string; text: string }
  /** 「设置 › 手机」有变化：配对了、撤销了、手机连上 / 断开、开关变了（src-tauri/src/remote_cmds.rs）。页面收到后再调 remote_status */
  | { type: "remote" }
  /** Captae 自己的更新状态变了（src-tauri/src/app_update.rs） */
  | { type: "app_update"; status: AppUpdateStatus }
  /** 搜画面的状态变了：模型下载的进度、看到第几条素材、暂停 / 继续（core vision/） */
  | { type: "frame_index"; status: FrameIndex };

/** 搜画面的状态（core vision/mod.rs 的 Status；frame_index_status、frame_index_set 回的，library_frames_search 的结果里也带一份） */
export type FrameIndex = {
  enabled: boolean;
  /** 这个程序算不算得了（Linux、Windows 上找不到 ONNX Runtime 的库时是 false）。false 时界面上不出现搜画面 */
  available: boolean;
  model: {
    name: string;
    /** 要下多少字节。跟着平台用的精度走：macOS 是 int8 的 412 MB，Linux、Windows 是 fp16 的 785 MB */
    bytes: number;
    have: boolean;
    downloading: { done: number; total: number } | null;
    /** 上一次没下成的原因 */
    error?: string | null;
    /** 模型在、但在这台电脑上用不了的原因（模型自检没过或者没做成）。有它时不建索引、不出画面结果，界面上说明一句 */
    unusable?: string | null;
  };
  /** 已经看了多少条素材，一共多少条（视频和图片） */
  indexed: number;
  total: number;
  frames: number;
  paused: boolean;
};

/** Captae 自己的更新（app_update_status / app_update_check / app_update_download，src-tauri/src/app_update.rs 的 Status） */
export type AppUpdateStatus = {
  current: string;
  state: "idle" | "checking" | "downloading" | "ready" | "available" | "installing";
  /** 查到的新版本 */
  latest?: string | null;
  /** 新版本的更新说明：latest.json 的 notes 原文（一行 JSON：语言 → 一条条），lib/releaseNotes.ts 解析；老版本发的认不出就当没有 */
  notes?: string | null;
  /** 下载进度 0–1，不知道总大小时为空 */
  progress?: number | null;
  lastCheck?: number | null;
  /** 上一次出错：查（check）、下载（download）、装（install）哪一步 */
  error?: { step: "check" | "download" | "install"; message: string; at: number } | null;
  /** 装不了的原因；为空就是能装 */
  blocked?: "dmg" | "translocated" | "readonly" | "no_pkexec" | "unsupported" | "test" | null;
  kind: "app" | "nsis" | "appimage" | "deb" | "unknown";
  /** 刚从哪个版本更新过来（更新后第一次打开） */
  updatedFrom?: string | null;
  /** 下好以后正常退出时会不会自动装 */
  installOnQuit: boolean;
  auto: boolean;
};

/** 一台配对过的手机（captae-remote server::DeviceView） */
export type RemoteDevice = { id: string; name: string; platform: "ios" | "android" | "other"; pairedAt: number; lastSeen?: number; online: boolean };

/** 「让手机连接这台电脑」的状态（remote_status / remote_enable / remote_revoke，captae-remote server::Status） */
export type RemoteStatus = { enabled: boolean; running: boolean; port?: number | null; hosts: string[]; name: string; error?: string; devices: RemoteDevice[] };

/** 现在显示的配对码（remote_pairing，captae-remote server::PairingView）：uri 是二维码内容，code 是 6 位数；
 *  void：6 位数错了 5 次、作废了（二维码到期前照样能用）；left：6 位数还能试几次 */
export type RemotePairing = { uri: string; code: string; expiresAt: number; void: boolean; left: number };

/** 外部工具的状态（deps_status）：ytdlp / ffmpeg / aria2 / deno（JS 运行时）/ whisper；source 是 custom / managed / bundled / system */
export type DepStatus = { key: "ytdlp" | "ffmpeg" | "aria2" | "deno" | "whisper" | string; ok: boolean; version?: string; path?: string; source?: string; models?: string[] };

/** AI 助手的连接状态（mcp_status） */
export type McpClient = { name: string; connected: boolean; [k: string]: unknown };

/** 设置里「已登录的网站」的一行（login_sites，见 src-tauri/src/login.rs）。
 *  site：youtube / bilibili / x …，其他网站是 host:example.com；at：在 Captae 里登录 / 验证的时间（毫秒，可能没有）；
 *  gain：登录以后有什么用；note：后端给的一句说明（登录失效等） */
export type LoginSite = { site: string; name: string; state: "in" | "verified" | "out"; note?: string; gain?: string; at?: number | null };

/** 登录窗口顶上那条工具条的状态（login_bar_state，Rust 也会主动推给 window.captaeLoginBar） */
export type LoginBarState = {
  kind: "login" | "verify";
  site: string;
  name: string;
  /** 网站那块现在打开的主机名（登录 YouTube 时是 accounts.google.com） */
  host: string;
  secure: boolean;
  /** 登录好以后接着下载几个任务 */
  waiting: number;
  /** 登录好会自己关窗（有登录规则的网站） */
  auto: boolean;
  /** 和主界面一样的语言 */
  lang?: string;
  /** 在浏览器里登录（通行密钥、浏览器里存的密码在这个窗口里用不了）。只在登录时有，验证时是 null。
   *  ready 平时；waiting 已经在浏览器里打开了登录页，等插件把登录状态交回来（name 是浏览器的名字）；noext 浏览器里的 Captae 插件没连上 */
  browser?: { state: "ready" | "noext" } | { state: "waiting"; name: string } | null;
};

/** yt-dlp 用的 JS 运行时（tools.rs 的 JsRuntime） */
export type JsRuntime = { kind: string; path: string; source: "custom" | "bundled" | "system" | string };

/** 下载引擎的版本和自动更新情况（engine_status，见 updater.rs 的 status） */
export type EngineStatus = {
  version?: string | null;
  /** custom 设置里指定的 / managed 自动更新下载的 / bundled 安装包自带的 / system 系统里装的 */
  source?: string;
  path?: string | null;
  bundled?: string | null;
  autoUpdate?: boolean;
  checking?: boolean;
  active?: string | null;
  previous?: string | null;
  latest?: string | null;
  /** 上次检查的时间（毫秒） */
  lastCheck?: number | null;
  lastResult?: string | null;
  lastError?: string | null;
  bad?: string[];
  log?: [number, string][];
  jsRuntime?: JsRuntime | null;
};

/** 「检查更新」的结果（engine_update，updater.rs 的 Report） */
export type EngineReport = {
  result: "updated" | "latest" | "skipped" | "rejected" | "failed";
  message: string;
  current?: string | null;
  latest?: string | null;
  active?: string | null;
  steps: string[];
};

/** 现在走的代理（proxy_status，net.rs 的 status） */
export type ProxyStatus = {
  mode: "system" | "manual" | "none" | string;
  http?: string | null;
  https?: string | null;
  noProxy?: string[];
  pac?: boolean;
  system?: { http?: string | null; https?: string | null; socks?: string | null; exceptions?: string[]; pac?: boolean } | null;
  /** aria2 用得上这个代理（它只认 http 代理） */
  aria2?: boolean;
  /** 现在走的是 socks 代理（1.0） */
  socks?: boolean;
  /** 谁走这个代理（1.0，net.rs 的 status）：socks 时直链换成 Captae 自己的下载器，ffmpeg 自己读网络的几步用不了 */
  through?: { captae?: boolean; ytdlp?: boolean; direct?: boolean; directBy?: "builtin" | "aria2" | string; ffmpeg?: boolean };
};
