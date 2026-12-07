// 素材的预览和详情：素材库、搜索页的第二格（Design/PaneSplit.swift）。够宽时在右格，窄的时候盖在列表上面，是同一块视图。
// 上面固定一块预览（封面 + 播放按钮；点了以后换成系统播放器，控件交给系统，画面上不放自己的玻璃），
// 下面滚动：时长和「剪辑」、标题和简介、操作、逐句字幕、信息。播放时逐句字幕提到画面下面，正在说的那一句标出来，点一句跳到那里。
// 头图两种样子：普通手机版式（只显示一格、没有竖栏）贴边到顶，`backgroundExtensionEffect()` 把封面延伸、模糊到导航栏下面（BRIEF 2.6）；
// 有竖栏或者左右并排时是一张圆角卡片，不往右侧那一列下面铺，返回键也不叠在画面上（D3 A4）。
// iPhone Duo 展开竖放、半折平放时：预览正好到折痕上沿为止（上半屏是画面），半折时下面的内容让开折痕（下半屏是字幕和操作）。
// 照桌面端素材库右栏 `pages/library/Detail.tsx`。
import AVKit
import SwiftUI

struct AssetStage: View {
  /// 看的是哪一条；nil = 还没选
  var ref: AssetRef?
  @Environment(\.paneMode) private var mode

  /// 只显示一格时这一格是整个滑进滑出的（Design/PaneSplit.swift）：里面的内容直接换，不在滑的途中再自己淡入淡出一遍
  /// （一个容器只做一次入场）。并排时照旧交叉淡化
  private var swap: AnyTransition { mode == .single ? .identity : .opacity }

  var body: some View {
    if let ref {
      StageContent(ref: ref)
        // 换了一条素材才重建；开合、转向不重建
        .id("\(ref.source)/\(ref.asset.id)")
        .transition(swap)
    } else {
      StageEmpty()
        .transition(swap)
    }
  }
}

/// 右格还没选素材
private struct StageEmpty: View {
  var body: some View {
    VStack(spacing: 6) {
      Text("选一条素材")
        .font(.cpTitle)
        .foregroundStyle(Palette.ink2)
      Text("在这里预览、播放和剪辑")
        .font(.cpSecondary)
        .foregroundStyle(Palette.ink3)
    }
    .multilineTextAlignment(.center)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .padding(.horizontal, 24)
  }
}

private struct StageContent: View {
  @Environment(\.dynamicTypeSize) private var typeSize
  var ref: AssetRef

  @Environment(AppModel.self) private var model
  @Environment(\.paneMode) private var mode
  @Environment(\.sideBarEdge) private var edge
  @Environment(\.openURL) private var openURL
  @Environment(\.accessibilityReduceMotion) private var reduce
  @State private var fold = FoldMetrics()
  @State private var confirmDelete = false
  /// 手指上一次滚这一格是什么时候
  @State private var touchedAt = Date.distantPast

  private var asset: Asset { ref.asset }
  private var source: LibrarySource { ref.source }
  /// 普通手机版式：头图贴边到顶
  private var bleed: Bool { mode == .single && edge == nil }
  /// 标题已经写在导航栏里了（只显示一格、又有竖栏时，标题那一行空着，正好放）
  private var titleInBar: Bool { mode == .single && edge != nil }
  private var playing: Bool { ref.same(model.stage.current) }
  /// 剪辑页正开在这一格上面（它是推进同一个导航栈里的）
  private var underEdit: Bool {
    (model.libraryPath + model.searchPath).contains { if case .edit = $0 { true } else { false } }
  }
  private var cues: [Cue] { model.cues(for: ref) }
  /// 电脑上的这一条点了播放、还没放起来（正在问能不能放、正在换封装、放不了）
  private var prep: StagePrep? { ref.same(model.stage.prepFor) ? model.stage.prep : nil }
  /// 说到哪一句了（跟着它滚）：正在说的，两句之间的空当里是刚说完的那一句
  private var speaking: Int? {
    guard playing else { return nil }
    let t = model.stage.position
    return cues.last { $0.start <= t }?.id
  }
  private var saving: SavingState? { model.saving[model.saveKey(ref)] }
  private var hasFile: Bool { source == .phone && FileManager.default.fileExists(atPath: asset.path) }

  var body: some View {
    ZStack {
      // 量这一格有多大、折痕压在哪（Color 待在安全区里，量到的就是内容区）
      Color.clear.readFold { fold = $0 }
      ScrollViewReader { proxy in
      ScrollView {
        VStack(alignment: .leading, spacing: 18) {
          if !pinsMeta { metaLine }
          prepNote
          if playing && !cues.isEmpty { cueSection }
          if !titleInBar || !asset.desc.isEmpty { titleBlock }
          if source == .phone { phoneActions } else { remoteActions }
          if !playing && !cues.isEmpty { cueSection }
          VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title: "信息")
            info
          }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, 14)
        .padding(.bottom, 28)
      }
      // 滚动边缘：柔和的渐隐模糊，不要硬分界线（BRIEF 2.7）
      .scrollEdgeEffectStyle(.soft, for: .all)
      .pinnedTop { previewBar }
      // 手指正在滚、刚滚过：不抢着滚回正在说的那一句
      .onScrollPhaseChange { _, phase in
        if phase.isScrolling { touchedAt = .now }
      }
      // 正在说的一句跟着走：换了一句就把它带到看得见的地方（手指刚动过列表的这几秒不带）。减少动态效果时直接到位
      .onChange(of: speaking) { _, id in
        guard let id, Date.now.timeIntervalSince(touchedAt) > 4 else { return }
        withAnimation(reduce ? nil : Motion.swap) { proxy.scrollTo("cue-\(id)", anchor: .center) }
      }
      }
    }
    // 这条素材的逐句字幕：电脑上的向电脑要，这台设备上的读自己的素材库
    .task(id: model.key(ref)) { await model.loadCues(ref) }
    .confirmationDialog(ThisDevice.line { String(localized: "从这台\($0)上删掉？") }, isPresented: $confirmDelete, titleVisibility: .visible) {
      Button("删除", role: .destructive) {
        model.deleteAsset(asset)
        model.librarySelection = nil
      }
    } message: {
      Text("文件会从 Captae 里删掉。已经存进相册的不受影响")
    }
    .countCreation("预览格")
  }

  // MARK: 预览

  /// 预览多高：16:9；不超过这一格高度的六成（外屏横放时内容区只有 350 高）；
  /// 有横着的折痕时（iPhone Duo 展开竖放、半折平放）正好到折痕上沿为止
  private var previewHeight: CGFloat {
    let w = fold.size.width - (bleed ? 0 : Spacing.page * 2)
    guard w > 0 else { return 200 }
    var h = w * 9 / 16
    if let crease = fold.horizontal { h = min(h, crease.minY - (bleed ? 0 : 8)) }
    return min(h, max(fold.size.height * 0.6, 120))
  }

  private var previewBar: some View {
    VStack(spacing: 0) {
      preview
        .frame(height: previewHeight)
        .frame(maxWidth: .infinity)
        .background(.black)
        .clipShape(.rect(cornerRadius: bleed ? 0 : Radius.lg, style: .continuous))
        .backgroundExtensionEffect(isEnabled: bleed && !playing && asset.kind != .audio && asset.thumb != nil)
        .padding(.horizontal, bleed ? 0 : Spacing.page)
        .padding(.top, bleed ? 0 : 8)
      // 半折平放：折痕里不放东西，下面的内容从折痕下沿开始
      if let crease = fold.horizontal, model.posture == .halfOpen {
        Color.clear.frame(height: crease.height)
      }
      if pinsMeta {
        // 位置和它在滚动内容里时一样（上 14；下 4 加内容自己的上 14 等于原来两块之间的 18），换过来不跳
        metaLine
          .padding(.horizontal, Spacing.page)
          .padding(.top, 14)
          .padding(.bottom, 4)
          // 垫上页面的底色：系统给顶栏的渐隐只是把后面的内容变淡，字幕还是会从这一行字后面透出来、叠在一起
          .background(Palette.main)
      }
    }
  }

  /// 边放边跟着字幕滚的时候，「剪辑」那一行跟画面一起钉在上面：不然滚几句它就出了屏幕，要剪得先把列表拖回顶上
  private var pinsMeta: Bool { playing && !cues.isEmpty }

  @ViewBuilder
  private var preview: some View {
    // 剪辑页开在上面时这里不挂播放器：同一个播放器同时挂在两处，iPad（iOS 26.5）上实测剪辑页那一块就不出画面
    if playing && !underEdit {
      // 系统播放器：控制条、画中画、隔空播放都是系统的
      VideoPlayer(player: model.stage.player)
        .countCreation("播放画面")
    } else {
      Thumb(name: asset.thumb, duration: asset.dur, radius: 0, audio: asset.kind == .audio)
        .overlay {
          if let prep, case .checking = prep {
            PrepBadge(text: "正在准备播放…")
          } else if let prep, case let .preparing(p) = prep {
            PrepBadge(text: "电脑正在换成能放的封装…", percent: p)
          } else if asset.kind != .image {
            Button(action: play) {
              Image(systemName: "play.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 54, height: 54)
                .background(Color.black.opacity(0.45), in: .circle)
                .contentShape(.circle)
            }
            .buttonStyle(.circle)
            .accessibilityLabel("播放")
          }
        }
    }
  }

  /// 这台设备上的文件不在了也交给 `model.play`：它会说一声「文件已经不在了」，不是点了没反应
  private func play() {
    model.play(ref)
  }

  /// 电脑上的这一条放不了、没放成：预览下面一行说清楚（「存到手机」就在下面）
  @ViewBuilder
  private var prepNote: some View {
    if let prep, case let .unplayable(what) = prep {
      StatusRow(
        tone: .plain, icon: "play.slash", title: ThisDevice.line { String(localized: "这条在\($0)上放不了") },
        hint: String(localized: "\(what)系统播放器不认。可以存下来用别的 App 看，或者在电脑上转成 MP4 再放")
      ) {}
    } else if let prep, case let .failed(why) = prep {
      StatusRow(tone: .err, icon: "exclamationmark.circle.fill", title: String(localized: "没能播放"), hint: why) {
        Button("重试", action: play)
          .buttonStyle(.secondary)
      }
    }
  }

  // MARK: 时长和「剪辑」

  private var metaLine: some View {
    // 平常一行：左边来源、格式、分辨率、时长，右边「剪辑」。辅助功能的大字号下上下排：
    // 并排的话那一行字只剩半屏宽，三行也放不下，分辨率被截成「1920×80…」
    let row = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
    return row {
      // 来源、格式、时长已经写在标题栏的副标题里时，这里只写分辨率和大小
      Text(verbatim: (titleInBar ? [asset.res, asset.size] : [asset.src, asset.fmt, asset.res, asset.dur]).filter { !$0.isEmpty }.joined(separator: " · "))
        .font(.cpMeta)
        .monospacedDigit()
        .foregroundStyle(Palette.ink3)
        .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
        .fixedSize(horizontal: false, vertical: true)
      if !typeSize.isAccessibilitySize { Spacer(minLength: 8) }
      if model.canEdit(ref) {
        // 剪辑：标出几段、按字幕删几句（Edit/EditView.swift）。导出交给电脑或服务器，本机素材在本机导出。
        // 电脑端太旧、不会存剪辑方案时这颗按钮不出现
        NavigationLink(value: Route.edit(ref)) {
          Label("剪辑", systemImage: "scissors")
        }
        .buttonStyle(.secondary)
        .fixedSize()
      }
    }
  }

  // MARK: 标题

  private var titleBlock: some View {
    VStack(alignment: .leading, spacing: 6) {
      if !titleInBar {
        Text(asset.title)
          .font(Typo.font(.semibold, 20, relativeTo: .title3))
          .foregroundStyle(Palette.ink)
          .fixedSize(horizontal: false, vertical: true)
      }
      if !asset.desc.isEmpty {
        Text(asset.desc)
          .font(.cpSecondary)
          .foregroundStyle(Palette.ink2)
          .fixedSize(horizontal: false, vertical: true)
      }
    }
  }

  // MARK: 逐句字幕

  private var cueSection: some View {
    VStack(alignment: .leading, spacing: 8) {
      SectionLabel(title: "字幕", detail: String(localized: "\(cues.count) 句 · 点一句跳到那里"))
      CueList(cues: cues, position: playing ? model.stage.position : nil) { cue in
        if playing {
          model.stage.seek(cue.start)
        } else {
          var at = ref
          at.seek = cue.start
          model.play(at)
        }
      }
    }
  }

  // MARK: 操作

  /// 平常四颗并排；辅助功能的大字号下排成两行两列、字可以折三行：并排时每颗只有七八十点宽，
  /// 德文「An Computer senden」「In „Dateien“ anzeigen」被截成「An Comp…」「In „Datei…」（iPad、最大字号实拍）
  @ViewBuilder
  private var phoneActions: some View {
    if typeSize.isAccessibilitySize {
      LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 2), spacing: 8) { actionTiles }
    } else {
      HStack(spacing: 8) { actionTiles }
    }
  }

  @ViewBuilder
  private var actionTiles: some View {
    if hasFile {
      ShareLink(item: URL(filePath: asset.path)) {
        ActionTileLabel(title: "分享", icon: "square.and.arrow.up")
      }
      .buttonStyle(.tile)
    } else {
      ActionTile(title: "分享", icon: "square.and.arrow.up") {}
    }
    // 有来源链接的才有这一颗：配对过就把链接发给电脑（或服务器）让它下一份，没配对去配对。本机导入的没有链接，不出
    if model.canSendToComputer(asset) {
      ActionTile(title: model.computer?.kind == .server ? "发到服务器" : "发到电脑", icon: "laptopcomputer.and.arrow.down") {
        model.sendAssetToComputer(asset)
      }
    }
    ActionTile(title: "在「文件」中查看", icon: "folder") {
      if let url = model.saver.filesURL(asset.id) { openURL(url) }
    }
    .disabled(model.saver.filesURL(asset.id) == nil && !model.isDemo)
    ActionTile(title: "删除", icon: "trash", tint: Palette.err) { confirmDelete = true }
  }

  @ViewBuilder
  private var remoteActions: some View {
    VStack(spacing: 10) {
      if let p = saving {
        SavingProgress(progress: p, total: Double(asset.bytes) / 1_000_000) { model.cancelSave(ref) }
      } else if model.isSavedToPhone(ref) {
        // 7 天内从这台电脑存到过（RemoteHub 的记录），而且这台设备上那一份还在：写「已存到」，不再给存的按钮。
        // 那一份删掉了（在素材库里删的、文件没了）就不算，下面照旧是「存到」
        Label(ThisDevice.line { String(localized: "已存到\($0)") }, systemImage: "checkmark.circle.fill")
          .font(.cpSecondaryMedium)
          .foregroundStyle(Palette.ok)
          .frame(maxWidth: .infinity)
          .padding(.vertical, 12)
          .well(radius: Radius.lg)
      } else {
        Button {
          if model.isDemo {
            model.saving[model.saveKey(ref)] = SavingState(fraction: 0, speed: 0)
          } else {
            model.saveToPhone(asset, from: model.deviceID(of: ref))
          }
        } label: {
          Label(ThisDevice.line { String(localized: "存到\($0)") }, systemImage: "arrow.down.to.line")
        }
        .buttonStyle(.primaryWide)
        .disabled(!model.online(ref) && !model.isDemo)
      }
      if let link = URL(string: asset.page.isEmpty ? asset.url : asset.page), !link.absoluteString.isEmpty {
        ShareLink(item: link) {
          Label("分享链接", systemImage: "link")
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.secondaryLarge)
      }
    }
  }

  // MARK: 信息

  private var info: some View {
    VStack(spacing: 0) {
      let rows = infoRows
      ForEach(Array(rows.enumerated()), id: \.offset) { i, row in
        InfoRow(label: row.0, value: row.1, mono: row.2, link: row.2)
        if i < rows.count - 1 { RowDivider() }
      }
    }
    .padding(.horizontal, 14)
    .card()
  }

  private var infoRows: [(String, String, Bool)] {
    var rows: [(String, String, Bool)] = []
    if !asset.page.isEmpty { rows.append((String(localized: "来源"), bare(asset.page), true)) }
    rows.append((String(localized: "格式"), asset.fmt, false))
    if !asset.res.isEmpty { rows.append((String(localized: "分辨率"), asset.res, false)) }
    if !asset.dur.isEmpty { rows.append((String(localized: "时长"), asset.dur, false)) }
    rows.append((String(localized: "大小"), asset.size, false))
    if let c = asset.category { rows.append((String(localized: "分类"), c, false)) }
    rows.append((String(localized: "下载于"), asset.createdAt > 0 ? Fmt.whenFull(asset.createdAt) : asset.when, false))
    rows.append((String(localized: "位置"), source == .computer ? String(localized: "\(model.computerName ?? String(localized: "电脑")) · 影片 › Captae") : place, false))
    return rows
  }

  /// 这台设备上的素材存到了哪：相册 /「文件」› Captae（还没存好时是 Captae 里）
  private var place: String {
    switch model.saver.places[asset.id]?.kind {
    case .photos: String(localized: "相册")
    case .files: String(localized: "「文件」› Captae")
    case nil: model.isDemo ? asset.path : String(localized: "Captae 里")
    }
  }

  /// 去掉协议和 www.，显示用
  private func bare(_ u: String) -> String {
    var s = u
    for p in ["https://", "http://"] where s.hasPrefix(p) { s.removeFirst(p.count) }
    if s.hasPrefix("www.") { s.removeFirst(4) }
    if s.hasSuffix("/") { s.removeLast() }
    return s
  }
}

// MARK: - 逐句字幕

/// 逐句字幕：一句一行，左边是时间（等宽数字），正在说的那一句标出来（强调色的小竖条，字加重），点一句跳到那里。
/// 素材详情和剪辑页共用；剪辑页里还能选中几句（`picked`）、删掉的划掉（`removed`）
struct CueList: View {
  var cues: [Cue]
  /// 播到第几秒；nil = 没在播
  var position: Double?
  /// 选中的几句（剪辑页）
  var picked: Set<Int> = []
  /// 已经删掉的几句（剪辑页）：划掉、变淡
  var removed: Set<Int> = []
  /// 要不要画选择圈（剪辑页）
  var selectable = false
  var onTap: (Cue) -> Void
  /// 时间那一列多宽：跟着字号放大（大字号时「0:23」不折成两行）
  @ScaledMetric(relativeTo: .caption) private var timeWidth: CGFloat = 38

  private func current(_ cue: Cue) -> Bool {
    guard let position else { return false }
    return position >= cue.start && position < cue.end
  }

  var body: some View {
    VStack(spacing: 0) {
      ForEach(Array(cues.enumerated()), id: \.element.id) { i, cue in
        Button {
          onTap(cue)
        } label: {
          row(cue)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(picked.contains(cue.id) ? .isSelected : [])
        if i < cues.count - 1 { RowDivider(leading: selectable ? 46 : 62) }
      }
    }
    .card()
  }

  private func row(_ cue: Cue) -> some View {
    let now = current(cue)
    let gone = removed.contains(cue.id)
    return HStack(alignment: .firstTextBaseline, spacing: 10) {
      if selectable {
        Image(systemName: picked.contains(cue.id) ? "checkmark.circle.fill" : "circle")
          .font(.system(size: 19))
          .foregroundStyle(picked.contains(cue.id) ? Palette.accent : Palette.ink4)
          .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 4 }
      }
      Text(verbatim: Fmt.clock(cue.start))
        .font(.cpMono(12, relativeTo: .caption))
        .foregroundStyle(now ? Palette.accentInk : Palette.ink3)
        .lineLimit(1)
        .frame(width: timeWidth, alignment: .leading)
      Text(verbatim: cue.text)
        .font(now ? .cpSecondaryMedium : .cpSecondary)
        .foregroundStyle(gone ? Palette.ink4 : now ? Palette.ink : Palette.ink2)
        .strikethrough(gone, color: Palette.ink4)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
    .padding(.horizontal, 12)
    .padding(.vertical, 10)
    .id("cue-\(cue.id)")
    // 每一句在哪（剪辑页的笔画要知道）
    .anchorPreference(key: CueRowKey.self, value: .bounds) { [cue.id: $0] }
    .background(alignment: .leading) {
      // 正在说的这一句：左边一条强调色的小竖条
      if now {
        Capsule().fill(Palette.accent).frame(width: 3).padding(.vertical, 9).padding(.leading, 3)
      }
    }
    .contentShape(.rect)
  }
}

/// 每一句字幕的位置（按字幕的 id）
nonisolated struct CueRowKey: PreferenceKey {
  static var defaultValue: [Int: Anchor<CGRect>] { [:] }
  static func reduce(value: inout [Int: Anchor<CGRect>], nextValue: () -> [Int: Anchor<CGRect>]) {
    value.merge(nextValue()) { $1 }
  }
}

/// 预览上的一句状态（正在准备播放、电脑正在换封装）：有状态文字的等待不放转圈，让文字扫光（MOTION m）
private struct PrepBadge: View {
  var text: LocalizedStringKey
  /// 0…1；没有就不写百分比
  var percent: Double?

  var body: some View {
    HStack(spacing: 8) {
      ShimmerText(text: text, font: .cpMetaMedium)
      if let percent {
        Text(Fmt.percent(percent))
          .font(.cpMeta)
          .monospacedDigit()
          .foregroundStyle(Palette.ink2)
      }
    }
    .padding(.horizontal, 14)
    .padding(.vertical, 9)
    .background(Palette.card.opacity(0.94), in: .capsule)
    .accessibilityElement(children: .combine)
  }
}

// MARK: - 操作方块

/// 一个操作：图标在上、字在下（白卡）
private struct ActionTile: View {
  var title: LocalizedStringKey
  var icon: String
  var tint: Color = Palette.ink
  var action: () -> Void

  var body: some View {
    Button(action: action) {
      ActionTileLabel(title: title, icon: icon, tint: tint)
    }
    .buttonStyle(.tile)
  }
}

/// 操作方块的样子（ShareLink 也用它）
private struct ActionTileLabel: View {
  var title: LocalizedStringKey
  var icon: String
  var tint: Color = Palette.ink
  @Environment(\.isEnabled) private var enabled
  @Environment(\.dynamicTypeSize) private var typeSize

  var body: some View {
    VStack(spacing: 6) {
      Image(systemName: icon)
        .font(.system(size: 18, weight: .regular))
        .foregroundStyle(tint)
        .frame(height: 22)
      Text(title)
        .font(.cpSmall)
        .foregroundStyle(Palette.ink2)
        .multilineTextAlignment(.center)
        .lineLimit(typeSize.isAccessibilitySize ? 3 : 2)
        .fixedSize(horizontal: false, vertical: true)
    }
    .frame(maxWidth: .infinity, minHeight: 74)
    .padding(.horizontal, 4)
    .card()
    .contentShape(.rect)
    .opacity(enabled ? 1 : 0.45)
  }
}

/// 操作方块按下：缩到 .98（大块卡片，MOTION 1.2）
private struct TileButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.modifier(PressScale(pressed: configuration.isPressed, scale: 0.98))
  }
}

extension ButtonStyle where Self == TileButtonStyle {
  fileprivate static var tile: TileButtonStyle { TileButtonStyle() }
}

/// 正在存到这台设备：主按钮的位置变成进度
private struct SavingProgress: View {
  var progress: SavingState
  /// MB
  var total: Double
  var cancel: () -> Void = {}
  @Environment(AppModel.self) private var model

  private var remaining: String {
    progress.speed > 0 ? " · " + String(localized: "剩余 \(Fmt.dur(total * (1 - progress.fraction) / progress.speed))") : ""
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 9) {
      HStack(alignment: .firstTextBaseline) {
        Text(verbatim: ThisDevice.line { String(localized: "正在存到\($0)") })
          .font(.cpBodyMedium)
          .foregroundStyle(Palette.ink)
        Spacer(minLength: 8)
        Text(Fmt.percent(progress.fraction))
          .font(.cpBodyMedium)
          .monospacedDigit()
          .foregroundStyle(Palette.ink)
      }
      ProgressBar(value: progress.fraction, label: ThisDevice.line { String(localized: "存到\($0)的进度") })
      HStack {
        Text("\(Fmt.mb(total * progress.fraction)) / \(Fmt.mb(total))\(remaining)")
          .font(.cpMeta)
          .monospacedDigit()
          .foregroundStyle(Palette.ink3)
        Spacer(minLength: 8)
        Button("取消", action: cancel)
          .buttonStyle(.link)
      }
    }
    .padding(14)
    .well(radius: Radius.lg)
  }
}
