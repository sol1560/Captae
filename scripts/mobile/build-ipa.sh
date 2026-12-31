#!/usr/bin/env bash
# iPhone 完整版的包（docs/DESIGN.md 18.11）。先编好引擎（scripts/mobile/ios-engine/）和 Rust 核心（build-rust-ios.sh）。
#   scripts/mobile/build-ipa.sh            # 不用开发者账号：出 target/ios-full/Captae-<版本>.ipa，用户拿 AltStore 一类的工具自己签名安装
#   scripts/mobile/build-ipa.sh testflight # 用 Xcode 里登录的账号签名，出能传 TestFlight 的包。只出包，不上传
# 第一种里的程序带一份临时签名，只为了把要用的能力（App Groups）写在里面，签名工具照着去申请；没重新签过的装不上。
set -euo pipefail
cd "$(dirname "$0")/../.."
MODE="${1:-selfsign}"
OUT="$PWD/target/ios-full"
VER="$(scripts/mobile/version.sh)"
command -v xcodegen >/dev/null || { echo "要先装 xcodegen：brew install xcodegen" >&2; exit 2; }
[[ -d target/ios-engine/CaptaeEngine.xcframework ]] || { echo "缺下载引擎，先运行 scripts/mobile/ios-engine/ 里的 fetch、build-libs、build-engine、stage" >&2; exit 2; }
scripts/mobile/version.sh ios
(cd apps/ios && xcodegen generate --quiet --spec project-full.yml)
mkdir -p "$OUT"
ARCHIVE="$OUT/Captae.xcarchive"
rm -rf "$ARCHIVE"
args=(-project apps/ios/Captae.xcodeproj -scheme Captae -configuration Release -destination 'generic/platform=iOS' -archivePath "$ARCHIVE" -derivedDataPath "$OUT/dd")
case "$MODE" in
  selfsign) args+=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY=) ;;
  testflight) args+=(-allowProvisioningUpdates) ;;
  *) echo "不认识的参数：$MODE" >&2; exit 2 ;;
esac
xcodebuild "${args[@]}" archive >"$OUT/archive.log" 2>&1 || { grep -E "error:" "$OUT/archive.log" | sort -u | head -40; tail -20 "$OUT/archive.log"; exit 1; }
APP="$ARCHIVE/Products/Applications/Captae.app"
python3 apps/ios/scripts/check-privacy.py "$APP"

if [[ "$MODE" == testflight ]]; then
  cat >"$OUT/export.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>method</key><string>app-store-connect</string>
<key>destination</key><string>export</string>
<key>testFlightInternalTestingOnly</key><true/>
</dict></plist>
P
  rm -rf "$OUT/testflight"
  xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportPath "$OUT/testflight" -exportOptionsPlist "$OUT/export.plist" -allowProvisioningUpdates
  echo "好了（还没上传）：$OUT/testflight/Captae.ipa"
  exit 0
fi

# 从里到外签：框架、扩展、App
for f in "$APP"/Frameworks/*.framework; do codesign --force --sign - --timestamp=none "$f" 2>/dev/null; done
codesign --force --sign - --timestamp=none --entitlements apps/ios/CaptaeShare/CaptaeShare.entitlements "$APP/PlugIns/CaptaeShare.appex"
codesign --force --sign - --timestamp=none --entitlements apps/ios/CaptaeLive/CaptaeLive.entitlements "$APP/PlugIns/CaptaeLive.appex"
codesign --force --sign - --timestamp=none --entitlements apps/ios/Captae/Captae.entitlements "$APP"
codesign --verify --deep --strict "$APP"
rm -rf "$OUT/ipa"
mkdir -p "$OUT/ipa/Payload"
cp -R "$APP" "$OUT/ipa/Payload/"
IPA="$OUT/Captae-${VER}-iOS.ipa"
rm -f "$IPA"
(cd "$OUT/ipa" && zip -qry -9 "$IPA" Payload)
rm -rf "$OUT/ipa"
echo "好了：${IPA}（$(du -h "$IPA" | cut -f1)）"
(cd "$OUT" && shasum -a 256 "$(basename "$IPA")")
