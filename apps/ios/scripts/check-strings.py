#!/usr/bin/env python3
"""核对 iOS 的两份文字表（Captae/Resources/Localizable.xcstrings、InfoPlist.xcstrings）：
每条要翻的在 8 种语言里都有（原文简体中文，加英文、繁體中文、日本語、한국어、Deutsch、Español、Français），
占位符和原文对得上，没有空的、没翻完的（state 不是 translated）、过期的。

用法：python3 apps/ios/scripts/check-strings.py          有问题时逐条列出来，退出码 1
      python3 apps/ios/scripts/check-strings.py --lang de  只看一种语言
先用 scripts/sync-strings.sh 把代码里新加的词条同步进去，补齐各语言，再跑这个。

「要翻的」= 键里有汉字或中文标点的，加上键不是原文的那几条（download.verb 这类，它们自己带着中文）。
只有占位符、专名、网址的（「%@ · %@」「Big Buck Bunny」）不用翻：哪种语言都显示键本身。

为什么要 8 种都齐：系统语言在这 8 种里时 App 整个按那种语言跑，缺的条目显示的是键（简体中文），
不会退回英文；一种都不在时系统用开发语言（project.yml 的 developmentLanguage，英文）。docs/DESIGN.md 18.10。
"""
# Xcode 编 Release 时用系统自带的 /usr/bin/python3 跑这个脚本（3.9）：类型标注里的 `str | None` 要靠这一行才不出错
from __future__ import annotations

import json
import pathlib
import re
import sys

RES = pathlib.Path(__file__).resolve().parent.parent / "Captae/Resources"
# 原文之外的 7 种（docs/I18N.md 第 1 节；这里用 Apple 的语言代码）
LANGS = ["en", "zh-Hant", "ja", "ko", "de", "es", "fr"]
CJK = re.compile(r"[㐀-鿿　-〿＀-￯「」]")
HAN = re.compile(r"[㐀-鿿]")
KANA = re.compile(r"[぀-ヿ]")
SPEC = re.compile(r"%(?:(\d+)\$)?(lld|ld|d|@|s)")
# 繁體中文里不该出现的简体字：桌面端和这里全部中文原文里的字，用系统的简繁转换（ICU 的 Hans-Hant）逐字算出来「转了以后会变」的那些。
# 用来拦下漏转的字，不是完整的对照表；原文里出现了表里没有的新字时不会报。
SIMPLIFIED = set(
    "与专东丢两个临为么义乐书买于云亲从们价众优会传体侧储儿兰关内册写决况几则刚创删别剧办务动区协单占压参双发变号后吗听启员响"
    "哔围国图场块声处备复够头夹宝实宽对导将尽层属岛带帧帮并库应废开张弹归当录径态总懒户执扩扫护报拦择挂挡损换据摄数断无旧时显"
    "暂机杂权条来构标栏样档检没浅测浏滚满灵点烧爱状独猫环现电画盖盘着码确离种积称稳竖笔筛签简篓类粤紧红约级纯纲纸纹线组细终绍"
    "经结绕给络绝统继续维缀编缝缩网联脑腾艺节苹范荐补装见规视览计订认让议讯记许设访证识诉词译试话该详语误说请读谁调贝败账质购"
    "贴费资车轨转轮软轴载较辑输边达过运还这进连适选钟钥钮钱链销锁错键镜长门闪闭问闲间阅队际随隐静韩页顶项顺顿预领频题额马验骤"
    "龄"
)


def specs(text: str) -> list[tuple[int, str]]:
    """占位符按「第几个参数」排好：[(1, 'lld'), (2, '@')]。没写序号的按出现顺序"""
    out, n = [], 0
    for m in SPEC.finditer(text):
        n += 1
        out.append((int(m.group(1)) if m.group(1) else n, m.group(2)))
    return sorted(out)


def values(loc: dict) -> tuple[list[tuple[str, dict]], str | None]:
    """一种语言的全部写法：普通的一条，分单复数的每种数量一条。第二个值是结构上的问题"""
    if "stringUnit" in loc:
        return [("", loc["stringUnit"])], None
    plural = loc.get("variations", {}).get("plural")
    if plural is None:
        return [], "既不是普通译文也不是按数量分的"
    if "other" not in plural:
        return [], "按数量分的缺 other"
    return [(f"[{k}]", v.get("stringUnit", {})) for k, v in plural.items()], None


def check_entry(name: str, key: str, entry: dict, langs: list[str], problems: list[str]) -> bool:
    """查一条。返回它算不算「要翻的」"""
    locs = entry.get("localizations", {})
    if entry.get("extractionState") == "stale":
        problems.append(f"{name} 过期的（代码里已经没有了，删掉）：{key!r}")
        return False
    source = locs.get("zh-Hans", {}).get("stringUnit", {}).get("value", key)
    if not CJK.search(source):
        return False
    want = specs(source)
    # 英文（开发语言）按数量分了写法的条目，简体中文要自己有一条：按数量分的那种查不到时系统会退到开发语言，
    # 不像普通条目那样显示键本身，简体中文界面里就成了英文（1.0 第 5 阶段 E1 实测：「3 segments · 4:52 total」）
    if "variations" in locs.get("en", {}):
        own = locs.get("zh-Hans", {}).get("stringUnit", {})
        if own.get("state") != "translated" or not own.get("value", "").strip():
            problems.append(f"{name} 英文按数量分了，简体中文要自己写一条（state 是 translated）：{key!r}")
        elif specs(own["value"]) != specs(key):
            problems.append(f"{name} zh-Hans 占位符和键对不上：{key!r} => {own['value']!r}")
    for lang in langs:
        if lang not in locs:
            problems.append(f"{name} 缺 {lang}：{key!r}")
            continue
        units, broken = values(locs[lang])
        if broken:
            problems.append(f"{name} {lang} {broken}：{key!r}")
            continue
        if len(units) > 1 and (not want or want[0][1] not in ("lld", "ld", "d")):
            problems.append(f"{name} {lang} 按数量分的那条，第一个参数得是数量：{key!r}")
        for tag, unit in units:
            value, where = unit.get("value", ""), f"{lang}{tag}"
            if not value.strip():
                problems.append(f"{name} {where} 是空的：{key!r}")
                continue
            if unit.get("state") != "translated":
                problems.append(f"{name} {where} 状态是 {unit.get('state')!r}，不是 translated：{key!r}")
            if specs(value) != want:
                problems.append(f"{name} {where} 占位符对不上：{key!r} => {value!r}")
            elif len(want) > 1 and re.search(r"%(?!\d+\$)(?:lld|ld|d|@|s)", value):
                problems.append(f"{name} {where} 有两个以上占位符时都要写序号（%1$@）：{key!r} => {value!r}")
            if lang in ("en", "de", "es", "fr") and CJK.search(value):
                problems.append(f"{name} {where} 里还有中文：{key!r} => {value!r}")
            elif lang == "ko" and (HAN.search(value) or KANA.search(value)):
                problems.append(f"{name} {where} 里还有汉字或假名：{key!r} => {value!r}")
            elif lang == "zh-Hant" and (left := sorted(set(value) & SIMPLIFIED)):
                problems.append(f"{name} {where} 里还有简体字「{''.join(left)}」：{key!r} => {value!r}")
            if value != value.rstrip() or (value != value.lstrip() and not source.startswith(("（", "。", "；"))):
                problems.append(f"{name} {where} 两头多了空白：{key!r} => {value!r}")
    return True


def main() -> int:
    langs = LANGS
    if "--lang" in sys.argv:
        langs = [sys.argv[sys.argv.index("--lang") + 1]]
        if langs[0] not in LANGS:
            print(f"不认识的语言 {langs[0]}，可以是：{'、'.join(LANGS)}")
            return 2
    problems: list[str] = []
    counts = []
    for name in ("Localizable", "InfoPlist"):
        doc = json.loads((RES / f"{name}.xcstrings").read_text())
        if doc.get("sourceLanguage") != "zh-Hans":
            problems.append(f"{name} 的 sourceLanguage 不是 zh-Hans")
        need = 0
        for key, entry in doc["strings"].items():
            need += check_entry(name, key, entry, langs, problems)
            # 多出来的语言：包里一有它的目录，系统就把它当成支持的语言
            for extra in sorted(set(entry.get("localizations", {})) - set(LANGS) - {"zh-Hans"}):
                problems.append(f"{name} 多了一种没打算支持的语言 {extra}：{key!r}")
        counts.append(f"{name} 要翻的 {need} 条")
    for p in problems:
        print(p)
    print(f"{'，'.join(counts)}；查了 {'、'.join(langs)}；有问题的 {len(problems)} 条")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
