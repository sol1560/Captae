# syntax=docker/dockerfile:1.7
# Captae 服务器（自己部署的网页版）的镜像。构建上下文是仓库根目录：
#   docker buildx build -f deploy/docker/Dockerfile --platform linux/arm64 -t captae-server:dev --load .
# 四段：
#   web       界面（npm run build:web），跑在构建机的架构上
#   build     服务器程序 captae-server，跑在构建机的架构上，目标架构不一样时交叉编（不在模拟器里跑 rustc）
#   sidecars  外部程序：照 scripts/fetch-sidecars-linux.sh 准备（yt-dlp 验官方签名、deno、BtbN 的静态 ffmpeg、自己从源码编的 aria2）。
#             这一段跑在目标架构上（aria2 要在目标架构上编）；结果在缓存里，换版本才重编
#   run       Debian 12，非 root 用户，数据在 /data 一个卷里
# 不用 apt 的 ffmpeg 和 aria2：Debian 12 的 aria2 是 1.36，不认核心库传的 --no-want-digest-header；apt 的 ffmpeg 会带进四百多 MB 的依赖。
ARG RUST_IMAGE=rust:1.93-bookworm
ARG NODE_IMAGE=node:22.22.0-bookworm-slim
ARG BASE_IMAGE=debian:bookworm-slim

# ---------------------------------------------------------------- 界面
FROM --platform=$BUILDPLATFORM ${NODE_IMAGE} AS web
# 可选：npm 的镜像源。不给就照 package-lock.json 里记的地址下
ARG NPM_REGISTRY=""
WORKDIR /src/apps/desktop
COPY apps/desktop/package.json apps/desktop/package-lock.json ./
RUN --mount=type=cache,id=captae-npm,target=/root/.npm \
    set -eu; if [ -n "$NPM_REGISTRY" ]; then npm config set registry "$NPM_REGISTRY"; fi; npm ci --no-audit --no-fund
COPY apps/desktop/index.html apps/desktop/tsconfig.json apps/desktop/vite.config.ts apps/desktop/vite.web.config.ts ./
COPY apps/desktop/src ./src
COPY apps/desktop/release-notes ./release-notes
# 只出产物，不在这里做类型检查（npm run build:web 里的 tsc 要读仓库里别处的文件，是开发时和 CI 的事）
RUN npx vite build -c vite.web.config.ts --mode web && npx vite build -c vite.web.config.ts --mode login && ls dist-web dist-web/_login

# ---------------------------------------------------------------- 服务器程序
FROM --platform=$BUILDPLATFORM ${RUST_IMAGE} AS build
ARG TARGETARCH
ARG BUILDARCH
# 可选：crates.io 的镜像（sparse 的地址）。正式的构建不用
ARG CARGO_MIRROR=""
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) echo x86_64-unknown-linux-gnu > /triple; echo x86_64-linux-gnu > /gnu; echo gcc-x86-64-linux-gnu > /gccpkg ;; \
      arm64) echo aarch64-unknown-linux-gnu > /triple; echo aarch64-linux-gnu > /gnu; echo gcc-aarch64-linux-gnu > /gccpkg ;; \
      *) echo "不支持的架构 $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    if [ "$TARGETARCH" != "$BUILDARCH" ]; then \
      apt-get update; apt-get install -y --no-install-recommends "$(cat /gccpkg)" "libc6-dev-$TARGETARCH-cross"; rm -rf /var/lib/apt/lists/*; \
      rustup target add "$(cat /triple)"; \
    fi
WORKDIR /src
# 工作区的清单和锁文件、全部成员（cargo 要读每个成员的清单；只编 captae-server 和它依赖的）、核心库 include_str! 的脚本
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps/desktop/src-tauri ./apps/desktop/src-tauri
COPY scripts/captae_whisper.py ./scripts/captae_whisper.py
# 依赖里没有 openssl（webauthn-rs 0.6 是纯 Rust，reqwest 用 rustls）：要 C 编译器的只有 ring 和自带的 SQLite，装对应的交叉 gcc 就够
RUN --mount=type=cache,id=captae-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=captae-server-target-${TARGETARCH},target=/cache/target,sharing=locked \
    set -eu; \
    if [ -n "$CARGO_MIRROR" ]; then printf '[source.crates-io]\nreplace-with = "mirror"\n[source.mirror]\nregistry = "%s"\n' "$CARGO_MIRROR" > /usr/local/cargo/config.toml; fi; \
    TRIPLE="$(cat /triple)"; GNU="$(cat /gnu)"; STRIP=strip; \
    if [ "$TARGETARCH" != "$BUILDARCH" ]; then \
      U="$(echo "$TRIPLE" | tr 'a-z-' 'A-Z_')"; L="$(echo "$TRIPLE" | tr '-' '_')"; \
      export "CARGO_TARGET_${U}_LINKER=$GNU-gcc" "CC_$L=$GNU-gcc" "AR_$L=$GNU-ar"; STRIP="$GNU-strip"; \
    fi; \
    CARGO_TARGET_DIR=/cache/target cargo build --release --locked -p captae-server --target "$TRIPLE"; \
    cp "/cache/target/$TRIPLE/release/captae-server" /captae-server; "$STRIP" /captae-server; ls -l /captae-server

# ---------------------------------------------------------------- 外部程序
FROM ${BASE_IMAGE} AS sidecars
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl unzip xz-utils gnupg perl pkg-config python3 build-essential && rm -rf /var/lib/apt/lists/*
COPY scripts/fetch-sidecars-linux.sh /src/scripts/fetch-sidecars-linux.sh
COPY crates/captae-core/assets/yt-dlp-public.key /src/crates/captae-core/assets/yt-dlp-public.key
# 下载的包和编好的 aria2 放在缓存里（按架构分开）。CAPTAE_SIDECARS_ONLY=1：不编 captae 命令行（服务器镜像里不带它）
RUN --mount=type=cache,id=captae-sidecars-${TARGETARCH},target=/cache,sharing=locked \
    set -eu; \
    CAPTAE_SIDECAR_CACHE=/cache CAPTAE_SIDECARS_ONLY=1 bash /src/scripts/fetch-sidecars-linux.sh; \
    O=/src/apps/desktop/src-tauri/binaries/linux; \
    mkdir -p /opt/captae; cp "$O"/bin/ffmpeg "$O"/bin/ffprobe "$O"/bin/aria2c "$O"/bin/deno /opt/captae/; cp -a "$O/yt-dlp" /opt/captae/yt-dlp; \
    du -sh /opt/captae/*

# ---------------------------------------------------------------- 运行
FROM ${BASE_IMAGE} AS run
# 镜像的名字（「设置 › 关于」里显示）。发布时由构建命令给
ARG CAPTAE_IMAGE="captae-server (local build)"
# tini：当 1 号进程，回收 yt-dlp、ffmpeg 留下的子进程，转发停止信号。
# fontconfig-config、fonts-dejavu-core：烧录字幕要有字体配置和至少一种字体（中日韩的字体没带，见部署说明）
RUN set -eu; apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates tini fontconfig-config fonts-dejavu-core; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid 10001 captae; useradd --uid 10001 --gid 10001 --home-dir /home/captae --create-home --shell /usr/sbin/nologin captae; \
    mkdir -p /data; chown captae:captae /data
COPY --from=sidecars /opt/captae /opt/captae
COPY --from=build /captae-server /opt/captae/captae-server
COPY --from=web /src/apps/desktop/dist-web /opt/captae/web
# 各个附带程序和依赖的许可证全文
COPY licenses /opt/captae/licenses
ENV CAPTAE_HOME=/data \
    CAPTAE_WEB_DIR=/opt/captae/web \
    CAPTAE_SIDECAR_DIR=/opt/captae \
    CAPTAE_IMAGE=${CAPTAE_IMAGE} \
    PATH=/opt/captae:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    # yt-dlp、deno 的缓存：放在谁都能写的地方（用 --user 换了用户也能用），不进数据卷
    XDG_CACHE_HOME=/tmp/captae-cache \
    DENO_DIR=/tmp/captae-cache/deno
# 普通用户（uid 10001）。数据卷要归它：命名卷第一次用时会照镜像里 /data 的主人建；挂宿主机目录时见启动日志里的说明
USER captae
VOLUME /data
EXPOSE 8787
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 CMD ["/opt/captae/captae-server", "healthcheck"]
ENTRYPOINT ["/usr/bin/tini", "--", "/opt/captae/captae-server"]
