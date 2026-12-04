#!/bin/zsh
# 把代码里的界面文字同步进 Captae/Resources/Localizable.xcstrings（源语言 zh-Hans）。
# 先编译一遍（SWIFT_EMIT_LOC_STRINGS 让编译器导出 .stringsdata），再用 xcstringstool 合并：
# 新的字符串加进来，代码里没有了的标成 stale，已有的翻译不动。
# 同步完补上英文和另外 6 种语言（繁體中文、日本語、한국어、Deutsch、Español、Français；术语照 docs/I18N.md 第 8 节）、删掉 stale 的，
# 再跑 python3 scripts/check-strings.py 核对（每条要翻的 8 种语言都有、占位符对得上）。缺一种语言的条目在那种语言里显示的是中文，不会退回英文。
set -euo pipefail
cd "${0:A:h}/.."
DD=../../target/ios-dd
files=(${(f)"$(find $DD/Build/Intermediates.noindex/Captae.build -name '*.stringsdata' ! -name 'ExtractedAppShortcutsMetadata.stringsdata')"})
xcrun xcstringstool sync Captae/Resources/Localizable.xcstrings --stringsdata $files
xcrun xcstringstool print Captae/Resources/Localizable.xcstrings | wc -l | xargs echo "条目行数："
