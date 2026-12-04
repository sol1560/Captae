// 有竖栏时的输入卡：内容区底部的一张玻璃卡片（PLAN 3B，实测 S4b 3.3 写法一）。
// 为什么不用 sheet：系统的 sheet 在 iPhone Duo 的外屏上永远是一张差不多整屏宽的卡片，会盖住右侧那一列的标签栏，
// detents、位置、尺寸这些修饰符都改不了。所以有竖栏时输入卡放在内容区里，只占内容区，竖栏原样留着、不变暗。
// 展开横放时卡片在竖栏那一侧的半边（折痕靠竖栏的一边），不骑在折痕上；半折时不用再挪。
// 开合前后是同一张卡片：打到一半的链接、光标、键盘都在（文字和去向记在会话里）。
// 键盘出来时系统把它推到键盘上方。往下拖、点卡片外面都能关。玻璃是系统的 `.glassEffect`，卡片里面的控件是普通文字和按钮。
// 没有竖栏时（普通 iPhone、iPad、iPhone Duo 展开竖放）输入卡照旧是系统 sheet（Composer.swift 的 ComposerSheet）。
import CaptaeKit
import SwiftUI

struct ComposerDock: View {
  /// 现在是不是用这张卡片（有竖栏）
  var active: Bool

  @Environment(AppModel.self) private var model
  @Environment(\.sideBarEdge) private var edge
  @Environment(\.accessibilityReduceMotion) private var reduce
  @State private var fold = FoldMetrics()
  @State private var token: CancelToken?
  @State private var cover: Color?
  @State private var drag: CGFloat = 0
  @FocusState private var focused: Bool

  private var on: Bool { active && model.composer != nil }

  var body: some View {
    ZStack(alignment: .bottomLeading) {
      // 量内容区多宽、折痕压在哪（待在安全区里，不含竖栏那一列）
      Color.clear.readFold { fold = $0 }
      if on {
        // 点卡片外面：关掉
        Color.black.opacity(0.001)
          .ignoresSafeArea()
          .onTapGesture(perform: close)
          .accessibilityHidden(true)
        card
          .frame(width: frame.width)
          .padding(.leading, frame.x)
          .padding(.bottom, 6)
          .offset(y: drag)
          .transition(reduce ? .opacity : .move(edge: .bottom).combined(with: .opacity))
      }
    }
    .allowsHitTesting(on)
    .animation(reduce ? nil : .snappy(duration: 0.3), value: on)
    .animation(reduce ? nil : Motion.swap, value: frame.x)
  }

  /// 卡片放在哪。有竖着的折痕：竖栏那一侧的半边（半折和放平同一个位置）；没有：贴着竖栏那一侧，最宽 460
  private var frame: (x: CGFloat, width: CGFloat) {
    let w = fold.size.width
    let margin: CGFloat = 8
    if let crease = fold.vertical {
      return edge == .leading ? (margin, crease.minX - margin * 2) : (crease.maxX + margin, w - crease.maxX - margin * 2)
    }
    let width = min(w - margin * 2, 460)
    return (edge == .leading ? margin : w - margin - width, max(width, 0))
  }

  private var session: ComposerSession { model.composer ?? ComposerSession() }
  private var fallback: Placement { model.computer?.online == true ? .computer : .phone }

  private var card: some View {
    VStack(alignment: .leading, spacing: 10) {
      // 抓手：往下拖关掉
      Capsule()
        .fill(Palette.ink.opacity(0.18))
        .frame(width: 36, height: 5)
        .frame(maxWidth: .infinity)
        .padding(.top, 2)
        .accessibilityHidden(true)
      if session.reading {
        ReadingCard(text: session.text, target: session.target ?? fallback, tint: cover ?? Site.tint(url: session.text), still: model.isDemo, onStop: stop)
          .transition(.statusSwap(reduce: reduce))
      } else {
        ComposerCard(
          style: .sheet,
          text: Binding(get: { session.text }, set: { model.composer?.text = $0 }),
          target: Binding(get: { session.target ?? fallback }, set: { model.composer?.target = $0 }),
          format: Binding(get: { session.format }, set: { model.composer?.format = $0 }),
          focus: $focused, onSend: send,
          // 从竖栏那颗「粘贴并下载」点开的：粘进来就直接开始
          onPaste: { if session.sendOnPaste { send() } },
          section: Binding(get: { model.composer?.section }, set: { model.composer?.section = $0 })
        )
        .transition(.statusSwap(reduce: reduce))
      }
      if let f = session.failure {
        StatusRow(tone: .err, icon: "exclamationmark.circle.fill", title: f.message, hint: nil) {
          Button("重试", action: send)
            .buttonStyle(.secondary)
            .fixedSize()
        }
      }
    }
    .animation(reduce ? nil : Motion.swap, value: session.reading)
    .padding(.horizontal, 14)
    .padding(.top, 8)
    .padding(.bottom, 12)
    .glassEffect(.regular, in: .rect(cornerRadius: 26))
    .gesture(
      DragGesture(minimumDistance: 8)
        .onChanged { drag = max(0, $0.translation.height) }
        .onEnded { g in
          if g.translation.height > 60 || g.predictedEndTranslation.height > 160 {
            close()
          }
          withAnimation(reduce ? nil : Motion.swap) { drag = 0 }
        }
    )
    .onAppear {
      if session.reading {
        if !model.isDemo { send() }
      } else if !model.demo || model.demoFocusComposer {
        focused = true
      }
    }
    .onDisappear { token?.cancel() }
    .accessibilityAddTraits(.isModal)
  }

  private func close() {
    focused = false
    token?.cancel()
    model.composer = nil
  }

  private func send() {
    let url = session.text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !url.isEmpty else { return }
    focused = false
    cover = nil
    let token = CancelToken()
    self.token = token
    model.composer?.failure = nil
    model.composer?.reading = true
    let target = session.target ?? fallback
    let format = session.format
    let section = session.section
    Task {
      do {
        _ = try await model.submit(url: url, target: target, format: format, section: section, token: token) { probe in
          guard let thumb = probe.thumbnail else { return }
          Task {
            if let c = await ImageStore.shared.averageColor(thumb) { cover = c }
          }
        }
        model.composer = nil
      } catch MobileError.Failed(let f) where f.code == "cancelled" {
        model.composer?.reading = false
        focused = true
      } catch MobileError.Failed(let f) {
        model.composer?.reading = false
        model.composer?.failure = Failure(f)
      } catch {
        model.composer?.reading = false
        model.composer?.failure = Failure(code: .unknown, message: error.localizedDescription)
      }
    }
  }

  private func stop() {
    token?.cancel()
    if model.isDemo { model.composer?.reading = false }
  }
}

// MARK: - 拖一个链接进来

/// 从别的 App 把链接拖到 Captae 上、手指还没松开时的提示（iPhone Duo 分屏时从 Safari 拖过来）：
/// 内容区描一圈强调色的边（强调色只用在焦点上），中间一张玻璃小卡片写「松手开始下载」。松手以后就是输入卡的读取中
struct DropHint: View {
  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduce

  var body: some View {
    ZStack {
      if model.dropTargeted {
        RoundedRectangle(cornerRadius: 22, style: .continuous)
          .strokeBorder(Palette.accent, lineWidth: 2)
          .background(Palette.accent.opacity(0.06), in: .rect(cornerRadius: 22, style: .continuous))
          .padding(6)
          // 整个窗口一圈（连竖栏那一列和底边一起）：拖到窗口的哪里松手都算
          .ignoresSafeArea()
        VStack(spacing: 4) {
          Image(systemName: "arrow.down.to.line")
            .font(.system(size: 20, weight: .semibold))
            .foregroundStyle(Palette.ink)
            .padding(.bottom, 4)
          Text("松手开始下载")
            .font(.cpTitle)
            .foregroundStyle(Palette.ink)
          Text(verbatim: model.computer?.online == true ? named(model.computerName ?? "") { String(localized: "发到\($0)") } : named(model.phoneName) { String(localized: "在这台\($0)上下") })
            .font(.cpMeta)
            .foregroundStyle(Palette.ink2)
        }
        .padding(.horizontal, 26)
        .padding(.vertical, 18)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .transition(reduce ? .opacity : .opacity.combined(with: .scale(scale: 0.96)))
      }
    }
    .allowsHitTesting(false)
    .animation(reduce ? nil : Motion.swap, value: model.dropTargeted)
  }
}
