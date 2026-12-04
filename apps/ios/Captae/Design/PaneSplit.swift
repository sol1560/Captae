// 「左列表、右详情」的容器（PLAN 3B：Captae 自己的一个容器），下载、素材库、搜索三页共用。
// 同一棵视图只换排布，不写两套：两格一直都在，开合、半折、转向、改窗口大小都不重建，
// 所以播放器、滚到哪、打到一半的字都留得住（开合 10 次的计数见 work/1.0/design/mobile/NOTES.md）。
//
// 怎么排（只看 size class、自己的宽度和系统给的折痕区域，不看机型）：
//   够宽（regular 而且放得下两格）：左右并排。有竖着的折痕时分界对齐折痕：左格到折痕左沿为止，
//     右格放平时从折痕左沿起，半折时从折痕右沿起（让开折痕，窄 40）。左格一动不动。
//     没有折痕（iPad、横放的大 iPhone）：左格占四成，夹在 360 到 460 之间。
//   不够宽（compact，或者 iPhone Duo 展开竖放）：只显示一格。没选东西时是列表，选了以后详情盖在上面。
//
// 只显示一格时（窄）：详情从右边盖上来，点返回键或者从左边缘往右滑收回去（1.0 第 1 阶段 D 块）。
//   手指按着时 1:1 跟手；松手时看位置和速度，用带着手的速度的弹簧走完（不回弹），途中能再按住。下面的列表跟着露出来。
//   数值在 Design/Motion.swift 的 page；做法照 animations.dev 的 Spring animations（可打断）、gesture-ui 技能（跟手和松手两段）、
//   Apple「Designing Fluid Interfaces」（速度交接、惯性投影、橡皮筋）。减少动态效果时没有位移，只淡入淡出。
//
// 为什么不用系统的 ArrangementView：实测它在外屏横放（横竖都是 compact）时只肯显示第一格，半折平放时强制上下各放一格，
// 做不了「窄的时候只显示列表或详情」。它用在剪辑页（Edit/EditView.swift），那里上下、左右各一块正合适。
import SwiftUI

enum PaneMode: Hashable {
  /// 只显示一格
  case single
  /// 左右并排
  case sideBySide
}

extension EnvironmentValues {
  /// 这一格所在的容器现在怎么排（格里的内容用它决定：点一条是选中还是弹 sheet、头图要不要贴到顶）
  @Entry var paneMode: PaneMode = .single
}

/// 两格各放在哪。算出来的数和系统的 split 在同一位置：展开横放 0–455.5 / 455.5–867，半折 0–455.5 / 495.5–867
struct PanePlan: Equatable {
  var mode: PaneMode = .single
  /// 左格的宽；nil = 占满
  var primaryWidth: CGFloat?
  /// 右格从哪开始、多宽
  var secondaryX: CGFloat = 0
  var secondaryWidth: CGFloat?

  /// 放得下两格的最小宽度：每格至少 340
  static let minWidth: CGFloat = 700

  init(fold: FoldMetrics, regular: Bool, folded: Bool) {
    let w = fold.size.width
    guard regular, w >= Self.minWidth, fold.horizontal == nil else { return }
    mode = .sideBySide
    if let crease = fold.vertical {
      primaryWidth = crease.minX
      secondaryX = folded ? crease.maxX : crease.minX
    } else {
      let left = min(max((w * 0.4).rounded(), 360), 460)
      primaryWidth = left
      secondaryX = left
    }
    secondaryWidth = w - secondaryX
  }
}

struct PaneSplit<Primary: View, Secondary: View>: View {
  /// 告诉外面现在怎么排（外面的工具栏要用：只显示一格、又选了东西时给一个返回键）
  @Binding var mode: PaneMode
  /// 只显示一格时，是不是第二格在前面（选了东西）
  var showsSecondary: Bool
  /// 只显示一格、第二格在前面时，从边缘滑回去要做的事（和点返回键是同一件：清掉选中）。不给就没有这个手势
  var onBack: (() -> Void)?
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  @Environment(\.horizontalSizeClass) private var hSize
  @Environment(\.accessibilityReduceMotion) private var reduce
  @Environment(\.layoutDirection) private var direction
  @Environment(AppModel.self) private var model
  @State private var fold = FoldMetrics()
  @State private var swipe = BackSwipe()
  /// 这一格在窗口里的位置、右边（出去的那一侧）还有多宽的安全区：手势认边缘、算要滑多远用
  @State private var place = PanePlace()

  init(mode: Binding<PaneMode>, showsSecondary: Bool, onBack: (() -> Void)? = nil, @ViewBuilder primary: () -> Primary, @ViewBuilder secondary: () -> Secondary) {
    _mode = mode
    self.showsSecondary = showsSecondary
    self.onBack = onBack
    self.primary = primary()
    self.secondary = secondary()
  }

  var body: some View {
    let plan = PanePlan(fold: fold, regular: hSize == .regular, folded: model.posture == .halfOpen)
    let single = plan.mode == .single
    // 第二格滑出去要走多远：这一格的宽，加上出去那一侧的安全区（iPhone Duo 合上时右边那一列竖栏，滑到它下面去）
    let travel = fold.size.width + (direction == .rightToLeft ? place.leading : place.trailing)
    // 从右往左写的语言里整个反过来：从右边缘往左滑，往左出去
    let flip: CGFloat = direction == .rightToLeft ? -1 : 1
    // 量的是一块不画东西的底（它只照系统给的地方那么大），两格盖在它上面。
    // 不能量装着两格的那一层：两格的宽是照量到的宽定死的，那一层就不会比它们窄；开合途中系统给过一次偏大的宽，
    // 量到以后两格被定成那么宽、那一层跟着撑大、再量还是那么宽，就锁在那了（开合一次以后左格被切掉一截、右格压到侧边那一列下面）
    Color.clear
    .readFold { fold = $0 }
    .onGeometryChange(for: PanePlace.self) { geo in
      PanePlace(frame: geo.frame(in: .global), leading: geo.safeAreaInsets.leading, trailing: geo.safeAreaInsets.trailing)
    } action: { place = $0 }
    .overlay(alignment: .topLeading) {
    ZStack(alignment: .topLeading) {
      // 两格各包成一个整体再加位移、底色这些：格里的根要是个条件分支（没选素材 / 选了素材），
      // 不包的话这些修饰会分到每个分支上，换分支时新旧两份各带着一个底在交叉淡化（实测进场时整格是半透明的）
      ZStack { primary }
        .environment(\.paneMode, plan.mode)
        .frame(width: plan.primaryWidth)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(UnderPane(on: single, shown: showsSecondary, travel: travel, reduce: reduce, flip: flip, swipe: swipe))
        .allowsHitTesting(!(single && showsSecondary))
        .accessibilityHidden(single && showsSecondary)
      ZStack { secondary }
        .environment(\.paneMode, plan.mode)
        .frame(width: plan.secondaryWidth)
        .padding(.leading, plan.secondaryX)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(OverPane(on: single, shown: showsSecondary, travel: travel, reduce: reduce, flip: flip, swipe: swipe))
        .allowsHitTesting(!(single && !showsSecondary))
        .accessibilityHidden(single && !showsSecondary)
        // 读屏：两指左右划（系统的「返回」手势）也是回列表
        .accessibilityAction(.escape) { if single, showsSecondary { onBack?() } }
        .gesture(
          EdgeBackPan(
            isOn: single && showsSecondary && onBack != nil && travel > 0,
            zone: place.frame, flip: flip, swipe: swipe,
            began: grab,
            moved: { track($0, travel: travel) },
            ended: { release(velocity: $0, travel: travel) }))
    }
    }
    .onChange(of: plan.mode, initial: true) { _, new in
      mode = new
      // 换成并排了（展开、转向）：拖到一半的不算了
      if new != .single { swipe.reset() }
    }
    // 半折时右格让开折痕：等铰链停住以后一次换过去，带过渡（MOTION 的状态互换配方）；减少动态效果时直接到位
    .animation(reduce ? nil : Motion.swap, value: plan)
    // 窄的时候详情盖上来、收回去：从出去的那一侧进来，原路回去（进出同一条路，手势往哪滑它就是从哪来的）。
    // 减少动态效果时不位移，只淡入淡出 150ms（MOTION 1.5）。并排时照旧：右格里从「选一条素材」换成内容是交叉淡化，
    // 只有透明度，减少动态效果时也留着（原来是直接换）
    .animation(single ? (reduce ? Motion.exit : Motion.page) : Motion.swap, value: showsSecondary)
  }

  // MARK: 从边缘滑回去（跟手 → 松手）

  /// 按住了。也可能是它自己还在动的时候（松手以后往回弹、往外飞到一半）又被按住：从屏幕上现在的位置接着走，不跳
  private func grab() {
    swipe.token += 1
    still {
      swipe.fadingOut = false
      swipe.base = swipe.presented
      swipe.dragX = swipe.presented
    }
  }

  /// 手指按着：位移就是手指挪了多少，1:1，不加曲线、不加弹簧。往回推过了头（比贴着更往里）有阻力，越推越推不动
  private func track(_ dx: CGFloat, travel: CGFloat) {
    let raw = swipe.base + dx
    let x = raw < 0 ? -BackSwipe.rubberBand(-raw, span: travel) : min(raw, travel)
    still { swipe.dragX = x }
  }

  /// 松手：看手指离开时的位置和速度，决定回列表还是弹回去，然后用弹簧接着手的速度走完（不回弹；滑的时候没使多大劲，系统的返回也不回弹）。
  /// 往哪去按「照这个速度滑下去会停在哪」算（Apple 的惯性投影，衰减 0.998）：过了半格就回列表，所以轻轻一甩也算数，慢慢拖要拖过一半
  private func release(velocity v: CGFloat, travel: CGFloat) {
    guard let x = swipe.dragX else { return }
    let leave = x + BackSwipe.project(v) > travel / 2
    let token = swipe.token
    if reduce {
      // 减少动态效果：手指带着走的那一段照常（那是用户自己在动），松手以后不再有位移：回列表是原地淡出去，弹回去是直接回到原位
      guard leave else { return still { swipe.dragX = nil } }
      withAnimation(Motion.exit, completionCriteria: .logicallyComplete) {
        swipe.fadingOut = true
      } completion: {
        if swipe.token == token { finish() }
      }
      return
    }
    let target = leave ? travel : 0
    let distance = target - x
    // 弹簧的初速度按「每秒走完剩下这段路的几倍」给；剩下的路很短时别让它大得离谱
    let relative = abs(distance) > 1 ? min(max(Double(v / distance), -30), 30) : 0
    let spring = Animation.interpolatingSpring(duration: Motion.pageDuration, bounce: 0, initialVelocity: relative)
    if leave {
      withAnimation(spring, completionCriteria: .logicallyComplete) {
        swipe.dragX = travel
      } completion: {
        // 飞到一半又被按住了（号变了）：这一次不算
        if swipe.token == token { finish() }
      }
    } else {
      withAnimation(spring) { swipe.dragX = nil }
    }
  }

  /// 滑出去了：这时才清掉选中（途中那一格里一直是刚才那条素材），位置不用再动
  private func finish() {
    still {
      onBack?()
      swipe.dragX = nil
      swipe.fadingOut = false
    }
  }

  /// 不带动画地改（跟手的那一段、收尾）
  private func still(_ change: () -> Void) {
    var t = Transaction()
    t.disablesAnimations = true
    withTransaction(t, change)
  }
}

// MARK: - 窄的时候从边缘滑回去：状态、两格跟着怎么动、手势

/// 这一格在窗口里的位置，和出去那一侧的安全区有多宽
private nonisolated struct PanePlace: Equatable, Sendable {
  var frame: CGRect = .zero
  /// 两侧的安全区（出去的是哪一侧看书写方向）
  var leading: CGFloat = 0
  var trailing: CGFloat = 0
}

/// 滑回去的状态。单独放一个对象里，而且只在 OverPane、UnderPane 这两个小修饰器里读：
/// 手指每动一下只重算那两个修饰器（一个位移、一层淡淡的遮罩），两格里面的内容（网格、播放器、字幕）不跟着重算
@Observable
final class BackSwipe {
  /// 第二格现在的位移：手指按着时跟着手指走；松手以后往外飞的那一段是整格的宽。nil = 没在拖，位置由「显示还是收起」定
  var dragX: CGFloat?
  /// 减少动态效果时松手回列表：原地淡出去
  var fadingOut = false
  /// 屏幕上现在画到哪了（动画途中的值，SlideEffect 每一帧写进来）。它自己还在动的时候又被按住，从这里接着走
  @ObservationIgnored var presented: CGFloat = 0
  /// 这一次按住时它在哪
  @ObservationIgnored var base: CGFloat = 0
  /// 每按住一次换一个号：上一次松手安排的收尾对不上号就不做
  @ObservationIgnored var token = 0

  /// 还在自己动（松手以后没停稳）：这时在这一格上哪里按住都接得住，不用回到边缘去找
  var inFlight: Bool { dragX == nil ? presented > 1 : true }

  func reset() {
    token += 1
    dragX = nil
    fadingOut = false
  }

  /// 照这个速度滑下去还会走多远（点）。Apple「Designing Fluid Interfaces」里的惯性投影，衰减率 0.998（和滚动减速同一个手感）
  static func project(_ velocity: CGFloat, deceleration: CGFloat = 0.998) -> CGFloat {
    velocity / 1000 * deceleration / (1 - deceleration)
  }

  /// 过了头以后的阻力：推得越远，跟得越少（同一场演讲里的橡皮筋公式，系数 0.55）
  static func rubberBand(_ over: CGFloat, span: CGFloat, constant: CGFloat = 0.55) -> CGFloat {
    guard span > 0 else { return 0 }
    return over * span * constant / (span + constant * over)
  }
}

/// 盖在上面的那一格（详情）怎么摆。并排时什么都不做
private struct OverPane: ViewModifier {
  var on: Bool
  var shown: Bool
  var travel: CGFloat
  var reduce: Bool
  var flip: CGFloat
  var swipe: BackSwipe

  func body(content: Content) -> some View {
    // 收起时停在出去的那一侧外面；减少动态效果时不挪地方，收起就是透明
    let rest: CGFloat = shown || reduce ? 0 : travel
    let x = on ? (swipe.dragX ?? rest) : 0
    let visible = !on || !reduce || (shown && !swipe.fadingOut)
    content
      // 盖在列表上面的时候要有自己的底（页面的底色），不然滑到一半会透出下面的列表
      .background { if on { Palette.main.ignoresSafeArea() } }
      .modifier(SlideEffect(x: x * flip, swipe: on ? swipe : nil))
      .opacity(visible ? 1 : 0)
  }
}

/// 位移。动画途中每一帧都会带着中间值重新算一次，顺手记下屏幕上现在画到哪了
private struct SlideEffect: ViewModifier, Animatable {
  var x: CGFloat
  var swipe: BackSwipe?

  var animatableData: CGFloat {
    get { x }
    set { x = newValue }
  }

  func body(content: Content) -> some View {
    swipe?.presented = abs(x)
    return content.offset(x: x)
  }
}

/// 压在下面的那一格（列表）跟着怎么变：都从上面那一格的位移算出来（同一个数），所以途中松手、再按住、往回拖都对得上，不会各走各的
private struct UnderPane: ViewModifier {
  var on: Bool
  var shown: Bool
  var travel: CGFloat
  var reduce: Bool
  var flip: CGFloat
  var swipe: BackSwipe

  func body(content: Content) -> some View {
    let rest: CGFloat = shown ? 0 : travel
    let x = swipe.fadingOut ? travel : (swipe.dragX ?? rest)
    // 被盖住了多少：1 = 整个盖住，0 = 完全让开
    let cover: CGFloat = on && travel > 0 ? 1 - min(max(x / travel, 0), 1) : 0
    content.modifier(UnderEffect(cover: cover, shift: reduce ? 0 : -travel * 0.25 * flip, dim: reduce ? 0 : 0.1, fade: reduce))
  }
}

/// 列表被盖住时：往里退四分之一格、压暗一成（系统的返回也是这样，露出来的那一条看得出它在下面一层）；整个盖住以后不画。
/// 减少动态效果时不退不暗，跟着透明度交叉淡化
private struct UnderEffect: ViewModifier, Animatable {
  var cover: CGFloat
  var shift: CGFloat
  var dim: Double
  var fade: Bool

  var animatableData: CGFloat {
    get { cover }
    set { cover = newValue }
  }

  func body(content: Content) -> some View {
    content
      .offset(x: shift * cover)
      .overlay { Color.black.opacity(dim * cover).ignoresSafeArea().allowsHitTesting(false) }
      .opacity(fade ? 1 - cover : (cover > 0.999 ? 0 : 1))
  }
}

/// 从这一格靠里的那条边往外滑（普通 iPhone 上就是屏幕左缘往右滑）。用 UIKit 的拖动手势：要松手那一刻的速度，
/// 还要和这一格里的滚动分清先后（从边缘横着滑时，里面的列表不该跟着被拖动）。
/// 为什么不用系统的屏幕边缘手势：这一格的边不一定是屏幕的边（分屏的右半、竖栏在左边的时候）。
/// 方向照系统：实测 iPhone Duo 合上、竖栏在右边时，系统的返回还是从左往右滑（设置 App，2026-12-03），右边缘往左滑没有反应
private struct EdgeBackPan: UIGestureRecognizerRepresentable {
  var isOn: Bool
  /// 这一格在窗口里的位置
  var zone: CGRect
  var flip: CGFloat
  var swipe: BackSwipe
  var began: () -> Void
  /// 往出去的方向挪了多少（点）
  var moved: (CGFloat) -> Void
  /// 松手时往出去的方向的速度（点 / 秒）
  var ended: (CGFloat) -> Void

  /// 离边多近算从边缘起：28 点（比系统的边缘手势略宽一点：分屏右半的那条边紧挨着另一个 App，手指不容易贴准）
  static var edgeWidth: CGFloat { 28 }

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    var parent: EdgeBackPan
    init(_ parent: EdgeBackPan) { self.parent = parent }

    /// 只收从边缘那一条起的触摸；它自己还在动的时候，这一格上哪里都收（接住它）
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
      let p = touch.location(in: nil)
      let z = parent.zone
      guard p.y >= z.minY, p.y <= z.maxY else { return false }
      if parent.swipe.inFlight { return p.x >= z.minX && p.x <= z.maxX }
      let edge = parent.flip > 0 ? z.minX : z.maxX
      return abs(p.x - edge) <= EdgeBackPan.edgeWidth
    }

    /// 横着、而且是往外滑才算；竖着滑的让给里面的滚动。它自己还在动的时候按住就算
    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
      guard let pan = recognizer as? UIPanGestureRecognizer else { return false }
      if parent.swipe.inFlight { return true }
      let v = pan.velocity(in: pan.view)
      return v.x * parent.flip > 0 && abs(v.x) > abs(v.y)
    }

    /// 这一格里别的拖动（滚动）等我们先认：我们不认（竖着滑、不是往外）马上就轮到它们，不耽误
    func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
      other is UIPanGestureRecognizer
    }
  }

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator(self) }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func updateUIGestureRecognizer(_ recognizer: UIPanGestureRecognizer, context: Context) {
    context.coordinator.parent = self
    recognizer.isEnabled = isOn
  }

  func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
    switch recognizer.state {
    case .began:
      // 系统认出「这是在拖」之前手指已经挪了十来点：从认出来的这一刻算起，不然一开始会跳那么一下
      recognizer.setTranslation(.zero, in: recognizer.view)
      began()
    case .changed:
      moved(recognizer.translation(in: recognizer.view).x * flip)
    case .ended:
      ended(recognizer.velocity(in: recognizer.view).x * flip)
    case .cancelled, .failed:
      // 被系统打断（来电、切走）：按没有速度算，离哪边近去哪边
      ended(0)
    default:
      break
    }
  }
}

/// 窄的时候第二格滑出去（或者淡出去）的那一小段，里面还得画着刚才那一条：选中清掉以后把它多留一会儿，滑完再放掉。
/// 并排的时候不留（右格没选东西就该是「选一条素材」那两行字）
struct Lingering<Value: Equatable, Content: View>: View {
  var value: Value?
  /// 现在是不是只显示一格
  var single: Bool
  @ViewBuilder var content: (Value?) -> Content
  @State private var last: Value?

  var body: some View {
    content(value ?? (single ? last : nil))
      .onChange(of: value) { old, new in
        guard new == nil, let old else {
          last = nil
          return
        }
        last = old
        Task {
          // 比整格收回去的 0.35 秒长一点
          try? await Task.sleep(for: .milliseconds(450))
          if value == nil { last = nil }
        }
      }
  }
}

// MARK: - 不分栏的页面：中缝留给折痕

/// 设置这类不分栏的页面，在有竖着的折痕时把内容分成左右两列，中缝就是折痕区域（宽 40）。
/// 没有折痕时两列的内容接成一列；很宽的时候（iPad）这一列不拉到整屏，最宽 640、居中，名字和值不会离得很远。
/// 折痕里不放可点的东西和要读的字
struct CreaseColumns<Leading: View, Trailing: View>: View {
  /// 现在是不是两列（外面据此决定第二列的内容放哪）
  @Binding var twoColumns: Bool
  @ViewBuilder var leading: Leading
  @ViewBuilder var trailing: Trailing

  @State private var fold = FoldMetrics()

  var body: some View {
    let crease = fold.vertical
    ZStack(alignment: .topLeading) {
      leading
        // 两列时左列到折痕左沿为止；一列时最宽 640、居中
        .frame(maxWidth: crease?.minX ?? 640)
        .frame(maxWidth: .infinity, alignment: crease == nil ? .center : .leading)
      if let crease {
        trailing
          .frame(width: fold.size.width - crease.maxX)
          .padding(.leading, crease.maxX)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
    }
    .readFold { fold = $0 }
    .onChange(of: crease != nil, initial: true) { _, new in twoColumns = new }
  }
}
