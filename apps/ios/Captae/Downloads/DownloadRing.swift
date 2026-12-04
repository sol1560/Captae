// 「粘贴并下载」：没有底部下载条的地方，开始下载的入口是工具栏里的这一颗（PLAN 3B，实测 S4 4.8、S4b 第 6 节）。
// iPhone Duo 合上、展开横放、分屏的一半、外屏横放：系统把工具栏放进一侧的竖栏，底部的下载条在那里放不下
// （会压住列表最后一行、字被截成「粘…」），收成竖栏里的一颗按钮；iPad 上标签栏不在底部，同样用这颗按钮。
// 样子是一圈总进度：有任务在下时环在走，没有任务时只有一圈底色和中间的加号。
// 点一下打开输入卡（里面的「粘贴」是系统的 PasteButton，不弹「允许粘贴」的提示，粘进来就直接开始读取：合着手机单手两下完成一次下载）；
// 长按出菜单选去向。
//
// 写法上的两条（都是实测出来的，不能改）：
//   环要显示，只能把自己画的视图直接当按钮的样子，不能放进 Label 的图标里（那样环会消失，只剩加号）。
//   这种画法一旦被系统收进溢出菜单就整项消失，所以位置必须是 `.topBarPinnedTrailing`（实测挤不掉），优先级给最高。
import SwiftUI

/// 工具栏里的这一项。`visible`：有竖栏，或者标签栏不在底部时才放
struct DownloadRingItem: ToolbarContent {
  var visible: Bool

  var body: some ToolbarContent {
    if visible {
      if #available(iOS 27.0, *) {
        ToolbarItem(placement: .topBarPinnedTrailing) { DownloadRingButton() }
          .visibilityPriority(.high)
      } else {
        ToolbarItem(placement: .topBarTrailing) { DownloadRingButton() }
      }
    }
  }
}

struct DownloadRingButton: View {
  @Environment(AppModel.self) private var model

  var body: some View {
    Menu {
      Section("下载到") {
        Button(model.phoneLabel, systemImage: model.deviceIcon) { open(.phone, nil) }
        ForEach(model.computers) { c in
          Button {
            open(.computer, c.id)
          } label: {
            Label(c.name, systemImage: c.icon)
            if !c.online { Text(verbatim: c.queueHint) }
          }
        }
      }
    } label: {
      DownloadRing(progress: model.runningItems.isEmpty ? nil : model.totalProgress)
        .accessibilityLabel(model.runningItems.isEmpty ? Text("粘贴并下载") : Text("粘贴并下载，正在下 \(model.runningItems.count) 个"))
    } primaryAction: {
      model.composer = ComposerSession(sendOnPaste: true)
    }
  }

  private func open(_ target: Placement, _ computer: String?) {
    if let computer { model.computerID = computer }
    model.composer = ComposerSession(target: target, sendOnPaste: true)
  }
}

/// 进度环：一圈底色，上面是强调色的总进度，中间一个加号。会变的只有环的长度
struct DownloadRing: View {
  /// 0…1；nil = 没有任务在下
  var progress: Double?

  @Environment(\.accessibilityReduceMotion) private var reduce
  /// 画出来的值。和进度条同一条规矩（MOTION c5、1.5）：往前走匀速带过去；往回走（一个任务下完、总进度重算）、
  /// 减少动态效果时直接到位，不倒着走一遍
  @State private var shown: Double?

  var body: some View {
    ZStack {
      Circle().stroke(Palette.ink.opacity(0.14), lineWidth: 2.5)
      if let progress {
        Circle()
          .trim(from: 0, to: max(0.02, shown ?? progress))
          .stroke(Palette.accent, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
          .rotationEffect(.degrees(-90))
      }
      Image(systemName: "plus")
        .font(.system(size: 13, weight: .semibold))
        .foregroundStyle(Palette.ink)
    }
    .frame(width: 27, height: 27)
    .padding(2)
    .onChange(of: progress) { old, new in
      // 没有任务了：下一次从新的值直接开始
      guard let new, let old, !reduce, new >= old else {
        var t = Transaction()
        t.disablesAnimations = true
        withTransaction(t) { shown = new }
        return
      }
      withAnimation(Motion.progress) { shown = new }
    }
  }
}
