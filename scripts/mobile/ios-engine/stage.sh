#!/usr/bin/env bash
# 把 yt-dlp（拆开、编译成字节码）、captae_host.py、根证书放进 target/ios-engine/stage/engine/，打包时整个目录进 App。
# yt-dlp 不在 App 里自己更新（审核指南 2.5.2 不许下载代码），换版本就是发新的一版 App。
# 需要一个 3.14 的 Python 来编译字节码（uv python install 3.14，或 CAPTAE_HOST_PYTHON 指定）：字节码要和 App 里的 Python 同一个大版本
source "$(dirname "$0")/env.sh"
PYHOST="${CAPTAE_HOST_PYTHON:-$(uv python find 3.14)}"
[[ "$("$PYHOST" -I -c 'import sys; print("%d.%d" % sys.version_info[:2])')" == 3.14 ]] || { echo "要 Python 3.14：$PYHOST" >&2; exit 2; }
S="$WORK/stage/engine"
rm -rf "$S"
mkdir -p "$S/app" "$S/bin"
"$PYHOST" -I - "$WORK/dl/yt-dlp/yt-dlp" "$WORK/dl/certifi/certifi.whl" "$S/app" <<'PY'
import os, sys, zipfile
ytdlp, certifi, out = sys.argv[1:]
with zipfile.ZipFile(ytdlp) as z:
    for i in z.infolist():
        top = i.filename.split('/')[0]
        # __main__.py 是当命令执行时的入口，这里用不上
        if top in ('yt_dlp', 'yt_dlp_ejs') and not i.is_dir():
            z.extract(i, out)
with zipfile.ZipFile(certifi) as z:
    open(os.path.join(out, 'cacert.pem'), 'wb').write(z.read('certifi/cacert.pem'))
PY
cp "$ENGINE_C/python/captae_host.py" "$S/app/"
# unchecked-hash：打进 App 以后源文件的时间会变，不能按时间判断字节码旧不旧；App 里也写不了新的
"$PYHOST" -I -m compileall -q --invalidation-mode unchecked-hash -s "$S/app" -p engine -j 0 "$S/app"
# 占位的程序：核心库和 yt-dlp 按文件在不在判断有没有这个工具，真正运行时走进程里的引擎
for n in yt-dlp ffmpeg ffprobe qjs; do printf 'Captae: 这个工具在 App 的进程里运行\n' >"$S/bin/$n"; chmod 755 "$S/bin/$n"; done
echo "$YTDLP_VERSION" >"$S/bin/version.txt"

# Python 标准库，真机和模拟器各一份（编译 App 时由 apps/ios/scripts/embed-python.sh 放进去）：
# 去掉用不到的（测试、编辑器、安装工具），预先编成字节码
PYX="$WORK/src/python-ios/Python.xcframework"
if [[ -d "$PYX" ]]; then
  for t in device sim; do
    case "$t" in
      device) slice=ios-arm64 ;;
      sim) slice=ios-arm64_x86_64-simulator ;;
    esac
    L="$WORK/stage/python/$t/lib/python3.14"
    rm -rf "$WORK/stage/python/$t"
    mkdir -p "$L"
    cp -R "$PYX/lib/python3.14/." "$L/"
    cp -R "$PYX/$slice/lib-arm64/python3.14/." "$L/"
    (
      cd "$L"
      rm -rf test idlelib tkinter turtledemo ensurepip pydoc_data venv _pyrepl site-packages config-* turtle.py
      rm -f lib-dynload/_test*.so lib-dynload/_ctypes_test*.so lib-dynload/_xxtestfuzz*.so lib-dynload/xx*.so
      # 看别的进程用的（asyncio 的命令行工具），引用的系统接口 iOS 上用不了
      rm -f lib-dynload/_remote_debugging*.so
      find . -name __pycache__ -type d -prune -exec rm -rf {} +
    )
    # 隐私清单：读文件时间、磁盘空间、开机时间的接口要报上（check-privacy.py 核对）。扩展模块的放在旁边，utils.sh 会收进框架
    for n in _hashlib _ssl mmap; do cp "$ENGINE_C/privacy/module.xcprivacy" "$L/lib-dynload/$n.xcprivacy"; done
    cp "$ENGINE_C/privacy/python.xcprivacy" "$PYX/$slice/Python.framework/PrivacyInfo.xcprivacy"
    "$PYHOST" -I -m compileall -q --invalidation-mode unchecked-hash -s "$L" -p python3.14 -j 0 "$L"
    echo "Python 标准库（${t}）：$(du -sh "$L" | cut -f1)"
  done
fi
echo "准备好了：${S}（$(du -sh "$S" | cut -f1)）"
