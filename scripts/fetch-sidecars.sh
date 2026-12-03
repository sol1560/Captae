#!/usr/bin/env bash
# 准备安装包里附带的外部程序（Tauri externalBin），目前只做 macOS arm64。
#
#   yt-dlp        官方发布的 yt-dlp_macos.zip 2026.10.26（目录版，自带 Python），放在 binaries/yt-dlp/，
#                 打包后在 Contents/Resources/yt-dlp/。不用单文件版：单文件版每次启动都把自己解压成新文件，
#                 macOS 每次都要重新做安全检查，一次启动要 10 秒；目录版只在第一次检查。
#                 核对官方 SHA2-256SUMS，装了 gpg 时再用 yt-dlp 官方公钥验证 SHA2-256SUMS.sig。
#                 装好后 Captae 会自动更新它（数据目录 engines/yt-dlp/），这里的版本是兜底用的
#   deno          官方发布的 deno-aarch64-apple-darwin.zip 2.9.8（MIT），yt-dlp 解 YouTube 的 JS 验证要用。
#                 核对脚本里写死的 SHA256 和官方 .sha256sum 文件。保留 Deno 官方的代码签名，不重签
#   ffmpeg/ffprobe ffmpeg.martin-riedl.de 的 arm64 静态构建（带 libass，字幕烧录要用），校验 sha256
#   aria2c        没有官方 arm64 构建，和 Linux 版（scripts/fetch-sidecars-linux.sh）一样从官方源码包编：aria2 1.37.0，
#                 OpenSSL 3.5（LTS，no-module：legacy 提供者编进 libcrypto，不用另带模块文件）、c-ares、zlib、expat、SQLite
#                 都编成静态库链进去，只动态依赖系统自带的库。源码包都核对写死的校验值，按 MACOS_MIN 编。
#                 以前拷 Homebrew 的 aria2c 和它的动态库：Homebrew 按打包这台电脑的系统版本编（要求 macOS 26、27），
#                 别人的 Mac 上一启动就报 Symbol not found（issue #3，macOS 15.7.8：libcares 要的 _pipe2 是 macOS 27 才有的）
#   captae        本仓库的命令行（插件宿主、MCP 服务器）
#
# 所有文件放到 apps/desktop/src-tauri/binaries/，文件名带 Tauri 要求的目标后缀。
# 用法：scripts/fetch-sidecars.sh        （已下载过的会跳过，加 --force 重新下载）
#   libmpv        素材库的播放器用（apps/desktop/src-tauri/src/player/）。Homebrew 的现成包最低要 macOS 27，所以也从官方源码包编：
#                 mpv 0.42.0 加它用的 FFmpeg 库（只留解码、解封装、VideoToolbox 硬解，不带编码器和网络；和上面那个独立的 ffmpeg 程序是两回事）、
#                 libass（字幕，带 FreeType、FriBidi、HarfBuzz）、dav1d（AV1 软解）、libplacebo（mpv 必需，只要 OpenGL 那部分）。
#                 这些都静态链进一个 libmpv.2.dylib（约 20 MB），它只动态依赖系统自带的库；放在 binaries/libmpv/，打包时进 Contents/Frameworks。
#                 是 GPL 版（mpv -Dgpl=true，FFmpeg 没开 --enable-gpl 也没开 nonfree，整体按 GPL-2.0-or-later），Captae 是 AGPL-3.0-or-later。
#                 第一次编要几分钟。
# aria2、libmpv 的源码包和编译结果缓存在 target/sidecar-cache/（CAPTAE_SIDECAR_CACHE 可改），换版本才重编。
# 需要：Xcode 命令行工具、pkg-config（brew install pkg-config，只在编 aria2、libmpv 时用，不进安装包）、python3（3.9 以上）。
# 编 libmpv 还要 meson、ninja 和 libplacebo 生成代码用的 jinja2、glad2：脚本自己用 python3 -m venv 装进缓存目录，不动系统和 Homebrew 的 Python
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/apps/desktop/src-tauri/binaries"
TRIPLE="aarch64-apple-darwin"
FFMPEG_BASE="https://ffmpeg.martin-riedl.de/download/macos/arm64/1789931890_9.0.2"
YTDLP_VER="2026.10.26"
YTDLP_BASE="https://github.com/yt-dlp/yt-dlp/releases/download/$YTDLP_VER"
DENO_VER="2.9.8"
DENO_BASE="https://github.com/denoland/deno/releases/download/v$DENO_VER"
# GitHub release 页面给的摘要（2026-11-23 核对），和官方 .sha256sum 文件两边都要对上
DENO_SHA256="9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e"
# 安装包能跑的最低系统。官方的 ffmpeg、deno 构建要求 macOS 12.0（vtool -show-build 看的 minos）；1.0 起是 12.3：搜画面链接的 ONNX Runtime 静态库
# 硬引用了 12.3 才有的 libc++ 符号，12.0–12.2 上整个程序起不来（docs/DESIGN.md 6.3，check-bundle.sh 第 5 节对着 libcxx-availability.txt 查）。Info.plist 也写它
# （apps/desktop/src-tauri/tauri.conf.json 的 bundle.macOS.minimumSystemVersion，check-bundle.sh 核对两边一致），build-release.sh 也按它编。
# 自己编的 aria2c 按它编；最后检查所有附带程序和库要求的系统都不高于它（Homebrew 的东西要求打包这台电脑的系统版本，混进来就查得出）
MACOS_MIN="12.3"
# aria2 和它静态链进去的库：和 scripts/fetch-sidecars-linux.sh 用同一组官方源码包（地址、校验值 2026-11-24 核对），换版本两边一起换
ARIA2_VER="1.37.0"
ARIA2_URL="https://github.com/aria2/aria2/releases/download/release-$ARIA2_VER/aria2-$ARIA2_VER.tar.xz"
ARIA2_SHA256="60a420ad7085eb616cb6e2bdf0a7206d68ff3d37fb5a956dc44242eb2f79b66b"
OPENSSL_VER="3.5.9"
OPENSSL_URL="https://github.com/openssl/openssl/releases/download/openssl-$OPENSSL_VER/openssl-$OPENSSL_VER.tar.gz"
OPENSSL_SHA256="603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a"
CARES_VER="1.34.9"
CARES_URL="https://github.com/c-ares/c-ares/releases/download/v$CARES_VER/c-ares-$CARES_VER.tar.gz"
CARES_SHA256="9364b70a12eb59a06830fb488d9357f90100dff0d98b23ea3593a183d43e6f2f"
ZLIB_VER="1.3.2"
ZLIB_URL="https://github.com/madler/zlib/releases/download/v$ZLIB_VER/zlib-$ZLIB_VER.tar.gz"
ZLIB_SHA256="bb329a0a2cd0274d05519d61c667c062e06990d72e125ee2dfa8de64f0119d16"
EXPAT_VER="2.11.0"
EXPAT_URL="https://github.com/libexpat/libexpat/releases/download/R_${EXPAT_VER//./_}/expat-$EXPAT_VER.tar.xz"
EXPAT_SHA256="61e7614b602201c28a189dafee78f5bceaee192bbde46a930752ff09cf5542fa"
SQLITE_VER="3.54.1"
SQLITE_DIR="sqlite-autoconf-3540100"
SQLITE_URL="https://www.sqlite.org/2026/$SQLITE_DIR.tar.gz"
SQLITE_SHA3="b6ced585c750916b1052667239a12c25a7ff34e7f06e1e6e01ecb0427657d9c4"
# libmpv 和静态链进去的库：官方源码包（地址、校验值 2026-12-03 核对；校验值是那天下载下来算的 SHA256）
MPV_VER="0.42.0"
MPV_URL="https://github.com/mpv-player/mpv/archive/refs/tags/v$MPV_VER.tar.gz"
MPV_SHA256="bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd"
LIBAV_VER="9.1"
LIBAV_URL="https://ffmpeg.org/releases/ffmpeg-$LIBAV_VER.tar.xz"
LIBAV_SHA256="1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433"
PLACEBO_VER="7.387.0"
PLACEBO_URL="https://code.videolan.org/videolan/libplacebo/-/archive/v$PLACEBO_VER/libplacebo-v$PLACEBO_VER.tar.gz"
PLACEBO_SHA256="3bf5d72786682c194387c33d563872f6bfe202a9816f9dde6535a31a9b2e0d74"
DAV1D_VER="1.5.5"
DAV1D_URL="https://downloads.videolan.org/pub/videolan/dav1d/$DAV1D_VER/dav1d-$DAV1D_VER.tar.xz"
DAV1D_SHA256="ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e"
LIBASS_VER="0.17.5"
LIBASS_URL="https://github.com/libass/libass/releases/download/$LIBASS_VER/libass-$LIBASS_VER.tar.xz"
LIBASS_SHA256="2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc"
FREETYPE_VER="2.15.0"
FREETYPE_URL="https://download.savannah.gnu.org/releases/freetype/freetype-$FREETYPE_VER.tar.xz"
FREETYPE_SHA256="93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5"
FRIBIDI_VER="1.0.18"
FRIBIDI_URL="https://github.com/fribidi/fribidi/releases/download/v$FRIBIDI_VER/fribidi-$FRIBIDI_VER.tar.xz"
FRIBIDI_SHA256="1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f"
HARFBUZZ_VER="15.2.0"
HARFBUZZ_URL="https://github.com/harfbuzz/harfbuzz/releases/download/$HARFBUZZ_VER/harfbuzz-$HARFBUZZ_VER.tar.xz"
HARFBUZZ_SHA256="e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb"
# 只在编译 libplacebo 时用的两份头文件（它的源码包里没带子模块）：fast_float（字符串转浮点，只有头文件，编进 libplacebo）、
# Vulkan-Headers（关掉了 Vulkan，它的公开头文件照样要引；只用头文件，不链接任何 Vulkan 的库）
FASTFLOAT_VER="9.0.0"
FASTFLOAT_URL="https://github.com/fastfloat/fast_float/archive/refs/tags/v$FASTFLOAT_VER.tar.gz"
FASTFLOAT_SHA256="cfba46a91942ccf9261a442f3e07b7b3e08f59cf50cbcaeff2c442732f2441d7"
VKHEADERS_VER="1.4.363"
VKHEADERS_URL="https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/v$VKHEADERS_VER.tar.gz"
VKHEADERS_SHA256="cbaf687d3c59b9666fe080e7f8396b6b4f4d344a768ee6b337c59852f4526b68"
# 编 libmpv 用的工具（装进缓存目录里的 venv）：版本写死
LIBMPV_TOOLS="meson==1.9.1 ninja==1.13.2 Jinja2==3.1.6 MarkupSafe==3.0.4 glad2==2.0.8"
CACHE="${CAPTAE_SIDECAR_CACHE:-$ROOT/target/sidecar-cache}"
FORCE=0
[[ "${1:-}" == "--force" ]] && FORCE=1

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "目前只支持在 Apple Silicon 的 macOS 上准备附带程序" >&2
  exit 1
fi

mkdir -p "$BIN"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

need() { [[ $FORCE == 1 || ! -x "$BIN/$1-$TRIPLE" ]]; }

# ---------- ffmpeg / ffprobe ----------
for tool in ffmpeg ffprobe; do
  if need "$tool"; then
    echo "下载 $tool …"
    curl -fsSL "$FFMPEG_BASE/$tool.zip" -o "$TMP/$tool.zip"
    want="$(curl -fsSL "$FFMPEG_BASE/$tool.zip.sha256" | awk '{print $1}')"
    got="$(shasum -a 256 "$TMP/$tool.zip" | awk '{print $1}')"
    if [[ "$want" != "$got" ]]; then
      echo "$tool.zip 校验失败（期望 ${want}，实际 ${got}）" >&2
      exit 1
    fi
    unzip -q -o "$TMP/$tool.zip" -d "$TMP/$tool"
    install -m 755 "$TMP/$tool/$tool" "$BIN/$tool-$TRIPLE"
  fi
done

# ---------- yt-dlp（目录版） ----------
rm -f "$BIN/yt-dlp-$TRIPLE"   # 以前放的单文件版
# 版本记在 binaries/yt-dlp.version 里，换了 YTDLP_VER 就重新下（不跑 --version：第一次运行要等安全检查）
if [[ $FORCE == 1 || ! -x "$BIN/yt-dlp/yt-dlp_macos" || "$(cat "$BIN/yt-dlp.version" 2>/dev/null)" != "$YTDLP_VER" ]]; then
  echo "下载 yt-dlp $YTDLP_VER …"
  curl -fsSL "$YTDLP_BASE/yt-dlp_macos.zip" -o "$TMP/yt-dlp.zip"
  curl -fsSL "$YTDLP_BASE/SHA2-256SUMS" -o "$TMP/SHA2-256SUMS"
  curl -fsSL "$YTDLP_BASE/SHA2-256SUMS.sig" -o "$TMP/SHA2-256SUMS.sig"
  if command -v gpg >/dev/null; then
    mkdir -m 700 "$TMP/gnupg"
    gpg --homedir "$TMP/gnupg" --quiet --import "$ROOT/crates/captae-core/assets/yt-dlp-public.key" 2>/dev/null
    if ! gpg --homedir "$TMP/gnupg" --quiet --verify "$TMP/SHA2-256SUMS.sig" "$TMP/SHA2-256SUMS" 2>/dev/null; then
      echo "SHA2-256SUMS 的签名验证没有通过" >&2
      exit 1
    fi
    echo "  SHA2-256SUMS 签名验证通过（yt-dlp 官方公钥）"
  else
    echo "  没有 gpg，跳过签名验证（只核对 SHA256）"
  fi
  want="$(awk '$2=="yt-dlp_macos.zip"{print $1}' "$TMP/SHA2-256SUMS")"
  got="$(shasum -a 256 "$TMP/yt-dlp.zip" | awk '{print $1}')"
  if [[ -z "$want" || "$want" != "$got" ]]; then
    echo "yt-dlp_macos.zip 校验失败（期望 ${want}，实际 ${got}）" >&2
    exit 1
  fi
  rm -rf "$BIN/yt-dlp"
  mkdir -p "$BIN/yt-dlp"
  unzip -q -o "$TMP/yt-dlp.zip" -d "$BIN/yt-dlp"
  echo "$YTDLP_VER" > "$BIN/yt-dlp.version"
fi
# 安装包里也记一份版本（Contents/Resources/yt-dlp/version.txt）：Captae 不运行 yt-dlp 就知道自带的是哪一版，
# 比自动更新装的新时用自带的（tools.rs 的 bundled_ytdlp_version）
echo "$YTDLP_VER" > "$BIN/yt-dlp/version.txt"

# ---------- deno（JS 运行时） ----------
if [[ $FORCE == 1 || ! -x "$BIN/deno-$TRIPLE" || "$(cat "$BIN/deno.version" 2>/dev/null)" != "$DENO_VER" ]]; then
  echo "下载 deno $DENO_VER …"
  curl -fsSL "$DENO_BASE/deno-aarch64-apple-darwin.zip" -o "$TMP/deno.zip"
  official="$(curl -fsSL "$DENO_BASE/deno-aarch64-apple-darwin.zip.sha256sum" | awk '{print $1}')"
  got="$(shasum -a 256 "$TMP/deno.zip" | awk '{print $1}')"
  if [[ "$got" != "$DENO_SHA256" || "$official" != "$DENO_SHA256" ]]; then
    echo "deno 校验失败（脚本里写的 ${DENO_SHA256}，官方 .sha256sum ${official}，实际 ${got}）" >&2
    exit 1
  fi
  unzip -q -o "$TMP/deno.zip" -d "$TMP/deno"
  install -m 755 "$TMP/deno/deno" "$BIN/deno-$TRIPLE"
  echo "$DENO_VER" > "$BIN/deno.version"
fi

# ---------- aria2c（从官方源码包编，依赖库静态链进去） ----------
sha256() { shasum -a 256 "$1" | awk '{print $1}'; }
# 下载到缓存（已有且校验对就不再下载）：fetch <地址> <缓存文件名> <sha256，可空>
fetch() {
  local url="$1" name="$2" want="${3:-}" f="$CACHE/$2"
  if [[ -f "$f" && -n "$want" && "$(sha256 "$f")" == "$want" && $FORCE == 0 ]]; then
    return 0
  fi
  echo "  下载 $name …" >&2
  curl -fsSL --retry 3 -o "$f.part" "$url"
  mv "$f.part" "$f"
  if [[ -n "$want" && "$(sha256 "$f")" != "$want" ]]; then
    echo "$name 校验失败（期望 ${want}，实际 $(sha256 "$f")）" >&2
    rm -f "$f"
    exit 1
  fi
}
build_aria2() {
  local work="$CACHE/aria2-build-$TRIPLE" prefix jobs log got
  prefix="$work/prefix"
  jobs="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"
  for c in clang make perl pkg-config; do
    command -v "$c" >/dev/null || { echo "编 aria2 缺少 $c（Xcode 命令行工具：xcode-select --install；pkg-config：brew install pkg-config）" >&2; exit 1; }
  done
  rm -rf "$work"
  mkdir -p "$work/src" "$prefix/lib/pkgconfig" "$prefix/include"
  echo "  下载源码包 …"
  fetch "$ZLIB_URL" "zlib-$ZLIB_VER.tar.gz" "$ZLIB_SHA256"
  fetch "$EXPAT_URL" "expat-$EXPAT_VER.tar.xz" "$EXPAT_SHA256"
  fetch "$CARES_URL" "c-ares-$CARES_VER.tar.gz" "$CARES_SHA256"
  fetch "$OPENSSL_URL" "openssl-$OPENSSL_VER.tar.gz" "$OPENSSL_SHA256"
  fetch "$ARIA2_URL" "aria2-$ARIA2_VER.tar.xz" "$ARIA2_SHA256"
  fetch "$SQLITE_URL" "sqlite-autoconf-$SQLITE_VER.tar.gz" ""
  got="$(python3 -I -c 'import hashlib, sys; print(hashlib.sha3_256(open(sys.argv[1], "rb").read()).hexdigest())' "$CACHE/sqlite-autoconf-$SQLITE_VER.tar.gz")"
  if [[ "$got" != "$SQLITE_SHA3" ]]; then
    echo "SQLite 源码包校验失败（SHA3-256 期望 ${SQLITE_SHA3}，实际 ${got}）" >&2
    rm -f "$CACHE/sqlite-autoconf-$SQLITE_VER.tar.gz"
    exit 1
  fi
  for f in "zlib-$ZLIB_VER.tar.gz" "expat-$EXPAT_VER.tar.xz" "c-ares-$CARES_VER.tar.gz" "openssl-$OPENSSL_VER.tar.gz" "aria2-$ARIA2_VER.tar.xz" "sqlite-autoconf-$SQLITE_VER.tar.gz"; do
    tar -xf "$CACHE/$f" -C "$work/src"
  done
  log="$work/build.log"
  echo "  编译依赖库和 aria2（日志：${log}）…"
  (
    # 只用系统自带的东西和 $prefix 里刚编的静态库：清掉可能指到 Homebrew 的搜索路径。
    # 也不接 build-release.sh 传进来的 CFLAGS：那里的 -ffile-prefix-map 带着主目录的路径，OpenSSL 会把编译参数原样写进程序
    unset CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH LIBRARY_PATH PKG_CONFIG_PATH CFLAGS CXXFLAGS CPPFLAGS LDFLAGS
    export MACOSX_DEPLOYMENT_TARGET="$MACOS_MIN"
    # 用到比 MACOS_MIN 新的系统函数直接编译失败，不让它变成别人电脑上运行时才缺的符号（issue #3）；
    # 源码路径换掉，程序里不留打包这台电脑的目录（里面有用户名）
    flags="-O2 -mmacosx-version-min=$MACOS_MIN -Werror=unguarded-availability -ffile-prefix-map=$work/src=/aria2-src"
    # 外面接了 ||，这里面 set -e 不起作用：每一步失败都要自己 exit 1
    set -x
    (cd "$work/src/zlib-$ZLIB_VER" && CFLAGS="$flags" ./configure --static --prefix="$prefix" && make -j"$jobs" && make install) || exit 1
    (cd "$work/src/expat-$EXPAT_VER" && ./configure --prefix="$prefix" --disable-shared --enable-static \
      --without-docbook --without-examples --without-tests --without-xmlwf CFLAGS="$flags" CXXFLAGS="$flags" && make -j"$jobs" && make install) || exit 1
    (cd "$work/src/c-ares-$CARES_VER" && ./configure --prefix="$prefix" --disable-shared --enable-static --disable-tests \
      CFLAGS="$flags" && make -j"$jobs" && make install) || exit 1
    # OpenSSL：no-module，legacy 提供者编进 libcrypto；--openssldir=/etc/ssl，默认证书包就是 macOS 自带的 /etc/ssl/cert.pem。
    # 编译参数用它自己的默认值（加上 MACOSX_DEPLOYMENT_TARGET），它会把编译参数写进程序。
    # 安装前缀写一个不存在的目录（引擎、模块目录的默认值由它推出来，也写进程序），先装到 $work/stage 再拷进 $prefix
    (cd "$work/src/openssl-$OPENSSL_VER" && ./Configure darwin64-arm64-cc no-shared no-module no-tests no-docs \
      -mmacosx-version-min="$MACOS_MIN" -Werror=unguarded-availability \
      --prefix=/captae/aria2-deps --libdir=lib --openssldir=/etc/ssl && make -j"$jobs" build_sw && make install_sw DESTDIR="$work/stage") || exit 1
    cp -R "$work/stage/captae/aria2-deps/include/." "$prefix/include/" && cp -R "$work/stage/captae/aria2-deps/lib/." "$prefix/lib/" \
      && sed -i '' "s#^prefix=.*#prefix=$prefix#" "$prefix"/lib/pkgconfig/{openssl,libssl,libcrypto}.pc || exit 1
    # SQLite：只要一个静态库，直接编合并版的 sqlite3.c，pkg-config 文件自己写
    (cd "$work/src/$SQLITE_DIR" && clang $flags -DSQLITE_THREADSAFE=1 -DSQLITE_OMIT_LOAD_EXTENSION -c sqlite3.c -o sqlite3.o \
      && ar rcs "$prefix/lib/libsqlite3.a" sqlite3.o && cp sqlite3.h sqlite3ext.h "$prefix/include/") || exit 1
    printf 'prefix=%s\nlibdir=${prefix}/lib\nincludedir=${prefix}/include\nName: SQLite\nDescription: SQL database engine\nVersion: %s\nLibs: -L${libdir} -lsqlite3\nCflags: -I${includedir}\n' \
      "$prefix" "$SQLITE_VER" >"$prefix/lib/pkgconfig/sqlite3.pc" || exit 1
    # aria2：依赖都从 $prefix 拿（只有静态库），pkg-config 只看 $prefix。libc++ 用系统的；
    # 随机数用系统 Security 框架的 SecRandomCopyBytes（aria2 在 macOS 上的写法），不用 AppleTLS 时 configure 不会自己加这个框架。
    # TLS 用 OpenSSL，不用 AppleTLS（macOS 上 aria2 默认选它：底层的 Secure Transport 已经弃用，不支持 TLS 1.3）；
    # 不带 GnuTLS、libxml2（用 expat）、libssh2（SFTP 用不到）、nettle、gmp、gcrypt（OpenSSL 都有）。和 Linux 版同一套功能
    (cd "$work/src/aria2-$ARIA2_VER" && PKG_CONFIG_PATH="$prefix/lib/pkgconfig" PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG="pkg-config --static" \
      ./configure --prefix=/usr --disable-nls --without-appletls --without-gnutls --with-openssl --without-libxml2 --with-libexpat \
        --with-sqlite3 --with-libcares --with-libz --without-libssh2 --without-libnettle --without-libgmp --without-libgcrypt \
        --without-libuv --disable-websocket \
        CFLAGS="$flags" CXXFLAGS="$flags" CPPFLAGS="-I$prefix/include" LDFLAGS="-L$prefix/lib" LIBS="-framework Security" \
      && make -j"$jobs") || exit 1
    set +x
  ) >"$log" 2>&1 || { echo "编译失败，最后 40 行：" >&2; tail -40 "$log" >&2; exit 1; }
  install -m 755 "$work/src/aria2-$ARIA2_VER/src/aria2c" "$work/aria2c"
  strip "$work/aria2c"
  echo "$ARIA2_ID" >"$work/aria2c.version"
}
# 换了任何一个源码包的版本或 MACOS_MIN 都重编
ARIA2_ID="$ARIA2_VER openssl-$OPENSSL_VER c-ares-$CARES_VER zlib-$ZLIB_VER expat-$EXPAT_VER sqlite-$SQLITE_VER macos-$MACOS_MIN"
if [[ $FORCE == 1 || ! -x "$BIN/aria2c-$TRIPLE" || "$(cat "$BIN/aria2c.version" 2>/dev/null)" != "$ARIA2_ID" ]]; then
  echo "准备 aria2c $ARIA2_VER …"
  mkdir -p "$CACHE"
  if [[ $FORCE == 1 || "$(cat "$CACHE/aria2-build-$TRIPLE/aria2c.version" 2>/dev/null)" != "$ARIA2_ID" ]]; then
    build_aria2
  else
    echo "  用缓存里编好的（$CACHE/aria2-build-$TRIPLE）"
  fi
  install -m 755 "$CACHE/aria2-build-$TRIPLE/aria2c" "$BIN/aria2c-$TRIPLE"
  echo "$ARIA2_ID" >"$BIN/aria2c.version"
fi
# 以前拷 Homebrew 版时带的动态库和 OpenSSL 模块，现在都静态链进 aria2c 了
rm -rf "$BIN/aria2-libs"

# ---------- libmpv（从官方源码包编，FFmpeg 的库、libass、dav1d、libplacebo 静态链进去） ----------
build_libmpv() {
  local work="$CACHE/libmpv-build-$TRIPLE" prefix tools jobs log f n
  prefix="$work/prefix"
  tools="$CACHE/libmpv-tools"
  jobs="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"
  for c in clang make perl pkg-config python3; do
    command -v "$c" >/dev/null || { echo "编 libmpv 缺少 ${c}（Xcode 命令行工具：xcode-select --install；pkg-config：brew install pkg-config）" >&2; exit 1; }
  done
  # meson、ninja、jinja2、glad2 装进缓存目录里自己的 venv（版本写死在 LIBMPV_TOOLS），不动系统和 Homebrew 的 Python
  if [[ "$(cat "$tools/.tools" 2>/dev/null)" != "$LIBMPV_TOOLS" ]]; then
    echo "  准备编译工具（meson、ninja……装进 ${tools}）…"
    rm -rf "$tools"
    python3 -m venv "$tools"
    # shellcheck disable=SC2086
    "$tools/bin/pip" install --quiet --disable-pip-version-check $LIBMPV_TOOLS
    echo "$LIBMPV_TOOLS" >"$tools/.tools"
  fi
  rm -rf "$work"
  mkdir -p "$work/src" "$prefix/lib/pkgconfig" "$prefix/include"
  echo "  下载源码包 …"
  fetch "$FREETYPE_URL" "freetype-$FREETYPE_VER.tar.xz" "$FREETYPE_SHA256"
  fetch "$FRIBIDI_URL" "fribidi-$FRIBIDI_VER.tar.xz" "$FRIBIDI_SHA256"
  fetch "$HARFBUZZ_URL" "harfbuzz-$HARFBUZZ_VER.tar.xz" "$HARFBUZZ_SHA256"
  fetch "$LIBASS_URL" "libass-$LIBASS_VER.tar.xz" "$LIBASS_SHA256"
  fetch "$DAV1D_URL" "dav1d-$DAV1D_VER.tar.xz" "$DAV1D_SHA256"
  fetch "$LIBAV_URL" "ffmpeg-$LIBAV_VER.tar.xz" "$LIBAV_SHA256"
  fetch "$PLACEBO_URL" "libplacebo-$PLACEBO_VER.tar.gz" "$PLACEBO_SHA256"
  fetch "$FASTFLOAT_URL" "fast_float-$FASTFLOAT_VER.tar.gz" "$FASTFLOAT_SHA256"
  fetch "$VKHEADERS_URL" "Vulkan-Headers-$VKHEADERS_VER.tar.gz" "$VKHEADERS_SHA256"
  fetch "$MPV_URL" "mpv-$MPV_VER.tar.gz" "$MPV_SHA256"
  for f in "freetype-$FREETYPE_VER.tar.xz" "fribidi-$FRIBIDI_VER.tar.xz" "harfbuzz-$HARFBUZZ_VER.tar.xz" "libass-$LIBASS_VER.tar.xz" "dav1d-$DAV1D_VER.tar.xz" \
    "ffmpeg-$LIBAV_VER.tar.xz" "libplacebo-$PLACEBO_VER.tar.gz" "fast_float-$FASTFLOAT_VER.tar.gz" "Vulkan-Headers-$VKHEADERS_VER.tar.gz" "mpv-$MPV_VER.tar.gz"; do
    tar -xf "$CACHE/$f" -C "$work/src"
  done
  # libplacebo 的源码包里没有它的子模块：把这两份只有头文件的放到它找的地方
  n="$work/src/libplacebo-v$PLACEBO_VER/3rdparty"
  mkdir -p "$n/fast_float" "$n/Vulkan-Headers"
  cp -R "$work/src/fast_float-$FASTFLOAT_VER/include" "$n/fast_float/"
  cp -R "$work/src/Vulkan-Headers-$VKHEADERS_VER/include" "$work/src/Vulkan-Headers-$VKHEADERS_VER/registry" "$n/Vulkan-Headers/"
  # mpv 那一步的 pkg-config 一律带 --static：刚编的库都只有静态的，它们自己依赖的库（Libs.private）也要带上。
  # 不用 meson 的 prefer_static：那样连系统的 iconv 也去找静态库，找不到
  printf '#!/bin/sh\nexec pkg-config --static "$@"\n' >"$work/pkg-config-static"
  chmod +x "$work/pkg-config-static"
  log="$work/build.log"
  echo "  编译依赖库和 libmpv（日志：${log}）…"
  (
    # 只用系统自带的东西和 $prefix 里刚编的静态库（同 build_aria2）；明确用 Xcode 的编译器（meson 看到 PATH 里有 ccache 会自己套上）
    unset CPATH C_INCLUDE_PATH CPLUS_INCLUDE_PATH OBJC_INCLUDE_PATH LIBRARY_PATH PKG_CONFIG_PATH CFLAGS CXXFLAGS CPPFLAGS LDFLAGS OBJCFLAGS
    export MACOSX_DEPLOYMENT_TARGET="$MACOS_MIN"
    export CC=/usr/bin/clang CXX=/usr/bin/clang++ OBJC=/usr/bin/clang
    export PATH="$tools/bin:$PATH"
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
    # 用到比 MACOS_MIN 新的系统函数直接编译失败（同 aria2）；源码和中间目录的路径换掉，库里不留打包这台电脑的目录（里面有用户名）
    flags="-O2 -mmacosx-version-min=$MACOS_MIN -Werror=unguarded-availability -ffile-prefix-map=$work/src=/libmpv-src -ffile-prefix-map=$prefix=/libmpv-deps"
    mopts=(--prefix="$prefix" --libdir=lib --buildtype=release --default-library=static -Db_ndebug=true)
    # 外面接了 ||，这里面 set -e 不起作用：每一步失败都要自己 exit 1
    set -x
    # FreeType：字幕的字形。不带 png、bzip2、brotli、harfbuzz（libass 自己调 HarfBuzz）。
    # 也不要苹果的分层可变字体（HVF，macOS 15.4 才有的系统库 libhvf）：SDK 里有它的头文件时 FreeType 会自己用上，库里就多出一批弱引用的系统函数；
    # 没有开关可关，直接告诉 configure 没找到那个头文件
    (cd "$work/src/freetype-$FREETYPE_VER" && ./configure --prefix="$prefix" --disable-shared --enable-static \
      --with-zlib=yes --with-bzip2=no --with-png=no --with-harfbuzz=no --with-brotli=no ac_cv_header_hvf_Scaler_h=no CFLAGS="$flags" && make -j"$jobs" && make install) || exit 1
    # FriBidi：从右往左的文字
    (cd "$work/src/fribidi-$FRIBIDI_VER" && CFLAGS="$flags" meson setup build "${mopts[@]}" -Ddocs=false -Dtests=false -Dbin=false \
      && meson compile -C build && meson install -C build) || exit 1
    # HarfBuzz：字形排版（libass 0.17 起必需）
    (cd "$work/src/harfbuzz-$HARFBUZZ_VER" && CFLAGS="$flags" CXXFLAGS="$flags" meson setup build "${mopts[@]}" -Dfreetype=enabled -Dglib=disabled -Dgobject=disabled \
      -Dcairo=disabled -Dicu=disabled -Dgraphite=disabled -Dcoretext=disabled -Dtests=disabled -Ddocs=disabled -Dutilities=disabled -Dbenchmark=disabled -Dintrospection=disabled \
      && meson compile -C build && meson install -C build) || exit 1
    # libass：字幕渲染。找字体用系统的 CoreText，不带 fontconfig
    (cd "$work/src/libass-$LIBASS_VER" && ./configure --prefix="$prefix" --disable-shared --enable-static --disable-fontconfig --disable-libunibreak \
      CFLAGS="$flags" && make -j"$jobs" && make install) || exit 1
    # dav1d：AV1 软解（M3 以前的 Mac 没有 AV1 硬解）
    (cd "$work/src/dav1d-$DAV1D_VER" && CFLAGS="$flags" meson setup build "${mopts[@]}" -Denable_tools=false -Denable_tests=false -Denable_examples=false \
      && meson compile -C build && meson install -C build) || exit 1
    # FFmpeg 的库：只留解码、解封装、VideoToolbox 硬解；不带编码器（除了截一帧用的 PNG）、封装器、网络、设备，没开 --enable-gpl / nonfree。
    # 安装前缀写一个不存在的目录（configure 的参数会原样写进库里），先装到 $work/stage 再拷进 $prefix
    (cd "$work/src/ffmpeg-$LIBAV_VER" && ./configure --prefix=/captae/libmpv-deps --cc=clang --arch=arm64 --target-os=darwin \
      --enable-static --disable-shared --enable-pic --disable-programs --disable-doc --disable-debug --disable-autodetect \
      --disable-avdevice --disable-network --disable-encoders --disable-muxers --disable-devices --disable-filters --disable-bsfs \
      --enable-encoder=png --enable-filter=yadif,bwdif,scale,format,null,anull,aformat,aresample,setpts,asetpts,fps \
      --enable-bsf=h264_mp4toannexb,hevc_mp4toannexb,aac_adtstoasc,extract_extradata,vp9_superframe,vp9_superframe_split,av1_frame_split,av1_frame_merge,mpeg4_unpack_bframes,dca_core,eac3_core,truehd_core,media100_to_mjpegb \
      --enable-videotoolbox --enable-audiotoolbox --enable-zlib --enable-iconv --enable-libdav1d \
      --pkg-config-flags=--static --extra-cflags="-mmacosx-version-min=$MACOS_MIN" --extra-ldflags="-mmacosx-version-min=$MACOS_MIN" \
      && make -j"$jobs" && make install DESTDIR="$work/stage") || exit 1
    cp -R "$work/stage/captae/libmpv-deps/include/." "$prefix/include/" && cp -R "$work/stage/captae/libmpv-deps/lib/." "$prefix/lib/" \
      && sed -i '' "s#^prefix=.*#prefix=$prefix#" "$prefix"/lib/pkgconfig/libav*.pc "$prefix"/lib/pkgconfig/libsw*.pc || exit 1
    # libplacebo：mpv 必需。只要 OpenGL 那部分，不带 Vulkan、着色器编译器、色彩管理
    (cd "$work/src/libplacebo-v$PLACEBO_VER" && CFLAGS="$flags" CXXFLAGS="$flags" meson setup build "${mopts[@]}" -Dvulkan=disabled -Dopengl=enabled -Dd3d11=disabled \
      -Dglslang=disabled -Dshaderc=disabled -Dlcms=disabled -Ddovi=disabled -Dlibdovi=disabled -Ddemos=false -Dunwind=disabled -Dxxhash=disabled \
      && meson compile -C build && meson install -C build) || exit 1
    # mpv：只要 libmpv（不要命令行播放器），画面走渲染接口（OpenGL），硬解 VideoToolbox。
    # 不带 Lua / JS 脚本、Vulkan、各种可选的库，也不要 mpv 自己的 cocoa 部分（它自己开窗口、接媒体键、读剪贴板用的；Captae 只要 libmpv 的渲染接口，
    # 这些用不上，放进别人的应用里还可能去碰 NSApplication）。
    # 对 mpv 的构建脚本 meson.build 有三小段改动（许可证目录的 SOURCE.md 里也写着）：
    # 1、2. VideoToolbox 零拷贝硬解（video/out/hwdec/hwdec_mac_gl.c）上游要求开着 gl-cocoa（也就是 cocoa），这个文件本身只用系统的 OpenGL / IOSurface，
    #       和 cocoa 那部分无关，改成「有 OpenGL 框架就编」，并把 OpenGL 框架加进依赖。
    #       不这么改的话：开 cocoa 关 Swift，mpv 0.42 有几处没加条件的调用，链接出来缺符号；开 Swift 关 Vulkan，video/out/mac/view.swift 要 Vulkan 才有的 MetalLayer，编不过。
    # 3.    CoreAudio 输出要的两个字符串小函数在 osdep/utils-mac.c 里，上游只在开着 cocoa 时编它，改成开着 coreaudio 就编。
    # 改没改上逐条核对，上游改了写法就停下来（换 mpv 版本时要重看）
    (cd "$work/src/mpv-$MPV_VER" \
      && perl -0pi -e "s/features\\['gl-cocoa'\\] or features\\['ios-gl'\\],(\\s*error_message: 'gl-cocoa nor ios-gl)/GL.found() or features['ios-gl'],\$1/" meson.build \
      && perl -0pi -e "s/(if features\\['videotoolbox-gl'\\]\\n)(\\s*)(sources \\+= files\\('video\\/out\\/hwdec\\/hwdec_mac_gl.c'\\))/\$1\$2dependencies += GL\\n\$2\$3/" meson.build \
      && perl -0pi -e "s/(if features\\['coreaudio'\\]\\n)(\\s*)(dependencies \\+= coreaudio\\n)/\$1\$2\$3\$2sources += files('osdep\\/utils-mac.c')\\n/" meson.build \
      && grep -q "GL.found() or features\\['ios-gl'\\]" meson.build && grep -B1 "hwdec_mac_gl.c" meson.build | grep -q "dependencies += GL" \
      && grep -A2 "if features\\['coreaudio'\\]" meson.build | grep -q "utils-mac.c") || exit 1
    # 安装前缀同样写不存在的目录。缺符号直接算链接失败（mpv 的构建默认带 -undefined dynamic_lookup，缺了也能链出来，一加载才报）
    (cd "$work/src/mpv-$MPV_VER" && PKG_CONFIG="$work/pkg-config-static" CFLAGS="$flags" OBJCFLAGS="$flags" LDFLAGS="-framework IOSurface -Wl,-undefined,error" \
      meson setup build --prefix=/captae/libmpv --libdir=lib --buildtype=release --default-library=shared -Db_ndebug=true \
      -Dgpl=true -Dcplayer=false -Dlibmpv=true -Dbuild-date=false -Dtests=false \
      -Dcocoa=disabled -Dgl=enabled -Dgl-cocoa=auto -Dplain-gl=enabled -Dvideotoolbox-gl=enabled -Dvideotoolbox-pl=disabled \
      -Dswift-build=disabled -Dmacos-cocoa-cb=disabled -Dmacos-media-player=disabled -Dmacos-touchbar=disabled \
      -Dcoreaudio=enabled -Daudiounit=disabled -Davfoundation=disabled -Diconv=enabled -Dzlib=enabled \
      -Dlua=disabled -Djavascript=disabled -Djpeg=disabled -Dlcms2=disabled -Dlibarchive=disabled -Dlibavdevice=disabled -Dlibbluray=disabled -Dlibcurl=disabled \
      -Drubberband=disabled -Dsubrandr=disabled -Duchardet=disabled -Dvapoursynth=disabled -Dzimg=disabled -Dcdda=disabled -Ddvdnav=disabled -Ddvbin=disabled -Dcplugins=disabled \
      -Dvulkan=disabled -Dshaderc=disabled -Dspirv-cross=disabled -Dcaca=disabled -Dsixel=disabled -Djack=disabled -Dopenal=disabled -Dpulse=disabled -Dsdl2-audio=disabled -Dsdl2-video=disabled \
      -Dmanpage-build=disabled -Dhtml-build=disabled -Dpdf-build=disabled \
      && meson compile -C build && meson install -C build --destdir "$work/stage-mpv") || exit 1
    set +x
  ) >"$log" 2>&1 || { echo "编译失败，最后 40 行：" >&2; tail -40 "$log" >&2; exit 1; }
  install -m 644 "$work/stage-mpv/captae/libmpv/lib/libmpv.2.dylib" "$work/libmpv.2.dylib"
  # 库自己的名字改成相对的（@rpath），去掉本地符号
  install_name_tool -id "@rpath/libmpv.2.dylib" "$work/libmpv.2.dylib"
  strip -x "$work/libmpv.2.dylib"
  codesign --force --sign - "$work/libmpv.2.dylib"
  echo "$LIBMPV_ID" >"$work/libmpv.version"
}
# 换了任何一个源码包的版本或 MACOS_MIN 都重编
LIBMPV_ID="mpv-$MPV_VER ffmpeg-$LIBAV_VER libplacebo-$PLACEBO_VER dav1d-$DAV1D_VER libass-$LIBASS_VER freetype-$FREETYPE_VER fribidi-$FRIBIDI_VER harfbuzz-$HARFBUZZ_VER fast_float-$FASTFLOAT_VER vulkan-headers-$VKHEADERS_VER macos-$MACOS_MIN"
if [[ $FORCE == 1 || ! -f "$BIN/libmpv/libmpv.2.dylib" || "$(cat "$BIN/libmpv.version" 2>/dev/null)" != "$LIBMPV_ID" ]]; then
  echo "准备 libmpv $MPV_VER …"
  mkdir -p "$CACHE" "$BIN/libmpv"
  if [[ $FORCE == 1 || "$(cat "$CACHE/libmpv-build-$TRIPLE/libmpv.version" 2>/dev/null)" != "$LIBMPV_ID" ]]; then
    build_libmpv
  else
    echo "  用缓存里编好的（${CACHE}/libmpv-build-${TRIPLE}）"
  fi
  install -m 644 "$CACHE/libmpv-build-$TRIPLE/libmpv.2.dylib" "$BIN/libmpv/libmpv.2.dylib"
  echo "$LIBMPV_ID" >"$BIN/libmpv.version"
fi

# ---------- captae 命令行 ----------
echo "编译 captae 命令行 …"
(cd "$ROOT" && cargo build --release -p captae-cli --quiet)
install -m 755 "$ROOT/target/release/captae" "$BIN/captae-$TRIPLE"

# ---------- 检查：在干净的 PATH 下、看不到 Homebrew 时都能跑 ----------
# 挡住 /opt/homebrew 和 /usr/local，模拟没装 Homebrew 的 Mac：附带程序不能悄悄用到打包这台电脑上 Homebrew 的东西
# （2026-11-24 查出来：aria2c 带的 libcrypto 把 OpenSSL 模块目录写死在 Homebrew 里，没装 Homebrew 的 Mac 上一启动就退出，原来这一步测不出来）
nobrew=()
if [[ -x /usr/bin/sandbox-exec ]]; then
  nobrew=(/usr/bin/sandbox-exec -p '(version 1)(allow default)(deny file-read* (subpath "/opt/homebrew") (subpath "/usr/local"))')
fi
echo "检查 …"
for tool in yt-dlp deno ffmpeg ffprobe aria2c captae; do
  f="$BIN/$tool-$TRIPLE"
  [[ $tool == yt-dlp ]] && f="$BIN/yt-dlp/yt-dlp_macos"
  # yt-dlp、deno 带着官方的签名，不动；其他的没有签名，加本地签名（Apple Silicon 上没签名的程序运行不了）
  if [[ $tool != yt-dlp && $tool != deno ]]; then
    codesign --force -s - "$f" 2>/dev/null || true
  elif ! codesign -v "$f" 2>/dev/null; then
    echo "  $tool 的代码签名无效" >&2
    exit 1
  fi
  case $tool in
    ffmpeg|ffprobe) arg=-version ;;
    captae) arg=--help ;;
    *) arg=--version ;;
  esac
  if ! out="$(${nobrew[@]+"${nobrew[@]}"} env -i PATH=/usr/bin:/bin HOME="$HOME" "$f" $arg 2>&1 | head -1)"; then
    echo "  $tool 运行失败：$out" >&2
    exit 1
  fi
  printf '  %-8s %s\n' "$tool" "$out"
done
filters="$("$BIN/ffmpeg-$TRIPLE" -hide_banner -filters 2>/dev/null)"
grep -q " subtitles " <<<"$filters" || { echo "  ffmpeg 不支持字幕烧录（缺 libass）" >&2; exit 1; }

# aria2c 是这里编的：TLS 是静态链进去的 OpenSSL；只动态依赖系统自带的库；
# 没有弱引用的系统函数（用到比 MACOS_MIN 新的系统函数时，链接器把它当成弱引用，老系统上一调用就崩）；程序里没有本机主目录的路径
a="$BIN/aria2c-$TRIPLE"
av="$("$a" --version 2>&1)"
# aria2 按 OpenSSL 1.x 的老格式解析版本号，3.5.9 显示成「OpenSSL/3.5.0i」，所以只比主次版本
grep -q "OpenSSL/${OPENSSL_VER%.*}\." <<<"$av" || { echo "  aria2c 的 TLS 库不对：$(grep -i -E 'ssl|tls' <<<"$av" | head -2 | tr '\n' ' ')" >&2; exit 1; }
bad="$(otool -L "$a" | tail -n +2 | awk '{print $1}' | grep -v -E '^(/usr/lib/|/System/Library/)' || true)"
[[ -z "$bad" ]] || { echo "  aria2c 动态依赖了系统以外的库：$(tr '\n' ' ' <<<"$bad")" >&2; exit 1; }
weak="$(nm -m "$a" | awk '$1 == "(undefined)" && $2 == "weak" {print $4}' | tr '\n' ' ')"
[[ -z "$weak" ]] || { echo "  aria2c 里有弱引用的系统函数（比 macOS $MACOS_MIN 新？）：$weak" >&2; exit 1; }
n="$(strings -a "$a" | grep -E '/Users/[^/[:space:]]+/' | grep -c -v '/Users/Shared/' || true)"
[[ "${n:-0}" == 0 ]] || { echo "  aria2c 里有 $n 处本机主目录的路径（里面有用户名）" >&2; exit 1; }
echo "  aria2c 只动态依赖系统的库：$(otool -L "$a" | tail -n +2 | awk '{print $1}' | xargs -n1 basename | tr '\n' ' ')"

# libmpv 也是这里编的：只动态依赖系统自带的库（FFmpeg 的库、libass 这些都在它里面），没有弱引用的系统函数，没有本机主目录的路径；
# 在看不到 Homebrew 的环境里真的加载一次、建一个 mpv 实例（scripts/mpvload.c；缺一个符号、少一个库都加载不了）
m="$BIN/libmpv/libmpv.2.dylib"
bad="$(otool -L "$m" | tail -n +2 | awk '{print $1}' | grep -v -E '^(/usr/lib/|/System/Library/|@rpath/libmpv\.2\.dylib$)' || true)"
[[ -z "$bad" ]] || { echo "  libmpv 动态依赖了系统以外的库：$(tr '\n' ' ' <<<"$bad")" >&2; exit 1; }
# 弱引用的系统函数：__availability_version_check 是编译器给「先问系统版本再调用」（__builtin_available）配的，本身不算；别的都不该有
weak="$(nm -m "$m" 2>/dev/null | grep 'weak external .* (from ' | grep -v -c ' ___availability_version_check ' || true)"
[[ "${weak:-0}" == 0 ]] || { echo "  libmpv 里有 $weak 个弱引用的系统函数（比 macOS $MACOS_MIN 新？）：$(nm -m "$m" | grep 'weak external .* (from ' | awk '{print $(NF-2)}' | head -5 | tr '\n' ' ')" >&2; exit 1; }
n="$(LC_ALL=C grep -a -c -F "$HOME" "$m" || true)"
[[ "${n:-0}" == 0 ]] || { echo "  libmpv 里有 $n 处本机主目录的路径（里面有用户名）" >&2; exit 1; }
clang -O1 -mmacosx-version-min="$MACOS_MIN" -o "$TMP/mpvload" "$ROOT/scripts/mpvload.c"
codesign --force -s - "$TMP/mpvload" 2>/dev/null || true
if ! out="$(${nobrew[@]+"${nobrew[@]}"} env -i PATH=/usr/bin:/bin HOME="$HOME" "$TMP/mpvload" "$m" 2>&1 | head -1)"; then
  echo "  libmpv 加载不了：$out" >&2
  exit 1
fi
printf '  %-8s %s\n' "libmpv" "$out"
echo "  libmpv 只动态依赖系统的库和框架（$(otool -L "$m" | tail -n +3 | wc -l | tr -d ' ') 个），$(awk -v b="$(stat -f %z "$m")" 'BEGIN { printf "%.1f", b / 1000000 }') MB"

# 所有程序和库要求的系统都不能高于 MACOS_MIN（看 arm64 那份；老的 LC_VERSION_MIN_MACOSX 也认）
# 不接 head：pipefail 下 awk 被 head 提前关掉管道会算失败，set -e 时整个脚本悄悄退出
minos_of() { vtool -arch arm64 -show-build "$1" 2>/dev/null | awk '$1 == "cmd" {c = $2} m == "" && ((c == "LC_BUILD_VERSION" && $1 == "minos") || (c == "LC_VERSION_MIN_MACOSX" && $1 == "version")) {m = $2} END {print m}' || true; }
newer() { awk -v a="$1" -v b="$2" 'BEGIN { split(a, x, "."); split(b, y, "."); for (i = 1; i <= 3; i++) { if (x[i] + 0 != y[i] + 0) exit !(x[i] + 0 > y[i] + 0) } exit 1 }'; }
too_new=""
nmach=0
while IFS= read -r -d '' f; do
  [[ "$(file -b "$f")" == *Mach-O* ]] || continue
  nmach=$((nmach + 1))
  m="$(minos_of "$f")"
  if [[ -z "$m" ]] || newer "$m" "$MACOS_MIN"; then too_new="$too_new ${f#"$BIN"/}（${m:-看不出}）"; fi
done < <(find "$BIN" -path "$BIN/linux" -prune -o -path "$BIN/windows" -prune -o -type f -print0)
[[ -z "$too_new" ]] || { echo "  这些要求的系统比 macOS $MACOS_MIN 新，老一点的 Mac 上运行不了：$too_new" >&2; exit 1; }
echo "  $nmach 个程序和库要求的系统都不高于 macOS $MACOS_MIN"
echo "完成：$BIN"
