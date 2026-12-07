#!/usr/bin/env python3
"""Captae 在本机对歌词时间（加入 Apple Music 时用）。

Captae 用子进程调用它，每一步一个进程，逐行输出 JSON：
  {"type":"progress","value":0.42}
  {"type":"download","done":字节,"total":字节}     只有 download 有
  {"type":"result", ...}                         这一步的结果（只有一行）
  {"type":"stats","maxrss":字节,"seconds":秒,...} 这一步用了多少内存、多久（记进日志，排查用）
  {"type":"error","message":"...","code":"..."}

命令（第一个参数）：
  plan      语音识别（faster-whisper，在语音识别的环境 <数据目录>/venv 里跑）+ 识别出的字和歌词原文做动态规划：
            求每行的大概时间，再在每行的窗口里求逐字时间。--words 给现成的识别结果时不跑识别（测试用）
  separate  人声分离（demucs htdemucs，在「更准的对时间」的环境 <数据目录>/venv-align 里跑）
  fa        精确对齐（Qwen3-ForcedAligner-0.6B，同上）：每行在窗口里对，8 行一批
  download  下载「更准的对时间」的两个模型（htdemucs、Qwen3-ForcedAligner-0.6B）到 --models-dir
  check     试一下「更准的对时间」的组件起不起得来（装完时用）

歌词交给脚本的样子（--job 指的 JSON 文件）：
  {"lang": "zh", "duration": 240.0,
   "lines": [{"text": "故事的小黄花", "start": 12.3 或 null, "end": 15.0 或 null, "target": true}, ...]}
  target 为真的行要对；别的行时间是定的，只当边界（「只对这几行」时用）。

识别出来的字只当锚点，结果里写的一直是歌词原文：每行的 syls 拼起来就是这一行的原文（标点、空格挂在前一个字 / 词后面）。
精度单位：中文、日文每个字，韩文每个音节块，拼音文字每个词。一行匹配上的字不到 60% 就只给这一行的时间（syls 为 null）。
做法和参数是 2026-12-06 在 25 首歌上量出来的（维护者本机 work/apple-music/spikes/s3/RESULT.md），见 docs/DESIGN.md 6.4「本机对时间」。

只用标准库就能跑 plan --words（测试不装任何组件）；numpy、faster-whisper、torch 这些用到时才 import。要能在 Python 3.9 上跑。
"""
import argparse
import json
import os
import sys
import time
import unicodedata
from difflib import SequenceMatcher

T0 = time.time()

# 「更准的对时间」的两个模型
DEMUCS_REPO = "adefossez/HTDemucs"
DEMUCS_FILES = ["htdemucs.yaml", "955717e8.safetensors"]
ALIGNER_REPO = "Qwen/Qwen3-ForcedAligner-0.6B"
# 模型的大致体积（字节）：问不到 Hugging Face 上的真实大小时当分母
MODELS_EST = 84_025_440 + 1_840_000_000

SR = 16000
# 精确对齐一批几行（S3）
BATCH = 8
# 一行匹配上的字不到这个比例只给逐行时间
MIN_RATIO = 0.6
# 中文识别给的提示：唱国语时 faster-whisper 常常出繁体，提示写简体（还是会出繁体，比较前另外转简体）
PROMPT = {"zh": "以下是普通话歌曲的歌词。"}


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def progress(x):
    emit({"type": "progress", "value": round(max(0.0, min(1.0, x)), 4)})


class Fail(Exception):
    def __init__(self, message, code=""):
        super().__init__(message)
        self.code = code


# ------------------------------------------------------------------ 切成单位、统一写法

def is_cjk(ch):
    """一个字算一个单位的文字：汉字、假名、谚文音节块"""
    o = ord(ch)
    return (0x4E00 <= o <= 0x9FFF or 0x3400 <= o <= 0x4DBF or 0xF900 <= o <= 0xFAFF or 0x20000 <= o <= 0x2FA1F
            or 0x3040 <= o <= 0x30FF or 0x31F0 <= o <= 0x31FF or 0xFF66 <= o <= 0xFF9F or 0xAC00 <= o <= 0xD7AF)


def is_word(ch):
    return unicodedata.category(ch)[0] in "LN"


APOS = "'’ʼ"


def split_units(text):
    """把一行切成对时间的单位：中日文每个字、韩文每个音节块、拼音文字每个词（词里的撇号算词的一部分，连字符分开）。
    返回 [[这一段的原文, 核心文字]]：原文里的标点、空格挂在前一个单位后面（行首的挂在第一个单位前面），全部拼起来就是整行原文。"""
    units = []
    pending = ""
    i, n = 0, len(text)
    while i < n:
        ch = text[i]
        if is_cjk(ch):
            units.append([pending + ch, ch])
            pending = ""
            i += 1
        elif is_word(ch):
            j = i + 1
            while j < n:
                c = text[j]
                if is_word(c) and not is_cjk(c):
                    j += 1
                elif c in APOS and j + 1 < n and is_word(text[j + 1]) and not is_cjk(text[j + 1]):
                    j += 1
                else:
                    break
            units.append([pending + text[i:j], text[i:j]])
            pending = ""
            i = j
        else:
            if units:
                units[-1][0] += ch
            else:
                pending += ch
            i += 1
    return units


_ZH = None


def to_simplified(s):
    """繁体转简体（zhconv，装在语音识别的环境里；没装时原样返回）"""
    global _ZH
    if _ZH is None:
        try:
            import zhconv  # noqa: WPS433
            _ZH = zhconv.convert
        except Exception:  # noqa: BLE001
            _ZH = False
    return _ZH(s, "zh-cn") if _ZH else s


def norm(core, lang):
    """比较用的写法：全角半角统一、大小写统一、只留字母和数字；中文转简体；日文片假名转平假名"""
    t = unicodedata.normalize("NFKC", core).casefold()
    t = "".join(ch for ch in t if is_word(ch))
    if lang in ("zh", "yue"):
        t = to_simplified(t)
    if lang == "ja":
        t = "".join(chr(ord(c) - 0x60) if 0x30A1 <= ord(c) <= 0x30F6 else c for c in t)
    return t


def line_units(text, lang):
    """歌词一行 → 单位：{text 原文片段, core 核心文字, norm 比较用}"""
    out = []
    for piece, core in split_units(text):
        out.append({"text": piece, "core": core, "norm": norm(core, lang)})
    return out


def asr_units(words, lang):
    """识别结果的逐词时间 → 单位序列。一个词切出几个单位（中日文一个词几个字）就在词的时间里平分"""
    out = []
    for w in words:
        text, b, e = w.get("word", ""), float(w["start"]), float(w["end"])
        cores = [c for _, c in split_units(text)]
        k = len(cores)
        for i, c in enumerate(cores):
            n = norm(c, lang)
            if n:
                out.append({"norm": n, "t": b + (e - b) * i / k, "e": b + (e - b) * (i + 1) / k})
    out.sort(key=lambda a: a["t"])
    return out


# ------------------------------------------------------------------ 动态规划

def similar(a, b, lang):
    if a == b:
        return 2
    if lang not in ("zh", "yue", "ja", "ko") and len(a) >= 3 and len(b) >= 3 and SequenceMatcher(None, a, b).ratio() >= 0.75:
        return 1
    return 0


# dp_align 的两张表最多多少格（约二十分钟的歌：四千个字对四千个识别出来的字）
DP_MAX_CELLS = 16_000_000


def dp_align(L, A, lang, free_ends=False):
    """对齐两个单位序列（L 歌词，A 识别结果），返回 L 每个单位对上的 A 下标（没对上为 None）。
    free_ends：A 开头结尾多出来的不扣分（逐行细化时窗口里会带上前后行的字）"""
    n, m = len(L), len(A)
    if n == 0 or m == 0:
        return [None] * n
    # 下面两张表各有 n×m 格。一首歌是几百乘几百；一小时的现场配上几千行歌词是上亿格，要占几个 GB、算很久。
    # 太大的不做，明说（调用方照「没对成」处理：歌词只放文字，或者照外面给的逐行时间）
    if n * m > DP_MAX_CELLS:
        raise Fail(f"这段声音和歌词太长了，没法在本机对时间（{n} × {m}）", "TOO_LONG")
    MATCH, SIM, MIS, GAP = 2, 1, -1, -1
    score = [[0] * (m + 1) for _ in range(n + 1)]
    back = [[0] * (m + 1) for _ in range(n + 1)]  # 0 对角 1 上（L 跳过）2 左（A 跳过）
    for i in range(1, n + 1):
        score[i][0] = i * GAP
        back[i][0] = 1
    for j in range(1, m + 1):
        score[0][j] = 0 if free_ends else j * GAP
        back[0][j] = 2
    an = [a["norm"] for a in A]
    for i in range(1, n + 1):
        li = L[i - 1]["norm"]
        row, prow, brow = score[i], score[i - 1], back[i]
        for j in range(1, m + 1):
            s = similar(li, an[j - 1], lang)
            d = prow[j - 1] + (MATCH if s == 2 else SIM if s == 1 else MIS)
            u = prow[j] + GAP
            le = row[j - 1] + GAP
            if d >= u and d >= le:
                row[j], brow[j] = d, 0
            elif u >= le:
                row[j], brow[j] = u, 1
            else:
                row[j], brow[j] = le, 2
    j = m
    if free_ends:
        j = max(range(m + 1), key=lambda x: score[n][x])
    i = n
    res = [None] * n
    while i > 0 and j > 0:
        b = back[i][j]
        if b == 0:
            if similar(L[i - 1]["norm"], an[j - 1], lang):
                res[i - 1] = j - 1
            i -= 1
            j -= 1
        elif b == 1:
            i -= 1
        else:
            j -= 1
    return res


def fill_times(anchors, n, unit_dur):
    """有锚点的单位用锚点时间，没有的在前后锚点之间按字数线性插值，头尾按平均每字时长往外推"""
    known = [(i, t) for i, t in enumerate(anchors) if t is not None]
    if not known:
        return None
    out = [None] * n
    for i in range(n):
        if anchors[i] is not None:
            out[i] = anchors[i]
            continue
        prev = None
        nxt = None
        for k in known:
            if k[0] < i:
                prev = k
            elif k[0] > i and nxt is None:
                nxt = k
        if prev and nxt:
            out[i] = prev[1] + (nxt[1] - prev[1]) * (i - prev[0]) / (nxt[0] - prev[0])
        elif prev:
            out[i] = prev[1] + unit_dur * (i - prev[0])
        else:
            out[i] = nxt[1] - unit_dur * (nxt[0] - i)
    return out


def median(xs):
    xs = sorted(xs)
    return xs[len(xs) // 2] if xs else None


def unit_gap(pairs):
    """平均每个单位多长：相邻两个单位都对上时，两个开始时间之差的中位数（夹在 0.1–1 秒）"""
    gaps = [b - a for a, b in pairs if b > a]
    g = median(gaps)
    return min(max(g, 0.1), 1.0) if g else 0.35


def syls_of(units, starts, ends_hint, win_end, unit_dur):
    """单位的开始时间 → 歌词原文的小段：每段到下一段开始为止，最后一段用识别出的结束时间（没有就开始 + 每字时长），不超过窗口"""
    out = []
    n = len(units)
    for k, u in enumerate(units):
        s = starts[k]
        if k + 1 < n:
            e = starts[k + 1]
        else:
            e = ends_hint if ends_hint is not None else s + unit_dur
            if win_end is not None:
                e = min(e, win_end)
        e = max(e, s + 0.02)
        out.append({"text": u["text"], "start": round(s, 3), "end": round(e, 3)})
    return out


# ------------------------------------------------------------------ plan：识别结果 → 每行的窗口和逐字时间

def load_job(path):
    job = json.load(open(path, encoding="utf-8"))
    lang = job.get("lang") or "en"
    lines = []
    for ln in job["lines"]:
        text = ln.get("text") or ""
        lines.append({"text": text, "start": ln.get("start"), "end": ln.get("end"), "target": bool(ln.get("target", True)),
                      "units": line_units(text, lang)})
    return job, lang, lines


def regions(lines, duration):
    """要对的行分成几块：连着的、没有时间的要对的行算一块，搜的范围是前后有时间的行之间（各放宽 1 秒）；
    有时间的要对的行各自一块（窗口就是它的时间）。返回 [(行号列表, 开始, 结束, 是不是没有时间的一块)]"""
    out = []
    n = len(lines)
    i = 0
    while i < n:
        ln = lines[i]
        if not ln["target"]:
            i += 1
            continue
        if ln["start"] is not None:
            out.append(([i], None, None, False))
            i += 1
            continue
        j = i
        while j < n and lines[j]["target"] and lines[j]["start"] is None:
            j += 1
        prev = next((lines[k] for k in range(i - 1, -1, -1) if lines[k]["start"] is not None), None)
        nxt = next((lines[k] for k in range(j, n) if lines[k]["start"] is not None), None)
        lo = (prev["end"] if prev["end"] is not None else prev["start"]) if prev else None
        hi = nxt["start"] if nxt else None
        out.append((list(range(i, j)), lo, hi, True))
        i = j
    return out


def timed_window(lines, i, duration):
    """有开始时间的行的窗口：有结束用结束；只知道开始时用下一行的开始（最长 20 秒）"""
    ln = lines[i]
    s = ln["start"]
    e = ln["end"]
    if e is None or e <= s:
        nxt = next((lines[k]["start"] for k in range(i + 1, len(lines)) if lines[k]["start"] is not None), None)
        e = nxt if nxt is not None and nxt > s + 0.5 else s + 0.3 * max(len(ln["units"]), 1) + 1.0
        e = min(e, s + 20.0)
        if duration:
            e = min(e, duration)
    return [s, max(e, s + 0.2)]


def run_windows(lines, idx, A, lo, hi, lang, duration):
    """一块没有时间的行：块里的歌词和这一段识别出的字做动态规划，求每行的大概窗口（PLAN 2.5 第 3 步）。
    前后有时间的行当边界；整首都没有时间时，开头结尾按平均每字时长往外推（S3 的做法）"""
    r0 = (lo - 1.0) if lo is not None else float("-inf")
    r1 = (hi + 1.0) if hi is not None else float("inf")
    seg = [a for a in A if a["e"] >= r0 and a["t"] <= r1]
    L, owner = [], []
    for li in idx:
        for u in lines[li]["units"]:
            L.append(u)
            owner.append(li)
    m = dp_align(L, seg, lang)
    pairs, prev = [], None
    for k, j in enumerate(m):
        if j is not None:
            if prev is not None and k - prev[0] == 1:
                pairs.append((prev[1], seg[j]["t"]))
            prev = (k, seg[j]["t"])
    unit_dur = unit_gap(pairs)
    wins = {}
    k = 0
    for li in idx:
        n = len(lines[li]["units"])
        known = [(x, seg[m[k + x]]) for x in range(n) if m[k + x] is not None]
        if known:
            x0, a0 = known[0]
            x1, a1 = known[-1]
            start = a0["t"] - unit_dur * x0
            end = a1["e"] + unit_dur * (n - 1 - x1)
            wins[li] = [start, max(end, start + 0.2)]
        k += n
    # 没有锚点的行：在前后行之间按位置插
    for pos, li in enumerate(idx):
        if li in wins:
            continue
        p = next((wins[x] for x in reversed(idx[:pos]) if x in wins), None)
        q = next((wins[x] for x in idx[pos + 1:] if x in wins), None)
        if p is None and lo is not None:
            p = [lo, lo]
        if q is None and hi is not None:
            q = [hi, hi]
        n = max(len(lines[li]["units"]), 1)
        if p and q:
            wins[li] = [p[1], max(q[0], p[1] + 0.2)]
        elif p:
            wins[li] = [p[1] + 0.5, p[1] + 0.5 + unit_dur * n]
        elif q:
            wins[li] = [max(0.0, q[0] - 0.5 - unit_dur * n), q[0] - 0.5]
        else:
            wins[li] = [0.0, unit_dur * n]
    for li in idx:
        w = wins[li]
        w[0] = max(0.0, w[0])
        if duration:
            w[1] = min(w[1], duration)
        if w[1] < w[0] + 0.2:
            w[1] = w[0] + 0.2
    return wins, unit_dur


def plan_lines(lines, A, lang, duration):
    """PLAN 2.5 第 3、4 步（只用识别结果）：先求每行的窗口，再在 [开始 − 0.5, 结束 + 0.5] 里用这一段的识别逐词时间再对一次，
    没对上的字在前后锚点之间按字数插值；匹配上的不到 60% 只给逐行时间。返回要对的每行一条"""
    wins = {}
    durs = []
    for idx, lo, hi, untimed in regions(lines, duration):
        if untimed:
            w, d = run_windows(lines, idx, A, lo, hi, lang, duration)
            wins.update(w)
            durs.append(d)
        else:
            wins[idx[0]] = timed_window(lines, idx[0], duration)
    # 逐行细化：先对一遍，用对上的相邻单位估平均每字多长，再补没对上的字
    refined = {}
    pairs = []
    for li in sorted(wins):
        s, e = wins[li]
        units = lines[li]["units"]
        seg = [a for a in A if a["e"] >= s - 0.5 and a["t"] <= e + 0.5]
        mm = dp_align(units, seg, lang, free_ends=True) if units else []
        anchors = [seg[j]["t"] if j is not None else None for j in mm]
        ends = [seg[j]["e"] if j is not None else None for j in mm]
        refined[li] = (anchors, ends)
        for x in range(1, len(anchors)):
            if anchors[x] is not None and anchors[x - 1] is not None:
                pairs.append((anchors[x - 1], anchors[x]))
    unit_dur = unit_gap(pairs) if pairs else (median(durs) or 0.35)
    out = []
    for li in sorted(wins):
        s, e = wins[li]
        units = lines[li]["units"]
        anchors, ends = refined[li]
        n = len(units)
        hit = sum(1 for a in anchors if a is not None)
        ratio = hit / n if n else 0.0
        item = {"i": li, "start": round(s, 3), "end": round(e, 3), "ratio": round(ratio, 3), "syls": None}
        if n and ratio >= MIN_RATIO:
            starts = fill_times(anchors, n, unit_dur)
            last_end = ends[-1] if ends and ends[-1] is not None else None
            item["syls"] = syls_of(units, starts, last_end, e + 0.5, unit_dur)
            item["start"] = item["syls"][0]["start"]
            item["end"] = item["syls"][-1]["end"]
        out.append(item)
    return out


# ------------------------------------------------------------------ 识别

def read_wav(path):
    """16 位 PCM 的 WAV → 单声道 float32（numpy）和采样率。Captae 用附带的 ffmpeg 转好再交过来"""
    import wave
    import numpy as np
    with wave.open(path, "rb") as w:
        ch, width, sr, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(n)
    if width != 2:
        raise Fail("只认 16 位 PCM 的 WAV")
    x = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
    if ch > 1:
        x = x.reshape(-1, ch)
    return x, sr


def write_wav(path, x, sr):
    import wave
    import numpy as np
    y = (np.clip(x, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(sr)
        w.writeframes(y.tobytes())


def spans_to_transcribe(lines, duration):
    """要识别哪几段（秒）：每块要对的行搜的范围、有时间的行的窗口，各放宽 1 秒，重叠的合并；加起来超过六成就整首识别"""
    sp = []
    for idx, lo, hi, untimed in regions(lines, duration):
        if untimed:
            a = (lo - 1.0) if lo is not None else 0.0
            b = (hi + 1.0) if hi is not None else duration
        else:
            w = timed_window(lines, idx[0], duration)
            a, b = w[0] - 1.5, w[1] + 1.5
        a, b = max(0.0, a), min(duration, b)
        if b > a + 0.2:
            sp.append([a, b])
    sp.sort()
    merged = []
    for a, b in sp:
        if merged and a <= merged[-1][1] + 2.0:
            merged[-1][1] = max(merged[-1][1], b)
        else:
            merged.append([a, b])
    if sum(b - a for a, b in merged) > 0.6 * duration:
        return [[0.0, duration]]
    return merged


def transcribe(audio, spans, lang, model_name, models_dir, device, on):
    """faster-whisper 逐段识别。参数（S3）：关 VAD（开着时歌几乎全被当成静音）、逐词时间、不带上一段的文字（唱歌重复多，容易陷进循环）、指定语言。
    返回 (逐词结果, 实际用的设备)"""
    from faster_whisper import WhisperModel
    model = WhisperModel(model_name, device=device, compute_type="default", download_root=models_dir, local_files_only=True)
    total = sum(b - a for a, b in spans) or 1.0
    done = 0.0
    words = []
    for a, b in spans:
        clip = audio[int(a * SR): int(b * SR)]
        segs, _ = model.transcribe(clip, language=lang, beam_size=5, word_timestamps=True, vad_filter=False,
                                   condition_on_previous_text=False, initial_prompt=PROMPT.get(lang))
        for s in segs:
            for w in (s.words or []):
                words.append({"word": w.word, "start": round(a + w.start, 3), "end": round(a + w.end, 3)})
            on((done + min(s.end, b - a)) / total)
        done += b - a
    return words


def asr(audio_path, lines, lang, model_name, models_dir, device, duration):
    """识别要对的那几段。device=auto：Mac 上先试 MPS（CTranslate2 4.9 起的实验性后端，S3：medium 快 5.6 倍、准确度一样），
    出错或者识别出的字明显少（不到这几段歌词字数的一半）就再用 CPU 识别一遍，用字多的那份"""
    audio, sr = read_wav(audio_path)
    if sr != SR:
        raise Fail("识别要 16 kHz 的音频")
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    duration = len(audio) / SR
    spans = spans_to_transcribe(lines, duration)
    expect = 0
    for idx, lo, hi, untimed in regions(lines, duration):
        expect += sum(len(lines[i]["units"]) for i in idx)
    tries = [device]
    if device == "auto":
        tries = ["mps", "cpu"] if sys.platform == "darwin" else ["auto"]
    best = None
    for k, dev in enumerate(tries):
        last = k == len(tries) - 1
        # 退回 CPU 再识别一遍时进度从头走（第二遍只在 MPS 出了问题时才有）
        try:
            words = transcribe(audio, spans, lang, model_name, models_dir, dev, progress)
        except Exception as e:  # noqa: BLE001
            if last:
                raise
            emit({"type": "note", "message": f"{dev} 上识别失败，换 CPU：{e}"})
            continue
        got = len(asr_units(words, lang))
        if best is None or got > best[2]:
            best = (words, dev, got)
        if last or got >= 0.5 * expect:
            break
        emit({"type": "note", "message": f"{dev} 上识别出的字太少（{got} / 歌词 {expect}），换 CPU 再识别一遍"})
    return best[0], best[1], duration


def cmd_plan(a):
    job, lang, lines = load_job(a.job)
    duration = job.get("duration") or 0.0
    device = None
    if a.words:
        words = json.load(open(a.words, encoding="utf-8"))
        if not duration:
            duration = max((w["end"] for w in words), default=0.0)
    else:
        words, device, duration = asr(a.audio, lines, lang, a.model, a.models_dir, a.device, duration)
    progress(0.99)
    A = asr_units(words, lang)
    out = plan_lines(lines, A, lang, duration)
    emit({"type": "result", "lines": out, "device": device, "words": len(words), "units": len(A),
          "zhconv": bool(to_simplified("們") == "们")})
    return 0


# ------------------------------------------------------------------ 人声分离

def torch_device(want):
    import torch
    if want in ("auto", "mps"):
        if getattr(torch.backends, "mps", None) is not None and torch.backends.mps.is_available():
            return "mps"
        return "cpu"
    return want


def hf_env(models_dir):
    """模型都放在 <数据目录>/models（Hugging Face 的缓存格式），运行时不联网。
    别的缓存（Hugging Face 的 HF_HOME、torch 的 TORCH_HOME）指到这个环境自己的目录里：删组件时跟着环境一起删，不在 ~/.cache 里留东西"""
    os.environ["HF_HUB_CACHE"] = models_dir
    os.environ.setdefault("HF_HOME", os.path.join(sys.prefix, "hf-home"))
    os.environ.setdefault("TORCH_HOME", os.path.join(sys.prefix, "torch-home"))
    os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
    os.environ.setdefault("HF_HUB_DISABLE_XET", "1")
    os.environ.setdefault("PYTORCH_ENABLE_MPS_FALLBACK", "1")
    os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")


def offline():
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"


def cmd_separate(a):
    """demucs htdemucs 抽人声（MPS，出错退回 CPU），存 16 kHz 单声道 WAV。输入是 44.1 kHz 立体声的 16 位 WAV"""
    hf_env(a.models_dir)
    offline()
    import numpy as np
    import torch
    from demucs.apply import apply_model
    import demucs.apply
    from demucs.hf import get_hf_model  # 直接从 Hugging Face 的缓存读，不走 get_model（它找不到时会去 fbaipublicfiles 下）
    import julius

    model = get_hf_model("htdemucs")
    model.eval()
    mix, sr = read_wav(a.audio)
    if sr != model.samplerate:
        raise Fail(f"人声分离要 {model.samplerate} Hz 的音频")
    if mix.ndim == 1:
        mix = np.stack([mix, mix], axis=1)
    wav = torch.from_numpy(mix.T.copy())
    ref = wav.mean(0)
    mean, std = ref.mean(), ref.std()
    x = (wav - mean) / (std + 1e-8)

    # demucs 自己用 tqdm 报进度：换成往 stdout 报
    class Bar:
        def __init__(self, it, total=None, **k):
            self.it = list(it)
            self.n = 0

        def __iter__(self):
            for v in self.it:
                yield v
                self.n += 1
                progress(0.05 + 0.85 * self.n / max(len(self.it), 1))

    demucs.apply.tqdm.tqdm = Bar
    dev = torch_device(a.device)
    progress(0.05)
    try:
        with torch.no_grad():
            src = apply_model(model, x[None], device=dev, split=True, overlap=0.25, progress=True)[0]
    except Exception as e:  # noqa: BLE001
        if dev == "cpu":
            raise
        emit({"type": "note", "message": f"{dev} 上人声分离失败，换 CPU：{e}"})
        dev = "cpu"
        with torch.no_grad():
            src = apply_model(model, x[None], device=dev, split=True, overlap=0.25, progress=True)[0]
    src = src * std + mean
    voc = src[model.sources.index("vocals")].mean(0).cpu().float()
    voc = julius.resample_frac(voc, model.samplerate, SR).numpy()
    write_wav(a.out, voc, SR)
    progress(1.0)
    emit({"type": "result", "device": dev, "seconds": round(len(voc) / SR, 2)})
    return 0


# ------------------------------------------------------------------ 精确对齐

def stub_missing(names):
    """qwen-asr 在 import 时就要 nagisa（日文分词）、librosa、soundfile（读文件、重采样），我们都用不上
    （自己切单位、交 16 kHz 的数组），为了少装几百 MB 没装（--no-deps），这里放空模块顶上。
    先 import transformers：它在 import 时按 find_spec 判断这几个包装没装，要让它看到的是真实情况（没装），再放空模块"""
    import importlib.machinery
    import importlib.util
    import types
    import transformers.utils.import_utils  # noqa: F401
    for n in names:
        if n not in sys.modules and importlib.util.find_spec(n) is None:
            m = types.ModuleType(n)
            # 有 __spec__，别的库再 find_spec 时不报 ValueError
            m.__spec__ = importlib.machinery.ModuleSpec(n, None)
            sys.modules[n] = m


def load_aligner(models_dir, want):
    """Qwen3-ForcedAligner-0.6B：MPS 用 bfloat16（S3：和 float32 结果一样），CPU 用 float32。返回 (模型, 设备)"""
    stub_missing(["nagisa", "librosa", "soundfile"])
    import torch
    from huggingface_hub import snapshot_download
    from qwen_asr.inference.qwen3_forced_aligner import Qwen3ForcedAligner
    path = snapshot_download(ALIGNER_REPO, cache_dir=models_dir, local_files_only=True)
    dev = torch_device(want)
    dtype = torch.bfloat16 if dev != "cpu" else torch.float32
    m = Qwen3ForcedAligner.from_pretrained(path, dtype=dtype)
    m.model.to(dev)
    return m, dev


def fa_windows(lines, plan, duration):
    """每行精确对齐的窗口：
    - 行的时间是定的（外面来的逐行时间）：有结束用 [开始 − 0.5, 结束 + 0.5]，只知道开始用 [开始 − 0.5, 下一行开始 + 0.5]（最长 20 秒；S3：两种一样准）
    - 时间是 plan 求出来的：[开始 − 0.5, 结束 + 0.5]
    夹回歌里，至少留 0.3 秒"""
    pl = {p["i"]: p for p in (plan or [])}
    out = {}
    for i, ln in enumerate(lines):
        if not ln["target"]:
            continue
        if ln["start"] is not None:
            s, e = timed_window(lines, i, duration)
        elif i in pl:
            s, e = pl[i]["start"], pl[i]["end"]
        else:
            continue
        a = min(max(0.0, s - 0.5), max(0.0, duration - 0.3))
        b = min(duration, max(e + 0.5, a + 0.3))
        out[i] = (a, b)
    return out


def first_word_fix(starts, ends, a):
    """精确对齐常把一行第一个词放在窗口开头（S3：英文三分之二的行）。贴着窗口开头时，用第二个词的开始减平均词长（S3：英文 239 → 208 毫秒）"""
    if len(starts) < 2 or starts[0] - a > 0.05:
        return starts
    lens = [e - s for s, e in zip(starts[1:], ends[1:]) if e > s]
    avg = sum(lens) / len(lens) if lens else 0.3
    fixed = max(a, starts[1] - avg)
    return [fixed] + starts[1:]


def cmd_fa(a):
    hf_env(a.models_dir)
    offline()
    job, lang, lines = load_job(a.job)
    plan = json.load(open(a.plan, encoding="utf-8"))["lines"] if a.plan else None
    audio, sr = read_wav(a.audio)
    if sr != SR:
        raise Fail("精确对齐要 16 kHz 的音频")
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    duration = len(audio) / SR
    wins = fa_windows(lines, plan, duration)
    jobs = [(i, wins[i]) for i in sorted(wins) if lines[i]["units"]]
    progress(0.02)
    model, dev = load_aligner(a.models_dir, a.device)
    progress(0.2)
    out = []

    def run(chunk):
        # 自己切好的单位用空格连起来交过去、按拼音文字分词（language 只影响它怎么分词）：交进去几个单位就回来几个时间
        return model.align(audio=[(audio[int(w[0] * SR): int(w[1] * SR)], SR) for _, w in chunk],
                           text=[" ".join(u["core"] for u in lines[i]["units"]) for i, _ in chunk],
                           language=["English"] * len(chunk))

    for k in range(0, len(jobs), BATCH):
        chunk = jobs[k:k + BATCH]
        try:
            res = run(chunk)
        except Exception as e:  # noqa: BLE001
            if dev == "cpu":
                raise
            emit({"type": "note", "message": f"{dev} 上精确对齐失败，换 CPU：{e}"})
            model, dev = load_aligner(a.models_dir, "cpu")
            res = run(chunk)
        for (i, (wa, wb)), r in zip(chunk, res):
            units = lines[i]["units"]
            items = list(r)
            if len(items) != len(units):
                # 分词和我们切的不一样（不该发生）：这一行不给精确对齐的结果
                emit({"type": "note", "message": f"第 {i + 1} 行精确对齐回来 {len(items)} 段，歌词 {len(units)} 段，跳过"})
                continue
            starts = [wa + it.start_time for it in items]
            ends = [wa + it.end_time for it in items]
            starts = first_word_fix(starts, ends, wa)
            # 一行里的时间要一路往后走
            for x in range(1, len(starts)):
                if starts[x] < starts[x - 1]:
                    starts[x] = starts[x - 1]
            syls = syls_of(units, starts, ends[-1], wb, 0.3)
            out.append({"i": i, "start": syls[0]["start"], "end": syls[-1]["end"], "syls": syls})
        progress(0.2 + 0.8 * min(k + BATCH, len(jobs)) / max(len(jobs), 1))
    emit({"type": "result", "lines": out, "device": dev})
    return 0


# ------------------------------------------------------------------ 下载、自检

def dir_bytes(p):
    t = 0
    for root, _, files in os.walk(p):
        for f in files:
            fp = os.path.join(root, f)
            if not os.path.islink(fp):
                try:
                    t += os.path.getsize(fp)
                except OSError:
                    pass
    return t


def cmd_download(a):
    """下载两个模型，边下边按 blobs 目录（含没下完的 .incomplete）的大小报字节进度。
    不用 xet 后端：它的数据先进 ~/.cache/huggingface/xet，删组件时删不干净，进度也一阵一阵的"""
    import threading
    hf_env(a.models_dir)
    os.environ["HF_HUB_DISABLE_XET"] = "1"
    from huggingface_hub import HfApi, snapshot_download
    os.makedirs(a.models_dir, exist_ok=True)
    repos = [(DEMUCS_REPO, DEMUCS_FILES), (ALIGNER_REPO, None)]
    total = 0
    try:
        api = HfApi()
        for repo, files in repos:
            info = api.model_info(repo, files_metadata=True)
            for s in info.siblings or []:
                if files is None or s.rfilename in files:
                    total += s.size or 0
    except Exception as e:  # noqa: BLE001
        emit({"type": "note", "message": f"问不到模型大小：{e}"})
    if total < MODELS_EST * 0.5:
        total = MODELS_EST
    dirs = [os.path.join(a.models_dir, "models--" + r.replace("/", "--"), "blobs") for r, _ in repos]
    stop = threading.Event()

    def watch():
        while not stop.wait(0.5):
            done = sum(dir_bytes(d) for d in dirs)
            emit({"type": "download", "done": done, "total": max(total, done)})

    th = threading.Thread(target=watch, daemon=True)
    th.start()
    try:
        for repo, files in repos:
            snapshot_download(repo, cache_dir=a.models_dir, allow_patterns=files)
    finally:
        stop.set()
        th.join()
    done = sum(dir_bytes(d) for d in dirs)
    emit({"type": "download", "done": done, "total": done})
    emit({"type": "result", "bytes": done})
    return 0


def cmd_check(a):
    """装完试一下：几个组件 import 得了、两个模型在、精确对齐的模型加载得了"""
    hf_env(a.models_dir)
    offline()
    stub_missing(["nagisa", "librosa", "soundfile"])
    import torch
    import transformers
    import demucs.apply  # noqa: F401
    import julius  # noqa: F401
    from demucs.hf import get_hf_model
    from qwen_asr.inference.qwen3_forced_aligner import Qwen3ForcedAligner  # noqa: F401
    get_hf_model("htdemucs")
    mps = bool(getattr(torch.backends, "mps", None) and torch.backends.mps.is_available())
    emit({"type": "result", "torch": torch.__version__, "transformers": transformers.__version__, "mps": mps})
    return 0


# ------------------------------------------------------------------

def stats(cmd, device=None):
    try:
        import resource
        r = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        # macOS 给的是字节，Linux 是 KB
        maxrss = r if sys.platform == "darwin" else r * 1024
    except Exception:  # noqa: BLE001
        maxrss = None
    d = {"type": "stats", "cmd": cmd, "maxrss": maxrss, "seconds": round(time.time() - T0, 2)}
    try:
        if "torch" in sys.modules:
            import torch
            if torch.backends.mps.is_available():
                d["mpsDriver"] = torch.mps.driver_allocated_memory()
    except Exception:  # noqa: BLE001
        pass
    emit(d)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["plan", "separate", "fa", "download", "check"])
    ap.add_argument("--job")
    ap.add_argument("--plan")
    ap.add_argument("--words")
    ap.add_argument("--audio")
    ap.add_argument("--out")
    ap.add_argument("--model", default="small")
    ap.add_argument("--models-dir", default=None)
    ap.add_argument("--device", default="auto")
    a = ap.parse_args()
    fn = {"plan": cmd_plan, "separate": cmd_separate, "fa": cmd_fa, "download": cmd_download, "check": cmd_check}[a.cmd]
    try:
        code = fn(a)
        stats(a.cmd)
        return code
    except Fail as e:
        emit({"type": "error", "message": str(e), "code": e.code})
        return 1
    except ImportError as e:
        emit({"type": "error", "message": f"组件没装好：{e}", "code": "MISSING"})
        return 2
    except Exception as e:  # noqa: BLE001
        emit({"type": "error", "message": f"{type(e).__name__}: {e}"})
        return 1


if __name__ == "__main__":
    sys.exit(main())
