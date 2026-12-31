# 临时的：在模拟器上装完整版，打开就加几个下载，看结果（测完删掉）
# 用法：ios-full-tmp.py boot | ios-full-tmp.py <名字> <最多几秒> <链接>...
import functools, json, os, pathlib, shutil, signal, subprocess, sys, time
print = functools.partial(print, flush=True)
APP = 'target/ios-dd/Build/Products/Debug-iphonesimulator/Captae.app'
ID = 'app.captae.mobile'
OUT = pathlib.Path('out'); OUT.mkdir(exist_ok=True)
T0 = time.time()
def run(*a, t=60):
    s = time.time()
    try: r = subprocess.run(a, capture_output=True, text=True, timeout=t)
    except subprocess.TimeoutExpired: print('超时', a[1:4]); return subprocess.CompletedProcess(a, 1, '', '')
    if time.time() - s > 8: print('慢', a[1:4], int(time.time() - s), '秒')
    return r
def sim(*a, t=60): return run('xcrun', 'simctl', *a, t=t)
if sys.argv[1] == 'boot':
    sims = json.loads(sim('list', 'devices', 'available', '-j').stdout)['devices']
    rt, dev = [(rt, d) for rt, ds in sims.items() if 'iOS-27-2' in rt for d in ds if d['name'] == 'iPhone 17e'][0]
    u = dev['udid']; print(rt, dev['name'], u)
    sim('boot', u); print(sim('bootstatus', u, '-b', t=240).stdout[-300:])
    print(sim('install', u, APP, t=120).stderr); sim('privacy', u, 'grant', 'photos-add', ID)
    open('udid', 'w').write(u); print(run('vm_stat').stdout[:400], run('df', '-h', '.').stdout); sys.exit()
name, limit, urls = sys.argv[1], int(sys.argv[2]), [a for a in sys.argv[3:] if '://' in a and not a.startswith('login=')]
extra = []
for a in sys.argv[3:]:
    if a.startswith('login='): extra += ['-captaeLogin', a[6:]]
    if a == 'done': extra += ['-captaeLoginDone', 'YES']
    if a == 'logins': extra += ['-captaeLogins', 'YES']
u = open('udid').read(); D = OUT / name; D.mkdir(exist_ok=True)
con = open(D / 'console.log', 'w')
r = subprocess.run(['xcrun', 'simctl', 'launch', '--terminate-running-process', f'--stdout={os.path.abspath(D)}/stdout.log', f'--stderr={os.path.abspath(D)}/stderr.log', u, ID, *(['-captaeAdd', ' '.join(urls)] if urls else []), *extra, '-AppleLanguages', '(zh-Hans)'], capture_output=True, text=True, timeout=60)
print(r.stdout, r.stderr); pid = int(r.stdout.split(':')[1])
data = pathlib.Path(sim('get_app_container', u, ID, 'data').stdout.strip()) / 'Library/Application Support/Captae'
def jobs():
    try: q = json.load(open(data / 'data/queue.json'))
    except Exception: return []
    q = q if isinstance(q, list) else q.get('jobs', [])
    q = q.values() if isinstance(q, dict) else q
    q = [j.get('job') or j for j in q]
    return [j for j in q if j.get('url') in urls]
last = ''; t0 = time.time(); n = 0; peak = 0
while time.time() - t0 < limit:
    time.sleep(3)
    ps = run('ps', '-o', 'rss=,%cpu=', '-p', str(pid)).stdout.split()
    if not ps: print('App 退出了'); break
    mb = int(ps[0]) // 1024; peak = max(peak, mb)
    if mb > 1800: print('内存太大，停掉', mb); os.kill(pid, signal.SIGKILL); break
    js = jobs()
    line = ' | '.join(f"{j.get('url','')[8:34]}:{j.get('state')}/{j.get('phase')}" for j in js)
    if line != last: print(int(time.time() - t0), f'{mb}MB cpu{ps[1]}', line); last = line
    if time.time() - t0 > n * 20: sim('io', u, 'screenshot', str(D / f's{n}.png'), t=20); n += 1
    if urls and len(js) >= len(urls) and all(j.get('state') in ('done', 'failed', 'fail', 'error') for j in js): break
print('最多用内存', peak, 'MB')
sim('io', u, 'screenshot', str(D / 'end.png'), t=20)
for j in jobs(): print(json.dumps({k: j.get(k) for k in ('title', 'url', 'state', 'fmt', 'size', 'err', 'fail', 'log')}, ensure_ascii=False)[:1800])
if (data / 'pages').exists():
    for f in sorted((data / 'pages').glob('*.txt')): print(f.name, f.read_text()[:2500])
    shutil.move(data / 'pages', D / 'pages')
for f in sorted(data.rglob('*')):
    if f.is_file() and 'Downloads' in str(f): print(f.relative_to(data), f.stat().st_size)
if (data / 'data/queue.json').exists(): shutil.copy(data / 'data/queue.json', D)
time.sleep(2)
for c in pathlib.Path.home().glob('Library/Logs/DiagnosticReports/Captae*'): print('崩溃报告', c.name); shutil.copy(c, D)
r = sim('spawn', u, 'log', 'show', '--last', f'{int(time.time()-T0)+5}s', '--info', '--style', 'compact', '--predicate', 'subsystem == "app.captae.mobile"', t=60)
(D / 'app.log').write_text(r.stdout); print(r.stdout[-3500:])
for f in ('stdout.log', 'stderr.log'):
    if (D / f).exists(): print(f, (D / f).read_text(errors='replace')[-1500:])
