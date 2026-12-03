// 下载进度的 Live Activity：有任务在下（这台设备上的、发到电脑上的都算）就开着，都下完、都停了就结束。
// 没有推送服务器：只有 App 活着的时候（前台，和后台还在继续下载的那一段）更新；App 被系统挂起以后它停在最后一次的样子，
// 两分钟没更新系统把它标成过期（staleDate），回到前台再接着更新或者结束。
// 系统设置里关了「实时活动」时什么都不做，不报错。更新最多一秒一次（系统对更新次数有预算）。
import ActivityKit
import CaptaeKit
import UIKit
import os

/// 系统的活动对象没标成能跨线程用；它自己的方法本来就能在哪条线程上调，装进盒子带过去
nonisolated private struct ActivityBox: @unchecked Sendable {
  let activity: Activity<DownloadAttributes>

  @concurrent func update(_ content: ActivityContent<LiveDownload>) async { await activity.update(content) }
  @concurrent func end() async { await activity.end(nil, dismissalPolicy: .immediate) }

  /// 上次打开时留下的（App 被结束了，活动还挂着）
  static var leftovers: [ActivityBox] { Activity<DownloadAttributes>.activities.map(ActivityBox.init) }
}

final class LiveActivityController {
  private static let log = Logger(subsystem: "app.captae.mobile", category: "live")
  private var activity: ActivityBox?
  private var last: LiveDownload?
  private var pushedAt = Date.distantPast
  /// 这一次打开申请过、系统没给（不支持、超出数量）：不再每次进度都试
  private var refused = false
  /// 上次打开时留下的（App 被结束了，活动还挂着）清过了没有
  private var swept = false

  /// 每次下载列表变化后调用。`d` 是 nil = 现在没有在下的
  func update(_ d: LiveDownload?) {
    sweepOnce()
    guard let d else {
      end()
      return
    }
    guard d != last else { return }
    if let activity {
      // 进度一秒最多更新一次；换了第一个任务、个数变了马上更新
      guard Date.now.timeIntervalSince(pushedAt) >= 1 || d.count != last?.count || d.title != last?.title else { return }
      last = d
      pushedAt = .now
      let content = Self.content(d)
      Task { await activity.update(content) }
      return
    }
    guard !refused, ActivityAuthorizationInfo().areActivitiesEnabled else { return }
    do {
      activity = ActivityBox(activity: try Activity.request(attributes: DownloadAttributes(startedAt: .now), content: Self.content(d), pushType: nil))
      last = d
      pushedAt = .now
      Self.log.info("Live Activity 开始：\(d.title, privacy: .public)")
    } catch {
      refused = true
      Self.log.info("Live Activity 没开成（这次打开不再试）：\(error.localizedDescription, privacy: .public)")
    }
  }

  func end() {
    guard let a = activity else { return }
    activity = nil
    last = nil
    Task { await a.end() }
    Self.log.info("Live Activity 结束")
  }

  /// 回到前台：上次没申请到的可以再试一次
  func enteredForeground() { refused = false }

  private static func content(_ d: LiveDownload) -> ActivityContent<LiveDownload> {
    ActivityContent(state: d, staleDate: Date.now.addingTimeInterval(120))
  }

  private func sweepOnce() {
    guard !swept else { return }
    swept = true
    let stale = ActivityBox.leftovers
    guard !stale.isEmpty else { return }
    Task { for a in stale { await a.end() } }
  }

  /// 第一个任务的封面放进 App Group 的目录，Widget 扩展从那里读（它读不到 App 自己的目录，也不能联网取图）。回文件路径
  static func stashThumb(_ image: UIImage, id: String) -> String? {
    let dir = SharedStore.container.appending(path: "live", directoryHint: .isDirectory)
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let url = dir.appending(path: "thumb.jpg")
    let size = CGSize(width: 208, height: 120)
    let small = UIGraphicsImageRenderer(size: size).image { _ in
      let scale = max(size.width / image.size.width, size.height / image.size.height)
      let w = image.size.width * scale, h = image.size.height * scale
      image.draw(in: CGRect(x: (size.width - w) / 2, y: (size.height - h) / 2, width: w, height: h))
    }
    guard let data = small.jpegData(compressionQuality: 0.8), (try? data.write(to: url, options: .atomic)) != nil else { return nil }
    return url.path(percentEncoded: false)
  }
}
