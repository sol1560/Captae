package app.captae.glass.controls

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Text

// 位置定死、只有一行的字，在系统字号调大、译文变长时怎么办（1.0 第 5 阶段 E2）。两种解法，全 App 同一类位置用同一种：
// - [BarTitle]：栏里的标题。栏的高度定死，字不跟着系统字号一直放大，放不下再缩一点，最后才省略。
// - [FitText]：一行的状态字。给几种说法，从完整的到最短的，用放得下的第一种；都放不下时最后一种换行。
// 另有 [TrailingAction]：一句话加右边一颗按钮，那一句被挤得太窄时按钮换到下面一行。

/** 系统字号再大，栏里的字也只放大到这么多（iOS 的导航栏标题同样不跟着辅助功能字号放大） */
const val BarFontScaleCap = 1.35f

/** 把系统字号的倍数压到 [max] 以内的 Density（放在 CompositionLocalProvider(LocalDensity provides …) 里用） */
@Composable
fun cappedDensity(max: Float = BarFontScaleCap): Density {
  val d = LocalDensity.current
  return remember(d.density, d.fontScale, max) { if (d.fontScale <= max) d else Density(d.density, max) }
}

/**
 栏里的标题（导航栏的小标题、sheet 的标题栏）：一行。
 - 系统字号超过 [BarFontScaleCap] 的部分不再放大（栏只有 44 高，两边还有按钮）；
 - 一行放不下时字再缩一点（最多缩到 [minShrink]）；
 - 还放不下才在末尾省略（标题可以省略，按钮上的字和状态不该被截）。
 */
@Composable
fun BarTitle(
  text: String,
  modifier: Modifier = Modifier,
  style: TextStyle = CaptaeType.headline,
  color: Color = Color.Unspecified,
  minShrink: Float = 0.8f,
) {
  CompositionLocalProvider(LocalDensity provides cappedDensity()) {
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(modifier) {
      val max = constraints.maxWidth
      val shown = remember(text, style, max) {
        if (max == Constraints.Infinity) return@remember style
        val w = measurer.measure(text, style, maxLines = 1, softWrap = false).size.width
        if (w <= max) style else {
          // 字宽不是严格跟着字号等比变的（字形取整），按比例缩完再量一遍，还差一点就再缩 3%，到 minShrink 为止
          var k = (max.toFloat() / w).coerceIn(minShrink, 1f)
          var s = style
          while (true) {
            s = style.copy(fontSize = style.fontSize * k, lineHeight = style.lineHeight * k)
            if (k <= minShrink || measurer.measure(text, s, maxLines = 1, softWrap = false).size.width <= max) break
            k = (k - 0.03f).coerceAtLeast(minShrink)
          }
          s
        }
      }
      Text(text, style = shown, color = color, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
    }
  }
}

/**
 一行的状态字：[candidates] 从完整的说法排到最短的，用一行放得下的第一种（[maxLines] 行以内都算放得下）。
 都放不下时用最后一种，照 [lastMaxLines] 换行（状态不截断）。读屏的名字由外面给完整的那一句，这里只管画。
 */
@Composable
fun FitText(
  candidates: List<String>,
  modifier: Modifier = Modifier,
  style: TextStyle = CaptaeType.footnote,
  color: Color = Color.Unspecified,
  maxLines: Int = 1,
  lastMaxLines: Int = 2,
) {
  val measurer = rememberTextMeasurer()
  BoxWithConstraints(modifier) {
    val max = constraints.maxWidth
    val pick = remember(candidates, style, max, maxLines) {
      if (max == Constraints.Infinity) return@remember 0
      val c = Constraints(maxWidth = max)
      candidates.indexOfFirst { !measurer.measure(it, style, maxLines = maxLines, constraints = c).hasVisualOverflow }.let { if (it < 0) candidates.lastIndex else it }
    }
    Text(candidates[pick], style = style, color = color, maxLines = if (pick == candidates.lastIndex) maxOf(maxLines, lastMaxLines) else maxLines)
  }
}

/**
 一句话加右边一颗按钮（任务卡上「3 秒后自动用 2160p · 马上开始」、任务详情里选清晰度那一排）。
 平时并排；系统字号调大或译文长、那一句在剩下的宽度里要折到 [maxLines] 行以上时（一行一个词，还会把一个词拆开），按钮换到下面一行、靠右，那一句占满整行。
 [actionAtEnd]：并排时按钮贴右边（那一句占掉剩下的宽度）；不然按钮跟在那一句后面，隔 [gap]。
 */
@Composable
fun TrailingAction(
  modifier: Modifier = Modifier,
  gap: Dp = 10.dp,
  stackedGap: Dp = 8.dp,
  maxLines: Int = 2,
  actionAtEnd: Boolean = false,
  action: @Composable () -> Unit,
  message: @Composable () -> Unit,
) {
  Layout(content = { Box { message() }; Box { action() } }, modifier = modifier) { ms, c ->
    val loose = c.copy(minWidth = 0, minHeight = 0)
    val a = ms[1].measure(loose)
    val gapPx = gap.roundToPx()
    val left = c.maxWidth - a.width - gapPx
    // 那一句只有一行时多高、放进剩下的宽度里多高：超过 maxLines 行就上下排（按高度算，里面可以带图标）
    val one = ms[0].minIntrinsicHeight(Constraints.Infinity)
    val stacked = c.hasBoundedWidth && (left <= 0 || ms[0].minIntrinsicHeight(left) > one * maxLines + one / 2)
    if (stacked) {
      val m = ms[0].measure(loose)
      val between = stackedGap.roundToPx()
      val w = if (c.hasBoundedWidth) c.maxWidth else maxOf(m.width, a.width)
      layout(w, m.height + between + a.height) {
        m.placeRelative(0, 0)
        a.placeRelative(w - a.width, m.height + between)
      }
    } else {
      val m = ms[0].measure(if (c.hasBoundedWidth) loose.copy(maxWidth = left.coerceAtLeast(0)) else loose)
      val w = if (actionAtEnd && c.hasBoundedWidth) c.maxWidth else (m.width + gapPx + a.width).coerceAtLeast(c.minWidth)
      val h = maxOf(m.height, a.height)
      layout(w, h) {
        m.placeRelative(0, (h - m.height) / 2)
        a.placeRelative(if (actionAtEnd) w - a.width else m.width + gapPx, (h - a.height) / 2)
      }
    }
  }
}
