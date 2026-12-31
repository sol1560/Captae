#!/usr/bin/env python3
"""生成 Captae 的 iOS 快捷指令（未签名的 plist，放在 unsigned/）。

  python3 apps/shortcuts/build.py            生成
  python3 apps/shortcuts/build.py --check    只核对 unsigned/ 是不是最新的

快捷指令文件就是一份 plist：一串动作，每个动作一个标识和一份参数。这里不靠别的编译器，只用标准库。
iPhone 只认签过名的文件，签名要在登录了 iCloud 的 Mac 上：apps/shortcuts/sign.sh，产物在 dist/。
"""
import json
import plistlib
import re
import sys
import uuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE / "unsigned"
NS = uuid.UUID("5f0c2c1e-6f5b-4d0e-9a53-0c9a5e7f1a10")

UA = ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 "
      "(KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1")
# 只认 ASCII：分享文字里链接后面常常直接跟着中文（「…/a/AbCd，复制本条信息」）
LINK = r"https?://[A-Za-z0-9\-._~:/?#@!$&()*+,;=%]+"
CONFIG = "captae-server.json"  # iCloud 云盘的「快捷指令」文件夹里。不放子文件夹：文件夹还没有的时候，读文件那一步会直接报错

# 「如果」只用这三种：「包含」（99）在 macOS 15、26 上实测会报「有参数没填」，要看包不包含用 Shortcut.found
IS, HAS, NONE = 4, 100, 101


class Ref:
    """别处能引用的一个值：某个动作的结果，或者一个有名字的变量"""

    def __init__(self, att):
        self.att = att


def var(name):
    return Ref({"Type": "Variable", "VariableName": name})


INPUT = Ref({"Type": "ExtensionInput"})
ITEM = var("Repeat Item")


def text(fmt, **refs):
    """「{名字}」换成变量。位置按 UTF-16 算"""
    out, atts = "", {}
    for i, part in enumerate(re.split(r"\{\{(\w+)\}\}", fmt)):
        if i % 2:
            atts["{%d, 1}" % (len(out.encode("utf-16-le")) // 2)] = refs[part].att
            out += "\ufffc"
        else:
            out += part
    return {"Value": {"string": out, "attachmentsByRange": atts}, "WFSerializationType": "WFTextTokenString"}


def one(ref):
    return {"Value": ref.att, "WFSerializationType": "WFTextTokenAttachment"}


def fields(d):
    """字典参数（请求头、JSON 正文）"""
    items = [{"WFItemType": 0, "WFKey": text(k), "WFValue": v if isinstance(v, dict) else text(v)} for k, v in d.items()]
    return {"Value": {"WFDictionaryFieldValueItems": items}, "WFSerializationType": "WFDictionaryFieldValue"}


class Shortcut:
    def __init__(self, name, color, glyph, share=True):
        self.name, self.color, self.glyph, self.share = name, color, glyph, share
        self.actions, self.questions, self.ids = [], [], 0

    def id(self):
        """每个动作、每组「如果」一个编号；按顺序算出来的，重新生成时不变"""
        self.ids += 1
        return str(uuid.uuid5(NS, f"{self.name}/{self.ids}")).upper()

    def do(self, ident, out="结果", **params):
        u = self.id()
        self.actions.append({"WFWorkflowActionIdentifier": "is.workflow.actions." + ident, "WFWorkflowActionParameters": {**params, "UUID": u}})
        return Ref({"Type": "ActionOutput", "OutputUUID": u, "OutputName": out})

    def ask_on_import(self, key, question, default="", at=-1):
        """添加快捷指令时问一句，答案填进一个动作的参数，默认是刚加的那个"""
        self.questions.append({"Category": "Parameter", "ActionIndex": at % len(self.actions), "ParameterKey": key, "Text": question, "DefaultValue": default})

    # ---- 常用的
    def note(self, s):
        self.do("comment", WFCommentActionText=s)

    def text(self, fmt, **refs):
        return self.do("gettext", "文本", WFTextActionText=text(fmt, **refs))

    def set(self, name, ref):
        self.do("setvariable", WFVariableName=name, WFInput=one(ref))
        return var(name)

    def match(self, pattern, ref, group=None):
        """第一处匹配（或者它的第几个括号）；没有就是空的"""
        m = self.do("text.match", "匹配", WFMatchTextPattern=pattern, WFMatchTextCaseSensitive=False, text=text("{{x}}", x=ref))
        if group:
            m = self.do("text.match.getgroup", "括号", matches=one(m), WFGetGroupType="Group At Index", WFGroupIndex=group)
        return self.first(m)

    def replace(self, find, to, ref):
        return self.do("text.replace", "替换后", WFReplaceTextFind=find, WFReplaceTextReplace=to, WFReplaceTextRegularExpression=True,
                       WFReplaceTextCaseSensitive=True, WFInput=text("{{x}}", x=ref))

    def first(self, ref):
        return self.do("getitemfromlist", "第一项", WFInput=one(ref), WFItemSpecifier="First Item")

    def key(self, ref, path):
        return self.do("getvalueforkey", "值", WFInput=one(ref), WFDictionaryKey=path, WFGetDictionaryValueType="Value")

    def lookup(self, table, k):
        return self.do("getvalueforkey", "值", WFInput=one(table), WFDictionaryKey=text("{{k}}", k=k), WFGetDictionaryValueType="Value")

    def dictionary(self, ref):
        return self.do("detect.dictionary", "词典", WFInput=one(ref))

    def get(self, url, headers=None, **refs):
        p = {"WFURL": text(url, **refs), "WFHTTPMethod": "GET", "ShowHeaders": bool(headers)}
        if headers:
            p["WFHTTPHeaders"] = fields(headers)
        return self.do("downloadurl", "URL 的内容", **p)

    def post(self, url, body, headers=None, **refs):
        p = {"WFURL": text(url, **refs), "WFHTTPMethod": "POST", "ShowHeaders": True, "WFHTTPBodyType": "JSON", "WFJSONValues": fields(body)}
        if headers:
            p["WFHTTPHeaders"] = fields(headers)
        return self.do("downloadurl", "URL 的内容", **p)

    def source(self, ref):
        """网页的源代码。直接当文字用的话，系统会把 HTML 渲染成排好版的文字，脚本里的数据就没了；改名成 .txt 就按原样读"""
        f = self.do("setitemname", "改名后的项目", WFInput=one(ref), WFName="page.txt", WFDontIncludeFileExtension=True)
        return self.do("detect.text", "文本", WFInput=one(f))

    def when(self, ref, cond, value=None):
        return Block(self, ref, cond, value)

    def found(self, pattern, ref):
        """如果里面有……"""
        return self.when(self.match(pattern, ref), HAS)

    def each(self, ref):
        return Loop(self, "repeat.each", {"WFInput": one(ref)})

    def times(self, n):
        return Loop(self, "repeat.count", {"WFRepeatCount": n})

    def alert(self, title, body, cancel=False, **refs):
        self.do("alert", WFAlertActionTitle=title, WFAlertActionMessage=text(body, **refs), WFAlertActionCancelButtonShown=cancel)

    def notify(self, title, body, **refs):
        self.do("notification", WFNotificationActionTitle=title, WFNotificationActionBody=text(body, **refs), WFNotificationActionSound=False)

    def stop(self, title=None, body="", **refs):
        if title:
            self.alert(title, body, **refs)
        self.do("exit")

    def save(self, ref):
        self.do("savetocameraroll", WFInput=one(ref))

    def plist(self):
        p = {
            "WFWorkflowName": self.name,
            "WFWorkflowMinimumClientVersion": 900,
            "WFWorkflowMinimumClientVersionString": "900",
            "WFWorkflowClientVersion": "2607.0.3",
            "WFWorkflowIcon": {"WFWorkflowIconStartColor": self.color, "WFWorkflowIconGlyphNumber": self.glyph},
            "WFWorkflowImportQuestions": self.questions,
            "WFWorkflowTypes": ["ActionExtension"] if self.share else [],
            "WFWorkflowInputContentItemClasses": ["WFURLContentItem", "WFStringContentItem"] if self.share else [],
            "WFWorkflowOutputContentItemClasses": [],
            "WFWorkflowHasShortcutInputVariables": self.share,
            "WFWorkflowHasOutputFallback": False,
            "WFQuickActionSurfaces": [],
            "WFWorkflowActions": self.actions,
        }
        if self.share:  # 不是从分享菜单来的：用剪贴板里的
            p["WFWorkflowNoInputBehavior"] = {"Name": "WFWorkflowNoInputBehaviorGetClipboard", "Parameters": {}}
        return plistlib.dumps(p, fmt=plistlib.FMT_XML, sort_keys=True)


class Block:
    """如果 / 否则：with s.when(…) as b: …; b.otherwise(); …"""

    def __init__(self, s, ref, cond, value):
        self.s, self.g = s, s.id()
        self.p = {"WFInput": {"Type": "Variable", "Variable": one(ref)}, "WFCondition": cond}
        if value is not None:
            self.p["WFConditionalActionString"] = value

    def __enter__(self):
        self.s.do("conditional", GroupingIdentifier=self.g, WFControlFlowMode=0, **self.p)
        return self

    def otherwise(self):
        self.s.do("conditional", GroupingIdentifier=self.g, WFControlFlowMode=1)

    def __exit__(self, *_):
        self.s.do("conditional", GroupingIdentifier=self.g, WFControlFlowMode=2)


class Loop:
    def __init__(self, s, ident, p):
        self.s, self.ident, self.p, self.g = s, ident, p, s.id()

    def __enter__(self):
        self.s.do(self.ident, GroupingIdentifier=self.g, WFControlFlowMode=0, **self.p)

    def __exit__(self, *_):
        self.s.do(self.ident, GroupingIdentifier=self.g, WFControlFlowMode=2)


def take_link(s):
    """分享进来的（或者剪贴板里的）文字里的第一个链接"""
    link = s.set("链接", s.match(LINK, s.text("{{x}}", x=INPUT)))
    with s.when(link, NONE):
        s.stop("没有找到链接", "在 App 里点「分享」选这个快捷指令，或者先点「复制链接」再运行。")
    return link


# ------------------------------------------------------------------ 存到相册（不用装 Captae，不用服务器）

# 只看网址里的域名，不看后面的参数；iesdouyin.com 也是抖音
SITE = r"^https?://(?:[^/?#@]*\.)?(?:ies)?(douyin|xiaohongshu|xhslink|rednote|bilibili|b23)\.(?:com|cn|tv)(?=[:/?#]|$)"


def to_photos():
    s = Shortcut("Captae 存到相册", 463140863, 59693)
    s.note("抖音、小红书、哔哩哔哩的视频和图片，直接存进「照片」。\n只请求这几个网站自己的地址，不经过任何别的服务器。\nhttps://github.com/sol1560/Captae/tree/main/apps/shortcuts")
    link = take_link(s)
    site = s.match(SITE, link, 1)
    site = s.set("网站", s.replace("xiaohongshu|xhslink", "rednote", s.replace("b23", "bilibili", site)))
    ua = {"User-Agent": UA}

    with s.when(site, IS, "douyin"):
        s.set("地址", link)
        with s.found(r"v\.douyin\.com", link):
            s.set("地址", s.do("url.expand", "展开的 URL", URL=text("{{x}}", x=link)))
        vid = s.set("编号", s.match(r"(?<![0-9])[0-9]{18,19}(?![0-9])", var("地址")))
        with s.when(vid, NONE):
            s.stop("这个抖音链接存不了", "只认单条视频和图文，直播、主页、合集不行。")
        page = s.source(s.get("https://www.iesdouyin.com/share/video/{{x}}/", ua, x=vid))
        data = s.set("数据", s.match(r"window\._ROUTER_DATA\s*=\s*(\{[\s\S]*?\})\s*</script>", page, 1))
        with s.when(data, NONE):
            s.stop("抖音没给出内容", "过一会儿再试。一直这样的话，多半是抖音改了网页，来 GitHub 说一声。")
        post = s.set("作品", s.first(s.key(s.dictionary(data), "loaderData.video_(id)/page.videoInfoRes.item_list")))
        with s.when(post, NONE):
            s.stop("这条抖音看不了", "可能删了，或者作者没有公开。")
        uri = s.text("{{x}}", x=s.key(post, "video.play_addr.uri"))
        clip = s.set("视频编号", s.match(r"^v[0-9a-z]+$", uri))
        with s.when(clip, HAS) as b:
            s.save(s.get("https://aweme.snssdk.com/aweme/v1/play/?video_id={{x}}&ratio=1080p&line=0", ua, x=clip))
            s.notify("存好了", "抖音视频在「照片」里。")
            b.otherwise()
            images = s.set("图片", s.key(post, "images"))
            with s.when(s.text("{{x}}", x=s.key(s.first(images), "uri")), NONE):
                s.stop("这条抖音存不了", "没有读到视频，也没有读到图片。")
            with s.each(images):
                urls = s.do("text.combine", "合并后的文本", text=one(s.key(ITEM, "url_list")), WFTextSeparator="New Lines")
                s.set("图片地址", s.match(r"https\S+", urls))
                full = s.set("原尺寸", s.match(r"https\S+aweme-images\S+", urls))  # 前面可能排着一张缩小过的
                with s.when(full, HAS):
                    s.set("图片地址", full)
                s.save(s.do("image.convert", "转换后的图像", WFInput=one(s.get("{{x}}", ua, x=var("图片地址"))), WFImageFormat="JPEG", WFImageCompressionQuality=0.95, WFImagePreserveMetadata=True))
            n = s.do("count", "数目", Input=one(images), WFCountType="Items")
            s.notify("存好了", "抖音图文 {{n}} 张，在「照片」里。", n=n)
        s.stop()

    with s.when(site, IS, "rednote"):
        page = s.source(s.get("{{x}}", ua, x=link))
        data = s.match(r"window\.__INITIAL_STATE__\s*=\s*(\{[\s\S]*?\})\s*</script>", page, 1)
        note = s.set("笔记", s.key(s.dictionary(s.replace(r":\s*undefined", ":null", data)), "noteData.data.noteData"))
        kind = s.set("类型", s.text("{{x}}", x=s.key(note, "type")))
        with s.when(kind, NONE):
            s.stop("小红书没给出内容", "请在小红书 App 里点「分享」再「复制链接」，用那个链接；笔记删了或者要登录才能看的，存不了。")
        with s.when(kind, IS, "video") as b:
            stream = s.key(note, "video.media.stream")
            s.set("视频地址", s.text("{{x}}", x=s.key(s.first(s.key(stream, "h264")), "masterUrl")))
            with s.when(var("视频地址"), NONE):
                s.set("视频地址", s.text("{{x}}", x=s.key(s.first(s.key(stream, "h265")), "masterUrl")))
            s.save(s.get("{{x}}", ua, x=s.replace("^http:", "https:", var("视频地址"))))
            s.notify("存好了", "小红书视频在「照片」里。")
            b.otherwise()
            images = s.set("图片", s.key(note, "imageList"))
            with s.each(images):
                s.save(s.get("https://sns-img-qc.xhscdn.com/{{x}}?imageView2/2/format/jpg/q/95", ua, x=s.key(ITEM, "fileId")))
            n = s.do("count", "数目", Input=one(images), WFCountType="Items")
            s.notify("存好了", "小红书图文 {{n}} 张，在「照片」里。", n=n)
        s.stop()

    with s.when(site, IS, "bilibili"):
        s.set("地址", link)
        with s.found(r"b23\.tv", link):
            s.set("地址", s.do("url.expand", "展开的 URL", URL=text("{{x}}", x=link)))
        bv = s.set("编号", s.match("BV[0-9A-Za-z]{10}", var("地址")))
        with s.when(bv, NONE):
            s.stop("这个 B 站链接存不了", "只认普通视频（BV 号），番剧、直播、专栏不行。")
        s.set("第几个", s.match("[?&]p=([0-9]+)", var("地址"), 1))
        with s.when(var("第几个"), NONE):
            s.set("第几个", s.text("1"))
        parts = s.key(s.dictionary(s.get("https://api.bilibili.com/x/player/pagelist?bvid={{x}}", x=bv)), "data")
        part = s.do("getitemfromlist", "分 P", WFInput=one(parts), WFItemSpecifier="Item At Index", WFItemIndex=text("{{n}}", n=var("第几个")))
        cid = s.set("分 P 编号", s.text("{{x}}", x=s.key(part, "cid")))
        with s.when(cid, NONE):
            s.stop("这条 B 站视频看不了", "可能删了，或者要登录才能看。")
        play = s.get("https://api.bilibili.com/x/player/playurl?bvid={{b}}&cid={{c}}&qn=80&platform=html5&high_quality=1", b=bv, c=cid)
        url = s.set("视频地址", s.text("{{x}}", x=s.key(s.first(s.key(s.dictionary(play), "data.durl")), "url")))
        with s.when(url, NONE):
            s.stop("B 站没给出视频", "大会员、付费的视频这里存不了。")
        s.save(s.get("{{x}}", {"User-Agent": UA, "Referer": "https://www.bilibili.com/"}, x=url))
        s.notify("存好了", "B 站视频在「照片」里（720p 以内；要更清楚的用电脑上的 Captae）。")
        s.stop()

    s.alert("这个网站手机上存不了", "这里只认抖音、小红书、哔哩哔哩。别的网站用「发到 Mac 上的 Captae」或者「发到 Captae 服务器」。")
    return s


# ------------------------------------------------------------------ 自己部署的服务器

B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
PAIR = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"  # 和 crates/captae-server/src/ext.rs 的 PAIR_ALPHABET 是同一张


def hex_tables():
    """快捷指令算得出 SHA-256，但只给十六进制的文字。三个十六进制字符 abc 是 12 位，正好两个 base64 字符：
    前一个只看 ab，后一个只看 bc，所以查两张 256 项的表就行，不用做算术。配对码每个字节取低 5 位，也是一张表"""
    hi = {f"{i:02x}": B64[i >> 2] for i in range(256)}
    lo = {f"{i:02x}": B64[i & 63] for i in range(256)}
    pair = {f"{i:02x}": PAIR[i & 31] for i in range(256)}
    # 大小写都认：不靠系统给的是哪一种
    return [json.dumps({**t, **{k.upper(): v for k, v in t.items()}}, separators=(",", ":")) for t in (hi, lo, pair)]


def sha256(s, fmt, **refs):
    """十六进制的文字。输入要是「文本」动作的结果：直接把带变量的文字放进参数里，系统算出来是空的（macOS 26 实测）"""
    return s.text("{{x}}", x=s.do("hash", "哈希值", WFHashType="SHA256", WFInput=one(s.text(fmt, **refs))))


def read_config(s):
    f = s.do("documentpicker.open", "文件", WFGetFilePath=CONFIG, WFFileErrorIfNotFound=False, WFShowFilePicker=False)
    raw = s.text("{{x}}", x=f)
    s.set("服务器", s.match(r'"url":"([^"]+)"', raw, 1))
    s.set("令牌", s.match(r"cpd_[0-9A-Za-z_-]+", raw))
    return var("服务器"), var("令牌")


def pair(s):
    """和浏览器插件连服务器是同一套（ext.rs、extension/lib/server.js）：自己生成验证值，打开批准页，主人核对配对码、点「允许」，再拿验证值换令牌"""
    a = s.do("ask", "请求输入", WFAskActionPrompt="你的 Captae 服务器的地址（https:// 开头）", WFInputType="URL", WFAskActionDefaultAnswer="https://")
    base = s.set("服务器", s.match(r"^https?://[^/?#\s]+", s.text("{{x}}", x=a)))
    with s.when(base, NONE):
        s.stop("地址不对", "要写完整，比如 https://captae.example.com")
    with s.when(s.match("^http://", base), HAS):
        s.alert("这个地址没有加密", "http:// 传的东西同一个网络里的人看得到，包括连上以后的令牌。只在自己家的网络里这样用，在外面要用 https://。", cancel=True)
    state = s.text("{{x}}", x=s.get("{{b}}/auth/state", b=base))
    with s.when(s.match(r'"owned":\s*true', state), NONE):
        s.stop("连不上", "这个地址上没有找到 Captae 服务器，或者它还没有设置好。先用浏览器打开一次看看。")
    nums = [s.do("number.random", "随机数", WFRandomNumberMinimum="100000000", WFRandomNumberMaximum="999999999") for _ in range(6)]
    verifier = s.set("验证值", sha256(s, "".join("{{n%d}}" % i for i in range(6)), **{f"n{i}": n for i, n in enumerate(nums)}))
    hi, lo, code = (s.dictionary(s.text(t)) for t in hex_tables())
    s.set("挑战值", s.text(""))
    digest = sha256(s, "{{v}}", v=verifier)
    groups = s.do("text.match", "匹配", WFMatchTextPattern="[0-9a-f]{3}", WFMatchTextCaseSensitive=False, text=text("{{d}}00", d=digest))
    with s.each(groups):
        x = s.lookup(hi, s.replace(".$", "", ITEM))
        y = s.lookup(lo, s.replace("^.", "", ITEM))
        s.set("挑战值", s.text("{{o}}{{x}}{{y}}", o=var("挑战值"), x=x, y=y))
    challenge = s.set("挑战值", s.match("^[0-9A-Za-z_-]{43}", var("挑战值")))
    with s.when(challenge, NONE):
        s.stop("没有算出配对码", "这个系统版本上算不了 SHA-256，来 GitHub 说一声：系统版本是多少。")
    s.set("配对码", s.text(""))
    bytes6 = s.do("text.match", "匹配", WFMatchTextPattern="[0-9a-f]{2}", WFMatchTextCaseSensitive=False,
                  text=text("{{x}}", x=s.match("^.{12}", sha256(s, "captae-pair-v1:{{c}}", c=challenge))))
    with s.each(bytes6):
        s.set("配对码", s.text("{{o}}{{x}}", o=var("配对码"), x=s.lookup(code, s.text("{{x}}", x=ITEM))))
    shown = s.set("配对码", s.replace("^(...)", "$1-", var("配对码")))
    s.alert("配对码", "{{c}}\n\n接下来打开服务器的网页。登录以后核对网页上的配对码，和这个一样再点「允许」，然后回到这里。", cancel=True, c=shown)
    s.do("openurl", WFInput=text("{{b}}/connect?challenge={{c}}&browser=iOS%20%E5%BF%AB%E6%8D%B7%E6%8C%87%E4%BB%A4&os=iPhone&version=1", b=base, c=challenge))
    s.alert("在网页上点了「允许」吗？", "配对码 {{c}}\n\n点了以后按「好」。", cancel=True, c=shown)
    s.set("令牌", s.text(""))
    with s.times(5):
        with s.when(s.match("^cpd_", var("令牌")), NONE):
            r = s.text("{{x}}", x=s.post("{{b}}/ext/v1/token", {"verifier": text("{{v}}", v=verifier)}, b=base))
            with s.found("DENIED", r):
                s.stop("没有连上", "你在网页上点了「不允许」。")
            s.set("令牌", s.match("cpd_[0-9A-Za-z_-]+", r))
            with s.when(var("令牌"), NONE):
                s.do("delay", WFDelayTime=2)
    with s.when(var("令牌"), NONE):
        s.stop("没有连上", "服务器说还没有允许。再运行一次，在网页上点「允许」以后再回来。")
    conf = s.text('{"url":"{{b}}","token":"{{t}}"}', b=base, t=var("令牌"))
    f = s.do("setitemname", "改名后的项目", WFInput=one(conf), WFName="captae-server.json", WFDontIncludeFileExtension=True)
    s.do("documentpicker.save", "存储的文件", WFInput=one(f), WFAskWhereToSave=False, WFFileDestinationPath=CONFIG, WFSaveFileOverwrite=True)


def check_revoked(s, base, token):
    """没办成的时候问一句令牌还认不认（快捷指令看不到状态码，只看得到正文）"""
    me = s.text("{{x}}", x=s.get("{{b}}/ext/v1/me", {"Authorization": text("Bearer {{t}}", t=token)}, b=base))
    with s.when(s.match(r'"scope":', me), NONE):
        s.stop("服务器不认这个快捷指令了", "多半是在服务器上撤销了。删掉 iCloud 云盘「快捷指令 › captae-server.json」，再运行「发到 Captae 服务器」重新连接。\n\n{{m}}", m=me)


def to_server():
    s = Shortcut("发到 Captae 服务器", 946986751, 59722)
    s.note("把链接交给你自己部署的 Captae（网页版）下载。\n第一次运行会让你填服务器的地址、在网页上点「允许」；要换一台，删掉 iCloud 云盘「快捷指令 › captae-server.json」再运行。")
    base, token = read_config(s)
    with s.when(token, NONE):
        pair(s)
        s.notify("连上了", "以后在 App 里点「分享」就能把链接交给服务器。")
    link = take_link(s)
    r = s.set("回应", s.text("{{x}}", x=s.post("{{b}}/ext/v1/add", {"url": text("{{u}}", u=link)}, {"Authorization": text("Bearer {{t}}", t=token)}, b=base, u=link)))
    with s.found(r'"id":\s*[0-9]+', r) as b:
        s.notify("交给服务器了", "{{u}}", u=link)
        b.otherwise()
        check_revoked(s, base, token)
        s.alert("服务器没有收下", "{{r}}", r=r)
    return s


def server_jobs():
    s = Shortcut("Captae 服务器进度", 946986751, 59445, share=False)
    s.note("看用「发到 Captae 服务器」和浏览器插件交给服务器的任务下到哪了。先运行过一次「发到 Captae 服务器」才能用。")
    base, token = read_config(s)
    with s.when(token, NONE):
        s.stop("还没有连服务器", "先运行一次「发到 Captae 服务器」。")
    r = s.set("回应", s.text("{{x}}", x=s.post("{{b}}/ext/v1/jobs", {"all": "1"}, {"Authorization": text("Bearer {{t}}", t=token)}, b=base)))
    with s.when(s.match(r'"state":', r), NONE):
        check_revoked(s, base, token)
        s.stop("没有任务", "服务器上现在没有从手机或者插件交过去的下载。")
    names = s.dictionary(s.text(json.dumps({"queue": "排队", "run": "正在下载", "pause": "等你处理", "done": "下好了", "failed": "没下成"}, ensure_ascii=False)))
    s.set("清单", s.text(""))
    jobs = s.key(s.dictionary(s.text('{"jobs":{{r}}}', r=r)), "jobs")
    with s.each(jobs):
        state = s.lookup(names, s.text("{{x}}", x=s.key(ITEM, "state")))
        s.set("清单", s.text("{{o}}{{s}} · {{t}}\n", o=var("清单"), s=state, t=s.key(ITEM, "title")))
        why = s.set("原因", s.text("{{x}}", x=s.key(ITEM, "err")))
        with s.when(why, HAS):
            s.set("清单", s.text("{{o}}　　{{w}}\n", o=var("清单"), w=why))
    s.do("showresult", Text=text("{{x}}", x=var("清单")))
    return s


# ------------------------------------------------------------------ 自己的 Mac（SSH）

# 链接从标准输入进来，不拼进命令里：分享来的文字当不成命令执行
SSH = r"""read -r u
for c in /Applications/Captae.app "$HOME/Applications/Captae.app"; do [ -x "$c/Contents/MacOS/captae" ] && break; done
c="$c/Contents/MacOS/captae"
[ -x "$c" ] || { echo NOAPP; exit 0; }
case "$u" in http://*|https://*) ;; *) echo BADURL; exit 0;; esac
o=$(mktemp /tmp/captae-shortcut.XXXXXX)
nohup "$c" download "$u" --json >"$o" 2>/dev/null </dev/null &
p=$!
i=0; while [ $i -lt 8 ] && kill -0 $p 2>/dev/null; do sleep 1; i=$((i+1)); done
if kill -0 $p 2>/dev/null; then echo RUNNING; else cat "$o"; rm -f "$o"; fi
"""


def to_mac():
    s = Shortcut("发到 Mac 上的 Captae", 255, 59436)
    s.note("经 SSH 把链接交给你 Mac 上的 Captae 下载，Captae 开着就进它的下载列表。\nMac 上要先打开「系统设置 › 通用 › 共享 › 远程登录」。")
    link = take_link(s)
    line = s.text("{{u}}\n", u=link)
    # 密码先放进「文本」：直接问 WFSSHPassword 的话，填了系统也不存，运行时是空的（macOS 26 实测）
    password, where = s.do("gettext", "文本", WFTextActionText=""), len(s.actions) - 1
    out = s.do("runsshscript", "Shell 脚本结果", WFSSHHost="", WFSSHPort="22", WFSSHUser="", WFSSHAuthenticationType="Password", WFSSHPassword=text("{{p}}", p=password), WFSSHScript=SSH, WFInput=one(line))
    s.ask_on_import("WFSSHHost", "Mac 的地址：「系统设置 › 通用 › 共享 › 远程登录」里 @ 后面那一段，比如 MacBook-Pro.local", "")
    s.ask_on_import("WFSSHUser", "Mac 的用户名：同一行里 @ 前面那一段", "")
    s.ask_on_import("WFTextActionText", "这台 Mac 的登录密码。它存在这个快捷指令里，所以填好以后不要再分享给别人；想用 SSH 密钥的话先留空", at=where)
    r = s.set("回应", s.text("{{x}}", x=out))
    with s.when(r, NONE):
        s.stop("Mac 没有回应", "看看 Mac 醒着没有，地址、用户名、密码对不对。")
    with s.found("NOAPP", r):
        s.stop("Mac 上没有找到 Captae", "要装在「应用程序」文件夹里。")
    with s.found("RUNNING", r):
        s.notify("交给 Mac 了", "{{u}}", u=link)
        s.stop()
    with s.found(r'"ok":\s*true', r):
        s.notify("下好了", "在 Mac 的 Captae 素材库里。")
        s.stop()
    with s.found(r'"status":\s*"choose"', r):
        s.stop("这个链接里有好几个视频", "回到 Mac 上，在 Captae 里粘贴这个链接，选要下哪几个。")
    why = s.set("原因", s.match(r'"message":\s*"([^"]+)"', r, 1))
    with s.when(why, NONE):
        s.set("原因", r)
    s.alert("Mac 没有下成", "{{x}}", x=var("原因"))
    return s


ALL = [("save-to-photos", to_photos), ("send-to-server", to_server), ("server-jobs", server_jobs), ("send-to-mac", to_mac)]


def main():
    check = "--check" in sys.argv
    OUT.mkdir(exist_ok=True)
    stale = []
    for slug, make in ALL:
        s = make()
        data, f = s.plist(), OUT / f"{slug}.plist"
        if check:
            if not f.exists() or f.read_bytes() != data:
                stale.append(f.name)
        else:
            f.write_bytes(data)
            print(f"{f.name}  {s.name}  {len(s.actions)} 个动作")
    if stale:
        sys.exit(f"不是最新的，重新生成：{', '.join(stale)}")


if __name__ == "__main__":
    main()
