// 网站名字和图标：照桌面端 `apps/desktop/src/lib/detect.ts`（`siteLabel`）和 `parts/index.tsx`（站点图标）。
import SwiftUI

enum Site {
  /// 认得的几个网站。判断（只能交给电脑下、流光的颜色、图标）都按它来，不拿显示出来的名字比：名字跟着界面语言变
  enum Known: CaseIterable {
    case youtube, bilibili, x, douyin, tiktok, instagram, vimeo

    /// 显示出来的名字，按界面语言（docs/I18N.md 8.2：哔哩哔哩、抖音在繁体里是 嗶哩嗶哩、抖音，别的语言是 Bilibili、Douyin）
    var name: String {
      switch self {
      case .youtube: "YouTube"
      case .bilibili: String(localized: "哔哩哔哩")
      case .x: "X"
      case .douyin: String(localized: "抖音")
      case .tiktok: "TikTok"
      case .instagram: "Instagram"
      case .vimeo: "Vimeo"
      }
    }

    /// 各种语言里的叫法：后端、电脑给的名字是已经翻好的（哪种语言看那一头），拿名字反过来认网站时都要认
    fileprivate var aliases: [String] {
      switch self {
      case .bilibili: ["哔哩哔哩", "嗶哩嗶哩", "Bilibili"]
      case .douyin: ["抖音", "Douyin"]
      default: [name]
      }
    }
  }

  /// 按 plat、主机名认网站；认不出是 nil
  static func known(plat: String?, url: String) -> Known? {
    switch plat {
    case "youtube": return .youtube
    case "bilibili": return .bilibili
    case "x", "twitter": return .x
    case "douyin": return .douyin
    // 核心给抖音和 TikTok 的 plat 都是 tiktok（两家共用一个图标，crates/captae-core/src/detect.rs 的 PLAT）：是哪一家再看链接
    case "tiktok": return host(url).contains("douyin") ? .douyin : .tiktok
    case "instagram": return .instagram
    default: break
    }
    let h = host(url)
    if h.contains("youtube") || h == "youtu.be" { return .youtube }
    if h.contains("bilibili") || h == "b23.tv" { return .bilibili }
    if h == "x.com" || h.hasSuffix(".x.com") || h.contains("twitter") { return .x }
    if h.contains("douyin") { return .douyin }
    if h.contains("tiktok") { return .tiktok }
    if h.contains("instagram") { return .instagram }
    if h.contains("vimeo") { return .vimeo }
    return nil
  }

  /// 按名字认网站（素材的来源、失败里带的站点名：只有名字，没有 plat）
  static func known(named: String) -> Known? {
    Known.allCases.first { $0.aliases.contains(named) }
  }

  /// 网站名字：后端给了名字的先看它（认得出是哪一家就用这边界面语言里的叫法：名字可能是另一台电脑按它自己的语言给的，
  /// 中文的电脑给「哔哩哔哩」，英文的手机上要显示 Bilibili；认不出就照它给的），再按 plat、主机名认；都认不出就用主机名
  static func label(plat: String?, url: String, named: String? = nil) -> String {
    if let named, !named.isEmpty { return known(named: named)?.name ?? named }
    return known(plat: plat, url: url)?.name ?? host(url)
  }

  /// 站点图标的资源名（Simple Icons，CC0）；认不出的网站用地球图标
  static func iconAsset(plat: String?, url: String) -> String? {
    switch known(plat: plat, url: url) {
    case .youtube: "site-youtube"
    case .bilibili: "site-bilibili"
    case .douyin, .tiktok: "site-tiktok"
    case .x: "site-x"
    case .instagram: "site-instagram"
    case .vimeo, nil: nil
    }
  }

  /// 只能交给电脑下的网站（上架版 iOS，计划 2）。`named` 是后端给的站点名（有的话）：plat 和链接认不出时按它认
  static func computerOnly(plat: String?, url: String, named: String? = nil) -> Bool {
    guard let site = known(plat: plat, url: url) ?? named.flatMap(known(named:)) else { return false }
    return site != .vimeo
  }

  /// 读取时流光的颜色（BRIEF 2.6）：先用网站的颜色，认不出的用强调色蓝
  static func tint(url: String) -> Color {
    switch known(plat: nil, url: url) {
    case .youtube: Color(hex: 0xFF0033)
    case .bilibili: Color(hex: 0xFB7299)
    case .x: Color(hex: 0x6B6B6B)
    case .douyin, .tiktok: Color(hex: 0x25F4EE)
    case .instagram: Color(hex: 0xE1306C)
    case .vimeo, nil: Palette.accent
    }
  }

  /// 网址的主机名，去掉 www.
  static func host(_ u: String) -> String {
    let full = u.contains("://") ? u : "https://" + u
    let h = URLComponents(string: full)?.host ?? u.split(separator: "/").first.map(String.init) ?? u
    return h.hasPrefix("www.") ? String(h.dropFirst(4)) : h
  }
}

/// 中文里夹名字时，名字是英文、数字开头 / 结尾的那一边加空格：「登录 YouTube」「登录哔哩哔哩」（桌面端 format.ts `cjk`）
/// 句子里说「这台设备」的那个词，和带着它的整句话。
/// 原文里写的是「手机」；在 iPad 上换成「iPad」（「用这台 iPad 扫电脑上的二维码」）。指电脑上菜单名的「设置 › 手机」不在此列，那是电脑上的名字。
/// 写法：`ThisDevice.line { String(localized: "用这台\($0)扫电脑上的二维码") }`。整句是一个词条（键里是 %@），别的语言的译文把这个词放在自己的位置上；
/// 填进去的词以字母开头、结尾，又紧挨着汉字或假名时两边各空一格（和 cjk() 同一个规矩），所以原文里占位符两边不要自己加空格
enum ThisDevice {
  static var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
  /// 「手机」或者「iPad」
  static var noun: String { isPad ? "iPad" : String(localized: "手机") }
  /// 单独当标签用的（分享卡里「电脑 / 手机」那个分段）：别的语言里首字母要大写，和句子里的那个词不是同一条
  static var title: String { isPad ? "iPad" : String(localized: "device.phone.title", defaultValue: "手机") }
  /// 图标
  static var icon: String { isPad ? "ipad" : "iphone" }

  /// 填好这台设备的整句话
  static func line(_ make: (String) -> String) -> String {
    spaced(make(mark + noun + mark))
  }

  /// 夹在词两边的记号（看不见的「词连接符」，译文里不会出现它），用来在填好的句子里找到这个词的两头
  private static let mark = "\u{2060}"

  /// 去掉记号；词的那一头是字母或数字、外面紧挨着的又是汉字假名这类（不是空格、标点、字母）时补一个空格
  static func spaced(_ s: String) -> String {
    func latin(_ c: Character?) -> Bool { c.map { $0.isASCII && ($0.isLetter || $0.isNumber) } ?? false }
    // 韩文不算：助词要紧跟着前面的词（「iPhone에서」），中间不空格
    func hangul(_ c: Character) -> Bool { c.unicodeScalars.first.map { (0xAC00...0xD7A3).contains($0.value) || (0x1100...0x11FF).contains($0.value) } ?? false }
    func wide(_ c: Character?) -> Bool { c.map { !$0.isASCII && ($0.isLetter || $0.isNumber) && !hangul($0) } ?? false }
    let parts = s.components(separatedBy: mark)
    // 记号成对出现：奇数位上的是填进去的词
    guard parts.count >= 3, parts.count % 2 == 1 else { return parts.joined() }
    var out = ""
    for (i, p) in parts.enumerated() {
      if i % 2 == 1 {
        if latin(p.first), wide(out.last) { out += " " }
        out += p
        if latin(p.last), wide(parts[i + 1].first) { out += " " }
      } else {
        out += p
      }
    }
    return out
  }
}

/// 整句里嵌一个名字（电脑的名字这类）：`named(c.name) { String(localized: "台词交给\($0)去搜") }`。
/// 整句是一个词条（键里是 %@），别的语言的译文把名字放在自己的位置上；名字是字母开头、结尾又紧挨着汉字时两边各空一格
func named(_ name: String, _ make: (String) -> String) -> String {
  let mark = "\u{2060}"
  return ThisDevice.spaced(make(mark + name + mark))
}

func cjk(_ a: String, _ name: String, _ b: String = "") -> String {
  func ascii(_ c: Character?) -> Bool { c.map { $0.isASCII && ($0.isLetter || $0.isNumber) } ?? false }
  let left = !a.isEmpty && ascii(name.first) ? " " : ""
  let right = !b.isEmpty && ascii(name.last) ? " " : ""
  return a + left + name + right + b
}
