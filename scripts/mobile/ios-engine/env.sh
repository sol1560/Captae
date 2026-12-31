# shellcheck shell=bash disable=SC2034
# iOS 完整版下载引擎（内嵌 Python、yt-dlp、QuickJS、FFmpeg）构建脚本共用的版本、校验值和函数。
# yt-dlp、QuickJS、FFmpeg、LAME、dav1d 的版本和校验值跟 Android 那份走（../android-engine/env.sh），只在那里改。
# 在 macOS 自带的 bash 3.2 上也要能执行：变量后面紧跟中文时写成 ${变量}。
export CAPTAE_ENGINE_WORK="${CAPTAE_IOS_ENGINE_WORK:-$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)/target/ios-engine}"
# shellcheck source=../android-engine/env.sh
source "$(dirname "${BASH_SOURCE[0]}")/../android-engine/env.sh"

IOS_SCRIPTS="$ROOT/scripts/mobile/ios-engine"
ENGINE_C="$ROOT/apps/ios/Engine"
# 和 App 一样（apps/ios/project.yml）
IOS_MIN="${IPHONEOS_DEPLOYMENT_TARGET:-26.0}"

# 编给谁：device 真机、sim Apple 芯片上的模拟器；host 是这台 Linux（只给测试用，不发布）
if [[ "$(uname -s)" == Darwin ]]; then
  TARGETS=(${CAPTAE_ENGINE_TARGETS:-device sim})
else
  TARGETS=(host)
fi
JOBS="$(sysctl -n hw.ncpu 2>/dev/null || nproc)"

# 设好某个目标的编译器：CC、AR、CFLAGS_T、LDFLAGS_T、SDK_NAME、TRIPLE、CONFIG_HOST
use_target() {
  case "$1" in
    device) SDK_NAME=iphoneos; TRIPLE="arm64-apple-ios$IOS_MIN" ;;
    sim) SDK_NAME=iphonesimulator; TRIPLE="arm64-apple-ios$IOS_MIN-simulator" ;;
    host) SDK_NAME=; TRIPLE= ;;
    *) echo "不认识的目标：$1" >&2; exit 2 ;;
  esac
  PREFIX_MAP="-ffile-prefix-map=$WORK=/build -ffile-prefix-map=$ROOT=/captae"
  if [[ -n "$SDK_NAME" ]]; then
    SYSROOT="$(xcrun --sdk "$SDK_NAME" --show-sdk-path)"
    CC="$(xcrun --sdk "$SDK_NAME" -f clang)"
    AR="$(xcrun --sdk "$SDK_NAME" -f ar)"
    RANLIB="$(xcrun --sdk "$SDK_NAME" -f ranlib)"
    STRIP="$(xcrun --sdk "$SDK_NAME" -f strip)"
    NM="$(xcrun --sdk "$SDK_NAME" -f nm)"
    CFLAGS_T="-target $TRIPLE -isysroot $SYSROOT"
    LDFLAGS_T="-target $TRIPLE -isysroot $SYSROOT"
    CONFIG_HOST="aarch64-apple-darwin"
  else
    SYSROOT=
    CC=clang AR=ar RANLIB=ranlib STRIP=strip NM=nm
    CFLAGS_T= LDFLAGS_T=
    CONFIG_HOST="$(uname -m)-linux-gnu"
  fi
  T="$WORK/build/$1"
  mkdir -p "$T"
}

# Python：BeeWare 的 Python-Apple-support（python.org 的源码加 OpenSSL、XZ 这些依赖，编成 iOS 用的 xcframework）。
# 换版本时 PYIOS_VERSION 要和包里 VERSIONS 写的一致，host 用的 uv Python 也跟着同一个 3.14
PYIOS_VERSION="3.14.11"
PYIOS_BUILD="b16"
PYIOS_URL="https://github.com/beeware/Python-Apple-support/releases/download/3.14-$PYIOS_BUILD/Python-3.14-iOS-support.$PYIOS_BUILD.tar.gz"
PYIOS_SHA256="6325ff19b7ec06d0d90b882903d24000ff6935f1e8936674a100c6115cca26f2"

# 根证书：Python 和 yt-dlp 在 iOS 上读不到系统的证书，随 App 带 Mozilla 那一份（PyPI 的 certifi，MPL-2.0）
CERTIFI_VERSION="2026.11.20"
CERTIFI_URL="https://files.pythonhosted.org/packages/6d/39/5eec3296860b94ac20bb8ed807725b88f6adfab3f343df592afd975f5f86/certifi-$CERTIFI_VERSION-py3-none-any.whl"
CERTIFI_SHA256="7422df25243767b9877031a2248cb14d09ddac9beee846f4cef3d5c9191d488f"
