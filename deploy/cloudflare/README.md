# Captae on Cloudflare Containers

把自己的 Captae 网页版部署到 Cloudflare：一个很小的 Worker 在前面，Captae 的服务器跑在它后面的容器里，
没人用的时候容器休眠（不计容器的费用），有人打开网页时几秒钟叫醒。下载的文件、封面和素材库都在你自己的 R2 桶里。

完整的说明（怎么选机型、大概多少钱、限制）在仓库的 `docs/DEPLOY.md`；设计和量过的数字在 `docs/DESIGN.md` 17.10。

## 要什么

- Cloudflare 账号，开了 **Workers 付费版**（每月 5 美元起；免费版没有容器的额度）。R2 要先在控制台里开通一次。
- 自己部署时：本机有 Node.js 和开着的 Docker（`wrangler deploy` 要在本机构建镜像再推上去）。

## 部署

```sh
cd deploy/cloudflare
npm install
npx wrangler login          # 已经登录过就不用
npx wrangler secret put SETUP_TOKEN   # 可选：自己定一个认领码，16 个字母或数字
npx wrangler deploy
```

部署完打开它给的 `https://captae.<你的子域名>.workers.dev`，输入认领码，设通行密钥，就能用了。
没有预设 `SETUP_TOKEN` 的话，认领码在容器的日志里（Cloudflare 控制台 › 这个 Worker › 日志，找 `CAPTAE_CLAIM_CODE`）。

这一步**不用建任何 API 令牌或 R2 访问密钥**：容器读写 R2 都经 Worker 的绑定，容器里没有密钥。

## 可以改的（`wrangler.jsonc`）

| 项 | 默认 | 说明 |
|---|---|---|
| `vars.INSTANCE_TYPE` | `standard-1` | 机型。`standard-1`：4 GiB 内存、8 GB 磁盘。`basic`（1 GiB、4 GB）便宜一些，一次下一条够用。**`lite` 不能用**（256 MiB 内存不够） |
| `vars.SLEEP_AFTER_SECONDS` | `120` | 最后一个请求之后多少秒让容器停。实际停下来还要再过一两分钟；有下载、转换、上传在做时不会停 |
| `vars.CAPTAE_ORIGIN` | 不设 | 固定的对外地址。不设时按你打开的那个地址来，`workers.dev` 的和自己的域名都认 |
| `vars.CONTAINER_ENV` | 不设 | 另外给容器的环境变量（一个对象），名字见 `docs/DESIGN.md` 17.2 |
| `triggers.crons` | 每 15 分钟 | 看有没有订阅到期。没有到期的不会叫醒容器 |
| `r2_buckets[0].bucket_name` | `captae` | 桶的名字 |
| `containers[0].images.base.build_vars.BASE_IMAGE` | 公开的服务器镜像 | 用自己构建的服务器镜像时改这里 |

## 要知道的

- **单个文件的大小受机型的磁盘限制**：下载、合并、转换先在容器的临时盘上做，做完传到 R2。`standard-1` 大约能放 7 GB。
- **从浏览器上传的文件最多 95 MB**：Cloudflare 对一个请求的正文有 100 MB 的上限（免费和 Pro 的域名）。用链接下载的不受这个限制。
- **通行密钥绑在域名上**：把 `workers.dev` 的地址换成自己的域名以后，先用恢复码登录，再在新域名下加一把通行密钥。
- **页面开着、而且在眼前时容器不睡**：界面靠一条连接收进度。切到别的标签页、把浏览器收起来以后这条连接会断开，容器才会休眠。
- **下载引擎（yt-dlp）不在容器里自动更新**（磁盘是临时的，更新留不住）：换新的镜像再 `npx wrangler deploy`。
- 换了镜像以后，正在运行的容器不会马上换：它下一次被叫醒时用新的。
- 删掉部署：`npx wrangler delete` 删 Worker（连同 Durable Object 和定时触发）；容器应用、镜像仓库里的镜像和 R2 桶要另外删。**正在跑的容器不会马上停**（实测删掉以后又跑了两分钟左右，还在往桶里写），所以等几分钟再清空桶、删桶，或者清空以后再看一遍。

## 目录里有什么

| 文件 | 是什么 |
|---|---|
| `src/index.ts` | Worker：转发请求、给容器当 R2 的网关、签和验文件的限时地址、保活、定时叫醒 |
| `wrangler.jsonc` | 配置 |
| `Dockerfile` | 镜像：公开的 Captae 服务器镜像加上 Litestream 和启动脚本（不在你这边编译任何东西） |
| `entrypoint.sh`、`litestream.yml` | 容器启动时把素材库从 R2 取回来，运行时持续复制到 R2 |
| `.dev.vars.example` | 可以填的密钥 |
