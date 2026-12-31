// 下载页的纯逻辑：一行任务现在显示成哪种样子、步骤时间线、失败时说什么、按钮是什么。
// 照桌面端 `apps/desktop/src/pages/downloads/model.ts`（viewOf、stepsOf、failInfo），再加手机端自己的两种：
// 「这个网站在电脑上下」（上架版）、「等电脑上线」（计划 2、3.2）。界面只管画，判断都在这里。
import Foundation

/// 一行任务现在显示成哪种样子
enum JobView: Hashable {
  /// 正在读取视频信息
  case probe
  /// M3U8：选清晰度，倒计时结束自动用最清晰的
  case pick
  /// 下载中
  case dl
  /// 合并分段、转格式
  case merge
  case queue
  case pause
  /// 要登录
  case login
  /// 要人机验证
  case verify
  case fail
  case done
  /// 手机端：这个网站在电脑上下
  case computerOnly
  /// 手机端：等电脑上线
  case waiting
}

extension DownloadItem {
  var view: JobView {
    if let hold {
      return hold == .computerOnly ? .computerOnly : .waiting
    }
    switch job.state {
    case .done: return .done
    case .failed:
      switch job.fail?.act {
      case .login: return .login
      case .verify: return .verify
      default: return .fail
      }
    case .pause: return .pause
    case .queue: return .queue
    case .run:
      switch job.phase {
      case .probe: return .probe
      case .pick: return .pick
      case .merge, .post: return .merge
      default: return .dl
      }
    }
  }
}

extension AppModel {
  /// 这一条任务要用到的那台电脑 / 服务器：电脑上的任务是它所在的那台，这台设备上的是现在选的那台（交过去就是交给它）。没配对时为空
  func peer(of item: DownloadItem) -> Computer? {
    item.device.flatMap { id in computers.first { $0.id == id } } ?? computer
  }

  /// 状态行（失败、等上线、只能在电脑上下）现在写什么、按钮点了做什么
  func note(for item: DownloadItem) -> NoteInfo? {
    let peer = peer(of: item)
    return JobText.note(for: item, computer: peer?.name, server: peer?.kind == .server)
  }
}

/// 状态行上那颗按钮点了做什么。说明、按钮上的字、点了做什么都出自 `JobText.note` 这一处，三样不会对不上
enum NoteAct: Hashable {
  /// 再试一次（这台设备上的任务在这里重试，电脑 / 服务器上的让那一头重试）
  case retry
  /// 把这台设备上的这一条交给配对着的电脑 / 服务器下
  case handOver
  /// 去配对
  case pair
  #if CAPTAE_FULL
    /// 完整版：在这台设备上登录这个网站、过人机验证
    case login, verify
  #endif
}

/// 失败、提示时状态行上写什么、按钮是什么
struct NoteInfo {
  var tone: NoteTone
  var icon: String
  var title: String
  var hint: String?
  /// 按钮上的字；没有按钮时为空
  var label: String?
  /// 按钮点了做什么；没有按钮时为空
  var act: NoteAct?

  /// 按钮上的字长（「发到 Sol 的 MacBook Pro」），放到文字下面，不挤正文
  var stacked: Bool { (label?.count ?? 0) > 6 }
}

enum JobText {
  /// 状态行：失败（按错误码）和手机端的两种提示。
  /// `computer` 是这一条要用到的那台电脑 / 服务器的名字（没配对时为空），`server` 说它是不是自己部署的服务器（句子里说「电脑」还是「服务器」）
  static func note(for item: DownloadItem, computer: String?, server: Bool = false) -> NoteInfo? {
    let j = item.job
    switch item.view {
    case .computerOnly:
      return NoteInfo(
        tone: .info, icon: server ? "server.rack" : "laptopcomputer",
        title: named(j.siteName) { server ? String(localized: "\($0)的视频在服务器上下") : String(localized: "\($0)的视频在电脑上下") },
        hint: computer == nil ? String(localized: "先在「管理设备」里配对一台电脑") : nil,
        label: computer.map { name in named(name) { String(localized: "发到\($0)") } } ?? String(localized: "去配对"),
        act: computer == nil ? .pair : .handOver)
    case .waiting:
      // 等的是自己部署的服务器（设备 id 是 srv- 开头，REMOTE.md 第 14 节）：没有「同一个 Wi-Fi」这回事
      if item.device?.hasPrefix("srv-") == true {
        return NoteInfo(tone: .plain, icon: "clock", title: String(localized: "等服务器上线"), hint: String(localized: "连上以后自动发过去"), label: nil)
      }
      return NoteInfo(tone: .plain, icon: "clock", title: String(localized: "等电脑上线"), hint: String(localized: "回到同一个 Wi-Fi 后自动发过去"), label: nil)
    case .login, .verify, .fail:
      return failNote(item, computer: computer, server: server)
    default:
      return nil
    }
  }

  /// 15 个错误码各自的说明和下一步（后端 errors.rs 给的 action → 手机上的按钮，桌面端 failInfo 的手机版）。
  /// 分三种情况写：这台设备上的任务、配对着电脑 / 服务器时能交过去的、已经在电脑 / 服务器上的（手机上只能让它重试，登录、换位置都要去那一头做）
  private static func failNote(_ item: DownloadItem, computer: String?, server: Bool) -> NoteInfo {
    let j = item.job
    let f = j.fail
    let title = f?.message ?? String(localized: "下载失败")
    let site = j.siteName
    let here = item.placement == .phone
    let retry = String(localized: "重试")
    let err = "exclamationmark.circle.fill"
    /// 「在电脑上下」「在服务器上下」
    let handOverLabel = server ? String(localized: "在服务器上下") : String(localized: "在电脑上下")
    /// 这台设备上做不了、交给另一头：配对着就给「在电脑上下」，没配对就给「去配对」
    func handOver(_ tone: NoteTone, _ icon: String, paired: String, unpaired: String) -> NoteInfo {
      computer != nil
        ? NoteInfo(tone: tone, icon: icon, title: title, hint: paired, label: handOverLabel, act: .handOver)
        : NoteInfo(tone: tone, icon: icon, title: title, hint: unpaired, label: String(localized: "去配对"), act: .pair)
    }
    switch f?.act {
    case .login, .verify:
      // 上架版不做登录窗口（计划 1「不做」）。已经在电脑 / 服务器上的：要去那一头登录，这里只能重试
      if !here {
        let hint =
          server
          ? String(localized: "到服务器网页的「设置 › 已登录的网站」把登录状态交上去，再重试")
          : f?.act == .verify
            ? String(localized: "在电脑上的 Captae 里完成验证，再重试")
            : named(site) { String(localized: "在电脑上的 Captae 里登录一次\($0)，再重试") }
        return NoteInfo(tone: .warn, icon: "lock.fill", title: title, hint: hint, label: retry, act: .retry)
      }
      #if CAPTAE_FULL
        // 完整版：就在这里登录、验证（Full/SiteLogin.swift）
        let verify = f?.act == .verify
        return NoteInfo(
          tone: .warn, icon: "lock.fill", title: title,
          hint: verify ? String(localized: "在网页里完成验证，回来接着下") : String(localized: "登录状态只留在这台设备上"),
          label: verify ? String(localized: "去验证") : String(localized: "登录"), act: verify ? .verify : .login)
      #else
      return handOver(
        .warn, "lock.fill",
        paired: server ? String(localized: "这里登录不了，交给服务器下") : String(localized: "电脑上有登录状态，交给电脑下"),
        unpaired: named(site) { String(localized: "配对一台电脑，在电脑上登录\($0)以后就能下") })
      #endif
    case .some(.none):
      return NoteInfo(tone: .err, icon: err, title: title, hint: f?.code == .drm ? String(localized: "受版权保护的视频，所有下载工具都下不了") : nil, label: nil)
    case .retry:
      let hint: String? =
        switch f?.code {
        case .geo: String(localized: "换个网络或者打开代理再试")
        case .network: String(localized: "网络恢复以后重试，会从停下的地方继续")
        case .blocked: String(localized: "连接被网络拦住了，检查一下代理再试")
        default: nil
        }
      return NoteInfo(tone: .err, icon: f?.code == .network ? "wifi.slash" : err, title: title, hint: hint, label: retry, act: .retry)
    case .autoRetry:
      return NoteInfo(tone: .warn, icon: "clock", title: title, hint: String(localized: "过几分钟会自动再试，也可以现在重试"), label: retry, act: .retry)
    case .changeDir:
      let hint =
        here
        ? String(localized: "清出一些空间再试")
        : server ? String(localized: "服务器上存不进去了，清出空间以后再重试") : String(localized: "电脑上存不进去了，在电脑上清出空间或者换个保存位置，再重试")
      return NoteInfo(tone: .err, icon: err, title: title, hint: hint, label: retry, act: .retry)
    case .useExtension:
      // 这台设备读不了这个页面：电脑上的下载引擎认得的网站多得多，交过去试；已经在电脑上的，剩下的办法是浏览器插件
      if !here {
        return NoteInfo(tone: .err, icon: err, title: title, hint: server ? nil : String(localized: "在电脑的浏览器里打开这个页面，用 Captae 插件下"), label: nil)
      }
      return handOver(
        .err, err,
        paired: server ? String(localized: "这里读不了这个页面，交给服务器试试") : String(localized: "这里读不了这个页面，交给电脑试试"),
        unpaired: String(localized: "这里读不了这个页面。配对一台电脑，可以交给电脑下"))
    case .waitLive:
      let hint = f?.startsAt.map { String(localized: "直播在 \(startTime($0)) 开始，开始以后再下载") } ?? String(localized: "直播开始以后再下载")
      return NoteInfo(tone: .warn, icon: "clock", title: title, hint: hint, label: retry, act: .retry)
    case .recordLive:
      // 录直播要在电脑上点「从现在开始录」，手机上没有这一步
      if !here {
        return NoteInfo(tone: .warn, icon: "dot.radiowaves.left.and.right", title: title, hint: server ? String(localized: "要录下来，在服务器的网页上点「从现在开始录」") : String(localized: "要录下来，在电脑上的 Captae 里点「从现在开始录」"), label: nil)
      }
      return handOver(
        .warn, "dot.radiowaves.left.and.right",
        paired: server ? String(localized: "这里录不了直播，交给服务器以后在网页上点「从现在开始录」") : String(localized: "这里录不了直播，交给电脑以后在电脑上点「从现在开始录」"),
        unpaired: String(localized: "这里录不了直播。配对一台电脑，可以在电脑上录"))
    case .repair:
      // 这台设备上：这一步要用的组件这里没有（上架版不带下载引擎），交给另一头。电脑上的：去电脑的设置里看
      if !here {
        return NoteInfo(tone: .err, icon: err, title: title, hint: server ? String(localized: "服务器上 Captae Engine 的组件出了问题，看一下服务器的日志，再重试") : String(localized: "电脑上 Captae Engine 的组件出了问题，在电脑上打开 Captae 的设置检查一下，再重试"), label: retry, act: .retry)
      }
      return handOver(
        .err, err,
        paired: server ? String(localized: "这一步这里做不了，交给服务器下") : String(localized: "这一步这里做不了，交给电脑下"),
        unpaired: String(localized: "这一步这里做不了。配对一台电脑，可以交给电脑下"))
    case .useComputer:
      // 上架版：这个网站只能交给另一头下
      return handOver(
        .info, server ? "server.rack" : "laptopcomputer",
        paired: server ? String(localized: "这个网站要交给服务器下") : String(localized: "这个网站要交给电脑下"),
        unpaired: String(localized: "这个网站要交给电脑下，先配对一台电脑"))
    default:
      // 认不出来的错：长按这一条能复制错误信息
      return NoteInfo(tone: .err, icon: err, title: title, hint: String(localized: "可以再试一次；长按这一条能复制错误信息"), label: retry, act: .retry)
    }
  }

  /// 直播几点开始（毫秒时间戳）：今天的只写钟点，别的日子带上日期
  private static func startTime(_ ms: Int64) -> String {
    let date = Date(timeIntervalSince1970: Double(ms) / 1000)
    return Calendar.current.isDateInToday(date)
      ? date.formatted(date: .omitted, time: .shortened)
      : date.formatted(date: .abbreviated, time: .shortened)
  }

  /// 进度下面那一行（下载中、暂停、排队、合并）
  static func stats(for item: DownloadItem) -> [String] {
    let j = item.job
    switch item.view {
    case .dl:
      var parts = [j.size > 0 ? "\(Fmt.mb(j.got)) / \(Fmt.mb(j.size))" : String(localized: "已下载 \(Fmt.mb(j.got))"), Fmt.speed(j.speed)]
      if let eta = j.etaSeconds { parts.append(String(localized: "剩余 \(Fmt.dur(eta))")) }
      return parts
    case .pause:
      return [String(localized: "已暂停"), j.isHLS ? String(localized: "已下载的部分会保留") : j.size > 0 ? "\(Fmt.mb(j.got)) / \(Fmt.mb(j.size))" : ""].filter { !$0.isEmpty }
    case .queue:
      return [String(localized: "排队中 · 前面还有 \(item.ahead) 个")]
    case .merge:
      // 在电脑上按剪辑方案导出的那一行
      if item.export != nil { return [String(localized: "正在电脑上导出"), "\(Int(j.merge.rounded()))%"] }
      return [j.isHLS ? String(localized: "快好了，正在生成视频文件") : String(localized: "下载好了，正在整理成视频文件"), "\(Int(j.merge.rounded()))%"]
    default:
      return []
    }
  }

  /// 清晰度说明：最高一档叫「最清晰」，最低一档叫「省流量」（桌面端 variantNote）
  static func variantNote(_ k: Int, of n: Int) -> String {
    guard n > 1 else { return "" }
    if k == 0 { return String(localized: "最清晰") }
    if k == n - 1 { return String(localized: "省流量") }
    return k == 1 ? String(localized: "高清") : String(localized: "标清")
  }

  /// 步骤时间线（桌面端 flowOf + stepsOf）。`saveTo` 是「放进素材库」下面那行（手机上是「相册」或「文件」）
  static func steps(for item: DownloadItem, saveTo: String) -> [Step] {
    let j = item.job
    let names: [String]
    var subs: [String?]
    let at: Int
    if item.export != nil {
      // 在电脑上按剪辑方案导出：两步
      names = [String(localized: "按剪辑方案导出"), String(localized: "放进电脑的素材库")]
      subs = [nil, nil]
      at = 0
    } else if j.isHLS {
      names = [String(localized: "读取视频信息"), String(localized: "选择清晰度"), String(localized: "download.verb", defaultValue: "下载"), String(localized: "生成视频文件"), String(localized: "放进素材库")]
      subs = [Site.host(j.url), j.variantName.isEmpty ? nil : j.variantName, nil, String(localized: "存成一个 MP4"), saveTo]
      at = phaseIndex(j.phase, [.probe: 0, .pick: 1, .dl: 2, .merge: 3, .post: 3])
    } else if j.eng == .ytDlp {
      names = [String(localized: "读取视频信息"), String(localized: "选择画质"), j.audio ? String(localized: "下载声音") : String(localized: "下载视频"), String(localized: "整理成视频文件"), String(localized: "放进素材库")]
      subs = [j.siteName, j.untitled ? nil : j.fmt, nil, nil, saveTo]
      at = phaseIndex(j.phase, [.probe: 0, .pick: 1, .dl: 2, .merge: 3, .post: 3])
    } else {
      names = [String(localized: "连接服务器"), String(localized: "download.verb", defaultValue: "下载"), String(localized: "检查文件是否完整"), String(localized: "放进素材库")]
      subs = [Site.host(j.url), String(localized: "暂停后可以继续"), nil, saveTo]
      at = phaseIndex(j.phase, [.probe: 0, .pick: 0, .dl: 1, .merge: 2, .post: 2])
    }
    let cur = j.state == .done ? names.count : at
    return names.enumerated().map { i, label in
      var state: Step.State = i < cur ? .done : i == cur ? .now : .todo
      var sub = subs[i]
      if i == cur {
        switch j.state {
        case .failed:
          // 要登录、要验证是橙色，其余失败是红色（2.8 第 4 条）
          let action = j.fail?.act
          state = action == .login || action == .verify ? .warn : .err
          sub = j.fail?.message ?? String(localized: "没有成功")
        case .queue: sub = String(localized: "排队中 · 最多同时下载 3 个")
        case .pause: sub = String(localized: "已暂停 · 已下载的 \(Fmt.mb(j.got)) 会保留")
        default:
          switch j.phase {
          case .probe: sub = String(localized: "正在打开网页")
          case .pick: sub = String(localized: "选一个清晰度，倒计时结束自动用 \(j.variantName)")
          case .merge, .post: sub = "\(Int(j.merge.rounded()))%"
          case .dl: sub = j.size > 0 ? "\(Fmt.percent(j.progress)) · \(Fmt.speed(j.speed))" : "\(Fmt.mb(j.got)) · \(Fmt.speed(j.speed))"
          case .done: break
          }
        }
      }
      return Step(label: label, sub: sub, state: state)
    }
  }

  private static func phaseIndex(_ p: Phase, _ map: [Phase: Int]) -> Int { map[p] ?? 0 }
}
