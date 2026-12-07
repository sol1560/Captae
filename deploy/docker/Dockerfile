# syntax=docker/dockerfile:1.7
# Captae 服务器（自己部署的网页版）的镜像。构建上下文是仓库根目录。平时用 deploy/docker/build.sh（一条命令出两个架构、两种变体）；直接构建：
#   docker buildx build -f deploy/docker/Dockerfile --platform linux/arm64 -t captae-server:dev --load .
#   docker buildx build -f deploy/docker/Dockerfile --platform linux/arm64 --build-arg VARIANT=full -t captae-server:dev-full --load .
# 两种变体（--build-arg VARIANT=）：
#   default  下载、播放、转换、剪辑、烧录字幕都有；不带语音转文字和搜画面
#   full     在 default 上面多三层：Python 和装好 faster-whisper 的虚拟环境（语音转文字）、ONNX Runtime 的动态库（搜画面）。
#            前面的层和 default 是同一份，换变体只多下这三层
# 各段：
#   web       界面（npm run build:web），跑在构建机的架构上
#   build     服务器程序 captae-server，跑在构建机的架构上，目标架构不一样时交叉编（不在模拟器里跑 rustc）
#   sidecars  外部程序：照 scripts/fetch-sidecars-linux.sh 准备（yt-dlp 验官方签名、deno、BtbN 的 ffmpeg、自己从源码编的 aria2）。
#             这一段跑在目标架构上（aria2 要在目标架构上编）；结果在缓存里，换版本才重编
#   fonts     中日韩字体：Debian 12 的 fonts-noto-cjk 包里只取 Noto Sans CJK 的常规体一个文件（见下面那一段的说明）
#   extras-*  full 变体多出来的东西（default 是空的）
#   run       Debian 12，非 root 用户，数据在 /data 一个卷里
# 不用 apt 的 ffmpeg 和 aria2：Debian 12 的 aria2 是 1.36，不认核心库传的 --no-want-digest-header；apt 的 ffmpeg 会带进四百多 MB 的依赖。
ARG RUST_IMAGE=rust:1.93-bookworm
ARG NODE_IMAGE=node:22.22.0-bookworm-slim
ARG BASE_IMAGE=debian:bookworm-slim
# 变体：default / full（见开头）
ARG VARIANT=default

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
COPY scripts/captae_whisper.py scripts/captae_align.py ./scripts/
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
# 下载的包和编好的 aria2 放在缓存里（按架构分开）。CAPTAE_SIDECARS_ONLY=1：不编 captae 命令行（服务器镜像里不带它）。
# CAPTAE_SIDECARS_FFMPEG=shared：ffmpeg、ffprobe 用同一次构建的共用库版（两个静态程序各 126 MB，共用库版一共 150 MB 上下）。
# 两个程序的 RPATH 是 $ORIGIN/../lib，所以 bin/、lib/ 两层原样放在 /opt/captae/ffmpeg-shared/ 下面，/opt/captae/ffmpeg、ffprobe 是指过去的链接
# （核心库在 CAPTAE_SIDECAR_DIR 里按名字找；动态加载器按程序的真实路径算 $ORIGIN，经链接启动也找得到库）
RUN --mount=type=cache,id=captae-sidecars-${TARGETARCH},target=/cache,sharing=locked \
    set -eu; \
    CAPTAE_SIDECAR_CACHE=/cache CAPTAE_SIDECARS_ONLY=1 CAPTAE_SIDECARS_FFMPEG=shared bash /src/scripts/fetch-sidecars-linux.sh; \
    O=/src/apps/desktop/src-tauri/binaries/linux; \
    mkdir -p /opt/captae; cp "$O"/bin/aria2c "$O"/bin/deno /opt/captae/; cp -a "$O/yt-dlp" "$O/ffmpeg-shared" /opt/captae/; \
    ln -s ffmpeg-shared/bin/ffmpeg /opt/captae/ffmpeg; ln -s ffmpeg-shared/bin/ffprobe /opt/captae/ffprobe; \
    /opt/captae/ffmpeg -version | head -1; /opt/captae/ffprobe -version | head -1; \
    du -sh /opt/captae/*

# ---------------------------------------------------------------- 中日韩字体
# 烧录字幕时核心库按文字指定 Noto Sans CJK SC / JP / KR（crates/captae-core/src/ffmpeg.rs 的 cjk_font_for），镜像里没有的话烧出来是方块。
# Debian 12 的 fonts-noto-cjk（1:20220127+repack1-1，SIL OFL 1.1）装下来 91 MB：黑体、宋体各一个常规体和一个粗体。
# 这里只取黑体常规体那一个文件（19.5 MB，一个文件里简体、繁体、香港、日文、韩文五种字形都有），粗体由 libass 加粗；
# 连同包里的字体配置（按语言选哪一种字形）和版权文件。文件的校验值写死，包变了就停下来
FROM --platform=$BUILDPLATFORM ${BASE_IMAGE} AS fonts
ARG NOTO_CJK_SHA256=b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a
RUN set -eu; apt-get update; cd /tmp; apt-get download fonts-noto-cjk; dpkg-deb -x fonts-noto-cjk_*.deb x; rm -rf /var/lib/apt/lists/*; \
    F=x/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc; \
    echo "$NOTO_CJK_SHA256  $F" | sha256sum -c -; \
    mkdir -p /out/usr/share/fonts/opentype/noto /out/etc/fonts/conf.d /out/usr/share/doc/fonts-noto-cjk; \
    cp "$F" /out/usr/share/fonts/opentype/noto/; \
    cp x/usr/share/fontconfig/conf.avail/70-fonts-noto-cjk.conf /out/etc/fonts/conf.d/; \
    cp x/usr/share/doc/fonts-noto-cjk/copyright /out/usr/share/doc/fonts-noto-cjk/; \
    ls -l /out/usr/share/fonts/opentype/noto

# ---------------------------------------------------------------- full 变体多出来的
FROM ${BASE_IMAGE} AS extras-default
RUN mkdir -p /opt/extras

FROM sidecars AS extras-full
ARG TARGETARCH
# 搜画面运行时加载的动态库（微软官方的 ONNX Runtime，校验值在脚本里写死）
RUN --mount=type=cache,id=captae-sidecars-${TARGETARCH},target=/cache,sharing=locked \
    set -eu; \
    CAPTAE_SIDECAR_CACHE=/cache CAPTAE_SIDECARS_ONLY=1 CAPTAE_SIDECARS_FFMPEG=shared CAPTAE_SIDECARS_ORT=1 bash /src/scripts/fetch-sidecars-linux.sh; \
    mkdir -p /opt/extras; cp /src/apps/desktop/src-tauri/binaries/linux/lib/libonnxruntime.so.* /opt/extras/; ls -l /opt/extras
# 语音转文字：虚拟环境建在运行时的同一个路径上（/opt/captae/venv，路径写在环境里，挪不了）。
# 版本和每个包的校验值钉在 requirements-full.txt（pip-compile --generate-hashes 生成的，怎么重新生成见那个文件的开头）；只装现成的 wheel。
# 装完去掉 pip（运行时用不上）。onnxruntime 的 wheel 里自带一份 libonnxruntime：和上面那一份逐字节相同时换成链接，省一份
COPY deploy/docker/requirements-full.txt /src/deploy/docker/requirements-full.txt
RUN --mount=type=cache,id=captae-pip-${TARGETARCH},target=/root/.cache/pip,sharing=locked \
    set -eu; apt-get update; apt-get install -y --no-install-recommends python3-venv; rm -rf /var/lib/apt/lists/*; \
    python3 -m venv /opt/captae/venv; \
    /opt/captae/venv/bin/pip install --disable-pip-version-check --no-warn-script-location --only-binary :all: --require-hashes -r /src/deploy/docker/requirements-full.txt; \
    /opt/captae/venv/bin/python3 -c "import ctranslate2, onnxruntime, av, faster_whisper; print('faster-whisper', faster_whisper.__version__, 'ctranslate2', ctranslate2.__version__, 'onnxruntime', onnxruntime.__version__, 'av', av.__version__)"; \
    /opt/captae/venv/bin/pip freeze --all > /opt/captae/venv/requirements.lock; \
    /opt/captae/venv/bin/pip uninstall -y -q pip setuptools 2>/dev/null || /opt/captae/venv/bin/pip uninstall -y -q pip; \
    rm -rf /opt/captae/venv/bin/pip* /opt/captae/venv/bin/activate* /opt/captae/venv/bin/Activate.ps1; \
    A="$(ls /opt/extras/libonnxruntime.so.*)"; \
    for B in /opt/captae/venv/lib/python3*/site-packages/onnxruntime/capi/libonnxruntime.so.*; do \
      if [ "$(sha256sum < "$A")" = "$(sha256sum < "$B")" ]; then ln -sf "/opt/captae/$(basename "$A")" "$B"; echo "ONNX Runtime 的库两份相同，wheel 里那一份换成链接"; \
      else echo "ONNX Runtime 的库两份不一样（$(basename "$A") 和 $(basename "$B")），各留各的"; fi; \
    done; \
    du -sh /opt/captae/venv

FROM extras-${VARIANT} AS extras

# ---------------------------------------------------------------- 运行
FROM ${BASE_IMAGE} AS run-base
# tini：当 1 号进程，回收 yt-dlp、ffmpeg 留下的子进程，转发停止信号。
# fontconfig-config、fonts-dejavu-core：烧录字幕要有字体配置和一种西文字体；中日韩的在下面从 fonts 那一段拷进来
RUN set -eu; apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates tini fontconfig-config fonts-dejavu-core; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid 10001 captae; useradd --uid 10001 --gid 10001 --home-dir /home/captae --create-home --shell /usr/sbin/nologin captae; \
    mkdir -p /data; chown captae:captae /data
COPY --from=fonts /out/ /
COPY --from=sidecars /opt/captae /opt/captae
COPY --from=build /captae-server /opt/captae/captae-server
COPY --from=web /src/apps/desktop/dist-web /opt/captae/web
# 各个附带程序和依赖的许可证全文
COPY licenses /opt/captae/licenses
# Captae 自己的许可证全文（AGPL-3.0-or-later）和第三方声明：和桌面端的安装包带的是同样两份
COPY LICENSE THIRD_PARTY_NOTICES.md /opt/captae/

FROM run-base AS run-default

FROM run-base AS run-full
# Python（Debian 12 的 3.11，只要解释器和标准库）；虚拟环境和 ONNX Runtime 的库各一层。
# /opt/captae/python3：核心库先在 CAPTAE_SIDECAR_DIR 里按名字找 python3，找到的是这个转到虚拟环境的小脚本
#（直接放一个指向 venv/bin/python3 的链接不行：Python 按启动它的路径找 pyvenv.cfg，经链接启动就认不出虚拟环境）
RUN set -eu; apt-get update; apt-get install -y --no-install-recommends python3; rm -rf /var/lib/apt/lists/*
COPY --from=extras /opt/captae/venv /opt/captae/venv
COPY --from=extras /opt/extras/ /opt/captae/
RUN printf '#!/bin/sh\nexec /opt/captae/venv/bin/python3 "$@"\n' > /opt/captae/python3; chmod 755 /opt/captae/python3; \
    /opt/captae/python3 -c "import faster_whisper, sys; print('语音转文字的环境：Python', sys.version.split()[0], 'faster-whisper', faster_whisper.__version__)"; \
    ls -l /opt/captae/libonnxruntime.so.*

FROM run-${VARIANT} AS run
ARG VARIANT
# 镜像的名字（「设置 › 关于」里显示）和版本。发布时由构建命令给（deploy/docker/build.sh）
ARG CAPTAE_IMAGE="captae-server (local build)"
ARG CAPTAE_VERSION="dev"
ARG CAPTAE_REVISION=""
LABEL org.opencontainers.image.title="Captae server" \
      org.opencontainers.image.description="Captae self-hosted web version (${VARIANT} variant)" \
      org.opencontainers.image.source="https://github.com/sol1560/Captae" \
      org.opencontainers.image.documentation="https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.en.md" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.version="${CAPTAE_VERSION}" \
      org.opencontainers.image.revision="${CAPTAE_REVISION}" \
      app.captae.variant="${VARIANT}"
ENV CAPTAE_HOME=/data \
    CAPTAE_WEB_DIR=/opt/captae/web \
    CAPTAE_SIDECAR_DIR=/opt/captae \
    CAPTAE_IMAGE=${CAPTAE_IMAGE} \
    PATH=/opt/captae:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    # yt-dlp、deno、字体、语音转文字的模型下载的缓存：放在谁都能写的地方（用 --user 换了用户也能用），不进数据卷
    XDG_CACHE_HOME=/tmp/captae-cache \
    DENO_DIR=/tmp/captae-cache/deno \
    # glibc 的 malloc：1 MiB 以上的块一律单独向系统要、用完就还。不设的话算恢复码、访问密码的哈希（argon2id，一次 19 MiB）
    # 用过的内存会一直留在进程里：实测首次设置以后服务器从 4 MB 涨到 140 MB 再也不降，内存小的机器上后面的下载、转换就不够用了
    MALLOC_MMAP_THRESHOLD_=1048576
# 普通用户（uid 10001）。数据卷要归它：命名卷第一次用时会照镜像里 /data 的主人建；挂宿主机目录时见启动日志里的说明和 docs/DEPLOY.md
USER captae
VOLUME /data
EXPOSE 8787
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 CMD ["/opt/captae/captae-server", "healthcheck"]
ENTRYPOINT ["/usr/bin/tini", "--", "/opt/captae/captae-server"]
