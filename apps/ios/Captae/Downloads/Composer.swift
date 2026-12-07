// 输入卡（Perplexity 式两行，BRIEF 2.4）：第一行输入链接（认出网站时左边出网站图标），
// 第二行左边「粘贴」，中间两个胶囊菜单（去向、格式），右边圆形发送（近黑，没输入时灰）。
// 两种放法：从下载条点开的 sheet（系统玻璃 sheet，卡本身不加背景）；下载页空状态里内嵌（白卡）。
// 不再有自己加的玻璃：第一版的 `.glassEffect` 输入框去掉了。
// 上架版：认出 YouTube 这类网站、去向又是这台 iPhone 时，去向自动改到电脑，下面一行橙色小字说明。
import CaptaeKit
import SwiftUI

/// 保存成什么（桌面端 model.ts 的 FMT）
enum FormatChoice: String, CaseIterable, Identifiable {
  case best = "MP4 · 最清晰"
  case p1080 = "MP4 · 1080p"
  case p720 = "MP4 · 720p"
  case mp3 = "只要声音 · MP3"
  case webm = "WebM · 最清晰"
  case mkv = "MKV · 最清晰"
  case keep = "保持原来的格式"
  case aac = "只要声音 · AAC"
  case flac = "只要声音 · FLAC"

  var id: String { rawValue }
  static let main: [FormatChoice] = [.best, .p1080, .p720, .mp3]
  static let more: [FormatChoice] = [.webm, .mkv, .keep, .aac, .flac]

  /// 显示用的名字（进本地化）
  var title: LocalizedStringKey { LocalizedStringKey(rawValue) }
  /// 同一个名字，已经译好的字符串：放进只收 String 的部件、拼进别的句子时用（直接用 rawValue 的话英文界面里是中文）
  var label: String { String(localized: String.LocalizationValue(rawValue)) }
}

struct ComposerCard: View {
  enum Style {
    /// 在 sheet 里：系统玻璃 sheet 是底，卡本身不加背景
    case sheet
    /// 下载页空状态里：白卡
    case embedded
  }

  var style: Style
  @Binding var text: String
  @Binding var target: Placement
  @Binding var format: FormatChoice
  var focus: FocusState<Bool>.Binding
  var onSend: () -> Void
  /// 点了「粘贴」、链接填进来以后
  var onPaste: (() -> Void)? = nil
  /// 只下一段：起止时间；nil = 整条（1.0，交给电脑或服务器下的才有）
  var section: Binding<ClipSection?>? = nil

  @Environment(AppModel.self) private var model
  @Environment(\.dynamicTypeSize) private var typeSize
  /// 上架版自动把去向改到了电脑（下面一行橙色小字）
  @State private var redirectedSite: String?

  private var canSend: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
  /// 只下一段是交给电脑下的才有，而且电脑端要会（太旧的不会）：不会时这一项不出现
  private var sectionAllowed: Bool { target == .computer && model.can(.section) }
  private var siteIcon: String? { canSend ? Site.iconAsset(plat: nil, url: text) : nil }

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(alignment: .firstTextBaseline, spacing: 8) {
        if siteIcon != nil {
          SiteIcon(plat: nil, url: text, size: 16)
            .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
        }
        ZStack(alignment: .topLeading) {
          // 提示语自己画：系统的提示语只有一行，长一点的译文、大一点的字就被截成「…ou d’i…」。自己画的放不下就折行，
          // 输入框跟着长高；一行放得下时位置和系统画的一样
          if text.isEmpty {
            Text("粘贴视频、音乐或图片的链接")
              .font(.cpBody)
              .foregroundStyle(Palette.ink3)
              .fixedSize(horizontal: false, vertical: true)
              .allowsHitTesting(false)
              .accessibilityHidden(true)
          }
          TextField("链接", text: $text, prompt: Text(verbatim: " "), axis: .vertical)
            .font(.cpBody)
            .foregroundStyle(Palette.ink)
            .lineLimit(1...3)
            .keyboardType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .submitLabel(.go)
            .focused(focus)
            .accessibilityHint(Text("粘贴视频、音乐或图片的链接"))
        }
      }
      .padding(.horizontal, 4)
      .padding(.top, 2)

      if let section, section.wrappedValue != nil, sectionAllowed {
        SectionRow(section: Binding(get: { section.wrappedValue ?? ClipSection() }, set: { section.wrappedValue = $0 }))
      }

      toolRow

      if let site = redirectedSite {
        Label {
          Text(verbatim: named(site) { String(localized: "\($0)的视频在电脑上下") })
        } icon: {
          Image(systemName: "laptopcomputer")
        }
        .font(.cpSmall)
        .foregroundStyle(Palette.warn)
        .padding(.leading, 4)
        .accessibilityLabel(model.computer == nil ? Text("\(site) 的视频在电脑上下") : Text("\(site) 的视频在电脑上下，已经改成发到电脑"))
      }
    }
    .padding(.horizontal, style == .embedded ? 12 : 0)
    .padding(.top, style == .embedded ? 12 : 0)
    .padding(.bottom, style == .embedded ? 10 : 0)
    .background {
      if style == .embedded {
        RoundedRectangle(cornerRadius: Radius.xxl, style: .continuous)
          .fill(Palette.card)
          .shadow(color: .black.opacity(0.04), radius: 1, y: 1)
          .overlay {
            RoundedRectangle(cornerRadius: Radius.xxl, style: .continuous)
              .strokeBorder(Color.black.opacity(0.08), lineWidth: 0.5)
          }
      }
    }
    .onChange(of: text, initial: true) { _, _ in redirectIfNeeded() }
  }

  /// 第二行：粘贴、去向、格式、发送。
  /// 放得下：排成一行，去向写全（「发到 Sol 的 MacBook Pro」）；名字长时先把去向换成图标 + 名字。
  /// 还放不下：平常的字号下仍是一行，电脑的名字截短（名字是用户起的，多长都有可能；窄的玻璃输入卡上原来就是这样，卡片不因此变高）；
  /// 辅助功能的大字号下去向和格式各占一行写全，粘贴和发送在下面一行（原来是字一大去向就只剩图标、格式被截短）。
  /// 格式那颗上的字是「现在选的是什么」，哪种排法都不截
  private var toolRow: some View {
    ViewThatFits(in: .horizontal) {
      oneRow(target: .full)
      oneRow(target: .named)
      if typeSize.isAccessibilitySize {
        VStack(alignment: .leading, spacing: 8) {
          targetMenu(.stacked)
          formatMenu(wraps: true)
          HStack(spacing: 4) {
            pasteButton
            Spacer(minLength: 0)
            sendButton
          }
        }
      } else {
        oneRow(target: .clipped)
      }
    }
  }

  private func oneRow(target style: TargetChip) -> some View {
    HStack(spacing: 4) {
      pasteButton
      targetMenu(style)
      formatMenu(wraps: false)
      Spacer(minLength: 0)
      sendButton
    }
  }

  private var pasteButton: some View {
    PasteButton(payloadType: String.self) { strings in
      if let s = strings.first {
        text = s
        onPaste?()
      }
    }
    .labelStyle(.iconOnly)
    .buttonBorderShape(.circle)
    .controlSize(.small)
    .tint(Palette.ink2)
  }

  /// 去向那颗胶囊写成哪样
  private enum TargetChip {
    /// 写全：「发到 Sol 的 MacBook Pro」
    case full
    /// 图标 + 名字
    case named
    /// 单独占一行：写全，实在太长可以折行
    case stacked
    /// 图标 + 名字，名字放不下就截短（别的排法都放不下时的最后一种）
    case clipped
  }

  /// 上架版：只能在电脑上下的网站、去向又是手机 → 改到电脑，下面一行橙色小字。
  /// 没配对电脑时只出这行字（发送以后存进待发列表，配对了电脑再发过去）。准不准以核心为准：发送时核心说 unsupported_here 也照这样处理
  private func redirectIfNeeded() {
    guard model.appStoreBuild, canSend else {
      redirectedSite = nil
      return
    }
    guard Site.computerOnly(plat: nil, url: text) else {
      redirectedSite = nil
      return
    }
    if target == .phone && model.computer != nil { target = .computer }
    redirectedSite = Site.label(plat: nil, url: text)
  }

  /// 去向：「发到 Sol 的 MacBook Pro」/「在这台 iPhone 上下」
  private func targetMenu(_ style: TargetChip) -> some View {
    Menu {
      if let computer = model.computer {
        Button {
          target = .computer
        } label: {
          Label(named(computer.name) { String(localized: "发到\($0)") }, systemImage: target == .computer ? "checkmark" : computer.icon)
          if !computer.online { Text(verbatim: computer.queueHint) }
        }
      }
      Button {
        target = .phone
        redirectedSite = nil
      } label: {
        Label(named(model.phoneName) { String(localized: "在这台\($0)上下") }, systemImage: target == .phone ? "checkmark" : model.deviceIcon)
      }
    } label: {
      let icon = target == .computer ? (model.computer?.icon ?? "laptopcomputer") : model.deviceIcon
      switch style {
      case .full: Chip(icon: nil, text: targetText)
      case .named: Chip(icon: icon, text: targetName)
      case .stacked: Chip(icon: icon, text: targetText, wraps: true)
      case .clipped: Chip(icon: icon, text: targetName, clips: true)
      }
    }
    .accessibilityLabel("下载到哪里")
    // 读屏：念出现在选的是哪个
    .accessibilityValue(Text(verbatim: targetText))
  }

  private var targetText: String {
    target == .computer ? (model.computer.map { c in named(c.name) { String(localized: "发到\($0)") } } ?? "") : named(model.phoneName) { String(localized: "在这台\($0)上下") }
  }

  private var targetName: String {
    target == .computer ? (model.computerName ?? "") : model.phoneLabel
  }

  /// 上架版手机上只下直链和 M3U8，没有 ffmpeg 转格式、抽声音，只给清晰度（计划 5.4）
  private var choices: [FormatChoice] { model.appStoreBuild ? [.best, .p1080, .p720] : FormatChoice.main }

  private func formatMenu(wraps: Bool) -> some View {
    Menu {
      Picker("保存成", selection: $format) {
        ForEach(choices) { Text($0.title).tag($0) }
      }
      if !model.appStoreBuild {
        Menu("更多格式") {
          Picker("更多格式", selection: $format) {
            ForEach(FormatChoice.more) { Text($0.title).tag($0) }
          }
        }
      }
      // 只下一段（1.0）：打开以后输入框下面多一行起止时间；关掉就是整条
      if let section, sectionAllowed {
        Section {
          Toggle(
            "只下一段", systemImage: "scissors",
            isOn: Binding(get: { section.wrappedValue != nil }, set: { section.wrappedValue = $0 ? ClipSection() : nil }))
        }
      }
    } label: {
      Chip(icon: nil, text: format.label, wraps: wraps)
    }
    .accessibilityLabel(Text("保存成 \(format.label)"))
  }

  private var sendButton: some View {
    Button(action: onSend) {
      Image(systemName: "arrow.up")
        .font(.system(size: 15, weight: .semibold))
        .foregroundStyle(.white)
        .frame(width: 34, height: 34)
        .background(canSend ? Palette.ink : Color(hex: 0xD4D4D4), in: .circle)
        .animation(Motion.tint, value: canSend)
        .contentShape(.circle.inset(by: -5))
    }
    .buttonStyle(.circle)
    .disabled(!canSend)
    .accessibilityLabel(target == .computer ? (model.computer?.kind == .server ? "发到服务器" : "发到电脑") : "开始下载")
  }
}

/// 只下一段：「只下  1:30  到  3:00」，两个时间是等宽数字的小输入框（凹面）。空着的那一头就是开头或结尾
private struct SectionRow: View {
  @Binding var section: ClipSection
  /// 时间框多宽：跟着字号放大（大字号时「1:30」不被截成「1…」）
  @ScaledMetric(relativeTo: .footnote) private var fieldWidth: CGFloat = 64

  var body: some View {
    // 标签和两个时间框一行放得下就并排；放不下（长的译文、大字号）标签单独一行，时间框在下面
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 8) {
        title.fixedSize()
        fields
        Spacer(minLength: 0)
      }
      VStack(alignment: .leading, spacing: 6) {
        title
        fields
      }
    }
    .padding(.horizontal, 4)
  }

  private var title: some View {
    Text("只下这一段")
      .font(.cpMeta)
      .foregroundStyle(Palette.ink2)
  }

  private var fields: some View {
    HStack(spacing: 8) {
      field("从头", text: $section.from, label: "从")
      Text("到")
        .font(.cpMeta)
        .foregroundStyle(Palette.ink3)
        .fixedSize()
      field("结尾", text: $section.to, label: "到")
    }
  }

  private func field(_ prompt: LocalizedStringKey, text: Binding<String>, label: LocalizedStringKey) -> some View {
    TextField(label, text: text, prompt: Text(prompt).foregroundStyle(Palette.ink4))
      .font(.cpMono(13, relativeTo: .footnote))
      .foregroundStyle(Palette.ink)
      .keyboardType(.numbersAndPunctuation)
      .multilineTextAlignment(.center)
      // 想要这么宽（跟着字号放大）；这一行实在放不下两个时各自缩一点，不把输入卡撑得比屏幕还宽
      .frame(minWidth: 44, idealWidth: fieldWidth, maxWidth: fieldWidth)
      .padding(.vertical, 6)
      .background(Palette.well, in: .rect(cornerRadius: Radius.sm, style: .continuous))
  }
}

/// 胶囊菜单按钮：浅灰凹面胶囊里的图标 + 文字 + 小箭头（内容层的面，不是玻璃）
private struct Chip: View {
  var icon: String?
  var text: String
  /// 单独占一行时（一行里排不下的那种排法）：比这一行还长就折行。平常是一行、有多宽占多宽（外面的 ViewThatFits 靠它量放不放得下）
  var wraps = false
  /// 放不下时截短（只有去向里电脑的名字用）
  var clips = false

  var body: some View {
    // 折了行以后还是圆角的块：半径大到一行时就是胶囊
    let shape = RoundedRectangle(cornerRadius: 20, style: .circular)
    HStack(spacing: 4) {
      if let icon {
        Image(systemName: icon).font(.system(size: 11, weight: .medium))
      }
      Text(verbatim: text)
        .font(.cpSmall)
        .lineLimit(wraps ? 3 : 1)
        .fixedSize(horizontal: !wraps && !clips, vertical: wraps)
      Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold))
    }
    .foregroundStyle(Palette.ink2)
    .padding(.horizontal, 9)
    .padding(.vertical, 7)
    .background(Palette.well, in: shape)
    .contentShape(shape)
  }
}

// MARK: - 从下载条点开的输入卡 sheet

/// 输入卡走到哪了
private enum ComposerPhase: Equatable {
  case editing
  /// 点了发送，正在读取视频信息
  case reading
  /// 读取或加任务失败（按错误码说，和桌面端同一套说法）
  case failed(Failure)

  /// 互换动画看的种类
  var kind: Int {
    switch self {
    case .editing: 0
    case .reading: 1
    case .failed: 2
    }
  }
}

/// 贴着键盘的小 sheet（系统玻璃）。点了发送以后进入读取中：输入卡后面一层很淡的流光（BRIEF 2.6），右边停止按钮取消这次读取。
/// 读到了就交给核心开始下，sheet 收起；上架版遇到 YouTube 这类网站存进待发列表（下载页那一行写「在电脑上下」）。
struct ComposerSheet: View {
  var session: ComposerSession

  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduce
  @Environment(\.sideBarEdge) private var edge
  @State private var text: String
  @State private var target: Placement
  @State private var format: FormatChoice
  @State private var phase: ComposerPhase = .editing
  @State private var token: CancelToken?
  /// 读到封面以后流光换成封面的颜色
  @State private var cover: Color?
  @State private var height: CGFloat = 140
  /// 编辑时输入卡的高度：读取中的卡片不比它矮，换过去时 sheet 高度不变（内容和 sheet 不会一前一后动两次，审查第 29 条）
  @State private var editHeight: CGFloat = 0
  @FocusState private var focused: Bool

  /// `fallback`：没指定去向时的默认（计划 3.2：配对过且在线 → 电脑；没配对 → 手机）
  init(session: ComposerSession, fallback: Placement) {
    self.session = session
    _text = State(initialValue: session.text)
    _target = State(initialValue: session.target ?? fallback)
    _format = State(initialValue: session.format)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Group {
        if phase == .reading {
          ReadingCard(text: text, target: target, tint: cover ?? Site.tint(url: text), still: model.demoStill, onStop: stop)
            .frame(minHeight: editHeight, alignment: .top)
        } else {
          ComposerCard(
            style: .sheet, text: $text, target: $target, format: $format, focus: $focused, onSend: send,
            section: Binding(get: { model.composer?.section }, set: { model.composer?.section = $0 })
          )
          .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { editHeight = $0 }
          // 字和去向写回会话：转成有竖栏的姿态时换成玻璃卡片（ComposerDock），接着用
          .onChange(of: text) { _, new in model.composer?.text = new }
          .onChange(of: target) { _, new in model.composer?.target = new }
        }
      }
      .id(phase == .reading)
      .transition(.statusSwap(reduce: reduce))
      if case let .failed(f) = phase {
        StatusRow(tone: .err, icon: "exclamationmark.circle.fill", title: f.message, hint: nil) {
          Button("重试", action: send)
            .buttonStyle(.secondary)
        }
        .transition(.statusSwap(reduce: reduce))
      }
    }
    .animation(Motion.swap, value: phase.kind)
    .padding(.horizontal, 12)
    .padding(.top, 22)
    .padding(.bottom, 14)
    .fixedSize(horizontal: false, vertical: true)
    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
    .frame(maxHeight: .infinity, alignment: .top)
    // 滚动边缘：柔和的渐隐模糊（BRIEF 2.7）。输入卡不滚动，加在 sheet 的根上
    .scrollEdgeEffectStyle(.soft, for: .all)
    .presentationDetents([.height(height)])
    .presentationDragIndicator(.visible)
    .onAppear {
      if session.reading {
        // 下载页空状态里点的发送：sheet 一出来就在读取
        if model.isDemo { phase = .reading } else { send() }
      } else if !model.demo || model.demoFocusComposer {
        focused = true
      }
    }
    // 往下拖掉 sheet：正在读的一起停
    .onDisappear { token?.cancel() }
    // 这张 sheet 开着时出的提醒（别的任务下完存到了哪……）弹在它上面：根视图被它盖着，弹不出来。
    // 有竖栏时输入卡不是 sheet（RootTabs 的 `composerInDock`），那时候归根视图
    .noticeAlert(top: model.composer != nil && (edge == nil || model.demoComposerSheet))
  }

  private func send() {
    let url = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !url.isEmpty else { return }
    focused = false
    cover = nil
    let token = CancelToken()
    self.token = token
    phase = .reading
    // 这张卡是哪一次打开的：发完以后只关它自己。发到电脑的那一步停不下来（`token` 只管得了读取信息），
    // 人可以先把这张拖下去、又开了一张新的；那时候这一次才回来，不能把新开的那张连同刚打的字一起关掉
    let mine = session.id
    Task {
      do {
        _ = try await model.submit(url: url, target: target, format: format, section: model.composer?.section, token: token) { probe in
          guard let thumb = probe.thumbnail else { return }
          Task {
            if let c = await ImageStore.shared.averageColor(thumb) {
              // 颜色过渡由 FlowLight 自己的 .animation(value: tint) 管（审查第 35 条：不再写两处）
              cover = c
            }
          }
        }
        if model.composer?.id == mine { model.composer = nil }
      } catch MobileError.Failed(let f) where f.code == "cancelled" {
        // 停止：回到能改链接的输入卡
        phase = .editing
        focused = true
      } catch MobileError.Failed(let f) {
        phase = .failed(Failure(f))
      } catch {
        phase = .failed(Failure(code: .unknown, message: error.userMessage))
      }
    }
  }

  private func stop() {
    token?.cancel()
  }
}

/// 读取中（BRIEF 2.8 第 7 条）：第一行网站图标 + 链接（一行，截掉中间）；第二行左边扫光的「正在读取视频信息…」
/// 和已经用了几秒，右边去向；底下一条不确定进度；最右边一个停止按钮（取消这次读取，和发送按钮同一个位置）。
/// 后面一层流光（2.6）：先是网站的颜色，读到封面后换成封面的颜色，读完就收起；减少动态效果时是一层静止的淡色
struct ReadingCard: View {
  var text: String
  var target: Placement
  var tint: Color
  /// 设计稿截图：秒数停在 1.8s、流光是静止帧
  var still: Bool
  var onStop: () -> Void
  @Environment(AppModel.self) private var model
  @State private var started = Date.now

  /// 显示用的链接：去掉协议和 www
  private var shownURL: String {
    Site.host(text) + (URL(string: text)?.path ?? "") + (URL(string: text)?.query.map { "?" + $0 } ?? "")
  }

  var body: some View {
    HStack(alignment: .center, spacing: 12) {
      VStack(alignment: .leading, spacing: 10) {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
          SiteIcon(plat: nil, url: text, size: 16)
            .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
          Text(verbatim: shownURL)
            .font(.cpBody)
            .foregroundStyle(Palette.ink)
            .lineLimit(1)
            .truncationMode(.middle)
        }
        // 「正在读取视频信息… 1.8s」和右边的去向：一行放得下就并排；放不下（辅助功能的大字号、长的译文）去向换到下一行。
        // 原来挤在一行里：字一大，状态那句折成几行，秒数被挤成一个字一行
        ViewThatFits(in: .horizontal) {
          HStack(alignment: .firstTextBaseline, spacing: 6) {
            ShimmerText(text: "正在读取视频信息…", font: .cpMeta, still: still)
              .fixedSize()
            elapsed.fixedSize()
            Spacer(minLength: 8)
            targetNote.lineLimit(1).fixedSize()
          }
          VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
              ShimmerText(text: "正在读取视频信息…", font: .cpMeta, still: still)
              elapsed.fixedSize()
            }
            targetNote.lineLimit(3)
          }
        }
        ProgressBar(value: 0, indeterminate: true, label: String(localized: "正在读取"))
      }
      stopButton
    }
    .padding(.horizontal, 4)
    .padding(.vertical, 6)
    .background { FlowLight(tint: tint, still: still).padding(-28) }
  }

  /// 发到哪：「发到 Sol 的 MacBook Pro」/「在这台 iPhone 上下」
  private var targetNote: some View {
    Text(verbatim: target == .computer ? named(model.computerName ?? "") { String(localized: "发到\($0)") } : named(model.phoneName) { String(localized: "在这台\($0)上下") })
      .font(.cpSmall)
      .foregroundStyle(Palette.ink3)
      .truncationMode(.middle)
  }

  /// 已经用了几秒：「1.8s」，等宽数字，每 0.1 秒走一次；演示时停在 1.8s，截图稳定
  @ViewBuilder
  private var elapsed: some View {
    if still {
      seconds(1.8)
    } else {
      TimelineView(.periodic(from: started, by: 0.1)) { ctx in
        seconds(ctx.date.timeIntervalSince(started))
      }
    }
  }

  private func seconds(_ t: TimeInterval) -> some View {
    Text(verbatim: String(format: "%.1fs", t))
      .font(.cpMono(12, relativeTo: .caption))
      .foregroundStyle(Palette.ink4)
      .accessibilityLabel(Text("已经用了 \(Int(t)) 秒"))
  }

  /// 停止：近黑圆 + 白色实心方块，和发送按钮同样大小、同一个位置
  private var stopButton: some View {
    Button(action: onStop) {
      Image(systemName: "stop.fill")
        .font(.system(size: 12, weight: .semibold))
        .foregroundStyle(.white)
        .frame(width: 34, height: 34)
        .background(Palette.ink, in: .circle)
        .contentShape(.circle.inset(by: -5))
    }
    .buttonStyle(.circle)
    .accessibilityLabel("停止读取")
  }
}

/// 流光（BRIEF 2.6）：两团很淡的颜色，从中间向外淡出（渐变本身就是柔边，不另加模糊），读取的那几秒里各绕一个小圈慢慢游动
/// （3.7s、2.9s，故意不同步，不像在呼吸）。每团光是一个固定的径向渐变圆，偏离中心放着，外面整体旋转：
/// 动的只是旋转，交给系统按帧插值，不每帧重画渐变（审查第 28 条）。
/// 只在读取中出现，常驻页面上不放；减少动态效果时停成一层静止的淡色（MOTION 1.5、课程 04/03：循环动画停在代表帧）
struct FlowLight: View {
  var tint: Color
  var still = false
  @Environment(\.accessibilityReduceMotion) private var reduce
  @State private var shown = false
  @State private var turning = false

  var body: some View {
    GeometryReader { geo in
      let w = geo.size.width, h = geo.size.height
      ZStack {
        blob(opacity: 0.22, radius: w * 0.32, period: 3.7)
          .position(x: w * 0.28, y: h * 0.55)
        blob(opacity: 0.14, radius: w * 0.26, period: 2.9, reverse: true)
          .position(x: w * 0.76, y: h * 0.36)
      }
    }
    .opacity(shown || still ? 1 : 0)
    .onAppear {
      // 出现：300ms ease-out-quint 淡入（MOTION 1.2）
      withAnimation(Motion.reveal) { shown = true }
      turning = true
    }
    .animation(Motion.ambientTint, value: tint)
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }

  /// 一团光：离中心一小段放着，绕中心转一圈（看起来是光在游动）
  private func blob(opacity: Double, radius: CGFloat, period: Double, reverse: Bool = false) -> some View {
    let moving = !(still || reduce)
    return RadialGradient(colors: [tint.opacity(opacity), tint.opacity(0)], center: .center, startRadius: 0, endRadius: radius)
      .frame(width: radius * 2, height: radius * 2)
      .offset(x: radius * 0.18)
      .rotationEffect(.degrees(moving && turning ? (reverse ? -360 : 360) : 0))
      .animation(moving ? .linear(duration: period).repeatForever(autoreverses: false) : nil, value: turning)
  }
}
