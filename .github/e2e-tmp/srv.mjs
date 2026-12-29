import http from 'http';
const seg = Buffer.alloc(188 * 3000, 0xff); for (let i = 0; i < seg.length; i += 188) { seg[i] = 0x47; seg[i + 1] = 0x1f; seg[i + 2] = 0xff; seg[i + 3] = 0x10; }
http.createServer((q, a) => {
  const u = q.url.split('?')[0]; a.on('error', () => {});
  if (/\.m3u8$/.test(u)) { const b = '#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:0\n' + Array.from({ length: 900 }, (_, i) => `#EXTINF:4.0,\n${i}.ts\n`).join('') + '#EXT-X-ENDLIST\n'; a.writeHead(200, { 'Content-Type': 'application/vnd.apple.mpegurl', 'Content-Length': b.length }); return a.end(q.method === 'HEAD' ? undefined : b); }
  setTimeout(() => { a.writeHead(200, { 'Content-Type': 'video/mp2t', 'Content-Length': seg.length }); a.end(q.method === 'HEAD' ? undefined : seg); }, 50 + Math.random() * 400);
}).listen(8099, '127.0.0.1');
