# 补测脚本的公用部分：装着候选包的 Windows、Linux 机器上打开 Captae，读页面用调试接口，点和按键用真的鼠标键盘，截图截整个屏幕。
# Windows 经 WebView2 的调试端口（CDP），Linux 经 WebKitWebDriver。每一项的结果记在 out/results.json 和 out/results.md。
import glob, json, os, re, shutil, subprocess, sys, threading, time, traceback, urllib.error, urllib.request
from pathlib import Path

WIN = os.name == "nt"
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "out"; OUT.mkdir(exist_ok=True)
KIT = str(ROOT / "kit" / "e2e100.py")
T = ROOT / "t"; SITE = "http://127.0.0.1:18834/"
for s in (sys.stdout, sys.stderr):
    s.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
if WIN:
    import pyautogui, websocket
    from PIL import Image, ImageGrab
    pyautogui.FAILSAFE = False; pyautogui.PAUSE = 0.02
    APP = Path(os.environ["LOCALAPPDATA"]) / "Captae"; DATA = APP / "data"; V = Path(os.environ["USERPROFILE"]) / "Videos" / "Captae"
    EXE, FF, FP = APP / "captae-desktop.exe", APP / "ffmpeg.exe", APP / "ffprobe.exe"
else:
    from PIL import Image
    APP = Path("/usr/lib/Captae"); DATA = Path.home() / ".local/share/captae"; V = Path.home() / "Videos/Captae"
    EXE, FF, FP = Path("/usr/bin/captae-desktop"), APP / "ffmpeg", APP / "ffprobe"

def sh(cmd, timeout=120, **k):
    # 工作流用的是 PowerShell 7，它的模块目录传给系统自带的 PowerShell 5 时，5 的自带命令（Get-FileHash 这些）会加载不出来
    if WIN and isinstance(cmd, list) and cmd[0] == "powershell": k.setdefault("env", {a: b for a, b in os.environ.items() if a.upper() != "PSMODULEPATH"})
    r = subprocess.run(cmd, shell=isinstance(cmd, str), capture_output=True, timeout=timeout, **k)
    return r.returncode, (r.stdout + r.stderr).decode("utf-8", "replace").strip()

def kit(*a, timeout=120):
    return sh([sys.executable, "-I", KIT, *map(str, a)], timeout=timeout)[1]

# ---------------- 结果 ----------------
RES = []
def ok(no, name, passed, info=""):
    """passed：True 过、False 没过、None 做不了"""
    info = info if isinstance(info, str) else json.dumps(info, ensure_ascii=False)
    RES.append({"no": no, "name": name, "ok": passed, "info": info})
    print(("✓" if passed else "—" if passed is None else "✗✗"), no, name, "|", info[:700])
    save()

def save():
    (OUT / "results.json").write_text(json.dumps(RES, ensure_ascii=False, indent=1), encoding="utf-8")
    cell = lambda x: x.replace("|", "\\|").replace("\n", "<br>")[:900]
    (OUT / "results.md").write_text("| 编号 | 项目 | 结果 | 现象 |\n|---|---|---|---|\n" + "".join(
        f"| {r['no']} | {cell(r['name'])} | {'过' if r['ok'] else '做不了' if r['ok'] is None else '没过'} | {cell(r['info'])} |\n" for r in RES), encoding="utf-8")

def step(no, fn, *a):
    """一项出错不耽误下一项"""
    print(f"\n===== {no} =====", time.strftime("%H:%M:%S"))
    try: return fn(*a)
    except Exception as e:
        traceback.print_exc()
        try: shot(f"{no}-出错-{fn.__name__}")
        except Exception: pass
        ok(no, "脚本走到一半出错", False, f"{type(e).__name__}: {e}")

def finish():
    save()
    bad = [r for r in RES if r["ok"] is False]
    print(f"\n一共 {len(RES)} 条，没过 {len(bad)} 条，做不了 {sum(r['ok'] is None for r in RES)} 条")
    for r in bad: print("✗✗", r["no"], r["name"], "|", r["info"][:300])

# ---------------- 屏幕、鼠标、键盘 ----------------
def grab():
    if WIN: return ImageGrab.grab().convert("RGB")
    f = "/tmp/grab.png"; subprocess.run(["scrot", "-o", "-z", f], check=True); return Image.open(f).convert("RGB")

def shot(name, im=None):
    im = im or grab(); im.save(OUT / (re.sub(r"[^\w.()-]+", "_", name) + ".png")); return im

def xdo(*a): subprocess.run(["xdotool", *map(str, a)], check=True)
def move(x, y, dur=0.12):
    if WIN: pyautogui.moveTo(x, y, duration=dur)
    else:  # 人手移动会连着来几次；一步跳到位时 WebKitGTK 只给网页一个「进来」、没有「移动」，菜单不展开
        for d in (6, 3, 0): xdo("mousemove", max(0, int(x) - d), max(0, int(y) - d // 3)); time.sleep(0.02)
        time.sleep(0.03)
def down(): pyautogui.mouseDown() if WIN else xdo("mousedown", 1)
def up(): pyautogui.mouseUp() if WIN else xdo("mouseup", 1)
KEYS = {"space": ("space", "space"), "left": ("left", "Left"), "right": ("right", "Right"), "up": ("up", "Up"), "down": ("down", "Down"), "esc": ("esc", "Escape"), "enter": ("enter", "Return"),
        "delete": ("delete", "Delete"), ",": (",", "comma"), ".": (".", "period"), "[": ("[", "bracketleft"), "]": ("]", "bracketright"), "?": (None, "question")}
def key(k, n=1, gap=0.15):
    for _ in range(n):
        if WIN:
            if k == "?": pyautogui.hotkey("shift", "/")
            elif "+" in k: pyautogui.hotkey(*k.split("+"))
            else: pyautogui.press(KEYS.get(k, (k,))[0])
        else: xdo("key", "--clearmodifiers", "+".join(KEYS.get(p, (0, p))[1] for p in k.split("+")))
        time.sleep(gap)
def typ(s):
    if WIN: pyautogui.typewrite(s, interval=0.012)
    else: xdo("type", "--clearmodifiers", "--delay", 12, s)

# ---------------- Captae ----------------
HELP = r"""
window.__q = (sel, text, scope) => { const re = text ? new RegExp(text, 'i') : null;
  const root = scope ? [...document.querySelectorAll(scope)].filter(e => e.getClientRects().length).pop() : document; if (!root) return [];
  return [...root.querySelectorAll(sel)].filter(e => { const r = e.getBoundingClientRect(); if (!r.width || !r.height || getComputedStyle(e).visibility === 'hidden') return false;
    return !re || re.test((e.innerText || '').trim()) || re.test(e.getAttribute('aria-label') || '') || re.test(e.title || ''); }); };
window.__r = (sel, text, scope, i) => { const l = __q(sel, text, scope), e = l[i < 0 ? l.length + i : i || 0]; if (!e) return null;
  let r = e.getBoundingClientRect(); if (r.top < 0 || r.bottom > innerHeight) { e.scrollIntoView({ block: 'center' }); r = e.getBoundingClientRect(); }
  return { x: r.x, y: r.y, w: r.width, h: r.height, sx: screenX, sy: screenY, dpr: devicePixelRatio, text: (e.innerText || e.getAttribute('aria-label') || '').trim().slice(0, 200), dis: !!e.disabled || e.getAttribute('aria-disabled') === 'true' }; };
window.__pl = () => { const p = [...document.querySelectorAll('.pl')].pop();
  if (!p) { /* Windows、Linux 的小预览是系统的 <video controls>（Detail.tsx 的 LegacyPreview），没有 Captae 自己的控制条 */ const m = document.querySelector('.lib-preview video, .lib-preview audio'), bad = document.querySelector('.lib-unplayable'); if (!m && !bad) return null;
    return { size: 'mini', sys: true, status: bad ? 'cant' : m.readyState >= 2 ? 'ready' : 'loading', cant: bad && bad.innerText, paused: m && m.paused, btn: [], v: m && { t: m.currentTime, dur: m.duration, rs: m.readyState, w: m.videoWidth, h: m.videoHeight, paused: m.paused, err: m.error && m.error.message, frames: m.getVideoPlaybackQuality ? m.getVideoPlaybackQuality().totalVideoFrames : null } }; }
  const v = p.querySelector('video,audio'), b = p.querySelector('.pl-bar'), d = p.dataset, q = s => p.querySelector(s);
  return { size: d.size, kind: d.kind, status: d.status, paused: d.paused != null, idle: d.idle != null, full: d.full != null, time: (q('.pl-time') || {}).innerText, speed: (q('.pl-speed') || {}).innerText, cant: (q('[data-cant]') || {}).innerText,
    bar: b ? +getComputedStyle(b).opacity : null, vol: q('.pl-volbar') && +q('.pl-volbar').value, osd: q('.pl-osd') && q('.pl-osd').dataset.on != null ? q('.pl-osd').innerText : null, cap: (q('.pl-cap') || {}).innerText, tip: !!document.querySelector('[role=tooltip]'),
    btn: [...p.querySelectorAll('.pl-bar button')].map(x => x.getAttribute('aria-label') || x.innerText), v: v && { t: v.currentTime, dur: v.duration, rs: v.readyState, w: v.videoWidth, h: v.videoHeight, paused: v.paused, muted: v.muted, vol: v.volume, rate: v.playbackRate, err: v.error && v.error.message,
      frames: v.getVideoPlaybackQuality ? v.getVideoPlaybackQuality().totalVideoFrames : null }, win: [innerWidth, innerHeight, screenX, screenY, screen.width, screen.height] }; };
1"""

class App:
    n = 0; ws = None; sid = None; p = None; drv = None; exe = str(EXE)
    def start(self, env=None, tag="desktop"):
        self.n += 1; self.log = OUT / f"{tag}-{self.n}.log"
        e = dict(os.environ if env is None else env, CAPTAE_LOG="info")
        if WIN:
            e["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = "--remote-debugging-port=9222 --remote-allow-origins=*"
            self.p = subprocess.Popen([self.exe], env=e, stderr=open(self.log, "wb"))
            url = None
            for _ in range(60):
                time.sleep(1)
                try: url = [x for x in json.load(urllib.request.urlopen("http://127.0.0.1:9222/json", timeout=2)) if x["type"] == "page"][0]["webSocketDebuggerUrl"]; break
                except Exception: pass
            assert url, "Captae 的窗口没有起来"
            self.ws = websocket.create_connection(url, timeout=60); self.i = 0
        else:
            e.update(TAURI_WEBVIEW_AUTOMATION="true", TAURI_AUTOMATION="true")
            self.drv = subprocess.Popen(["WebKitWebDriver", "--port=4444"], env=e, stdout=open(self.log, "wb"), stderr=subprocess.STDOUT); time.sleep(1.5)
            s = self.wd("POST", "/session", {"capabilities": {"alwaysMatch": {"webkitgtk:browserOptions": {"binary": self.exe, "args": []}}}})
            self.sid = s["sessionId"]
        self.wait("document.readyState === 'complete' && !!document.querySelector('.cp-nav')", 40, "主界面")
        time.sleep(1.5); self.js(HELP)
        if self.js("document.querySelector('[role=dialog],dialog[open]') ? 1 : 0"):
            for _ in range(3):
                if self.js("__q('button','^Skip$').length"): self.click("button", "^Skip$"); time.sleep(1)
        return self
    def wd(self, m, path, body=None):
        r = urllib.request.Request("http://127.0.0.1:4444" + path, method=m, data=None if body is None else json.dumps(body).encode(), headers={"Content-Type": "application/json"})
        try: return json.load(urllib.request.urlopen(r, timeout=90))["value"]
        except urllib.error.HTTPError as e: raise RuntimeError(e.read().decode()[:500])
    def raw(self, js):
        if not WIN: return self.wd("POST", f"/session/{self.sid}/execute/sync", {"script": "return (" + js + ")", "args": []})
        self.i += 1; self.ws.send(json.dumps({"id": self.i, "method": "Runtime.evaluate", "params": {"expression": js, "returnByValue": True, "awaitPromise": True}}))
        while True:
            m = json.loads(self.ws.recv())
            if m.get("id") == self.i:
                r = m.get("result", {})
                if "exceptionDetails" in r: raise RuntimeError(json.dumps(r["exceptionDetails"], ensure_ascii=False)[:400])
                return r.get("result", {}).get("value")
    def js(self, js):
        if js == HELP: return self.raw("(()=>{" + HELP.rstrip().rstrip("1") + "return 1})()")
        return self.raw(js)
    def wait(self, js, sec=15, what="", gap=0.25):
        end = time.time() + sec; err = None
        while time.time() < end:
            try:
                r = self.raw(js)
                if r: return r
            except Exception as e: err = e
            time.sleep(gap)
        raise TimeoutError(f"等了 {sec} 秒没等到：{what or js[:120]} {err or ''}")
    def rect(self, sel, text=None, scope=None, i=0, sec=8):
        a = ",".join(json.dumps(x) for x in (sel, text, scope, i))
        r = self.wait(f"__r({a})", sec, f"{sel} {text or ''}"); time.sleep(0.15)
        return self.raw(f"__r({a})") or r
    def xy(self, r, fx=.5, fy=.5): return r["sx"] + (r["x"] + r["w"] * fx) * r["dpr"], r["sy"] + (r["y"] + r["h"] * fy) * r["dpr"]
    def hover(self, sel, text=None, scope=None, i=0, sec=8, fx=.5, fy=.5):
        r = self.rect(sel, text, scope, i, sec); move(*self.xy(r, fx, fy)); return r
    def click(self, sel, text=None, scope=None, i=0, sec=8, fx=.5, fy=.5, n=1):
        r = self.hover(sel, text, scope, i, sec, fx, fy); time.sleep(0.08)
        for _ in range(n): down(); time.sleep(0.06); up(); time.sleep(0.06)
        time.sleep(0.25); return r
    def has(self, sel, text=None, scope=None): return self.js(f"__q({json.dumps(sel)},{json.dumps(text)},{json.dumps(scope)}).length")
    def pl(self): return self.js("__pl()") or {}
    def text(self, sel="body", n=1500): return self.js(f"((document.querySelector({json.dumps(sel)})||{{}}).innerText||'').slice(0,{n})")
    def nav(self, name): self.click(".cp-nav button, .cp-nav a", f"^{name}"); time.sleep(0.6)
    def alive(self):
        return bool(sh('tasklist /fi "imagename eq captae-desktop.exe" /nh')[1].count("captae-desktop.exe")) if WIN else sh("pgrep -f '[c]aptae-desktop'")[0] == 0
    def quit(self):
        """按窗口上的关闭按钮，看程序是不是真的退出"""
        move(5, 5)
        if self.has("button", "^(Close|关闭)$", ".cp-titlebar"): self.click("button", "^(Close|关闭)$", ".cp-titlebar")
        else: key("alt+f4" if WIN else "alt+F4")
        gone = False
        for _ in range(24):
            if not self.alive(): gone = True; break
            time.sleep(0.5)
        if not gone: print("窗口关了程序没退出，直接结束它"); sh("taskkill /f /im captae-desktop.exe" if WIN else "pkill -f captae-desktop"); time.sleep(1)
        try: self.ws and self.ws.close()
        except Exception: pass
        if self.drv: self.drv.terminate(); self.drv.wait(10)
        self.ws = self.sid = self.drv = None; time.sleep(1); return gone

    # ---- 下载 ----
    def jobs(self): return self.js("[...document.querySelectorAll('.cp-job[data-id]')].map(e=>e.dataset.id)") or []
    def tabs(self):
        """下载页三个页签上的数字：完成的、失败的任务各自挪到自己的页签，「进行中」里就没有了"""
        t = self.js("(__q('.cp-topbar')[0]||{}).innerText") or ""
        n = lambda w: int((re.search(w + r"\s*(?:" + w + r")?\s*(\d+)", t) or [0, 0])[1])
        return n("Completed"), n("Failed")
    def tab(self, name): self.click(".cp-topbar button, .cp-topbar [role=radio], .cp-topbar label", f"^{name}"); time.sleep(0.5)
    def paste(self, url):
        self.nav("Downloads"); self.before = self.tabs()
        self.click('.cp-composer input[aria-label="Link"]'); key("ctrl+a"); typ(url); time.sleep(0.4)
        got = self.js("document.querySelector('.cp-composer input').value")
        if got != url: print("输入框里的字不一样，直接填：", got); self.js(f"(()=>{{const i=document.querySelector('.cp-composer input');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(i,{json.dumps(url)});i.dispatchEvent(new Event('input',{{bubbles:true}}));return 1}})()")
        key("enter")
    def job(self, jid): return self.js(f"(()=>{{const e=document.querySelector('.cp-job[data-id=\"'+{json.dumps(jid)}+'\"]');return e&&e.innerText.slice(0,900)}})()") or ""
    def get(self, url, sec=120):
        """粘链接、下完。返回 (成没成, 任务行上的字, 秒数)"""
        t = time.time(); self.paste(url); self.last = None; seen = ""
        while time.time() - t < sec:
            c, f = self.tabs()
            if c > self.before[0] or f > self.before[1]:
                good = c > self.before[0]; self.tab("Completed" if good else "Failed"); j = self.jobs(); self.last = j[0] if j else None
                return good, self.job(self.last) if j else "", round(time.time() - t, 1)
            j = self.jobs(); seen = self.job(j[0]) if j else seen
            if self.has(".cp-pickfoot button", "^Download"): self.click(".cp-pickfoot button", "^Download")
            time.sleep(0.4)
        shot("没下完"); return False, "没等到下完：" + (seen or self.text("main", 500)), round(time.time() - t, 1)

    # ---- 素材库 ----
    def open(self, title):
        self.nav("Library"); self.click(".lib-tile", title); time.sleep(0.8)
    def small(self, title):
        """右边的小预览：先是封面和两个圆按钮，点了播放才有播放器"""
        self.open(title)
        if not self.pl(): self.click(".lib-preview .lib-play:not(.lib-bigbtn)")
        return self.wait("(p=>p&&['ready','cant'].includes(p.status)&&p)(__pl())", 14, "小预览能放")
    def big(self, title):
        self.open(title)
        if self.has(".lib-preview .lib-bigbtn"): self.click(".lib-preview .lib-bigbtn")
        else: move(*self.xy(self.rect(".pl-stage"))); self.click(".pl-bar button", "^Expand$")
        return self.wait("(p=>p&&p.size==='big'&&p.status==='ready'&&p)(__pl())", 14, "放大页")

def serve(app_ff=None):
    """做测试素材（一两分钟）、起本机测试网站"""
    print(kit("prep", app_ff or FF, T, timeout=600)[-900:])
    subprocess.Popen([sys.executable, "-I", KIT, "serve", str(T)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(40):
        try: return urllib.request.urlopen(SITE, timeout=2).status
        except Exception: time.sleep(0.5)
    raise RuntimeError("测试网站没起来")

# ---------------- 看画面 ----------------
REF = {}
def ref(video, t):
    k = (str(video), round(t, 2))
    if k not in REF:
        f = OUT.parent / "ref.png"; subprocess.run([str(FF), "-v", "error", "-y", "-ss", str(t), "-i", str(video), "-frames:v", "1", str(f)], check=True); REF[k] = Image.open(f).convert("RGB").resize((640, 360)).copy()
    return REF[k]
def diff(a, b):
    from PIL import ImageChops, ImageStat
    return round(sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) / 3, 1)
def flat(im):
    from PIL import ImageStat
    s = ImageStat.Stat(im.convert("L")); return round(s.mean[0], 1), round(s.stddev[0], 1)
def picture(app, im=None):
    """屏幕上视频那一块（按片子的宽高比去掉黑边），缩到 640x360"""
    r = app.js("(()=>{const v=document.querySelector('.pl video')||document.querySelector('.lib-preview video'),b=v.getBoundingClientRect(),k=Math.min(b.width/v.videoWidth,b.height/v.videoHeight),w=v.videoWidth*k,h=v.videoHeight*k;return [screenX+b.x+(b.width-w)/2,screenY+b.y+(b.height-h)/2,w,h]})()")
    return (im or grab()).crop((round(r[0]), round(r[1]), round(r[0] + r[2]), round(r[1] + r[3]))).resize((640, 360))
DIGITS = (384, 128, 576, 232)
def second(app, video, im=None):
    """long.mp4 画面中间的数字和标准帧比：返回 (画面上是第几秒, 和那一帧差多少, 播放器说是第几秒)"""
    t = app.pl()["v"]["t"]; p = picture(app, im).crop(DIGITS)
    c = sorted({max(0, int(t) + d) for d in (-3, -2, -1, 0, 1, 2, 3)} | {0, 200})
    best = min((diff(p, ref(video, s + 0.5).crop(DIGITS)), s) for s in c)
    return best[1], best[0], round(t, 2)
