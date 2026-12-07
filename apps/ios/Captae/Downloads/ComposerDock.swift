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
          .transition(.dockCard(reduce: reduce))
      }
    }
    .allowsHitTesting(on)
    // 进场：从下边上来，弹簧 0.3s、不回弹（点按钮打开的东西没有人推它，不该晃：MOTION 1.3；原来用的 .snappy 自带 15% 回弹）。
    // 退场 150ms（比进场短，写在转场自己身上）。减少动态效果时只淡入淡出，时长照旧（MOTION 1.5），不是一下子蹦出来
    .animation(Motion.swap, value: on)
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
        ReadingCard(text: session.text, target: session.target ?? fallback, tint: cover ?? Site.tint(url: session.text), still: model.demoStill, onStop: stop)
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
        }
      }
    }
    .animation(reduce ? nil : Motion.swap, value: session.reading)
    .padding(.horizontal, 14)
    .padding(.top, 8)
    .padding(.bottom, 12)
    .glassEffect(.regular, in: .rect(cornerRadius: 26))
    .gesture(
      // 位移按屏幕的坐标量，不按卡片自己的：卡片跟着手走，按它自己的坐标量的话，它一动、量出来的位移就跟着变，
      // 卡片会一帧在上一帧在下地抖（1.0 第 5 阶段 E1 逐帧看到：往下拖 110 点，相邻两帧来回差十几点）
      DragGesture(minimumDistance: 8, coordinateSpace: .global)
        // 往下拖：1:1 跟手。往上拖过了头有阻力（橡皮筋），不是撞墙一样硬停（gesture-ui：到头了也要跟一点）
        .onChanged { g in
          let dy = g.translation.height
          drag = dy >= 0 ? dy : -BackSwipe.rubberBand(-dy, span: 120)
        }
        .onEnded { g in
          // 拖过 60 点，或者照松手的速度还会滑过 160 点（轻轻一甩也算）：关掉
          if g.translation.height > 60 || g.predictedEndTranslation.height > 160 {
            // 关掉：卡片从手松开的地方接着往下走完（位移留着不清，清了会先往回弹一下再下去）
            close()
          } else {
            // 没拖够：弹回原位（不回弹；减少动态效果时直接回去）
            withAnimation(reduce ? nil : Motion.swap) { drag = 0 }
          }
        }
    )
    .onAppear {
      // 上一次是拖下去关掉的：这一次从原位出来
      drag = 0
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
    // 这张卡是哪一次打开的。这块视图一直在，卡片关了再开用的是同一份：上一次发送回来得晚（发到电脑的那一步停不下来）时，
    // 只许它动自己那一次的卡。已经换成新开的一张了，就不关它、不改它的状态，也不把上一条的封面颜色染上去
    let mine = model.composer?.id
    let current = { mine != nil && model.composer?.id == mine }
    Task {
      do {
        _ = try await model.submit(url: url, target: target, format: format, section: section, token: token) { probe in
          guard let thumb = probe.thumbnail else { return }
          Task {
            if let c = await ImageStore.shared.averageColor(thumb), current() { cover = c }
          }
        }
        if current() { model.composer = nil }
      } catch MobileError.Failed(let f) where f.code == "cancelled" {
        guard current() else { return }
        model.composer?.reading = false
        focused = true
      } catch MobileError.Failed(let f) {
        guard current() else { return }
        model.composer?.reading = false
        model.composer?.failure = Failure(f)
      } catch {
        guard current() else { return }
        model.composer?.reading = false
        model.composer?.failure = Failure(code: .unknown, message: error.userMessage)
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
        // 卡片从 .98 起（不从 0 起），拖走时只淡出；减少动态效果时不缩放
        .transition(reduce ? .opacity : .asymmetric(insertion: .opacity.combined(with: .scale(scale: 0.98)), removal: .opacity))
      }
    }
    .allowsHitTesting(false)
    // 和桌面端把文件拖进窗口是同一件事、同一组数（MOTION n）：进 150ms ease-out-quint，拖走、松手 120ms（偶尔才有的反馈要快，退场比进场短）。
    // 是跟着状态走的过渡，淡出途中又拖回来从当时的透明度接着回来。减少动态效果时照样淡入淡出（原来是直接出现、直接没了）
    .animation(model.dropTargeted ? Motion.dropIn : Motion.dropOut, value: model.dropTargeted)
  }
}
