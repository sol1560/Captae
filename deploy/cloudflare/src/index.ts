// Captae 在 Cloudflare Containers 上：包在容器外面的 Worker。
//
//   浏览器 ──> Worker ──┬─ /r2/<键>?exp=&sig=      限时地址：验签以后直接从 R2 给文件（播放、下载到这台设备）。不经过 Durable Object，不叫醒容器
//                       ├─ /internal/*             容器的内部入口，不给外面（404）
//                       └─ 别的全部 ──> Durable Object ──> 容器里的 captae-server（界面、接口、事件的 WebSocket）
//   容器 ──> http://s3.captae/…                    S3 网关：容器里的 Litestream 和「存到哪」用它读写 R2（用绑定，容器里没有任何密钥）
//   容器 ──> http://s3.captae/-/sign               要一个限时地址（签名用的密钥在 R2 里，只有 Worker 读）
//   容器 ──> http://db-restore.captae/…            同一个网关的只读版本，启动时取回素材库用（列目录用一次 R2 列表回答）
//   容器 ──> http://wake.captae/busy               容器从闲变成忙时叫一声（Durable Object 接着问它忙不忙）
//   定时触发                                        看一眼 R2 里记的「最早到期的订阅什么时候到期」：到了才去找 Durable Object 把容器叫醒查订阅
//
// 休眠：容器在最后一个请求之后过 SLEEP_AFTER_SECONDS（再加平台自己的一两分钟）就停，磁盘清空；素材库由 Litestream 持续复制到 R2，
// 下次有请求时取回来（几秒）。有活在干时（下载、转换、字幕、导出、上传、往 R2 传）Durable Object 的闹钟每 20 秒问一次，忙就把休眠时间重设。
//
// 写法照官方文档的 Durable Object Container API（`durable_object` 调度策略），每一条都在真的账号上量过（docs/DESIGN.md 17.10）。
// 这里没有任何管理接口、后门：能做的只有上面这几样。
import { DurableObject, WorkerEntrypoint } from "cloudflare:workers";

interface Env {
	BUCKET: R2Bucket;
	/** 机型：standard-1（默认）、basic、standard-2……；lite 不能用（内存不够） */
	INSTANCE_TYPE?: string;
	/** 最后一个请求之后多少秒让容器停（默认 120） */
	SLEEP_AFTER_SECONDS?: string;
	/** 预设的认领码（16 个字母或数字）。不设的话容器启动时把认领码打在日志里 */
	SETUP_TOKEN?: string;
	/** 固定的对外地址（https://captae.example.com）。不设就按浏览器打开的那个地址来（workers.dev 的和自己的域名都认） */
	CAPTAE_ORIGIN?: string;
	/** 另外要给容器的环境变量（比如 {"CAPTAE_LOG": "debug"}） */
	CONTAINER_ENV?: Record<string, string>;
	/** "1"：网关每个请求打一行日志（排查用） */
	DEBUG_GATEWAY?: string;
}

/** 容器里 captae-server 听的端口 */
const PORT = 8787;
/** 只有一个主人，所以只有一个 Durable Object、一个容器 */
const INSTANCE = "main";
/** 闹钟多久问一次容器忙不忙 */
const POLL_MS = 20_000;
/** R2 里的两个「桶」（其实是键的前缀）：素材文件和封面、素材库的复制。网关只认这两个 */
const MEDIA = "media";
const DB = "db";
/** 限时地址的签名密钥放在 R2 的这个键下面（第一次用时生成）。网关和限时地址都够不着这个前缀 */
const SIGN_KEY_OBJECT = "_captae/url-signing-key";
/** 最早到期的订阅什么时候到期（毫秒时间戳的文字；没有订阅时没有这个对象）。Durable Object 写，定时触发读：
 *  没到期时定时触发不去碰 Durable Object（碰它算一次活动，会把容器休眠的倒计时重新算） */
const NEXT_DUE_OBJECT = "_captae/next-due";

// ------------------------------------------------------------------ 小工具

const text = (body: string, status: number) => new Response(body, { status, headers: { "Content-Type": "text/plain; charset=utf-8", "X-Content-Type-Options": "nosniff" } });
const notFound = () => text("Not found", 404);

function sameText(a: string, b: string): boolean {
	if (a.length !== b.length) return false;
	let d = 0;
	for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
	return d === 0;
}

const hex = (buf: ArrayBuffer | Uint8Array) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");

async function hmacHex(key: string, msg: string): Promise<string> {
	const k = await crypto.subtle.importKey("raw", new TextEncoder().encode(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
	return hex(await crypto.subtle.sign("HMAC", k, new TextEncoder().encode(msg)));
}

/** 键里每一段各自编码，斜杠留着 */
const encodeKey = (key: string) => key.split("/").map(encodeURIComponent).join("/");

let signingKey: string | undefined;
/** 限时地址的签名密钥：R2 里有就用，没有就生成一个存进去。这个 Worker 实例里记着，不用每次读 */
async function urlSigningKey(env: Env): Promise<string> {
	if (signingKey) return signingKey;
	const got = await env.BUCKET.get(SIGN_KEY_OBJECT);
	if (got) return (signingKey = (await got.text()).trim());
	await env.BUCKET.put(SIGN_KEY_OBJECT, hex(crypto.getRandomValues(new Uint8Array(32))));
	// 再读一遍：两个实例同时第一次用时，都以存进去的那个为准
	const again = await env.BUCKET.get(SIGN_KEY_OBJECT);
	if (!again) throw new Error("签名密钥没存进 R2");
	return (signingKey = (await again.text()).trim());
}

// ------------------------------------------------------------------ 从 R2 给文件（带 Range）

/** 浏览器能直接放、直接看的类型。别的一律按下载给 */
const MIME: Record<string, string> = {
	mp4: "video/mp4", m4v: "video/mp4", mov: "video/quicktime", webm: "video/webm", mkv: "video/x-matroska",
	mp3: "audio/mpeg", m4a: "audio/mp4", aac: "audio/mp4", flac: "audio/flac", wav: "audio/wav", ogg: "audio/ogg", opus: "audio/ogg",
	jpg: "image/jpeg", jpeg: "image/jpeg", png: "image/png", gif: "image/gif", webp: "image/webp",
	srt: "text/plain; charset=utf-8", vtt: "text/plain; charset=utf-8", txt: "text/plain; charset=utf-8",
};

/** 把 R2 里的一个对象给出去。`plain`：给容器的网关用（不加给浏览器看的那几个头） */
async function serveObject(bucket: R2Bucket, key: string, request: Request, opts: { attach?: boolean; plain?: boolean } = {}): Promise<Response> {
	let obj: R2ObjectBody | R2Object | null;
	try {
		obj = await bucket.get(key, { range: request.headers, onlyIf: request.headers });
	} catch {
		// Range 不合法（起点超过文件大小）
		const head = await bucket.head(key);
		if (!head) return notFound();
		return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${head.size}` } });
	}
	if (!obj) return notFound();
	const h = new Headers();
	h.set("Accept-Ranges", "bytes");
	h.set("ETag", obj.httpEtag);
	h.set("Last-Modified", obj.uploaded.toUTCString());
	if (opts.plain) {
		h.set("Content-Type", obj.httpMetadata?.contentType ?? "application/octet-stream");
	} else {
		const ext = key.split(".").pop()?.toLowerCase() ?? "";
		const type = MIME[ext];
		h.set("Content-Type", type ?? "application/octet-stream");
		h.set("X-Content-Type-Options", "nosniff");
		// 素材是主人自己的东西：不让中间的缓存留着，浏览器每次用之前核对一下
		h.set("Cache-Control", "private, no-cache");
		h.set("Cross-Origin-Resource-Policy", "same-origin");
		// 认不出的类型（能当网页执行的也在里面）：按下载给，再套一层沙盒。服务器本来就不给这些类型签限时地址，这里是第二道
		if (!type) h.set("Content-Security-Policy", "sandbox");
		if (opts.attach || !type) h.set("Content-Disposition", `attachment; filename*=UTF-8''${encodeURIComponent(key.split("/").pop() ?? "file")}`);
	}
	if (!("body" in obj)) return new Response(null, { status: 304, headers: h });
	const r = obj.range as { offset?: number; length?: number; suffix?: number } | undefined;
	if (request.headers.has("range") && r) {
		const offset = r.offset ?? (r.suffix !== undefined ? Math.max(0, obj.size - r.suffix) : 0);
		const length = r.length ?? obj.size - offset;
		h.set("Content-Range", `bytes ${offset}-${offset + length - 1}/${obj.size}`);
		h.set("Content-Length", String(length));
		return new Response(obj.body, { status: 206, headers: h });
	}
	h.set("Content-Length", String(obj.size));
	return new Response(obj.body, { status: 200, headers: h });
}

/** 限时地址 `/r2/media/<键>?exp=<到期的秒>&sig=<签名>[&dl=1]`：只认素材文件和封面（media/files/、media/thumbs/），签名和期限都对才给 */
async function serveSigned(request: Request, env: Env, url: URL): Promise<Response> {
	if (request.method !== "GET" && request.method !== "HEAD") return text("Method not allowed", 405);
	let key: string;
	try {
		key = decodeURIComponent(url.pathname.slice("/r2/".length));
	} catch {
		return notFound();
	}
	if (!(key.startsWith(`${MEDIA}/files/`) || key.startsWith(`${MEDIA}/thumbs/`)) || key.includes("/../")) return notFound();
	const exp = Number(url.searchParams.get("exp"));
	const sig = url.searchParams.get("sig") ?? "";
	if (!Number.isFinite(exp) || exp * 1000 < Date.now()) return text("This link has expired. Open the file again from Captae.", 403);
	if (!sameText(sig, await hmacHex(await urlSigningKey(env), `${key}\n${exp}`))) return text("Forbidden", 403);
	return serveObject(env.BUCKET, key, request, { attach: url.searchParams.has("dl") });
}

// ------------------------------------------------------------------ 容器访问 R2 的网关

type Listed = { key: string; size: number; etag: string; uploaded: string };
let dbSnapshot: { epoch: number; at: number; objects: Promise<Listed[]> } | undefined;
/** db/ 下面的全部对象，按键排好（只给取回素材库那个只读的地址用，见 R2Gateway.restore）。
 *  按「容器的哪一次启动」记着（`epoch`）：同一次启动里的二十来个列目录请求共用一份，下一次启动一定重新列
 *  （只按时间记的话，两次启动挨得很近时第二次会拿到上一次启动时的旧列表，取回来的库就少了最后几笔） */
function dbListing(bucket: R2Bucket, epoch: number): Promise<Listed[]> {
	if (dbSnapshot && dbSnapshot.epoch === epoch && Date.now() - dbSnapshot.at < 60_000) return dbSnapshot.objects;
	const objects = (async () => {
		const out: Listed[] = [];
		let cursor: string | undefined;
		do {
			const l = await bucket.list({ prefix: `${DB}/`, cursor });
			for (const o of l.objects) out.push({ key: o.key, size: o.size, etag: o.httpEtag, uploaded: o.uploaded.toISOString() });
			cursor = l.truncated ? l.cursor : undefined;
		} while (cursor);
		return out.sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
	})();
	dbSnapshot = { epoch, at: Date.now(), objects };
	// 没列成的不记着
	objects.catch(() => (dbSnapshot = undefined));
	return objects;
}

const xmlEscape = (s: string) => s.replace(/[<>&"]/g, (c) => ({ "<": "&lt;", ">": "&gt;", "&": "&amp;", '"': "&quot;" })[c]!);
const xmlUnescape = (s: string) => s.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&amp;/g, "&");
const XMLNS = 'xmlns="http://s3.amazonaws.com/doc/2006-03-01/"';
const xml = (body: string, status = 200) => new Response('<?xml version="1.0" encoding="UTF-8"?>' + body, { status, headers: { "Content-Type": "application/xml" } });
const s3Error = (status: number, code: string, message = code) => xml(`<Error><Code>${code}</Code><Message>${xmlEscape(message)}</Message></Error>`, status);

/** 容器里发往 http://s3.captae 的请求到这里：一个最小的 S3 兼容接口（路径风格 `/<桶>/<键>`），读写落到 R2 绑定上，R2 里的键是「<桶>/<键>」。
 *  不验签名：只有容器经出站拦截才够得着它，公网上没有这个地址。只认 media、db 两个桶。
 *  做了的：PutObject、GetObject（带 Range）、HeadObject、DeleteObject、ListObjectsV2、DeleteObjects、分段上传（开始、传一段、拼起来、放弃）。
 *  没做的：ListParts（R2 绑定没有这个问法，回 501，Captae 用自己记的段）、带尾部校验的分块上传（STREAMING-…，回 501） */
export class R2Gateway extends WorkerEntrypoint<Env, { restore?: boolean; epoch?: number }> {
	async fetch(request: Request): Promise<Response> {
		const url = new URL(request.url);
		const t0 = Date.now();
		let res: Response;
		try {
			if (this.ctx.props?.restore) res = await this.restore(request, url);
			else res = url.pathname === "/-/sign" ? await this.sign(url) : await this.s3(request, url);
		} catch (e) {
			console.error("R2 网关出错", request.method, url.pathname, String(e));
			res = s3Error(500, "InternalError", String(e));
		}
		if (this.env.DEBUG_GATEWAY === "1") console.log("网关", request.method, url.pathname + url.search.slice(0, 80), res.status, `${Date.now() - t0}ms`);
		return res;
	}

	/** `/-/sign?bucket=media&key=<键>&ttl=<秒>[&dl=1]` → `{"url": "/r2/media/<键>?exp=…&sig=…"}`（相对页面那个域名的地址） */
	private async sign(url: URL): Promise<Response> {
		const bucket = url.searchParams.get("bucket") ?? "";
		const key = url.searchParams.get("key") ?? "";
		const ttl = Math.min(Math.max(Number(url.searchParams.get("ttl")) || 3600, 60), 7 * 86400);
		if (bucket !== MEDIA || !(key.startsWith("files/") || key.startsWith("thumbs/"))) return s3Error(403, "AccessDenied");
		const full = `${bucket}/${key}`;
		const exp = Math.floor(Date.now() / 1000) + ttl;
		const sig = await hmacHex(await urlSigningKey(this.env), `${full}\n${exp}`);
		return Response.json({ url: `/r2/${encodeKey(full)}?exp=${exp}&sig=${sig}${url.searchParams.has("dl") ? "&dl=1" : ""}` });
	}

	/** 只读的那个地址（http://db-restore.captae），容器启动时取回素材库用。Litestream 取回时把 10 层目录各列两遍、再列一次代数，
	 *  二十来个请求一个接一个发；这里把 db/ 下面整个列一次（就几十个对象），这一次启动里的那些请求都从这一份里答。
	 *  这时还没有人往 db/ 里写（上一个容器已经停了，这一个还没开始复制），所以这一份不会过时。只认读，别的一律拒绝 */
	private async restore(request: Request, url: URL): Promise<Response> {
		if (request.method !== "GET" && request.method !== "HEAD") return s3Error(403, "AccessDenied", "this endpoint is read-only");
		const q = url.searchParams;
		const path = decodeURIComponent(url.pathname).replace(/^\/+/, "");
		if (path !== DB || request.method !== "GET" || !q.has("list-type")) return this.s3(request, url);
		const all = await dbListing(this.env.BUCKET, this.ctx.props?.epoch ?? 0);
		const prefix = `${DB}/${q.get("prefix") ?? ""}`;
		const delimiter = q.get("delimiter");
		const enc = q.get("encoding-type") === "url" ? encodeKey : xmlEscape;
		const strip = (k: string) => k.slice(DB.length + 1);
		const objects: typeof all = [];
		const prefixes = new Set<string>();
		for (const o of all) {
			if (!o.key.startsWith(prefix)) continue;
			const cut = delimiter ? o.key.indexOf(delimiter, prefix.length) : -1;
			if (cut >= 0) prefixes.add(o.key.slice(0, cut + delimiter!.length));
			else objects.push(o);
		}
		return xml(
			`<ListBucketResult ${XMLNS}><Name>${DB}</Name><Prefix>${enc(q.get("prefix") ?? "")}</Prefix>` +
				(delimiter ? `<Delimiter>${enc(delimiter)}</Delimiter>` : "") +
				`<KeyCount>${objects.length + prefixes.size}</KeyCount><MaxKeys>${Math.max(objects.length + prefixes.size, 1000)}</MaxKeys>` +
				(q.get("encoding-type") === "url" ? "<EncodingType>url</EncodingType>" : "") +
				"<IsTruncated>false</IsTruncated>" +
				objects.map((o) => `<Contents><Key>${enc(strip(o.key))}</Key><LastModified>${o.uploaded}</LastModified><ETag>${xmlEscape(o.etag)}</ETag><Size>${o.size}</Size><StorageClass>STANDARD</StorageClass></Contents>`).join("") +
				[...prefixes].map((d) => `<CommonPrefixes><Prefix>${enc(strip(d))}</Prefix></CommonPrefixes>`).join("") +
				"</ListBucketResult>",
		);
	}

	private async s3(request: Request, url: URL): Promise<Response> {
		const b = this.env.BUCKET;
		const q = url.searchParams;
		const path = decodeURIComponent(url.pathname).replace(/^\/+/, "");
		const slash = path.indexOf("/");
		const bucket = slash < 0 ? path : path.slice(0, slash);
		const key = slash < 0 ? "" : path.slice(slash + 1);
		if (bucket !== MEDIA && bucket !== DB) return s3Error(404, "NoSuchBucket");
		if ((request.headers.get("x-amz-content-sha256") ?? "").startsWith("STREAMING-")) return s3Error(501, "NotImplemented", "aws-chunked uploads are not supported by this gateway");
		const full = `${bucket}/${key}`;

		// ---- 桶本身：在不在、列、一次删几个
		if (!key) {
			if (request.method === "HEAD") return new Response(null, { status: 200 });
			if (request.method === "POST" && q.has("delete")) {
				const keys = [...(await request.text()).matchAll(/<Key>([^<]*)<\/Key>/g)].map((m) => xmlUnescape(m[1]));
				if (keys.length) await b.delete(keys.map((k) => `${bucket}/${k}`));
				return xml(`<DeleteResult ${XMLNS}>${keys.map((k) => `<Deleted><Key>${xmlEscape(k)}</Key></Deleted>`).join("")}</DeleteResult>`);
			}
			if (request.method === "GET") {
				const prefix = q.get("prefix") ?? "";
				const delimiter = q.get("delimiter") ?? undefined;
				const urlEncoded = q.get("encoding-type") === "url";
				const enc = urlEncoded ? encodeKey : xmlEscape;
				const strip = (k: string) => k.slice(bucket.length + 1);
				const l = await b.list({
					prefix: `${bucket}/${prefix}`,
					delimiter,
					cursor: q.get("continuation-token") ?? undefined,
					limit: Math.min(Number(q.get("max-keys") ?? 1000) || 1000, 1000),
					startAfter: q.get("start-after") ? `${bucket}/${q.get("start-after")}` : undefined,
				});
				return xml(
					`<ListBucketResult ${XMLNS}><Name>${xmlEscape(bucket)}</Name><Prefix>${enc(prefix)}</Prefix>` +
						(delimiter ? `<Delimiter>${enc(delimiter)}</Delimiter>` : "") +
						`<KeyCount>${l.objects.length + l.delimitedPrefixes.length}</KeyCount><MaxKeys>1000</MaxKeys>` +
						(urlEncoded ? "<EncodingType>url</EncodingType>" : "") +
						`<IsTruncated>${l.truncated}</IsTruncated>` +
						(l.truncated ? `<NextContinuationToken>${xmlEscape(l.cursor)}</NextContinuationToken>` : "") +
						l.objects.map((o) => `<Contents><Key>${enc(strip(o.key))}</Key><LastModified>${o.uploaded.toISOString()}</LastModified><ETag>${xmlEscape(o.httpEtag)}</ETag><Size>${o.size}</Size><StorageClass>STANDARD</StorageClass></Contents>`).join("") +
						l.delimitedPrefixes.map((d) => `<CommonPrefixes><Prefix>${enc(strip(d))}</Prefix></CommonPrefixes>`).join("") +
						"</ListBucketResult>",
				);
			}
			return s3Error(405, "MethodNotAllowed");
		}

		// ---- 对象
		const customMetadata: Record<string, string> = {};
		for (const [k, v] of request.headers) if (k.startsWith("x-amz-meta-")) customMetadata[k.slice(11)] = v;
		const httpMetadata = { contentType: request.headers.get("content-type") ?? undefined };
		switch (request.method) {
			case "PUT": {
				if (q.has("partNumber")) {
					const part = await b.resumeMultipartUpload(full, q.get("uploadId") ?? "").uploadPart(Number(q.get("partNumber")), request.body!);
					return new Response(null, { status: 200, headers: { ETag: `"${part.etag}"` } });
				}
				const o = await b.put(full, request.body, { customMetadata, httpMetadata });
				return new Response(null, { status: 200, headers: { ETag: o?.httpEtag ?? '""' } });
			}
			case "POST": {
				if (q.has("uploads")) {
					const up = await b.createMultipartUpload(full, { customMetadata, httpMetadata });
					return xml(`<InitiateMultipartUploadResult ${XMLNS}><Bucket>${xmlEscape(bucket)}</Bucket><Key>${xmlEscape(key)}</Key><UploadId>${xmlEscape(up.uploadId)}</UploadId></InitiateMultipartUploadResult>`);
				}
				if (q.has("uploadId")) {
					const body = await request.text();
					const parts = [...body.matchAll(/<Part>([\s\S]*?)<\/Part>/g)].map((m) => ({
						partNumber: Number(/<PartNumber>(\d+)</.exec(m[1])?.[1]),
						etag: xmlUnescape(/<ETag>([^<]*)</.exec(m[1])?.[1] ?? "").replace(/"/g, ""),
					}));
					try {
						const o = await b.resumeMultipartUpload(full, q.get("uploadId") ?? "").complete(parts);
						return xml(`<CompleteMultipartUploadResult ${XMLNS}><Bucket>${xmlEscape(bucket)}</Bucket><Key>${xmlEscape(key)}</Key><ETag>${xmlEscape(o.httpEtag)}</ETag></CompleteMultipartUploadResult>`);
					} catch (e) {
						// 这次分段上传已经不在了，或者段对不上
						return s3Error(/does not exist|10024|NoSuchUpload/i.test(String(e)) ? 404 : 400, /does not exist|10024|NoSuchUpload/i.test(String(e)) ? "NoSuchUpload" : "InvalidPart", String(e));
					}
				}
				return s3Error(405, "MethodNotAllowed");
			}
			case "DELETE":
				if (q.has("uploadId")) await b.resumeMultipartUpload(full, q.get("uploadId") ?? "").abort().catch(() => undefined);
				else await b.delete(full);
				return new Response(null, { status: 204 });
			case "HEAD": {
				const o = await b.head(full);
				if (!o) return new Response(null, { status: 404 });
				const h = new Headers({ "Content-Length": String(o.size), ETag: o.httpEtag, "Accept-Ranges": "bytes", "Last-Modified": o.uploaded.toUTCString(), "Content-Type": o.httpMetadata?.contentType ?? "application/octet-stream" });
				for (const [k, v] of Object.entries(o.customMetadata ?? {})) h.set(`x-amz-meta-${k}`, v);
				return new Response(null, { status: 200, headers: h });
			}
			case "GET": {
				// 「这次分段上传已经有哪几段」：R2 绑定问不了
				if (q.has("uploadId")) return s3Error(501, "NotImplemented", "ListParts is not supported by this gateway");
				const res = await serveObject(b, full, request, { plain: true });
				return res.status === 404 ? s3Error(404, "NoSuchKey") : res;
			}
		}
		return s3Error(405, "MethodNotAllowed");
	}
}

/** 容器里发往 http://wake.captae 的请求到这里：容器从闲变成忙了，让 Durable Object 接着问它忙不忙 */
export class Wake extends WorkerEntrypoint<Env> {
	async fetch(request: Request): Promise<Response> {
		await stub(this.ctx).noteBusy(request.headers.get("x-captae-internal") ?? "");
		return new Response("ok");
	}
}

// ------------------------------------------------------------------ 容器背后的 Durable Object

type Busy = { busy?: boolean; nextDue?: number | null; boot?: unknown; error?: string };

export class CaptaeContainer extends DurableObject<Env> {
	private starting: Promise<void> | undefined;
	private watching: Promise<void> | undefined;
	/** 这个对象在内存里期间确认过容器的端口能用 */
	private ready = false;
	private key: string | undefined;

	constructor(ctx: DurableObjectState, env: Env) {
		super(ctx, env);
		const container = ctx.container;
		if (container?.running) {
			// 对象重启以后（重新部署、被换出内存）休眠时间和退出监视都要重新设
			void ctx.blockConcurrencyWhile(async () => {
				await container.setInactivityTimeout(this.sleepAfterMs());
			});
			this.watchExit();
		}
	}

	private sleepAfterMs(): number {
		const s = Number(this.env.SLEEP_AFTER_SECONDS);
		return (Number.isFinite(s) && s >= 30 ? Math.min(s, 6 * 3600) : 120) * 1000;
	}

	/** 「忙不忙」那个内部入口的口令：这个对象自己生成、存着，启动容器时交给它。只有它们两个知道 */
	private async internalKey(): Promise<string> {
		if (this.key) return this.key;
		let k = await this.ctx.storage.get<string>("internalKey");
		if (!k) {
			k = hex(crypto.getRandomValues(new Uint8Array(24)));
			await this.ctx.storage.put("internalKey", k);
		}
		return (this.key = k);
	}

	/** 所有从外面来的请求：容器没醒就先叫醒，再原样转进去（WebSocket、带 Range 的都一样） */
	async fetch(request: Request): Promise<Response> {
		try {
			await this.ensureStarted();
		} catch (e) {
			console.error("容器没起来", String(e));
			return text("Captae is starting up and did not get ready in time. Reload this page in a moment.", 503);
		}
		const url = new URL(request.url);
		// 对外地址交给服务器自己按 Host 判断（workers.dev 的和自己的域名都认）：主机名原样带进去，协议放在 X-Forwarded-Proto 里。
		// 来源地址用 Cloudflare 给的那个（登录的限速按它分），外面带来的 X-Forwarded-*、内部口令的头一律换掉
		const target = new URL(url.pathname + url.search, `http://${url.host}`);
		const inner = new Request(target, request);
		inner.headers.set("X-Forwarded-Proto", url.protocol.replace(":", ""));
		inner.headers.set("X-Forwarded-For", request.headers.get("CF-Connecting-IP") ?? "0.0.0.0");
		inner.headers.delete("x-captae-internal");
		return this.ctx.container!.getTcpPort(PORT).fetch(inner);
	}

	/** 另外要给容器的环境变量。正式的没有；留给套在外面的代码（验证时用的那一层）换 */
	protected async extraEnv(): Promise<Record<string, string>> {
		return {};
	}

	private ensureStarted(): Promise<void> {
		if (this.ready && this.ctx.container!.running) return this.arm();
		// 同时进来的请求共用一次启动
		this.starting ??= this.start().finally(() => {
			this.starting = undefined;
		});
		return this.starting;
	}

	/** 没有闹钟就定一个：20 秒后问一次容器忙不忙 */
	private async arm(): Promise<void> {
		if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + POLL_MS);
	}

	private async start(): Promise<void> {
		const container = this.ctx.container;
		if (!container) throw new Error("这个 Durable Object 没有配容器");
		const t0 = Date.now();
		if (!container.running) {
			const exports = (this.ctx as unknown as { exports: Record<string, (o: { props: unknown }) => Fetcher> }).exports;
			// 容器里发往这两个主机名的 HTTP 请求由 Worker 接住
			await container.interceptOutboundHttp("s3.captae", exports.R2Gateway({ props: {} }));
			// epoch：这一次启动的记号，只读的那个地址按它记目录列表
			await container.interceptOutboundHttp("db-restore.captae", exports.R2Gateway({ props: { restore: true, epoch: t0 } }));
			await container.interceptOutboundHttp("wake.captae", exports.Wake({ props: {} }));
			const env: Record<string, string> = {
				CAPTAE_DEPLOY: "cloudflare",
				// 前面只有这个 Worker 一层：来源地址取 X-Forwarded-For，协议信 X-Forwarded-Proto
				CAPTAE_TRUST_PROXY: "1",
				CAPTAE_INTERNAL_KEY: await this.internalKey(),
				CAPTAE_BUSY_HOOK: "http://wake.captae/busy",
				// 磁盘是临时的：自动更新下来的下载引擎留不住（每次醒来都要重下一遍）。这里靠换镜像更新
				CAPTAE_ENGINE_UPDATE: "off",
				// 从浏览器上传：Cloudflare 对一个请求的正文有上限（免费和 Pro 的域名是 100 MB，workers.dev 也是），界面发之前就按这个数拦
				CAPTAE_UPLOAD_MAX_MB: "95",
				// 下完的文件存到 R2（经网关，不放密钥）
				CAPTAE_S3_GATEWAY: "http://s3.captae",
				CAPTAE_S3_BUCKET: MEDIA,
				CAPTAE_S3_PROVIDER: "Cloudflare R2",
				...(this.env.CONTAINER_ENV ?? {}),
				...(await this.extraEnv()),
			};
			if (this.env.CAPTAE_ORIGIN) env.CAPTAE_ORIGIN = this.env.CAPTAE_ORIGIN;
			if (this.env.SETUP_TOKEN) env.CAPTAE_SETUP_TOKEN = this.env.SETUP_TOKEN;
			container.start({ image: (container as unknown as { images: Record<string, string> }).images.base, instance: (this.env.INSTANCE_TYPE || "standard-1") as "standard-1", enableInternet: true, env });
		}
		this.watchExit();
		await container.setInactivityTimeout(this.sleepAfterMs());
		// running 只说明要求启动了：等到服务器真的能接请求（取回库要几秒）
		const port = container.getTcpPort(PORT);
		let last: unknown;
		for (let i = 0; i < 600; i++) {
			try {
				const r = await port.fetch("http://container/healthz", { signal: AbortSignal.timeout(1000) });
				await r.body?.cancel();
				if (r.ok) {
					this.ready = true;
					await this.ctx.storage.put("lastStart", { at: t0, readyMs: Date.now() - t0 });
					// 马上问一次：记下下一次订阅到期的时间和启动脚本记的数（取回库用了多久）
					await this.remember(await this.ask("/internal/busy"));
					return this.arm();
				}
				last = `健康检查回的是 ${r.status}`;
			} catch (e) {
				last = e;
			}
			if (!container.running) break;
			await scheduler.wait(100);
		}
		throw new Error(`容器的端口一直没准备好：${String(last)}`);
	}

	private watchExit(): void {
		if (this.watching) return;
		this.watching = this.ctx
			.container!.monitor()
			.catch((e: unknown) => console.error("容器退出时出错", String(e)))
			.finally(() => {
				this.watching = undefined;
				this.ready = false;
			});
		this.ctx.waitUntil(this.watching);
	}

	private async ask(path: string, method = "GET"): Promise<Busy> {
		try {
			const r = await this.ctx.container!.getTcpPort(PORT).fetch(`http://container${path}`, { method, headers: { "x-captae-internal": await this.internalKey() }, signal: AbortSignal.timeout(3000) });
			if (!r.ok) return { error: `HTTP ${r.status}` };
			return await r.json();
		} catch (e) {
			return { error: String(e) };
		}
	}

	/** 记下最早到期的订阅什么时候到期（容器睡着以后，定时触发到了这个时间才把它叫醒）。变了才写；R2 里那一份是给定时触发看的 */
	private async remember(b: Busy): Promise<void> {
		if (b.error || b.nextDue === undefined) return;
		const cur = await this.ctx.storage.get<number | null>("nextDue");
		if (cur !== b.nextDue) {
			if (typeof b.nextDue === "number") await this.env.BUCKET.put(NEXT_DUE_OBJECT, String(b.nextDue));
			else await this.env.BUCKET.delete(NEXT_DUE_OBJECT);
			await this.ctx.storage.put("nextDue", b.nextDue);
		}
		if (b.boot !== undefined) await this.ctx.storage.put("boot", b.boot);
	}

	/** 连着几次没问通「忙不忙」（见 alarm） */
	private askFails = 0;

	/** 保活：容器里有活在干时每 20 秒问一次，忙就把休眠时间重新设一遍；闲下来就不再定闹钟，让它自己睡 */
	async alarm(): Promise<void> {
		const container = this.ctx.container;
		if (!container?.running) return;
		const b = await this.ask("/internal/busy");
		if (b.error) {
			// 这一次没问通（容器正忙着写库时那个接口会慢，超过 3 秒就算没问通）：不是「闲下来了」。闹钟是有活在干时才定的，
			// 所以照忙着算、接着保活、下一轮再问；原来这里直接不再定闹钟，页面又没开着的话就没有东西再来问，
			// 过了休眠时间容器被停掉，下到一半的任务要等主人下次打开页面。连着 5 次都问不通才放手（真卡死了不该一直保着）
			if (++this.askFails <= 5) {
				await container.setInactivityTimeout(this.sleepAfterMs());
				await this.ctx.storage.setAlarm(Date.now() + POLL_MS);
			} else {
				console.error("连着几次没问通容器忙不忙，不再保活", b.error);
			}
			return;
		}
		this.askFails = 0;
		await this.remember(b);
		if (b.busy) {
			await container.setInactivityTimeout(this.sleepAfterMs());
			await this.ctx.storage.setAlarm(Date.now() + POLL_MS);
		}
	}

	/** 容器说它从闲变成忙了（带着内部口令）：接着问 */
	async noteBusy(key: string): Promise<void> {
		if (!this.ctx.container?.running || !sameText(key, await this.internalKey())) return;
		await this.ctx.container.setInactivityTimeout(this.sleepAfterMs());
		await this.arm();
	}

	/** 定时触发发现有订阅到期了：容器睡着就叫醒，让它马上查一遍。查的时候它算忙，闹钟接着问；
	 *  查完以后到期时间往后挪，闹钟最后一次问的时候记下新的，定时触发就不再来了 */
	async tick(): Promise<void> {
		await this.ensureStarted();
		await this.remember(await this.ask("/internal/tick", "POST"));
		await this.arm();
	}
}

// ------------------------------------------------------------------ 入口

/** 容器背后的那一个对象 */
function stub(ctx: ExecutionContext): DurableObjectStub<CaptaeContainer> {
	return (ctx as unknown as { exports: { CaptaeContainer: DurableObjectNamespace<CaptaeContainer> } }).exports.CaptaeContainer.getByName(INSTANCE);
}

export default {
	async fetch(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
		const url = new URL(request.url);
		// 限时地址：验签以后直接从 R2 给，不经过 Durable Object（播放的时候不会把休眠的倒计时重置掉，容器睡着也放得了）
		if (url.pathname.startsWith("/r2/")) return serveSigned(request, env, url);
		// 容器的内部入口不给外面
		if (url.pathname === "/internal" || url.pathname.startsWith("/internal/")) return notFound();
		return stub(ctx).fetch(request);
	},
	async scheduled(_controller: ScheduledController, env: Env, ctx: ExecutionContext): Promise<void> {
		// 没有订阅、还没到期：什么都不做（不碰 Durable Object，不叫醒容器）
		const due = Number(await env.BUCKET.get(NEXT_DUE_OBJECT).then((o) => o?.text()));
		if (!Number.isFinite(due) || due <= 0 || due > Date.now()) return;
		await stub(ctx).tick();
	},
} satisfies ExportedHandler<Env>;
