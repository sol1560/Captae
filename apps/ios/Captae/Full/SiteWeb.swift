// 完整版：App 里的网页。登录网站、过人机验证（SiteLogin.swift 里的那张 sheet），和一块看不见的网页（读抖音的视频信息，
// crates/captae-core/src/webpage.rs）用同一份网页存储，登录过、验证过的状态两边都在。
// Rust 那头是 crates/captae-mobile/src/web.rs 的 WebHost：下载时按网站读 cookies，退出时删掉。
// cookies 只交给本机的核心库，不写日志，不发给别的地方。
#if CAPTAE_FULL
  import CaptaeKit
  import UIKit
  import WebKit

  nonisolated final class SiteWeb: WebHost {
    /// 都排到主线程上按顺序做：打开和关掉同一页的先后不会乱
    private func main(_ body: @escaping @MainActor @Sendable () -> Void) {
      DispatchQueue.main.async { MainActor.assumeIsolated { body() } }
    }

    func cookies(reply: CookieReply) { main { SiteStore.shared.read(reply) } }
    func clear(domains: [String]) { main { SiteStore.shared.clear(domains) } }
    func openPage(task: PageTask) { main { HiddenPages.shared.open(task) } }
    func closePage(id: UInt64) { main { HiddenPages.shared.close(id) } }
  }

  /// 网页存储：读和删排成一队（退出以后紧接着读，读到的是删完的）
  final class SiteStore {
    static let shared = SiteStore()
    private var last: Task<Void, Never>?
    private var store: WKWebsiteDataStore { .default() }

    private func enqueue(_ body: @escaping @MainActor () async -> Void) {
      let before = last
      last = Task {
        await before?.value
        await body()
      }
    }

    func read(_ reply: CookieReply) {
      enqueue {
        let all = await self.store.httpCookieStore.allCookies()
        reply.done(
          cookies: all.map { c in
            WebCookie(
              name: c.name, value: c.value, domain: c.domain, path: c.path, secure: c.isSecure, httpOnly: c.isHTTPOnly,
              expires: c.expiresDate.map { Int64($0.timeIntervalSince1970) })
          })
      }
    }

    func clear(_ domains: [String]) {
      func ours(_ host: String) -> Bool {
        let h = host.hasPrefix(".") ? String(host.dropFirst()) : host
        return domains.contains { h == $0 || h.hasSuffix("." + $0) }
      }
      enqueue {
        for c in await self.store.httpCookieStore.allCookies() where ours(c.domain) {
          await self.store.httpCookieStore.deleteCookie(c)
        }
        let kinds = WKWebsiteDataStore.allWebsiteDataTypes()
        let records = await self.store.dataRecords(ofTypes: kinds).filter { ours($0.displayName) }
        if !records.isEmpty { await self.store.removeData(ofTypes: kinds, for: records) }
      }
    }
  }

  enum SiteWebView {
    /// 登录页和看不见的网页用同一种设置：同一份存储、同一个 User-Agent（下载时带的也是它，网站才认）。
    /// `phone`：照手机的 Safari 报，网站给手机版的网页（见 LoginWeb.phonePages）
    static func make(userAgent: String, phone: Bool = false, frame: CGRect = .zero, script: String? = nil) -> WKWebView {
      let c = WKWebViewConfiguration()
      c.websiteDataStore = .default()
      c.allowsInlineMediaPlayback = true
      c.mediaTypesRequiringUserActionForPlayback = .all
      c.defaultWebpagePreferences.preferredContentMode = phone ? .mobile : .desktop
      if phone {
        let os = ProcessInfo.processInfo.operatingSystemVersion
        c.applicationNameForUserAgent = "Version/\(os.majorVersion).\(os.minorVersion) Mobile/15E148 Safari/604.1"
      }
      if let script {
        c.userContentController.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
      }
      let w = WKWebView(frame: frame, configuration: c)
      if !phone { w.customUserAgent = userAgent }
      return w
    }

    /// 网页要去的地址只放行这几种：`itms-apps:`、`snssdk1128:` 这类会跳出去打开别的 App 的都拦下
    static func allowed(_ url: URL) -> Bool {
      ["http", "https", "about", "blob", "data"].contains(url.scheme?.lowercased() ?? "")
    }
  }

  /// 看不见的网页：放在窗口最底下，被 App 自己的界面盖着（不放进窗口的话，系统会让网页里的脚本停下来）
  final class HiddenPages {
    static let shared = HiddenPages()
    var userAgent = ""
    private var pages: [UInt64: Page] = [:]

    private final class Page: NSObject, WKNavigationDelegate {
      let task: PageTask
      let web: WKWebView

      init(_ task: PageTask, userAgent: String) {
        self.task = task
        web = SiteWebView.make(userAgent: userAgent, frame: CGRect(x: 0, y: 0, width: 1280, height: 800), script: task.script())
        super.init()
        web.navigationDelegate = self
        web.isUserInteractionEnabled = false
        web.accessibilityElementsHidden = true
      }

      func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        // 脚本把接住的内容放在地址里跳过来：收下，网页不动
        if task.take(url: url.absoluteString) { return .cancel }
        return SiteWebView.allowed(url) ? .allow : .cancel
      }
    }

    func open(_ task: PageTask) {
      guard let url = URL(string: task.url()) else { return }
      let page = Page(task, userAgent: userAgent)
      pages[task.id()] = page
      let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
      (scenes.first { $0.activationState == .foregroundActive } ?? scenes.first)?.windows.first?.insertSubview(page.web, at: 0)
      page.web.load(URLRequest(url: url))
    }

    func close(_ id: UInt64) {
      guard let page = pages.removeValue(forKey: id) else { return }
      #if DEBUG
        // 临时：看看这一页到底开成什么样
        let dir = URL.applicationSupportDirectory.appending(path: "Captae/pages", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let web = page.web
        web.evaluateJavaScript("JSON.stringify({u:location.href,t:document.title,b:(document.body?document.body.innerText:'').slice(0,600),v:document.visibilityState,r:performance.getEntriesByType('resource').map(e=>e.name.slice(0,140)).filter(n=>/aweme|captcha|verify/.test(n)).slice(-30),n:performance.getEntriesByType('resource').length})") { v, e in
          try? "\(v ?? "") \(e.map { "\($0)" } ?? "")".write(to: dir.appending(path: "\(id).txt"), atomically: true, encoding: .utf8)
          web.takeSnapshot(with: nil) { image, _ in
            try? image?.pngData()?.write(to: dir.appending(path: "\(id).png"))
            web.stopLoading()
            web.navigationDelegate = nil
            web.removeFromSuperview()
          }
        }
        return
      #endif
      page.web.stopLoading()
      page.web.navigationDelegate = nil
      page.web.removeFromSuperview()
    }
  }
#endif
