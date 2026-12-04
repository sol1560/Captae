package app.captae.app.ui.downloads

// 输入卡的「只下一段」（1.0，交给电脑下的才有）：两个时间怎么读。纯计算（app/src/test 里有例子），规矩和 iOS 的 `ClipSection` 一样。

/** 要下的那一段（秒）。end 是 null = 下到最后 */
data class SectionRange(val start: Double, val end: Double? = null)

/** 读两个时间的结果：整条（两头都空）、一段、写得不对 */
sealed interface SectionInput {
  data object Whole : SectionInput
  data class Range(val range: SectionRange) : SectionInput
  data object Bad : SectionInput
}

object Section {
  /** 「1:30」「90」「1:02:03」→ 秒；空的、写得不对的是 null。冒号写成全角的也认；分、秒那两段要小于 60 */
  fun seconds(text: String): Double? {
    val parts = text.trim().replace('：', ':').split(':')
    if (parts.isEmpty() || parts.size > 3) return null
    var total = 0.0
    for ((i, p) in parts.withIndex()) {
      // 只认数字和一个小数点（toDoubleOrNull 还会认「1e3」「NaN」「0x10」这些）
      if (p.isEmpty() || !p.all { it.isDigit() || it == '.' } || p.count { it == '.' } > 1) return null
      val v = p.toDoubleOrNull() ?: return null
      if (i > 0 && v >= 60) return null
      total = total * 60 + v
    }
    return total
  }

  /** 起止时间 → 发给电脑的那一段。开头空着是从头，结尾空着是到最后；两头都空就是整条。结束要晚于开始 */
  fun read(from: String, to: String): SectionInput {
    val a = from.trim()
    val b = to.trim()
    if (a.isEmpty() && b.isEmpty()) return SectionInput.Whole
    val start = if (a.isEmpty()) 0.0 else seconds(a) ?: return SectionInput.Bad
    val end = if (b.isEmpty()) null else seconds(b) ?: return SectionInput.Bad
    if (end != null && end <= start) return SectionInput.Bad
    return SectionInput.Range(SectionRange(start, end))
  }
}
