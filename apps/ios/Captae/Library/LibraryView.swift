// 素材库：标题是当前看的设备（标题菜单切换，BRIEF 2.1）。「全部设备」时分两段（电脑、这台 iPhone），选了某台就只看它。
// 上面是类型分段「全部 / 视频 / 音频 / 图片」，下面一行是分类（电脑 / 服务器上的分类，1.0）和排序；卡片网格。
// 搜索在搜索标签（搜所有设备）。电脑不在线时显示上次看到的内容（变灰）。长按素材卡是系统的上下文菜单（2.5）。
// 对照桌面端 `pages/Library.tsx`、`screenshots/library.jpg`。
//
// 1.0（PLAN 3B）：这一页是「左网格、右预览」的主从页（Design/PaneSplit.swift）。
//   够宽（iPhone Duo 展开横放、iPad）：左格是网格，右格是选中那条的预览和详情，分界对齐折痕。
//     筛选、排序属于网格，留在左格上方，不扫进侧边的工具栏（HIG：控件跟着它管的内容）。
//   窄（普通 iPhone、iPhone Duo 合上）：只显示网格；点一条，预览盖在上面，返回键在工具栏最前面。
//   外屏上正在看的素材、播放到哪，展开后原样在右格里：两格是同一棵视图，只换排布。
//   网格的列数是偶数（折痕不会压在某一列正中），按这一格的宽度算，不看机型。
import SwiftUI

enum KindFilter: String, CaseIterable, Identifiable {
  case all = "全部"
  case video = "视频"
  case audio = "音频"
  case image = "图片"
  var id: String { rawValue }

  func matches(_ a: Asset) -> Bool {
    switch self {
    case .all: true
    case .video: a.kind == .video
    case .audio: a.kind == .audio
    case .image: a.kind == .image
    }
  }
}

struct LibraryView: View {
  @Environment(AppModel.self) private var model
  @State private var mode: PaneMode = .single

  /// 只显示一格、又选了一条：标题栏换成这条素材，给一个返回键
  private var detail: DetailTitle? {
    guard mode == .single, let ref = model.librarySelection else { return nil }
    let a = ref.asset
    return DetailTitle(title: a.title, subtitle: [a.src, a.fmt, a.dur].filter { !$0.isEmpty }.joined(separator: " · ")) {
      model.librarySelection = nil
    }
  }

  var body: some View {
    PaneSplit(mode: $mode, showsSecondary: model.librarySelection != nil, onBack: { model.librarySelection = nil }) {
      LibraryGrid()
    } secondary: {
      // 窄的时候收回去的那一小段里还画着刚才那条（Design/PaneSplit.swift 的 Lingering）
      Lingering(value: model.librarySelection, single: mode == .single) { AssetStage(ref: $0) }
    }
    .pageBackground()
    .deviceTitle(detail: detail)
    .countCreation("素材库页")
  }
}

/// 素材库的网格这一格
private struct LibraryGrid: View {
  @Environment(AppModel.self) private var model
  @Environment(\.dynamicTypeSize) private var typeSize
  @ScaledMetric(relativeTo: .footnote) private var tileMin: CGFloat = 150
  @Environment(\.paneMode) private var mode
  @State private var kind: KindFilter = .all
  @State private var width: CGFloat = 370
  /// 长按菜单里点了删除：先问一次（删掉文件，不能撤销）
  @State private var deleting: Asset?

  private var scope: DeviceScope { model.effectiveScope }
  /// 要显示的电脑：全部设备时每台一段，选了某台时只有它
  private var shownComputers: [Computer] {
    switch scope {
    case .phone: []
    case .computer: model.computer.map { [$0] } ?? []
    case .all: model.computers
    }
  }
  private var showPhone: Bool { scope != .computer }
  /// 这台电脑现在查不了：离线，或者查的时候出错（显示上次看到的、变灰）
  private func offline(_ c: Computer) -> Bool { !c.online || model.shelves[c.id]?.error != nil }
  /// 整个素材库是空的才换成「素材库还是空的」那一页。只是现在筛的这一类没有时，筛选条要留着（不然点了「音频」就回不去了）
  private var empty: Bool { scope == .phone && model.phoneLibraryEmpty }

  /// 一行放几张卡：每张至少 150 宽，取偶数（折痕落在两列之间，不压在某一列正中），至少 2 列。
  /// 辅助功能的大字号下一张卡要更宽字才放得下（两列时标题只剩「slow-b…」）：最小宽度跟着字号放大，放不下两张就退到 1 列
  private var columns: [GridItem] {
    let fit = Int((width + Spacing.cards) / (tileMin + Spacing.cards))
    let n = typeSize.isAccessibilitySize && fit < 2 ? 1 : max(2, fit - fit % 2)
    return Array(repeating: GridItem(.flexible(), spacing: Spacing.cards), count: n)
  }

  private func shown(_ a: Asset) -> Bool {
    kind.matches(a) && (model.libraryCategory == nil || a.category == model.libraryCategory)
  }

  private func sorted(_ list: [Asset]) -> [Asset] {
    switch model.librarySort {
    case .recent: list
    case .name: list.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    case .size: list.sorted { $0.bytes > $1.bytes }
    }
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 14) {
        if empty {
          EmptyLibrary { model.tab = .downloads }
        } else {
          filters
          ForEach(shownComputers) { computerSection($0) }
          if showPhone {
            phoneSection
          }
        }
      }
      .padding(.horizontal, Spacing.page)
      .padding(.top, 6)
      .padding(.bottom, 20)
      .onGeometryChange(for: CGFloat.self) { $0.size.width - Spacing.page * 2 } action: { width = $0 }
    }
    // 滚动边缘：柔和的渐隐模糊，不要硬分界线（BRIEF 2.7）
    .scrollEdgeEffectStyle(.soft, for: .all)
    // 手机上的素材按类型在核心里查（分页）；演示数据在这里筛
    .onChange(of: kind) { _, k in model.setLibraryKind(k) }
    // 换了分类、换了排序：重新查（分类交给电脑筛；按名字、按大小排要把剩下的几页读完）。换分类是另一批内容，从第一页起
    .onChange(of: model.libraryCategory) { _, _ in if !model.isDemo { model.reloadComputerLibrary(keep: false) } }
    .onChange(of: model.librarySort) { _, _ in
      guard !model.isDemo else { return }
      model.reloadLibrary()
      model.reloadComputerLibrary()
    }
    // 电脑的素材库：每次看这一页时向电脑要一次（不联网的部分在 RemoteHub 里缓存着封面）
    .task(id: model.effectiveScope) { if !model.isDemo { model.reloadComputerLibrary() } }
    .confirmationDialog(
      ThisDevice.line { String(localized: "从这台\($0)上删掉？") }, isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible,
      presenting: deleting
    ) { a in
      Button("删除", role: .destructive) { model.deleteAsset(a) }
    } message: { _ in
      Text("文件会从 Captae 里删掉。已经存进相册的不受影响")
    }
    .countCreation("网格格")
  }

  // MARK: 筛选和排序（属于网格，跟着网格）

  private var filters: some View {
    VStack(alignment: .leading, spacing: 8) {
      WellSegments(
        items: KindFilter.allCases.map { .init(value: $0, title: String(localized: String.LocalizationValue($0.rawValue))) },
        selection: $kind,
        label: String(localized: "类型")
      )
      // 两颗放得下就并排（分类靠左、排序靠右），放不下（辅助功能的大字号，或者窄的一格里遇上长的译文）就上下排：
      // 胶囊上写的是「现在按什么筛、按什么排」，不截成「Téléchargés récemm…」
      ViewThatFits(in: .horizontal) {
        HStack(spacing: 6) {
          categoryChip
          Spacer(minLength: 0)
          sortChip
        }
        VStack(alignment: .leading, spacing: 6) {
          categoryChip
          sortChip
        }
      }
    }
  }

  @ViewBuilder
  private var categoryChip: some View {
    // 分类是电脑 / 服务器上的（手机上的素材没有分类）：没有分类、电脑端太旧不会分类时不出这一颗。
    // 「全部设备」又配了不止一台时也不出：各台的分类不是同一套，选了哪台再按它的分类筛
    if !model.categories.isEmpty && (scope == .computer || (scope == .all && model.computers.count == 1)) {
      Menu {
        Picker("分类", selection: Binding(get: { model.libraryCategory }, set: { model.libraryCategory = $0 })) {
          Text("全部分类").tag(String?.none)
          ForEach(model.categories, id: \.self) { Text(verbatim: $0).tag(String?.some($0)) }
        }
      } label: {
        FilterChip(icon: "folder", text: model.libraryCategory ?? String(localized: "全部分类"), on: model.libraryCategory != nil)
      }
      .accessibilityLabel(Text("分类"))
      // 读屏：念出现在选的是哪个（只有名字的话听不出筛没筛）
      .accessibilityValue(Text(verbatim: model.libraryCategory ?? String(localized: "全部分类")))
    }
  }

  private var sortChip: some View {
    Menu {
      Picker("排序", selection: Binding(get: { model.librarySort }, set: { model.librarySort = $0 })) {
        ForEach(LibrarySort.allCases) { Text($0.title).tag($0) }
      }
    } label: {
      FilterChip(icon: "arrow.up.arrow.down", text: String(localized: String.LocalizationValue(model.librarySort.rawValue)), on: false)
    }
    .accessibilityLabel(Text("排序"))
    .accessibilityValue(Text(verbatim: String(localized: String.LocalizationValue(model.librarySort.rawValue))))
  }

  // MARK: 电脑上的

  private func computerSection(_ c: Computer) -> some View {
    let shelf = model.shelves[c.id] ?? ComputerShelf()
    let off = offline(c)
    return VStack(alignment: .leading, spacing: 8) {
      if scope == .all {
        SectionLabel(verbatim: c.name, detail: String(localized: "\(shelf.total) 项"))
      }
      if off {
        StatusRow(tone: .plain, icon: c.needsPairing ? "exclamationmark.circle" : "wifi.slash", title: named(c.name) { String(localized: "\($0)现在连不上") }, hint: c.offlineHint)
      }
      // 全部设备时电脑这段只放最新的几个（一行或两行），下面一行「查看全部」切到电脑
      let all = sorted(shelf.assets.filter(shown))
      grid(scope == .all ? Array(all.prefix(max(4, columns.count))) : all, source: .computer, computerID: c.id)
        .opacity(off ? 0.45 : 1)
        .saturation(off ? 0 : 1)
        .allowsHitTesting(!off)
        .accessibilityHint(off ? "上次看到的内容，电脑连上以后刷新" : "")
      // 选了这台电脑、翻到底：再读一页
      if scope == .computer && !off && shelf.assets.count < shelf.total && !model.isDemo {
        ProgressView()
          .frame(maxWidth: .infinity)
          .padding(.vertical, 12)
          // 按已读条数触发：转圈一直在屏幕上时 onAppear 只来一次，读完一页要再读下一页。
          // 整批重新查过（条数可能没变）也算一次：重新查的途中不读下一页，查完要有人接着读
          .task(id: [shelf.assets.count, shelf.epoch]) { model.loadMoreComputerLibrary() }
      }
      if scope == .all && shelf.total > 0 {
        Button {
          model.computerID = c.id
          model.scope = .computer
          model.reloadComputerLibrary()
        } label: {
          HStack(spacing: 4) {
            Text("查看全部 \(shelf.total) 项")
            Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold))
          }
          .font(.cpMetaMedium)
          .foregroundStyle(Palette.accentInk)
          .padding(.horizontal, 4)
          .padding(.top, 2)
        }
        .buttonStyle(.plain)
      }
    }
  }

  // MARK: 这台手机上的

  private var phoneSection: some View {
    VStack(alignment: .leading, spacing: 8) {
      if scope == .all {
        SectionLabel(verbatim: model.phoneLabel, detail: String(localized: "\(model.phoneAssets.count) 项"))
          .padding(.top, 10)
      }
      let list = sorted(model.phoneAssets.filter(kind.matches))
      if list.isEmpty {
        // 一条都没有，和「有别的、只是这一类没有」是两句话
        Text(verbatim: kind == .all ? ThisDevice.line { String(localized: "这台\($0)上还没有下载完成的") } : String(localized: "这一类还没有"))
          .font(.cpMeta)
          .foregroundStyle(Palette.ink3)
          .padding(.horizontal, 4)
      } else {
        grid(list, source: .phone)
        // 翻到底：再读一页
        if model.phoneAssets.count < model.phoneAssetTotal {
          ProgressView()
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .task(id: model.phoneAssets.count) { model.loadMoreLibrary() }
        }
      }
    }
  }

  /// `computerID`：电脑那一段的素材属于哪台（选中以后「存到手机」从它那里下）
  private func grid(_ assets: [Asset], source: LibrarySource, computerID: String? = nil) -> some View {
    LazyVGrid(columns: columns, spacing: Spacing.cards) {
      ForEach(assets) { asset in
        let ref = AssetRef(asset: asset, source: source, device: computerID)
        let on = mode == .sideBySide && ref.same(model.librarySelection)
        Button {
          if let computerID { model.computerID = computerID }
          model.librarySelection = ref
        } label: {
          AssetTile(asset: asset)
            // 并排时右格里正看着的那一张：描一圈强调色（强调色只用在选中上）
            .overlay {
              if on {
                RoundedRectangle(cornerRadius: Radius.lg, style: .continuous).strokeBorder(Palette.accent, lineWidth: 2)
              }
            }
        }
        // 素材卡按下缩到 .98（MOTION j，审查第 15 条）
        .buttonStyle(.cardPress)
        .accessibilityAddTraits(on ? .isSelected : [])
        .contextMenu {
          AssetMenuItems(asset: asset, source: source, device: computerID) { deleting = asset }
        } preview: {
          AssetTile(asset: asset)
            .frame(width: 180)
            .background(Palette.main)
        }
      }
    }
  }
}

/// 网格上方的筛选胶囊：浅灰凹面里的图标 + 文字 + 小箭头（内容层的面，不是玻璃）。选了东西时字和图标加重
private struct FilterChip: View {
  var icon: String
  var text: String
  var on: Bool

  var body: some View {
    HStack(spacing: 5) {
      Image(systemName: icon).font(.system(size: 11, weight: .medium))
      Text(verbatim: text)
        .font(on ? .cpMetaMedium : .cpMeta)
        .lineLimit(2)
      Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold))
    }
    .foregroundStyle(on ? Palette.ink : Palette.ink2)
    .padding(.horizontal, 10)
    .padding(.vertical, 7)
    .background(Palette.well, in: .capsule)
    .overlay { if on { Capsule().strokeBorder(Palette.line2, lineWidth: 0.5) } }
    .contentShape(.capsule)
  }
}

/// 素材卡长按的菜单项：和左滑操作一致（BRIEF 2.5）
private struct AssetMenuItems: View {
  var asset: Asset
  var source: LibrarySource
  /// 电脑上的素材：在哪台电脑上
  var device: String? = nil
  var delete: () -> Void
  @Environment(AppModel.self) private var model
  @Environment(\.openURL) private var openURL

  private var ref: AssetRef { AssetRef(asset: asset, source: source, device: device) }

  var body: some View {
    if source == .phone, !asset.path.isEmpty {
      ShareLink(item: URL(filePath: asset.path)) { Label("分享", systemImage: "square.and.arrow.up") }
    }
    if source == .computer {
      Button(ThisDevice.line { String(localized: "存到\($0)") }, systemImage: "arrow.down.to.line") { model.saveToPhone(asset, from: device) }
    } else {
      // 有来源链接的才有：配对过就把链接发给电脑让它下一份，没配对去配对（本机导入的没有链接，不出这一项）
      if model.canSendToComputer(asset) {
        Button(model.computer?.kind == .server ? "发到服务器" : "发到电脑", systemImage: "laptopcomputer.and.arrow.down") { model.sendAssetToComputer(asset) }
      }
      if let url = model.saver.filesURL(asset.id) {
        Button("在「文件」中查看", systemImage: "folder") { openURL(url) }
      }
    }
    if model.canEdit(ref) {
      Button("剪辑", systemImage: "scissors") {
        model.tab = .library
        model.libraryPath = [.edit(ref)]
      }
    }
    if source == .phone {
      Section {
        Button("删除", systemImage: "trash", role: .destructive, action: delete)
      }
    }
  }
}

/// 素材库还是空的
private struct EmptyLibrary: View {
  var goDownload: () -> Void

  var body: some View {
    VStack(spacing: 0) {
      Image(systemName: "photo.on.rectangle.angled")
        .font(.system(size: 34, weight: .light))
        .foregroundStyle(Palette.ink4)
        .padding(.bottom, 16)
      Text("素材库还是空的")
        .font(.cpHero)
        .foregroundStyle(Palette.ink)
      Text("下载完成的视频、音乐和图片会出现在这里")
        .font(.cpSecondary)
        .foregroundStyle(Palette.ink3)
        .multilineTextAlignment(.center)
        .padding(.top, 6)
      Button("去下载", action: goDownload)
        .buttonStyle(.primary)
        .padding(.top, 22)
    }
    .frame(maxWidth: .infinity)
    .padding(.top, 140)
  }
}
