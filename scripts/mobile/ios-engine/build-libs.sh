#!/usr/bin/env bash
# 编 LAME、dav1d、FFmpeg（静态库），再把 FFmpeg 的 ffmpeg、ffprobe 两个命令行编成能在进程里反复调用的目标文件。
# 组件的取舍跟 Android 一样（../android-engine/build-ffmpeg.sh），不同的只有：https 用系统的 SecureTransport；
# 不开 GPL、nonfree，所以整体是 LGPL 2.1+。
#
# 产物：target/ios-engine/build/<目标>/prefix/{include,lib/*.a}、…/fftools/{ffmpeg,ffprobe}.o
# 编过、配置没变的跳过；--force 重编
source "$(dirname "$0")/env.sh"
FORCE="${1:-}"
FF_SRC="$WORK/src/ffmpeg-$FFMPEG_VERSION"

command -v ninja >/dev/null || { echo "缺少 ninja" >&2; exit 2; }
MESON="$(command -v meson || true)"
if [[ -z "$MESON" ]]; then
  MESON="$WORK/venv-tools/bin/meson"
  if [[ ! -x "$MESON" ]]; then
    python3 -m venv "$WORK/venv-tools"
    "$WORK/venv-tools/bin/pip" install -q "meson==$MESON_VERSION"
  fi
fi

join() { local IFS=,; echo "$*"; }
# 从 Android 的脚本里取组件清单，两边不各写一份
eval "$(sed -n '/^PROTOCOLS=(/,/^$/p' "$ROOT/scripts/mobile/android-engine/build-ffmpeg.sh")"

build_codecs() {
  local P="$T/prefix" stamp="lame-$LAME_VERSION dav1d-$DAV1D_VERSION $CFLAGS_T"
  if [[ "$FORCE" != --force && "$(cat "$T/codecs.stamp" 2>/dev/null)" == "$stamp" ]]; then
    return
  fi
  echo "编 LAME、dav1d（$1）"
  rm -rf "$T/lame" "$T/dav1d"
  mkdir -p "$T/lame"
  (
    cd "$T/lame"
    # 交叉编译时它的 configure 查不出有标准头文件，会把 memcpy 换成 bcopy，新的 clang 不认：直接告诉它有
    ac_cv_header_stdc=yes ac_cv_func_memcpy=yes CC="$CC" AR="$AR" RANLIB="$RANLIB" CFLAGS="-O2 -fPIC $CFLAGS_T $PREFIX_MAP" LDFLAGS="$LDFLAGS_T" \
      "$WORK/src/lame-$LAME_VERSION/configure" --host="$CONFIG_HOST" --prefix="$P" --enable-static --disable-shared \
      --disable-frontend --disable-decoder --disable-gtktest >configure.log 2>&1 || { tail -30 configure.log; exit 1; }
    make -j"$JOBS" >make.log 2>&1 || { tail -40 make.log; exit 1; }
    make install >install.log 2>&1
  )
  local cross=() q=""
  if [[ -n "$SDK_NAME" ]]; then
    local f
    for f in $CFLAGS_T $PREFIX_MAP; do q="$q'$f', "; done
    cat >"$T/cross.ini" <<EOF
[binaries]
c = '$CC'
ar = '$AR'
strip = '$STRIP'
[built-in options]
c_args = [$q]
c_link_args = [$q]
[host_machine]
system = 'darwin'
cpu_family = 'aarch64'
cpu = 'arm64'
endian = 'little'
EOF
    cross=(--cross-file "$T/cross.ini")
  fi
  "$MESON" setup "$T/dav1d" "$WORK/src/dav1d-$DAV1D_VERSION" ${cross[@]+"${cross[@]}"} --prefix "$P" --libdir lib \
    --buildtype release -Ddefault_library=static -Db_staticpic=true -Denable_tools=false -Denable_tests=false \
    -Denable_examples=false -Dbitdepths=8,16 >"$T/dav1d-setup.log" 2>&1 || { tail -30 "$T/dav1d-setup.log"; exit 1; }
  ninja -C "$T/dav1d" -j "$JOBS" install >"$T/dav1d-build.log" 2>&1 || { tail -40 "$T/dav1d-build.log"; exit 1; }
  echo "$stamp" >"$T/codecs.stamp"
}

build_ffmpeg() {
  local P="$T/prefix" B="$T/ffmpeg" arch=() tls
  if [[ -n "$SDK_NAME" ]]; then
    arch=(--enable-cross-compile --target-os=darwin --arch=arm64 --sysroot="$SYSROOT")
    tls=--enable-securetransport
  else
    tls=--enable-openssl
  fi
  local conf=(
    --prefix="$P" --cc="$CC" --ar="$AR" --nm="$NM" --ranlib="$RANLIB" --strip="$STRIP" --pkg-config=pkg-config --pkg-config-flags=--static
    ${arch[@]+"${arch[@]}"}
    --enable-static --disable-shared --enable-pic --disable-programs --enable-ffmpeg --enable-ffprobe
    --disable-autodetect --enable-zlib "$tls" --enable-libmp3lame --enable-libdav1d
    --disable-doc --disable-avdevice --disable-debug --disable-everything
    --enable-protocol="$(join "${PROTOCOLS[@]}")" --enable-demuxer="$(join "${DEMUXERS[@]}")"
    --enable-muxer="$(join "${MUXERS[@]}")" --enable-decoder="$(join "${DECODERS[@]}")"
    --enable-encoder="$(join "${ENCODERS[@]}")" --enable-parser="$(join "${PARSERS[@]}")"
    --enable-filter="$(join "${FILTERS[@]}")" --enable-bsfs --optflags=-O2
  )
  local stamp
  stamp="$(printf '%s\n' "$FFMPEG_VERSION" "$(cat "$T/codecs.stamp")" "${conf[@]}" | shasum -a 256 | cut -c1-16)"
  if [[ "$FORCE" == --force || "$(cat "$T/ffmpeg.stamp" 2>/dev/null)" != "$stamp" ]]; then
    echo "编 FFmpeg ${FFMPEG_VERSION}（$1）"
    rm -rf "$B"
    mkdir -p "$B"
    (
      cd "$B"
      PKG_CONFIG_PATH="$P/lib/pkgconfig" "$FF_SRC/configure" "${conf[@]}" \
        --extra-cflags="$CFLAGS_T $PREFIX_MAP -I$P/include" --extra-ldflags="$LDFLAGS_T -L$P/lib" >configure.log 2>&1 \
        || { tail -30 configure.log; tail -30 ffbuild/config.log; exit 1; }
      grep -q "License: LGPL version 2.1 or later" configure.log || { echo "configure 报的许可证不对：" >&2; grep License configure.log >&2; exit 5; }
      # ffmpeg -version 会打印 configure 的参数：把里面这台电脑的路径换掉
      LC_ALL=C sed -e "s#$WORK#/build#g" -e "s#$ROOT#/captae#g" -e "s#$HOME#~#g" config.h >config.h.new
      mv config.h.new config.h
      make -j"$JOBS" >make.log 2>&1 || { tail -40 make.log; exit 1; }
      make install-libs install-headers >install.log 2>&1
    )
    echo "$stamp" >"$T/ffmpeg.stamp"
    rm -rf "$T/fftools"
  fi
}

# 每个命令行编一遍 fftools：带上 captae_fftools.h，再合成一个目标文件，只露出 captae_* 那几个入口。
# 两个命令行里有很多同名的函数和变量，合并时都变成各自私有的
build_fftools() {
  local B="$T/ffmpeg" O="$T/fftools" prog tag probe f o objs list cc stdbit=""
  mkdir -p "$O"
  # 这个 SDK 没有 C23 的 stdbit.h 时用 FFmpeg 自带的那份（configure 查出来的，记在 config.mak）
  if grep -q 'compat/stdbit' "$B/ffbuild/config.mak"; then stdbit="-I$FF_SRC/compat/stdbit"; fi
  for prog in ffmpeg ffprobe; do
    if [[ $prog == ffmpeg ]]; then tag=ffm; probe=0; else tag=ffp; probe=1; fi
    rm -rf "${O:?}/$prog"
    mkdir -p "$O/$prog"
    # 要哪些源文件问 FFmpeg 自己的 Makefile（链接时用到的 fftools 目标文件）
    list="$(cd "$B" && printf 'include Makefile\ncaptae-objs:\n\t@echo $(OBJS-%s)\n' "$prog" | make -s -f - captae-objs 2>/dev/null | tr ' ' '\n' | grep '^fftools/' | sort -u)"
    [[ -n "$list" ]] || { echo "没问到 $prog 要编哪些文件" >&2; exit 1; }
    cc="$CC $CFLAGS_T $PREFIX_MAP -O2 -fPIC -fvisibility=hidden -fno-common -std=c17 -D_ISOC11_SOURCE -D_FILE_OFFSET_BITS=64 -D_LARGEFILE_SOURCE \
      -D_POSIX_C_SOURCE=200809L -D_XOPEN_SOURCE=700 -D_GNU_SOURCE -D_DARWIN_C_SOURCE -DCAPTAE_PROG=$tag -DCAPTAE_IS_FFPROBE=$probe \
      $stdbit -I$B -I$B/fftools -I$FF_SRC -I$FF_SRC/fftools -I$ENGINE_C -I$T/prefix/include \
      -include $ENGINE_C/captae_fftools.h -Wno-everything"
    objs=()
    for f in $list; do
      f="${f%.o}"
      o="$O/$prog/$(echo "$f" | tr '/' '_').o"
      objs+=("$o")
      if [[ "$f" == "fftools/$prog" ]]; then
        $cc -c -o "$o" "$ENGINE_C/captae_$prog.c" &
      elif [[ -f "$FF_SRC/$f.c" ]]; then
        $cc -c -o "$o" "$FF_SRC/$f.c" &
      elif [[ -f "$B/$f.c" ]]; then
        $cc -c -o "$o" "$B/$f.c" &
      else
        # resources/*.html、*.css：Makefile 编译时才转成 C，已经编好的目标文件里只有常量，直接用
        cp "$B/$f.o" "$o"
      fi
    done
    wait
    for o in "${objs[@]}"; do [[ -f "$o" ]] || { echo "没编出来：$o" >&2; exit 1; }; done
    if [[ -n "$SDK_NAME" ]]; then
      # -r 合并时，隐藏的符号默认变成文件私有；留下的是 captae_* 入口
      $CC $CFLAGS_T -nostdlib -Wl,-r -o "$O/$prog.o" "${objs[@]}"
    else
      ld -r -o "$O/$prog.o" "${objs[@]}"
      objcopy --keep-global-symbol=captae_${prog}_main --keep-global-symbol=captae_ffmpeg_stop --keep-global-symbol=captae_ffmpeg_prepare "$O/$prog.o"
    fi
  done
}

for t in "${TARGETS[@]}"; do
  use_target "$t"
  build_codecs "$t"
  build_ffmpeg "$t"
  build_fftools "$t"
  echo "FFmpeg ${t}：$T/prefix、$T/fftools"
done
