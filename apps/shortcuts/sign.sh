#!/bin/bash
# 给快捷指令签名：iPhone 只认签过名的文件。要在登录了 iCloud 的 Mac 上运行，联网（签名由 Apple 发）。
# 产物 dist/<名字>.shortcut 提交进仓库；文件名就是添加到 iPhone 上以后的名字。
set -euo pipefail
cd "$(dirname "$0")"
python3 build.py
mkdir -p dist
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
for f in unsigned/*.plist; do
  name=$(plutil -extract WFWorkflowName raw -o - "$f")
  plutil -convert binary1 -o "$tmp/$name.shortcut" "$f"
  shortcuts sign --mode anyone --input "$tmp/$name.shortcut" --output "$tmp/signed.shortcut"
  # 签好的文件以 AEA1 开头（Apple Encrypted Archive）
  [ "$(head -c 4 "$tmp/signed.shortcut")" = AEA1 ] || { echo "没有签上：$name" >&2; exit 1; }
  mv "$tmp/signed.shortcut" "dist/$name.shortcut"
  echo "签好了：$name"
done
