// 网页版多出来的几个命令回的结构。后端在 crates/captae-server/src/cmds.rs（服务器才有的命令），演示数据在 src/dev/mock-web.ts，两边回的是同一个形状。
// 都是登录以后才调的（走 lib/bridge 的 invoke）；登录前那几页用的在 web/first/api.ts。

/** server_status：侧栏底部那一行、设置里「保存位置」用 */
export type ServerStatus = {
  /** 浏览器地址栏里的地址，https://captae.example.com */
  origin: string;
  version: string;
  /** 部署在哪：决定「怎么更新」写哪一种 */
  deploy: "railway" | "docker" | "cloudflare";
  storage: {
    /** local 服务器上的卷；s3 对象存储（R2、S3、B2） */
    kind: "local" | "s3";
    /** 本地盘是目录（/data），对象存储是桶名 */
    path: string;
    /** 对象存储是哪家：R2、S3…… */
    provider?: string;
    /** 字节 */
    used: number;
    /** 本地盘还剩多少、一共多大；对象存储没有上限，是 null */
    free: number | null;
    total: number | null;
    /** 对象存储时：下载、合并、转换用的临时盘还剩多少（单个文件不能比它大） */
    scratchFree?: number | null;
    /** 素材库里有多少个文件 */
    files: number;
  };
  /** 登录用的是通行密钥还是访问密码（部署的人显式打开 CAPTAE_ALLOW_PASSWORD=1 才有后一种） */
  auth: "passkey" | "password";
  /** 访问密码：allowed 部署的人打开了（CAPTAE_ALLOW_PASSWORD=1）；set 设过。设过密码时，最后一把通行密钥也可以删 */
  password?: { allowed: boolean; set: boolean };
  /** 上传单个文件最多多大（字节）。界面发之前先比一下 */
  uploadMax?: number;
  /** 这个镜像带不带语音转文字。默认镜像不带（带 Python 的是可选的镜像变体），不带时设置里「字幕」那一组只写一句说明和怎么换镜像 */
  whisper?: boolean;
};

/** passkey_list：设置里「通行密钥」 */
export type Passkey = { id: string; name: string; addedAt: number; lastUsed: number | null; /** 现在这个浏览器用的就是这一把 */ current: boolean };
/** recovery_status：恢复码还剩几个没用过 */
export type RecoveryStatus = { left: number; total: number; at: number };

/** cookies_list：交到服务器上的登录状态。via：浏览器插件交上来的 / 上传的 cookies.txt */
export type ServerCookie = { site: string; name: string; host: string; at: number; via: "extension" | "file"; from?: string; count: number; expires?: number | null };

/** server_about：设置里「关于」 */
export type ServerAbout = { version: string; image: string; arch: string; latest: string | null; lastCheck: number | null; deploy: ServerStatus["deploy"] };

/** ext_devices：连到这台服务器的浏览器插件 */
export type ExtDevice = { id: string; browser: string; os: string; version: string; addedAt: number; lastSeen: number | null; online: boolean };

/** 服务器先用 ffprobe 看过编码（不看扩展名），这台浏览器放不放得了。video：画面的编码放不了（HEVC：有声音没画面）；audio：声音的编码放不了（AC3：有画面没声音）。
 *  浏览器自己不报错（验证 S3 第 7 节），所以不能等它出错再说 */
export type Playable = { ok: true } | { ok: false; why: "video" | "audio"; vcodec: string; acodec: string };

/** passkey_add_start：再加一把通行密钥的第一步。options 交给浏览器的系统窗口（演示里是 null：不弹窗口），
 *  交回来的凭据连同 ticket 给 passkey_add_finish，它回新的列表 */
export type PasskeyStart = { ticket: string; options: unknown };

/** 上传的一个文件 */
export type UploadItem = {
  id: number;
  name: string;
  size: number;
  sent: number;
  /** store：传到服务器了、已经在素材库里，服务器正在把它转存到对象存储（保存位置是对象存储时才有这一步） */
  st: "wait" | "run" | "store" | "done" | "err";
  err?: string;
  /** 剩余秒数 */
  eta?: number | null;
  /** 传完以后它在服务器上的路径（服务器回的） */
  path?: string;
  /** 传完以后它在素材库里的编号（服务器回的），转存到对象存储的进度按它认 */
  assetId?: number;
  /** 转存到对象存储的进度，0 到 1 */
  stored?: number;
};
