// 出错时给人看的那句话。
// Rust 核心的错误（UniFFI 生成的 `MobileError`）自带的 `localizedDescription` 是把整个 Swift 结构打出来
// （`CaptaeKit.MobileError.Failed(detail: CaptaeKit.MobileFailure(code: "needs_pairing", message: "…"…))`，生成的代码里写死的，改不了），
// 直接拿去放进提示里用户看到的就是那一长串。给人看的字一律用 `userMessage`：核心的错误取它已经按语言说好的那一句，别的错误照旧。
import Foundation

extension Error {
  public var userMessage: String {
    if let core = self as? MobileError, case let .Failed(detail) = core {
      return detail.message
    }
    return localizedDescription
  }
}
