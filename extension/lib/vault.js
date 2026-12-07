/* 保险箱：只有插件自己（后台服务进程、popup/ 下面的页面）读得到、写得进去的一小块存储，现在只放「我的 Captae 服务器」的地址和令牌（lib/server.js）。
 *
 * 用的是插件自己这个源（chrome-extension://<插件 ID>）的 IndexedDB：网页里的部件（content script）跑在网页的进程和网页的源里，够不着这里。
 * 不放在 chrome.storage.local：那里默认网页部件也能直接读、直接写（不经过后台的消息），拿到网页部件环境的脚本就能读走令牌、把服务器的地址换成别的。
 * Chrome 140 起可以用 chrome.storage.local.setAccessLevel 把它对网页部件关掉（background.js 开头也关了），更早的版本关不了，
 * 而清单里最低支持到 Chrome 111，所以令牌不能指望那一道。
 * 和 storage.local 一样：浏览器关了还在，插件卸载时一起清掉。 */
const DB = 'captae-vault', STORE = 'kv';

let opening = null;
function db() {
  if (!opening) {
    opening = new Promise((res, rej) => {
      const q = indexedDB.open(DB, 1);
      q.onupgradeneeded = () => { q.result.createObjectStore(STORE); };
      q.onsuccess = () => res(q.result);
      q.onerror = () => rej(q.error || new Error('vault: open failed'));
      q.onblocked = () => rej(new Error('vault: blocked'));
    });
  }
  return opening;
}

/** 在一个事务里做一件事，回这件事的结果。连接坏了（被浏览器关掉过）就重新打开再来一次 */
async function run(mode, fn) {
  for (let first = true; ; first = false) {
    try {
      const d = await db();
      return await new Promise((res, rej) => {
        const tx = d.transaction(STORE, mode);
        const q = fn(tx.objectStore(STORE));
        tx.oncomplete = () => res(q.result);
        tx.onerror = tx.onabort = () => rej(tx.error || q.error || new Error('vault: failed'));
      });
    } catch (e) {
      opening = null;
      if (!first) throw e;
    }
  }
}

export const vault = {
  /** 没存过是 undefined */
  get: k => run('readonly', s => s.get(k)),
  set: (k, v) => run('readwrite', s => s.put(v, k)).then(() => {}),
  remove: k => run('readwrite', s => s.delete(k)).then(() => {}),
};
