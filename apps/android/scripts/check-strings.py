#!/usr/bin/env python3
"""核对 Android 各模块的字符串资源：8 种语言的键一样多、占位符对得上、写法没有会出错的地方。

用法：python3 apps/android/scripts/check-strings.py [-v]
  有问题时逐条打印、退出码 1；没有问题时打印「0 条有问题」。-v 另外打印每个模块每种语言的条数。

规矩（docs/I18N.md 第 1 节、docs/DESIGN.md 18.10）：
- 默认资源 values/ 是英文：系统语言不在支持的 8 种里时显示它。原文（简体中文）在 values-b+zh+Hans/。
- 另外 6 种：values-b+zh+Hant/、values-ja/、values-ko/、values-de/、values-es/、values-fr/。
- 每种语言的键必须和默认资源里要翻的键一模一样。Android 缺一条时退回默认资源（英文）；繁体缺了退不到简体
  （Android 不跨文字回退），所以这里要求一条都不缺，不靠回退。
- 标了 translatable="false" 的（名字、纯格式）只放默认资源，别的语言里不许出现。
- 占位符只用带序号的 %1$s、%1$d 和 %%（代码里的 cjkFormat 只认这三种）；每种语言占位符的序号和类型要和默认资源一样。
"""
import re, sys, pathlib
import xml.etree.ElementTree as ET

ANDROID = pathlib.Path(__file__).resolve().parent.parent
# 目录名 → 给人看的名字。顺序就是报告里的顺序
LOCALES = {
    "values-b+zh+Hans": "简体中文",
    "values-b+zh+Hant": "繁體中文",
    "values-ja": "日本語",
    "values-ko": "한국어",
    "values-de": "Deutsch",
    "values-es": "Español",
    "values-fr": "Français",
}
# app/build.gradle.kts 的 localeFilters 应该正好是这几项。zh-rCN、zh-rTW、zh-rHK 是给依赖库的中文留的
# （Compose、Media3 这些库的中文按地区放，不列的话会被筛掉，中文界面里读屏念的是英文）
FILTERS = {"en", "b+zh+Hans", "b+zh+Hant", "zh-rCN", "zh-rTW", "zh-rHK", "ja", "ko", "de", "es", "fr"}
# app 模块里 core_lang 这一条：每种语言的资源写着核心库认的语言代码（docs/I18N.md 第 1 节），CaptaeRuntime 读它
CORE_LANG = {"values": "en", "values-b+zh+Hans": "zh-CN", "values-b+zh+Hant": "zh-TW", "values-ja": "ja", "values-ko": "ko",
             "values-de": "de", "values-es": "es", "values-fr": "fr"}
SPEC = re.compile(r"%(\d+)\$([sd])")
verbose = "-v" in sys.argv[1:]
problems = []


def bad(where, msg):
    problems.append(f"{where}：{msg}")


def load(path):
    """返回 ({键: 文字}, {不翻译的键})。文字是 XML 里写的原样（反斜杠转义没有解开）"""
    strings, fixed = {}, set()
    for e in ET.parse(path).getroot():
        if e.tag in ("plurals", "string-array"):
            bad(path, f"<{e.tag} name=\"{e.get('name')}\">：这份脚本还不会核对这种资源，用到时先把脚本补上")
            continue
        if e.tag != "string":
            continue
        name = e.get("name")
        if name in strings:
            bad(path, f"{name} 重复")
        strings[name] = "".join(e.itertext())
        if e.get("translatable") == "false":
            fixed.add(name)
    return strings, fixed


def check_text(where, name, text):
    if not text.strip():
        bad(where, f"{name} 是空的")
        return
    if text != text.strip():
        bad(where, f"{name} 两头有空白")
    rest = SPEC.sub("", text).replace("%%", "")
    if "%" in rest:
        bad(where, f"{name} 里有不认的占位符写法（只用 %1$s、%1$d、%%）：{text}")
    # aapt2 的规矩：直的单引号、双引号要写成 \' \"；别的反斜杠转义只用 \n、\uXXXX、\@、\?、\\
    bare = re.sub(r"\\(u[0-9A-Fa-f]{4}|.)", "", text)
    if "'" in bare or '"' in bare:
        bad(where, f"{name} 里有没转义的直引号（用弯引号，或者写成 \\' \\\"）：{text}")
    for esc in re.findall(r"\\(u[0-9A-Fa-f]{4}|.)", text):
        if not (esc[0] in "n'\"@?\\" or (esc[0] == "u" and len(esc) == 5)):
            bad(where, f"{name} 里有不认的转义 \\{esc}：{text}")
    if bare[:1] in "@?":
        bad(where, f"{name} 以 {bare[0]} 开头，要写成 \\{bare[0]}")


def spec_of(text):
    return sorted(SPEC.findall(text)), text.count("%%") > 0


modules = sorted(p.parent.parent.parent.parent.parent for p in ANDROID.glob("*/src/main/res/values/strings.xml"))
if not modules:
    bad(ANDROID, "一个带 strings.xml 的模块都没找到")
total = 0
for mod in modules:
    res = mod / "src/main/res"
    base, fixed = load(res / "values/strings.xml")
    want = set(base) - fixed
    for name, text in base.items():
        check_text(f"{mod.name}/values", name, text)
    if mod.name == "app":
        for folder, code in CORE_LANG.items():
            path = res / folder / "strings.xml"
            got = load(path)[0].get("core_lang") if path.exists() else None
            if got != code:
                bad(f"app/{folder}", f"core_lang 应该是 {code}，现在是 {got}")
    # 别的带字符串的语言目录：只许是上面列的那几个
    for d in sorted(res.glob("values-*")):
        if (d / "strings.xml").exists() and d.name not in LOCALES:
            bad(f"{mod.name}/{d.name}", "这个目录不在支持的语言里（要加语言先改这份脚本的 LOCALES、FILTERS 和 app/build.gradle.kts 的 localeFilters）")
    counts = [f"默认（英文）{len(base)} 条，其中不翻译 {len(fixed)} 条"]
    for folder, label in LOCALES.items():
        where = f"{mod.name}/{folder}"
        path = res / folder / "strings.xml"
        if not path.exists():
            bad(where, f"没有这份文件（{label}）")
            continue
        loc, loc_fixed = load(path)
        for name in sorted(want - set(loc)):
            bad(where, f"缺 {name}")
        for name in sorted(set(loc) - want):
            bad(where, f"多出 {name}（{'默认资源里标了不翻译' if name in fixed else '默认资源里没有'}）")
        for name in sorted(loc_fixed):
            bad(where, f"{name} 标了 translatable=\"false\"：这个标记只写在默认资源里")
        for name in sorted(want & set(loc)):
            check_text(where, name, loc[name])
            if spec_of(loc[name]) != spec_of(base[name]):
                bad(where, f"{name} 的占位符和默认资源对不上：默认「{base[name]}」，这里「{loc[name]}」")
            if folder == "values-fr":
                # 法文：: ; ? ! 前面和 « » 里面是不换行空格（docs/I18N.md 第 7 节）。网址、时间（1:30、地址:端口）里的冒号前面没有空格，不算
                t = loc[name].replace("\\u00A0", " ")
                if re.search(r" [:;?!»]|« ", t):
                    bad(where, f"{name}：: ; ? ! » 前面、« 后面要用不换行空格（\\u00A0），不是普通空格：{loc[name]}")
                if re.search(r"[^ ][;?!»]|«[^ ]|[^\W\d]:(\s|$)", t):
                    bad(where, f"{name}：: ; ? ! » 前面、« 后面少了不换行空格（\\u00A0）：{loc[name]}")
        counts.append(f"{label} {len(loc)}")
        total += len(loc)
    total += len(base)
    if verbose:
        print(f"{mod.name}：" + "，".join(counts))

gradle = (ANDROID / "app/build.gradle.kts").read_text()
m = re.search(r"localeFilters\s*\+=\s*listOf\(([^)]*)\)", gradle)
if not m:
    bad("app/build.gradle.kts", "没找到 androidResources { localeFilters += listOf(…) }：不写的话依赖库带的几十种语言都会进包")
else:
    got = set(re.findall(r'"([^"]+)"', m.group(1)))
    if got != FILTERS:
        bad("app/build.gradle.kts", f"localeFilters 和支持的语言对不上：多了 {sorted(got - FILTERS)}，少了 {sorted(FILTERS - got)}")

for p in problems:
    print(p)
print(f"核对了 {len(modules)} 个模块、{total} 条：{len(problems)} 条有问题")
sys.exit(1 if problems else 0)
