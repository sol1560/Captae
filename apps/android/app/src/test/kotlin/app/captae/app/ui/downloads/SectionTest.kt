package app.captae.app.ui.downloads

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** 输入卡「只下一段」的两个时间怎么读（[Section]）。规矩和 iOS 的 `ClipSection.seconds` / `range()` 一样 */
class SectionTest {
  @Test fun `时间的写法`() {
    assertEquals(90.0, Section.seconds("1:30")!!, 0.0)
    assertEquals(90.0, Section.seconds("90")!!, 0.0)
    assertEquals(3723.0, Section.seconds("1:02:03")!!, 0.0)
    assertEquals(10.5, Section.seconds(" 0:10.5 ")!!, 0.0)
    // 全角的冒号也认
    assertEquals(90.0, Section.seconds("1：30")!!, 0.0)
  }

  @Test fun `写得不对的`() {
    for (t in listOf("", " ", "abc", "1:", ":30", "1:60", "1:75", "1:2:3:4", "-5", "1e3", "NaN", "1..5")) assertNull(t, Section.seconds(t))
  }

  @Test fun `两头都空是整条`() {
    assertEquals(SectionInput.Whole, Section.read("", "  "))
  }

  @Test fun `开头空着是从头，结尾空着是到最后`() {
    assertEquals(SectionInput.Range(SectionRange(0.0, 25.0)), Section.read("", "0:25"))
    assertEquals(SectionInput.Range(SectionRange(10.0, null)), Section.read("0:10", ""))
    assertEquals(SectionInput.Range(SectionRange(10.0, 25.0)), Section.read("0:10", "0:25"))
  }

  @Test fun `结束要晚于开始`() {
    assertEquals(SectionInput.Bad, Section.read("0:25", "0:10"))
    assertEquals(SectionInput.Bad, Section.read("0:10", "0:10"))
    assertEquals(SectionInput.Bad, Section.read("", "0"))
    assertEquals(SectionInput.Bad, Section.read("x", "0:10"))
    assertEquals(SectionInput.Bad, Section.read("0:10", "y"))
  }
}
