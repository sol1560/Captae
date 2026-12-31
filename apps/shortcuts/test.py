#!/usr/bin/env python3
"""照着生成出来的 plist 一个动作一个动作执行，核对逻辑（不用 iPhone）。

  python3 apps/shortcuts/test.py                    不联网的：配对码的例子、分享文字里取链接
  python3 apps/shortcuts/test.py run <名字> <链接>    用真链接跑一个（联网；「照片」换成 --out 目录）
  python3 apps/shortcuts/test.py pair <服务器地址>    连一台真服务器，会停下来等你在网页上点「允许」

这里只是照系统的行为写的一份，能查出写错的参数名、正则、取值路径；系统自己的脾气（权限、格式转换）还是要在真机上看。
"""
import argparse
import base64
import hashlib
import json
import plistlib
import random
import re
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402

AGENT = "Shortcuts/3000 CFNetwork/1568 Darwin/24.0.0"


class Exit(Exception):
    pass


def as_text(v):
    if v is None:
        return ""
    if isinstance(v, bytes):
        return v.decode("utf-8", "replace")
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (dict,)):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return "\n".join(as_text(x) for x in v)
    return str(v)


class Run:
    def __init__(self, data, given="", out=None, files=None, on_open=None):
        self.acts = plistlib.loads(data)["WFWorkflowActions"]
        self.given, self.out, self.files = given, out, files if files is not None else {}
        self.on_open, self.vars, self.res, self.log, self.saved = on_open, {}, {}, [], []

    # ---- 参数
    def att(self, a):
        t = a["Type"]
        if t == "ExtensionInput":
            return self.given
        if t == "Variable":
            return self.vars.get(a["VariableName"])
        return self.res.get(a["OutputUUID"])

    def val(self, p):
        if not isinstance(p, dict):
            return p
        k = p.get("WFSerializationType")
        if k == "WFTextTokenAttachment":
            return self.att(p["Value"])
        if k == "WFDictionaryFieldValue":
            return {self.val(i["WFKey"]): self.val(i["WFValue"]) for i in p["Value"]["WFDictionaryFieldValueItems"]}
        if k == "WFTextTokenString":
            s = p["Value"]["string"].encode("utf-16-le")
            for r, a in sorted(p["Value"]["attachmentsByRange"].items(), key=lambda x: -int(x[0][1:].split(",")[0])):
                i = int(r[1:].split(",")[0]) * 2
                assert s[i:i + 2].decode("utf-16-le") == "\ufffc", "变量的位置不对"
                s = s[:i] + as_text(self.att(a)).encode("utf-16-le") + s[i + 2:]
            return s.decode("utf-16-le")
        if p.get("Type") == "Variable":
            return self.val(p["Variable"])
        return p

    def block(self, i):
        """第 i 个动作开头的那一组：（否则在哪，结束在哪）"""
        g, els = self.acts[i]["WFWorkflowActionParameters"]["GroupingIdentifier"], None
        for j in range(i + 1, len(self.acts)):
            q = self.acts[j]["WFWorkflowActionParameters"]
            if q.get("GroupingIdentifier") == g:
                if q["WFControlFlowMode"] == 1:
                    els = j
                elif q["WFControlFlowMode"] == 2:
                    return els, j
        raise AssertionError("没有结束")

    def go(self):
        try:
            self.span(0, len(self.acts))
        except Exit:
            pass
        return self

    def span(self, i, end):
        while i < end:
            a = self.acts[i]
            k, p = a["WFWorkflowActionIdentifier"].removeprefix("is.workflow.actions."), a["WFWorkflowActionParameters"]
            if k == "conditional":
                els, fin = self.block(i)
                v, c, w = self.val(p["WFInput"]), p["WFCondition"], p.get("WFConditionalActionString")
                t = as_text(v)
                yes = {build.IS: t == w, build.HAS: t != "", build.NONE: t == ""}[c]
                if yes:
                    self.span(i + 1, els if els is not None else fin)
                elif els is not None:
                    self.span(els + 1, fin)
                i = fin + 1
                continue
            if k in ("repeat.each", "repeat.count"):
                _, fin = self.block(i)
                v = range(p["WFRepeatCount"]) if k == "repeat.count" else self.val(p["WFInput"])
                for x in v if isinstance(v, (list, range)) else [] if v in (None, "") else [v]:
                    self.vars["Repeat Item"] = x
                    self.span(i + 1, fin)
                i = fin + 1
                continue
            self.res[p["UUID"]] = self.act(k, p)
            i += 1

    def http(self, url, method="GET", headers=None, body=None):
        q = urllib.request.Request(url, method=method, headers={"User-Agent": AGENT, **(headers or {})}, data=body)
        if body is not None:
            q.add_header("Content-Type", "application/json")
        try:
            r = urllib.request.urlopen(q, timeout=60)
            return r.read(), r.url
        except urllib.error.HTTPError as e:
            return e.read(), e.url

    def act(self, k, p):
        v = lambda n: self.val(p.get(n))  # noqa: E731
        if k == "comment":
            return None
        if k == "gettext":
            return v("WFTextActionText")
        if k == "setvariable":
            self.vars[p["WFVariableName"]] = v("WFInput")
            return None
        if k == "text.match":
            return [Match(m) for m in re.finditer(p["WFMatchTextPattern"], v("text"), re.I)]
        if k == "text.match.getgroup":
            return [m.groups[p["WFGroupIndex"] - 1] for m in v("matches") or []]
        if k == "text.replace":
            return re.sub(p["WFReplaceTextFind"], p["WFReplaceTextReplace"].replace("$1", r"\g<1>"), v("WFInput"))
        if k == "getitemfromlist":
            x = v("WFInput")
            x = x if isinstance(x, list) else [] if x in (None, "") else [x]
            n = int(v("WFItemIndex")) - 1 if p["WFItemSpecifier"] == "Item At Index" else 0
            return x[n] if n < len(x) else None
        if k == "getvalueforkey":
            x = v("WFInput")
            for part in v("WFDictionaryKey").split("."):
                x = x.get(part) if isinstance(x, dict) else None
            return x
        if k == "detect.dictionary":
            t = as_text(v("WFInput"))
            return json.loads(t) if t.strip() else None
        if k == "setitemname":
            return v("WFInput")
        if k == "detect.text":
            return as_text(v("WFInput"))
        if k == "downloadurl":
            j = v("WFJSONValues")
            return self.http(v("WFURL"), p["WFHTTPMethod"], v("WFHTTPHeaders"), None if j is None else json.dumps(j).encode())[0]
        if k == "url.expand":
            return self.http(v("URL"))[1]
        if k == "text.combine":
            return "\n".join(as_text(x) for x in v("text") or [])
        if k == "image.convert":
            return v("WFInput")
        if k == "count":
            return len(v("Input") or [])
        if k == "savetocameraroll":
            self.saved.append(v("WFInput"))
            if self.out:
                with open(Path(self.out) / f"{len(self.saved):02d}.bin", "xb") as f:  # 有同名的就报错，不盖掉上一次的
                    f.write(self.saved[-1])
            return None
        if k in ("alert", "notification", "showresult"):
            t = p.get("WFAlertActionTitle") or p.get("WFNotificationActionTitle") or ""
            self.log.append((k, t, v("WFAlertActionMessage") or v("WFNotificationActionBody") or v("Text")))
            return None
        if k == "exit":
            raise Exit
        if k == "ask":
            return self.given_server
        if k == "number.random":
            return random.randint(int(p["WFRandomNumberMinimum"]), int(p["WFRandomNumberMaximum"]))
        if k == "hash":
            return hashlib.sha256(v("WFInput").encode()).hexdigest()
        if k == "text.changecase":
            return v("text").lower()
        if k == "openurl":
            self.on_open(self, v("WFInput"))
            return None
        if k == "delay":
            time.sleep(p["WFDelayTime"])
            return None
        if k == "documentpicker.open":
            return self.files.get(p["WFGetFilePath"])
        if k == "documentpicker.save":
            self.files[p["WFFileDestinationPath"]] = as_text(v("WFInput"))
            return None
        raise AssertionError(f"不认识的动作：{k}")


class Match(str):
    def __new__(cls, m):
        o = super().__new__(cls, m.group(0))
        o.groups = m.groups()
        return o


def offline():
    # 编号、变量引用都对得上：引用的结果一定在前面出现过
    for slug, make in build.ALL:
        s = make()
        seen = set()
        for a in s.actions:
            p = a["WFWorkflowActionParameters"]
            for u in re.findall(r"'OutputUUID': '([^']+)'", repr(p)):
                assert u in seen, (slug, a)
            assert p["UUID"] not in seen
            seen.add(p["UUID"])
    print("引用  通过")

    for given, want in [
        ("7.43 复制打开抖音，看看【某某的作品】 https://v.douyin.com/iRNBho6u/ 05/23 aNW:/", "https://v.douyin.com/iRNBho6u/"),
        ("http://xhslink.com/a/AbCdEf，复制本条信息，打开【小红书】App查看精彩内容！", "http://xhslink.com/a/AbCdEf"),
        ("【标题-哔哩哔哩】 https://b23.tv/abc123", "https://b23.tv/abc123"),
        ("没有链接", None),
    ]:
        r = Run(build.to_photos().plist(), given)
        r.http = lambda *a, **k: (_ for _ in ()).throw(Exit())
        r.go()
        assert (r.vars["链接"] or None) == want, (given, r.vars)
    print("取链接  通过")

    for link, want in [
        ("https://v.douyin.com/iRNBho6u/", "douyin"), ("https://www.iesdouyin.com/share/video/1/", "douyin"), ("http://xhslink.com/a/AbC", "xhslink"),
        ("https://www.xiaohongshu.com/explore/1?a=b", "xiaohongshu"), ("https://b23.tv/BV1GJ411x7h7", "b23"), ("https://bilibili.com", "bilibili"),
        ("https://example.com/?next=xiaohongshu.com", None), ("https://notdouyin.com/", None), ("https://douyin.com.example.com/", None), ("https://douyin.com@example.com/", None),
    ]:
        m = re.search(build.SITE, link, re.I)
        assert (m and m[1]) == want, link
    print("认网站  通过")

    # 挑战值、配对码：和服务器（ext.rs）自己算的比
    for _ in range(20):
        r = Run(build.to_server().plist(), "https://example.com/v")
        r.given_server = "https://captae.example.com/some/path"
        r.http = lambda url, *a, **k: (b'{"owned":true}' if url.endswith("/auth/state") else b"", url)
        r.on_open = lambda r, url: (_ for _ in ()).throw(Exit())
        r.go()
        c = base64.urlsafe_b64encode(hashlib.sha256(r.vars["验证值"].encode()).digest()).decode().rstrip("=")
        assert r.vars["挑战值"] == c, (r.vars["挑战值"], c)
        d = hashlib.sha256(f"captae-pair-v1:{c}".encode()).digest()
        code = "".join(build.PAIR[b & 31] for b in d[:6])
        assert r.vars["配对码"] == f"{code[:3]}-{code[3:]}"
    # ext.rs 里的例子
    d = hashlib.sha256(b"captae-pair-v1:47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU").digest()
    assert "".join(build.PAIR[b & 31] for b in d[:6]) == "PLQQVE"
    print("配对码  通过")


def main():
    a = argparse.ArgumentParser()
    a.add_argument("what", nargs="?", default="offline")
    a.add_argument("rest", nargs="*")
    a.add_argument("--out")
    o = a.parse_args()
    if o.what == "offline":
        return offline()
    if o.what == "run":
        out = o.out or tempfile.mkdtemp(prefix="captae-shortcut-")
        Path(out).mkdir(parents=True, exist_ok=True)
        r = Run(dict(build.ALL)[o.rest[0]]().plist(), o.rest[1], out).go()
        print(r.log, [len(x) for x in r.saved], out)
        return None
    if o.what == "pair":
        r = Run(build.to_server().plist(), o.rest[1] if len(o.rest) > 1 else "https://example.com/v.mp4")
        r.given_server = o.rest[0]
        r.on_open = lambda r, url: input(f"打开 {url}\n配对码 {r.vars['配对码']}，点了「允许」以后按回车")
        r.go()
        print(r.log)
        print(Run(build.server_jobs().plist(), files=r.files).go().log)
        return None
    sys.exit("用法见文件开头")


if __name__ == "__main__":
    main()
