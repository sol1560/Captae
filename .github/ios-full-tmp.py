# 临时的：在模拟器上装完整版，打开就加几个下载，看结果（测完删掉）
import json, os, subprocess, time, pathlib, shutil
APP = 'target/ios-dd/Build/Products/Debug-iphonesimulator/Captae.app'
ID = 'app.captae.mobile'
OUT = pathlib.Path('out'); OUT.mkdir(exist_ok=True)
URLS = [
    'https://download.blender.org/durian/trailer/sintel_trailer-480p.mp4',
    'https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8',
    'https://www.bilibili.com/video/BV1xx411c7mD',
    'https://www.youtube.com/watch?v=aqz-KE-bpKQ',
    'https://streamable.com/moo',
    'https://www.ted.com/talks/bill_gates_the_next_outbreak_we_re_not_ready',
    'https://www.douyin.com/video/7468893892453207348',
]
import functools; print = functools.partial(print, flush=True); T0 = time.time()
def run(*a, **k):
    k.setdefault('timeout', 60); t = time.time()
    try: r = subprocess.run(a, capture_output=True, text=True, **k)
    except subprocess.TimeoutExpired: print('超时', a[:4]); return subprocess.CompletedProcess(a, 1, '', '')
    if time.time() - t > 10: print('慢', a[1:4], int(time.time() - t))
    return r
sims = json.loads(run('xcrun', 'simctl', 'list', 'devices', 'available', '-j').stdout)['devices']
pick = [(rt, d) for rt, ds in sims.items() if 'iOS-26' in rt or 'iOS-27' in rt for d in ds if d['name'].startswith('iPhone 17')]
rt, dev = pick[0]; u = dev['udid']; print(rt, dev['name'])
run('xcrun', 'simctl', 'boot', u); run('xcrun', 'simctl', 'bootstatus', u, '-b', timeout=300)
print(run('xcrun', 'simctl', 'install', u, APP).stderr)
run('xcrun', 'simctl', 'privacy', u, 'grant', 'photos-add', ID)
log = open(OUT / 'app.log', 'w')
lp = subprocess.Popen(['xcrun', 'simctl', 'spawn', u, 'log', 'stream', '--level', 'info', '--predicate', 'subsystem == "app.captae.mobile"'], stdout=log)
con = open(OUT / 'console.log', 'w')
p = subprocess.Popen(['xcrun', 'simctl', 'launch', '--console-pty', '--terminate-running-process', u, ID, '-captaeAdd', ' '.join(URLS), '-AppleLanguages', '(zh-Hans)'], stdout=con, stderr=con)
data = pathlib.Path(run('xcrun', 'simctl', 'get_app_container', u, ID, 'data').stdout.strip()) / 'Library/Application Support/Captae'
def jobs():
    try: q = json.load(open(data / 'data/queue.json'))
    except Exception as e: return []
    return q if isinstance(q, list) else q.get('jobs', q)
t0 = time.time(); shot = 0; last = ''
while time.time() - t0 < 420:
    time.sleep(5)
    if p.poll() is not None: print('App 退出了', p.returncode); break
    js = jobs()
    line = ' | '.join(f"{j.get('url','')[8:28]}:{j.get('state')}/{j.get('phase')}" for j in js) if isinstance(js, list) else str(js)[:300]
    if line != last: print(int(time.time() - t0), line, flush=True); last = line
    if time.time() - t0 > shot * 40:
        run('xcrun', 'simctl', 'io', u, 'screenshot', str(OUT / f's{shot}.png')); shot += 1
    if js and isinstance(js, list) and len(js) >= len(URLS) and all(j.get('state') in ('done', 'failed') for j in js): break
run('xcrun', 'simctl', 'io', u, 'screenshot', str(OUT / 'end.png'))
for j in (jobs() or []):
    if isinstance(j, dict): print(json.dumps({k: j.get(k) for k in ('url', 'title', 'state', 'fail', 'path', 'size')}, ensure_ascii=False)[:900])
for f in sorted((data / 'Downloads').rglob('*')): print(f.relative_to(data), f.stat().st_size)
shutil.copy(data / 'data/queue.json', OUT) if (data / 'data/queue.json').exists() else None
for c in pathlib.Path.home().glob('Library/Logs/DiagnosticReports/Captae*'): shutil.copy(c, OUT)
p.terminate(); lp.terminate()
print(open(OUT / 'app.log').read()[-3000:]); print(open(OUT / 'console.log').read()[-3000:])
