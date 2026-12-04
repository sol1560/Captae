#!/usr/bin/env bash
# 构建 Captae 服务器的镜像：一条命令出两个架构（amd64、arm64）、两种变体（default、full）。在仓库里哪个目录执行都行。
#
#   deploy/docker/build.sh                                   本机用：四个镜像装进本机的 Docker，每个架构一个标签
#                                                            captae-server:<版本>-amd64、-arm64、<版本>-full-amd64、-full-arm64
#   deploy/docker/build.sh --platforms linux/arm64 --variants default        只要一个
#   deploy/docker/build.sh --image ghcr.io/<谁>/captae-server --push --latest
#                                                            发版用：推上去的是多架构的清单 <镜像>:<版本>、<镜像>:<版本>-full，
#                                                            --latest 再加 <镜像>:latest、<镜像>:full。要先 docker login；
#                                                            发到哪、什么时候发由维护者定（.github/workflows/server-image.yml 调的就是这一条）
#
# 选项：
#   --image <名字>       镜像名，默认 captae-server
#   --version <版本>     默认读根 Cargo.toml 的版本号
#   --platforms <列表>   默认 linux/amd64,linux/arm64
#   --variants <列表>    默认 default,full
#   --push               推到仓库（不给就是装进本机）
#   --latest             只和 --push 或 --merge 一起用：再打 latest（default）和 full（full）两个标签
#   --digests <目录>     只和 --push 一起用：不打标签、按摘要推（一个架构一台机器分开构建时用），摘要写进这个目录，之后用 --merge 合成清单
#                        （要 docker-container 驱动的构建器：docker buildx create --name captae --driver docker-container --use；
#                        Docker 自带的那个构建器不会按摘要推）
#   --merge <目录>       把 --digests 攒下的摘要合成多架构的清单并打标签（不构建）
# 环境变量 CARGO_MIRROR、NPM_REGISTRY：crates.io、npm 的镜像源，原样传给构建（正式的构建不设）。
# 环境变量 CAPTAE_BUILDX_ARGS：另外给 docker buildx build 的参数（比如工作流里的 --cache-from / --cache-to）。
#
# 另一个架构的 sidecars 一段在模拟器里跑（要编 aria2）：Apple Silicon 上构建 amd64 第一次要十分钟上下，之后有缓存。
# 不想等模拟器：一个架构一台机器各自 --push --digests，最后 --merge（工作流就是这样做的）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
IMAGE="captae-server"
VERSION=""
PLATFORMS="linux/amd64,linux/arm64"
VARIANTS="default,full"
PUSH=0
LATEST=0
DIGESTS=""
MERGE=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --image) IMAGE="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --platforms) PLATFORMS="$2"; shift 2 ;;
    --variants) VARIANTS="$2"; shift 2 ;;
    --push) PUSH=1; shift ;;
    --latest) LATEST=1; shift ;;
    --digests) DIGESTS="$2"; shift 2 ;;
    --merge) MERGE="$2"; shift 2 ;;
    -h | --help) sed -n '2,28p' "$0"; exit 0 ;;
    *) echo "不认识的选项：$1（--help 看用法）" >&2; exit 2 ;;
  esac
done
if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
  [[ -n "$VERSION" ]] || { echo "读不到根 Cargo.toml 里的版本号，用 --version 给" >&2; exit 1; }
fi
REVISION="$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)"
if [[ -n "$DIGESTS" && $PUSH == 0 ]] || [[ $LATEST == 1 && $PUSH == 0 && -z "$MERGE" ]]; then
  echo "--digests 只和 --push 一起用；--latest 只和 --push 或 --merge 一起用" >&2
  exit 2
fi

# 变体的标签后缀：default 没有，full 是 -full
suffix() { [[ "$1" == default ]] && echo "" || echo "-$1"; }
tags_of() {
  local v="$1" out=("$IMAGE:$VERSION$(suffix "$v")")
  if [[ $LATEST == 1 ]]; then
    [[ "$v" == default ]] && out+=("$IMAGE:latest") || out+=("$IMAGE:$v")
  fi
  printf '%s\n' "${out[@]}"
}

IFS=',' read -r -a VARIANT_LIST <<<"$VARIANTS"
IFS=',' read -r -a PLATFORM_LIST <<<"$PLATFORMS"
for v in "${VARIANT_LIST[@]}"; do
  [[ "$v" == default || "$v" == full ]] || { echo "变体只有 default、full：$v" >&2; exit 2; }
done

# ---------- 只合清单 ----------
if [[ -n "$MERGE" ]]; then
  for v in "${VARIANT_LIST[@]}"; do
    refs=()
    for f in "$MERGE/$v"-*.digest; do
      [[ -f "$f" ]] || { echo "$MERGE 里没有 $v 的摘要" >&2; exit 1; }
      refs+=("$IMAGE@$(cat "$f")")
    done
    args=()
    while read -r t; do args+=(-t "$t"); done < <(tags_of "$v")
    echo "合清单 ${v}：${refs[*]}"
    docker buildx imagetools create "${args[@]}" "${refs[@]}"
  done
  exit 0
fi

build() { # build <变体> <平台列表> <输出的参数…>
  local v="$1" platforms="$2"
  shift 2
  local args=(
    -f "$ROOT/deploy/docker/Dockerfile" --platform "$platforms"
    --build-arg "VARIANT=$v"
    --build-arg "CAPTAE_IMAGE=$IMAGE:$VERSION$(suffix "$v")"
    --build-arg "CAPTAE_VERSION=$VERSION"
    --build-arg "CAPTAE_REVISION=$REVISION"
  )
  [[ -n "${CARGO_MIRROR:-}" ]] && args+=(--build-arg "CARGO_MIRROR=$CARGO_MIRROR")
  [[ -n "${NPM_REGISTRY:-}" ]] && args+=(--build-arg "NPM_REGISTRY=$NPM_REGISTRY")
  # shellcheck disable=SC2086
  docker buildx build "${args[@]}" ${CAPTAE_BUILDX_ARGS:-} "$@" "$ROOT"
}

for v in "${VARIANT_LIST[@]}"; do
  if [[ $PUSH == 1 && -n "$DIGESTS" ]]; then
    # 按摘要推，一个平台一个文件
    mkdir -p "$DIGESTS"
    for p in "${PLATFORM_LIST[@]}"; do
      arch="${p##*/}"
      echo "== 构建并按摘要推 $v $p"
      build "$v" "$p" --output "type=image,name=$IMAGE,push-by-digest=true,name-canonical=true,push=true" --metadata-file "$DIGESTS/$v-$arch.json"
      # 推上去的那份清单的摘要（containerimage.digest）
      sed -n 's/.*"containerimage\.digest": *"\(sha256:[0-9a-f]*\)".*/\1/p' "$DIGESTS/$v-$arch.json" | head -1 > "$DIGESTS/$v-$arch.digest"
      [[ -s "$DIGESTS/$v-$arch.digest" ]] || { echo "没读到 $v $p 推上去的摘要（$DIGESTS/$v-$arch.json）" >&2; exit 1; }
      echo "   $(cat "$DIGESTS/$v-$arch.digest")"
    done
  elif [[ $PUSH == 1 ]]; then
    args=()
    while read -r t; do args+=(-t "$t"); done < <(tags_of "$v")
    echo "== 构建并推 ${v}（${PLATFORMS}）：$(tags_of "$v" | tr '\n' ' ')"
    build "$v" "$PLATFORMS" "${args[@]}" --push
  else
    # 装进本机：经典的镜像存储一次只装得进一个架构，所以一个架构一个标签
    for p in "${PLATFORM_LIST[@]}"; do
      arch="${p##*/}"
      tag="$IMAGE:$VERSION$(suffix "$v")-$arch"
      echo "== 构建 $tag"
      build "$v" "$p" -t "$tag" --load
    done
  fi
done
if [[ $PUSH == 0 ]]; then
  echo
  docker images --format '{{.Repository}}:{{.Tag}}\t{{.Size}}' | grep -F "$IMAGE:$VERSION" || true
fi
