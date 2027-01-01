#!/usr/bin/env bash
# 在开着的安卓模拟器或手机上实测完整版：装上 debug 包，一条一条加任务，等它下完、存进相册，最后列出存了什么。
# 靠 debug 包的启动参数 `captaeAdd`（MainActivity）和它打的日志，release 包不认。
#
#   scripts/mobile/android-smoke.sh <debug.apk> <结果放哪个文件夹> <名字=链接>...
#   WAIT=180   每条最多等多少秒（默认 180）
#   LOCALE=zh-Hans-CN   界面用哪种语言（Android 13 起有效，不设就跟系统）
#
# 结果文件夹里：每条一张截图（<名字>.png）、logcat.txt、saved.txt（MediaStore 里存下的文件）。有一条没下成退出码就是 1。
# 会先卸掉设备上同包名的 App（连它的数据），别拿装着正式版的手机跑。
set -euo pipefail
APK="$1" OUT="$2"
shift 2
WAIT="${WAIT:-180}"
PKG=app.captae
mkdir -p "$OUT"

adb uninstall "$PKG" >/dev/null 2>&1 || true
adb install -r -g "$APK" >/dev/null
[ -z "${LOCALE:-}" ] || adb shell cmd locale set-app-locales "$PKG" --locales "$LOCALE" || true
adb logcat -c
adb logcat -v time Captae:V CaptaeSave:V CaptaeWeb:V CaptaeEngine:V AndroidRuntime:E chromium:W '*:S' >"$OUT/logcat.txt" &
LOG=$!
trap 'kill $LOG 2>/dev/null || true' EXIT

bad=0
n=0
for one in "$@"; do
  name="${one%%=*}" url="${one#*=}"
  n=$((n + 1))
  # 引号要给设备上的 shell 留着：链接里有 & 和 ?
  adb shell "am start -n $PKG/.app.MainActivity --activity-single-top --es captaeAdd '$url'" >/dev/null
  state=""
  for _ in $(seq "$WAIT"); do
    state="$(grep -o "任务 $n → [A-Z]*.*" "$OUT/logcat.txt" | tail -1 || true)"
    case "$state" in *DONE* | *FAILED* | *CHOOSE* | *CANCELED*) break ;; esac
    sleep 1
  done
  # 下完以后还要存进相册
  sleep 4
  adb exec-out screencap -p >"$OUT/$name.png" || true
  case "$state" in
    *DONE*) echo "✓ $name  $state" ;;
    *) echo "✗ $name  ${state:-一直没动静}"; bad=1 ;;
  esac
done

for kind in video images audio; do
  echo "== $kind"
  adb shell content query --uri "content://media/external/$kind/media" --projection relative_path:_display_name:_size:width:height 2>/dev/null || true
done >"$OUT/saved.txt"
grep Captae "$OUT/saved.txt" || echo "相册里什么都没有"
exit $bad
