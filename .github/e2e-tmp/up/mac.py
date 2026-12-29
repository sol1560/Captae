# 从正式的 0.5.0 应用内更新到正式的 1.0.0（macOS）。用法：mac.py <relaunch|quit>
import hashlib, json, os, plistlib, re, subprocess, sys, time
from pathlib import Path
HOW = sys.argv[1]; NEW = "1.0.0"; ROOT = Path(__file__).resolve().parent.parent; OUT = ROOT / "out"; OUT.mkdir(exist_ok=True); APP = Path("/Applications/Captae.app"); BIN = APP / "Contents/MacOS"; S = ROOT / "slow"; S.mkdir(exist_ok=True); AX = str(ROOT / "ax"); RES = []
sys.stdout.reconfigure(line_buffering=True)
def sh(c, timeout=120):
    r = subprocess.run(c, shell=isinstance(c, str), capture_output=True, timeout=timeout); return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace").strip()
def ok(no, name, p, info=""):
    info = info if isinstance(info, str) else json.dumps(info, ensure_ascii=False); RES.append((no, name, p, info)); print("✓" if p else "—" if p is None else "✗✗", no, name, "|", info[:900])
def shot(n): sh(["screencapture", "-x", str(OUT / f"{n}.png")])
def pids(): return [int(x) for x in sh("pgrep -x captae-desktop")[1].split()]
def ver(): return plistlib.loads((APP / "Contents/Info.plist").read_bytes())["CFBundleShortVersionString"]
def state():
    for f in (Path.home() / "Library/Application Support").glob("*/**/app-update/state.json"):
        try: return json.loads(f.read_text())
        except Exception: pass
    return {}
def ax(*a): p = pids(); return sh([AX, str(p[0]), *a]) if p else (1, "没在运行")
def until(f, sec, gap=1):
    t = time.time()
    while time.time() - t < sec:
        if f(): return round(time.time() - t)
        time.sleep(gap)
subprocess.run([str(BIN / "ffmpeg"), "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", str(S / "small.mp4")], check=True)
subprocess.Popen([sys.executable, str(ROOT / "up/slow.py"), "18773", str(S)]); time.sleep(1)
ok("M1", "装的是正式的 0.5.0", ver() == "0.5.0", ver())
sh(["open", "-a", str(APP)]); until(pids, 30); time.sleep(8); shot("M1-0.5.0")
c, o = sh([str(BIN / "captae"), "download", "http://127.0.0.1:18773/small.mp4", "--json"], 90); ok("M1", "0.5.0 里先下好一条", c == 0, o[-300:])
n = until(lambda: "ready" in state() and state()["ready"], 330, 2); st = state(); ok("M2", "不用碰，自己查到 1.0.0 并在后台下好", n is not None and NEW in json.dumps(st), [f"{n} 秒", json.dumps(st, ensure_ascii=False)[:200]]); time.sleep(3); shot("M2-下好了"); d = ax("dump")[1]; (OUT / "M2-窗口文字.txt").write_text(d)
OLD = pids(); how = HOW
if HOW == "relaunch":
    for _ in range(3):  # 上手引导开着时先跳过
        if "[按钮] Skip" in d: print(ax("press", "^Skip$")); time.sleep(1.5); d = ax("dump")[1]
    r = ax("press", "Update to 1.0.0"); print(r); time.sleep(2); d = ax("dump")[1]; shot("M3-重新打开前"); (OUT / "M3-窗口文字.txt").write_text(d)
    ok("M3", "弹窗说「Update to 1.0.0」，列出新内容", "What's new" in d.replace("’", "'") and "Apple Music" in d, d[-400:]); t = time.time(); r = ax("press", "^Relaunch$"); print(r)
    until(lambda: pids() and not set(pids()) & set(OLD), 120, .5); n = pids(); ok("M3", "旧版退出，新版自己打开", bool(n) and not set(n) & set(OLD), [OLD, n, f"{time.time() - t:.0f} 秒", r[1]])
else:
    t = time.time(); print(sh(["osascript", "-e", 'tell application "Captae" to quit'], 60)); until(lambda: not pids(), 90, .5); ok("M3", "正常退出，退出时装上，没有自己打开", not pids(), f"{time.time() - t:.0f} 秒"); time.sleep(4); print("装完", ver(), pids()); sh(["open", "-a", str(APP)]); until(pids, 30)
ok("M3", "「应用程序」里换成了 1.0.0", ver() == NEW, ver()); time.sleep(9); shot("M4-已更新"); d = ax("dump")[1]; (OUT / "M4-窗口文字.txt").write_text(d)
ok("M4", "弹出「Updated to 1.0.0」", "Updated to 1.0.0" in d, d[:400])
c, o = sh(f"codesign --verify --deep --strict --verbose=1 '{APP}'; spctl -a -vv '{APP}'; xcrun stapler validate '{APP}'"); ok("M4", "签名、公证都有效", c == 0 and "accepted" in o and "Notarized" in o, o[-400:])
p = pids(); e = sh(f"ps -o comm= -p {p[0]}")[1] if p else ""; ok("M4", "跑着的是「应用程序」里的新版", e == str(BIN / "captae-desktop"), e)
c, o = sh([str(BIN / "captae"), "query", "small"]); ok("M4", "更新前下的那条还在素材库里", "small" in o, o[:300]); c, o = sh([str(BIN / "captae"), "help"]); ok("M4", "命令行是 1.0.0", NEW in o.split("\n")[0], o.split("\n")[0])
m = json.loads((APP / "Contents/Resources/extension/manifest.json").read_text())["version"]; ok("M4", "插件文件夹也换成 1.0.0", m == NEW, m); st = state(); ok("M4", "state.json 没有留下失败记录", not st.get("error") and not st.get("fails"), json.dumps(st, ensure_ascii=False)[:300])
print(ax("press", "^OK$")); time.sleep(1); sh(["osascript", "-e", 'tell application "Captae" to quit'], 60); until(lambda: not pids(), 40); ok("M5", "正常退出", not pids(), pids()); sh(["open", "-a", str(APP)]); until(pids, 30); time.sleep(8); d = ax("dump")[1]; shot("M5-再打开"); ok("M5", "再打开一次，不再弹更新说明", "Updated to" not in d and len(d) > 100, d[:300])
sh(["osascript", "-e", 'tell application "Captae" to quit'], 60); until(lambda: not pids(), 40)
sys.path.insert(0, str(ROOT / "up")); import freshmac; freshmac.invite("M6"); RES += freshmac.RES
bad = [r for r in RES if r[2] is False]; print(f"\n一共 {len(RES)} 条，没过 {len(bad)} 条"); sys.exit(bool(bad))
