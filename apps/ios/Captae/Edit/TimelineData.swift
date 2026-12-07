// 时间轴的小图和波形从哪来（PLAN 3D：胶片条和波形按缩放分级、按需生成）。
// 电脑上的素材：向电脑要（RemoteHub.remoteFrame / remoteWaveform）。小图电脑上有缓存，手机上也缓存一份；滚走了的那一张取消掉。
// 这台设备上的素材：小图用 AVAssetImageGenerator 取，波形把整条声音解一遍算成每秒 50 个峰值存在内存里，要哪一段从里面取。
// 分级和格子用的是和电脑端同一套（CaptaeKit 的 framePlan）：同一级里左右挪、放大缩小，取过的都用得上。
import AVFoundation
import CaptaeKit
import UIKit

enum TimelineData {
  private static let images: NSCache<NSString, UIImage> = {
    let c = NSCache<NSString, UIImage>()
    c.countLimit = 400
    return c
  }()

  /// 一张小图。取消了、片尾以后没有画面、没取到都是 nil
  static func frame(_ model: AppModel, _ ref: AssetRef, tierMs: UInt64, slot: FrameSlot, cancel: CancelToken) async -> UIImage? {
    let key = "\(model.key(ref))/\(tierMs)/\(slot.index)" as NSString
    if let hit = images.object(forKey: key) { return hit }
    var image: UIImage?
    if ref.source == .phone {
      image = await LocalFrames.image(path: ref.asset.path, at: slot.time, coarse: tierMs >= 10_000)
    } else if let hub = model.hub, let device = model.deviceID(of: ref), model.can(.timeline, on: device) {
      let path = try? await hub.remoteFrame(device: device, id: ref.asset.id, version: UInt64(max(0, ref.asset.bytes)), tierMs: tierMs, index: slot.index, cancel: cancel)
      image = path.flatMap { $0 }.flatMap { UIImage(contentsOfFile: $0) }
    }
    if let image, !cancel.isCancelled() { images.setObject(image, forKey: key) }
    return image
  }

  /// `[from, to]` 这一段的 `count` 个 0…1 的峰值。没有声音、没取到是空的
  static func wave(_ model: AppModel, _ ref: AssetRef, count: Int, from: Double, to: Double) async -> [Float] {
    if ref.source == .phone {
      return await LocalWave.shared.window(path: ref.asset.path, from: from, to: to, count: count)
    }
    guard let hub = model.hub, let device = model.deviceID(of: ref), model.can(.timeline, on: device) else { return [] }
    return (try? await hub.remoteWaveform(device: device, id: ref.asset.id, count: UInt32(max(8, count)), from: from, to: to)) ?? []
  }
}

/// 这台设备上的视频取一帧
nonisolated enum LocalFrames {
  static func image(path: String, at time: Double, coarse: Bool) async -> UIImage? {
    let gen = AVAssetImageGenerator(asset: AVURLAsset(url: URL(filePath: path)))
    gen.appliesPreferredTrackTransform = true
    gen.maximumSize = CGSize(width: 320, height: 180)
    // 隔得远的级直接拿附近的关键帧（快）；再细的要准一点，不然相邻几张是同一帧
    let slack = CMTime(seconds: coarse ? 5 : 0.15, preferredTimescale: 600)
    gen.requestedTimeToleranceBefore = slack
    gen.requestedTimeToleranceAfter = slack
    guard let cg = try? await gen.image(at: CMTime(seconds: time, preferredTimescale: 600)).image else { return nil }
    return UIImage(cgImage: cg)
  }
}

/// 这台设备上的素材的波形：整条声音解一遍（8 kHz 单声道），算成每秒 50 个峰值，按文件记在内存里
actor LocalWave {
  static let shared = LocalWave()
  private static let rate = 50
  private var peaks: [String: [UInt8]] = [:]
  private var running: [String: Task<[UInt8], Never>] = [:]

  func window(path: String, from: Double, to: Double, count: Int) async -> [Float] {
    let all = await load(path)
    guard !all.isEmpty, count > 0, to > from else { return [] }
    let top = Float(all.max() ?? 1)
    guard top > 0 else { return Array(repeating: 0, count: count) }
    let (a, span) = (from * Double(Self.rate), (to - from) * Double(Self.rate))
    return (0..<count).map { i in
      let lo = Int(a + span * Double(i) / Double(count))
      let hi = max(lo + 1, Int(a + span * Double(i + 1) / Double(count)))
      guard lo < all.count else { return 0 }
      return Float(all[lo..<min(hi, all.count)].max() ?? 0) / top
    }
  }

  private func load(_ path: String) async -> [UInt8] {
    if let hit = peaks[path] { return hit }
    if let t = running[path] { return await t.value }
    let t = Task.detached(priority: .utility) { await Self.decode(path) }
    running[path] = t
    let v = await t.value
    running[path] = nil
    peaks[path] = v
    if peaks.count > 6, let old = peaks.keys.first(where: { $0 != path }) { peaks[old] = nil }
    return v
  }

  private static func decode(_ path: String) async -> [UInt8] {
    let asset = AVURLAsset(url: URL(filePath: path))
    guard let track = try? await asset.loadTracks(withMediaType: .audio).first, let reader = try? AVAssetReader(asset: asset) else { return [] }
    let hz = 8000
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [
        AVFormatIDKey: kAudioFormatLinearPCM, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
        AVLinearPCMIsNonInterleaved: false, AVSampleRateKey: hz, AVNumberOfChannelsKey: 1,
      ])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { return [] }
    reader.add(output)
    guard reader.startReading() else { return [] }
    let per = hz / rate
    var out: [UInt8] = []
    var peak: Int32 = 0
    var n = 0
    while let buf = output.copyNextSampleBuffer() {
      if Task.isCancelled { break }
      // 没带数据的块（只是个标记）、不满一个采样（2 字节）的块：跳过，接着读下一块。
      // 原来是遇到它就当读完了（后半条没有波形），不满 2 字节的还会在下面取地址时崩
      guard let block = CMSampleBufferGetDataBuffer(buf) else { continue }
      let count = CMBlockBufferGetDataLength(block) / 2
      guard count > 0 else { continue }
      var data = [Int16](repeating: 0, count: count)
      // 照整数个采样拷：块长是单数时最后那半个不要（照原长拷会写出数组一个字节）
      let ok = data.withUnsafeMutableBytes { raw in
        raw.baseAddress.map { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: count * 2, destination: $0) } ?? kCMBlockBufferBadPointerParameterErr
      }
      guard ok == kCMBlockBufferNoErr else { break }
      for s in data {
        peak = max(peak, abs(Int32(s)))
        n += 1
        if n == per {
          out.append(UInt8(min(255, peak >> 7)))
          peak = 0
          n = 0
        }
      }
      if Task.isCancelled { break }
    }
    return out
  }
}
