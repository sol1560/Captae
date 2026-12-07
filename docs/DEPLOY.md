# 自己部署 Captae 服务器

[English](DEPLOY.en.md)

Captae 服务器是 Captae 的网页版：一个程序跑在你自己的机器或者云平台上，用浏览器打开它，下载的东西存在服务器上，在浏览器里看、剪、转换。
只有一个主人（你），没有多用户。界面和桌面端是同一套。

这份文档讲怎么把它跑起来、怎么让它安全地待在公网上。结构和实现在 `docs/DESIGN.md` 第 17 节。

## 目录

1. [选哪种办法](#choose)
2. [Docker（NAS、VPS、自己的电脑）](#docker)
   - [给它配 https](#https)：[反向代理](#reverse-proxy)、[Cloudflare Tunnel](#cloudflare-tunnel)、[Tailscale](#tailscale)、[只在局域网里用](#lan)
   - [挂自己的目录](#bind-mount)、[NAS 上常见的坑](#nas)、[不让它碰内网](#egress)、[把文件存到对象存储](#object-storage)
3. [Railway](#railway)
4. [Cloudflare](#cloudflare)
5. [第一次打开](#first-run)
6. [两种镜像：语音转文字和搜画面](#speech-to-text)
7. [代理](#proxy)
8. [环境变量](#env)
9. [更新和备份](#update)
10. [找回登录](#reset-login)
11. [浏览器插件怎么连](#extension)
12. [安全：防什么、不防什么、你要自己做什么](#security)
13. [自己构建镜像](#build)
14. [手机怎么连](#phone)

<a id="choose"></a>

## 1. 选哪种办法

| | Docker | Railway | Cloudflare |
|---|---|---|---|
| 适合 | 有 NAS、VPS 或者一台一直开着的电脑 | 不想管机器 | 不想管机器，用得不多（没人用时休眠、不计容器的费用） |
| 要花多少钱 | 机器本来就有的话不花钱 | Hobby 套餐每月 5 美元，含 5 美元的用量；超出的按用量算 | Workers 付费版每月 5 美元；用得多时再加一两美元，算法见[第 4 节](#cloudflare) |
| https | 自己配（下面有三种现成的做法，两种不花钱） | 平台自带 | 平台自带 |
| 数据存在哪 | 你的硬盘 | 平台的卷（Hobby 默认 5 GB，可以加大） | 你自己的 R2 桶（每月前 10 GB 免费） |
| 出口 | 家里的宽带最好：视频网站不太会要验证 | 机房的地址，有的网站会要验证，可能要配[代理](#proxy) | 机房的地址，同 Railway |
| 限制 | 要自己更新、自己备份 | 重新部署时有几秒打不开；从浏览器上传的单个文件要在 5 分钟内传完 | 睡着以后第一次打开要等几秒；单个文件受临时盘限制（7 GB 左右）；从浏览器上传最多 95 MB |

镜像有 amd64 和 arm64 两个架构（群晖、威联通的 x86 机型，树莓派 4 / 5，Apple Silicon 上的 Docker 都能用），基于 Debian 12。
机器要求：1 个核、512 MB 内存就能下载和播放；要转换、烧录字幕的话 2 个核更合适。带语音转文字和搜画面的 `full` 镜像建议 2 GB 内存以上。

<a id="docker"></a>

## 2. Docker（NAS、VPS、自己的电脑）

要有 Docker 和 Compose（`docker compose version` 能回版本号）。

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/compose.yaml
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

最后一条命令打出一行 `CAPTAE_CLAIM_CODE=XXXX-XXXX-XXXX-XXXX`，这是认领码。在**这台机器上**用浏览器打开 `http://localhost:8787`，照[第一次打开](#first-run)走。

这样起来的服务只在这台机器上打得开（端口只开在 `127.0.0.1`）。要从手机、别的电脑打开，往下看。

`compose.yaml` 里每一项旁边都有注释。常改的几样：

| 要做什么 | 改哪 |
|---|---|
| 用带语音转文字和搜画面的镜像 | `image:` 换成 `ghcr.io/sol1560/captae-server:full`（[第 6 节](#speech-to-text)） |
| 换对外的地址 | `CAPTAE_ORIGIN`，要和浏览器地址栏里的一字不差（协议、域名、端口） |
| 数据放到指定的目录 | `volumes:`（[挂自己的目录](#bind-mount)） |
| 让局域网直接连 | `ports:` 改成 `"8787:8787"`（[只在局域网里用](#lan)） |
| 8787 被别的程序占了 | `ports:` 里左边那个数换掉，比如 `"127.0.0.1:18787:8787"`，`CAPTAE_ORIGIN` 跟着改成 `http://localhost:18787` |

<a id="https"></a>

### 2.1 给它配 https

**为什么一定要 https**：Captae 用通行密钥登录（设备的指纹、面容、屏幕锁，没有密码可以被猜）。浏览器只在 https 的页面上，或者 `http://localhost` 上，才提供通行密钥。
用 `http://192.168.1.20:8787` 这样的地址打开时浏览器里根本没有这个功能，Captae 会在页面上说明并给你三条路：配 https、改用访问密码、在那台机器上用 localhost 打开。

下面三种 https 的做法在 `deploy/docker/examples/` 里各有一份完整的 `compose.yaml`，抄下来填两三个值就能用。三种都把 `CAPTAE_ORIGIN` 设成了 https 的地址，
并且设了 `CAPTAE_TRUST_PROXY=1`（登录限速按来源地址算，前面有一层代理时要告诉它，不然所有人在它眼里都是代理那一个地址）。

<a id="reverse-proxy"></a>

#### 反向代理（Caddy 自动签证书）

适合：有公网 IP 的 VPS，或者家里宽带有公网 IP 并且在路由器上转发了 80、443 端口。要有一个域名，A / AAAA 记录指到这台机器。

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/caddy
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o Caddyfile $B/Caddyfile
echo 'CAPTAE_DOMAIN=captae.example.com' > .env      # 换成你的域名
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

打开 `https://captae.example.com`。证书由 Caddy 向 Let's Encrypt 申请和续期，第一次要等十几秒。

已经有 Nginx、Traefik 或者 NAS 自带的反向代理：把请求转到 `http://127.0.0.1:8787` 就行。要注意五件事：

- 转发 WebSocket（`/events` 这一条；Nginx 要加 `proxy_http_version 1.1`、`Upgrade` 和 `Connection` 两个头）。
- 不要缓存、不要攒着整个回应再发（Nginx：`proxy_buffering off; proxy_request_buffering off;`），不然大文件的播放和上传会卡。
- 上传的大小上限放开（Nginx 默认 1 MB：`client_max_body_size 0;`），上限由 Captae 自己管。
- 把来源地址放在 `X-Forwarded-For` 里传过来，并且**盖掉**外面带进来的这个头（Nginx：`proxy_set_header X-Forwarded-For $remote_addr;`）。
  Captae 取这个头最右边的一个；`CAPTAE_TRUST_PROXY` 写的是前面有几层你自己的代理。
- 等回应的时间放长（Nginx 默认 60 秒，建议 `proxy_read_timeout 3600s;`）。转换、导出、生成字幕这些命令是一条等到做完才回的请求，代理等不及会先断开。
  断开以后页面会跟着后台任务把结果等回来，不会算失败；但测试代理、检查订阅、更新下载引擎这几条不是后台任务，超时了会直接报错。

<a id="cloudflare-tunnel"></a>

#### Cloudflare Tunnel

适合：NAS 在家里、没有公网 IP、不想在路由器上开端口。要有一个 Cloudflare 账号（免费的就行）和一个托管在 Cloudflare 上的域名。

1. Cloudflare 控制台 › Zero Trust › Networks › Tunnels › Create a tunnel，选 Cloudflared，起个名字，复制那串令牌。
2. 在这个隧道的 Public Hostname 里加一条：域名填 `captae.你的域名`，Service 选 HTTP，地址填 `captae:8787`。
3. 在机器上：

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/cloudflare-tunnel/compose.yaml
printf 'CAPTAE_DOMAIN=captae.example.com\nTUNNEL_TOKEN=粘贴那串令牌\n' > .env && chmod 600 .env
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

打开 `https://captae.example.com`。

要知道的：免费版单个请求的正文最多 100 MB，所以**从浏览器上传**的文件不能比这大（让服务器去下载、在浏览器里播放不受这个限制）。
Cloudflare 的条款不鼓励拿它的网络大量传视频；自己一个人看一般没事，量大的话换成上面的反向代理或者下面的 Tailscale。
Cloudflare 的代理和 Tunnel 等回应最多 100 秒，免费版调不了：转换、导出、生成字幕做得比这久时请求会被断开，页面跟着后台任务把结果等回来，不会算失败；
测试代理、检查订阅、更新下载引擎这几条不是后台任务，超过 100 秒会直接报错。
这一种做法这份文档的作者只核对过配置的写法，没有真的开过隧道。

<a id="tailscale"></a>

#### Tailscale

适合：只给自己的几台设备用，不想让它出现在公网上。外面的人连地址都打不开。要有一个 Tailscale 账号，在控制台的 DNS 页打开 MagicDNS 和 HTTPS Certificates。

1. Tailscale 控制台 › Settings › Keys › Generate auth key，复制。
2. 控制台 DNS 页最上面写着你的网络名，形如 `tail1234.ts.net`。
3. 在机器上：

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/tailscale
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o serve.json $B/serve.json
printf 'TS_AUTHKEY=tskey-auth-粘贴\nCAPTAE_DOMAIN=captae.tail1234.ts.net\n' > .env && chmod 600 .env
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

在装了 Tailscale 的设备上打开 `https://captae.tail1234.ts.net`。这一种同样只核对过配置的写法，没有真的连过 Tailscale。

<a id="lan"></a>
<a id="password"></a>

#### 只在局域网里用：localhost 和访问密码

- **在跑 Captae 的那台机器上**：用 `http://localhost:8787` 打开，通行密钥能用。用 `http://127.0.0.1:8787` 不行（浏览器认 localhost 这个名字，不认这个数字），页面会提示你换成 localhost。
- **从局域网里别的设备**用 `http://192.168.x.x:8787` 打开：通行密钥用不了。想这样用就打开访问密码：

  ```yaml
      ports:
        - "8787:8787"
      environment:
        CAPTAE_ORIGIN: http://192.168.1.20:8787     # 这台机器在局域网里的地址
        CAPTAE_ALLOW_PASSWORD: "1"
  ```

  `docker compose up -d` 以后用认领码进去，设一个至少 12 位的访问密码。

访问密码走 http 时是**明文**在网络上传的，同一个网络里的人抓得到。只在自己家的网络里这样用；要从外面连，配上面任意一种 https，然后在「设置 › 通行密钥」里加一把通行密钥。
访问密码没有恢复码，忘了只能用[找回登录](#reset-login)的办法重设。

<a id="bind-mount"></a>

### 2.2 挂自己的目录

默认数据在 Docker 的命名卷 `captae-data` 里。想放到指定的目录（比如 NAS 上的一个共享文件夹，这样在文件管理器里也看得到下载的东西），把 `volumes:` 换成：

```yaml
    volumes:
      - /volume1/docker/captae:/data
```

容器里跑 Captae 的是普通用户（uid 10001、gid 10001），不是 root。挂进来的目录它要能写，两种办法任选一种：

```sh
# 办法一：把目录的主人改成 10001
sudo chown -R 10001:10001 /volume1/docker/captae
```

```yaml
    # 办法二：让容器用目录主人的身份跑（id 命令能看到自己的 uid 和 gid）
    user: "1026:100"
```

目录写不了的话 Captae 启动就退出（compose 里写了自动重启，所以 `docker compose ps` 里看到的是它一直在重启），`docker compose logs captae` 的最后一行会说是哪个目录、要怎么改。用办法二时下载和转换出来的文件都归那个用户，在 NAS 上自己能管。

目录里的东西：`data/`（素材库 `library.sqlite`、设置、队列、缩略图、自己更新的下载引擎、模型）、`Movies/`、`Music/`、`Pictures/`（下载的文件；存下的网页在 `Documents/`，用到时才建）。

<a id="nas"></a>

### 2.3 NAS 上常见的坑

下面这些是在一台 Mac 的 Docker 里模拟着验证的（非 root 用户、目录权限、arm64、限制内存），**没有在真的群晖、威联通上试过**。

- **界面里填 compose**：群晖的 Container Manager、威联通的 Container Station 都能新建「项目」贴一份 compose 进去，用上面那一份就行。
- **目录权限**：在 NAS 的文件管理器里新建的共享文件夹多半归 root 或者你登录的那个用户，容器里的 10001 写不了。照[上一小节](#bind-mount)处理。
  群晖上共享文件夹还有一层自己的权限（ACL），`chown` 以后还写不了的话，在控制面板里给这个文件夹加上对应用户的读写权限，或者用办法二。
- **架构**：x86 的机型用 amd64 的镜像，ARM 的机型（树莓派、部分入门级 NAS）用 arm64 的，`docker compose pull` 会自己选。32 位 ARM 的机器用不了。
- **内存小**：空闲时 Captae 自己只占十几 MB。下载 YouTube 这类网站时下载引擎一下子要一两百 MB；转换、烧录字幕时 ffmpeg 再要一两百 MB。
  内存不到 1 GB 时 Captae 会让 ffmpeg 少开线程（慢一些，但核多的机器上不会把内存撑爆）。实测 384 MB 的上限下，下载、转换、给 720p 烧录字幕都做得完；256 MB 时也做完了，但中间有进程被系统中止过。建议留给它 512 MB 以上。
  怕它在转换大视频时挤掉 NAS 上别的服务，就在 compose 里写 `mem_limit: 768m`。
- **盘休眠**：Captae 每十分钟看一次到期的订阅、每天查一次下载引擎的新版，数据所在的盘大概不会长时间休眠。
- **断电、强行关机**：正常停止（`docker compose stop`、NAS 关机）时正在下的任务会记下来，下次启动自己接着下。直接断电的话任务会停在「暂停」，点一下「继续」接着下。

<a id="egress"></a>

### 2.4 不让它碰内网

别人给你一个链接让你下载，这个链接可以指向你内网里的东西（路由器的管理页、NAS 的接口、云主机的元数据地址）。Captae 自己会拦这类地址（解析出 IP 以后判断，跳转以后的也查）。
但下载引擎里的 yt-dlp、ffmpeg 自己跟的跳转它管不到，见[安全](#security)一节的「不防的」。

兜底的办法是让容器自己够不着内网。`deploy/docker/examples/egress-proxy/` 是一份验证过的做法：Captae 的容器只接在一个出不去的 Docker 网络上，
往外的请求全经一个代理（squid），代理在自己这头解析域名，目的地是内网、回环、元数据地址的一律拒绝。

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/egress-proxy
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o squid.conf $B/squid.conf
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

第一次打开走到「代理」那一页时填 `http://egress:3128`，点「测试」。不填的话什么都下不了（容器自己没有出去的路）。
这一份只管出口；https 照 2.1 的做法加在前面（`compose.yaml` 开头写了怎么合）。

放在家里、只有自己用、链接都是自己找的：可以不做这一步。放在公网上，或者内网里有不设密码的服务：建议做。

<a id="object-storage"></a>

### 2.5 把文件存到对象存储

下完的文件默认放在数据卷里。也可以放到 S3 兼容的对象存储（Cloudflare R2、Backblaze B2、MinIO……）：机器的硬盘小、想让文件离开这台机器时用。在 compose 的 `environment:` 里加：

```yaml
      CAPTAE_S3_BUCKET: captae                                        # 桶名，要先建好
      CAPTAE_S3_ENDPOINT: https://<账号编号>.r2.cloudflarestorage.com   # 对象存储的接口地址
      CAPTAE_S3_ACCESS_KEY_ID: <访问密钥的编号>
      CAPTAE_S3_SECRET_ACCESS_KEY: <访问密钥>
```

区域默认是 `auto`（R2 用它）；MinIO 另外设 `CAPTAE_S3_REGION: us-east-1`。别的开关（键的前缀、分段大小、限时地址多久过期）见 `docs/DESIGN.md` 17.2。

- **数据卷照样要有**：素材库、缩略图和临时盘在上面。文件下完、处理完以后传上去，本地那一份就删了；要转换、剪辑、出字幕时再取回来，用完过十分钟清掉。所以小硬盘够用，但单个文件不能比剩下的空间大。
- **浏览器要够得着对象存储的地址**：播放和「下载到这台设备」是浏览器拿着限时地址（默认 6 小时有效）直接去对象存储取的，不经过 Captae。
  服务器连的是内网地址（比如 `http://minio:9000`）时，另设 `CAPTAE_S3_PUBLIC_ENDPOINT` 写浏览器用的那个地址。
- **已经在用本地卷的**：加上这几个变量重启以后，后台会把还在本地的素材一条条补传上去。反过来（从对象存储改回本地卷）没有做。
- **验证到哪**：在 MinIO 上、和经 Cloudflare 的 Worker 读写 R2（[第 4 节](#cloudflare)）时完整走过。直接用访问密钥连 R2、B2、AWS S3 没有试过。

<a id="railway"></a>

## 3. Railway

Railway 是按用量计费的托管平台，自带 https 的域名，通行密钥直接能用。

**要花多少钱**：Hobby 套餐每月 5 美元，含 5 美元的用量。用量按分钟算：内存每 GB 每月 10 美元、CPU 每核每月 20 美元、卷每 GB 每月 0.15 美元、流出的流量每 GB 0.05 美元。
Captae 空闲时占十几 MB 内存、几乎不占 CPU，所以平时主要是卷的钱（5 GB 约 0.75 美元一个月）；下载和转换时按实际用的算，在浏览器里看视频按流量算。
这是照 Railway 公布的价格算的，没有和真的账单核对过。免费套餐的卷只有 0.5 GB，装不下几个视频。

**步骤**（用 Railway 的命令行；`railway.ts` 是 Railway 的项目定义文件，里面是一个服务、一个卷和三个变量）：

```sh
git clone https://github.com/sol1560/Captae && cd Captae/deploy/railway
npm install                                   # 只装 Railway 的定义库
railway login
railway init                                  # 建一个空项目
railway config apply --file railway.ts        # 建服务和卷；先看它要做什么用 railway config plan
railway domain --service captae --port 8787   # 要一个 Railway 自带 https 的域名
railway service redeploy --service captae --yes
railway logs --service captae | grep CAPTAE_CLAIM_CODE
```

打开 `railway domain` 给的地址，照[第一次打开](#first-run)走。
（`railway service redeploy`、`railway service restart` 这两条命令有时很久不回来，其实平台上已经做完了：另开一个终端用 `railway deployment list --service captae` 看状态是 `SUCCESS` 就行，把卡着的那条 Ctrl-C 掉不影响。）要用 `full` 镜像：`CAPTAE_IMAGE=ghcr.io/sol1560/captae-server:full railway config apply --file railway.ts`。

不想用命令行：在 Railway 的控制台里新建项目 › Deploy a Docker Image，填 `ghcr.io/sol1560/captae-server:latest`；给服务加一个卷，挂在 `/data`；
在 Variables 里加 `RAILWAY_RUN_UID=0`、`PORT=8787`、`CAPTAE_TRUST_PROXY=1`；在 Settings › Networking 里 Generate Domain（端口 8787）。

**Railway 上要知道的几件事**（都是在一个测试项目上实测的）：

- **`RAILWAY_RUN_UID=0` 不能少**。Railway 的卷是按 root 挂进来的，镜像里的普通用户写不了；不设的话服务起不来，日志里是「数据目录 /data 写不了」。设了以后容器里用 root 跑。
- **先要域名、再部署**。对外地址 Captae 认的是 Railway 给的 `RAILWAY_PUBLIC_DOMAIN`，这个变量在有了域名以后的下一次部署才有，所以上面的步骤里要了域名以后重新部署了一次。
  换成自己的域名以后，另外设 `CAPTAE_ORIGIN=https://你的域名`；通行密钥绑在域名上，换域名以后用恢复码登录、再加一把。
- **重启很快，重新部署有几秒打不开**。重启（`railway service restart`）实测 3 秒回来。重新部署、换镜像时旧的先停、新的再起（带卷的服务不能两个一起跑），中间几秒页面是 502，刷新就好。
  数据、登录都在卷里，不受影响；正在下的任务会接着下。
- **出口是机房的地址**。实测那一次的出口在新加坡，直接读得到 YouTube、下得了。别的网站、别的时候不一定，碰到要验证的照[代理](#proxy)一节配。
- **上传**：从浏览器上传的单个文件要在 5 分钟内传完（Railway 的规定），网速慢时大文件会断。让服务器自己去下载不受这个限制。
- **不要打开 Serverless（没人访问就休眠）**：睡着以后订阅不会到点自己查，正在下的任务也会停。
- **Deploy 按钮**：Railway 的模板要在它的控制台里建和发布，不能从仓库里的文件生成。Captae 的模板发布以后按钮会放在 README 里；在那之前照上面的步骤做，结果是一样的。

<a id="cloudflare"></a>

## 4. Cloudflare

在 Cloudflare Containers 上：一个很小的 Worker 在前面，Captae 的服务器跑在它后面的容器里。没人用的时候容器休眠、不计容器的费用，有人打开网页时几秒钟叫醒。
容器的磁盘是临时的，所以下完的文件、封面和素材库都放在你自己的 R2 桶里。配置和脚本在仓库的 `deploy/cloudflare/`。

已经有 NAS、只是想借 Cloudflare 给它配 https：用上面的 [Cloudflare Tunnel](#cloudflare-tunnel)，那是另一回事，不要钱。

**要什么**：Cloudflare 账号，开了 Workers 付费版（免费版没有容器的额度），R2 要先在控制台里开通一次。本机要有 Node.js 和开着的 Docker（`wrangler deploy` 在本机构建镜像再推上去）。

**要花多少钱**：Workers 付费版每月 5 美元，里面带着每月 25 GiB·小时的内存、375 vCPU·分钟、200 GB·小时的磁盘；超出的按秒算
（内存每 GiB·秒 0.0000025 美元、CPU 每 vCPU·秒 0.00002 美元、磁盘每 GB·秒 0.00000007 美元）。容器只在醒着的时候计费；最后一个请求之后，过了设的休眠时间（默认 120 秒）还要再过一分多钟才真的睡。
举个例子：默认机型（`standard-1`，4 GiB 内存、8 GB 磁盘），每天打开 10 次、每次 5 分钟，一个月醒着 41 小时左右，5 美元之外再多 1.3 美元（CPU 基本闲着）到 2.3 美元（CPU 一直占满）。
R2 每月前 10 GB 免费，之后每 GB 0.015 美元，从 R2 往外读不收流量费。这是照 Cloudflare 公布的价格（2026-12-03）算的，没有和真的账单核对过；这些额度是整个账号共用的。

**步骤**：

```sh
git clone https://github.com/sol1560/Captae && cd Captae/deploy/cloudflare
npm install
npx wrangler login                    # 已经登录过就不用
npx wrangler secret put SETUP_TOKEN   # 可选：自己定一个认领码，16 个字母或数字
npx wrangler deploy                   # 第一次 1–2 分钟；R2 的桶它自己建
```

打开它给的 `https://captae.<你的子域名>.workers.dev`，照[第一次打开](#first-run)走。没有预设 `SETUP_TOKEN` 的话，认领码在 Cloudflare 控制台 › 这个 Worker › 日志里，找 `CAPTAE_CLAIM_CODE`。
这一步**不用建任何 API 令牌或 R2 访问密钥**：容器读写 R2 都经 Worker 的绑定，容器里没有密钥。
机型、休眠时间、桶名、用自己构建的镜像这些在 `wrangler.jsonc` 里改，表在 `deploy/cloudflare/README.md`。

**Cloudflare 上要知道的几件事**（在一个真的账号上实测的，机型 `standard-1`）：

- **睡和醒**：页面开着、而且标签页在眼前时容器不睡，一直计费；切到别的标签页、把浏览器收起来以后才会睡。有下载、转换、上传在做时不睡（实测一条下了 5 分钟的任务没被停）。
  睡着以后第一次打开要等 1.4–9.7 秒，多数在 2 秒以内。订阅由定时触发看着（默认每 15 分钟一次），有到期的才叫醒容器。
- **单个文件的大小受临时盘限制**：下载、合并、转换先在容器的临时盘上做，做完传到 R2。`standard-1` 实测剩 7.46 GB；合并音视频时分开的和合好的要同时放得下。不够时任务会说要多少、剩多少。
- **从浏览器上传最多 95 MB**：Cloudflare 对一个请求的正文有 100 MB 的上限，超过的界面发之前就拦。让服务器用链接下载不受这个限制。
- **通行密钥绑在域名上**：把 `workers.dev` 的地址换成自己的域名以后，先用恢复码登录，再在新域名下加一把。恢复码要在第一次设置时存好。（没有实测过换域名。）
- **被硬停时会丢最后一点**：平台正常让它睡是先打招呼的，不丢东西。不打招呼的硬停最多丢最后一秒写进素材库的内容；正在下的任务还在，但下到一半的那部分没了，再起来以后从头下。
- **只放在临时盘上的东西**：复刻的整站、导出的字幕和文字稿文件不传 R2，容器睡了就没了（逐句字幕在素材库里，不受影响）。
- **下载引擎不在容器里自动更新**（更新留不住）：靠换新镜像。用的是默认镜像，不带语音转文字和搜画面；换成 `full` 没有试过，模型放在临时盘上，每次醒来都要重新下。
- **机型**：`basic`（1 GiB 内存、4 GB 磁盘）便宜一些，一次下一条够用；`lite`（256 MiB）不能用。

**更新**：有了新镜像以后再 `npx wrangler deploy` 一次。正在运行的容器不会马上换，下一次被叫醒时用新的。

**删掉**：`npx wrangler delete` 删 Worker（连同定时触发）；容器应用、镜像仓库里的镜像和 R2 桶要另外删。正在跑的容器不会马上停（实测又跑了两分钟左右、还在往桶里写），等它停了再清空桶、删桶。

<a id="first-run"></a>

## 5. 第一次打开

1. **认领**。页面要你输认领码：就是启动日志里 `CAPTAE_CLAIM_CODE=` 后面那一串（16 位，不分大小写）。它证明你是部署这台服务器的人，免得别人抢先打开网址把它占了。
   输错 10 次会换一个新的（还是打在日志里）。想自己定认领码，部署时设 `CAPTAE_SETUP_TOKEN`。
   **认领之前别把日志给别人看。**
2. **创建通行密钥**。点一下，浏览器会弹出系统的窗口，用指纹、面容或者屏幕锁确认。通行密钥绑在现在这个域名上。
3. **存恢复码**。给你 8 个恢复码，每个只能用一次：换了设备、通行密钥丢了的时候用它登录。存到密码管理器里或者抄下来，勾上「存好了」才能继续。
4. **代理**（可以跳过）。服务器在机房里、视频网站要验证的时候才要填，见[代理](#proxy)。
5. 进主界面。

以后在别的设备上用：打开网址，用恢复码登录一次，到「设置 › 通行密钥」里给这台设备加一把。

<a id="speech-to-text"></a>
<a id="variants"></a>

## 6. 两种镜像：语音转文字和搜画面

| 标签 | 多了什么 | 要下载多大 | 装好占多大 |
|---|---|---|---|
| `latest`（或者 `1.0.0` 这样的版本号） | 下载、播放、转换、剪辑、网站自带的字幕、烧录字幕（带中日韩字体） | amd64 约 236 MB，arm64 约 227 MB | amd64 约 560 MB，arm64 约 530 MB |
| `full`（或者 `1.0.0-full`） | 另有**语音转文字**（没有字幕的视频在服务器上识别出字幕）和**搜画面**（用一句话找画面） | amd64 约 383 MB，arm64 约 342 MB | amd64 约 1040 MB，arm64 约 870 MB |

默认的镜像不带这两样，是因为它们要多装一套 Python 和几个大的库，而小机器多半也跑不动。「设置 › 字幕」里写着「这台服务器没装语音转文字」时，就是用的默认镜像。

**换成 `full`**：把镜像的标签换掉重新部署一次，数据不动。

```sh
# Docker：compose.yaml 里 image: 改成 ghcr.io/sol1560/captae-server:full，然后
docker compose pull && docker compose up -d
```

`full` 里要知道的：

- **模型不在镜像里**，第一次用的时候下到数据卷里：语音转文字的模型按你在设置里选的大小，75 MB（tiny）到 3 GB（large）；搜画面的模型约 785 MB。
- **语音转文字**用 CPU 算。实测 19 秒的视频用 tiny 模型第一次 11 秒（含下模型），之后 1 到 2 秒。大的模型要几 GB 内存，慢得多。
- **搜画面**默认是关着的（建索引很吃 CPU，小机器上会拖慢别的事），在「设置 › 搜索」里打开并下载模型。两个模型都加载着要 800 MB 上下的内存。
  在 arm64 的机器上，这个模型算出来的结果对有的画面会偏一些（和别的平台上比），多数搜索不受影响；Captae 下好模型以后会自己检验一遍，检验不过会在设置里说明、不出画面结果。
- 内存建议 2 GB 以上。

<a id="proxy"></a>

## 7. 代理

服务器读取和下载视频时走的代理。在第一次打开的第四步填，或者以后在「设置 › 网络」里改。

- 写法：`http://主机:端口`、`socks5://主机:端口`，带用户名密码的写成 `http://用户名:密码@主机:端口`。
- 点「测试」会依次做三件事：连代理本身、问出口在哪（显示 IP 和国家）、用下载时那条路读一条 YouTube 的公开视频。不填代理点「测试」就是测服务器直连。
- 密码存在服务器上，回给页面时是 `***`，不进日志。

**什么时候要配**：机房的地址（云主机、Railway、Cloudflare）和一些国家的出口上，网站可能不让读或者要先验证。同一个链接在家里的宽带上能下、在服务器上不能下，多半就是这个原因。
举两个写这份文档时实际碰到的例子：`download.blender.org` 对某个美国出口回的是人机验证的页面（HTTP 403），换一个出口就好了；哔哩哔哩的一部分视频只在特定地区能看。
Captae 会把网站的原话放在任务的记录里，看得出是这一类。

**用 socks 代理时的限制**：直接下文件的链接由 Captae 自己的下载器下（它认 socks），网站视频由 yt-dlp 下（也认）。
「只下一段」这一类要 ffmpeg 自己去读网络的操作不支持 socks，会明确报错，不会悄悄绕开代理直连。能选的话用 http 代理。

<a id="env"></a>

## 8. 环境变量

配置只靠环境变量（Docker 里写在 compose 的 `environment:`，Railway 上是服务的 Variables）。对象存储的那几个见[第 2.5 节](#object-storage)。

| 变量 | 默认 | 说明 |
|---|---|---|
| `CAPTAE_ORIGIN` | 没有 | 对外地址，比如 `https://captae.example.com`。要和浏览器地址栏里的一字不差。没设时认 Railway 的 `RAILWAY_PUBLIC_DOMAIN`；都没有时按每个请求的 Host 判断。**放到公网上请设成固定的** |
| `CAPTAE_SETUP_TOKEN` | 没有 | 自己预设的认领码（16 个字母或数字）。设了以后日志里不再打出来 |
| `CAPTAE_ALLOW_PASSWORD` | 关 | `1`：允许访问密码（[只在局域网里用](#lan)） |
| `CAPTAE_TRUST_PROXY` | `0` | 前面有几层你自己的反向代理。`0`：来源地址就是连过来的那一头；`n`：取 `X-Forwarded-For` 从右数第 n 个。前面没有代理时不要设，不然别人能伪造来源地址绕过登录限速 |
| `CAPTAE_RESET_LOGIN` | 没有 | 找回登录用，见[第 10 节](#reset-login)。**用完要去掉** |
| `CAPTAE_UPLOAD_MAX_MB`、`CAPTAE_UPLOAD_TOTAL_MB` | `4096`、`8192` | 从浏览器上传：单个文件最大多少、同时在传的加起来最多多少 |
| `CAPTAE_HOME` | `/data` | 数据目录。镜像里已经设好，一般不用动 |
| `CAPTAE_LISTEN` | `0.0.0.0:$PORT`，`PORT` 没设是 8787 | 监听地址。认平台给的 `PORT` |
| `CAPTAE_LOG` | `info` | 日志详细到什么程度（`debug`、`info`、`warn`） |
| `CAPTAE_DEPLOY` | 自动 | `docker` / `railway` / `cloudflare`，只决定「设置 › 关于」里「怎么更新」写哪一种。一般不用设 |
| `CAPTAE_BROWSER` | 没有 | 无界面浏览器的路径（个别网站的备用读取办法；镜像里不带浏览器） |
| `CAPTAE_SUBS_EVERY_SECS` | `600` | 多久看一遍到期的订阅 |

镜像里另外设好的几个不要改：`CAPTAE_WEB_DIR`、`CAPTAE_SIDECAR_DIR`、`CAPTAE_IMAGE`、`XDG_CACHE_HOME`、`DENO_DIR`、`MALLOC_MMAP_THRESHOLD_`。

<a id="update"></a>
<a id="backup"></a>

## 9. 更新和备份

**更新 Captae**：「设置 › 关于」里点「检查更新」能看到有没有新版。容器不会自己换镜像，要你来：

```sh
docker compose pull && docker compose up -d
```

Railway：`railway service redeploy --service captae --yes --from-source`，或者在控制台里点 Redeploy。
数据在卷里，不受影响；登录还在；正在下的任务停一下以后自己接着下。想固定在某个版本，把镜像的标签从 `latest` 换成具体的版本号。

**下载引擎自己会更新**：视频网站经常改，yt-dlp 也跟着经常发新版。Captae 每天查一次，有新版就下到数据卷里（`data/engines/`）、核对官方的签名、试着读一条视频，都通过了才换上；
不通过就接着用原来的。这一步不用你管，换镜像以后数据卷里更新过的那一份也还在用。

**备份**：全部状态都在数据卷（或者你挂的那个目录）里。停下来以后打一个包：

```sh
docker compose stop
docker run --rm -v captae-data:/data:ro -v "$PWD":/backup debian:bookworm-slim \
  tar -C /data -czf /backup/captae-backup.tgz .
docker compose start
```

（卷的名字在 `compose.yaml` 里写死了，就叫 `captae-data`。挂的是自己的目录的话直接拷那个目录。）

先停再备份是为了素材库那个文件是完整的：正常停止时 Captae 会把还没写进去的改动并回 `library.sqlite`。只想备份登录和素材的记录、不要视频本身，拷 `data/` 这一个子目录就够。

**恢复**：把包解到一个新的卷或者目录里，用同一个 `CAPTAE_ORIGIN` 起来。

```sh
docker compose down
docker run --rm -v captae-data:/data -v "$PWD":/backup debian:bookworm-slim \
  sh -c 'rm -rf /data/* && tar -C /data -xzf /backup/captae-backup.tgz'
docker compose up -d
```

**备份要当成机密保管**：里面有你交上来的各网站的登录状态（明文，下载时要用）、代理的密码、AI 模型的密钥。

<a id="reset-login"></a>

## 10. 找回登录

通行密钥丢了、恢复码也用完了，或者访问密码忘了：证明「你是能改这台服务器配置的人」来重设。

1. 给服务加一个环境变量：`CAPTAE_RESET_LOGIN=all`（通行密钥、恢复码、访问密码、所有登录着的设备、连着的浏览器插件全部清掉），或者 `CAPTAE_RESET_LOGIN=password`（只清访问密码）。
2. 重新启动（`docker compose up -d`）。日志里会重新打一行认领码。
3. **把这个环境变量去掉，再启动一次。** 不去掉的话每次启动都清一遍，刚设好的登录下次重启又没了。
4. 用认领码进去，重新走[第一次打开](#first-run)。

素材、设置、已登录的网站都不动。

<a id="extension"></a>

## 11. 浏览器插件怎么连

Captae 的浏览器插件可以连到你的服务器：在网页上点一下，让**服务器**去下载；也可以把某个网站的登录状态交给服务器（服务器上没有登录窗口，要登录才能看的视频靠它）。

连接的过程不用抄密码：插件打开服务器上的一个确认页，你（已经登录着）点「允许」，插件就拿到一个只属于它的令牌。这个令牌只能做五件事：
加下载任务、看它自己加的任务、取消它自己加的任务、问某个视频下过没有、交某一个网站的登录状态。它读不了你的素材、设置和别的网站的登录状态。
连着的插件在服务器的「浏览器插件」页里列着，随时能断开。

- **只在你自己从插件里发起连接的时候点「允许」。** 别人发给你一个确认页的链接让你点，点了就等于把上面那个令牌给了他。
  确认页和插件面板上各显示一个**配对码**：你自己发起的那一次，两边是同一个；别人发来的链接，你的面板上没有这个码。
- 没有插件也能交登录状态：用浏览器的插件把某个网站的 cookies 导出成 `cookies.txt`，在「设置 › 已登录的网站」里上传。

**怎么连**（每个浏览器做一次）：

1. 在那个浏览器里装上 Captae 插件（电脑上装了 Captae 的话已经有了；装法见 README 的「装浏览器插件」）。电脑上不装 Captae、只用服务器也行。
2. 点工具栏上的 Captae 图标，点「连接我的 Captae 服务器」，填服务器的地址（浏览器地址栏里的那个，比如 `https://captae.example.com`），点「连接」。面板上出现一个 6 位的配对码。
3. 点「打开服务器的页面」。在打开的页面上登录，看页面上的配对码和面板上的是不是同一个：一样点「允许」，不一样点「不允许」。
4. 再点开面板，上面写着服务器的地址和剩余空间，就是连上了。点了「允许」以后插件最多等 10 分钟，过了要在面板里重新点一次「连接」。

**连上以后**：

- **下载到哪**：面板里「下载到」选「这台电脑」或「我的服务器」，选一次就记住；网页上清晰度菜单的最下面一行写着这一次会下到哪。
  电脑上没装 Captae 时只有服务器。选的是服务器、它又连不上时，下载退回这台电脑，面板上写着是哪台连不上。
- **交登录状态**：在要登录的那个网站的页面上点开面板，「把这个网站的登录状态交给服务器」那一行点「交上去…」，确认页上写着交的是什么、交给谁、拿去做什么，再点「交给服务器」。
  只交这一个网站域名下的 cookies，交过的在服务器的「设置 › 已登录的网站」里能删。交给服务器的下载不会自己带上浏览器里的登录状态，交过才有。
- **断开**：服务器的「浏览器插件」页里点那个浏览器后面的「撤销」，它的令牌马上作废，面板上会写「服务器上撤销了这个浏览器的连接」。
  面板里服务器那一块的「更多 › 断开这台服务器」只是把令牌从这个浏览器里删掉，服务器上那一行还要自己撤销。
- 发给 AI、存网页进素材库、复刻整站、读每一档清晰度多大，还是电脑上的 Captae 做的事。只有服务器时，菜单里给常用的几档，由服务器挑最接近的。

服务器的地址是 `http://` 的局域网地址（没配 https 的 NAS）时也连得上：插件的后台直接请求那个地址，不受网页的那些限制。
但令牌和交上去的登录状态在网络上是明文传的，只在自己家的网络里这样用；出了家门请先配 https（[2.1](#https)）。

<a id="security"></a>

## 12. 安全：防什么、不防什么、你要自己做什么

设想的情况：服务器放在公网上，只有一个主人。攻击的人知道网址，能发任意的请求，能诱导你点链接、打开网页，能让你去下载他给的链接。他拿不到服务器的环境变量、日志和数据卷。

### 防的

| 他想做什么 | Captae 怎么挡 |
|---|---|
| 抢在你前面把服务器占了 | 认领码只在启动日志里（或者你自己设的），输错 10 次换新的，按来源地址限速 |
| 猜登录 | 通行密钥没有可猜的东西。恢复码是随机的，访问密码至少 12 位；两样都只存哈希（argon2id）；同一个来源 15 分钟里错 5 次就锁住，越错锁得越久 |
| 偷走你的登录 | 登录的 Cookie 页面脚本读不到（HttpOnly）、不随别的网站发来的请求带上（SameSite=Strict）、https 下只走 https（Secure）；服务器上只存它的哈希；页面只许执行自己的脚本 |
| 在别的网站上替你发请求 | 上面的 Cookie 规则，加上改东西的请求和事件连接都核对来源（Origin） |
| 不登录就读东西 | 除了登录要用的那几个地址，别的一律要登录，连页面的文件也是 |
| 让服务器去读你的内网和云主机的元数据 | 解析出 IP 以后判断，跳转以后的也查；浏览器插件交来的地址一律拦。主人可以在「设置 › 网络」里放开自己加的任务 |
| 下载到的文件在你的浏览器里作恶 | 存下来的网页放在沙盒里给（拿不到你的登录）；别的能当网页执行的类型一律按下载给 |
| 上传搞坏服务器 | 只收视频、声音、图片，有大小上限，文件名只取最后一段，传到一半的会删 |
| 插件的令牌泄露 | 令牌只能做上一节那五件事，能列出来、能断开 |
| 手机的令牌泄露 | 令牌只能做[手机怎么连](#phone)里列的那几件事（改不了设置、删不了素材、读不了登录状态），能列出来、能撤销；配对用的二维码十分钟有效、用一次就作废，猜错会被限速 |
| 日志和页面泄露密码 | 各网站登录状态的内容不进日志、不回给页面；代理的密码回给页面时是 `***` |

### 不防的

1. **下载引擎自己跟的跳转拦不住。** Captae 查得到交给 yt-dlp、ffmpeg 的那一个地址，查不到它们接着跳到哪。一个公网上的地址可以把它们带到你的内网里去。兜底的办法见[不让它碰内网](#egress)。
2. **走代理时域名在代理那头解析**，Captae 只拦得到写明了的内网 IP 和内网名字。
3. **拿到数据卷就拿到一切。** 各网站的登录状态是明文存的（下载时要用），还有代理的密码、AI 模型的密钥。
4. **访问密码走 http 时是明文传的**，只适合自己家的网络。
5. **没有防大量请求把它拖垮。** 有人一直敲登录的入口时，恢复码和访问密码两个入口会被整体锁一会儿（通行密钥登录不受影响，所以你自己进得来）。
6. **没有登录记录**，没有「在别处登录了」的提醒，没有列出所有登录着的设备的地方（只能退出当前这个；改访问密码时别处用密码登录的会一起退出；或者用[找回登录](#reset-login)全清）。
7. **下载工具自己的漏洞**（解析一个特意做坏的媒体文件）不在 Captae 能管的范围里。容器里它们和 Captae 是同一个用户。保持镜像是新的。
8. **没设 `CAPTAE_ORIGIN` 时对外地址按请求算。** 别人用自己的域名指到你的服务器上拿不到你的登录，但公网上请设成固定的。

### 你要自己做的

- 给它配 https，把 `CAPTAE_ORIGIN` 设成那个地址；在反向代理后面设对 `CAPTAE_TRUST_PROXY`。
- 放在公网上、或者内网里有不设防的服务时，照[不让它碰内网](#egress)把出口管起来。
- 数据卷和备份当成机密保管。
- 认领之前别把日志给别人看；用完 `CAPTAE_RESET_LOGIN` 要去掉。
- 只在自己从插件发起连接时点「允许」。
- 手机配对的二维码别截图发给别人；不用手机时把「让手机连接这台服务器」关着。
- 隔一阵更新一次镜像。

<a id="build"></a>

## 13. 自己构建镜像

在仓库根目录：

```sh
deploy/docker/build.sh --platforms linux/amd64 --variants default      # 只要一个
deploy/docker/build.sh                                                  # 两个架构、两种变体
```

镜像装进本机的 Docker，标签是 `captae-server:<版本>-amd64`、`captae-server:<版本>-full-arm64` 这样的。用它：`CAPTAE_IMAGE=captae-server:<版本>-amd64 docker compose up -d`。
第一次构建要十分钟上下（要编 Rust 的程序和 aria2）；另一个架构的要在模拟器里编 aria2，更慢。`deploy/docker/build.sh --help` 有全部的选项。

镜像里带的别人的程序和它们的许可证见 `licenses/server-image.md`（镜像里在 `/opt/captae/licenses/`）。

<a id="phone"></a>

## 14. 手机怎么连

iPhone、Android 上的 Captae 可以连到你的服务器：出门在外也能把链接发给服务器下、看服务器上的素材、存到手机。从应用商店装的 iPhone 版自己下不了 YouTube 这类网站，交给服务器就行。

1. 用 **https 的地址**打开服务器的网页并登录。手机只认 https：服务器只有 `http://192.168.x.x:8787` 这样的地址时，「设置 › 手机」里不出二维码，先照[给它配 https](#https) 做。
2. 在「设置 › 手机」里打开「让手机连接这台服务器」，下面出现一个二维码。它十分钟内有效，只能用一次，过期了页面自己换新的。
3. 手机上打开 Captae，点左上角的设备菜单 ›「管理设备」›「添加服务器」，扫这个二维码。扫不了的话把二维码截图存进手机相册，在扫码页点「从相册选」。
4. 配好以后，服务器和家里的电脑并列在手机的设备菜单里，在哪都连得上。

要知道的几件事：

- 手机拿到的是一个只属于它的令牌，存在手机的钥匙串（iPhone）或 Keystore（Android）里。它能加下载、暂停和继续、看素材库、播放、存到手机、按剪辑方案导出；改不了设置，删不了素材，读不了各网站的登录状态。
- 配对过的手机列在「设置 › 手机」里，随时能撤销。关掉那个开关，所有手机都连不上（配对还在，再打开就恢复）。
- 服务器的证书要是手机本来就信的（Let's Encrypt、Cloudflare、Tailscale 签的都行）。自己签的证书：iPhone 上先把根证书装进去并打开完全信任；Android 版不认用户自己装的根证书，只认系统自带的，所以 Android 上要用公开签发的证书。
- 换了域名：在新地址的网页上再出一次二维码，手机上再扫一次。还是原来那一台，不会多出一台。
- 用过 `CAPTAE_RESET_LOGIN=all`：配对过的手机一起清掉了，要重新配对。
- 部署在 Cloudflare 上（按运行时间计费）：手机上的 Captae 开在前台时一直连着服务器，实例不会休眠；切到后台或者锁屏以后就断开。
- 文件存在对象存储里时，手机播放和存到手机的数据直接从对象存储取（服务器给的是限时地址），所以 `CAPTAE_S3_PUBLIC_ENDPOINT`（没设就是 `CAPTAE_S3_ENDPOINT`）也得是 https。
