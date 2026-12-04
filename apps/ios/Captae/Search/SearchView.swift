// 搜索标签（BRIEF 2.2）：系统的搜索标签（`Tab(role: .search)`，系统放在最右、单独一个圆），搜所有设备。
// 搜索框用系统的 `.searchable`，不加背景。
// 1.0（PLAN 3C）：一个框，四种命中，分开摆：
//   下载（任务的标题、来源）、素材库（标题、来源、标签）：手机上自己搜。
//   台词（哪一句、第几秒）、画面相近的（哪一帧、第几秒）：手机不建索引，发给电脑或服务器去搜。
//     画面是按画面内容找的，不一定都对，所以单独一组、标成「画面相近的」，不当成精确结果摆。
// 够宽时（iPhone Duo 展开横放、iPad）结果在左格，点一条在右格预览、停在那一秒；窄的时候预览盖在结果上面（Design/PaneSplit.swift）。
// 搜索框在哪（实测 S4b 第 2 节）：有竖栏、横向又是 compact 时（iPhone Duo 合上、分屏的一半），系统把搜索框藏在标题下面、
// 要把列表往下拉才露出来，所以这时改成一直显示在标题下面；别的姿态照系统默认。
import SwiftUI

struct SearchView: View {
  @Environment(AppModel.self) private var model
  @Environment(\.sideBarEdge) private var edge
  @Environment(\.horizontalSizeClass) private var hSize
  @State private var mode: PaneMode = .single

  private var detail: DetailTitle? {
    guard mode == .single, let ref = model.searchSelection else { return nil }
    let a = ref.asset
    return DetailTitle(title: a.title, subtitle: [a.src, a.fmt, a.dur].filter { !$0.isEmpty }.joined(separator: " · ")) {
      model.searchSelection = nil
    }
  }

  /// 搜索框里的提示：电脑会搜什么就写什么（电脑端太旧时只搜得了标题）
  private var prompt: Text {
    let cues = model.computers.contains { model.can(.cuesSearch, on: $0.id) }
    let frames = model.computers.contains { model.can(.framesSearch, on: $0.id) }
    return frames ? Text("搜标题、台词、画面") : cues ? Text("搜标题、台词") : Text("搜标题、来源、标签")
  }

  var body: some View {
    @Bindable var model = model
    PaneSplit(mode: $mode, showsSecondary: model.searchSelection != nil, onBack: { model.searchSelection = nil }) {
      SearchResults()
    } secondary: {
      Lingering(value: model.searchSelection, single: mode == .single) { AssetStage(ref: $0) }
    }
    .pageBackground()
    .navigationTitle(detail.map { edge != nil ? $0.title : "" } ?? String(localized: "搜索"))
    .navigationSubtitle(detail.map { edge != nil ? $0.subtitle : "" } ?? (model.computer == nil ? model.phoneLabel : String(localized: "全部设备")))
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if let detail {
        ToolbarItem(placement: .cancellationAction) {
          Button("返回", systemImage: "chevron.backward", action: detail.back)
        }
      }
      DownloadRingItem(visible: edge != nil || !model.tabBarAtBottom)
    }
    .background { TabBarPlacementReader() }
    .searchable(
      text: $model.searchQuery,
      placement: edge != nil && hSize == .compact ? .navigationBarDrawer(displayMode: .always) : .automatic,
      prompt: prompt)
    .onChange(of: model.searchQuery, initial: true) { _, q in model.searchLibrary(q) }
  }
}

/// 结果这一格
private struct SearchResults: View {
  @Environment(AppModel.self) private var model
  @Environment(\.paneMode) private var mode
  @State private var width: CGFloat = 370

  private var query: String { model.searchQuery.trimmingCharacters(in: .whitespaces) }

  private func hit(_ s: String...) -> Bool { s.contains { $0.localizedCaseInsensitiveContains(query) } }

  private var jobs: [DownloadItem] {
    model.items.filter { hit($0.job.title, $0.job.siteName, $0.job.src) }
  }

  /// 素材：先手机上的、再电脑上的；同名的两台都列出来（在哪台设备上不一样）
  private var assets: [(Asset, LibrarySource, String?)] {
    // 手机上的在核心里搜、电脑上的交给电脑搜（标题、简介、标签、来源，不受素材库分页影响）；演示数据在这里筛
    if model.isDemo {
      let c = model.computer == nil ? [] : model.computerAssets.filter { hit($0.title, $0.src) }.map { ($0, LibrarySource.computer, String?.none) }
      return model.phoneAssets.filter { hit($0.title, $0.src) }.map { ($0, LibrarySource.phone, String?.none) } + c
    }
    return model.searchHits.map { ($0, LibrarySource.phone, String?.none) } + model.remoteHits.map { ($0.asset, LibrarySource.computer, Optional($0.device)) }
  }

  /// 有没有电脑会搜台词、会搜画面（不会的那一行说明不出现）
  private var canCues: Bool { model.computers.contains { model.can(.cuesSearch, on: $0.id) } }
  private var canFrames: Bool { model.computers.contains { model.can(.framesSearch, on: $0.id) } }

  private var cueHits: [CueHit] { query.isEmpty ? [] : model.cueHits }
  private var frameHits: [FrameHit] { query.isEmpty ? [] : model.frameHits }
  private var nothing: Bool { jobs.isEmpty && assets.isEmpty && cueHits.isEmpty && frameHits.isEmpty }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 8) {
        if query.isEmpty {
          hint
        } else if nothing {
          ContentUnavailableView.search(text: query)
            .padding(.top, 60)
        } else {
          if !jobs.isEmpty { jobSection }
          if !assets.isEmpty { assetSection }
          if !cueHits.isEmpty { cueSection }
          if !frameHits.isEmpty { frameSection }
          remoteNote
        }
      }
      .padding(.horizontal, Spacing.page)
      .padding(.bottom, 20)
      .onGeometryChange(for: CGFloat.self) { $0.size.width - Spacing.page * 2 } action: { width = $0 }
    }
    // 滚动边缘：柔和的渐隐模糊，不要硬分界线（BRIEF 2.7）
    .scrollEdgeEffectStyle(.soft, for: .all)
  }

  /// 还没打字：说清楚能搜什么、台词和画面是谁搜的
  private var hint: some View {
    VStack(alignment: .leading, spacing: 10) {
      Text("搜所有设备上的下载和素材")
        .font(.cpSecondaryMedium)
        .foregroundStyle(Palette.ink2)
      VStack(alignment: .leading, spacing: 8) {
        hintLine("text.alignleft", "标题、来源、标签")
        if canCues { hintLine("captions.bubble", "台词：哪一句、第几秒") }
        if canFrames { hintLine("photo", "画面：用一句话描述，比如「有猫的镜头」") }
      }
      if let c = model.computer {
        // 电脑端太旧（不会搜台词）时这一行不出现：只搜得了标题
        if canCues {
          Text(verbatim: named(c.name) { canFrames ? String(localized: "台词和画面交给\($0)去搜，它不在线时只搜标题") : String(localized: "台词交给\($0)去搜，它不在线时只搜标题") })
            .font(.cpMeta)
            .foregroundStyle(Palette.ink3)
            .fixedSize(horizontal: false, vertical: true)
        }
      } else {
        Text("台词和画面要配对电脑或服务器以后才能搜")
          .font(.cpMeta)
          .foregroundStyle(Palette.ink3)
      }
    }
    .padding(.horizontal, 4)
    .padding(.top, 10)
  }

  private func hintLine(_ icon: String, _ text: LocalizedStringKey) -> some View {
    HStack(spacing: 10) {
      Image(systemName: icon)
        .font(.system(size: 14))
        .foregroundStyle(Palette.ink3)
        .frame(width: 20)
      Text(text)
        .font(.cpSecondary)
        .foregroundStyle(Palette.ink2)
    }
  }

  private func select(_ asset: Asset, _ source: LibrarySource, _ device: String? = nil, at seek: Double? = nil) {
    let ref = AssetRef(asset: asset, source: source, seek: seek, device: device)
    if let device { model.computerID = device }
    model.searchSelection = ref
    // 台词、画面的命中：从那一秒播（设计稿的演示数据停在那一秒，截图稳定）
    if seek != nil { model.play(ref, paused: model.isDemo) }
  }

  private func selected(_ asset: Asset, _ source: LibrarySource, _ device: String? = nil) -> Bool {
    mode == .sideBySide && AssetRef(asset: asset, source: source, device: device).same(model.searchSelection)
  }

  // MARK: 下载

  private var jobSection: some View {
    Group {
      SectionLabel(title: "下载", detail: String(localized: "\(jobs.count) 个"))
        .padding(.top, 6)
      VStack(spacing: 0) {
        ForEach(Array(jobs.enumerated()), id: \.element.id) { i, item in
          Button {
            model.detail = item
          } label: {
            ResultRow(
              thumb: item.job.thumb, audio: item.job.audio, title: item.job.title,
              icon: item.placement == .computer ? (model.computer?.icon ?? "laptopcomputer") : model.deviceIcon,
              detail: [device(item.placement), jobState(item)].joined(separator: " · "))
          }
          .buttonStyle(.plain)
          if i < jobs.count - 1 { RowDivider(leading: 90) }
        }
      }
      .card()
    }
  }

  // MARK: 素材库

  private var assetSection: some View {
    Group {
      SectionLabel(title: "素材库", detail: String(localized: "\(assets.count) 项"))
        .padding(.top, 14)
      VStack(spacing: 0) {
        ForEach(Array(assets.enumerated()), id: \.offset) { i, pair in
          Button {
            select(pair.0, pair.1, pair.2)
          } label: {
            ResultRow(
              thumb: pair.0.thumb, audio: pair.0.kind == .audio, title: pair.0.title,
              icon: pair.1 == .computer ? (model.computer?.icon ?? "laptopcomputer") : model.deviceIcon,
              detail: [device(pair.1 == .computer ? .computer : .phone), pair.0.fmt, pair.0.dur].filter { !$0.isEmpty }.joined(separator: " · "),
              selected: selected(pair.0, pair.1, pair.2) && model.searchSelection?.seek == nil)
          }
          .buttonStyle(.plain)
          if i < assets.count - 1 { RowDivider(leading: 90) }
        }
      }
      .card()
    }
  }

  // MARK: 台词

  private var cueSection: some View {
    Group {
      SectionLabel(title: "台词", detail: String(localized: "\(cueHits.count) 句"))
        .padding(.top, 14)
      VStack(spacing: 0) {
        ForEach(Array(cueHits.enumerated()), id: \.element.id) { i, h in
          Button {
            select(h.asset, h.source, h.device, at: h.cue.start)
          } label: {
            CueHitRow(hit: h, query: query, selected: selected(h.asset, h.source, h.device) && model.searchSelection?.seek == h.cue.start)
          }
          .buttonStyle(.plain)
          if i < cueHits.count - 1 { RowDivider(leading: 12) }
        }
      }
      .card()
    }
  }

  // MARK: 画面相近的

  /// 一行放几张小图：每张至少 104 宽，取偶数
  private var frameColumns: [GridItem] {
    let fit = Int((width + 8) / (104 + 8))
    let n = max(2, fit - fit % 2)
    return Array(repeating: GridItem(.flexible(), spacing: 8), count: n)
  }

  private var frameSection: some View {
    Group {
      SectionLabel(title: "画面相近的", detail: String(localized: "按画面内容找的，不一定都对"))
        .padding(.top, 14)
      LazyVGrid(columns: frameColumns, spacing: 10) {
        ForEach(frameHits) { h in
          Button {
            select(h.asset, h.source, h.device, at: h.time)
          } label: {
            VStack(alignment: .leading, spacing: 4) {
              // 那一帧的小图取到之前先垫素材的封面
              Thumb(name: h.thumb ?? h.asset.thumb, duration: Fmt.clock(h.time), radius: Radius.sm)
                .aspectRatio(16 / 9, contentMode: .fit)
                .overlay {
                  if selected(h.asset, h.source, h.device) && model.searchSelection?.seek == h.time {
                    RoundedRectangle(cornerRadius: Radius.sm, style: .continuous).strokeBorder(Palette.accent, lineWidth: 2)
                  }
                }
              Text(verbatim: h.asset.title)
                .font(.cpSmall)
                .foregroundStyle(Palette.ink3)
                .lineLimit(1)
            }
            .contentShape(.rect)
          }
          // 小图按下缩到 .97（桌面端搜索结果里的小图同一个数，MOTION j）
          .buttonStyle(.press)
          .accessibilityLabel(Text("\(h.asset.title)，\(Fmt.clock(h.time))"))
        }
      }
    }
  }

  /// 最下面一行：台词和画面是哪台搜的
  @ViewBuilder
  private var remoteNote: some View {
    if let c = model.computer, !(cueHits.isEmpty && frameHits.isEmpty) {
      Text(verbatim: named(c.name) { frameHits.isEmpty ? String(localized: "台词是\($0)搜的") : String(localized: "台词和画面是\($0)搜的") })
        .font(.cpSmall)
        .foregroundStyle(Palette.ink4)
        .padding(.horizontal, 4)
        .padding(.top, 10)
    }
  }

  private func device(_ p: Placement) -> String {
    p == .computer ? (model.computerName ?? "") : model.phoneLabel
  }

  private func jobState(_ item: DownloadItem) -> String {
    switch item.view {
    case .dl: Fmt.percent(item.job.progress)
    case .pause: String(localized: "已暂停")
    case .queue: String(localized: "排队中")
    case .pick: String(localized: "等你选清晰度")
    case .probe: String(localized: "正在读取")
    case .done: String(localized: "已完成")
    case .waiting: String(localized: "等电脑上线")
    default: String(localized: "没有成功")
    }
  }
}

/// 一条结果：封面小图 + 标题 + 「在哪台设备 · 状态或格式」
private struct ResultRow: View {
  var thumb: String?
  var audio: Bool
  var title: String
  var icon: String
  var detail: String
  var selected = false
  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    HStack(spacing: 12) {
      Thumb(name: thumb, radius: 6, audio: audio)
        .frame(width: 64, height: 36)
      VStack(alignment: .leading, spacing: 2) {
        Text(verbatim: title)
          .font(.cpSecondaryMedium)
          .foregroundStyle(Palette.ink)
          .lineLimit(2)
        HStack(spacing: 5) {
          Image(systemName: icon)
            .font(.system(size: 11))
          Text(verbatim: detail)
            // 「在哪台设备 · 状态或格式」：辅助功能的大字号下一行只放得下设备名的前几个字，折行，不把后面的状态截掉
            .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
        }
        .font(.cpMeta)
        .monospacedDigit()
        .foregroundStyle(Palette.ink3)
      }
      Spacer(minLength: 0)
      Image(systemName: "chevron.right")
        .font(.system(size: 12, weight: .semibold))
        .foregroundStyle(Palette.ink4)
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 10)
    .background(selected ? Color.black.opacity(0.065) : .clear)
    .contentShape(.rect)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(selected ? .isSelected : [])
  }
}

/// 一句台词命中：这一句（搜的词加重），下面一行是第几秒、哪条素材
private struct CueHitRow: View {
  var hit: CueHit
  var query: String
  var selected: Bool

  /// 把搜的词加重（不上色：强调色不用在这里）
  private var sentence: AttributedString {
    var s = AttributedString(hit.cue.text)
    s.font = .cpSecondary
    s.foregroundColor = Palette.ink2
    var from = s.startIndex
    while let r = s[from...].range(of: query, options: .caseInsensitive) {
      s[r].font = .cpSecondaryMedium
      s[r].foregroundColor = Palette.ink
      from = r.upperBound
    }
    return s
  }

  var body: some View {
    HStack(alignment: .top, spacing: 10) {
      Text(verbatim: Fmt.clock(hit.cue.start))
        .font(.cpMono(11, relativeTo: .caption2, weight: .monoMedium))
        .foregroundStyle(Palette.ink2)
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .background(Palette.well, in: .rect(cornerRadius: 5, style: .continuous))
        .padding(.top, 1)
      VStack(alignment: .leading, spacing: 3) {
        Text(sentence)
          .fixedSize(horizontal: false, vertical: true)
        Text(verbatim: hit.asset.title)
          .font(.cpMeta)
          .foregroundStyle(Palette.ink3)
          .lineLimit(1)
      }
      Spacer(minLength: 0)
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 10)
    .background(selected ? Color.black.opacity(0.065) : .clear)
    .contentShape(.rect)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(selected ? .isSelected : [])
  }
}
