import { chromium } from 'playwright';
import { execSync, spawn, spawnSync } from 'child_process';
import fs from 'fs'; import path from 'path';
const S = 'C:\\e2e\\shots\\'; let n = 0;
const sleep = ms => new Promise(r => setTimeout(r, ms));
const ps = c => { const r = spawnSync('powershell', ['-NoProfile', '-Command', c], { encoding: 'utf8' }); return (r.stdout + r.stderr).trim(); };
const log = (...a) => console.log(...a);
const step = async (name, f) => { try { const r = await f(); log('✓', name, r === undefined ? '' : JSON.stringify(r)); return r; } catch (e) { log('✗', name, String(e.message || e).slice(0, 600)); await desk('fail-' + name.replace(/\W+/g, '_')).catch(() => {}); } };
async function desk(name) { ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing;$b=[Windows.Forms.SystemInformation]::VirtualScreen;$m=New-Object Drawing.Bitmap $b.Width,$b.Height;$g=[Drawing.Graphics]::FromImage($m);$g.CopyFromScreen(0,0,0,0,$m.Size);$m.Save('${S}${String(++n).padStart(2, '0')}-${name}.png')`); }
const loc = () => ps(`(Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*,HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\* -EA SilentlyContinue | ? DisplayName -like 'Captae*' | select -First 1 | % { $_.InstallLocation + '|' + $_.DisplayVersion + '|' + $_.UninstallString })`).replace(/"/g, '').split('|');
let browser, page, child, exe;
async function start() {
  ps(`foreach($h in 'HKCU','HKLM'){$k=$h+':\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments';New-Item -Force $k|Out-Null;Set-ItemProperty $k 'captae-desktop.exe' '--remote-debugging-port=9333 --remote-allow-origins=*'}`);
  child = spawn(exe, [], { env: { ...process.env, CAPTAE_LOG: 'debug', RUST_BACKTRACE: '1', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9333' }, detached: true, stdio: ['ignore', 'ignore', fs.openSync(S + 'app-' + (++n) + '.log', 'a')] }); child.on('exit', (c, g) => log('!! 桌面端退出', c, c && '0x' + (c >>> 0).toString(16), g));
  for (let i = 0; i < 30; i++) { try { browser = await chromium.connectOverCDP('http://127.0.0.1:9333'); break; } catch { await sleep(1000); } }
  if (!browser) throw new Error('CDP 连不上 ' + ps("(Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | select -First 1).CommandLine; netstat -ano | findstr 9333"));
  for (let i = 0; i < 30; i++) { page = browser.contexts().flatMap(c => c.pages()).find(p => /tauri|index/.test(p.url())); if (page) break; await sleep(500); }
  page.setDefaultTimeout(8000); await page.emulateMedia({ colorScheme: null, reducedMotion: null, forcedColors: null }); await sleep(4000);
}
async function stop() { await browser?.close().catch(() => {}); browser = null; ps(`Get-Process | ? Path -eq '${exe}' | % { $_.CloseMainWindow() }`); for (let i = 0; i < 15 && ps(`(Get-Process | ? Path -eq '${exe}').Count`) !== '0'; i++) await sleep(1000); const left = ps(`(Get-Process | ? Path -like '${path.dirname(exe)}*').Name -join ','`); if (left) log('退出后还在的进程：', left); await sleep(1500); }
const text = () => page.evaluate(() => document.body.innerText.replace(/\n+/g, ' | ').slice(0, 1500));
const cli = (...a) => { const r = spawnSync(path.join(path.dirname(exe), 'captae.exe'), a, { encoding: 'utf8', timeout: 240000 }); return (r.stdout + r.stderr).trim(); };
const nav = n => page.getByRole('button', { name: new RegExp('^' + n + '(\\s*\\d+)?$') }).first().click();
const box = () => page.locator('textarea, input[placeholder*="link"]').first();
const paste = async u => { await nav('Downloads'); await sleep(600); const b = box(); await b.click(); await b.fill(u); await sleep(900); await page.keyboard.press('Enter'); };

const inst = f => { const r = spawnSync(f, ['/S'], { timeout: 180000 }); return r.status; };
const setup = d => path.join(d, fs.readdirSync(d, { recursive: true }).find(f => /setup\.exe$/.test(f)));
const tree = d => { try { return fs.readdirSync(d, { recursive: true, withFileTypes: true }).filter(e => e.isFile()).map(e => path.join(e.parentPath || e.path, e.name)); } catch { return []; } };
const dirs = () => ['Videos', 'Music', 'Pictures', 'Downloads'].flatMap(x => tree(path.join(process.env.USERPROFILE, x)));
const http = await import('http'); const MP4 = 400 * 1024 * 1024;
http.createServer(async (q, a) => { const u = q.url.split('?')[0];
  if (u === '/slow.mp4') { const m = /bytes=(\d+)-(\d*)/.exec(q.headers.range || ''); const st = m ? +m[1] : 0, en = m && m[2] ? +m[2] : MP4 - 1; a.writeHead(m ? 206 : 200, { 'Content-Type': 'video/mp4', 'Accept-Ranges': 'bytes', 'Content-Length': en - st + 1, ...(m ? { 'Content-Range': `bytes ${st}-${en}/${MP4}` } : {}) }); if (q.method === 'HEAD') return a.end(); let left = en - st + 1; const t = setInterval(() => { const k = Math.min(left, 200000); a.write(Buffer.alloc(k, 1)); left -= k; if (left <= 0) { clearInterval(t); a.end(); } }, 200); a.on('close', () => clearInterval(t)); a.on('error', () => clearInterval(t)); return; }
  a.on('error', () => {}); try { const r = await fetch('https://test-streams.mux.dev' + u); const b = Buffer.from(await r.arrayBuffer()); if (/\.ts$/.test(u)) await sleep(2500); a.writeHead(r.status, { 'Content-Type': r.headers.get('content-type') || 'application/octet-stream', 'Content-Length': b.length }); a.end(q.method === 'HEAD' ? undefined : b); } catch { a.writeHead(502); a.end(); }
}).listen(8099, '127.0.0.1');

const which = process.argv[2];
ps(`$k='HKLM:\\SOFTWARE\\Microsoft\\Windows\\Windows Error Reporting\\LocalDumps';New-Item -Force $k|Out-Null;Set-ItemProperty $k DumpFolder 'C:\\e2e\\shots\\dumps';Set-ItemProperty $k DumpType 1 -Type DWord`);
await step('装', async () => { const st = inst(setup('C:\\e2e\\' + which)); const [d, v] = loc(); exe = path.join(d, 'captae-desktop.exe'); return { st, d, v }; });
await step('打开', async () => { await start(); await page.getByText('Skip', { exact: true }).click().catch(() => {}); await sleep(1000); });
for (const [i, wait] of [9000, 4000, 9000, 6000, 2500, 9000, 7000, 8000, 5000, 9000].entries()) await step('取消 M3U8 第 ' + (i + 1) + ' 次', async () => {
  if (child.exitCode !== null) { await start(); await page.getByText('Skip', { exact: true }).click().catch(() => {}); }
  log(ps(`Get-CimInstance Win32_Process | ? {$_.Name -match 'captae|yt-dlp|ffmpeg|aria2|deno|node'} | % { "$($_.ProcessId) <- $($_.ParentProcessId) $($_.Name)" }`));
  await paste('http://127.0.0.1:8099/x36xhzz/x36xhzz.m3u8'); await sleep(wait);
  log(ps(`Get-CimInstance Win32_Process | ? {$_.Name -match 'captae|yt-dlp|ffmpeg|aria2|deno|node|conhost'} | % { "$($_.ProcessId) <- $($_.ParentProcessId) $($_.Name)" }`));
  const b = await page.evaluate(() => { const b = [...document.querySelectorAll('button')].filter(b => b.innerText.trim() === 'Cancel').pop(); b?.click(); return !!b; });
  if (!b) { await page.getByRole('button', { name: 'More', exact: true }).nth(1).click(); await sleep(600); await page.locator('[role=menuitem]').filter({ hasText: /cancel/i }).first().click(); }
  await sleep(700); const c = page.getByRole('button', { name: 'Cancel download', exact: true }); if (await c.count()) await c.first().click();
  await sleep(4000); await desk('after-' + i); return { left: tree(path.join(path.dirname(exe), 'data', 'work')).length, code: child.exitCode, text: child.exitCode === null ? (await text()).slice(0, 700) : '' };
});
log(ps("Get-WinEvent -FilterHashtable @{LogName='Application';StartTime=(Get-Date).AddMinutes(-20)} -EA SilentlyContinue | ? {$_.Message -match 'captae'} | select -First 5 | % Message"));
process.exit(0);
