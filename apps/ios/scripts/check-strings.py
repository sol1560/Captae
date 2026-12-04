#!/usr/bin/env python3
"""核对 iOS 的文字表（Captae/Resources/Localizable.xcstrings）：每条要翻的都有英文，占位符和原文对得上，没有过期的。

用法：python3 apps/ios/scripts/check-strings.py          有问题时逐条列出来，退出码 1
先用 scripts/sync-strings.sh 把代码里新加的词条同步进去，再补英文，再跑这个。
「要翻的」= 键里有汉字或中文标点的，加上键不是原文的那几条（download.verb 这类，它们自己带着中文）。
只有占位符、专名、网址的（「%@ · %@」「Big Buck Bunny」）不用翻。
"""
import json
import pathlib
import re
import sys

PATH = pathlib.Path(__file__).resolve().parent.parent / "Captae/Resources/Localizable.xcstrings"
CJK = re.compile(r"[㐀-鿿　-〿＀-￯「」]")
SPEC = re.compile(r"%(?:\d+\$)?(?:lld|ld|d|@|s)")


def kinds(text: str) -> list[str]:
    """占位符的类型，不管写没写第几个"""
    return sorted(re.sub(r"\d+\$", "", s) for s in SPEC.findall(text))


def main() -> int:
    strings = json.loads(PATH.read_text())["strings"]
    problems = []
    need = 0
    for key, entry in strings.items():
        locs = entry.get("localizations", {})
        if entry.get("extractionState") == "stale":
            problems.append(f"过期的（代码里已经没有了，删掉）：{key!r}")
            continue
        source = locs.get("zh-Hans", {}).get("stringUnit", {}).get("value", key)
        if not CJK.search(source):
            continue
        need += 1
        en = locs.get("en", {}).get("stringUnit", {}).get("value")
        if not en:
            problems.append(f"缺英文：{key!r}")
        elif CJK.search(en):
            problems.append(f"英文里还有中文：{key!r} => {en!r}")
        elif kinds(en) != kinds(source):
            problems.append(f"占位符对不上：{key!r} => {en!r}")
    for p in problems:
        print(p)
    print(f"要翻的 {need} 条，有问题的 {len(problems)} 条")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
