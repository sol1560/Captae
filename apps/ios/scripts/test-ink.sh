#!/usr/bin/env bash
# 笔画识别（Captae/Edit/Ink.swift）的测试：把它和例子（Tests/InkTests.swift）编成电脑上的一个小程序跑，不用模拟器。
# 用法：apps/ios/scripts/test-ink.sh
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
# 例子里有顶层语句，文件要叫 main.swift
cp Tests/InkTests.swift "$OUT/main.swift"
xcrun --sdk macosx swiftc -swift-version 6 -O Captae/Edit/Ink.swift "$OUT/main.swift" -o "$OUT/ink-tests"
"$OUT/ink-tests"
