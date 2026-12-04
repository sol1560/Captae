// 网站名字和图标：照桌面端 `apps/desktop/src/lib/detect.ts`（`siteLabel`）和 `parts/index.tsx`（站点图标）。
import SwiftUI

enum Site {
  /// plat → 名字
  private static let names: [String: String] = [
    "youtube": "YouTube", "bilibili": "哔哩哔哩", "x": "X", "twitter": "X", "douyin": "抖音", "tiktok": "TikTok",
    "instagram": "Instagram",
  ]

  /// 网站名字：后端给的名字优先，再按 plat、主机名认；都认不出就用主机名
  static func label(plat: String?, url: String, named: String? = nil) -> String {
    if let named, !named.isEmpty { return named }
    if let plat, let n = names[plat] { return n }
    let h = host(url)
    if h.contains("youtube") || h == "youtu.be" { return "YouTube" }
    if h.contains("bilibili") || h == "b23.tv" { return "哔哩哔哩" }
    if h == "x.com" || h.hasSuffix(".x.com") || h.contains("twitter") { return "X" }
    if h.contains("douyin") { return "抖音" }
    if h.contains("tiktok") { return "TikTok" }
    if h.contains("instagram") { return "Instagram" }
    if h.contains("vimeo") { return "Vimeo" }
    return h
  }

  /// 站点图标的资源名（Simple Icons，CC0）；认不出的网站用地球图标
  static func iconAsset(plat: String?, url: String) -> String? {
    let key = (plat ?? "") + " " + host(url)
    if key.contains("youtube") || key.contains("youtu.be") { return "site-youtube" }
    if key.contains("bilibili") || key.contains("b23.tv") { return "site-bilibili" }
    if key.contains("douyin") || key.contains("tiktok") { return "site-tiktok" }
    if key.hasPrefix("x ") || key.hasSuffix(" x.com") || key.contains(".x.com") || key.contains("twitter") { return "site-x" }
    if key.contains("instagram") { return "site-instagram" }
    return nil
  }

  /// 只能交给电脑下的网站（上架版 iOS，计划 2）
  static func computerOnly(_ siteName: String) -> Bool {
    ["YouTube", "哔哩哔哩", "抖音", "TikTok", "Instagram", "X"].contains(siteName)
  }

  /// 读取时流光的颜色（BRIEF 2.6）：先用网站的颜色，认不出的用强调色蓝
  static func tint(url: String) -> Color {
    switch label(plat: nil, url: url) {
    case "YouTube": Color(hex: 0xFF0033)
    case "哔哩哔哩": Color(hex: 0xFB7299)
    case "X": Color(hex: 0x6B6B6B)
    case "抖音", "TikTok": Color(hex: 0x25F4EE)
    case "Instagram": Color(hex: 0xE1306C)
    default: Palette.accent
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
