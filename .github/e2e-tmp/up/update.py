# 从正式的 0.5.0 应用内更新到正式的 1.0.0（Windows、Linux）。用法：update.py <relaunch|quit> <nsis|deb|appimage>
import hashlib
from lib import *
from invite import invite
HOW, KIND = sys.argv[1:3]; NEW = "1.0.0"; A = App(); S = ROOT / "slow"; S.mkdir(exist_ok=True); URL = "http://127.0.0.1:18773/"
IMG = Path.home() / "Apps" / "Captae.AppImage"
if KIND == "appimage": A.exe = str(IMG)
sha = lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()
def pids(): return [int(x) for x in (re.findall(r'"captae-desktop.exe","(\d+)"', sh('tasklist /fi "imagename eq captae-desktop.exe" /nh /fo csv')[1]) if WIN else sh("pgrep -x captae-desktop")[1].split())]
def state():
    for p in ([DATA] if WIN else [DATA, Path.home() / ".local/share"]):
        for f in p.glob("**/app-update/state.json"):
            try: return json.loads(f.read_text(encoding="utf-8"))
            except Exception: pass
    return {}
def about():
    if not A.has(".cp-set-h", "^About Captae$"): A.click(".cp-side button", "^Settings$"); time.sleep(1)
    A.rect(".cp-set-h", "^About Captae$"); return A.js("(()=>{const h=[...document.querySelectorAll('.cp-set-h')].find(e=>e.innerText==='About Captae');return h.nextElementSibling.innerText})()")
def saved(name):
    for f in V.glob("**/*"):
        if f.is_file() and f.stem.startswith(name) and f.suffix == ".mp4": return f
def ver():
    if WIN: return sh(["powershell", "-NoProfile", "-Command", f"(Get-Item '{EXE}').VersionInfo.ProductVersion"])[1]
    if KIND == "deb": return sh("dpkg-query -W -f='${Version}' captae")[1]
    return sha(IMG)
WANT = NEW if KIND != "appimage" else os.environ["APPIMAGE_SHA"]
def attach():
    """新版是安装程序或旧版自己拉起来的：Windows 接上它的调试端口"""
    for _ in range(90):
        time.sleep(1)
        try: url = [x for x in json.load(urllib.request.urlopen("http://127.0.0.1:9222/json", timeout=2)) if x["type"] == "page"][0]["webSocketDebuggerUrl"]; break
        except Exception: url = None
    assert url, "新版的窗口没有起来"
    A.ws = websocket.create_connection(url, timeout=60); A.i = 0
    A.wait("document.readyState === 'complete' && !!document.querySelector('.cp-nav')", 40, "主界面"); time.sleep(2); A.js(HELP)

def prep():
    for n, t, q in (("small", 4, 30), ("big", 45, 8)):
        subprocess.run([str(FF), "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30,noise=alls=30:allf=t", "-t", str(t), "-c:v", "libx264", "-preset", "ultrafast", "-crf", str(q), "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(S / f"{n}.mp4")], check=True)
    big = S / "big.mp4"; print("大文件", big.stat().st_size)
    if big.stat().st_size > 60_000_000:  # 只要 60 MB 上下：太大就截短
        d = 45 * 60_000_000 / big.stat().st_size; subprocess.run([str(FF), "-v", "error", "-y", "-i", str(big), "-t", f"{d:.1f}", "-c", "copy", "-movflags", "+faststart", str(S / "b2.mp4")], check=True); (S / "b2.mp4").replace(big)
    subprocess.Popen([sys.executable, "-I", str(ROOT / "up/slow.py"), "18773", str(S)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(1)

def u1():
    A.start(tag="old"); r = about(); shot("U1-关于-0.5.0"); ok("U1", "装的是正式的 0.5.0", "Captae 0.5.0" in r, r[:200]); key("esc"); time.sleep(.6)
    g = A.get(URL + "small.mp4", 60); ok("U1", "0.5.0 里先下好一条，更新后看它还在不在", g[0], g[1:])
def u2():
    t = time.time(); about(); seen = []
    if A.has(".cp-set-row button", "^Check for updates$"): A.click(".cp-set-row button", "^Check for updates$")
    while time.time() - t < 240:
        r = about(); s = r.split("\n")[1] if "\n" in r else r
        if not seen or seen[-1] != s: seen.append(s)
        if A.has(".cp-set-row button", "^Relaunch$"): break
        time.sleep(.5)
    shot("U2-下好了"); st = state()
    ok("U2", "查到 1.0.0，下好，等重新打开", A.has(".cp-set-row button", "^Relaunch$") > 0 and NEW in " ".join(seen), [round(time.time() - t, 1), seen[:3], seen[-2:]]); print("state.json", json.dumps(st, ensure_ascii=False)[:300])
    key("esc"); time.sleep(.6); ok("U2", "侧栏出现「Update to 1.0.0」", A.has(".cp-side-update button", "Update to 1.0.0") > 0, A.text(".cp-side-update"))
def u3():
    global OLD
    if HOW == "relaunch":
        A.paste(URL + "big.mp4"); time.sleep(14); print("更新前", A.text("main", 400)); shot("U3-下到一半")
        A.click(".cp-side-update button", "Update to 1.0.0"); time.sleep(1); d = A.text("[role=alertdialog],[role=dialog],dialog[open]", 6000); shot("U3-重新打开前")
        n = A.js("[...document.querySelectorAll('[role=alertdialog] li,[role=dialog] li,dialog[open] li')].length")
        ok("U3", "弹窗列出 1.0.0 的新内容，说有任务会接着下", "Update to 1.0.0" in d and n == 17 and bool(re.search("1 download", d)), [n, d[-180:]])
        OLD = pids(); T0 = time.time(); A.click("[role=alertdialog] button,[role=dialog] button,dialog[open] button", "^Relaunch$")
    else:
        OLD = pids(); T0 = time.time(); ok("U3", "正常关掉窗口，旧版退出", A.quit())
    if A.ws:
        try: A.ws.close()
        except Exception: pass
        A.ws = None
    if HOW == "relaunch":
        while time.time() - T0 < 150 and (not (n := pids()) or set(n) & set(OLD)): time.sleep(.5)
        n = pids(); ok("U3", "旧版退出，新版自己打开", bool(n) and not set(n) & set(OLD), [OLD, n, f"{time.time() - T0:.0f} 秒"])
    else:
        while time.time() - T0 < 150 and ver() != WANT: time.sleep(1)
        time.sleep(3); ok("U3", "退出时装上，装完没有自己打开", not pids(), [pids(), f"{time.time() - T0:.0f} 秒"])
    if A.drv and HOW == "relaunch" and not set(pids()) & set(OLD): A.drv.terminate(); A.drv = A.sid = None
    v = ver(); ok("U3", "磁盘上换成了 1.0.0" + ("（和发布的 AppImage 一字不差）" if KIND == "appimage" else ""), v == WANT, v)
def u4():
    if HOW == "quit" : A.start(tag="new")
    elif WIN: attach()
    if WIN or HOW == "quit":
        d = A.text("[role=dialog],dialog[open]", 6000); n = A.js("[...document.querySelectorAll('[role=dialog] li,dialog[open] li')].length"); shot("U4-已更新")
        ok("U4", "弹出「Updated to 1.0.0」，17 条说明", "Updated to 1.0.0" in d and n == 17, [n, d[:120]])
        if A.has("button", "^OK$"): A.click("button", "^OK$"); time.sleep(.6)
    else:
        time.sleep(7); shot("U4-已更新"); o = sh(f"tesseract '{OUT}/U4-已更新.png' - 2>/dev/null")[1]; ok("U4", "弹出「Updated to 1.0.0」（认屏幕上的字）", bool(re.search(r"Updated to 1\.?0\.?0", o)), o[:300])
    if HOW == "relaunch":
        t = time.time(); want = sha(S / "big.mp4"); f = None
        while time.time() - t < 200:
            f = saved("big")
            if f and f.stat().st_size == (S / "big.mp4").stat().st_size and not any(x.suffix in (".aria2", ".part") and "big" in x.name for x in V.glob("**/*")) and sha(f) == want: break
            time.sleep(2)
        time.sleep(3); shot("U4-接着下完"); ok("U4", "下到一半的任务更新后自己接着下完，内容一样", bool(f) and sha(f) == want, [str(f), f"{time.time() - t:.0f} 秒"])
def u5():
    if A.ws or A.sid: print("退出", A.quit())
    else:
        w = sh("xdotool search --onlyvisible --name '^Captae$' | tail -1")[1]; xdo("windowactivate", "--sync", w) if w else None; key("alt+F4"); time.sleep(4)
        if pids(): print("还在，直接结束", pids()); sh("pkill -x captae-desktop"); time.sleep(2)
    A.start(tag="again"); time.sleep(1); ok("U5", "再打开一次，不再弹更新说明", "Updated to" not in A.text("body", 9000)); r = about(); shot("U5-关于-1.0.0"); ok("U5", "关于里是 1.0.0、没有更新出错", "Captae 1.0.0" in r and "failed" not in r.lower() and "didn't" not in r.lower(), r[:220])
    ok("U5", "设置里没有「手机」这一组", not A.has(".cp-set-h", "Phone")); key("esc"); time.sleep(.6)
    A.nav("Library"); time.sleep(1); n = A.js("[...document.querySelectorAll('.lib-tile')].map(e=>e.innerText.slice(0,40))"); shot("U5-素材库"); ok("U5", "更新前后下的都在素材库里", any("small" in x for x in n) and (HOW == "quit" or any("big" in x for x in n)), n)
    p = A.big("^small"); 
    if A.pl()["v"]["paused"]: key("space")
    time.sleep(1.5); shot("U5-播放"); v = A.pl()["v"]; ok("U5", "新播放器能放更新前下的那条", v["t"] > .5 and v["w"] == 1280, v); key("esc", gap=.8)
    st = state(); ok("U5", "state.json 没有留下失败记录", not st.get("error") and not st.get("fails"), json.dumps(st, ensure_ascii=False)[:300])
    if KIND != "appimage":
        m = json.loads((APP / "extension/manifest.json").read_text(encoding="utf-8"))["version"]; ok("U5", "插件文件夹也换成 1.0.0", m == NEW, m)
        c = sh([str(APP / ("captae.exe" if WIN else "captae")), "help"])[1].split("\n")[0]; ok("U5", "命令行是 1.0.0", NEW in c, c)
        l = list(APP.glob("**/*onnxruntime*")); ok("U5", "搜画面的运行库也装上了", bool(l), [x.name for x in l])
    if KIND == "deb": o = sh("dpkg -V captae; dpkg -s captae | grep Status")[1]; ok("U5", "装好的文件和包里的一样", o.strip() == "Status: install ok installed", o[:300])
    ok("U5", "退出后没有残留进程", A.quit() and not pids(), pids())
prep()
for n, f in (("U1", u1), ("U2", u2), ("U3", u3), ("U4", u4), ("U5", u5)): step(n, f)
step("U6", invite, A, "U6")
finish(); sys.exit(any(r["ok"] is False for r in RES))
