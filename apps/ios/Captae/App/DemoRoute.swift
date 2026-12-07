// 演示路由：启动参数 `-captaeDemo <编号>-<状态>`（如 `-captaeDemo 01-list`）直接打开某一页的某个状态，
// 截设计稿用（BRIEF 第 4 节、5.1 节的表）。不带参数时打开 01-list。sheet 和全屏页打开后自动弹出来。
// 系统把 `-key value` 形式的启动参数放进 UserDefaults，这里从那里读。
// 只在 Debug 编进去；不带 `-captaeDemo` 时 App 走真数据（Rust 核心）。
// 要靠操作才出来的状态（09-menu 点标题、11-context 长按、01-list-scrolled 滑动、01-list-large 改字号）
// 数据和 01-list 一样，操作由截图脚本用设备命令做。
//
// 1.0 的设计稿（work/1.0/briefs/D3.md）编号带字母：A 是 iPhone Duo 合上，B 展开，C 半折和分屏，D 是 iPad，E 是普通 iPhone 上新加的。
// 姿态（合上、展开、半折、转向、分屏）不归这里管，由截图脚本用设备命令摆；同一个状态在不同姿态下各截一张，
// 所以不少编号是同一份数据（见 `alias`）。脚本在 work/1.0/design/mobile/tools/shoot.sh。
#if DEBUG
import Foundation

struct DemoRoute: Equatable {
  var page: String
  var state: String

  /// 设计稿的全部状态（编号 → 状态），和 BRIEF 5.1、D3 一致
  static let all: [String: [String]] = [
    "01": ["empty", "list", "list-mac", "list-scrolled", "errors", "list-large"],
    "02": ["running", "pick", "failed"],
    "03": ["empty", "grid", "grid-mac", "offline"],
    "04": ["video", "remote", "saving"],
    "05": ["none", "online", "offline"],
    "06": ["scan", "code", "failed"],
    "07": ["main", "proxy", "about"],
    "08": ["reading", "ready", "offline"],
    "09": ["menu"],
    "10": ["composer", "composer-reading", "composer-redirect"],
    "11": ["context"],
    "12": ["search"],
    // ---- 1.0 ----
    "A1": ["home", "empty", "downloading", "menu"],
    "A2": ["composer", "composer-nokb", "composer-sheet", "reading"],
    "A3": ["detail"],
    "A4": ["library", "asset"],
    "A5": ["search", "results"],
    "A6": ["settings"],
    "A7": ["landscape", "landscape-asset"],
    "B1": ["library", "library-none"],
    "B2": ["downloads"],
    "B3": ["search"],
    "B4": ["settings"],
    "B5": ["composer", "composer-sheet", "detail-sheet"],
    "B6": ["tall", "tall-downloads"],
    "B7": ["player"],
    "B8": ["edit"],
    "C1": ["book", "book-downloads"],
    "C2": ["table", "table-edit", "table-composer"],
    "C3": ["split-downloads", "split-library", "split-search"],
    "C4": ["drop"],
    "D1": ["library", "portrait"],
    "D2": ["downloads"],
    "D3": ["search"],
    "D4": ["settings"],
    "D5": ["edit", "pencil-pro"],
    "D6": ["window"],
    "E1": ["server", "server-menu"],
    "E2": ["categories"],
    "E3": ["section"],
    "E4": ["live"],
  ]

  /// 同一份数据、换个姿态再截一张的那些编号
  static let alias: [String: String] = [
    "A1-menu": "A1-downloading",
    "A7-landscape": "A1-downloading", "A7-landscape-asset": "A4-asset",
    "B2-downloads": "A1-downloading",
    "B3-search": "A5-results",
    "B4-settings": "A6-settings",
    "B5-composer": "A2-composer-nokb",
    "B6-tall": "B1-library-none", "B6-tall-downloads": "A1-downloading",
    "C1-book": "B1-library", "C1-book-downloads": "A1-downloading",
    "C2-table": "B7-player", "C2-table-edit": "B8-edit", "C2-table-composer": "A2-composer",
    "C3-split-downloads": "A1-downloading", "C3-split-library": "A4-library", "C3-split-search": "A5-results",
    "D1-library": "B1-library", "D1-portrait": "B1-library",
    "D2-downloads": "A1-downloading", "D3-search": "A5-results", "D4-settings": "A6-settings",
    "D6-window": "A4-library",
    "E1-server-menu": "E1-server-data",
  ]

  /// 从启动参数读；没带 `-captaeDemo` 时为空（走真数据），认不出的参数退回 01-list
  static func fromLaunchArguments(_ defaults: UserDefaults = .standard) -> DemoRoute? {
    guard let raw = defaults.string(forKey: "captaeDemo") else { return nil }
    let parts = raw.split(separator: "-", maxSplits: 1).map(String.init)
    guard parts.count == 2, all[parts[0]]?.contains(parts[1]) == true else { return DemoRoute(page: "01", state: "list") }
    return DemoRoute(page: parts[0], state: parts[1])
  }

  /// 1.0 的编号换成它用的那份数据的名字
  private var key: String { Self.alias["\(page)-\(state)"] ?? "\(page)-\(state)" }

  /// 把这一页这个状态的数据和导航填进 App 状态（弹出来的东西另见 `present`）
  func apply(to m: AppModel) {
    m.demo = true
    // 设计稿是按上架版截的（10-composer-redirect 另外打开），其余页面不受它影响
    m.appStoreBuild = false
    m.phoneName = m.deviceIcon == "ipad" ? "iPad" : "iPhone"
    m.computer = Demo.computer
    m.items = Demo.onComputer + Demo.onPhone
    m.phoneAssets = Demo.phoneAssets
    m.computerAssets = Demo.computerAssets
    m.computerAssetCount = Demo.computerAssetCount
    m.nearby = Demo.nearby
    // 配对过时默认「全部设备」（BRIEF 2.1）
    m.scope = .all

    if page.first?.isLetter == true {
      applyV1(to: m)
      return
    }

    switch (page, state) {
    case ("01", "empty"):
      m.computer = nil
      m.items = []
      m.scope = .phone
    case ("01", "list-mac"):
      m.scope = .computer
    case ("01", "errors"), ("02", "failed"):
      m.items = [Demo.sintelRunning] + Demo.failures
    case ("03", _):
      m.tab = .library
      switch state {
      case "empty":
        m.computer = nil
        m.phoneAssets = []
        m.items = []
        m.scope = .phone
      case "grid-mac":
        m.scope = .computer
      case "offline":
        m.computer = Demo.computerOffline
        m.items = Demo.onPhone + Demo.waiting
        m.scope = .computer
      default: break
      }
    case ("04", _):
      m.tab = .library
      if state == "video" {
        m.librarySelection = AssetRef(asset: Demo.bbb, source: .phone)
      } else {
        m.librarySelection = AssetRef(asset: Demo.tearsFull, source: .computer)
        if state == "saving" { m.saving[m.saveKey(AssetRef(asset: Demo.tearsFull, source: .computer))] = SavingState(fraction: 0.62, speed: 12.5) }
      }
    case ("05", _):
      if state == "none" {
        m.computer = nil
        m.items = []
        m.scope = .phone
      }
      if state == "offline" {
        m.computer = Demo.computerOffline
        m.waiting = Demo.waiting
        m.items = Demo.onPhone + Demo.waiting
        m.scope = .computer
      }
    case ("06", _):
      m.computer = nil
      m.items = []
      m.scope = .phone
    case ("07", _):
      m.downloadsPath = state == "about" ? [.settings, .about] : [.settings]
      if state == "proxy" {
        m.settings.proxy = .manual
        m.settings.proxyURL = "http://127.0.0.1:7890"
      }
    case ("08", "offline"):
      m.computer = Demo.computerOffline
    case ("10", "composer"):
      m.demoFocusComposer = true
    case ("10", "composer-redirect"):
      m.appStoreBuild = true
      m.demoFocusComposer = true
    case ("12", _):
      m.tab = .search
      m.searchQuery = "Sintel"
    default:
      break
    }
  }

  /// 1.0 的状态
  private func applyV1(to m: AppModel) {
    // 逐句字幕、分类、搜索的台词和画面：电脑给的
    // 手机上的和电脑上的是同一批演示字幕（按「设备/素材编号」存）
    for (id, cues) in Demo.cues {
      m.cueSheets["phone/\(id)"] = cues
      m.cueSheets["\(Demo.computer.id)/\(id)"] = cues
    }
    m.categories = Demo.categories
    m.computerAssets = Demo.computerAssetsCategorized
    let sintel = AssetRef(asset: Demo.sintelFull, source: .phone)

    switch key {
    case "A1-home":
      m.items = Demo.recent
    case "A1-empty":
      m.computer = nil
      m.items = []
      m.scope = .phone
    case "A2-composer", "E3-section":
      m.demoFocusComposer = key == "A2-composer"
    case "A2-composer-sheet":
      m.demoComposerSheet = true
      m.demoFocusComposer = true
    case "B5-composer-sheet":
      m.demoComposerSheet = true
    case "A4-library":
      m.tab = .library
    case "A4-asset":
      m.tab = .library
      m.librarySelection = sintel
    case "A5-search":
      m.tab = .search
    case "A5-results":
      m.tab = .search
      m.searchQuery = "Sintel"
      m.cueHits = Demo.cueHits
      m.frameHits = Demo.frameHits
      // 够宽时右格里停在台词命中的那一秒（窄的时候不选，看结果列表）
      if page != "A5" && page != "C3" {
        let hit = Demo.cueHits[0]
        let ref = AssetRef(asset: hit.asset, source: hit.source, seek: hit.cue.start)
        m.searchSelection = ref
        m.stage.still = true
        m.stage.play(ref, url: Demo.clipURL, paused: true)
      }
    case "A6-settings":
      m.downloadsPath = [.settings]
    case "B1-library", "B5-detail-sheet":
      m.tab = .library
      m.librarySelection = sintel
    case "B1-library-none":
      m.tab = .library
    case "B7-player":
      m.tab = .library
      var at = sintel
      at.seek = 139
      m.librarySelection = at
      // 截图时停在第 2:19（「我在找一个人」那一句），不真的往下播
      m.stage.still = !UserDefaults.standard.bool(forKey: "captaePlay")
      m.stage.play(at, url: Demo.clipURL, paused: m.stage.still)
    case "B8-edit", "D5-edit", "D5-pencil-pro":
      m.tab = .library
      m.librarySelection = sintel
      m.edit = Demo.edit
      if key == "D5-edit" {
        // 笔画的样子：第 2 句上划了一道（删掉），圈住了第 7 到 9 句（选中）
        m.edit.demoInk = true
        m.edit.removedCues = [2]
        m.edit.pickedCues = [7, 8, 9]
      }
      if key == "D5-pencil-pro" { m.edit.demoPencilPro = true }
      // 调试：`-captaeEditNote empty` 摆出还没标片段的样子
      if UserDefaults.standard.string(forKey: "captaeEditNote") == "empty" { m.edit.spans = [] }
      // 平时停着不播（截图稳定）；带 `-captaePlay 1` 时能真的播起来（量播放头、字幕高亮的动效）
      m.stage.still = !UserDefaults.standard.bool(forKey: "captaePlay")
      m.libraryPath = [.edit(sintel)]
    case "C4-drop":
      m.dropTargeted = true
    case "E1-server", "E1-server-data":
      m.computers = [Demo.computer, Demo.server]
      m.computerID = Demo.computer.id
      m.shelves[Demo.server.id] = ComputerShelf(assets: Array(Demo.computerAssetsCategorized.prefix(4)), total: 342)
    case "E2-categories":
      m.tab = .library
      m.scope = .computer
      m.libraryCategory = "短片"
    default:
      break
    }
  }

  /// 弹出来的东西：等界面出来以后再弹，和真的点开一样从下面升上来
  func present(on m: AppModel) {
    let youtube = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
    switch (page, state) {
    case ("02", "running"): m.detail = Demo.sintelRunning
    case ("02", "pick"): m.detail = Demo.onComputer[1]
    case ("02", "failed"): m.detail = Demo.needLogin
    case ("05", _): m.manageComputers = true
    case ("06", "scan"): m.pairing = PairingSession(start: .scan)
    // 输入配对码在「管理电脑」sheet 里推进去（BRIEF 2.8 第 6 条）
    case ("06", "code"):
      m.managePath = [.code(code: "482")]
      m.manageComputers = true
    case ("06", "failed"):
      m.managePath = [.code(code: "482915", expired: true)]
      m.manageComputers = true
    case ("08", _): m.share = ShareCardState(rawValue: state)
    case ("10", "composer"): m.composer = ComposerSession(text: youtube)
    case ("10", "composer-reading"): m.composer = ComposerSession(text: youtube, reading: true)
    // 上架版：选了这台 iPhone、填了 YouTube 链接 → 去向自动改到电脑，下面一行橙色小字
    case ("10", "composer-redirect"): m.composer = ComposerSession(text: youtube, target: .phone)
    default: break
    }
    guard page.first?.isLetter == true else { return }
    switch key {
    case "A2-composer", "A2-composer-nokb", "A2-composer-sheet", "B5-composer-sheet":
      m.composer = ComposerSession(text: youtube)
    case "A2-reading":
      m.composer = ComposerSession(text: youtube, reading: true)
    case "A3-detail", "B5-detail-sheet":
      m.detail = Demo.sintelRunning
    case "E1-server":
      m.manageComputers = true
    case "E3-section":
      // 只下一段：交给电脑下，填了起止时间
      m.composer = ComposerSession(text: youtube, target: .computer, section: ClipSection(from: "1:30", to: "3:05"))
    default: break
    }
  }
}
#endif
