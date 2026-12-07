// 剪辑方案的真数据（PLAN 3D，结构和规则见 docs/DESIGN.md 6.2）。
// - 方案：电脑上的素材存在电脑的素材库里（RemoteHub.remoteEdlGet / remoteEdlSet），桌面端打开同一条素材看到的是同一份；
//   这台设备上的素材存在自己的素材库里（MobileCore.edlGet / edlSet）。改了就自动存（停手半秒以后），整份换掉：
//   手机和桌面端同时改同一条时后写的算数，不做合并。
// - 按字幕删句子、只留几句、恢复：换算只有核心库那一份（CaptaeKit 的 edlCutLines / edlKeepLines / edlRestoreLine），这里不另写。
// - 撤销、重做：每改一次存一份方案（最多 80 步），只在这次打开期间。
// - 导出：电脑上的素材交给电脑（无损 / 精确 × 拼成一条 / 各自导出），结果留在电脑的素材库里；
//   这台设备上的素材用 AVFoundation 直通导出（Edit/LocalExport.swift，只有无损），结果留在这台设备的素材库里。
import CaptaeKit
import SwiftUI

extension AppModel {
  /// 正在剪的是不是这一条
  func editing(_ ref: AssetRef) -> Bool { edit.key == key(ref) }

  /// 这条素材在这台设备上能不能导出：AVFoundation 直通导出只认 MP4 / MOV / M4V / M4A
  static func exportsLocally(_ a: Asset) -> Bool {
    ["mp4", "mov", "m4v", "m4a"].contains(URL(filePath: a.path).pathExtension.lowercased())
  }

  // MARK: 打开

  /// 进剪辑页：读方案、关键帧、逐句字幕。还是上次那一条就接着用（撤销的记录也在）
  func openEdit(_ ref: AssetRef) async {
    guard !isDemo else { return }
    let k = key(ref)
    if edit.key != k {
      editSaveTask?.cancel()
      // 上一条素材还在做的导出先放到一边：它做它的，进度和结果不写到这一条的底栏上。
      // 已经做完、没成的不留（和原来一样，换了素材那一条底栏就收了）
      if let old = edit.key, let e = edit.export, e.phase == .running { parkedExports[old] = e }
      edit = EditState(playhead: ref.same(stage.current) ? stage.position : 0, key: k)
      // 这一条自己之前的导出（做到一半去剪了别的）：拿回来接着显示
      edit.export = parkedExports.removeValue(forKey: k)
    }
    await loadCues(ref)
    guard !edit.loaded else { return }
    do {
      let e: MobileEdl
      if ref.source == .phone {
        guard let core else { return }
        e = try core.edlGet(id: ref.asset.id)
      } else {
        guard let hub, let device = deviceID(of: ref) else { return }
        e = try await hub.remoteEdlGet(device: device, id: ref.asset.id)
        // 无损时段的起点要落在关键帧上：整条的关键帧表要一次（电脑上有缓存）
        if ref.asset.kind == .video, can(.timeline, on: device), let keys = try? await hub.remoteKeyframes(device: device, id: ref.asset.id, from: nil, to: nil) {
          if edit.key == k { edit.keys = keys.keys }
        }
      }
      guard edit.key == k else { return }
      adopt(e)
      edit.loaded = true
      edit.problem = nil
    } catch {
      if edit.key == k { edit.problem = error.userMessage }
    }
  }

  private func adopt(_ e: MobileEdl) {
    edit.spans = e.segments.map { EditSpan(id: Int($0.id), start: $0.start, end: $0.end) }
    edit.cut = e.cut
    edit.pad = e.pad
    if let a = edit.activeSpan, !edit.spans.contains(where: { $0.id == a }) { edit.activeSpan = nil }
    syncRemovedCues()
  }

  private var currentEdl: MobileEdl {
    MobileEdl(segments: edit.spans.map { MobileSegment(id: UInt32(max(0, $0.id)), start: $0.start, end: $0.end) }, cut: edit.cut, pad: edit.pad)
  }

  /// 逐句列表里划掉哪几句：方案里记的是句子的开始秒，换成这份字幕里的编号
  func syncRemovedCues() {
    guard let k = edit.key, !isDemo else { return }
    let cut = edit.cut
    edit.removedCues = Set((cueSheets[k] ?? []).filter { c in cut.contains { abs($0 - c.start) < 0.0005 } }.map(\.id))
  }

  // MARK: 改

  /// 改一次方案：先记下改之前的样子（撤销用），改完自动存
  func editChange(_ ref: AssetRef, _ change: (inout EditState) -> Void) {
    guard edit.loaded || isDemo else { return }
    let before = edit.snapshot
    change(&edit)
    guard edit.snapshot != before else { return }
    edit.undo.append(before)
    if edit.undo.count > 80 { edit.undo.removeFirst(edit.undo.count - 80) }
    edit.redo = []
    syncRemovedCues()
    scheduleEditSave(ref)
  }

  func editUndo(_ ref: AssetRef) { step(ref, from: \.undo, to: \.redo) }
  func editRedo(_ ref: AssetRef) { step(ref, from: \.redo, to: \.undo) }

  private func step(_ ref: AssetRef, from: WritableKeyPath<EditState, [EditSnapshot]>, to: WritableKeyPath<EditState, [EditSnapshot]>) {
    guard let s = edit[keyPath: from].popLast() else { return }
    edit[keyPath: to].append(edit.snapshot)
    edit.spans = s.spans
    edit.cut = s.cut
    edit.pad = s.pad
    if let a = edit.activeSpan, !edit.spans.contains(where: { $0.id == a }) { edit.activeSpan = nil }
    edit.pickedCues = []
    syncRemovedCues()
    scheduleEditSave(ref)
  }

  /// 无损时起点吸到前面最近的关键帧（电脑上的视频才有关键帧表；这台设备上的直通导出不用吸）
  func snapStart(_ t: Double) -> Double {
    guard edit.lossless, !edit.keys.isEmpty else { return t }
    return edlSnapStart(keys: edit.keys, t: t)
  }

  /// 标出一段（时间轴上拖出来的、点「起点」「终点」标的）。最短 0.2 秒
  func addSpan(_ ref: AssetRef, from: Double, to: Double) {
    let total = ref.asset.duration ?? 0
    let a = snapStart(max(0, min(from, to)))
    let b = min(total > 0 ? total : .greatestFiniteMagnitude, max(from, to))
    guard b - a >= 0.2 else { return }
    editChange(ref) { e in
      let id = (e.spans.map(\.id).max() ?? 0) + 1
      e.spans.append(EditSpan(id: id, start: a, end: b))
      e.spans.sort { $0.start < $1.start }
      e.activeSpan = id
    }
  }

  /// 拖一段的两端。`settle` 是松手：这时才记一步撤销、才存
  func resizeSpan(_ ref: AssetRef, id: Int, start: Double? = nil, end: Double? = nil, from before: EditSnapshot? = nil) {
    guard let i = edit.spans.firstIndex(where: { $0.id == id }) else { return }
    let total = ref.asset.duration ?? .greatestFiniteMagnitude
    var s = edit.spans[i]
    if let start { s.start = max(0, min(snapStart(start), s.end - 0.2)) }
    if let end { s.end = min(total, max(end, s.start + 0.2)) }
    edit.spans[i] = s
    if let before, before != edit.snapshot {
      edit.undo.append(before)
      edit.redo = []
      scheduleEditSave(ref)
    }
  }

  func removeSpan(_ ref: AssetRef, id: Int) {
    editChange(ref) { e in
      e.spans.removeAll { $0.id == id }
      if e.activeSpan == id { e.activeSpan = nil }
    }
  }

  private func lines(_ ref: AssetRef) -> [MobileLine] {
    cues(for: ref).map { MobileLine(start: $0.start, end: $0.end) }
  }

  /// 删掉这几句（字幕的编号）：从留下的段里减去句子自己的时间
  func cutCues(_ ref: AssetRef, _ ids: Set<Int>) {
    let all = cues(for: ref)
    let starts = all.filter { ids.contains($0.id) && !edit.removedCues.contains($0.id) }.map(\.start)
    guard !starts.isEmpty, let d = ref.asset.duration else { return }
    let next = edlCutLines(duration: d, edl: currentEdl, linesToCut: starts, all: lines(ref))
    editChange(ref) { e in
      e.spans = next.segments.map { EditSpan(id: Int($0.id), start: $0.start, end: $0.end) }
      e.cut = next.cut
      e.pickedCues = []
      e.activeSpan = nil
    }
  }

  /// 只留这几句：每句前后各多留一点，其余的句子都算删掉
  func keepCues(_ ref: AssetRef, _ ids: Set<Int>) {
    let starts = cues(for: ref).filter { ids.contains($0.id) }.map(\.start)
    guard !starts.isEmpty, let d = ref.asset.duration else { return }
    let next = edlKeepLines(duration: d, edl: currentEdl, linesToKeep: starts, all: lines(ref))
    editChange(ref) { e in
      e.spans = next.segments.map { EditSpan(id: Int($0.id), start: $0.start, end: $0.end) }
      e.cut = next.cut
      e.pickedCues = []
      e.activeSpan = nil
    }
  }

  /// 恢复删掉的这几句
  func restoreCues(_ ref: AssetRef, _ ids: Set<Int>) {
    let picked = cues(for: ref).filter { ids.contains($0.id) && edit.removedCues.contains($0.id) }
    guard !picked.isEmpty, let d = ref.asset.duration else { return }
    var next = currentEdl
    for c in picked { next = edlRestoreLine(duration: d, edl: next, line: MobileLine(start: c.start, end: c.end)) }
    editChange(ref) { e in
      e.spans = next.segments.map { EditSpan(id: Int($0.id), start: $0.start, end: $0.end) }
      e.cut = next.cut
      e.pickedCues = []
      e.activeSpan = nil
    }
  }

  /// 留下来的一共多长：标了段就是各段加起来，没标过就是整条
  func keptSeconds(_ ref: AssetRef) -> Double {
    edit.spans.isEmpty ? (ref.asset.duration ?? 0) : edit.spans.reduce(0) { $0 + max(0, $1.end - $1.start) }
  }

  // MARK: 存

  private func scheduleEditSave(_ ref: AssetRef) {
    guard !isDemo else { return }
    editVersion += 1
    let version = editVersion
    editSaveTask?.cancel()
    editSaveTask = Task {
      // 停手半秒再存：拖一段、连着删几句只存最后一次
      try? await Task.sleep(for: .milliseconds(500))
      guard !Task.isCancelled else { return }
      await saveEdit(ref, version: version)
    }
  }

  /// 把现在的方案存回去。回来的是那边整理过的一份（终点收回片长之类）：这期间没再改就照它对齐
  @discardableResult
  func saveEdit(_ ref: AssetRef, version: Int? = nil) async -> Bool {
    guard edit.loaded, edit.key == key(ref) else { return false }
    let version = version ?? editVersion
    let plan = currentEdl
    do {
      let saved: MobileEdl
      if ref.source == .phone {
        guard let core else { return false }
        saved = try core.edlSet(id: ref.asset.id, edl: plan)
      } else {
        guard let hub, let device = deviceID(of: ref) else { return false }
        saved = try await hub.remoteEdlSet(device: device, id: ref.asset.id, edl: plan)
      }
      if version == editVersion, edit.key == key(ref) {
        if saved != plan { adopt(saved) }
        edit.problem = nil
      }
      return true
    } catch {
      if edit.key == key(ref) { edit.problem = String(localized: "剪辑方案没存上：\(error.userMessage)") }
      return false
    }
  }

  // MARK: 导出

  /// 这条素材的导出状态。导出是跟着素材走的（按 `key(_:)`）：正开着剪的那一条记在 `edit.export`，别的在 `parkedExports`
  func exportState(_ k: String) -> ExportProgress? {
    edit.key == k ? edit.export : parkedExports[k]
  }

  /// 写这条素材的导出状态。它导到一半、人已经去剪别的素材时，进度和结果写到放在一边的那一份上，
  /// 不写到正开着的那一条的底栏上（原来是不管开着的是谁都写 `edit.export`：A 导完，B 的底栏变成「导出好了」）
  func setExport(_ k: String, _ p: ExportProgress?) {
    if edit.key == k {
      edit.export = p
    } else if let p, p.phase != .cancelled {
      parkedExports[k] = p
    } else {
      parkedExports[k] = nil
    }
  }

  /// 导出。先把方案存好（电脑按存着的那一份导出），再开始
  func startExport(_ ref: AssetRef) {
    guard edit.export?.phase != .running, !edit.spans.isEmpty else { return }
    #if DEBUG
      if isDemo { return }
    #endif
    // 这次导出是哪条素材的：之后的进度、结果都按它写
    let k = key(ref)
    guard edit.key == k else { return }
    edit.export = ExportProgress()
    editSaveTask?.cancel()
    let (lossless, join) = (edit.lossless, edit.join)
    let spans = edit.spans
    exportTasks[k] = Task {
      defer { exportTasks[k] = nil }
      guard await saveEdit(ref) else {
        let why = edit.key == k ? edit.problem : nil
        setExport(k, ExportProgress(phase: .failed(why ?? String(localized: "剪辑方案没存上"))))
        return
      }
      if ref.source == .phone {
        await exportLocally(ref, key: k, spans: spans, join: join)
        return
      }
      guard let hub, let device = deviceID(of: ref) else {
        setExport(k, ExportProgress(phase: .failed(String(localized: "这次导出没有成功"))))
        return
      }
      do {
        let e = try await hub.remoteExport(device: device, id: ref.asset.id, lossless: lossless, join: join, only: nil)
        // 进度的事件可能先到了（已经记在 exports 里）：以新的为准
        var p = exportState(k) ?? ExportProgress()
        p.task = e.id
        setExport(k, p)
        applyExport((exports[device] ?? []).first { $0.id == e.id } ?? e)
      } catch is CancellationError {
        // 还没等到电脑回话就点了取消
        setExport(k, ExportProgress(phase: .cancelled))
      } catch {
        setExport(k, ExportProgress(phase: .failed(error.userMessage)))
      }
    }
  }

  /// 取消正在做的导出：电脑上的告诉电脑（写到一半的文件它会删）；这台设备上的停掉、删掉写了一半的
  func cancelEditExport(_ ref: AssetRef) {
    let k = key(ref)
    guard let p = exportState(k), p.phase == .running else { return }
    if let task = p.task, let device = deviceID(of: ref) {
      cancelExport(task, on: device)
    } else {
      exportTasks[k]?.cancel()
    }
  }

  /// 这台设备上的素材：AVFoundation 直通导出，结果放进这台设备的素材库、挂在原素材下面
  private func exportLocally(_ ref: AssetRef, key k: String, spans: [EditSpan], join: Bool) async {
    guard let core else {
      setExport(k, ExportProgress(phase: .failed(String(localized: "这次导出没有成功"))))
      return
    }
    let a = ref.asset
    do {
      let files = try await LocalExport.run(
        source: URL(filePath: a.path), spans: spans, join: join, into: LocalEngine.downloadsDir, title: a.title
      ) { [weak self] fraction, step in
        Task { @MainActor in
          guard let self, var p = self.exportState(k), p.phase == .running else { return }
          p.fraction = fraction
          p.step = step
          p.steps = join ? nil : spans.count
          self.setExport(k, p)
        }
      }
      var ids: [Int64] = []
      for (i, f) in files.enumerated() {
        let title = files.count > 1 ? String(localized: "\(a.title) 片段 \(i + 1)") : String(localized: "\(a.title)（剪辑）")
        let info = ImportInfo(
          title: title, kind: a.kind.rawValue, description: a.desc, sourceUrl: a.url, pageUrl: a.page, site: a.src, uploader: a.uploader, format: nil,
          width: nil, height: nil, duration: nil, tags: a.tags, thumbPath: nil, live: false, parentId: a.id, clip: true)
        ids.append(try core.importFile(path: f.path(percentEncoded: false), info: info).id)
      }
      setExport(k, ExportProgress(phase: .done, fraction: 1, assets: ids))
      reloadLibrary()
    } catch is CancellationError {
      setExport(k, ExportProgress(phase: .cancelled))
    } catch {
      if edit.key == k {
        edit.export = ExportProgress(phase: .failed(error.userMessage))
      } else {
        // 没成的时候人已经不在这条素材的剪辑页了：没有底栏可写，弹一句（电脑上的导出没成在下载页里看得到，不用弹）
        parkedExports[k] = nil
        notice = AppNotice(title: String(localized: "没能导出"), text: error.userMessage)
      }
    }
  }

  /// 导出好了点「查看」：回素材库，右格里看新的那一条
  func showExported(_ ref: AssetRef) {
    guard let id = edit.export?.assets.first else { return }
    let device = deviceID(of: ref)
    let found: Asset? =
      if ref.source == .phone {
        phoneAssets.first { $0.id == id } ?? (try? core?.asset(id: id)).flatMap { $0 }.map(Asset.init)
      } else {
        device.flatMap { shelves[$0]?.assets.first { $0.id == id } }
      }
    edit.export = nil
    libraryPath = []
    searchPath = []
    tab = .library
    if let found {
      librarySelection = AssetRef(asset: found, source: ref.source, device: device)
    } else if ref.source == .computer, let hub, let device {
      // 新的那一条还没到这一页里：向电脑要它
      Task {
        if let m = try? await hub.remoteAsset(device: device, id: id) {
          librarySelection = AssetRef(asset: asset(m, on: device), source: .computer, device: device)
        }
      }
    }
  }
}
