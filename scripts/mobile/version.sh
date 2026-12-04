#!/usr/bin/env bash
# 手机 App 的版本号只有一个出处：仓库根 Cargo.toml 的 [workspace.package] version（桌面端、命令行、服务器也是它）。
# 发版时只改那一处，两个 App 跟着走：
#   Android  apps/android/app/build.gradle.kts 配置时直接读 Cargo.toml（versionName 和 versionCode），不用跑这个脚本
#   iOS      Xcode 读不了 TOML，所以由这个脚本写一份 target/mobile/CaptaeVersion.xcconfig（不入库），
#            apps/ios/project.yml 把它当工程的配置文件；scripts/mobile/build-rust-ios.sh 每次都会顺手写一遍，
#            CaptaeKit 编译前的检查会核对它和 Cargo.toml 是不是同一个数，不一样就停下
#
# 用法：
#   scripts/mobile/version.sh            只打印版本号（0.5.0）
#   scripts/mobile/version.sh code       打印 Android 的 versionCode 基数（主*10000 + 次*100 + 修订；每个 ABI 的包再乘 10 加一位，见 build.gradle.kts）
#   scripts/mobile/version.sh ios        写 target/mobile/CaptaeVersion.xcconfig
# iOS 的构建号（CFBundleVersion）默认是 1；同一个版本要再传一次 TestFlight 时用 CAPTAE_BUILD_NUMBER=2 重新生成，
# 或者在 xcodebuild 的命令行上写 CURRENT_PROJECT_VERSION=2。
# 这个脚本跑在 macOS 自带的 bash 3.2 上：字符串里变量后面紧跟中文时写成 ${变量}。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"

# [workspace.package] 那一段里的 version = "…"
VERSION="$(awk '
  /^\[/ { in_pkg = ($0 == "[workspace.package]") }
  in_pkg && /^version[ \t]*=/ { gsub(/^version[ \t]*=[ \t]*"|"[ \t]*$/, ""); print; exit }
' "$ROOT/Cargo.toml")"
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Cargo.toml 的 [workspace.package] version 读不出来，或者不是 主.次.修订 三段数字：「${VERSION}」" >&2
  exit 2
fi

case "${1:-}" in
  "")
    echo "$VERSION"
    ;;
  code)
    IFS=. read -r major minor patch <<<"$VERSION"
    echo $((major * 10000 + minor * 100 + patch))
    ;;
  ios)
    OUT="$ROOT/target/mobile"
    mkdir -p "$OUT"
    BUILD="${CAPTAE_BUILD_NUMBER:-1}"
    if ! [[ "$BUILD" =~ ^[0-9]+$ ]]; then
      echo "CAPTAE_BUILD_NUMBER 要是一个整数：「${BUILD}」" >&2
      exit 2
    fi
    {
      echo "// scripts/mobile/version.sh 生成的，不要手改。版本号的出处是仓库根 Cargo.toml 的 [workspace.package] version。"
      echo "MARKETING_VERSION = $VERSION"
      echo "CURRENT_PROJECT_VERSION = $BUILD"
    } > "$OUT/CaptaeVersion.xcconfig"
    echo "${OUT}/CaptaeVersion.xcconfig（${VERSION}，构建号 ${BUILD}）"
    ;;
  *)
    echo "用法：scripts/mobile/version.sh [code|ios]" >&2
    exit 2
    ;;
esac
