// 电脑上的素材边下边播（PLAN 3B「大屏上的预览和剪辑从哪来」）。
// 系统播放器自己去连电脑行不通：电脑端是自签证书（手机按配对时的指纹钉死）、每个请求要带设备令牌，这两样 AVPlayer 的网络加载都给不了。
// 所以用 `AVAssetResourceLoader`：播放器要哪一段，这里就经 Rust 的 RemoteHub 取哪一段（`remoteMediaRange`，带 Range），
// 令牌和钉证书都在 Rust 那头，地址不交给播放器。拖进度条就是播放器换一段要，和直接读文件一样。
// 放不了原样的封装（MKV 里的 H.264 加 AAC）时取的是电脑上换好封装的那一份（`remuxed`），做法一样。
// 自定义的地址只是让播放器走到这个代理，不是真的网络地址：`captae-media://file/<素材编号>.<扩展名>`。
import AVFoundation
import CaptaeKit
import UniformTypeIdentifiers

/// 没法标成 Sendable 的系统对象装进盒子带进任务（读取请求只在这一个任务里用）
nonisolated private final class RequestBox: @unchecked Sendable {
  let request: AVAssetResourceLoadingRequest
  init(_ request: AVAssetResourceLoadingRequest) { self.request = request }
}

nonisolated final class RemoteMediaLoader: NSObject, AVAssetResourceLoaderDelegate, @unchecked Sendable {
  static let scheme = "captae-media"

  private let hub: RemoteHub
  private let device: String
  private let id: Int64
  private let remuxed: Bool
  /// 系统认的类型标识（public.mpeg-4 这种）
  private let type: String
  private let ext: String
  private let queue = DispatchQueue(label: "app.captae.mobile.media")
  private let lock = NSLock()
  private var tasks: [ObjectIdentifier: Task<Void, Never>] = [:]
  private var total: UInt64 = 0

  /// `ext`：文件的扩展名（mp4 / mov / m4a……）；取换好封装的那一份时一律是 mp4
  init(hub: RemoteHub, device: String, id: Int64, remuxed: Bool, ext: String) {
    self.hub = hub
    self.device = device
    self.id = id
    self.remuxed = remuxed
    let e = remuxed ? "mp4" : ext.lowercased()
    self.ext = e.isEmpty ? "mp4" : e
    self.type = UTType(filenameExtension: self.ext)?.identifier ?? UTType.mpeg4Movie.identifier
  }

  /// 给播放器的素材。读取代理是弱引用，这个对象要有人拿着（StageSession 拿着）
  func makeAsset() -> AVURLAsset {
    let url = URL(string: "\(Self.scheme)://\(remuxed ? "stream" : "file")/\(id).\(ext)") ?? URL(filePath: "/")
    let asset = AVURLAsset(url: url)
    asset.resourceLoader.setDelegate(self, queue: queue)
    return asset
  }

  func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
    let box = RequestBox(request)
    let task = Task { await self.serve(box) }
    lock.withLock { tasks[ObjectIdentifier(request)] = task }
    return true
  }

  func resourceLoader(_ loader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
    let task = lock.withLock { tasks.removeValue(forKey: ObjectIdentifier(request)) }
    task?.cancel()
  }

  /// 播放器的一次读取：先答文件多大、是什么类型，再一块一块给数据
  private func serve(_ box: RequestBox) async {
    let request = box.request
    defer { lock.withLock { _ = tasks.removeValue(forKey: ObjectIdentifier(request)) } }
    do {
      if let info = request.contentInformationRequest {
        let head = try await hub.remoteMediaRange(device: device, id: id, remuxed: remuxed, start: 0, length: 2)
        info.contentType = type
        info.contentLength = Int64(head.total)
        info.isByteRangeAccessSupported = true
        lock.withLock { total = head.total }
      }
      if let data = request.dataRequest {
        var offset = UInt64(max(0, data.currentOffset))
        let known = lock.withLock { total }
        var end: UInt64 = data.requestsAllDataToEndOfResource ? (known > 0 ? known : .max) : UInt64(max(0, data.requestedOffset)) + UInt64(max(0, data.requestedLength))
        // 头一块小一点（播放器先要文件头，早点给它），后面一块 1 MB
        var size: UInt64 = 256 * 1024
        while offset < end {
          try Task.checkCancellation()
          if request.isCancelled { return }
          let want = UInt32(min(size, end - offset))
          let chunk = try await hub.remoteMediaRange(device: device, id: id, remuxed: remuxed, start: offset, length: want)
          if chunk.data.isEmpty { break }
          end = min(end, chunk.total)
          if request.isCancelled { return }
          data.respond(with: chunk.data)
          offset += UInt64(chunk.data.count)
          size = 1024 * 1024
        }
      }
      if !request.isCancelled && !request.isFinished { request.finishLoading() }
    } catch is CancellationError {
      // 播放器不要这一段了（拖走了、换了素材）
    } catch {
      if !request.isCancelled && !request.isFinished { request.finishLoading(with: error) }
    }
  }
}
