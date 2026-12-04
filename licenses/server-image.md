# 服务器镜像里带了什么

Captae 服务器（自己部署的网页版）的镜像由 `deploy/docker/Dockerfile` 构建，有 `default` 和 `full` 两种变体、amd64 和 arm64 两个架构。
Captae 自己的代码（`/opt/captae/captae-server`、`/opt/captae/web/`）是 AGPL-3.0-or-later，源码就是本仓库；许可证全文和第三方声明在镜像里的 `/opt/captae/LICENSE`、`/opt/captae/THIRD_PARTY_NOTICES.md`。
下面是镜像里别人的东西。许可证全文：这个目录（镜像里是 `/opt/captae/licenses/`）、Debian 包各自的 `/usr/share/doc/<包>/copyright`、
Python 包各自的 `dist-info/`。

## 两种变体都有的

| 是什么 | 版本 | 许可证 | 从哪来 | 详见 |
|---|---|---|---|---|
| Debian 12（bookworm）基础系统：glibc、bash、coreutils、apt、dpkg 等 90 多个包 | `debian:bookworm-slim` 官方镜像 | 各包各自的（GPL、LGPL、BSD、MIT 等） | Docker 官方镜像；源码 https://snapshot.debian.org 和 `apt-get source <包>` | 镜像里 `/usr/share/doc/*/copyright` |
| tini（1 号进程） | 0.19.0（Debian 包） | MIT | Debian 12 | `/usr/share/doc/tini/copyright` |
| ca-certificates（根证书） | Debian 包 | MPL-2.0（证书数据）、GPL-2.0-or-later（脚本） | Debian 12 | `/usr/share/doc/ca-certificates/copyright` |
| fontconfig 的配置、DejaVu 字体（西文） | 2.14.1、2.37（Debian 包） | fontconfig 是 MIT 一类；DejaVu 是 Bitstream Vera 的许可证加公有领域的改动 | Debian 12 | `/usr/share/doc/fonts-dejavu-core/copyright` |
| Noto Sans CJK 常规体（中日韩字体，一个文件） | Sans 2.004（Debian 包 1:20220127+repack1-1） | SIL Open Font License 1.1 | Debian 12 的 `fonts-noto-cjk`，只取一个字体文件 | `noto-cjk/` |
| FFmpeg、ffprobe（共用库的构建） | 9.0.2 | GPL-3.0-or-later | BtbN/FFmpeg-Builds 的 `gpl-shared` | `ffmpeg/` |
| aria2 | 1.37.0 | GPL-2.0-or-later（含 OpenSSL 例外），和 OpenSSL 3 链接后按 GPL-3.0-or-later | 构建镜像时从源码编（静态链接 OpenSSL、c-ares、zlib、Expat、SQLite） | `aria2/` |
| yt-dlp（官方目录版，自带 Python） | 2026.10.26（运行时会自己更新到数据卷里，见 `docs/DEPLOY.md`） | 源码 Unlicense；官方打包含 GPL-3.0-or-later 组件 | 官方 release，验官方签名 | `yt-dlp/` |
| deno | 2.9.8 | MIT | 官方 release | `deno/` |
| 服务器程序编进去的 Rust 依赖 | 见清单 | 大多 MIT / Apache-2.0，另有 BSD、ISC、MPL-2.0 等 | crates.io | `rust-crates-server.md` |
| 界面打进去的 npm 依赖、affectUI 组件、图标、Geist 字体、登录页用的 Blender 开放电影剧照 | 见清单 | MIT、0BSD、OFL-1.1、CC BY | 同桌面端 | `npm-packages.md`、`affectui/`、`hugeicons/`、`geist/`、`blender-stills/` |

## 只在 `full` 变体里的

| 是什么 | 版本 | 许可证 | 从哪来 | 详见 |
|---|---|---|---|---|
| Python（解释器和标准库）和它依赖的系统库（OpenSSL、SQLite、Expat、libffi、zlib、bzip2、xz、ncurses、readline 等 20 来个 Debian 包） | 3.11.2（Debian 包） | Python 是 PSF-2.0；其余各包各自的（readline 是 GPL-3.0-or-later，由 Debian 的 Python 动态加载） | Debian 12 | `/usr/share/doc/*/copyright` |
| 语音转文字的 Python 包（faster-whisper、CTranslate2、PyAV、numpy 等 23 个）和 wheel 里随带的库（PyAV 自带的一份 FFmpeg 含 x264、x265，按 GPL 分发） | 见清单 | MIT、BSD、Apache-2.0、MPL-2.0、PSF-2.0；随带的库另有 GPL、LGPL | PyPI 的 wheel，版本和校验值钉在 `deploy/docker/requirements-full.txt` | `server-full-python.md` |
| ONNX Runtime 的动态库（搜画面用） | 1.32.0 | MIT，另见它自己的第三方声明 | 微软发在 PyPI 上的 wheel 里取出来的 | `onnxruntime/` |

语音转文字的模型（faster-whisper 的 Whisper 模型，MIT）和搜画面的模型（SigLIP 2，Apache-2.0，`siglip2/README.md`）不在镜像里，用到时下到数据卷里。

## 源码

GPL / LGPL 的程序和库（FFmpeg 两份、aria2、yt-dlp 官方打包里的 GPL 组件、x264、x265、GnuTLS、Nettle、GMP、readline 和 Debian 基础系统里的 GPL 包）
的源码获取方式见各自的目录和上面「从哪来」一栏。`README.md` 里的书面承诺对镜像同样适用：自发布起三年内，可以通过项目的 GitHub Issues 索取对应版本的完整源码。
