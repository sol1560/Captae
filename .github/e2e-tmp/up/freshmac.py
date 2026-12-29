# 覆盖前测新打的 Mac 包：全新装，英文不弹邀请，切成中文弹一次，再打开不弹。用法：freshmac.py（mac.py 里更新完以后也用 invite）
import json, os, plistlib, re, subprocess, sys, time
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent; OUT = ROOT / "out"; OUT.mkdir(exist_ok=True); APP = Path("/Applications/Captae.app"); BIN = APP / "Contents/MacOS"; AX = str(ROOT / "ax"); RES = []
def sh(c, timeout=120):
    r = subprocess.run(c, shell=isinstance(c, str), capture_output=True, timeout=timeout); return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace").strip()
def ok(no, name, p, info=""):
    p = bool(p)
    info = info if isinstance(info, str) else json.dumps(info, ensure_ascii=False); RES.append((no, name, p, info)); print("✓" if p else "✗✗", no, name, "|", info[:900], flush=True)
def shot(n): sh(["screencapture", "-x", str(OUT / f"{n}.png")])
def pids(): return [int(x) for x in sh("pgrep -x captae-desktop")[1].split()]
def ax(*a): p = pids(); return sh([AX, str(p[0]), *a]) if p else (1, "没在运行")
def until(f, sec, gap=.5):
    t = time.time()
    while time.time() - t < sec:
        if f(): return True
        time.sleep(gap)
def go(wait=8): sh(["open", "-a", str(APP)]); until(pids, 30); time.sleep(wait); return ax("dump")[1]
def bye(): sh(["osascript", "-e", 'tell application "Captae" to quit'], 60); return until(lambda: not pids(), 40)
def invite(no="Z"):
    f = Path.home() / "Library/Application Support/app.Captae.Captae/settings.json"
    s = json.loads(f.read_text()) if f.exists() else {}; s["language"] = "zh-CN"; f.write_text(json.dumps(s, ensure_ascii=False, indent=2))
    d = go(5)
    if "跳过" in d:
        ok(no, "上手引导开着时不弹邀请", "加入 Captae 用户交流群" not in d); print(ax("press", "^跳过$")); time.sleep(1.5)
    up = until(lambda: "加入 Captae 用户交流群" in ax("dump")[1], 20, 1); time.sleep(1); d = ax("dump")[1]; shot(f"{no}-中文-邀请"); (OUT / f"{no}-邀请-窗口文字.txt").write_text(d)
    ok(no, "切成中文后打开，弹出入群邀请", bool(up), d[-300:]); ok(no, "写着有效期和群号", "1 月 2 日前有效" in d and "875085064" in d)
    print(ax("press", "^知道了$")); time.sleep(1.5); ok(no, "点「知道了」关掉", "加入 Captae 用户交流群" not in ax("dump")[1]); ok(no, "正常退出", bye()); d = go(9); shot(f"{no}-中文-再打开"); ok(no, "再打开一次不再弹", "加入 Captae 用户交流群" not in d and "下载" in d, d[:200]); bye()
if __name__ == "__main__":
    ok("F1", "版本 1.0.0", plistlib.loads((APP / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"] == "1.0.0")
    c, o = sh(f"codesign --verify --deep --strict --verbose=1 '{APP}'; spctl -a -vv '{APP}'; xcrun stapler validate '{APP}'"); ok("F1", "签名、公证都有效", c == 0 and "accepted" in o and "Notarized" in o, o[-300:])
    d = go(9)
    for _ in range(3):
        if "[按钮] Skip" in d: print(ax("press", "^Skip$")); time.sleep(1.5); d = ax("dump")[1]
    time.sleep(6); d = ax("dump")[1]; shot("F2-英文"); ok("F2", "英文界面不弹入群邀请", "Downloads" in d and "user group" not in d, d[:300]); ok("F2", "正常退出", bye())
    invite(); bad = [r for r in RES if not r[2]]; print(f"\n一共 {len(RES)} 条，没过 {len(bad)} 条"); sys.exit(bool(bad))
