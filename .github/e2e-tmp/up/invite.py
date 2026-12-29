# 入群邀请（只在中文界面）：给 update.py、fresh.py 共用。真的程序、真的读公开仓库里的群信息
from lib import *
import lib
def set_lang(code):
    f = DATA / "settings.json"; print("设置文件", f, f.exists())
    s = json.loads(f.read_text(encoding="utf-8")) if f.exists() else {}; s["language"] = code; f.write_text(json.dumps(s, ensure_ascii=False, indent=2), encoding="utf-8")
DLG = "加入 Captae 用户交流群"
def invite(A, no="Z"):
    """程序已经退出、引导已经看过。切成中文 → 弹一次，两个群都在 → 关掉再打开不弹 → 设置里还能打开"""
    set_lang("zh-CN"); A.start(tag="zh")
    try: A.wait("!!document.querySelector('.cp-comm')", 20, "入群邀请"); up = True
    except TimeoutError: up = False
    time.sleep(1); shot(f"{no}-中文-邀请"); t = A.text("[role=dialog],dialog[open]", 900)
    ok(no, "切成中文后打开，弹出入群邀请", up and DLG in t, t)
    ok(no, "微信群、QQ 群的二维码都在，写着有效期和群号", A.js("document.querySelectorAll('.cp-comm .qr svg').length") == 2 and "1 月 2 日前有效" in t and "875085064" in t, t)
    A.click("[role=dialog] button,dialog[open] button", "^知道了$"); time.sleep(.8); ok(no, "点「知道了」关掉", not A.has(".cp-comm"))
    A.click(".cp-side button", "^设置$"); time.sleep(1); A.click(".cp-set-row button", "^看二维码$"); time.sleep(2.5); shot(f"{no}-中文-从设置打开"); ok(no, "设置里还能打开", A.js("document.querySelectorAll('.cp-comm .qr svg').length") == 2)
    key("esc"); time.sleep(.6); key("esc"); time.sleep(.6); A.quit(); A.start(tag="zh2"); time.sleep(6); ok(no, "再打开一次不再弹", not A.has(".cp-comm") and A.has(".cp-nav button, .cp-nav a", "^下载") > 0, A.text(".cp-nav", 80)); A.quit()
