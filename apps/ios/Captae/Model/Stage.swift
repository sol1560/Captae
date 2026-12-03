// 1.0 新加的数据：预览和播放（右格里看的那一条、整个 App 一份的播放器）、逐句字幕、搜索的台词和画面命中、剪辑方案。
// 手机端不建索引、不导出：台词和画面交给电脑或服务器去搜，剪辑方案发回去导出；手机本地的素材在本机导出（PLAN 3B、3C、3D）。
// 这一轮只接演示数据（Demo/DemoData.swift），接口接上以后字段从远程协议来。
import AVFoundation
import Observation
import SwiftUI

/// 右格里看的那一条素材：素材本身、在哪台设备上、要不要停在某一秒（从搜索的台词或画面命中点进来）
struct AssetRef: Hashable, Sendable {
  var asset: Asset
  var source: LibrarySource
  /// 秒
  var seek: Double?

  /// 同一条素材（不管停在哪一秒）
  func same(_ other: AssetRef?) -> Bool { other?.asset.id == asset.id && other?.source == source }
}

/// 一句字幕
struct Cue: Identifiable, Hashable, Sendable {
  var id: Int
  /// 秒
  var start: Double
  var end: Double
  var text: String
}

/// 搜索：台词命中（哪条素材的哪一句、第几秒）
struct CueHit: Identifiable, Hashable, Sendable {
  var id: String { "\(asset.id)/\(cue.id)" }
  var asset: Asset
  var source: LibrarySource
  var cue: Cue
}

/// 搜索：画面相近的（哪条素材的哪一帧、第几秒）。按画面内容找的，不当成精确结果摆（PLAN 3C）
struct FrameHit: Identifiable, Hashable, Sendable {
  var id: String { "\(asset.id)/\(Int(time))" }
  var asset: Asset
  var source: LibrarySource
  /// 秒
  var time: Double
  /// 这一帧的小图
  var thumb: String
}

/// 素材库怎么排
enum LibrarySort: String, CaseIterable, Identifiable {
  case recent = "最近下载"
  case name = "名字"
  case size = "大小"
  var id: String { rawValue }
  var title: LocalizedStringKey { LocalizedStringKey(rawValue) }
}

/// 剪辑方案里的一段（秒）
struct EditSpan: Identifiable, Hashable, Sendable {
  var id: Int
  var start: Double
  var end: Double
}

/// 正在做的剪辑（PLAN 3D：哪条素材的哪几段，存在素材库里，不动原文件）。放在会话里：开合、转向都不丢
struct EditState: Hashable {
  /// 标出来要留的几段
  var spans: [EditSpan] = []
  /// 正在拖的那一段（时间轴上选中的）
  var activeSpan: Int?
  /// 逐句字幕上选中的几句
  var pickedCues: Set<Int> = []
  /// 已经删掉的几句（时间轴上对应的段跟着没了）
  var removedCues: Set<Int> = []
  /// 播放头（秒）
  var playhead: Double = 0
  /// 设计稿：摆出笔画的样子（划一道删掉这一句、圈住几句），正式版里是 Apple Pencil 或手指画的
  var demoInk = false
  /// 设计稿：Apple Pencil Pro 多出来的三样（捏一下出工具盘、悬停预览那一帧）
  var demoPencilPro = false
}

/// 预览和播放：整个 App 只有这一个播放器，建一次。右格、窄屏的详情、剪辑页放的都是它，
/// 所以开合、半折、转向时画面不断、进度不丢（开合 10 次只创建 1 次，见 NOTES.md 的回归）
@Observable
final class StageSession {
  @ObservationIgnored let player: AVPlayer
  /// 播放器里装的是哪条
  var current: AssetRef?
  /// 播到第几秒。半秒更新一次，只给字幕高亮和时间用，不每帧发（PLAN 3D：位置别每帧都发）
  var position: Double = 0
  /// 设计稿：停在这一秒，不真的播（截图稳定）
  var still = false
  /// 现在这条片子的画面多大（读到了才有）。剪辑页按它的比例摆画面，四周是页面的底色，不垫黑底
  var videoSize: CGSize?
  @ObservationIgnored private var observer: Any?
  @ObservationIgnored private var sizeWatch: NSKeyValueObservation?

  init() {
    player = AVPlayer()
    Creations.bump("播放器")
    observer = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { [weak self] time in
      let s = time.seconds
      Task { @MainActor in
        guard let self, !self.still, s.isFinite else { return }
        self.position = s
      }
    }
  }

  /// 开始放这一条。`url` 是文件或者电脑、服务器上的地址（边下边播）
  func play(_ ref: AssetRef, url: URL?, paused: Bool = false) {
    if !ref.same(current) {
      let item = url.map { AVPlayerItem(url: $0) }
      player.replaceCurrentItem(with: item)
      videoSize = nil
      // 画面的大小要等片子读到了才知道（声音没有画面，一直是 0）
      sizeWatch = item?.observe(\.presentationSize, options: [.initial, .new]) { [weak self] item, _ in
        let size = item.presentationSize
        Task { @MainActor in
          guard let self, size.width > 0, size.height > 0 else { return }
          self.videoSize = size
        }
      }
    }
    current = ref
    if let t = ref.seek {
      position = t
      player.seek(to: CMTime(seconds: t, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
    }
    if paused { player.pause() } else { player.play() }
  }

  /// 跳到某一秒（点一句字幕、点搜索命中）
  func seek(_ t: Double) {
    position = t
    player.seek(to: CMTime(seconds: t, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
  }

  func stop() {
    player.pause()
    player.replaceCurrentItem(with: nil)
    sizeWatch = nil
    videoSize = nil
    current = nil
    position = 0
  }
}

// MARK: - 创建次数（回归用）

/// 数一数播放器和几块关键视图各创建了几次：开合 10 次以后还应该是 1。只在 Debug 里显示（启动参数 `-captaeCounters 1`）
enum Creations {
  static var counts: [String: Int] = [:]

  static func bump(_ name: String) {
    counts[name, default: 0] += 1
  }

  static var summary: String {
    counts.keys.sorted().map { "\($0) \(counts[$0] ?? 0)" }.joined(separator: " · ")
  }
}

private struct CountCreation: ViewModifier {
  var name: String
  /// 这块视图自己的状态：视图被重建（换了身份）它就回到 false，于是再数一次；只是换排布、换大小不会动它
  @State private var counted = false

  func body(content: Content) -> some View {
    content.onAppear {
      guard !counted else { return }
      counted = true
      Creations.bump(name)
    }
  }
}

extension View {
  /// 这块视图每创建一次记一笔（回归：开合前后不应该重建）
  func countCreation(_ name: String) -> some View { modifier(CountCreation(name: name)) }
}
