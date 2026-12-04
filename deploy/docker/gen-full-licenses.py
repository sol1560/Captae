#!/usr/bin/env python3
"""生成 licenses/server-full-python.md：服务器镜像 full 变体里语音转文字的 Python 环境带了哪些包、各是什么许可证、wheel 里随带了哪些动态库。

在构建好的 full 镜像里问虚拟环境自己（importlib.metadata），不联网。两个架构各问一遍，合成一张表。
用法（在仓库根目录；先 deploy/docker/build.sh 构建出两个架构的 full 镜像）：
    python3 deploy/docker/gen-full-licenses.py captae-server:<版本>-full-amd64 captae-server:<版本>-full-arm64
改了 deploy/docker/requirements-full.txt 以后重新跑，结果提交进仓库。
"""
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
# 在镜像里执行的那一段：每个包的名字、版本、许可证、主页、带没带许可证文件、随带的动态库
PROBE = r'''
import json, os, re, sys
from importlib import metadata
out = []
for d in sorted(metadata.distributions(), key=lambda d: d.metadata["Name"].lower()):
    m = d.metadata
    lic = m.get("License-Expression") or ""
    if not lic:
        cl = [c.split(" :: ")[-1] for c in m.get_all("Classifier") or [] if c.startswith("License ::")]
        lic = "; ".join(cl) or (m.get("License") or "").strip().split("\n")[0][:80]
    urls = dict(u.split(", ", 1) for u in (m.get_all("Project-URL") or []) if ", " in u)
    home = m.get("Home-page") or next((urls[k] for k in ("Homepage", "homepage", "Source", "Repository", "Source Code") if k in urls), "") or next(iter(urls.values()), "")
    files = [str(f) for f in (d.files or [])]
    licfiles = [f for f in files if re.search(r"(?i)(licen[cs]e|copying|notice)", os.path.basename(f)) and not f.endswith((".py", ".pyc"))]
    libs = sorted({os.path.basename(f) for f in files if ".libs/" in f and ".so" in f})
    out.append({"name": m["Name"], "version": d.version, "license": lic, "home": home, "licfiles": len(licfiles), "libs": libs})
json.dump({"python": sys.version.split()[0], "packages": out}, sys.stdout)
'''
# wheel 给随带的库名字里加的那串校验值去掉：libx264-1a2b3c4d.so.165 → libx264.so.165
PLAIN = re.compile(r"(-[0-9a-f]{8})+(?=\.so)")
NORMAL = {
    "MIT License": "MIT", "Apache Software License": "Apache-2.0", "3-Clause BSD License": "BSD-3-Clause",
    "BSD License": "BSD-3-Clause", "Python Software Foundation License": "PSF-2.0",
}


def probe(image):
    p = subprocess.run(["docker", "run", "--rm", "--entrypoint", "/opt/captae/venv/bin/python3", image, "-c", PROBE], capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(f"在 {image} 里问不到：{p.stderr.strip()[-400:]}")
    return json.loads(p.stdout)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    amd, arm = probe(sys.argv[1]), probe(sys.argv[2])
    by = {}
    for arch, got in (("amd64", amd), ("arm64", arm)):
        for p in got["packages"]:
            e = by.setdefault(p["name"], {**p, "arch": [], "libs": {}})
            e["arch"].append(arch)
            if e["version"] != p["version"]:
                sys.exit(f"{p['name']} 两个架构的版本不一样：{e['version']} / {p['version']}")
            for lib in p["libs"]:
                e["libs"].setdefault(PLAIN.sub("", lib), []).append(arch)
    lines = [
        "# 服务器镜像 full 变体：语音转文字的 Python 环境",
        "",
        "由 `deploy/docker/gen-full-licenses.py` 生成（不要手改；做法在那个脚本的开头）。",
        f"只在服务器镜像的 `full` 变体里：`/opt/captae/venv`（Python {amd['python']}，Debian 12 的），照 `deploy/docker/requirements-full.txt` 装的 {len(by)} 个包，",
        "都是 PyPI 上现成的 wheel，没有改动。每个包自带的许可证文件随 wheel 一起在镜像里（`site-packages/<包>-<版本>.dist-info/`）。",
        "Captae 只用子进程调用这个环境里的 `captae_whisper.py`，不链接这些代码。",
        "",
        "| 包 | 版本 | 许可证 | 主页 |",
        "|---|---|---|---|",
    ]
    for name in sorted(by, key=str.lower):
        p = by[name]
        lic = NORMAL.get(p["license"], p["license"]) or "（wheel 的元数据里没写，见主页）"
        only = "" if len(p["arch"]) == 2 else f"（只在 {p['arch'][0]}）"
        lines.append(f"| {name}{only} | {p['version']} | {lic} | {p['home']} |")
    lines += ["", "## wheel 里随带的动态库", "",
              "下面这些不是 Python 代码，是 wheel 的作者编好放在 wheel 里的库（`site-packages/<包>.libs/`），各有各的许可证：", ""]
    for name in sorted(by, key=str.lower):
        libs = by[name]["libs"]
        if not libs:
            continue
        both = sorted(l for l, a in libs.items() if len(a) == 2)
        one = sorted(f"{l}（只在 {a[0]}）" for l, a in libs.items() if len(a) == 1)
        lines.append(f"- **{name}**：" + "、".join(f"`{l}`" for l in both) + ("；" + "、".join(one) if one else ""))
    lines += [
        "",
        "要知道的三样：",
        "",
        "- **av（PyAV）带着它自己的一份 FFmpeg**（`libavcodec.so.62` 这一组，FFmpeg 8.x），连同 x264、x265（GPL-2.0-or-later）、",
        "  GnuTLS / Nettle / GMP（LGPL）、dav1d、libvpx、Opus、SVT-AV1、libwebp、libvmaf 等。启用了 x264、x265 的 FFmpeg 整体按 GPL 分发。",
        "  构建脚本和每个库的源码地址：https://github.com/PyAV-Org/pyav-ffmpeg （wheel 里 `av-<版本>.dist-info/sboms/` 有清单）。",
        "  它和镜像里 Captae 自己调用的那份 FFmpeg（`/opt/captae/ffmpeg-shared`，见 `ffmpeg/SOURCE.md`）是两份，互不相干：这一份只有 faster-whisper 读音频时用。",
        "- **numpy 带着 OpenBLAS**（BSD-3-Clause）和 GCC 的运行库 libgfortran、libquadmath（GPL-3.0 带 GCC 运行库例外）；**ctranslate2 带着 libgomp**（同样是 GCC 运行库例外）。",
        "- **onnxruntime 的 wheel 里也有一份 `libonnxruntime.so`**：和镜像里搜画面用的那一份（`/opt/captae/`，见 `onnxruntime/`）逐字节相同，构建镜像时换成了指过去的链接，只占一份。",
        "",
        "源码：GPL / LGPL 的那几样（PyAV 带的 FFmpeg、x264、x265、GnuTLS、Nettle、GMP）和 `licenses/README.md` 里别的 GPL 程序一样，",
        "三年内可以通过项目的 GitHub Issues 索取对应版本的完整源码。",
        "",
    ]
    out = os.path.join(ROOT, "licenses", "server-full-python.md")
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"licenses/server-full-python.md：{len(by)} 个包，随带动态库的 {sum(1 for p in by.values() if p['libs'])} 个")


if __name__ == "__main__":
    main()
