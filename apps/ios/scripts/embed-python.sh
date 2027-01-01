#!/bin/bash
# Xcode 编完整版时执行（project-full.yml）：把 Python 标准库放进 App，里面的扩展模块改成框架并签名。
# 改成框架、签名用 Python-Apple-support 自带的 utils.sh（Python.xcframework/build/utils.sh）；
# 标准库用 stage.sh 准备好的那份（去掉了用不到的、预先编成字节码）：App 里写不了字节码，不预先编的话每次打开都要重编一遍。
set -euo pipefail
ENGINE="$SRCROOT/../../target/ios-engine"
case "$EFFECTIVE_PLATFORM_NAME" in
  -iphoneos) SLICE=device ;;
  -iphonesimulator) SLICE=sim ;;
  *) echo "error: 不认识的平台 $EFFECTIVE_PLATFORM_NAME"; exit 1 ;;
esac
[ -d "$ENGINE/stage/python/$SLICE/lib/python3.14" ] || { echo "error: 缺 Python 标准库，先运行 scripts/mobile/ios-engine/stage.sh"; exit 1; }
# 不签名的包（CODE_SIGNING_ALLOWED=NO）也给一个临时签名：装的时候由签名工具重新签
export EXPANDED_CODE_SIGN_IDENTITY="${EXPANDED_CODE_SIGN_IDENTITY:--}"
export EXPANDED_CODE_SIGN_IDENTITY_NAME="${EXPANDED_CODE_SIGN_IDENTITY_NAME:-临时签名}"
export PROJECT_DIR="$SRCROOT"
mkdir -p "$CODESIGNING_FOLDER_PATH/python/lib"
rsync -a --delete "$ENGINE/stage/python/$SLICE/lib/" "$CODESIGNING_FOLDER_PATH/python/lib/"
set +u
source "$ENGINE/src/python-ios/Python.xcframework/build/utils.sh"
process_dylibs ../../target/ios-engine/src/python-ios/Python.xcframework python/lib/python3.14/lib-dynload
