#!/usr/bin/env bash
# 两块纯计算的测试：存到手机时文件叫什么（Captae/Model/SaveName.swift）、扫码页认到的内容要不要交出去（Captae/Pairing/ScanGate.swift）。
# 和 test-ink.sh 一样的做法：把它们和例子（Tests/LogicTests.swift）编成电脑上的一个小程序跑，不用模拟器。
# 用法：apps/ios/scripts/test-logic.sh
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
# 例子里有顶层语句，文件要叫 main.swift
cp Tests/LogicTests.swift "$OUT/main.swift"
xcrun --sdk macosx swiftc -swift-version 6 -O Captae/Model/SaveName.swift Captae/Pairing/ScanGate.swift "$OUT/main.swift" -o "$OUT/logic-tests"
"$OUT/logic-tests"
