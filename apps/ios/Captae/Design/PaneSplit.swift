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
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  @Environment(\.horizontalSizeClass) private var hSize
  @Environment(\.accessibilityReduceMotion) private var reduce
  @Environment(AppModel.self) private var model
  @State private var fold = FoldMetrics()

  var body: some View {
    let plan = PanePlan(fold: fold, regular: hSize == .regular, folded: model.posture == .halfOpen)
    let single = plan.mode == .single
    ZStack(alignment: .topLeading) {
      primary
        .environment(\.paneMode, plan.mode)
        .frame(width: plan.primaryWidth)
        .frame(maxWidth: .infinity, alignment: .leading)
        .opacity(single && showsSecondary ? 0 : 1)
        .allowsHitTesting(!(single && showsSecondary))
        .accessibilityHidden(single && showsSecondary)
      secondary
        .environment(\.paneMode, plan.mode)
        .frame(width: plan.secondaryWidth)
        .padding(.leading, plan.secondaryX)
        .frame(maxWidth: .infinity, alignment: .leading)
        .opacity(single && !showsSecondary ? 0 : 1)
        .allowsHitTesting(!(single && !showsSecondary))
        .accessibilityHidden(single && !showsSecondary)
    }
    .readFold { fold = $0 }
    .onChange(of: plan.mode, initial: true) { _, new in mode = new }
    // 半折时右格让开折痕：等铰链停住以后一次换过去，带过渡（MOTION 的状态互换配方）；减少动态效果时直接到位
    .animation(reduce ? nil : Motion.swap, value: plan)
    .animation(reduce ? nil : Motion.swap, value: showsSecondary)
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
