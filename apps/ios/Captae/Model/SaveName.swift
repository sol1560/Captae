// 把电脑上的素材存到手机时，文件叫什么（App/AppModel+Remote.swift 的 `saveToPhone`）。
// 名字只照标题起（「文件」› Captae 里看到的就是它），所以会重名：电脑上两条标题、格式一样的素材先后存，
// 后一条要换个名字（后面加「 2」「 3」，和「文件」里重名时的加法一样），不能把前一条的文件换掉。
// 纯计算，不碰磁盘：名字有没有被占由调用的地方说。例子在 Tests/LogicTests.swift，scripts/test-logic.sh 在电脑上跑。
import Foundation

nonisolated enum SaveName {
  /// 照标题起的名字，拆成不带扩展名的那一段和扩展名：`/` 换成 `-`，最多 80 个字；
  /// 标题本身带着扩展名（直链的标题常是文件名）时不再加一层；没写格式的当 MP4
  static func parts(title: String, format: String) -> (stem: String, ext: String) {
    let ext = format.isEmpty ? "mp4" : format.lowercased()
    var stem = String(title.replacingOccurrences(of: "/", with: "-").prefix(80))
    if stem.lowercased().hasSuffix("." + ext) { stem = String(stem.dropLast(ext.count + 1)) }
    // 标题是空的（或者只有一个扩展名）：不然文件名以点开头，「文件」里看不见
    if stem.trimmingCharacters(in: .whitespaces).isEmpty { stem = "Captae" }
    return (stem, ext)
  }

  /// 第一个没被占的名字：「标题.mp4」，被占了就是「标题 2.mp4」「标题 3.mp4」……
  static func pick(title: String, format: String, taken: (String) -> Bool) -> String {
    let (stem, ext) = parts(title: title, format: format)
    var n = 1
    while true {
      let name = (n == 1 ? stem : "\(stem) \(n)") + "." + ext
      if !taken(name) { return name }
      n += 1
    }
  }
}
