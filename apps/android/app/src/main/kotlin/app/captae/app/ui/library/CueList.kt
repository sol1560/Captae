package app.captae.app.ui.library

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.captae.app.core.clock
import app.captae.app.model.Cue
import app.captae.glass.controls.Radius
import app.captae.glass.theme.PressFill
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import app.captae.glass.theme.monospaced
import app.captae.glass.theme.weight

/**
 逐句字幕（素材详情里画面下面的那张白卡，照 iOS 的 `CueList`）：一句一行，左边是时间（等宽数字），
 正在说的那一句左边一条强调色的小竖条、字加重；点一句跳到那里。
 一条片子上千句是常事，所以每一句是 LazyColumn 的一项（只画看得见的），白卡是每一行自己画的一截拼起来的（[cardSlice]）。
 说到哪一句直接换（跟着播放走的数据，不做过渡）；列表跟着滚在详情页里做。
 */
fun LazyListScope.cueItems(cues: List<Cue>, speaking: Int?, horizontal: Dp, onTap: (Cue) -> Unit) {
  // 片子超过一小时，时间写成 1:02:03，那一列要宽一点
  val long = (cues.lastOrNull()?.start ?: 0.0) >= 3600
  itemsIndexed(cues, key = { i, _ -> "cue-$i" }, contentType = { _, _ -> "cue" }) { i, cue ->
    CueRow(cue, now = i == speaking, first = i == 0, last = i == cues.lastIndex, long = long, modifier = Modifier.padding(horizontal = horizontal), onTap = { onTap(cue) })
  }
}

@Composable
private fun CueRow(cue: Cue, now: Boolean, first: Boolean, last: Boolean, long: Boolean, modifier: Modifier = Modifier, onTap: () -> Unit) {
  // 时间那一列按实际的字形量宽度（最宽的写法「00:00」/「0:00:00」）：Android 14 起大字号是非线性放大的，按 sp 换算出来的宽度在 200% 时不够，
  // 「5:47」会被截成「5:…」
  val density = LocalDensity.current
  val measurer = rememberTextMeasurer()
  val timeStyle = CaptaeType.caption.monospaced()
  val timeWidth = remember(long, density.density, density.fontScale) {
    with(density) { measurer.measure(if (long) "0:00:00" else "00:00", timeStyle, maxLines = 1).size.width.toDp() + 2.dp }
  }
  val accent = Palette.accent
  val line = Palette.line2
  Box(
    modifier
      .fillMaxWidth()
      .cardSlice(first, last)
      .drawBehind {
        // 行间细线：从字那一列开始（时间下面不画）
        if (!first) drawRect(line, topLeft = Offset((12.dp + timeWidth + 10.dp).toPx(), 0f), size = Size(size.width, 0.5.dp.toPx()))
        // 正在说的这一句：左边一条强调色的小竖条
        if (now) drawRoundRect(accent, topLeft = Offset(3.dp.toPx(), 9.dp.toPx()), size = Size(3.dp.toPx(), (size.height - 18.dp.toPx()).coerceAtLeast(0f)), cornerRadius = CornerRadius(1.5.dp.toPx()))
      }
      .clickable(interactionSource = null, indication = PressFill, role = Role.Button, onClick = onTap)
      // 只有一行字的句子画出来 40 高：点按区补到 44
      .heightIn(min = 44.dp)
      .semantics { selected = now },
    contentAlignment = Alignment.CenterStart,
  ) {
    Row(Modifier.padding(horizontal = 12.dp, vertical = 10.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
      Text(
        clock(cue.start),
        style = timeStyle,
        color = if (now) Palette.accentInk else Palette.ink3,
        maxLines = 1,
        // 12 的时间和 15 的字第一行对齐
        modifier = Modifier.width(timeWidth).padding(top = 2.dp),
      )
      Text(
        cue.text,
        style = if (now) CaptaeType.subheadline.weight(FontWeight.Medium) else CaptaeType.subheadline,
        color = if (now) Palette.ink else Palette.ink2,
        modifier = Modifier.weight(1f),
      )
    }
  }
}

/**
 白卡的一截：几行拼成一张卡（白底、圆角 14、--sh-card 的那一圈 0.5 细边）。第一行有上面两个圆角，最后一行有下面两个，中间的是直边。
 做法：画一个比这一行高的圆角矩形（不是头尾的那一头伸到外面去），再按这一行裁开，行和行之间就没有边线、也没有缝。
 */
fun Modifier.cardSlice(first: Boolean, last: Boolean, radius: Dp = Radius.lg): Modifier = drawBehind {
  val r = radius.toPx()
  val rect = Rect(0f, if (first) 0f else -r * 2, size.width, if (last) size.height else size.height + r * 2)
  val path = Path().apply { addRoundRect(RoundRect(rect, CornerRadius(r))) }
  clipRect(0f, 0f, size.width, size.height) {
    drawPath(path, Palette.card)
    drawPath(path, Color.Black.copy(alpha = 0.08f), style = Stroke(0.5.dp.toPx()))
  }
}.clip(SliceShape(first, last, radius))

/** 一截白卡的形状（点按的范围、里面内容的裁切跟着它） */
private class SliceShape(val first: Boolean, val last: Boolean, val radius: Dp) : androidx.compose.ui.graphics.Shape {
  override fun createOutline(size: Size, layoutDirection: androidx.compose.ui.unit.LayoutDirection, density: androidx.compose.ui.unit.Density): androidx.compose.ui.graphics.Outline {
    val r = with(density) { radius.toPx() }
    val top = if (first) CornerRadius(r) else CornerRadius.Zero
    val bottom = if (last) CornerRadius(r) else CornerRadius.Zero
    return androidx.compose.ui.graphics.Outline.Rounded(RoundRect(Rect(Offset.Zero, size), topLeft = top, topRight = top, bottomRight = bottom, bottomLeft = bottom))
  }
}
