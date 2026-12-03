// 逐句字幕上的笔画：手指或 Apple Pencil 在列表上画，松手以后认成「划掉这一句」或者「圈住这几句」（Edit/Ink.swift）。
// 和列表上下滚动怎么分：起笔先走 10 点再看方向。横着起笔的是笔画，这一笔画完之前列表不滚；竖着起笔的是滚动，笔画不管。
// 手指和笔是同一条规矩（只看位置，不看是谁画的）：圈也要横着起笔。
// 做法：一个自己的手势识别器，列表的滚动手势、系统「在内容上往右滑返回」的手势都等它判完（判成不是笔画就马上放行）。
// Apple Pencil Pro 多的三样（都只是额外的，不依赖）：捏一下出工具盘、双击换工具（`PencilProHost`）、悬停预览那一帧（时间轴上，Edit/EditView.swift）。
// 模拟器上接不了笔：这三样和真笔画的笔画都没验证，见 work/1.0/p4/a/RESULT.md。
import Observation
import SwiftUI
import UIKit

/// 正在画的这一笔，和每一句现在在哪
@Observable
final class InkSession {
  /// 这一笔走过的点（列表自己的坐标）
  var points: [CGPoint] = []
  /// 松手以后笔画淡出去
  var fading = false
  /// 每一句在哪（列表画好以后记进来）
  @ObservationIgnored var rows: [InkRow] = []
  /// 上一笔什么时候画完的：刚画完的那一下不当成点了一句
  @ObservationIgnored var endedAt = Date.distantPast

  /// 刚画完一笔（松手那一下系统可能还会补一个点按）
  var justEnded: Bool { Date.now.timeIntervalSince(endedAt) < 0.35 }
}

/// 认方向的手势识别器：横着起笔才开始，竖着起笔马上放弃（让给滚动）
final class InkRecognizer: UIGestureRecognizer {
  private var origin: CGPoint = .zero

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
    // 只认一根手指（或一支笔）
    guard touches.count == 1, (event.allTouches?.count ?? 1) == 1, let t = touches.first else {
      state = .failed
      return
    }
    // 贴着这一页左边缘起手的是「滑回上一页」（从右往左写的语言里是右边缘），不是笔画
    if let page = view?.window {
      let x = t.location(in: page).x
      let rtl = page.effectiveUserInterfaceLayoutDirection == .rightToLeft
      let edge = rtl ? page.bounds.width - page.safeAreaInsets.right - x : x - page.safeAreaInsets.left
      if edge < 28 {
        state = .failed
        return
      }
    }
    origin = t.location(in: view)
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
    guard let t = touches.first else { return }
    if state == .possible {
      let p = t.location(in: view)
      let (dx, dy) = (p.x - origin.x, p.y - origin.y)
      guard hypot(dx, dy) >= Ink.decideAfter else { return }
      state = Ink.startsSideways(dx: dx, dy: dy) ? .began : .failed
    } else {
      state = .changed
    }
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
    state = state == .possible ? .failed : .ended
  }

  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
    state = state == .possible ? .failed : .cancelled
  }

  /// 别的拖动手势等这一个判完：判成笔画它们就不动，判成不是（竖着起笔、贴着边缘起手）就马上放行。
  /// 一个是列表的上下滚动；一个是导航的滑回上一页（iOS 26 起不只是屏幕边缘，在内容上往右滑也返回：
  /// 实测不拦的话，在一句字幕上从左往右划一道，页面就退回去了。它是系统私有的一种拖动手势，只能按「是拖动手势」认）
  /// 不让别的手势把它挤掉，方向由它自己判（竖着起笔、贴着边缘起手时自己放弃）。
  /// 实测不这样的话：手指一动，SwiftUI 自己的手势识别器（管按钮按下这些的）先开始、把它挤掉，
  /// 等着它的滚动和滑回手势跟着放行，在一句字幕上往右划一道就成了退回上一页
  override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }

  override func shouldBeRequiredToFail(by other: UIGestureRecognizer) -> Bool {
    other is UIPanGestureRecognizer
  }
}

/// 挂在逐句列表上的笔画手势
struct InkGesture: UIGestureRecognizerRepresentable {
  var session: InkSession
  /// 松手：这一笔走过的点
  var onStroke: ([CGPoint]) -> Void

  func makeUIGestureRecognizer(context: Context) -> InkRecognizer { InkRecognizer() }

  func handleUIGestureRecognizerAction(_ recognizer: InkRecognizer, context: Context) {
    let p = context.converter.localLocation
    switch recognizer.state {
    case .began:
      session.fading = false
      session.points = [p]
    case .changed:
      session.points.append(p)
    case .ended:
      session.points.append(p)
      session.endedAt = .now
      onStroke(session.points)
    case .cancelled, .failed:
      session.points = []
    default:
      break
    }
  }
}

/// 画出正在画的这一笔（盖在列表上，不挡点按）。松手以后淡出去，换成列表自己的划线和勾选
struct InkLayer: View {
  var session: InkSession
  /// 每一句在哪（这一层自己的坐标，和列表是同一个）
  var rows: [InkRow]

  var body: some View {
    Canvas { ctx, _ in
      guard session.points.count > 1 else { return }
      var path = Path()
      path.addLines(session.points)
      ctx.stroke(path, with: .color(Palette.ink), style: StrokeStyle(lineWidth: 2.4, lineCap: .round, lineJoin: .round))
    }
    .opacity(session.fading ? 0 : 1)
    .allowsHitTesting(false)
    .accessibilityHidden(true)
    .onChange(of: rows, initial: true) { _, new in session.rows = new }
  }
}

// MARK: - Apple Pencil Pro

/// 接 Apple Pencil Pro 的捏一下和双击（`UIPencilInteraction`）。铺在剪辑页底下，不画东西、不接触摸。
/// 照「设置 › Apple Pencil」里用户选的来：选了「忽略」的那一样不响应
struct PencilProHost: UIViewRepresentable {
  /// 捏了一下：笔尖在哪（这块视图自己的坐标；笔不在屏幕上方时是 nil）
  var onSqueeze: (CGPoint?) -> Void
  /// 双击了笔身
  var onDoubleTap: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(onSqueeze: onSqueeze, onDoubleTap: onDoubleTap) }

  func makeUIView(context: Context) -> UIView {
    let v = UIView()
    v.backgroundColor = .clear
    v.isUserInteractionEnabled = false
    let interaction = UIPencilInteraction(delegate: context.coordinator)
    v.addInteraction(interaction)
    context.coordinator.view = v
    return v
  }

  func updateUIView(_ v: UIView, context: Context) {
    context.coordinator.onSqueeze = onSqueeze
    context.coordinator.onDoubleTap = onDoubleTap
  }

  final class Coordinator: NSObject, UIPencilInteractionDelegate {
    var onSqueeze: (CGPoint?) -> Void
    var onDoubleTap: () -> Void
    weak var view: UIView?

    init(onSqueeze: @escaping (CGPoint?) -> Void, onDoubleTap: @escaping () -> Void) {
      self.onSqueeze = onSqueeze
      self.onDoubleTap = onDoubleTap
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveSqueeze squeeze: UIPencilInteraction.Squeeze) {
      guard squeeze.phase == .ended, UIPencilInteraction.preferredSqueezeAction != .ignore else { return }
      onSqueeze(squeeze.hoverPose?.location)
    }

    func pencilInteraction(_ interaction: UIPencilInteraction, didReceiveTap tap: UIPencilInteraction.Tap) {
      guard UIPencilInteraction.preferredTapAction != .ignore else { return }
      onDoubleTap()
    }
  }
}
