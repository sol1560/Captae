package app.captae.app.ui.library

import android.content.Context
import android.view.SurfaceView
import android.view.accessibility.AccessibilityManager
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.util.UnstableApi
import app.captae.app.R
import app.captae.app.core.clock
import app.captae.app.model.Asset
import app.captae.app.play.Stage
import app.captae.app.ui.parts.Ease
import app.captae.app.ui.parts.LocalReducedMotion
import app.captae.app.ui.parts.Thumb
import app.captae.app.ui.parts.WaveformCover
import app.captae.app.ui.parts.rememberShimmerPhase
import app.captae.app.ui.parts.shimmer
import app.captae.app.ui.parts.str
import app.captae.app.ui.parts.swapBlur
import app.captae.glass.controls.pressScale
import app.captae.glass.icons.Icon
import app.captae.glass.icons.Sym
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import app.captae.glass.theme.monospacedDigit
import app.captae.glass.theme.weight
import kotlinx.coroutines.delay

/** CSS 的 `ease`：只用在透明度这类小变化上（MOTION 1.1） */
private val EaseCss = CubicBezierEasing(0.25f, 0.1f, 0.25f, 1f)

/**
 素材详情顶上的预览：16:9 的一块。没在放时是封面和播放钮；点了播放先是一句状态（正在准备 / 电脑正在换封装），
 放起来以后是画面（[VideoSurface]）和控制条（[PlayerControls]）。纯声音的没有画面，一直是波形封面，控制条常显。

 画面是一个 SurfaceView：它在窗口下面一层，玻璃采不到，所以画面上不放玻璃（PLAN 4.1）。控制条是画面上面不带玻璃的一层：
 半透明的深色圆和一条往下加深的暗角，和这一页原来的播放钮同一种做法。布局照 iOS 系统播放器的意思：
 中间「退 10 秒、播放 / 暂停、进 10 秒」，底下「播到哪、进度条、总长」。

 动效（docs/MOTION.md o「播放器」，换成手机上的写法）：
 - 控制条出现和收起只动透明度，进 150ms、退 120ms，`ease`。显示的时候：暂停着、正在拖、点过画面以后的 3 秒里、读屏开着（一直显示）。
 - 播放 ↔ 暂停的图标：图标互换 100ms（配方 c7，和任务卡上那颗同一个写法）。
 - 进度条 1:1 跟手，不加缓动；松手直接落在手停的地方，不带惯性（定的是一个时间点）。
 - 封面换成画面：第一帧出来时封面 200ms 淡出（只动透明度）。
 - 等数据超过 300ms 才出转圈（MOTION m）。
 系统「移除动画」时这些都直接到位（Android 照系统走，MOTION 4.1）；转圈停在代表帧。
 */
@OptIn(UnstableApi::class)
@Composable
fun PlayerBox(asset: Asset, stageKey: Stage.Key, canPlay: Boolean, onPlay: () -> Unit, modifier: Modifier = Modifier) {
  val here = Stage.current == stageKey
  val prep = Stage.prepOf(stageKey)
  val audio = asset.kind == "audio"
  val showVideo = here && Stage.hasVideo && !audio
  Box(modifier.fillMaxWidth().aspectRatio(16f / 9f).background(if (showVideo) Color.Black else Color.Transparent)) {
    if (showVideo) {
      val ar = Stage.aspect ?: (16f / 9f)
      // 按片子自己的比例放进 16:9 的黑底里（宽银幕上下留黑，竖的左右留黑）
      VideoSurface(
        Modifier.align(Alignment.Center).then(if (ar >= 16f / 9f) Modifier.fillMaxWidth().aspectRatio(ar) else Modifier.fillMaxHeight().aspectRatio(ar, matchHeightConstraintsFirst = true)),
      )
    }
    // 封面：没在放的时候一直在；放起来以后等第一帧出来再淡出，中间不闪黑
    val coverAlpha by animateFloatAsState(if (showVideo && Stage.started) 0f else 1f, tween(200, easing = Ease.OutQuint), label = "cover")
    if (coverAlpha > 0f) {
      val m = Modifier.fillMaxSize().graphicsLayer { alpha = coverAlpha }
      if (audio) WaveformCover(m, dur = if (here) "" else asset.dur, corner = 0.dp)
      else Thumb(asset.thumb, m, dur = if (here) "" else asset.dur, plat = asset.plat, corner = 0.dp)
    }
    when {
      prep is Stage.Prep.Checking -> PrepBadge(str(R.string.play_preparing), null, Modifier.align(Alignment.Center))
      prep is Stage.Prep.Preparing -> PrepBadge(str(R.string.play_remuxing), prep.fraction, Modifier.align(Alignment.Center))
      here -> {
        // 文件头还在路上：接着刚才那句状态，画面出来就换成控制条
        if (!Stage.started) PrepBadge(str(R.string.play_preparing), null, Modifier.align(Alignment.Center))
        else PlayerControls(audio = audio)
      }
      asset.kind != "image" -> PlayButton(enabled = canPlay, onClick = onPlay, modifier = Modifier.align(Alignment.Center))
    }
  }
}

/** 画面：一个 SurfaceView，交给整个 App 那一个播放器。在放的时候不让屏幕熄 */
@OptIn(UnstableApi::class)
@Composable
private fun VideoSurface(modifier: Modifier) {
  val playing = Stage.playing
  AndroidView(
    factory = { SurfaceView(it).also { v -> Stage.attach(v) } },
    update = { it.keepScreenOn = playing },
    onRelease = { Stage.detach(it) },
    modifier = modifier,
  )
}

/** 没在放时正中的播放钮：半透明深色圆里一个白色三角（不是玻璃）。按下缩到 .95（小圆按钮，MOTION 1.2） */
@Composable
private fun PlayButton(enabled: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
  val label = str(R.string.asset_play)
  val source = remember { MutableInteractionSource() }
  Box(
    modifier
      .pressScale(source, 0.95f)
      .size(56.dp)
      .clip(CircleShape)
      .background(Color.Black.copy(alpha = 0.32f))
      .clickable(interactionSource = source, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
      .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) {
    Icon(Sym.playFill, size = 24.dp, tint = Color.White, modifier = Modifier.padding(start = 3.dp))
  }
}

/** 预览上的一句状态（正在准备播放、电脑正在换封装）：有状态文字的等待不放转圈，让文字扫光（MOTION m） */
@Composable
private fun PrepBadge(text: String, fraction: Float?, modifier: Modifier = Modifier) {
  val reduced = LocalReducedMotion.current
  val phase = rememberShimmerPhase()
  Row(
    modifier
      .padding(horizontal = 16.dp)
      .clip(CircleShape)
      .background(Palette.card.copy(alpha = 0.94f))
      .padding(horizontal = 14.dp, vertical = 9.dp)
      .semantics(mergeDescendants = true) {},
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Text(text, style = CaptaeType.footnote.weight(FontWeight.Medium), color = Palette.ink3, maxLines = 2, modifier = Modifier.weight(1f, fill = false).shimmer(reduced, phase))
    if (fraction != null) Text("${(fraction * 100).toInt()}%", style = CaptaeType.footnote.monospacedDigit(), color = Palette.ink2, maxLines = 1)
  }
}

/** 读屏的「触摸浏览」开着：控制条一直显示（藏起来的按钮读屏找不到） */
@Composable
private fun rememberTouchExploration(): Boolean {
  val context = LocalContext.current
  return remember(context) { (context.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager)?.isTouchExplorationEnabled == true }
}

/** 画面上的控制条。见 [PlayerBox] 的说明 */
@OptIn(UnstableApi::class)
@Composable
private fun BoxScope.PlayerControls(audio: Boolean) {
  val always = audio || rememberTouchExploration()
  // 点过画面以后显示 3 秒；每碰一次控制条重新计
  var shown by remember { mutableStateOf(true) }
  var poke by remember { mutableIntStateOf(0) }
  var scrubbing by remember { mutableStateOf(false) }
  val visible = always || shown || scrubbing || !Stage.playing
  LaunchedEffect(shown, Stage.playing, scrubbing, poke) {
    if (shown && Stage.playing && !scrubbing) {
      delay(3000)
      shown = false
    }
  }
  // 暂停着的时候点过、又接着放：从这一刻起算 3 秒
  LaunchedEffect(Stage.playing) { if (Stage.playing) { shown = true; poke++ } }
  val alpha by animateFloatAsState(if (visible) 1f else 0f, tween(if (visible) 150 else 120, easing = EaseCss), label = "controls")
  // 点画面：显示 / 收起。读屏下控制条常显，这一层不用进读屏的树
  Box(
    Modifier
      .matchParentSize()
      .clickable(interactionSource = null, indication = null) { if (visible && Stage.playing) shown = false else { shown = true; poke++ } }
      .clearAndSetSemantics {},
  )
  // 等数据：超过 300ms 才出转圈（控制条收着也看得到）
  var late by remember { mutableStateOf(false) }
  LaunchedEffect(Stage.buffering) {
    late = false
    if (Stage.buffering) { delay(300); late = true }
  }
  val waiting = late && Stage.buffering
  if (waiting && !visible) Spinner(Modifier.align(Alignment.Center))
  Box(Modifier.matchParentSize().graphicsLayer { this.alpha = alpha }) {
    // 整块压暗一点，底下再一条往下加深的暗角：白色的图标和时间在亮的画面上也看得清
    Box(Modifier.matchParentSize().background(Color.Black.copy(alpha = if (audio) 0f else 0.22f)))
    Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(72.dp).background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.5f)))))
    Row(Modifier.align(Alignment.Center), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(22.dp)) {
      RoundIcon(Sym.gobackward10, str(R.string.play_back10), enabled = visible, onClick = { Stage.skip(-10_000); poke++ })
      // 播放 / 暂停 / 从头放。等数据时这颗里面是转圈
      val state = when { Stage.ended -> 2; Stage.playing -> 1; else -> 0 }
      val label = when (state) { 2 -> str(R.string.play_replay); 1 -> str(R.string.job_pause); else -> str(R.string.asset_play) }
      val source = remember { MutableInteractionSource() }
      Box(
        Modifier
          .pressScale(source, 0.95f)
          .size(56.dp)
          .clip(CircleShape)
          .background(Color.Black.copy(alpha = 0.45f))
          .clickable(interactionSource = source, indication = null, enabled = visible, role = Role.Button) { Stage.toggle(); poke++ }
          .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
      ) {
        if (waiting) Spinner() else {
          val reduced = LocalReducedMotion.current
          AnimatedContent(
            targetState = state,
            transitionSpec = {
              val t = tween<Float>(100, easing = Ease.OutQuint)
              if (reduced) fadeIn(t) togetherWith fadeOut(t)
              else (fadeIn(t) + scaleIn(t, initialScale = 0.5f)) togetherWith (fadeOut(t) + scaleOut(t, targetScale = 0.5f))
            },
            label = "playPause",
          ) { s ->
            Box(if (reduced) Modifier else swapBlur(100)) {
              when (s) {
                2 -> Icon(Sym.arrowClockwise, size = 24.dp, weight = FontWeight.SemiBold, tint = Color.White)
                1 -> Icon(Sym.pauseFill, size = 24.dp, tint = Color.White)
                else -> Icon(Sym.playFill, size = 24.dp, tint = Color.White, modifier = Modifier.padding(start = 3.dp))
              }
            }
          }
        }
      }
      RoundIcon(Sym.goforward10, str(R.string.play_forward10), enabled = visible, onClick = { Stage.skip(10_000); poke++ })
    }
    // 底下：播到哪、进度条、总长
    val scrub = remember { mutableFloatStateOf(-1f) }
    val now by remember { derivedStateOf { clock((if (scrub.floatValue >= 0f) scrub.floatValue * Stage.durationMs else Stage.positionMs.toFloat()) / 1000.0) } }
    Row(
      Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = 14.dp),
      verticalAlignment = Alignment.CenterVertically,
      horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
      val time = CaptaeType.caption.monospacedDigit().weight(FontWeight.Medium)
      Text(now, style = time, color = Color.White, maxLines = 1)
      Scrubber(scrub, enabled = visible, onScrubbing = { scrubbing = it; if (!it) poke++ }, modifier = Modifier.weight(1f))
      Text(if (Stage.durationMs > 0) clock(Stage.durationMs / 1000.0) else "--:--", style = time, color = Color.White.copy(alpha = 0.8f), maxLines = 1)
    }
  }
}

/** 画面上的图标钮（退 10 秒、进 10 秒）：图标 26，点按区 44 */
@Composable
private fun RoundIcon(sf: String, label: String, enabled: Boolean, onClick: () -> Unit) {
  val source = remember { MutableInteractionSource() }
  Box(
    Modifier
      .pressScale(source, 0.95f)
      .size(44.dp)
      .clip(CircleShape)
      .clickable(interactionSource = source, indication = null, enabled = enabled, role = Role.Button, onClick = onClick)
      .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) {
    Icon(sf, size = 26.dp, weight = FontWeight.Medium, tint = Color.White)
  }
}

/**
 进度条：细线 3 高（底白 30%、缓冲到哪白 45%、播到哪白），一个圆点；点按区 44 高。
 跟手的那一段位置 = 手指在哪，没有缓动、没有弹簧；松手就跳到那一秒（不带惯性，停在手停的地方）。拖的时候圆点大一点（160ms ease-out-quad，按压的反馈）。
 播到哪、缓冲到哪每一帧问一次播放器，只在绘制阶段读：播放时不重组。
 [scrub]：正在拖时是 0–1 的位置，没在拖是 -1（旁边的时间跟着它写）
 */
@OptIn(UnstableApi::class)
@Composable
private fun Scrubber(scrub: androidx.compose.runtime.MutableFloatState, enabled: Boolean, onScrubbing: (Boolean) -> Unit, modifier: Modifier = Modifier) {
  val live = remember { mutableFloatStateOf(0f) }
  val buffered = remember { mutableFloatStateOf(0f) }
  LaunchedEffect(Unit) {
    while (true) {
      withFrameNanos { }
      val d = Stage.durationMs
      if (d > 0) {
        live.floatValue = (Stage.positionNow().toFloat() / d).coerceIn(0f, 1f)
        buffered.floatValue = (Stage.bufferedNow().toFloat() / d).coerceIn(0f, 1f)
      }
    }
  }
  val grow = remember { Animatable(0f) }
  val dragging = scrub.floatValue >= 0f
  LaunchedEffect(dragging) { grow.animateTo(if (dragging) 1f else 0f, tween(160, easing = Ease.OutQuad)) }
  val label = str(R.string.play_progress)
  val state = "${clock(Stage.positionMs / 1000.0)} / ${clock(Stage.durationMs / 1000.0)}"
  Canvas(
    modifier
      .height(44.dp)
      // 两头离屏幕边不远：这一条上的横向拖动不让给系统的返回手势
      .systemGestureExclusion()
      .pointerInput(enabled) {
        if (!enabled) return@pointerInput
        val inset = THUMB.toPx()
        fun at(x: Float) = ((x - inset) / (size.width - inset * 2)).coerceIn(0f, 1f)
        awaitEachGesture {
          val down = awaitFirstDown()
          if (Stage.durationMs <= 0) return@awaitEachGesture
          down.consume()
          scrub.floatValue = at(down.position.x)
          onScrubbing(true)
          drag(down.id) { change ->
            scrub.floatValue = at(change.position.x)
            change.consume()
          }
          val to = scrub.floatValue
          Stage.seekMs((to * Stage.durationMs).toLong())
          // 先把「播到哪」摆到手停的地方再放开，圆点不会跳回旧位置一帧
          live.floatValue = to
          scrub.floatValue = -1f
          onScrubbing(false)
        }
      }
      .semantics {
        contentDescription = label
        stateDescription = state
        progressBarRangeInfo = ProgressBarRangeInfo(if (Stage.durationMs > 0) Stage.positionMs.toFloat() / Stage.durationMs else 0f, 0f..1f)
        setProgress { v -> Stage.seekMs((v.coerceIn(0f, 1f) * Stage.durationMs).toLong()); true }
      },
  ) {
    val inset = THUMB.toPx()
    val w = size.width - inset * 2
    val y = size.height / 2
    val h = 3.dp.toPx()
    val r = CornerRadius(h / 2)
    val p = if (scrub.floatValue >= 0f) scrub.floatValue else live.floatValue
    drawRoundRect(Color.White.copy(alpha = 0.3f), topLeft = Offset(inset, y - h / 2), size = Size(w, h), cornerRadius = r)
    drawRoundRect(Color.White.copy(alpha = 0.45f), topLeft = Offset(inset, y - h / 2), size = Size(w * buffered.floatValue.coerceAtLeast(p), h), cornerRadius = r)
    drawRoundRect(Color.White, topLeft = Offset(inset, y - h / 2), size = Size(w * p, h), cornerRadius = r)
    drawCircle(Color.White, radius = (5.dp + 3.dp * grow.value).toPx(), center = Offset(inset + w * p, y))
  }
}

/** 进度条两头给圆点留的位置（拖的时候圆点半径 8） */
private val THUMB: Dp = 8.dp

/** 转圈：四分之三圈白线，0.8 秒一圈，匀速（MOTION 1.1：转圈用 linear）。「移除动画」时停着不转 */
@Composable
private fun Spinner(modifier: Modifier = Modifier, size: Dp = 26.dp) {
  val reduced = LocalReducedMotion.current
  val angle = if (reduced) null else rememberInfiniteTransition(label = "spin").animateFloat(0f, 360f, infiniteRepeatable(tween(800, easing = LinearEasing)), label = "spinAngle")
  val label = str(R.string.play_buffering)
  Canvas(modifier.size(size).semantics { contentDescription = label }) {
    val stroke = 2.5.dp.toPx()
    rotate(angle?.value ?: 0f) {
      drawArc(Color.White, startAngle = -90f, sweepAngle = 270f, useCenter = false, topLeft = Offset(stroke / 2, stroke / 2), size = Size(this.size.width - stroke, this.size.height - stroke), style = Stroke(stroke, cap = StrokeCap.Round))
    }
  }
}
