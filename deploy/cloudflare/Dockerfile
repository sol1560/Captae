# syntax=docker/dockerfile:1.7
# Captae 在 Cloudflare Containers 上用的镜像：服务器镜像（deploy/docker/Dockerfile 出的那个）加上 Litestream 和启动脚本。
# 构建上下文就是这个目录（Deploy to Cloudflare 按钮把 deploy/cloudflare/ 当成新仓库的根，Workers Builds 在那里构建）。
# 这里不编译任何东西：服务器程序、界面、ffmpeg 这些都在底下那个镜像里，这一层只下一个 Litestream（约 20 MB）。
#
# BASE_IMAGE：公开仓库里预先构建好的服务器镜像。本机试、还没有公开镜像时指到自己构建的那个：
#   wrangler.jsonc 的 containers[].images.base.build_vars 里写 "BASE_IMAGE": "captae-server:dev"
# Cloudflare 只跑 linux/amd64 的镜像。
ARG BASE_IMAGE=ghcr.io/sol1560/captae-server:latest

# ---------------------------------------------------------------- Litestream（官方发布的二进制，核对校验和）
FROM ${BASE_IMAGE} AS litestream
ARG TARGETARCH
ARG LITESTREAM_VERSION=0.5.19
# 官方 checksums.txt 里的 SHA-256（licenses/litestream/SOURCE.md）。换版本时两个一起换
ARG LITESTREAM_SHA256_AMD64=35d6df14ea5462e442a56f819318a6fd305ae7d9f8a5d9b71b27662124c2ec87
ARG LITESTREAM_SHA256_ARM64=031b0929c903a52b3a90177f16c168b837bd01978027237806fdca88bbd970f9
USER root
# 两个架构的包都放进这一段（各自核对校验和），下面只取用得上的那一个。这一段不进最后的镜像
ADD --checksum=sha256:${LITESTREAM_SHA256_AMD64} https://github.com/benbjohnson/litestream/releases/download/v${LITESTREAM_VERSION}/litestream-${LITESTREAM_VERSION}-linux-x86_64.tar.gz /dl/amd64.tar.gz
ADD --checksum=sha256:${LITESTREAM_SHA256_ARM64} https://github.com/benbjohnson/litestream/releases/download/v${LITESTREAM_VERSION}/litestream-${LITESTREAM_VERSION}-linux-arm64.tar.gz /dl/arm64.tar.gz
RUN set -eu; mkdir -p /out; tar -xzf "/dl/${TARGETARCH}.tar.gz" -C /out litestream LICENSE; chmod 755 /out/litestream; /out/litestream version

# ---------------------------------------------------------------- 运行
FROM ${BASE_IMAGE}
COPY --from=litestream /out/litestream /opt/captae/litestream
COPY --from=litestream /out/LICENSE /opt/captae/licenses/litestream/LICENSE
COPY --chmod=755 entrypoint.sh /opt/captae/cloudflare-entrypoint.sh
COPY litestream.yml /opt/captae/litestream.yml
# 这个镜像是给 Cloudflare 的：「设置 › 关于」里「怎么更新」写 wrangler deploy 那一种
ENV CAPTAE_DEPLOY=cloudflare
# tini 当 1 号进程（底下那个镜像里就有），把停止信号转给启动脚本换成的 Litestream
ENTRYPOINT ["/usr/bin/tini", "--", "/opt/captae/cloudflare-entrypoint.sh"]
