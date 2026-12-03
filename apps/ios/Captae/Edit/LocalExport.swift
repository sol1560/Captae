// 这台设备上的素材按剪辑方案导出（PLAN 3B：手机本地的素材用 AVFoundation 直通导出做无损剪，不为它带 ffmpeg）。
// 直通（passthrough）：不重新编码，照搬原来的画面和声音，所以快、不掉画质。
// 段的起点不在关键帧上也没关系：AVFoundation 会把前面那个关键帧起的几帧一起带上、用编辑表标明从哪开始放，
// 放出来就是从标的那一帧开始（和电脑上「无损」从关键帧开始不一样，这里不用把起点吸到关键帧）。
// 只认 MP4 / MOV / M4V / M4A（直通导出写得了的封装）；精确（重新编码）那一档这台设备上没有，界面上不出现。
// 拼成一条：几段依次放进一个合成（AVMutableComposition）再导出；各自导出：每段按时间范围各导一个文件。
// 取消、出错时这一次写出来的文件一个不留。
import AVFoundation
import os

nonisolated enum LocalExportError: LocalizedError {
  case unsupported
  case failed

  var errorDescription: String? {
    switch self {
    case .unsupported: String(localized: "这种格式在这台设备上剪不了，可以发到电脑上剪")
    case .failed: String(localized: "没能导出")
    }
  }
}

nonisolated enum LocalExport {
  private static let log = Logger(subsystem: "app.captae.mobile", category: "export")

  /// 导出。`progress(整体进度 0…1, 第几段)` 在后台线程上调。回写出来的文件（拼成一条时一个，各自导出时一段一个）
  static func run(
    source: URL, spans: [EditSpan], join: Bool, into dir: URL, title: String, progress: @escaping @Sendable (Double, Int?) -> Void
  ) async throws -> [URL] {
    let ext = source.pathExtension.lowercased()
    let type: AVFileType
    switch ext {
    case "mp4", "m4v": type = .mp4
    case "mov": type = .mov
    case "m4a": type = .m4a
    default: throw LocalExportError.unsupported
    }
    guard !spans.isEmpty else { throw LocalExportError.failed }
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let asset = AVURLAsset(url: source)
    let total = try await asset.load(.duration)
    let range = { (s: EditSpan) -> CMTimeRange in
      let a = CMTimeMaximum(.zero, CMTime(seconds: s.start, preferredTimescale: 600))
      let b = CMTimeMinimum(total, CMTime(seconds: s.end, preferredTimescale: 600))
      return CMTimeRange(start: a, end: CMTimeMaximum(a, b))
    }
    let safe = String(title.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").prefix(80))
    var made: [URL] = []
    do {
      if join || spans.count == 1 {
        let comp = AVMutableComposition()
        for track in try await asset.load(.tracks) where track.mediaType == .video || track.mediaType == .audio {
          guard let t = comp.addMutableTrack(withMediaType: track.mediaType, preferredTrackID: kCMPersistentTrackID_Invalid) else { continue }
          if track.mediaType == .video { t.preferredTransform = try await track.load(.preferredTransform) }
          var at = CMTime.zero
          for s in spans {
            let r = range(s)
            try t.insertTimeRange(r, of: track, at: at)
            at = at + r.duration
          }
        }
        let out = unique(dir, safe + String(localized: "（剪辑）"), ext)
        made.append(out)
        try await export(comp, to: out, as: type, range: nil) { progress($0, nil) }
      } else {
        let n = Double(spans.count)
        for (i, s) in spans.enumerated() {
          let out = unique(dir, "\(safe) \(String(localized: "片段")) \(i + 1)", ext)
          made.append(out)
          try await export(asset, to: out, as: type, range: range(s)) { progress((Double(i) + $0) / n, i + 1) }
        }
      }
      // 核对一下写出来的有多长（验收看日志）
      var secs: [Double] = []
      for u in made { secs.append(try await AVURLAsset(url: u).load(.duration).seconds) }
      let want = spans.reduce(0) { $0 + ($1.end - $1.start) }
      log.info("本机导出好了：\(made.count, privacy: .public) 个文件，各 \(secs.map { String(format: "%.2f", $0) }.joined(separator: " / "), privacy: .public) 秒，标的一共 \(String(format: "%.2f", want), privacy: .public) 秒")
      return made
    } catch {
      for u in made { try? FileManager.default.removeItem(at: u) }
      log.info("本机导出没做完，写了一半的删掉了：\(error.localizedDescription, privacy: .public)")
      throw error
    }
  }

  private static func export(_ asset: AVAsset, to out: URL, as type: AVFileType, range: CMTimeRange?, progress: @escaping @Sendable (Double) -> Void) async throws {
    guard let session = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetPassthrough) else { throw LocalExportError.unsupported }
    if let range { session.timeRange = range }
    // 一边导一边看进度。导出的会话系统没标成能跨任务用（它的进度本来就是给别的任务看的），装进盒子带过去
    let box = SessionBox(session: session)
    let watch = Task {
      for await state in box.session.states(updateInterval: 0.2) {
        if case let .exporting(p) = state { progress(p.fractionCompleted) }
      }
    }
    defer { watch.cancel() }
    // 任务被取消时这个调用自己停下、抛取消
    try await box.session.export(to: out, as: type)
    progress(1)
  }

  private struct SessionBox: @unchecked Sendable {
    let session: AVAssetExportSession
  }

  /// 不和已有的文件重名：重了就在后面加「 2」「 3」
  private static func unique(_ dir: URL, _ name: String, _ ext: String) -> URL {
    var k = 1
    while true {
      let u = dir.appending(path: (k == 1 ? name : "\(name) \(k)") + "." + ext)
      if !FileManager.default.fileExists(atPath: u.path(percentEncoded: false)) { return u }
      k += 1
    }
  }
}
