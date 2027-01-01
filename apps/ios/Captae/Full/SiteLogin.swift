// 完整版：登录网站、过人机验证，和「设置 › 已登录的网站」。
// 登录页是网站自己的页面，标题栏里一直写着现在开的是哪个网址。登录好了自己看得出来的网站（YouTube、B 站……，核心库的 login::SITES）
// 登录好就关上、任务带着登录状态重试；看不出来的（别的网站、人机验证）做完了点「完成」。
#if CAPTAE_FULL
  import CaptaeKit
  import SwiftUI
  import WebKit

  /// 要打开的登录页
  struct LoginRequest: Identifiable {
    let id = UUID()
    var page: LoginPage
    /// 从哪个任务点开的：登录好了重试它
    var job: UInt64?
    var verify = false
  }

  extension AppModel {
    /// 失败的任务上点了「登录」「去验证」
    func openLogin(for item: DownloadItem, verify: Bool) {
      openLogin(site: nil, url: item.job.url, verify: verify, job: item.job.id)
    }

    func openLogin(site: String?, url: String? = nil, verify: Bool = false, job: UInt64? = nil) {
      guard let core else { return }
      do {
        let request = LoginRequest(page: try core.loginPage(site: site, url: url, verify: verify), job: job, verify: verify)
        guard detail != nil, !detailInPane else {
          login = request
          return
        }
        // 任务详情的 sheet 开着：先收起来，两张 sheet 不能叠着弹
        detail = nil
        Task {
          try? await Task.sleep(for: .milliseconds(600))
          login = request
        }
      } catch {
        notice = AppNotice(title: String(localized: "没能完成"), text: error.userMessage)
      }
    }

    /// 登录好了、验证做完了：等着这个网站的任务带上登录状态重试
    func finishLogin(_ request: LoginRequest) async {
      _ = await core?.loginDone(key: request.page.key, jobId: request.job)
      if login?.id == request.id { login = nil }
      loginRevision += 1
    }
  }

  /// 登录页的网页，和它现在开的网址
  @Observable
  final class LoginWeb: NSObject, WKNavigationDelegate, WKUIDelegate {
    let view: WKWebView
    private(set) var host = ""
    private(set) var loading = true
    private(set) var failed: String?
    private(set) var canGoBack = false
    @ObservationIgnored private let start: URL?
    @ObservationIgnored private var watch: [NSKeyValueObservation] = []

    /// 用手机版登录页的网站。B 站的电脑版登录页有 1100 点宽，手机上先看到的是一张要用手机扫的二维码；手机版是手机号和密码。
    /// 别的网站的登录页自己会按宽度排，照旧和下载时报同一个 User-Agent
    private static let phonePages: Set<String> = ["bilibili"]

    init(page: LoginPage, verify: Bool, userAgent: String) {
      view = SiteWebView.make(userAgent: userAgent, phone: !verify && Self.phonePages.contains(page.key))
      let url = page.url
      start = URL(string: url)
      super.init()
      host = start?.host() ?? ""
      view.navigationDelegate = self
      view.uiDelegate = self
      view.allowsBackForwardNavigationGestures = true
      #if DEBUG
        view.isInspectable = true
      #endif
      watch = [
        view.observe(\.url) { [weak self] w, _ in MainActor.assumeIsolated { self?.host = w.url?.host() ?? self?.host ?? "" } },
        view.observe(\.isLoading) { [weak self] w, _ in MainActor.assumeIsolated { self?.loading = w.isLoading } },
        view.observe(\.canGoBack) { [weak self] w, _ in MainActor.assumeIsolated { self?.canGoBack = w.canGoBack } },
      ]
      reload()
    }

    func reload() {
      failed = nil
      if let start { view.load(URLRequest(url: start)) }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
      guard let url = action.request.url else { return .cancel }
      return SiteWebView.allowed(url) ? .allow : .cancel
    }

    /// 网站要开新窗口（用别的账号登录那种）：就在这一页里打开
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
      if let url = action.request.url, SiteWebView.allowed(url) { webView.load(action.request) }
      return nil
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
      let e = error as NSError
      // 换了地址（-999）和被上面拦下的（102）不算打不开
      if e.code == NSURLErrorCancelled || (e.domain == "WebKitErrorDomain" && e.code == 102) { return }
      failed = error.localizedDescription
    }
  }

  private struct WebFrame: UIViewRepresentable {
    let web: WKWebView
    func makeUIView(context: Context) -> WKWebView { web }
    func updateUIView(_ view: WKWebView, context: Context) {}
  }

  struct LoginSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let request: LoginRequest
    @State private var web: LoginWeb
    @State private var finishing = false

    init(request: LoginRequest, userAgent: String) {
      self.request = request
      _web = State(initialValue: LoginWeb(page: request.page, verify: request.verify, userAgent: userAgent))
    }

    var body: some View {
      NavigationStack {
        WebFrame(web: web.view)
          .ignoresSafeArea(edges: .bottom)
          .overlay {
            if let failed = web.failed {
              ContentUnavailableView {
                Label("打不开网页", systemImage: "wifi.slash")
              } description: {
                Text(verbatim: failed)
              } actions: {
                Button("重试") { web.reload() }.buttonStyle(.secondary)
              }
              .background(Palette.main)
            }
          }
          .safeAreaInset(edge: .top, spacing: 0) {
            Text(verbatim: hint)
              .font(.cpMeta)
              .foregroundStyle(Palette.ink2)
              .fixedSize(horizontal: false, vertical: true)
              .frame(maxWidth: .infinity, alignment: .leading)
              .padding(.horizontal, Spacing.page)
              .padding(.vertical, 8)
              .background(Palette.main)
          }
          .navigationTitle(Text(verbatim: title))
          .navigationSubtitle(Text(verbatim: web.host))
          .navigationBarTitleDisplayMode(.inline)
          .toolbar {
            ToolbarItem(placement: .cancellationAction) {
              Button(role: .close) { dismiss() }
            }
            ToolbarItem(placement: .confirmationAction) {
              if web.loading || finishing {
                ProgressView()
              } else {
                Button("完成") { finish() }
              }
            }
          }
      }
      // 登录到一半往下划不关掉
      .interactiveDismissDisabled()
      .noticeAlert(top: true)
      .task { await watch() }
    }

    private var title: String {
      request.verify ? String(localized: "人机验证") : named(request.page.name) { String(localized: "登录\($0)") }
    }

    private var hint: String {
      if request.page.detects { return String(localized: "登录好以后自动关上，接着下载。登录状态只留在这台设备上") }
      return request.verify ? String(localized: "照网页上说的完成验证，做完点「完成」") : String(localized: "登录好以后点「完成」。登录状态只留在这台设备上")
    }

    /// 每秒看一次登录好没有。原来就登录着（失效了重新登录）的，看登录状态换没换
    private func watch() async {
      guard request.page.detects, let core = model.core else { return }
      let before = await core.loginMark(key: request.page.key)
      while !Task.isCancelled {
        try? await Task.sleep(for: .seconds(1))
        guard !finishing, let now = await core.loginMark(key: request.page.key), now != before else { continue }
        // 网站在登录成功的那几下跳转里还在写别的 cookies，等它写完
        try? await Task.sleep(for: .seconds(2))
        finish()
        return
      }
    }

    private func finish() {
      guard !finishing else { return }
      finishing = true
      Task { await model.finishLogin(request) }
    }
  }

  /// 设置 › 已登录的网站
  struct LoginSitesView: View {
    @Environment(AppModel.self) private var model
    @State private var sites: [LoginSite] = []
    @State private var leaving: LoginSite?

    var body: some View {
      Form {
        Section {
          ForEach(sites, id: \.key) { site in
            HStack(spacing: 12) {
              SiteIcon(plat: site.key, url: site.key.hasPrefix("host:") ? String(site.key.dropFirst(5)) : "", size: 18)
              VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: site.name).foregroundStyle(Palette.ink)
                if !site.note.isEmpty {
                  Text(verbatim: site.note).font(.cpMeta).foregroundStyle(Palette.ink3).fixedSize(horizontal: false, vertical: true)
                }
              }
              Spacer(minLength: 8)
              if site.state == "out" {
                Button("登录") { model.openLogin(site: site.key) }.buttonStyle(.secondary)
              } else {
                Button("退出登录") { leaving = site }.buttonStyle(.secondary)
              }
            }
          }
        } footer: {
          Text("要登录才能看的视频、更高的清晰度，登录以后就能下。登录状态只留在这台设备上，下载时交给网站自己")
            .font(.cpMeta)
        }
      }
      .scrollEdgeEffectStyle(.soft, for: .all)
      .scrollContentBackground(.hidden)
      .pageBackground()
      .navigationTitle("已登录的网站")
      .navigationBarTitleDisplayMode(.inline)
      .task(id: model.loginRevision) { sites = await model.core?.loginSites() ?? [] }
      .confirmationDialog(
        leaving.map { s in named(s.name) { String(localized: "退出\($0)？") } } ?? "",
        isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }), titleVisibility: .visible, presenting: leaving
      ) { site in
        Button("退出登录", role: .destructive) {
          Task {
            do { try await model.core?.logout(key: site.key) } catch {
              model.notice = AppNotice(title: String(localized: "没能完成"), text: error.userMessage)
            }
            model.loginRevision += 1
          }
        }
      }
    }
  }
#endif
