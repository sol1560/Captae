// 系统给的「壳」长什么样：标签栏和工具栏是不是竖着放在一侧、在哪一侧，铰链现在是合上、半折还是放平，折痕在哪。
// 1.0 的大屏布局只看这几样加 size class，不看机型、不写死哪一边（PLAN 3B、Apple HIG「Designing for iPhone Duo」）。
// 这些接口是 iOS 27.1 的（`toolbarVerticalEdge`、`onHingeChange`、`reservedRegions`）；26 和 27.0 上读到的就是「没有竖栏、没有折痕」，
// 页面自然走普通手机 / 平板的排布。实测数值见 work/1.0/spikes/s4、s4b 的 RESULT.md。
import SwiftUI

/// 铰链的状态。只认系统给的 `status`，不自己拿角度算（实测有回差：打开到约 20° 才算半开，合到约 84° 就算合上）
enum Posture: Hashable {
  /// 这台设备没有铰链，或者系统还没告诉我们
  case none
  case closed
  /// 半折：像书一样半开，或者平放在桌上
  case halfOpen
  case open
}

extension EnvironmentValues {
  /// 系统把标签栏、工具栏、返回键放进了哪一侧的竖栏。nil = 这个姿态是横栏（普通 iPhone、iPad、iPhone Duo 展开竖放）。
  /// iPhone Duo 合上、展开横放、右半分屏时是 trailing；左半分屏、外屏横放时是 leading
  @Entry var sideBarEdge: HorizontalEdge? = nil
}

extension View {
  /// 根视图上加一次：把系统的竖栏位置放进环境，把铰链状态记进 App 状态
  func systemChrome() -> some View { modifier(SystemChrome()) }
}

private struct SystemChrome: ViewModifier {
  func body(content: Content) -> some View {
    if #available(iOS 27.1, *) {
      content.modifier(SystemChrome271())
    } else {
      content
    }
  }
}

@available(iOS 27.1, *)
private struct SystemChrome271: ViewModifier {
  @Environment(\.toolbarVerticalEdge) private var edge
  @Environment(AppModel.self) private var model

  func body(content: Content) -> some View {
    content
      .environment(\.sideBarEdge, edge)
      .onHingeChange { _, new in
        guard let hinge = new.hinge else { return }
        // Status 是结构体，不是枚举，switch 要带 default
        switch hinge.status {
        case .closed: model.hingeChanged(.closed)
        case .partiallyOpen: model.hingeChanged(.halfOpen)
        case .fullyOpen: model.hingeChanged(.open)
        default: break
        }
      }
  }
}

extension AppModel {
  /// 铰链状态变了。半折要等它停住再认：转动途中系统自己也不让开折痕，停住以后才一次换过去（S4b 9.2），
  /// 我们跟着在停住以后换一次、带过渡，不跟着手的动作一点点挪
  func hingeChanged(_ new: Posture) {
    hingeTask?.cancel()
    guard new == .halfOpen else {
      posture = new
      return
    }
    hingeTask = Task {
      try? await Task.sleep(for: .milliseconds(280))
      guard !Task.isCancelled else { return }
      posture = .halfOpen
    }
  }
}

// MARK: - 折痕

/// 一个视图里量到的：自己多大、折痕压在哪。坐标都相对这个视图自己
nonisolated struct FoldMetrics: Equatable, Sendable {
  var size: CGSize = .zero
  /// 竖着的折痕（把这个视图分成左右两半）。没有折痕、或者折痕只蹭到边上一小条（分屏的一半）时为空
  var vertical: CGRect?
  /// 横着的折痕（把这个视图分成上下两半）
  var horizontal: CGRect?

  /// 量过了没有
  var measured: Bool { size != .zero }
}

extension View {
  /// 量这个视图的大小和折痕的位置，变了就告诉 `action`。
  /// 折痕用系统的 `reservedRegions(kind: .division)`，放平时没生效的也算（`.includeInactive`）：
  /// 放平时分界就已经在折痕边上，折起来这一侧不用挪（S4b 第 5 节）
  func readFold(_ action: @escaping (FoldMetrics) -> Void) -> some View {
    onGeometryChange(for: FoldMetrics.self) { geo in
      var m = FoldMetrics(size: geo.size)
      if #available(iOS 27.1, *), let c = geo.reservedRegions(kind: .division, options: [.includeInactive]).first?.frame {
        // 折痕要整个在这个视图里面才算数：分屏时窗口边上只有 13.5 宽的一条折痕区域，不能拿它来分左右
        if c.height > c.width, c.minX > 1, c.maxX < geo.size.width - 1 {
          m.vertical = c
        } else if c.width > c.height, c.minY > 1, c.maxY < geo.size.height - 1 {
          m.horizontal = c
        }
      }
      return m
    } action: { new in
      action(new)
    }
  }
}
