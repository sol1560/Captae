#!/usr/bin/env bash
# 编 QuickJS 和引擎自己的 C 代码，和 Python、FFmpeg 链成一个动态库：
#   真机、模拟器：target/ios-engine/build/<目标>/CaptaeEngine.framework，两份再合成 target/ios-engine/CaptaeEngine.xcframework
#   host：target/ios-engine/build/host/libcaptae_engine.so 和测试程序 enginetest
# 要先跑过 fetch.sh、build-libs.sh
source "$(dirname "$0")/env.sh"
QJS_SRC="$WORK/src/quickjs-$QJS_VERSION"

for t in "${TARGETS[@]}"; do
  use_target "$t"
  O="$T/engine"
  rm -rf "$O"
  mkdir -p "$O"
  if [[ -n "$SDK_NAME" ]]; then
    case "$t" in
      device) SLICE="$WORK/src/python-ios/Python.xcframework/ios-arm64" ;;
      sim) SLICE="$WORK/src/python-ios/Python.xcframework/ios-arm64_x86_64-simulator" ;;
    esac
    PY_CFLAGS="-I$SLICE/Python.framework/Headers"
    PY_LIBS=(-F"$SLICE" -framework Python)
  else
    PYHOST="${CAPTAE_HOST_PYTHON:-$(uv python find "3.14")}"
    PYPRE="$("$PYHOST" -I -c 'import sys; print(sys.base_prefix)')"
    PY_CFLAGS="-I$PYPRE/include/python3.14"
    PY_LIBS=(-L"$PYPRE/lib" -lpython3.14 -Wl,-rpath,"$PYPRE/lib")
  fi
  # -fwrapv：QuickJS 自己的 Makefile 就带着，靠整数溢出回绕
  for f in quickjs dtoa libregexp libunicode cutils; do
    # shellcheck disable=SC2086
    "$CC" $CFLAGS_T $PREFIX_MAP -O2 -fPIC -fwrapv -fvisibility=hidden -w -D_GNU_SOURCE -DCONFIG_VERSION="\"$QJS_VERSION\"" \
      -c -o "$O/qjs_$f.o" "$QJS_SRC/$f.c" &
  done
  for f in captae_engine captae_qjs; do
    # shellcheck disable=SC2086
    "$CC" $CFLAGS_T $PREFIX_MAP -O2 -fPIC -fvisibility=hidden -Wall -Wextra -D_GNU_SOURCE -DCAPTAE_QJS_VERSION="\"$QJS_VERSION\"" \
      $PY_CFLAGS -I"$T/prefix/include" -isystem "$QJS_SRC" -I"$ENGINE_C" -c -o "$O/$f.o" "$ENGINE_C/$f.c" &
  done
  wait
  [[ "$(find "$O" -name '*.o' | wc -l)" -eq 7 ]] || { echo "引擎没编完（${t}）" >&2; exit 1; }
  AVLIBS=(-L"$T/prefix/lib" -lavfilter -lavformat -lavcodec -lswresample -lswscale -lavutil -lmp3lame -ldav1d -lz)
  if [[ -n "$SDK_NAME" ]]; then
    FW="$T/CaptaeEngine.framework"
    rm -rf "$FW"
    mkdir -p "$FW/Headers" "$FW/Modules"
    # 只露出 captae_engine_*：FFmpeg、QuickJS 的名字不会和别的库撞
    # shellcheck disable=SC2086
    "$CC" $LDFLAGS_T -dynamiclib -install_name @rpath/CaptaeEngine.framework/CaptaeEngine -Wl,-exported_symbol,'_captae_engine_*' \
      -Wl,-dead_strip -o "$FW/CaptaeEngine" "$O"/*.o "$T/fftools/ffmpeg.o" "$T/fftools/ffprobe.o" "${AVLIBS[@]}" "${PY_LIBS[@]}" \
      -framework Security -framework CoreFoundation
    "$STRIP" -x "$FW/CaptaeEngine"
    cp "$ENGINE_C/captae_engine.h" "$FW/Headers/"
    cp "$ENGINE_C/privacy/engine.xcprivacy" "$FW/PrivacyInfo.xcprivacy"
    printf 'framework module CaptaeEngine {\n  umbrella header "captae_engine.h"\n  export *\n}\n' >"$FW/Modules/module.modulemap"
    plat=iPhoneOS
    [[ "$t" == sim ]] && plat=iPhoneSimulator
    cat >"$FW/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>CaptaeEngine</string>
<key>CFBundleIdentifier</key><string>app.captae.mobile.engine</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundleName</key><string>CaptaeEngine</string>
<key>CFBundlePackageType</key><string>FMWK</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>MinimumOSVersion</key><string>$IOS_MIN</string>
<key>CFBundleSupportedPlatforms</key><array><string>$plat</string></array>
</dict></plist>
EOF
    echo "引擎（${t}）：$(mb "$(size_of "$FW/CaptaeEngine")")  $FW"
  else
    echo '{ global: captae_engine_*; local: *; };' >"$O/exports.map"
    "$CC" -shared -o "$T/libcaptae_engine.so" -Wl,-Bsymbolic -Wl,--version-script="$O/exports.map" -Wl,--gc-sections \
      -Wl,-z,nostart-stop-gc "$O"/*.o "$T/fftools/ffmpeg.o" "$T/fftools/ffprobe.o" "${AVLIBS[@]}" "${PY_LIBS[@]}" -lssl -lcrypto -lm -lpthread -ldl
    "$CC" -O1 -g -Wall -I"$ENGINE_C" -o "$T/enginetest" "$ENGINE_C/tests/enginetest.c" -L"$T" -lcaptae_engine \
      -Wl,-rpath,"$T" -Wl,-rpath,"$PYPRE/lib" -Wl,-rpath-link,"$PYPRE/lib" -lpthread
    echo "$PYPRE" >"$T/python-home"
    echo "引擎（${t}）：$(mb "$(size_of "$T/libcaptae_engine.so")")  $T/libcaptae_engine.so"
  fi
done

if [[ -d "$WORK/build/device/CaptaeEngine.framework" && -d "$WORK/build/sim/CaptaeEngine.framework" && "$(uname -s)" == Darwin ]]; then
  rm -rf "$WORK/CaptaeEngine.xcframework"
  xcodebuild -create-xcframework -framework "$WORK/build/device/CaptaeEngine.framework" \
    -framework "$WORK/build/sim/CaptaeEngine.framework" -output "$WORK/CaptaeEngine.xcframework"
fi
