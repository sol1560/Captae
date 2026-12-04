// 动效的数值：照 docs/MOTION.md（桌面端的规范）换成 SwiftUI 写法。弹簧一律 `bounce: 0`（MOTION 1.3），
// 曲线照 1.1 的 cubic-bezier，时长照 1.2。系统控件（sheet、菜单、标签栏、导航）自带的动效不改（PLAN 4.4）。
// 减少动态效果（MOTION 1.5）：位移、缩放、模糊都去掉，只留透明度；时长照旧。各处用 `@Environment(\.accessibilityReduceMotion)` 挑。
// 课程依据：animations.dev 01/04 Spring animations（弹簧可打断、默认不回弹）、01/05 Timing and purpose（高频的不动、UI 动画 < 300ms）、
// 01/09 Practical tips（按压 .97、不从 scale(0) 起、进退场 ease-out、模糊遮住两态的缝）、04/03 Accessibility（减少动效：去位移留透明度）。
import SwiftUI

enum Motion {
  /// 状态互换（读取中 → 选清晰度 → 进度 → 完成 / 失败、输入卡 ↔ 读取中）：弹簧 0.3s（MOTION 1.2「状态互换」）
  static let swap = Animation.spring(duration: 0.3, bounce: 0)
  /// 新任务进列表、其余行让位：弹簧 0.4s（MOTION c1）
  static let listChange = Animation.spring(duration: 0.4, bounce: 0)
  /// 按压：160ms ease-out-quad（MOTION 1.2）
  static let press = Animation.timingCurve(0.25, 0.46, 0.45, 0.94, duration: 0.16)
  /// 图标互换（暂停 ↔ 继续）：100ms（MOTION c7）
  static let iconSwap = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.1)
  /// 封面、缩略图读到：300ms ease-out-quint（MOTION 1.2）
  static let reveal = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.3)
  /// 颜色、透明度的小变化：120ms ease（MOTION 1.1、1.2；CSS 的 ease 曲线，不用对称的 easeInOut，审查第 16 条）
  static let tint = Animation.timingCurve(0.25, 0.1, 0.25, 1, duration: 0.12)
  /// 取消、移除：150ms ease-out-quint（MOTION c3；退场比进场短，审查第 6 条）
  static let exit = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.15)
  /// 整格进出（窄的时候详情盖到列表上、收回去）：弹簧 0.35s，不回弹。比状态互换的 0.3s 略长：整格那么大、要走一整屏宽（MOTION 1.2「超过的要说得出理由」）
  static var page: Animation { .spring(duration: pageDuration, bounce: 0) }
  /// 上面那个弹簧的时长：松手以后带着手的速度接着走时用（`interpolatingSpring(duration:bounce:initialVelocity:)`）
  #if DEBUG
    /// 调试：启动参数 `-captaeSlowPage <倍数>` 把整格进出放慢（自动化验证「飞到一半再按住」时用：0.35 秒里设备命令来不及按第二下）
    static let pageDuration: Double = 0.35 * max(1, UserDefaults.standard.double(forKey: "captaeSlowPage"))
  #else
    static let pageDuration = 0.35
  #endif
  /// 进度条：匀速，时长等于核心推进度的间隔（手机上每 250ms 一次，MOTION c5），看起来一直在往前走
  static let progress = Animation.linear(duration: 0.25)
  /// 拖链接进来的提示出现：150ms ease-out-quint（MOTION n，和桌面端拖进窗口同一组数）
  static let dropIn = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.15)
  /// 拖走、松手时收起：120ms
  static let dropOut = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.12)
  /// 环境光换颜色（读取时的流光读到封面以后）：400ms ease。颜色这类变化用 ease 不用对称的 easeInOut（MOTION 1.1）；
  /// 比别处的 120ms 长：是铺在卡片后面的一大片淡色，不是可点的东西，慢慢换过去才不抢眼（BRIEF 2.6）
  static let ambientTint = Animation.timingCurve(0.25, 0.1, 0.25, 1, duration: 0.4)
}

extension View {
  /// 只在 `on` 时挂上这个动画；不挂的时候什么都不加（写成 `.animation(nil, value:)` 的话会把外面挂的动画也挡掉）
  @ViewBuilder
  func animation(_ animation: Animation, value: some Equatable, when on: Bool) -> some View {
    if on { self.animation(animation, value: value) } else { self }
  }
}

/// 模糊（给转场用：两态之间加一点模糊，遮住交叉淡化的缝，课程 01/09「Use blur when nothing else works」）
private struct Blur: ViewModifier {
  var radius: CGFloat
  func body(content: Content) -> some View { content.blur(radius: radius) }
}

extension AnyTransition {
  /// 状态块互换（MOTION c「状态块」）：新的从上方 8pt + 4pt 模糊进来，旧的往下出。减少动效时只淡入淡出
  static func statusSwap(reduce: Bool) -> AnyTransition {
    if reduce { return .opacity }
    return .asymmetric(
      insertion: .opacity.combined(with: .offset(y: -8)).combined(with: .modifier(active: Blur(radius: 4), identity: Blur(radius: 0))),
      removal: .opacity.combined(with: .offset(y: 8)).combined(with: .modifier(active: Blur(radius: 4), identity: Blur(radius: 0))))
  }

  /// 任务卡进出列表：进 opacity + 从上方 8pt，跟外面的 .4s 弹簧（c1）；出 opacity + 缩到 .95，自己用 150ms（c3），
  /// 不跟外面那个 .4s 弹簧。减少动效时只淡入淡出，退场同样 150ms
  static func listItem(reduce: Bool) -> AnyTransition {
    if reduce { return .asymmetric(insertion: .opacity, removal: AnyTransition.opacity.animation(Motion.exit)) }
    return .asymmetric(
      insertion: .opacity.combined(with: .offset(y: -8)),
      removal: AnyTransition.opacity.combined(with: .scale(scale: 0.95)).animation(Motion.exit))
  }

  /// 有竖栏时的玻璃输入卡（ComposerDock）：从下边上来、原路回去（进出同一条路，往下拖它就是往来的方向送）。
  /// 进场跟外面的弹簧 0.3s；退场自己用 150ms（退场比进场短，MOTION 1.2「小面板滑入」）。减少动效时只淡入淡出
  static func dockCard(reduce: Bool) -> AnyTransition {
    if reduce { return .asymmetric(insertion: .opacity, removal: AnyTransition.opacity.animation(Motion.exit)) }
    let slide = AnyTransition.move(edge: .bottom).combined(with: .opacity)
    return .asymmetric(insertion: slide, removal: slide.animation(Motion.exit))
  }

  /// 浮在笔尖旁边的工具盘（Apple Pencil Pro 捏一下）：从它的下沿（笔尖那一侧）长出来，.96 起，跟外面的弹簧 0.3s；
  /// 收起只淡出 150ms（退场比进场短、更简单）。减少动效时只淡入淡出
  static func palette(reduce: Bool) -> AnyTransition {
    let out = AnyTransition.opacity.animation(Motion.exit)
    if reduce { return .asymmetric(insertion: .opacity, removal: out) }
    return .asymmetric(insertion: .opacity.combined(with: .scale(scale: 0.96, anchor: .bottom)), removal: out)
  }

  /// 图标互换（c7）：缩到 .5 + 4pt 模糊，进出同时（规范写的是先出后进；100ms 里先后几乎看不出，留着的理由在 docs/MOTION.md 4.1 的偏差表）。减少动效时只淡入淡出
  static func iconSwap(reduce: Bool) -> AnyTransition {
    if reduce { return .opacity }
    return .opacity.combined(with: .scale(scale: 0.5)).combined(with: .modifier(active: Blur(radius: 4), identity: Blur(radius: 0)))
  }
}

/// 按压反馈：按下缩到 .97（小圆按钮 .95），160ms ease-out-quad；减少动效时不缩，只稍微变淡
struct PressScale: ViewModifier {
  var pressed: Bool
  var scale: CGFloat = 0.97
  @Environment(\.accessibilityReduceMotion) private var reduce

  func body(content: Content) -> some View {
    content
      .scaleEffect(pressed && !reduce ? scale : 1)
      .opacity(pressed && reduce ? 0.75 : 1)
      .animation(Motion.press, value: pressed)
  }
}

/// 小圆按钮（输入卡的发送 / 停止、下载条的「+」）：按下缩到 .95
struct CircleButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.modifier(PressScale(pressed: configuration.isPressed, scale: 0.95))
  }
}

extension ButtonStyle where Self == CircleButtonStyle {
  static var circle: CircleButtonStyle { CircleButtonStyle() }
}

/// 自己画样子的普通按钮（胶囊、小块）：按下缩到 .97，别的不变（MOTION 1.2）
struct PressButtonStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.modifier(PressScale(pressed: configuration.isPressed))
  }
}

extension ButtonStyle where Self == PressButtonStyle {
  static var press: PressButtonStyle { PressButtonStyle() }
}

/// 大块卡片（任务卡、素材卡）：按下缩到 .98（MOTION 1.2、j；审查第 15 条）。不改颜色、不变暗
struct CardPressStyle: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.modifier(PressScale(pressed: configuration.isPressed, scale: 0.98))
  }
}

extension ButtonStyle where Self == CardPressStyle {
  static var cardPress: CardPressStyle { CardPressStyle() }
}
