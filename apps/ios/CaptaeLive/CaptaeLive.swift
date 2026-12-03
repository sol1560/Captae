// Captae 的 Widget 扩展：只有一样东西，下载进度的 Live Activity（PLAN 3B）。
// 画面是 App 里那几个视图（Captae/Live/DownloadActivityViews.swift，两边各编一份），这里只是把它们挂到系统给的几个位置上：
//   锁屏、通知中心的横幅 → LiveLockScreen
//   灵动岛平常（compact）→ 左边一个环，右边百分比；和别的 App 的活动挤在一起时（minimal）→ 只有环
//   灵动岛长按展开（expanded）→ 封面和标题、进度条、速度和剩余时间
// iPhone Duo 合上时灵动岛沿侧边那一列竖着放：这是系统摆的，没有另外的接口，给的还是上面这几样（compact 的两半一上一下）。
// 内容由 App 更新（Live/LiveActivityController.swift）；没有推送服务器，App 被挂起以后停在最后一次的样子，
// 两分钟以后系统把它标成过期（`context.isStale`）：环和百分比变灰，锁屏那一块改说「打开 Captae 看最新进度」。
import ActivityKit
import SwiftUI
import WidgetKit

@main
struct CaptaeLiveBundle: WidgetBundle {
  var body: some Widget {
    DownloadLiveActivity()
  }
}

struct DownloadLiveActivity: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: DownloadAttributes.self) { context in
      LiveLockScreen(d: context.state, stale: context.isStale)
        .activityBackgroundTint(Palette.card)
        .activitySystemActionForegroundColor(Palette.ink)
    } dynamicIsland: { context in
      DynamicIsland {
        DynamicIslandExpandedRegion(.bottom) {
          LiveIslandExpanded(d: context.state)
            .padding(.horizontal, 6)
            .padding(.bottom, 6)
        }
      } compactLeading: {
        LiveIslandCompactLeading(d: context.state, stale: context.isStale)
      } compactTrailing: {
        LiveIslandCompactTrailing(d: context.state, stale: context.isStale)
      } minimal: {
        LiveRing(progress: context.state.progress, size: 18, stale: context.isStale)
      }
      .keylineTint(Palette.accent)
    }
  }
}
