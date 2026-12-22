/* 存网页时，网页部件（content.js）能往 Captae 的暂存文件夹写什么（2026-12-08 安全扫描 F11）。
 * 原来编号由网页部件自己起、写什么都收：网页所在的进程被攻破时，能一直往硬盘上写、把任意文件放进素材库、让 Captae 打开任意一个复刻。
 * 现在编号由后台发，只在用户正看着的那个标签页发，一个标签页同时只有一份；只收存网页的那两个文件，大小和次数都有上限。
 * 服务进程随时会被浏览器停掉，记在 store（chrome.storage.session，只在内存里）。 */
export const PAGE_FILES = ['page.html', 'thumb.jpg'];
const MAX_BYTES = 512 * 1024 * 1024;
const EVERY = 10 * 60e3, MAX_SAVES = 30;
const KEY = 'saves';

/** 网页部件发来的一块有多大：文字按 UTF-8 最多 3 字节一个字算 */
export const sizeOf = m => (typeof m.text === 'string' ? m.text.length * 3 : typeof m.b64 === 'string' ? m.b64.length * 0.75 : 0);

/** store：{ get(k), set(o) }，和 chrome.storage.session 一样；now、uuid 测试时换 */
export function createSaves(store, { now = Date.now, uuid = () => crypto.randomUUID() } = {}) {
  let line = Promise.resolve();
  // 读、改、写排着队做：几条消息同时到时不互相盖掉
  const change = f => (line = line.catch(() => {}).then(async () => {
    const all = (await store.get(KEY))[KEY] || {};
    const v = f(all);
    await store.set({ [KEY]: all });
    return v;
  }));
  const own = (all, tab, session) => {
    const s = all[tab];
    if (!s || !session || s.session !== session) throw new Error('unknown save');
    return s;
  };
  return {
    /** 开始存这个标签页：返回 { session, old }，old 是这个标签页上一份没存完的编号（要删掉暂存），没有是空的 */
    begin: tab => change(all => {
      const s = all[tab] || {};
      const times = (s.times || []).filter(t => now() - t < EVERY);
      if (times.length >= MAX_SAVES) throw new Error('too many saves');
      all[tab] = { session: uuid(), bytes: 0, times: [...times, now()] };
      return { session: all[tab].session, old: s.session || '' };
    }),
    /** 要写一块：不是这个标签页的、不是那两个文件的、加起来太大的都报错 */
    put: (tab, session, path, size) => change(all => {
      const s = own(all, tab, session);
      if (!PAGE_FILES.includes(path)) throw new Error('bad path');
      if (s.bytes + size > MAX_BYTES) throw new Error('too big');
      s.bytes += size;
    }),
    /** 放进素材库了、不要了：这个编号不再能用 */
    end: (tab, session) => change(all => { own(all, tab, session).session = ''; }),
    check: (tab, session) => change(all => { own(all, tab, session); }),
    forget: tab => change(all => { delete all[tab]; }),
  };
}
