#!/usr/bin/env bash
# 下载并校验 iOS 下载引擎要用的包，放进 target/ios-engine/dl/<名字>/。校验值都写死（env.sh 和 ../android-engine/env.sh）；
# yt-dlp、FFmpeg、dav1d 的签名在 Android 那份 fetch.sh 里验过，这里核对的是同一批 SHA256。
source "$(dirname "$0")/env.sh"
DL="$WORK/dl"
echo "yt-dlp $YTDLP_VERSION"
fetch "$YTDLP_URL_BASE/yt-dlp" "$DL/yt-dlp/yt-dlp" "$YTDLP_SHA256"
echo "QuickJS $QJS_VERSION"
fetch "$QJS_URL" "$DL/quickjs/quickjs-$QJS_VERSION.tar.xz" "$QJS_SHA256"
echo "FFmpeg $FFMPEG_VERSION"
fetch "$FFMPEG_URL" "$DL/ffmpeg/ffmpeg-$FFMPEG_VERSION.tar.xz" "$FFMPEG_SHA256"
echo "LAME $LAME_VERSION"
fetch "$LAME_URL" "$DL/lame/lame-$LAME_VERSION.tar.gz" "$LAME_SHA256"
echo "dav1d $DAV1D_VERSION"
fetch "$DAV1D_URL" "$DL/dav1d/dav1d-$DAV1D_VERSION.tar.xz" "$DAV1D_SHA256"
echo "certifi $CERTIFI_VERSION"
fetch "$CERTIFI_URL" "$DL/certifi/certifi.whl" "$CERTIFI_SHA256"
if [[ "$(uname -s)" == Darwin ]]; then
  echo "Python ${PYIOS_VERSION}（iOS，${PYIOS_BUILD}）"
  fetch "$PYIOS_URL" "$DL/python-ios/python-ios.tar.gz" "$PYIOS_SHA256"
fi

mkdir -p "$WORK/src"
[[ -d "$WORK/src/quickjs-$QJS_VERSION" ]] || tar -xJf "$DL/quickjs/quickjs-$QJS_VERSION.tar.xz" -C "$WORK/src"
[[ -d "$WORK/src/ffmpeg-$FFMPEG_VERSION" ]] || tar -xJf "$DL/ffmpeg/ffmpeg-$FFMPEG_VERSION.tar.xz" -C "$WORK/src"
[[ -d "$WORK/src/lame-$LAME_VERSION" ]] || tar -xzf "$DL/lame/lame-$LAME_VERSION.tar.gz" -C "$WORK/src"
[[ -d "$WORK/src/dav1d-$DAV1D_VERSION" ]] || tar -xJf "$DL/dav1d/dav1d-$DAV1D_VERSION.tar.xz" -C "$WORK/src"
if [[ "$(uname -s)" == Darwin && ! -d "$WORK/src/python-ios/Python.xcframework" ]]; then
  mkdir -p "$WORK/src/python-ios"
  tar -xzf "$DL/python-ios/python-ios.tar.gz" -C "$WORK/src/python-ios"
fi
echo "下载和校验都完成：$DL"
