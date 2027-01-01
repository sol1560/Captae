#!/usr/bin/env python3
"""用真的 yt-dlp 挑格式，把结果存成 crates/captae-core/src/format_cases.json（docs/DESIGN.md 11.1）。

不联网：格式表是随机拼的，直接交给 yt-dlp 的挑选那一步。换了安装包附带的 yt-dlp 版本、改了 format_selector 或 MP4_SORT 以后重新生成：
    python3 -m venv /tmp/v && /tmp/v/bin/pip install yt-dlp==<附带的版本> && /tmp/v/bin/python scripts/format-cases.py
后面可以跟条数和输出文件（想多比一些时用）。
"""
import copy, json, pathlib, random, sys
import yt_dlp

SORT = "res,ext:mp4:m4a,vcodec:h264,acodec:m4a"
OUT = pathlib.Path(__file__).resolve().parent.parent / "crates/captae-core/src/format_cases.json"


class Quiet:
    debug = warning = error = lambda self, *_: None


def selector(q, clean, vertical):
    side = "width" if vertical else "height"
    base = f"bv*[{side}<={q}]+ba/b[{side}<={q}]/bv*+ba/b" if q else "bv*+ba/b"
    mark = lambda s: "+".join(f"{x}[format_note!*=?watermark]" for x in s.split("+"))
    return "/".join(map(mark, base.split("/"))) + "/" + base if clean else base


def table(r, vertical):
    out = []
    kinds = r.choice([["v", "a"], ["v", "a", "b"], ["v", "b"], ["b"], ["v"], ["v", "a", "b", "s"]])
    for i in range(r.randint(1, 6)):
        k = r.choice(kinds)
        f = {"format_id": str(i), "width": None, "height": None, "vcodec": "none", "acodec": "none", "ext": "mp4"}
        if k in "vb":
            f["vcodec"] = r.choice(["avc1", "av01", "vp9", "hev1"])
            f["ext"] = "webm" if f["vcodec"] == "vp9" else "mp4"
            if r.random() > 0.1:
                h = r.choice([360, 480, 720, 1080, 1440, 2160])
                f["height"], f["width"] = (h * 16 // 9, h) if vertical else (h, h * 16 // 9)
        if k in "ab":
            f["acodec"] = r.choice(["mp4a", "opus"])
        if k == "a":
            f["ext"] = "m4a" if f["acodec"] == "mp4a" else "webm"
        if k == "s":
            f["ext"] = "mhtml"
        if r.random() < 0.3:
            f["format_note"] = r.choice(["watermarked", "Direct video"])
        if r.random() < 0.05:
            f["has_drm"] = True
        out.append(f)
    return out


def pick(formats, sel):
    y = yt_dlp.YoutubeDL({"format": sel, "format_sort": SORT.split(","), "merge_output_format": "mp4", "simulate": True, "logger": Quiet()})
    fs = [{**copy.deepcopy(f), "url": f"http://a.invalid/{i}", "protocol": "https"} for i, f in enumerate(formats)]
    try:
        v = y.process_video_result({"id": "x", "title": "t", "extractor": "g", "extractor_key": "Generic", "webpage_url": "http://a.invalid/", "formats": fs}, download=False)
    except yt_dlp.utils.YoutubeDLError:
        return None
    got = next((f for f in v.get("requested_formats") or [v] if f.get("vcodec") != "none"), {})
    return min(got["width"], got["height"]) if got.get("height") else None


def main():
    want = int(sys.argv[1]) if len(sys.argv) > 1 else 160
    out = pathlib.Path(sys.argv[2]) if len(sys.argv) > 2 else OUT
    r = random.Random(26)
    lines = []
    for _ in range(want):
        vertical, clean, q = r.random() < 0.3, r.random() < 0.4, r.choice([None, 360, 720, 1080, 2160])
        fs, sel = table(r, vertical), selector(q, clean, vertical)
        lines.append(json.dumps({"quality": f"{q}p" if q else None, "clean": clean, "vertical": vertical, "selector": sel, "side": pick(fs, sel), "formats": fs}, ensure_ascii=False))
    head = {"note": "真的 yt-dlp 挑出来的画面短边（side），scripts/format-cases.py 生成，不要手改", "ytdlp": yt_dlp.version.__version__, "sort": SORT}
    out.write_text(json.dumps(head, ensure_ascii=False)[:-1] + ', "cases": [\n' + ",\n".join(lines) + "\n]}\n", encoding="utf-8")


main()
