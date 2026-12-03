// 下载进度的 Live Activity 的数据（ActivityKit）。App 和 Widget 扩展（CaptaeLive）编的是同一份。
// 内容就是 `LiveDownload`（Live/DownloadActivityViews.swift）：第一个正在下的 + 总进度，和下载条说的是同一件事。
import ActivityKit
import Foundation

nonisolated struct DownloadAttributes: ActivityAttributes {
  typealias ContentState = LiveDownload

  /// 从什么时候开始的（不变的那部分）
  var startedAt: Date
}
