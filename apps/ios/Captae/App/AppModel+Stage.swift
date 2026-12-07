// AppModel 接 1.0 新加的那几样真数据（Rust 的 RemoteHub / MobileCore，crates/captae-mobile/REMOTE.md 第 13 节）：
// - 电脑会什么（`can(_:)`）：电脑端太旧时（0.5.0）对应的入口不出现，不是点了再报错
// - 播放：这台设备上的放文件；电脑上的先问能不能放，再经 RemoteHub 一段段取着放（Engine/RemoteMedia.swift）
// - 逐句字幕：电脑上的从电脑取，这台设备上的从自己的素材库取
// - 分类：电脑素材库的分类，按分类查
// - 搜索：电脑素材库的标题、台词（哪一句、第几秒）、画面相近的（电脑报了这项能力才有）
// - 导出的进度（RemoteEditListener）：剪辑页和下载页都看得到
// 剪辑方案本身在 AppModel+Edit.swift。
import AVFoundation
import CaptaeKit
import SwiftUI

/// RemoteHub 推来的 1.0 的事件
enum RemoteEditEvent: Sendable {
  case export(RemoteExport)
  case capabilities(String)
}

nonisolated final class RemoteEditEvents: RemoteEditListener {
  private let sink: @MainActor @Sendable (RemoteEditEvent) -> Void

  init(sink: @escaping @MainActor @Sendable (RemoteEditEvent) -> Void) {
    self.sink = sink
  }

  private func send(_ e: RemoteEditEvent) {
    let sink = sink
    DispatchQueue.main.async { MainActor.assumeIsolated { sink(e) } }
  }

  func onExport(export: RemoteExport) { send(.export(export)) }
  func onCapabilities(device: String) { send(.capabilities(device)) }
}

/// 搜索：电脑素材库里对得上的一条
struct RemoteHit: Hashable, Sendable {
  var asset: Asset
  var device: String
}

extension AppModel {
  // MARK: 哪条素材、在哪台设备上

  /// 这条素材在哪台电脑上（设备 id）；这台设备上的是 nil
  func deviceID(of ref: AssetRef) -> String? {
    ref.source == .computer ? (ref.device ?? computer?.id) : nil
  }

  /// 「设备/素材编号」：电脑上的和这台设备上的素材编号会重，字幕、剪辑方案都按它存
  func key(_ ref: AssetRef) -> String {
    "\(deviceID(of: ref) ?? "phone")/\(ref.asset.id)"
  }

  /// 那台电脑现在在不在线
  func online(_ ref: AssetRef) -> Bool {
    guard let id = deviceID(of: ref) else { return true }
    return computers.first { $0.id == id }?.online == true
  }

  // MARK: 电脑会什么

  /// 这台电脑会不会这件事（最近一次连上时问到的，离线时也答得出）。演示数据里都会
  func can(_ capability: Capability, on device: String?) -> Bool {
    _ = capsVersion
    if isDemo { return true }
    guard let hub, let device else { return false }
    return hub.hasCapability(device: device, capability: capability)
  }

  /// 现在看的那台电脑会不会
  func can(_ capability: Capability) -> Bool { can(capability, on: computer?.id) }

  /// 这条素材能不能剪：这台设备上的能（本机导出）；电脑上的要电脑会存剪辑方案
  func canEdit(_ ref: AssetRef) -> Bool {
    guard ref.asset.kind != .image else { return false }
    return ref.source == .phone || can(.edl, on: deviceID(of: ref))
  }

  func applyEdit(_ e: RemoteEditEvent) {
    switch e {
    case let .export(x):
      applyExport(x)
    case .capabilities:
      capsVersion += 1
      reloadCategories()
    }
  }

  // MARK: 播放

  /// 点了播放（或者点一句字幕、点搜索命中，`ref.seek` 是从第几秒开始）
  func play(_ ref: AssetRef, paused: Bool = false) {
    #if DEBUG
      if isDemo {
        stage.play(ref, url: Demo.clipURL, paused: paused)
        return
      }
    #endif
    if ref.source == .phone {
      guard FileManager.default.fileExists(atPath: ref.asset.path) else {
        // 素材库里有这一条、文件却不在了（在别处删掉了，或者换机、恢复备份以后路径对不上）：说一声，不是点了没反应。
        // `paused` 是剪辑页进来时顺手把片子装上（不是人点的播放，那一页每次回到屏幕上还会再装一次）：不弹
        if !paused { notice = AppNotice(title: String(localized: "没能播放"), text: String(localized: "文件已经不在了")) }
        return
      }
      playTask?.cancel()
      stage.prep = nil
      stage.prepFor = nil
      stage.play(ref, url: URL(filePath: ref.asset.path), paused: paused)
      return
    }
    // 已经在放这一条：只是跳到那一秒
    if ref.same(stage.current) {
      stage.play(ref, item: nil, paused: paused)
      return
    }
    guard let hub, let device = deviceID(of: ref) else { return }
    playTask?.cancel()
    stage.prepFor = ref
    stage.prep = .checking
    let id = ref.asset.id
    playTask = Task {
      do {
        var remuxed = false
        if can(.playable, on: device) {
          let p = try await hub.remotePlayable(device: device, id: id)
          switch p.mode {
          case .direct:
            break
          case .remux:
            // 电脑照搬成一份 MP4（不重新编码，一般几秒），好了再放
            remuxed = true
            while true {
              let s = try await hub.remotePrepare(device: device, id: id)
              try Task.checkCancellation()
              if s.ready { break }
              if ref.same(stage.prepFor) { stage.prep = .preparing(s.percent / 100) }
              try await Task.sleep(for: .milliseconds(500))
            }
          case .no:
            if ref.same(stage.prepFor) { stage.prep = .unplayable(Self.codecName(p)) }
            return
          }
        } else if !Self.playsByName(ref.asset.fmt) {
          // 旧的电脑端问不了编码：只有 MP4 / MOV 这几种按直接能放试
          if ref.same(stage.prepFor) { stage.prep = .unplayable(ref.asset.fmt) }
          return
        }
        try Task.checkCancellation()
        guard ref.same(stage.prepFor) else { return }
        let loader = RemoteMediaLoader(hub: hub, device: device, id: id, remuxed: remuxed, ext: ref.asset.fmt)
        let item = AVPlayerItem(asset: loader.makeAsset())
        stage.prep = nil
        stage.prepFor = nil
        stage.play(ref, item: item, loader: loader, paused: paused)
      } catch is CancellationError {
        // 换了别的素材
      } catch {
        if ref.same(stage.prepFor) { stage.prep = .failed(error.userMessage) }
      }
    }
  }

  /// 正在放的（或者正在准备放的）那一条，素材库和搜索两边都不看它了（换选了别的、窄屏上退回了网格）：停下来。
  /// 不然声音还在响，却没有哪里能让它停。开合、转向不换选中的那一条，不受影响
  func settleStage() {
    // 演示数据（设计稿截图）自己摆场面，不管
    guard !isDemo else { return }
    let shown = { (r: AssetRef?) in r != nil && (r!.same(self.librarySelection) || r!.same(self.searchSelection)) }
    if stage.prepFor != nil, !shown(stage.prepFor) {
      playTask?.cancel()
      stage.prep = nil
      stage.prepFor = nil
    }
    if stage.current != nil, !shown(stage.current) {
      playTask?.cancel()
      stage.stop()
    }
  }

  /// 系统播放器按扩展名多半能放的那几种（电脑端太旧、问不了编码时用）
  static func playsByName(_ fmt: String) -> Bool {
    ["MP4", "MOV", "M4V", "M4A", "MP3", "AAC", "WAV"].contains(fmt.uppercased())
  }

  /// 「画面的编码（VP9）」「声音的编码（OPUS）」
  private static func codecName(_ p: Playability) -> String {
    switch p.reason {
    case "video": String(localized: "画面的编码（\((p.video ?? "").uppercased())）")
    case "audio": String(localized: "声音的编码（\((p.audio ?? "").uppercased())）")
    default: p.container
    }
  }

  // MARK: 逐句字幕

  func cues(for ref: AssetRef) -> [Cue] { cueSheets[key(ref)] ?? [] }

  /// 读这条素材的逐句字幕（读过的不再读；没读成的下次再试）。没有字幕就是空的
  func loadCues(_ ref: AssetRef, force: Bool = false) async {
    guard !isDemo else { return }
    let k = key(ref)
    if cueSheets[k] != nil && !force { return }
    let sheet: CueSheet?
    if ref.source == .phone {
      sheet = try? core?.cues(id: ref.asset.id, lang: nil)
    } else if let hub, let device = deviceID(of: ref), can(.cues, on: device) {
      sheet = try? await hub.remoteCues(device: device, id: ref.asset.id, lang: nil)
    } else {
      sheet = nil
    }
    guard let sheet else { return }
    cueSheets[k] = sheet.cues.enumerated().map { Cue(id: $0.offset + 1, start: $0.element.start, end: $0.element.end, text: $0.element.text) }
    if edit.key == k { syncRemovedCues() }
  }

  // MARK: 分类

  /// 现在按哪个分类看：它在那台电脑上的编号
  var libraryCategoryID: Int64? {
    guard let name = libraryCategory, let c = computer else { return nil }
    return categoryLists[c.id]?.first { $0.name == name }?.id
  }

  /// 向现在看的那台电脑要一次分类（电脑不会分类、不在线就不要）
  func reloadCategories() {
    guard !isDemo else { return }
    guard let hub, let c = computer, can(.categories, on: c.id) else {
      categories = []
      libraryCategory = nil
      return
    }
    // 先摆上次要到的（离线时也看得到分类的名字）
    categories = (categoryLists[c.id] ?? []).map(\.name)
    guard c.online else { return }
    Task {
      guard let r = try? await hub.remoteCategories(device: c.id) else { return }
      categoryLists[c.id] = r.items
      guard c.id == computer?.id else { return }
      categories = r.items.map(\.name)
      if let sel = libraryCategory, !categories.contains(sel) { libraryCategory = nil }
      // 素材上的分类名跟着对一遍
      if var shelf = shelves[c.id] {
        for i in shelf.assets.indices { shelf.assets[i].category = categoryName(shelf.assets[i].categoryId, on: c.id) }
        shelves[c.id] = shelf
      }
    }
  }

  func categoryName(_ id: Int64?, on device: String) -> String? {
    guard let id else { return nil }
    return categoryLists[device]?.first { $0.id == id }?.name
  }

  /// 电脑上的一条素材 → 界面用的样子（带上分类的名字）
  func asset(_ m: MobileAsset, on device: String) -> Asset {
    var a = Asset(m)
    a.category = categoryName(m.categoryId, on: device)
    return a
  }

  // MARK: 搜索

  /// 搜电脑那一半：素材库的标题、台词、画面相近的。打字停一下再搜；电脑不在线、不会的那几样就没有
  func searchRemote(_ text: String) {
    searchTask?.cancel()
    guard !isDemo else { return }
    let q = text.trimmingCharacters(in: .whitespaces)
    guard !q.isEmpty, let hub else {
      cueHits = []
      frameHits = []
      remoteHits = []
      return
    }
    let targets = computers.filter(\.online)
    searchTask = Task {
      try? await Task.sleep(for: .milliseconds(250))
      guard !Task.isCancelled else { return }
      var hits: [RemoteHit] = []
      var cues: [CueHit] = []
      var frames: [FrameHit] = []
      for c in targets {
        if let page = try? await hub.remoteLibrary(device: c.id, query: LibraryQuery(kind: nil, search: q, limit: 30, offset: 0)) {
          hits += page.items.map { RemoteHit(asset: asset($0, on: c.id), device: c.id) }
        }
        if can(.cuesSearch, on: c.id), let r = try? await hub.remoteCuesSearch(device: c.id, query: q, kind: nil, per: 3) {
          for g in r.groups {
            let a = asset(g.asset, on: c.id)
            cues += g.lines.map {
              // 句子用开始的毫秒数认（同一条素材里不会重）
              CueHit(asset: a, source: .computer, cue: Cue(id: Int($0.start * 1000), start: $0.start, end: $0.end, text: $0.text), device: c.id)
            }
          }
        }
        if can(.framesSearch, on: c.id), let r = try? await hub.remoteFramesSearch(device: c.id, query: q, kind: nil) {
          for g in r.groups {
            let a = asset(g.asset, on: c.id)
            frames += g.hits.map { FrameHit(asset: a, source: .computer, time: $0.at, thumb: nil, device: c.id) }
          }
        }
        guard !Task.isCancelled else { return }
      }
      remoteHits = hits
      cueHits = cues
      frameHits = frames
      // 封面、画面命中的那一帧：一张张要，要到一张换上一张
      for (i, h) in hits.enumerated() where h.asset.thumb == nil && h.asset.kind != .audio {
        guard !Task.isCancelled, let path = try? await hub.remoteThumbnail(device: h.device, id: h.asset.id, refresh: false) else { continue }
        if remoteHits.indices.contains(i), remoteHits[i].asset.id == h.asset.id { remoteHits[i].asset.thumb = path }
      }
      for (i, f) in frames.enumerated() {
        guard !Task.isCancelled, let device = f.device, can(.timeline, on: device) else { continue }
        // 一秒一级里离这一帧最近的那张
        let path = try? await hub.remoteFrame(device: device, id: f.asset.id, version: UInt64(max(0, f.asset.bytes)), tierMs: 1000, index: UInt64(max(0, f.time)), cancel: nil)
        if let path, frameHits.indices.contains(i), frameHits[i].id == f.id { frameHits[i].thumb = path }
      }
    }
  }

  // MARK: 在电脑上导出的任务

  func applyExport(_ e: RemoteExport) {
    var list = exports[e.device] ?? []
    if let i = list.firstIndex(where: { $0.id == e.id }) { list[i] = e } else { list.insert(e, at: 0) }
    exports[e.device] = Array(list.prefix(20))
    rebuildItems(animated: false)
    // 这次导出是从哪条素材的剪辑页发起的：正开着的那一条，或者导到一半去剪了别的、放在一边的那一条。
    // 任务编号是各台电脑自己编的，连设备一起对（素材的键是「设备/素材编号」）
    let onDevice = { (k: String) in k.hasPrefix(e.device + "/") }
    let k = edit.key.flatMap { onDevice($0) && edit.export?.task == e.id ? $0 : nil } ?? parkedExports.first { onDevice($0.key) && $0.value.task == e.id }?.key
    if let k, var p = exportState(k) {
      p.fraction = e.percent / 100
      p.step = e.step.map(Int.init)
      p.steps = e.steps.map(Int.init)
      p.assets = e.assetIds
      switch e.state {
      case .running: p.phase = .running
      case .done: p.phase = .done
      case .cancelled: p.phase = .cancelled
      case .failed: p.phase = .failed(e.error ?? String(localized: "这次导出没有成功"))
      }
      setExport(k, p)
    }
    if e.state == .done, !e.assetIds.isEmpty { reloadComputerLibrary() }
  }

  /// 下载页里「正在电脑上导出」的那几行（在做的，和这次打开以来做完、没成的）
  func exportItems(of device: String) -> [DownloadItem] {
    (exports[device] ?? []).map { e in
      let state: JobState =
        switch e.state {
        case .running: .run
        case .done: .done
        case .failed, .cancelled: .failed
        }
      let fail = e.state == .failed ? Failure(code: .unknown, message: e.error ?? String(localized: "这次导出没有成功"), action: FailAction(rawValue: "none")) : nil
      // 编号挪到高位：和电脑上下载任务的编号不撞
      // 封面用原素材的（素材库这一页里有就有，没有就是空的底）
      let from = e.assetId.flatMap { id in shelves[device]?.assets.first { $0.id == id } }
      var job = Job(
        id: (JobID(1) << 61) + e.id, title: e.title, src: String(localized: "按剪辑方案导出"), url: "", eng: .ytDlp,
        fmt: String(localized: "按剪辑方案导出"), state: state, phase: e.state == .done ? .done : .merge, fail: fail,
        merge: e.percent, assetId: e.assetIds.first)
      job.thumb = from?.thumb
      job.audio = from?.kind == .audio
      return DownloadItem(job: job, placement: .computer, device: device, export: e.id)
    }.filter { $0.job.state != .failed || $0.job.fail != nil }
  }

  func cancelExport(_ task: UInt64, on device: String) {
    guard let hub else { return }
    Task {
      do {
        _ = try await hub.remoteExportCancel(device: device, task: task)
      } catch {
        notice = AppNotice(title: String(localized: "没能取消"), text: error.userMessage)
      }
    }
  }
}

extension ClipSection {
  /// 「1:30」「90」「1:02:03」→ 秒；空的、写得不对的是 nil
  static func seconds(_ text: String) -> Double? {
    let parts = text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "：", with: ":").split(separator: ":", omittingEmptySubsequences: false)
    guard !parts.isEmpty, parts.count <= 3 else { return nil }
    var total = 0.0
    for (i, p) in parts.enumerated() {
      guard let v = Double(p), v >= 0, v.isFinite, i == 0 || v < 60 else { return nil }
      total = total * 60 + v
    }
    return total
  }

  /// 起止时间 → 发给电脑的那一段。开头空着是从头，结尾空着是到最后；两头都空就是整条（nil）。写得不对时抛一句话
  func range() throws -> ClipRange? {
    let a = from.trimmingCharacters(in: .whitespaces), b = to.trimmingCharacters(in: .whitespaces)
    if a.isEmpty && b.isEmpty { return nil }
    let bad = MobileError.Failed(
      detail: MobileFailure(
        code: "bad_request", message: String(localized: "时间写成 1:30 这样，结束要晚于开始"), action: "none", raw: "", site: nil, reason: nil, brief: nil, startsAt: nil))
    guard let start = a.isEmpty ? 0 : Self.seconds(a) else { throw bad }
    let end = b.isEmpty ? nil : Self.seconds(b)
    if !b.isEmpty && end == nil { throw bad }
    if let end, end <= start { throw bad }
    return ClipRange(start: start, end: end)
  }
}
