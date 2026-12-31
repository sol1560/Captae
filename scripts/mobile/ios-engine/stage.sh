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
echo "$YTDLP_VERSION" >"$S/bin/yt-dlp.version"
echo "准备好了：${S}（$(du -sh "$S" | cut -f1)）"
