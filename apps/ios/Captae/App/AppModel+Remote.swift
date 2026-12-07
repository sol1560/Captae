// AppModel 接遥控电脑（Rust 的 RemoteHub，crates/captae-mobile/REMOTE.md）：
// - 设备：`devices()` → 设备菜单、管理电脑；最近用过的那台排在前面（发到电脑默认发给它）
// - 发现：NWBrowser 找到的 `_captae._tcp` 交给 `discovered` / `lost`
// - 配对：扫码 `pairQr`（扫到先 `parsePairLink` 问一句）、6 位数 `pairCode`；令牌在钥匙串（KeychainStore）
// - 下载页：电脑上的任务（事件 onJob / onRemoved / onResync）+「等电脑上线」（`pending()`），按电脑分组；操作走 `remoteAction` 这些
// - 发到电脑：`send`（离线自动进等电脑上线）；分享扩展存下的、上架版只能在电脑上下的，也在 App 里走 `send`
// - 素材库：`mergedLibrary`（全部设备）/ `remoteLibrary`（某一台）；封面 `remoteThumbnail`
// - 存到手机：`saveToPhone` → onSave 进度 → 下完存相册 /「文件」（SaveService）
// 回调在 Rust 的后台线程上，RemoteEvents 转到主线程（和本机的 CoreEvents 一样）。
import CaptaeKit
import SwiftUI
import UIKit
import os

/// RemoteHub 推来的事件
enum RemoteEvent: Sendable {
  case job(DeviceJob)
  case removed(device: String, id: UInt64)
  case finished(device: String)
  case library(device: String)
  case resync(device: String)
  case device(MobileDevice)
  case devices
  case pending
  case pendingSent(task: PendingTask, job: DeviceJob)
  case save(CaptaeKit.SaveProgress)
  /// App 重开以后，上次没存完的「存到手机」记录（Rust 存盘的，会自动接着下）
  case savesRestored([CaptaeKit.SaveProgress])
}

nonisolated final class RemoteEvents: RemoteListener {
  private let sink: @MainActor @Sendable (RemoteEvent) -> Void

  init(sink: @escaping @MainActor @Sendable (RemoteEvent) -> Void) {
    self.sink = sink
  }

  private func send(_ e: RemoteEvent) {
    let sink = sink
    DispatchQueue.main.async { MainActor.assumeIsolated { sink(e) } }
  }

  func onJob(job: DeviceJob) { send(.job(job)) }
  func onRemoved(device: String, id: UInt64) { send(.removed(device: device, id: id)) }
  func onFinished(device: String, id: UInt64, title: String, assetId: Int64?) { send(.finished(device: device)) }
  func onLibrary(device: String) { send(.library(device: device)) }
  func onResync(device: String) { send(.resync(device: device)) }
  func onDevice(device: MobileDevice) { send(.device(device)) }
  func onDevices() { send(.devices) }
  func onPending() { send(.pending) }
  func onPendingSent(task: PendingTask, job: DeviceJob) { send(.pendingSent(task: task, job: job)) }
  func onSave(save: CaptaeKit.SaveProgress) { send(.save(save)) }
  func onSavesRestored(saves: [CaptaeKit.SaveProgress]) { send(.savesRestored(saves)) }
}

extension Computer {
  init(_ d: MobileDevice, version: String = "") {
    self.init(
      id: d.id, name: d.name, online: d.status == .online, version: version, running: Int(d.running),
      lastSeen: d.lastSeen.map { Fmt.when(Date(timeIntervalSince1970: Double($0) / 1000)) } ?? "",
      needsPairing: d.status == .revoked || d.status == .needsPairing, connecting: d.status == .connecting,
      // 自己部署的服务器（扫它网页上的二维码配的）和电脑并列，图标和几句说明不一样
      kind: d.server ? .server : .computer)
  }
}

extension AppModel {
  private static let remoteLog = Logger(subsystem: "app.captae.mobile", category: "remote")

  // MARK: 打开

  func startRemote() {
    guard let core, hub == nil else { return }
    do {
      let hub = try RemoteHub(
        core: core, options: RemoteOptions(phoneName: phoneName, cacheDir: URL.cachesDirectory.path(percentEncoded: false)),
        secure: KeychainStore())
      self.hub = hub
      hub.setListener(listener: RemoteEvents { [weak self] e in self?.applyRemote(e) })
      // 1.0 加的事件：导出的进度、电脑会什么变了
      hub.setEditListener(listener: RemoteEditEvents { [weak self] e in self?.applyEdit(e) })
    } catch {
      Self.remoteLog.error("打开遥控电脑失败：\(error.userMessage, privacy: .public)")
      return
    }
    browser.onFound = { [weak self] s in
      guard let self, let hub = self.hub else { return }
      _ = hub.discovered(service: s)
      self.nearby = hub.nearby()
    }
    browser.onLost = { [weak self] name in
      self?.hub?.lost(name: name)
      self?.nearby = self?.hub?.nearby() ?? []
    }
    reloadDevices()
    reloadSavedToPhone()
    // 配对过电脑：默认看「全部设备」（BRIEF 2.1）
    scope = computers.isEmpty ? .phone : .all
    reloadRemoteJobs()
  }

  /// 前台：连上所有电脑、开始找；后台：全部断开（iOS 在后台不找电脑）
  func setRemoteActive(_ on: Bool) {
    hub?.setActive(active: on)
    if on { browser.start() } else { browser.stop() }
  }

  // MARK: 事件

  func applyRemote(_ e: RemoteEvent) {
    switch e {
    case let .job(dj):
      let isNew = remoteJobs[dj.device]?[dj.job.id] == nil
      remoteJobs[dj.device, default: [:]][dj.job.id] = Job(dj.job)
      rebuildItems(animated: isNew)
    case let .removed(device, id):
      remoteJobs[device]?[id] = nil
      rebuildItems(animated: true)
    case let .finished(device), let .library(device):
      if shelves[device] != nil || computer?.id == device { reloadComputerLibrary() }
    case .resync:
      reloadRemoteJobs()
    case .device, .devices:
      reloadDevices()
    case .pending:
      reloadRemoteJobs()
    case let .pendingSent(_, job):
      remoteJobs[job.device, default: [:]][job.job.id] = Job(job.job)
      reloadRemoteJobs()
    case let .save(p):
      applySave(p)
    case let .savesRestored(list):
      for p in list { applySave(p) }
    }
  }

  func reloadDevices() {
    guard let hub else { return }
    let list = hub.devices().filter { !$0.local }
    // 最近用过的排前面：没选过电脑时，「发到…」默认发给它（REMOTE.md 第 4 节）
    let sorted = list.sorted { ($0.lastUsed ?? 0, $0.pairedAt ?? 0) > ($1.lastUsed ?? 0, $1.pairedAt ?? 0) }
    computers = sorted.map { Computer($0, version: hub.computerVersion(device: $0.id)) }
    if let id = computerID, !computers.contains(where: { $0.id == id }) { computerID = nil }
    // 电脑的版本、会什么可能跟着变了（刚连上问到的）：界面上按能力出的入口跟着刷新
    capsVersion += 1
    nearby = hub.nearby()
    if computers.isEmpty { scope = .phone }
    // 分享扩展要知道发到哪台（它不开 RemoteHub，见 CaptaeShare/ShareRoot.swift）
    SharedStore.defaults.set(computer?.name, forKey: SharedStore.computerNameKey)
    // 哪台在线变了，「正在下几个」跟着变（离线那台的任务不算在下）：实时活动跟着更新或者结束
    updateLive()
  }

  /// 电脑上的任务和等它上线的，整份重新拿（不联网，RemoteHub 存着最近一次收到的）
  func reloadRemoteJobs() {
    guard let hub else { return }
    var jobs: [String: [JobID: Job]] = [:]
    var pend: [String: [PendingTask]] = [:]
    for g in hub.mergedJobs(device: nil, search: nil) where !g.device.local {
      jobs[g.device.id] = Dictionary(g.jobs.map { ($0.job.id, Job($0.job)) }, uniquingKeysWith: { $1 })
      pend[g.device.id] = g.pending
    }
    remoteJobs = jobs
    pendingTasks = pend
    rebuildItems(animated: true)
  }

  /// 下载页里电脑那几组的行：电脑上的任务（新的在上面）+ 等它上线的
  func remoteItems() -> [DownloadItem] {
    var list: [DownloadItem] = []
    for c in computers {
      // 在这台电脑上按剪辑方案导出的（看得到进度、能取消）
      list += exportItems(of: c.id)
      for p in (pendingTasks[c.id] ?? []).reversed() {
        let section = p.section.map { String(localized: "只下 \(Fmt.clock($0.start))–\($0.end.map { Fmt.clock($0) } ?? String(localized: "结尾"))") }
        let job = Job(
          id: p.id, title: p.title ?? Self.shortLink(p.url), src: Self.shortLink(p.url), url: p.url, eng: .ytDlp,
          fmt: [p.format, p.quality, section].compactMap { $0 }.joined(separator: " · "), audio: p.audioOnly, state: .queue, phase: .probe,
          fail: p.error.map(Failure.init))
        list.append(DownloadItem(job: job, placement: .computer, hold: .waitingComputer, device: c.id))
      }
      for job in (remoteJobs[c.id] ?? [:]).values.sorted(by: { $0.id > $1.id }) {
        list.append(DownloadItem(job: job, placement: .computer, device: c.id))
      }
    }
    return list
  }

  /// 显示用的链接：主机 + 路径 + 查询（去掉协议和 www）
  static func shortLink(_ url: String) -> String {
    guard let u = URL(string: url) else { return url }
    return Site.host(url) + u.path + (u.query.map { "?" + $0 } ?? "")
  }

  // MARK: 配对

  /// 扫到的内容：是 Captae 的配对二维码就先问一句「要连这台电脑吗」；不是就说清楚
  func scanned(_ text: String) {
    guard let hub else { return }
    if let info = hub.parsePairLink(text: text) {
      pairLink = info
      pairLinkText = text
    } else {
      notice = AppNotice(title: String(localized: "这不是 Captae 的配对二维码"), text: String(localized: "在电脑上打开 Captae › 设置 › 手机，或者在服务器的网页上打开 设置 › 手机，扫那里的二维码"))
    }
  }

  /// 确认连扫到的那台
  func pairScanned() async {
    guard let hub, let text = pairLinkText else { return }
    pairingBusy = true
    defer { pairingBusy = false }
    do {
      let d = try await hub.pairQr(text: text)
      paired(d)
    } catch {
      notice = AppNotice(title: String(localized: "没能配对"), text: error.userMessage)
    }
    pairLink = nil
    pairLinkText = nil
  }

  /// 6 位数配对：配「管理电脑」里点的那台，没点过就配附近找到的第一台。成功返回 nil，失败返回给人看的原因
  func pairCode(_ digits: String) async -> String? {
    guard let hub else { return String(localized: "这个版本还不能连电脑") }
    guard let target = pairTarget ?? nearby.first, let host = target.hosts.first else {
      return String(localized: "还没在同一个 Wi-Fi 里找到电脑。先在电脑上打开「让手机连接这台电脑」")
    }
    pairingBusy = true
    defer { pairingBusy = false }
    do {
      let d = try await hub.pairCode(host: host, port: target.port, digits: digits)
      paired(d)
      return nil
    } catch {
      return error.userMessage
    }
  }

  private func paired(_ d: MobileDevice) {
    reloadDevices()
    computerID = d.id
    scope = .all
    pairing = nil
    managePath = []
    reloadRemoteJobs()
    reloadComputerLibrary()
    // 没配对时存下的（分享进来的、只能在电脑上下的）现在发过去
    sendOutboxToComputer()
    notice = AppNotice(
      title: named(d.name) { String(localized: "连上了\($0)") },
      text: d.server
        ? String(localized: "以后打开 Captae 会自动连上，在哪都行。链接可以直接发给这台服务器下")
        : String(localized: "以后打开 Captae 会自动连上。链接可以直接发给这台电脑下"))
  }

  /// 删掉一台电脑（断开、删令牌、去掉等它上线的任务）
  func removeComputer(_ id: String) {
    do {
      try hub?.remove(id: id)
      managePath = []
      shelves[id] = nil
      reloadDevices()
      reloadRemoteJobs()
    } catch {
      notice = AppNotice(title: String(localized: "没能完成"), text: error.userMessage)
    }
  }

  // MARK: 发到电脑

  /// 发到电脑：在线就发，离线进「等电脑上线」（RemoteHub 自己处理）。没配对时返回 false（调用的存进待发列表）
  @discardableResult
  func sendToComputer(url: String, title: String? = nil, quality: String?, format: String? = nil, audioOnly: Bool, section: ClipRange? = nil) async throws -> Bool {
    guard let hub, let c = computer else { return false }
    let r = try await hub.send(
      device: c.id, options: SendOptions(url: url, quality: quality, format: format, audioOnly: audioOnly, preset: nil, title: title, section: section))
    if case let .sent(job) = r {
      remoteJobs[c.id, default: [:]][job.id] = Job(job)
    }
    reloadRemoteJobs()
    return true
  }

  /// 这台手机上的一条素材是从哪个链接下的（来源页优先，没有就用文件自己的地址）。本机导入的、没有来源的是 nil
  static func sourceLink(of asset: Asset) -> String? {
    [asset.page, asset.url].first { $0.hasPrefix("http://") || $0.hasPrefix("https://") }
  }

  /// 本机素材的「发到电脑」出不出：有来源链接才出（演示数据照旧都出）
  func canSendToComputer(_ asset: Asset) -> Bool { isDemo || Self.sourceLink(of: asset) != nil }

  /// 本机素材的「发到电脑」：配对过就把来源链接发给现在选的那台，让它自己下一份（和输入卡发到电脑是同一条路，
  /// 离线时进「等电脑上线」）；没配对才打开配对页。发出去以后说一声发给了谁
  func sendAssetToComputer(_ asset: Asset) {
    guard let c = computer, hub != nil, let link = Self.sourceLink(of: asset) else {
      openPairing()
      return
    }
    // 上一次点的还没回来：不再发一份
    guard sendingAssets.insert(asset.id).inserted else { return }
    Task {
      defer { sendingAssets.remove(asset.id) }
      do {
        guard try await sendToComputer(url: link, title: asset.title, quality: nil, audioOnly: asset.kind == .audio) else { return }
        // 它现在连不上：这一条进了「等它上线」的队列，照实说是在等，不说成已经发到了
        if (pendingTasks[c.id] ?? []).contains(where: { $0.url == link }) {
          notice = AppNotice(title: c.kind == .server ? String(localized: "等服务器上线") : String(localized: "等电脑上线"), text: c.queueHint)
        } else {
          notice = AppNotice(title: named(c.name) { String(localized: "已发到\($0)") }, text: asset.title)
        }
      } catch {
        notice = AppNotice(title: String(localized: "没能发到电脑"), text: error.userMessage)
      }
    }
  }

  // MARK: 电脑上的任务操作

  func performRemote(_ action: JobCardAction, on item: DownloadItem) {
    guard let hub, let device = item.device else { return }
    let j = item.job
    // 在电脑上导出的那一行：只有取消（不能暂停）；做完、没成的从列表里去掉
    if let task = item.export {
      if case .cancel = action {
        if j.state == .run {
          cancelExport(task, on: device)
        } else {
          exports[device]?.removeAll { $0.id == task }
          rebuildItems(animated: true)
        }
      }
      return
    }
    if item.hold == .waitingComputer {
      switch action {
      case .cancel: try? hub.removePending(id: j.id)
      case .copyLink: UIPasteboard.general.string = j.url
      case .note: try? hub.retryPending(id: j.id)
      case .moveToPhone:
        let r = hub.moveToPhone(ids: [j.id])
        for m in r.moved { apply(.job(m)) }
        if !r.kept.isEmpty {
          notice = AppNotice(title: named(j.siteName) { String(localized: "\($0)的视频在电脑上下") }, text: ThisDevice.line { String(localized: "这台\($0)只下直链和 M3U8，这一条留着等电脑") })
        }
      default: break
      }
      reloadRemoteJobs()
      return
    }
    let mapped: MobileAction?
    switch action {
    case .toggle: mapped = .toggle
    case .cancel: mapped = j.state.isActive ? .cancel : .remove
    case .pickNow: mapped = .pickGo
    case .startNow: mapped = .now
    case .stop: mapped = .stop
    case .note: mapped = note(for: item)?.act == .retry ? .retry : nil
    case .copyLink:
      UIPasteboard.general.string = j.url
      mapped = nil
    case .copyError:
      UIPasteboard.general.string = j.fail?.raw.isEmpty == false ? j.fail?.raw : j.fail?.message
      mapped = nil
    default: mapped = nil
    }
    Task {
      do {
        if case let .pick(k) = action {
          try await hub.remoteSetVariant(device: device, id: j.id, index: UInt32(k))
        } else if let mapped {
          try await hub.remoteAction(device: device, id: j.id, action: mapped)
        }
      } catch {
        notice = AppNotice(title: String(localized: "没能完成"), text: error.userMessage)
      }
    }
  }

  /// 等电脑上线的改成在这台手机上下（`ids` 空 = 全部；上架版只改得动直链和 M3U8）
  func moveWaitingToPhone(_ ids: [UInt64] = []) {
    guard let hub else { return }
    let r = hub.moveToPhone(ids: ids)
    for j in r.moved { apply(.job(j)) }
    reloadRemoteJobs()
  }

  // MARK: 电脑的素材库

  /// 选「全部设备」时每台电脑查一页（mergedLibrary，几台同时查）；选了某台时查那一台。
  /// `keep`：已经往下翻到的条数照旧留着（素材库的事件、回到这一页、换设备、换排序引起的刷新都是同一批内容，
  /// 和本机那边的 `reloadLibrary` 一样）。换了类型、换了分类是另一批内容，从第一页起（`keep: false`）。
  /// 每查一回记一个编号（`shelfEpoch`）：结果回来时已经不是最新的那一回就丢掉，旧请求晚到也盖不掉新的
  func reloadComputerLibrary(keep: Bool = true) {
    guard let hub, !computers.isEmpty else { return }
    reloadCategories()
    let only = effectiveScope == .computer ? computer?.id : nil
    // 分类是某一台电脑上的：只看一台时才带（「全部设备」而又只配了一台也算）。电脑不会分类时绑定那头不会把它发出去
    let category = only != nil || computers.count == 1 ? libraryCategoryID : nil
    // 只看一台时才往下翻：照已经读到的条数要（核心一次最多给 1000 条，再多的由「翻到底再读一页」接着读）
    let have = keep ? (only.flatMap { shelves[$0]?.assets.count } ?? 0) : 0
    let limit = min(max(Self.libraryPage, UInt32(have)), 1000)
    let query = LibraryQuery(kind: libraryKind.coreKind, search: nil, limit: limit, offset: 0, category: category)
    shelfEpoch += 1
    let epoch = shelfEpoch
    // 这一回回来之前不「再读一页」（它的起点是照旧的那一批算的）；上一回没读完的那一页不作数了，标记放开
    shelfReloading = true
    loadingMoreShelf = false
    Task {
      let sections = await hub.mergedLibrary(query: query, device: only)
      // 这期间又查了一回（换了类型、换了设备、素材库又变了）：这一回的结果是旧的，丢掉
      guard epoch == shelfEpoch else { return }
      shelfReloading = false
      for s in sections where !s.device.local {
        // 读到过的封面接着用：整批换新以后不用一张张重新要、重新闪一遍
        let thumbs = Dictionary((shelves[s.device.id]?.assets ?? []).compactMap { a in a.thumb.map { (a.id, $0) } }, uniquingKeysWith: { first, _ in first })
        var assets = s.items.map { asset($0.asset, on: s.device.id) }
        for i in assets.indices where assets[i].thumb == nil { assets[i].thumb = thumbs[assets[i].id] }
        shelves[s.device.id] = ComputerShelf(assets: assets, total: Int(s.total), error: s.error?.message, epoch: epoch)
      }
      // 按名字、按大小排要整个素材库都在手上才排得对：只看一台电脑时把剩下的几页读完（最多 2000 条）
      if let only, librarySort != .recent { await loadWholeShelf(only, category: category, epoch: epoch) }
      for s in sections where !s.device.local { await loadThumbs(device: s.device.id) }
    }
  }

  /// 把这台电脑的素材库剩下的几页读完（按名字、按大小排时用）。中途又重新查过了就停（`epoch` 对不上）
  private func loadWholeShelf(_ device: String, category: Int64?, epoch: Int) async {
    guard let hub else { return }
    while var shelf = shelves[device], shelf.error == nil, shelf.assets.count < min(shelf.total, 2000) {
      let query = LibraryQuery(kind: libraryKind.coreKind, search: nil, limit: 200, offset: UInt32(shelf.assets.count), category: category)
      guard let page = try? await hub.remoteLibrary(device: device, query: query), !page.items.isEmpty else { return }
      guard epoch == shelfEpoch, let now = shelves[device] else { return }
      shelf = now
      let known = Set(shelf.assets.map(\.id))
      shelf.assets += page.items.map { asset($0, on: device) }.filter { !known.contains($0.id) }
      shelf.total = Int(page.total)
      shelves[device] = shelf
    }
  }

  /// 选了某台电脑、翻到底：再向它要一页（RemoteHub.remoteLibrary 支持 offset）
  func loadMoreComputerLibrary() {
    guard let hub, let c = computer, let shelf = shelves[c.id], shelf.assets.count < shelf.total, !loadingMoreShelf, !shelfReloading else { return }
    loadingMoreShelf = true
    let epoch = shelfEpoch
    let query = LibraryQuery(kind: libraryKind.coreKind, search: nil, limit: Self.libraryPage, offset: UInt32(shelf.assets.count), category: libraryCategoryID)
    Task {
      do {
        let page = try await hub.remoteLibrary(device: c.id, query: query)
        // 这期间整个重新查过了（换了类型、分类，或者素材库变了）：这一页接不上新的那一批，丢掉。
        // 标记不在这里放：重新查的那一处已经放过了，这时候亮着的是新一批自己的
        guard epoch == shelfEpoch, var shelf = shelves[c.id] else { return }
        let known = Set(shelf.assets.map(\.id))
        shelf.assets += page.items.map { asset($0, on: c.id) }.filter { !known.contains($0.id) }
        shelf.total = Int(page.total)
        // 先复位再放数据：条数一变，素材库的转圈马上要下一页（task(id:)），不能被这个标记挡住
        loadingMoreShelf = false
        shelves[c.id] = shelf
        await loadThumbs(device: c.id)
      } catch {
        guard epoch == shelfEpoch else { return }
        loadingMoreShelf = false
        shelves[c.id]?.error = error.userMessage
      }
    }
  }

  #if DEBUG
    /// 调试：往 RemoteHub 交一个 127.0.0.1 的「发现到的电脑」（测试版电脑端只听 127.0.0.1、不广播 Bonjour）。
    /// 地址和端口取启动参数 `-captaeDebugPeer 127.0.0.1:<端口>`，没给时用测试版默认的 47863。
    /// 再给 `-captaeDebugFp <证书指纹>` 时，RemoteHub 按指纹认出是配对过的那台、记下新端口（测试版换了端口时用）；不给就进「附近的电脑」
    func addDebugPeer() {
      guard let hub else { return }
      let raw = UserDefaults.standard.string(forKey: "captaeDebugPeer") ?? "127.0.0.1:47863"
      let parts = raw.split(separator: ":")
      guard parts.count == 2, let port = UInt16(parts[1]) else { return }
      let name = "测试版电脑（\(raw)）"
      var txt = ["v": "1", "name": name]
      if let fp = UserDefaults.standard.string(forKey: "captaeDebugFp") { txt["fp"] = fp }
      _ = hub.discovered(service: DiscoveredService(name: name, hosts: [String(parts[0])], port: port, txt: txt))
      nearby = hub.nearby()
      reloadDevices()
    }
  #endif

  /// 没缓存封面的，向电脑要（一条一条要，不同时开太多连接）
  private func loadThumbs(device: String) async {
    guard let hub else { return }
    for a in shelves[device]?.assets ?? [] where a.thumb == nil && a.kind != .audio {
      guard let path = try? await hub.remoteThumbnail(device: device, id: a.id, refresh: false) else { continue }
      if let i = shelves[device]?.assets.firstIndex(where: { $0.id == a.id }) {
        shelves[device]?.assets[i].thumb = path
      }
    }
  }

  // MARK: 存到手机

  static var fromComputerDir: URL { LocalEngine.root.appending(path: "FromComputer", directoryHint: .isDirectory) }

  /// 「设备 id/素材 id」：存到手机的进度、存没存过都按它记（几台电脑的素材编号各自从 1 起，光按编号会认错台）
  func saveKey(_ device: String, _ assetID: Int64) -> String { "\(device)/\(assetID)" }

  /// 电脑上的这一条在「存到手机」里用的键（没写在哪台时就是现在看的那台；演示数据里没有电脑时是空的设备名）
  func saveKey(_ ref: AssetRef) -> String { saveKey(deviceID(of: ref) ?? "", ref.asset.id) }

  /// 把电脑上的一条素材下到手机（断点续传），下完存相册 /「文件」
  func saveToPhone(_ asset: Asset, from device: String? = nil) {
    guard let hub, let device = device ?? computer?.id else { return }
    let records = hub.saves()
    // 同一台电脑的同一条已经在存了（正在下、暂停着、上次没下成的）：接着那一份，不另起一份
    if let old = records.last(where: { $0.device == device && $0.assetId == asset.id && $0.state != .done && $0.state != .cancelled }) {
      do {
        if savingAssets[old.id] == nil {
          var a = asset
          a.path = old.path
          savingAssets[old.id] = a
        }
        applySave(old.state == .running ? old : try hub.resumeSave(id: old.id))
      } catch {
        notice = AppNotice(title: ThisDevice.line { String(localized: "没能开始存到\($0)") }, text: error.userMessage)
      }
      return
    }
    try? FileManager.default.createDirectory(at: Self.fromComputerDir, withIntermediateDirectories: true)
    // 文件名只照标题起，所以要避开别的素材已经占着的名字：电脑上两条标题、格式一样的素材先后存，
    // 后一条不能把前一条的文件换掉（手机素材库里那条记录是按路径认的，换掉以后还是前一条的标题，内容却是后一条的）。
    // 同一条素材存过、那一份还在时照旧存回原来的名字（再存一次是换新，不多出一份）
    let mine = records.last { $0.device == device && $0.assetId == asset.id && $0.state == .done }?.path
    let busy = Set(records.filter { $0.state != .cancelled }.map(\.path))
    let name = SaveName.pick(title: asset.title, format: asset.fmt) { name in
      let path = Self.fromComputerDir.appending(path: name).path(percentEncoded: false)
      if path == mine { return false }
      if busy.contains(path) { return true }
      // 文件在、旁边又留着 .etag 的是哪一次没下完丢下的半截（已经没有记录管它了）：这个名字可以用，核心会接着下或者从头来
      return FileManager.default.fileExists(atPath: path) && !FileManager.default.fileExists(atPath: path + ".etag")
    }
    let path = Self.fromComputerDir.appending(path: name).path(percentEncoded: false)
    do {
      let p = try hub.saveToPhone(device: device, assetId: asset.id, path: path)
      var a = asset
      a.path = path
      savingAssets[p.id] = a
      applySave(p)
    } catch {
      notice = AppNotice(title: ThisDevice.line { String(localized: "没能开始存到\($0)") }, text: error.userMessage)
    }
  }

  /// 7 天内存到过手机的（打开时读一次，之后每下完一条加一条）。同一条存过几次的以最后一次为准
  func reloadSavedToPhone() {
    var saved: [String: SavedCopy] = [:]
    for p in hub?.saves() ?? [] where p.state == .done {
      saved[saveKey(p.device, p.assetId)] = SavedCopy(save: p.id, path: p.path, local: p.localAssetId)
    }
    savedToPhone = saved
  }

  /// 电脑上的这一条存到过手机、而且手机上那一份还在。那一份被删了（在素材库里删的、文件没了）就不算，详情里照旧给「存到手机」
  func isSavedToPhone(_ ref: AssetRef) -> Bool {
    guard let copy = savedToPhone[saveKey(ref)] else { return false }
    return isDemo || FileManager.default.fileExists(atPath: copy.path)
  }

  /// 这台手机上的一条素材删掉了：它要是从电脑存过来的那一份，把「存到过」的记录一起去掉（RemoteHub 里的也去掉，重开以后不会再冒出来）
  func forgetSavedCopy(of asset: Asset) {
    for (key, copy) in savedToPhone where copy.local == asset.id || copy.path == asset.path {
      savedToPhone[key] = nil
    }
    for p in hub?.saves() ?? [] where p.state == .done && (p.localAssetId == asset.id || p.path == asset.path) {
      hub?.forgetSave(id: p.id)
    }
  }

  func cancelSave(_ ref: AssetRef) {
    let key = saveKey(ref)
    guard let id = saving[key]?.id else { return }
    _ = try? hub?.cancelSave(id: id)
    saving[key] = nil
  }

  private func applySave(_ p: CaptaeKit.SaveProgress) {
    let fraction = p.totalBytes > 0 ? Double(p.gotBytes) / Double(p.totalBytes) : 0
    let key = saveKey(p.device, p.assetId)
    switch p.state {
    case .running, .paused:
      saving[key] = SavingState(fraction: fraction, speed: Double(p.speed) / 1_000_000, id: p.id, paused: p.state == .paused)
    case .done:
      // 下完的记录 RemoteHub 留 7 天（素材详情写「已存到手机」），这里不删
      saving[key] = nil
      savedToPhone[key] = SavedCopy(save: p.id, path: p.path, local: p.localAssetId)
      let known = savingAssets.removeValue(forKey: p.id)
      let photos = settings.saveTo == .photosAndFiles
      Task {
        // 核心存完会自己把文件导入手机素材库（importFile，只发「素材库变了」，不发「下完」，所以本机那条存相册的逻辑不会再跑一次）。
        // 相册 /「文件」只在这里存一次；导入成功时按手机素材库里那条记下存到了哪（详情页的「位置」「在『文件』中查看」用）
        if let local = p.localAssetId, let m = try? core?.asset(id: local) {
          var a = Asset(m)
          a.path = p.path
          let place = await saver.save(a, photos: photos, record: true)
          let title = place?.kind == .photos ? String(localized: "已存进相册") : String(localized: "存到了「文件」› Captae")
          notice = AppNotice(title: title, text: a.title)
          return
        }
        // 重开 App 以后接着存完的那几条，这次打开没记着素材的样子：向电脑要一次（要不到就按文件扩展名猜类型）
        var a: Asset
        if let known {
          a = known
        } else if let m = try? await hub?.remoteAsset(device: p.device, id: p.assetId) {
          a = Asset(m)
        } else {
          a = Asset(fileAt: p.path, id: p.assetId)
        }
        a.path = p.path
        let place = await saver.save(a, photos: photos, record: false)
        let title = place?.kind == .photos ? String(localized: "已存进相册") : String(localized: "存到了「文件」› Captae")
        notice = AppNotice(title: title, text: a.title)
      }
    case .failed:
      saving[key] = nil
      notice = AppNotice(title: ThisDevice.line { String(localized: "没能存到\($0)") }, text: p.error?.message ?? "")
    case .cancelled:
      saving[key] = nil
      savingAssets[p.id] = nil
    }
  }
}

extension Asset {
  /// 只知道文件在哪时（存到手机的记录是上次打开 App 时留下的）：按扩展名认类型
  init(fileAt path: String, id: Int64) {
    let ext = URL(filePath: path).pathExtension.lowercased()
    let kind: AssetKind = ["mp3", "m4a", "aac", "flac", "wav", "opus", "ogg"].contains(ext) ? .audio : ["jpg", "jpeg", "png", "webp", "heic", "gif"].contains(ext) ? .image : .video
    let title = URL(filePath: path).deletingPathExtension().lastPathComponent
    self.init(
      id: id, kind: kind, title: title, desc: "", url: "", page: "", src: "", uploader: "", path: path, fmt: ext.uppercased(), width: nil,
      height: nil, duration: nil, bytes: 0, thumb: nil, tags: [], createdAt: 0, res: "", dur: "", size: "", when: "")
  }
}
