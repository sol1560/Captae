// 标签：下载、素材库，加系统的搜索标签（BRIEF 2.2）。系统标签栏（iOS 26 起是 Liquid Glass），往下滚时收起。
// 标签只画图标（2026-11-24 用户定）：`Tab` 的 label 只给一个 Image，名字写进无障碍标签；选中的用填充图标。
// 每个标签一个 NavigationStack。不给标签栏、导航栏加任何背景。
//
// 1.0（PLAN 3B，实测见 work/1.0/spikes/s4、s4b）：标签栏在哪由系统定，我们不改。
//   普通 iPhone、iPhone Duo 展开竖放：在底部。上方是下载条（`tabViewBottomAccessory`，位置和玻璃都是系统的）。
//   iPhone Duo 合上、展开横放、分屏的一半、外屏横放：系统把标签栏、工具栏、返回键放进一侧的竖栏。
//     下载条在这里放不下（会压住列表最后一行），收成竖栏里的一颗「粘贴并下载」（Downloads/DownloadRing.swift）；
//     输入卡不用 sheet（系统的 sheet 在外屏上会盖住竖栏），是内容区底部的一张玻璃卡片（Downloads/ComposerDock.swift）。
//   iPad：`.sidebarAdaptable`，横放时是侧边栏，竖放、窄窗口时是顶部的标签栏；不强制默认成侧边栏（竖放时它会盖住内容）。
//     iPhone Duo 上不出侧边栏（实测只加 `.sidebarAdaptable` 时标签还在竖栏里），正合适：半折时侧边栏会占掉整个左半屏。
import SwiftUI

struct RootTabs: View {
  @Environment(AppModel.self) private var model
  @Environment(\.sideBarEdge) private var edge

  /// 下载条只在底部有标签栏时放（它是标签栏上方的一条）；别的时候开始下载的入口是工具栏里的那颗按钮
  private var showsDownloadBar: Bool { edge == nil && model.tabBarAtBottom && model.tab != .search && !editing }
  /// 正在剪辑（推进去的剪辑页）：底部的地方让给时间轴和字幕，下载条收起来
  private var editing: Bool {
    let path = model.tab == .library ? model.libraryPath : model.tab == .search ? model.searchPath : model.downloadsPath
    if case .edit = path.last { return true }
    return false
  }
  /// 有竖栏时输入卡是内容区底部的玻璃卡片；没有竖栏时是系统 sheet（BRIEF 2.4）
  private var composerInDock: Bool { edge != nil && !model.demoComposerSheet }
  /// 有 sheet 或者全屏页盖在根视图上面（照「哪几样开着」算）：这时提醒框由盖在上面的那一层弹，见 `noticeAlert`
  private var covered: Bool {
    model.pairing != nil || model.manageComputers || model.share != nil || (model.detail != nil && !model.detailInPane)
      || (model.composer != nil && !composerInDock) || loggingIn
  }
  private var loggingIn: Bool {
    #if CAPTAE_FULL
      model.login != nil
    #else
      false
    #endif
  }

  var body: some View {
    @Bindable var model = model
    TabView(selection: $model.tab) {
      Tab(value: AppTab.downloads) {
        NavigationStack(path: $model.downloadsPath) {
          DownloadsView().routes()
        }
      } label: {
        TabIcon(name: "arrow.down.circle", title: "下载", selected: model.tab == .downloads, named: !model.tabBarAtBottom)
      }
      Tab(value: AppTab.library) {
        NavigationStack(path: $model.libraryPath) {
          LibraryView().routes()
        }
      } label: {
        TabIcon(name: "photo.on.rectangle.angled", title: "素材库", selected: model.tab == .library, named: !model.tabBarAtBottom)
      }
      // 搜索标签（role: .search）。label 同样只给图标：系统默认的 label 会带「搜索」两个字
      Tab(value: AppTab.search, role: .search) {
        NavigationStack(path: $model.searchPath) {
          SearchView().routes()
        }
      } label: {
        TabIcon(name: "magnifyingglass", title: "搜索", selected: false, named: !model.tabBarAtBottom)
      }
    }
    .tabViewStyle(.sidebarAdaptable)
    .tabBarMinimizeBehavior(.onScrollDown)
    // 下载条：下载页、素材库都有；搜索标签打开时系统的搜索框占了这一行，不放
    .modifier(DownloadBarAccessory(enabled: showsDownloadBar))
    // 有竖栏时的输入卡：内容区底部的玻璃卡片，只占内容区，竖栏原样留着
    .overlay { ComposerDock(active: composerInDock) }
    // 从别的 App 拖一个链接进来（分屏时从 Safari 拖）：松手就开始读取
    .overlay { DropHint() }
    .dropDestination(for: URL.self) { urls, _ in
      guard let url = urls.first else { return false }
      model.composer = ComposerSession(text: url.absoluteString, reading: true)
      return true
    } isTargeted: { model.dropTargeted = $0 }
    .sheet(
      item: Binding(
        get: { model.detailInPane ? nil : model.detail },
        set: { if !model.detailInPane { model.detail = $0 } })
    ) { item in
      JobDetailSheet(item: item).sheetOnBarSide()
    }
    .sheet(item: $model.share) { state in
      shareDemo(state).sheetOnBarSide()
    }
    .sheet(
      item: Binding(
        get: { composerInDock ? nil : model.composer },
        set: { if !composerInDock { model.composer = $0 } })
    ) { session in
      ComposerSheet(session: session, fallback: model.computer?.online == true ? .computer : .phone).sheetOnBarSide()
    }
    .sheet(isPresented: $model.manageComputers) {
      ManageComputersSheet().sheetOnBarSide()
    }
    #if CAPTAE_FULL
      .sheet(item: $model.login) { request in
        LoginSheet(request: request, userAgent: HiddenPages.shared.userAgent).sheetOnBarSide()
      }
    #endif
    .fullScreenCover(item: $model.pairing) { _ in
      PairingFlow(fromRoot: true) { model.enterPairingCode() }
    }
    // 只提示一次的事（核心的 notice、没能存进相册……）：系统提醒框。有 sheet、全屏页盖着时由盖在上面的那一层弹
    .noticeAlert(top: !covered)
    #if DEBUG
      .overlay(alignment: .bottomLeading) { CreationCounter() }
      .overlay(alignment: .topLeading) { DragProbe() }
    #endif
  }

  /// 分享卡片：App 里只有设计稿截图用（真的分享卡片在分享扩展里，CaptaeShare/）
  @ViewBuilder
  private func shareDemo(_ state: ShareCardState) -> some View {
    #if DEBUG
      let j = Demo.shared
      ShareCard(
        content: ShareCardContent(url: j.url, title: j.title, thumb: j.thumb, fmt: j.fmt, dur: j.dur, reading: state == .reading),
        computerName: model.computerName, computerOnline: model.computer?.online == true,
        onCancel: { model.share = nil }, onConfirm: { _ in model.share = nil })
    #endif
  }
}

extension AppModel {
  /// 下载页左右并排时，任务详情在右格里，不弹 sheet
  var detailInPane: Bool { tab == .downloads && downloadsMode == .sideBySide && downloadsPath.isEmpty }
}

extension View {
  /// 只提示一次的事（`model.notice`：核心的 notice、没能存进相册、配对没成……）：系统提醒框。
  /// 根视图和每一层 sheet、全屏页各挂一份，`top` 说「现在最上面的是不是这一层」，只有最上面的那一层弹。
  /// 原来只在根视图上挂了一份：有 sheet 或全屏页盖着时，系统不让被盖住的那一层再弹东西
  /// （日志里是「Attempt to present … which is already presenting …」），扫码页、管理设备、任务详情、输入卡开着时出的提醒
  /// 一句都看不到；模拟器上实测，扫码页还会跟着被关掉（1.0 发版前 work/1.0/rc/fix/ios/RESULT.md 的 a）。
  /// `top` 都照「哪几样开着」算，不照谁真的在屏幕上：一层正在收起的时候（配上了、关掉了）它已经不算最上面，
  /// 提醒交给它下面那一层，等它收完再弹，不跟着它一起没了
  func noticeAlert(top: Bool) -> some View { modifier(NoticeAlert(top: top)) }

  /// sheet 放在竖栏那一侧（iOS 27）：展开横放时系统默认把 sheet 居中、正好骑在折痕上；
  /// 改成 trailing 以后放平时靠右、半折时自动在右半边，和右侧那一列在同一边（S4b 3.4）。别的设备上没有变化
  @ViewBuilder
  func sheetOnBarSide() -> some View {
    if #available(iOS 27.0, *) {
      presentationPlacement(.trailing)
    } else {
      self
    }
  }
}

private struct NoticeAlert: ViewModifier {
  var top: Bool
  @Environment(AppModel.self) private var model

  func body(content: Content) -> some View {
    content.alert(
      model.notice?.title ?? "", isPresented: Binding(get: { top && model.notice != nil }, set: { if !$0 { model.notice = nil } }),
      presenting: model.notice
    ) { _ in
      Button("好") {}
    } message: { n in
      Text(verbatim: n.text)
    }
  }
}

#if DEBUG
/// 回归用：左上角一个能拖的链接（启动参数 `-captaeDragProbe <链接>`）。跨 App 的拖动自动化做不出来，
/// 用它在同一个窗口里拖一次：松手以后走的是 `dropDestination` 那同一段代码
private struct DragProbe: View {
  private let link = UserDefaults.standard.string(forKey: "captaeDragProbe").flatMap(URL.init(string:))

  var body: some View {
    if let link {
      Text(verbatim: "拖我")
        .font(.system(size: 12, weight: .semibold))
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(.yellow, in: .capsule)
        .draggable(link)
        .accessibilityIdentifier("drag-probe")
        .padding(.leading, 150)
        .padding(.top, 4)
    }
  }
}

/// 回归用：屏幕左下角一行小字，播放器和几块视图各创建了几次（启动参数 `-captaeCounters 1`）
private struct CreationCounter: View {
  @Environment(AppModel.self) private var model
  private let on = UserDefaults.standard.bool(forKey: "captaeCounters")

  var body: some View {
    if on {
      TimelineView(.periodic(from: .now, by: 1)) { _ in
        Text(verbatim: "\(Creations.summary) · 播到 \(String(format: "%.1f", model.stage.player.currentTime().seconds))s · 搜「\(model.searchQuery)」")
          .font(.system(size: 10, design: .monospaced))
          .padding(4)
          .background(.yellow)
      }
      .allowsHitTesting(false)
    }
  }
}
#endif

/// 下载条放进 `tabViewBottomAccessory`。按标签开关要 iOS 26.1（`isEnabled:`），26.0 上一直显示
private struct DownloadBarAccessory: ViewModifier {
  var enabled: Bool

  func body(content: Content) -> some View {
    if #available(iOS 26.1, *) {
      content.tabViewBottomAccessory(isEnabled: enabled) { DownloadBar() }
    } else {
      content.tabViewBottomAccessory { DownloadBar() }
    }
  }
}

/// 标签图标：底部的标签栏和竖栏里只有图标，选中的用填充版，名字给读屏和长按显示用；
/// iPad 的侧边栏和顶部标签栏里带名字（那里只有图标认不出来）
private struct TabIcon: View {
  var name: String
  var title: LocalizedStringKey
  var selected: Bool
  /// 标签栏不在底部（iPad 的侧边栏、顶部标签栏）：带名字。由外面传进来：标签的样子只在 TabView 重新求值时才会换
  var named: Bool

  var body: some View {
    if named {
      Label(title, systemImage: name)
    } else {
      Image(systemName: selected ? "\(name).fill" : name)
        .accessibilityLabel(Text(title))
    }
  }
}

extension View {
  /// 各标签共用的推入页面
  func routes() -> some View {
    navigationDestination(for: Route.self) { route in
      switch route {
      case .settings: SettingsView()
      case .about: AboutView()
      #if CAPTAE_FULL
        case .logins: LoginSitesView()
      #endif
      case let .license(title, file): LicenseTextView(title: title, file: file)
      case let .edit(ref): EditView(ref: ref)
      }
    }
  }

  /// 主页面的顶栏：标题是当前看的设备，点开是系统的标题菜单（BRIEF 2.1）；右上角「更多」。
  /// `detail`：只显示一格、又选了一条素材时（Design/PaneSplit.swift），标题换成这条素材、最前面给一个返回键
  func deviceTitle(detail: DetailTitle? = nil) -> some View {
    modifier(DeviceTitle(detail: detail))
  }
}

/// 只显示一格时盖在列表上面的那条素材：标题栏上写什么、返回做什么
struct DetailTitle {
  var title: String
  var subtitle: String
  var back: () -> Void
}

/// 标题即设备菜单：`.navigationTitle` + `.navigationSubtitle` + `.toolbarTitleMenu`，inline 显示
private struct DeviceTitle: ViewModifier {
  var detail: DetailTitle?
  @Environment(AppModel.self) private var model
  @Environment(\.sideBarEdge) private var edge

  /// 有竖栏时标题那一行是空的，把素材的名字写在那里；没有竖栏时头图贴到顶，标题栏上不写字
  private var title: String {
    guard let detail else { return model.scopeTitle }
    return edge != nil ? detail.title : ""
  }

  private var subtitle: String {
    guard let detail else { return model.scopeSubtitle }
    return edge != nil ? detail.subtitle : ""
  }

  // 注意：页面本身不能包在 if/else 里（那样开合时整页会重建），只换标题和工具栏里的内容。
  // 标题菜单是个例外：给了空菜单系统照样画小箭头，所以把它挂在旁边一个不占地方的小视图上，要不要菜单只换那个小视图
  func body(content: Content) -> some View {
    ZStack {
      TitleMenuHost(on: detail == nil)
      content
        .navigationTitle(title)
        .navigationSubtitle(subtitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          // 竖栏里从上到下：返回、粘贴并下载、更多（HIG：返回 / 关闭在最上，其次主操作）
          if let detail {
            ToolbarItem(placement: .cancellationAction) {
              Button("返回", systemImage: "chevron.backward", action: detail.back)
            }
          }
          DownloadRingItem(visible: edge != nil || !model.tabBarAtBottom)
          ToolbarItem(placement: .topBarTrailing) { MoreMenu() }
        }
        .background { TabBarPlacementReader() }
    }
  }
}

/// 标题上的设备菜单：只在标题是设备名时挂上
private struct TitleMenuHost: View {
  var on: Bool

  var body: some View {
    if on {
      Color.clear.frame(width: 0, height: 0).toolbarTitleMenu { DeviceMenu() }
    } else {
      Color.clear.frame(width: 0, height: 0)
    }
  }
}

/// 标签栏现在在不在底部（iPad 上在顶部或侧边栏里）。要在标签页里面读，记进 App 状态给外面的下载条用
struct TabBarPlacementReader: View {
  @Environment(\.tabBarPlacement) private var placement
  @Environment(AppModel.self) private var model

  var body: some View {
    Color.clear
      .onChange(of: placement, initial: true) { _, new in
        model.tabBarAtBottom = new == nil || new == .bottomBar
      }
  }
}

/// 设备菜单：全部设备 / 这台 iPhone / 电脑和服务器（小字「在线」）/ 分隔 / 添加电脑或服务器… / 管理设备…
private struct DeviceMenu: View {
  @Environment(AppModel.self) private var model

  var body: some View {
    @Bindable var model = model
    // 每台设备一个勾选项：选中的打勾；电脑下面一行小字是在不在线（菜单项里 Label 后面再跟一个 Text = 副标题）
    Section {
      if model.computer != nil {
        ScopeToggle(scope: .all, title: String(localized: "全部设备"), icon: "square.stack", subtitle: nil)
      }
      ScopeToggle(scope: .phone, title: model.phoneLabel, icon: model.deviceIcon, subtitle: nil)
      // 电脑和自己部署的服务器并列（1.0）
      ForEach(model.computers) { computer in
        ScopeToggle(
          scope: .computer, title: computer.name, icon: computer.icon, subtitle: model.computerStatus(computer),
          computerID: computer.id)
      }
    }
    Section {
      Button("添加电脑或服务器…", systemImage: "plus") { model.pairing = PairingSession(start: .scan) }
      Button("管理设备…", systemImage: "laptopcomputer.and.iphone") {
        model.managePath = []
        model.manageComputers = true
      }
    }
  }
}

/// 设备菜单里的一项：系统菜单的勾选项（Toggle），点了切到这台
private struct ScopeToggle: View {
  var scope: DeviceScope
  var title: String
  var icon: String
  var subtitle: String?
  /// 选的是哪台电脑（scope 是 .computer 时）
  var computerID: String? = nil
  @Environment(AppModel.self) private var model

  private var isOn: Bool {
    model.effectiveScope == scope && (computerID == nil || model.computer?.id == computerID)
  }

  var body: some View {
    Toggle(
      isOn: Binding(
        get: { isOn },
        set: {
          guard $0 else { return }
          if let computerID { model.computerID = computerID }
          model.scope = scope
          model.reloadComputerLibrary()
        })
    ) {
      Label(title, systemImage: icon)
      if let subtitle { Text(verbatim: subtitle) }
    }
  }
}

/// 右上角「更多」：全部暂停 / 全部继续、清空已完成、设置
private struct MoreMenu: View {
  @Environment(AppModel.self) private var model

  var body: some View {
    Menu("更多", systemImage: "ellipsis") {
      if !model.items.isEmpty {
        if model.runningItems.isEmpty {
          Button("全部继续", systemImage: "play.fill") { model.resumeAll() }
        } else {
          Button("全部暂停", systemImage: "pause.fill") { model.pauseAll() }
        }
        Button("清空已完成", systemImage: "checkmark.circle") { model.clearDone() }
      }
      Section {
        Button("设置", systemImage: "gearshape") {
          model.tab = .downloads
          model.downloadsPath.append(.settings)
        }
      }
    }
  }
}
