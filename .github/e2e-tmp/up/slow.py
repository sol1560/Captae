# 限速的本机文件服务：small.mp4 不限速，其余的所有连接合起来每秒 700 KB；认 Range。用法：slow.py <端口> <目录>
import os, re, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
ROOT = sys.argv[2]; RATE = 700_000; lock = threading.Lock(); free = [0.0]
def pace(n):
    with lock:
        t = max(time.time(), free[0]); free[0] = t + n / RATE
    time.sleep(max(0, t - time.time()))
class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def log_message(self, *a): pass
    def do_HEAD(self): self.go(False)
    def do_GET(self): self.go(True)
    def go(self, body):
        f = os.path.join(ROOT, os.path.basename(self.path.split("?")[0]))
        if not os.path.isfile(f): self.send_response(404); self.send_header("Content-Length", "0"); self.end_headers(); return
        size = os.path.getsize(f); a, b = 0, size - 1; m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        if m: a = int(m[1]); b = min(int(m[2] or b), b)
        self.send_response(206 if m else 200); self.send_header("Content-Type", "video/mp4"); self.send_header("Accept-Ranges", "bytes"); self.send_header("ETag", f'"{size}"')
        if m: self.send_header("Content-Range", f"bytes {a}-{b}/{size}")
        self.send_header("Content-Length", str(b - a + 1)); self.end_headers()
        if not body: return
        with open(f, "rb") as h:
            h.seek(a); left = b - a + 1
            while left > 0:
                d = h.read(min(32768, left)); left -= len(d)
                if "small" not in f: pace(len(d))
                try: self.wfile.write(d)
                except OSError: return
ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
