// Captae 在 Railway 上的项目定义（Railway 的 Infrastructure as Code；railway.json / railway.toml 那一套 Railway 已经弃用，
// 新建的服务用不了，2027-01-01 起不再读）。一个服务、一个卷、三个变量。说明：docs/DEPLOY.md「Railway」。
//
//   cd deploy/railway && npm install            # 只装 Railway 的定义库（railway，MIT）
//   railway login && railway init               # 建一个空项目并连上（或者 railway link 连到已有的）
//   railway config plan --file railway.ts       # 先看它要做什么
//   railway config apply --file railway.ts      # 建服务和卷
//   railway domain --service captae --port 8787 # 要一个 Railway 自带 https 的域名（定义文件里写不了这个）
//   railway service redeploy --service captae --yes   # 有了域名以后再部署一次，服务器才拿得到对外地址
//   railway logs --service captae | grep CAPTAE_CLAIM_CODE
//
// 环境变量（执行 railway config 的这台机器上的，不是服务的）：
//   CAPTAE_IMAGE          用哪个镜像。默认 ghcr.io/sol1560/captae-server:latest；带语音转文字和搜画面的是 :full。
//                         设成 none：不写来源，自己用 railway up 传一个目录上去构建（2026-12 在测试项目上就是这样验证的）。
//                         这条路上 Railway 的三个规矩：Dockerfile 里不能有 VOLUME（构建时直接拒绝，卷要用 Railway 的）、
//                         一次上传不能超过 100 MB 上下（超了回 413）、带卷的服务重新部署时旧的先停新的再起
//   CAPTAE_ALLOW_PASSWORD 设成 1：服务上也打开访问密码（Railway 的域名本来就是 https，一般用不上）
import { defineRailway, image, project, service, volume } from "railway/iac";

const IMAGE = process.env.CAPTAE_IMAGE || "ghcr.io/sol1560/captae-server:latest";

export default defineRailway((ctx) => {
  // 数据全在这一个卷里（素材、素材库、设置、登录状态）。大小不写：照套餐给的默认（Hobby 5 GB，能在控制台里加大）
  const data = volume("captae-data");

  const captae = service("captae", {
    ...(IMAGE === "none" ? {} : { source: image(IMAGE) }),
    healthcheck: "/healthz",
    healthcheckTimeout: 120,
    deploy: {
      restartPolicyType: "ON_FAILURE",
      restartPolicyMaxRetries: 10,
      // 不开「没人访问就睡」：睡着以后订阅不会到点自己查，正在下的任务也会停
      sleepApplication: false,
    },
    volumeMounts: { "/data": data },
    env: {
      // Railway 的卷是按 root 挂进来的，镜像里的普通用户（uid 10001）写不了：照 Railway 文档的做法让容器用 root 跑。
      // 不设的话启动就退出，日志里是「数据目录 /data 写不了」
      RAILWAY_RUN_UID: "0",
      // 监听的端口。Railway 的域名要知道转到哪个端口，写死成镜像默认的那个
      PORT: "8787",
      // 前面是 Railway 的边缘代理：登录限速按它报上来的来源地址算（X-Forwarded-For 最右边那个）
      CAPTAE_TRUST_PROXY: "1",
      ...(process.env.CAPTAE_ALLOW_PASSWORD === "1" ? { CAPTAE_ALLOW_PASSWORD: "1" } : {}),
      // 对外地址不用设：服务器认 Railway 给的 RAILWAY_PUBLIC_DOMAIN。换成自己的域名以后才要设 CAPTAE_ORIGIN=https://你的域名
    },
  });

  return project(ctx.projectName || "captae", { resources: [captae, data] });
});
