// 扫码页认到的内容要不要交出去（Pairing/PairingFlow.swift 的 QRScanner 用）。纯计算，时间由外面给，
// 例子在 Tests/LogicTests.swift，scripts/test-logic.sh 在电脑上跑（相机扫码模拟器上试不了）。
// 规矩：
// - 同一段内容交出去以后不重复交：码一直在取景框里，系统会反复报。
// - 提醒框开着（在问「连接…？」、正在配对、在说「没能配对」「这不是配对二维码」）时一概不交。
// - 提醒框关掉（点了取消、配对没成）以后同一张码可以再认，但要它重新进到取景框里，或者人点了它；
//   而且离关掉至少隔 `quiet` 秒。码一直摆在镜头前没动过的不会自己再弹一次，手抖一下重新认到的也不会每秒弹一回。
//   原来是交出去一次就一直记着：取消、配对没成以后，同一张码怎么扫都没有反应，只能退出去重进。
import Foundation

nonisolated struct ScanGate {
  /// 提醒框关掉以后，同一段内容隔多久才再认（秒）
  static let quiet: TimeInterval = 3
  /// 交出去以后一直没见到提醒框开关（按理不会有）：隔这么久也放开，免得这张码从此认不了
  static let fallback: TimeInterval = 6

  /// 上一次交出去的内容
  private(set) var last: String?
  /// 提醒框开着、正在配对
  private(set) var held = false
  /// 上一次是什么时候交出去的
  private var handedAt = Date.distantPast
  /// 交出去以后，提醒框是什么时候关掉的（还没关过是 nil）
  private var releasedAt: Date?

  /// 提醒框开了、关了（开着的时候反复设成开着没有影响）
  mutating func setHeld(_ on: Bool, now: Date) {
    if held && !on { releasedAt = now }
    held = on
  }

  /// `last` 从什么时候起可以再认
  private var again: Date {
    releasedAt.map { $0.addingTimeInterval(Self.quiet) } ?? handedAt.addingTimeInterval(Self.fallback)
  }

  /// 认到一段内容（`tapped`：人在画面上点了这张码）。返回要不要交出去
  mutating func offer(_ text: String, tapped: Bool = false, now: Date) -> Bool {
    guard !held else { return false }
    // 点了它是人自己要再试，不用等；自己重新认到的要过了那几秒
    if text == last, !tapped, now < again { return false }
    last = text
    handedAt = now
    releasedAt = nil
    return true
  }

  /// 刚才没交的这一段是不是只因为还没到点：是的话给出到点的时刻（到时候它还在取景框里就再认一次）。
  /// 提醒框开着的、还没见过提醒框关掉的不算
  func retryAt(_ text: String) -> Date? {
    guard !held, text == last, releasedAt != nil else { return nil }
    return again
  }
}
