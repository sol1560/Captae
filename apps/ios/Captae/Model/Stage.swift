// 1.0 新加的数据：预览和播放（右格里看的那一条、整个 App 一份的播放器）、逐句字幕、搜索的台词和画面命中、剪辑方案。
// 手机端不建索引、不导出：台词和画面交给电脑或服务器去搜，剪辑方案发回去导出；手机本地的素材在本机导出（PLAN 3B、3C、3D）。
// 真数据从 Rust 的 RemoteHub / MobileCore 来（App/AppModel+Stage.swift、AppModel+Edit.swift）；Debug 版带 `-captaeDemo` 时用演示数据。
import AVFoundation
import Observation
import SwiftUI

/// 右格里看的那一条素材：素材本身、在哪台设备上、要不要停在某一秒（从搜索的台词或画面命中点进来）
struct AssetRef: Hashable, Sendable {
  var asset: Asset
  var source: LibrarySource
  /// 秒
  var seek: Double?
  /// 在哪台电脑上（设备 id）。没写时就是现在看的那台（`AppModel.computer`）
  var device: String? = nil

  /// 同一条素材（不管停在哪一秒）
  func same(_ other: AssetRef?) -> Bool { other?.asset.id == asset.id && other?.source == source && (device == nil || other?.device == nil || other?.device == device) }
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
  var id: String { "\(device ?? "")/\(asset.id)/\(cue.id)" }
  var asset: Asset
  var source: LibrarySource
  var cue: Cue
  /// 在哪台电脑上
  var device: String? = nil
}

/// 搜索：画面相近的（哪条素材的哪一帧、第几秒）。按画面内容找的，不当成精确结果摆（PLAN 3C）
struct FrameHit: Identifiable, Hashable, Sendable {
  var id: String { "\(device ?? "")/\(asset.id)/\(Int(time * 10))" }
  var asset: Asset
  var source: LibrarySource
  /// 秒
  var time: Double
  /// 这一帧的小图（取到了才有；没取到先垫素材的封面）
  var thumb: String?
  /// 在哪台电脑上
  var device: String? = nil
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

/// 撤销 / 重做存的一份：剪辑方案本身（留下的段、按字幕删掉的句子、留白）
struct EditSnapshot: Hashable, Sendable {
  var spans: [EditSpan] = []
  var cut: [Double] = []
  var pad: Double = 0.3
}

/// 导出进行到哪（电脑上的经 RemoteHub 的事件，手机本地的是 AVFoundation 的进度）
struct ExportProgress: Hashable, Sendable {
  enum Phase: Hashable, Sendable {
    case running
    case done
    case failed(String)
    case cancelled
  }

  var phase: Phase = .running
  /// 0…1
  var fraction: Double = 0
  /// 做到第几段、共几段
  var step: Int?
  var steps: Int?
  /// 电脑上这次导出的任务编号（取消时用）；手机本地的没有
  var task: UInt64?
  /// 做完以后新素材的编号（「查看」跳过去）
  var assets: [Int64] = []
}

/// 正在做的剪辑（PLAN 3D：哪条素材的哪几段，存在素材库里，不动原文件）。放在会话里：开合、转向都不丢。
/// 方案的结构和桌面端同一份（`docs/DESIGN.md` 6.2）：`spans` 空着 = 还没标过，整条都在；按字幕删句子就是从 `spans` 里减
struct EditState: Hashable {
  /// 标出来要留的几段
  var spans: [EditSpan] = []
  /// 按字幕删掉的那几句（句子的开始秒）
  var cut: [Double] = []
  /// 留下的句子前后各多留几秒
  var pad: Double = 0.3
  /// 正在拖的那一段（时间轴上选中的）
  var activeSpan: Int?
  /// 逐句字幕上选中的几句
  var pickedCues: Set<Int> = []
  /// 已经删掉的几句（字幕的 id；跟着 `cut` 算出来的，演示数据直接填）
  var removedCues: Set<Int> = []
  /// 播放头（秒）
  var playhead: Double = 0
  /// 设计稿：摆出笔画的样子（划一道删掉这一句、圈住几句），正式版里是 Apple Pencil 或手指画的
  var demoInk = false
  /// 设计稿：Apple Pencil Pro 多出来的三样（捏一下出工具盘、悬停预览那一帧）
  var demoPencilPro = false

  // ---- 真数据 ----
  /// 这份方案是哪条素材的（「设备/素材编号」）。换了素材就重新读
  var key: String?
  /// 方案读到了（读到之前不存，免得拿空的把电脑上的盖掉）
  var loaded = false
  /// 读不到、存不进去时的一句话
  var problem: String?
  /// 关键帧（秒）。无损时段的起点吸到它上面；手机本地的素材不用（AVFoundation 直通导出自己处理）
  var keys: [Double] = []
  /// 无损（不重新编码）还是精确；拼成一条还是各自导出。手机本地的素材只有无损
  var lossless = true
  var join = true
  var undo: [EditSnapshot] = []
  var redo: [EditSnapshot] = []
  /// 时间轴现在看的是哪一段（秒）。`viewTo` 是 0 = 整条
  var viewFrom: Double = 0
  var viewTo: Double = 0
  var tool: InkTool = .auto
  /// Apple Pencil Pro 捏了一下：工具盘开着，开在笔尖旁边
  var paletteAt: CGPoint?
  var export: ExportProgress?

  var snapshot: EditSnapshot { EditSnapshot(spans: spans, cut: cut, pad: pad) }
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
  /// 电脑上的素材点了播放、还没放起来：正在问电脑能不能放、正在等它换封装、放不了（Engine/RemoteMedia.swift）
  var prep: StagePrep?
  /// 上面那个状态说的是哪一条
  var prepFor: AssetRef?
  /// 边下边播时的读取代理（播放器只弱引用它，这里拿着）
  @ObservationIgnored private var loader: AnyObject?
  /// 是不是正在放（剪辑页的播放键跟着换图标）
  var playing = false
  @ObservationIgnored private var observer: Any?
  @ObservationIgnored private var sizeWatch: NSKeyValueObservation?
  @ObservationIgnored private var rateWatch: NSKeyValueObservation?

  init() {
    player = AVPlayer()
    Creations.bump("播放器")
    rateWatch = player.observe(\.rate, options: [.new]) { [weak self] player, _ in
      let on = player.rate != 0
      Task { @MainActor in self?.playing = on }
    }
    observer = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 2), queue: .main) { [weak self] time in
      let s = time.seconds
      Task { @MainActor in
        guard let self, !self.still, s.isFinite else { return }
        self.position = s
      }
    }
  }

  /// 开始放这一条：这台设备上的文件（演示数据是一段演示片子）
  func play(_ ref: AssetRef, url: URL?, paused: Bool = false) {
    play(ref, item: ref.same(current) ? nil : url.map { AVPlayerItem(url: $0) }, paused: paused)
  }

  /// 开始放这一条。`item` 是这条素材（已经在放它时不用给）；`loader` 是电脑上的素材边下边播时的读取代理
  func play(_ ref: AssetRef, item: AVPlayerItem?, loader: AnyObject? = nil, paused: Bool = false) {
    if !ref.same(current) {
      self.loader = loader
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
    loader = nil
    prep = nil
    prepFor = nil
    sizeWatch = nil
    videoSize = nil
    current = nil
    position = 0
  }
}

/// 电脑上的素材点了播放以后、放起来之前
enum StagePrep: Hashable, Sendable {
  /// 正在问电脑这条能不能放
  case checking
  /// 电脑正在换成系统播放器能放的封装（0…1）
  case preparing(Double)
  /// 编码系统播放器不认，放不了。带的是哪一样不认（「画面的编码（VP9）」）
  case unplayable(String)
  /// 没放成（电脑离线了之类），一句话
  case failed(String)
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
