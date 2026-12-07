@file:OptIn(ExperimentalLayoutApi::class)

package app.captae.app.ui.library

import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.platform.LocalContext
import androidx.media3.common.util.UnstableApi
import app.captae.app.R
import app.captae.app.ui.downloads.localSiteName
import app.captae.app.core.CaptaeRuntime
import app.captae.app.core.RemoteRuntime
import app.captae.app.model.Cue
import app.captae.app.play.PlayBlock
import app.captae.app.play.Stage
import app.captae.app.ui.parts.Ease
import app.captae.app.ui.parts.MetaFlow
import app.captae.app.ui.parts.SectionLabel
import app.captae.app.ui.parts.StatusLine
import app.captae.app.ui.parts.Tone
import app.captae.app.ui.parts.springOf
import app.captae.app.ui.LocalAssetActions
import app.captae.app.ui.parts.rememberCover
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.painter.BitmapPainter
import app.captae.app.ui.parts.plural
import app.captae.app.ui.parts.str
import androidx.compose.foundation.background
import android.os.Build
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import app.captae.app.ui.parts.stillRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import app.captae.app.model.Asset
import app.captae.app.ui.parts.Thumb
import app.captae.app.ui.parts.WaveformCover
import app.captae.glass.controls.GroupedSection
import app.captae.glass.controls.EqualGrid
import app.captae.glass.controls.pressScale
import androidx.compose.foundation.interaction.MutableInteractionSource
import app.captae.glass.controls.PrimaryButton
import app.captae.glass.controls.ProgressBar
import app.captae.glass.controls.Radius
import app.captae.glass.controls.SecondaryButton
import app.captae.glass.controls.TrailingAction
import app.captae.glass.controls.cardShadow
import app.captae.glass.icons.Icon
import app.captae.glass.icons.Sym
import app.captae.glass.nav.BackButton
import app.captae.glass.nav.GlassScaffold
import app.captae.glass.nav.TitleMode
import app.captae.glass.nav.rememberScrollPosition
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import app.captae.glass.theme.monospaced
import app.captae.glass.theme.monospacedDigit
import app.captae.glass.theme.weight

/**
 素材详情（BRIEF 04，桌面端素材库右栏的手机版）：推进来的一页。版式照 iOS（BRIEF 2.8 第 8 条；1.0 照 `AssetStage.swift` 普通手机的样子）：
 - 顶上钉着一块预览（[PlayerBox]）：16:9 封面铺满宽，导航栏和状态栏那一段是封面顶边往上翻过来、模糊的延伸
   （iOS `backgroundExtensionEffect()` 的做法，颜色来自封面本身，BRIEF 2.6）；返回是左上的圆形玻璃按钮。
   点播放就在这里放（1.0，以前是交给别的 App 打开）：电脑上的素材边下边播，这台手机上的放文件。放起来以后延伸收掉（和 iOS 一样），
   画面上不放玻璃。音频没有封面：波形占位，不加延伸。
 - 下面滚动：来源和格式一行、放不了时的说明、标题和简介、操作、逐句字幕、信息、标签。
   - remote = false：手机上的，一排四个方块：分享 / 发到电脑 / 在「文件」中查看 / 删除（删除红字）；
   - remote = true：电脑上的，「存到手机」（主按钮）+ 分享链接；saving 不为空时主按钮变成进度。
 - 逐句字幕（1.0）：电脑上的向电脑要（电脑端太旧不会时就没有这一块），这台手机上的读自己的素材库。没有字幕时不出这一块。
   播放时提到最上面，正在说的那一句标出来、列表跟着走；点一句跳到那里（没在放就从那一句开始放）。
 Android 这一版没有剪辑页，所以没有 iOS 那颗「剪辑」按钮。
 */
@OptIn(UnstableApi::class)
@Composable
fun AssetDetailScreen(
  asset: Asset,
  remote: Boolean,
  saving: Float?,
  macName: String?,
  onBack: () -> Unit,
  saved: Boolean = false,
  /** 电脑上的素材：在哪台电脑上、它现在连不连得上 */
  device: String? = null,
  online: Boolean = true,
  /** 一打开就从第几秒放（从搜索的台词、画面命中点进来） */
  seek: Double? = null,
  demo: Boolean = false,
  /** [seek] 用过了：叫外面把它从这一页的记录里去掉（只管这一次，见下面） */
  onSeekUsed: () -> Unit = {},
) {
  val context = LocalContext.current
  val act = LocalAssetActions.current
  val list = rememberLazyListState()
  val key = remember(asset.id, device, remote) { Stage.Key(if (remote) device else null, asset.id) }
  val here = Stage.current == key
  val prep = Stage.prepOf(key)
  val audio = asset.kind == "audio"
  // 能不能点播放：演示数据不放；电脑上的要知道是哪台
  val canPlay = !demo && (!remote || device != null)
  val play: (Double?) -> Unit = { at -> if (canPlay) Stage.play(context, key.device, asset, at) }
  // 从搜索的台词、画面命中点进来：从那一秒开始放。只放这一次：放了就告诉外面把 seek 清掉。
  // 这一页不在屏幕上时（切到别的标签）是整个拆掉的，回来重新组合；seek 还留着的话，每回来一次就从那一秒自动放一遍
  LaunchedEffect(key, seek) {
    if (seek != null) {
      play(seek)
      onSeekUsed()
    }
  }
  // 离开这一页就停：不然声音还在响，却没有哪里能让它停
  DisposableEffect(key) { onDispose { Stage.stop(key) } }

  // 逐句字幕：能力变了（电脑端刚升级）、电脑刚连上时再问一次；问到过就不再问
  val capsTick by RemoteRuntime.capsTick.collectAsState()
  var cues by remember(key) { mutableStateOf<List<Cue>>(emptyList()) }
  if (!demo) LaunchedEffect(key, capsTick, online) {
    if (cues.isNotEmpty()) return@LaunchedEffect
    val dev = key.device
    // 电脑上的素材却不知道是哪台（那台刚被删掉）：没有字幕。不能拿它的编号去读这台手机的素材库，那是另一条素材
    cues = when {
      dev != null -> RemoteRuntime.cues(dev, asset.id).orEmpty()
      remote -> emptyList()
      else -> CaptaeRuntime.cues(asset.id)
    }
  }
  // 说到哪一句了：正在说的；两句之间的空当里是刚说完的那一句
  val speaking by remember(cues, here) {
    derivedStateOf {
      if (!here) null else (Stage.positionMs / 1000.0).let { t -> cues.indexOfLast { it.start <= t }.takeIf { it >= 0 } }
    }
  }
  val note = prep is Stage.Prep.Unplayable || prep is Stage.Prep.Failed
  // 字幕的第一句是列表里的第几项（跟着滚要用）：前面是来源那一行、说明、标题、操作、小标题
  val cueBase = 1 + (if (note) 1 else 0) + (if (here) 0 else 2) + 1
  // 开始放：字幕提到了最上面，列表回到顶
  LaunchedEffect(here) { if (here) list.scrollToItem(0) }
  // 手指上一次动这个列表是什么时候：刚动过的 4 秒里不抢着滚回正在说的那一句（和 iOS 一样）
  var touchedAt by remember { mutableLongStateOf(0L) }
  LaunchedEffect(list) {
    list.interactionSource.interactions.collect { if (it is DragInteraction.Start) touchedAt = SystemClock.uptimeMillis() }
  }
  // 正在说的一句跟着走：换了一句就把它带到中间，弹簧 0.3s、不回弹（MOTION 4.1「素材详情里正在说的一句跟着滚」）；
  // 那一句不在屏幕上（拖了进度条、点了很远的一句）就直接到位。系统「移除动画」时都是直接到位
  LaunchedEffect(speaking, cues) {
    val i = speaking ?: return@LaunchedEffect
    if (SystemClock.uptimeMillis() - touchedAt < 4000) return@LaunchedEffect
    val info = list.layoutInfo
    val visible = info.viewportSize.height - info.beforeContentPadding - info.afterContentPadding
    val item = info.visibleItemsInfo.firstOrNull { it.index == cueBase + i }
    if (item != null) list.animateScrollBy(item.offset + item.size / 2f - visible / 2f, springOf(0.3f))
    else list.scrollToItem(cueBase + i, -(visible / 2 - 40).coerceAtLeast(0))
  }

  GlassScaffold(navigation = { BackButton(onBack) }, topEdgeEffect = false) { padding ->
    Column(Modifier.fillMaxSize()) {
      // 钉在上面的一块：导航栏那一段（状态栏 + 按钮行）和下面的预览连在一起，中间不留缝
      val top = padding.calculateTopPadding()
      // 放起来以后（有画面的）延伸收掉，导航栏那一段是页面的底色；200ms 淡出，只动透明度
      // 透明度只在绘制阶段读，要不要画只在过零的那一下变（原来在组合里读，淡出的 200ms 里这一页每帧重组，
      // 正好是播放器起播、主线程最忙的时候；课程 Performance：不要每帧走一遍状态）
      val ext = animateFloatAsState(if (audio || (here && Stage.hasVideo)) 0f else 1f, tween(200, easing = Ease.OutQuint), label = "ext")
      val extShown by remember { derivedStateOf { ext.value > 0f } }
      Box(Modifier.fillMaxWidth().height(top)) {
        if (!audio && extShown) CoverExtension(asset.thumb, top, Modifier.graphicsLayer { alpha = ext.value })
      }
      PlayerBox(asset, key, canPlay = canPlay, onPlay = { play(null) })
      Box(Modifier.weight(1f).fillMaxWidth()) {
        LazyColumn(
          Modifier.fillMaxSize(),
          state = list,
          contentPadding = PaddingValues(top = 14.dp, bottom = padding.calculateBottomPadding() + 24.dp),
        ) {
          item(key = "meta") {
            MetaFlow(listOf(localSiteName(asset.src), asset.fmt, asset.res, asset.dur), Modifier.padding(horizontal = 20.dp), style = CaptaeType.footnote.monospacedDigit())
          }
          if (note) item(key = "note") { PrepNote(prep, remote, onRetry = { play(null) }, onOpen = { act.open(asset) }, modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp)) }
          val cueSection: () -> Unit = {
            if (cues.isNotEmpty()) {
              item(key = "cue-head") {
                SectionLabel(str(R.string.cue_title), plural(R.plurals.cue_detail, cues.size), Modifier.padding(start = 20.dp, end = 20.dp, top = 18.dp, bottom = 8.dp))
              }
              cueItems(cues, speaking, horizontal = 16.dp) { cue -> if (here) Stage.seek(cue.start) else play(cue.start) }
            }
          }
          if (here) cueSection()
          item(key = "title") {
            Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 18.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Text(asset.title, style = CaptaeType.title3)
              if (asset.desc.isNotEmpty()) Text(asset.desc, style = CaptaeType.subheadline, color = Palette.ink2)
            }
          }
          item(key = "actions") {
            val m = Modifier.padding(start = 16.dp, end = 16.dp, top = 18.dp)
            if (remote) RemoteActions(asset, saving, saved, online || demo, m) else LocalActions(asset, m)
          }
          if (!here) cueSection()
          item(key = "info") { Box(Modifier.padding(top = 18.dp)) { Info(asset) } }
          if (asset.tags.isNotEmpty()) item(key = "tags") { Box(Modifier.padding(top = 18.dp)) { Tags(asset.tags) } }
        }
        // 内容从钉着的那一块下面滚过：靠边一小段淡进页面的底色，不留一条硬线（BRIEF 2.7）。没滚的时候不画
        Box(
          Modifier
            .fillMaxWidth()
            .height(14.dp)
            .graphicsLayer { alpha = if (list.firstVisibleItemIndex > 0) 1f else (list.firstVisibleItemScrollOffset / 14.dp.toPx()).coerceIn(0f, 1f) }
            .background(Brush.verticalGradient(listOf(Palette.paper, Palette.paper.copy(alpha = 0f)))),
        )
      }
    }
  }
}

/** 这条放不了、没放成：预览下面一行说清楚（电脑上的，「存到手机」就在下面；这台手机上的，给「用别的 App 打开」） */
@OptIn(UnstableApi::class)
@Composable
private fun PrepNote(prep: Stage.Prep?, remote: Boolean, onRetry: () -> Unit, onOpen: () -> Unit, modifier: Modifier = Modifier) {
  when (prep) {
    is Stage.Prep.Unplayable -> {
      val what = when (prep.block) {
        PlayBlock.Video -> str(R.string.play_what_video, prep.name)
        PlayBlock.Audio -> str(R.string.play_what_audio, prep.name)
        PlayBlock.Container -> str(R.string.play_what_container, prep.name)
      }
      StatusLine(
        str(R.string.play_unplayable), Tone.Plain, Sym.playSlash, modifier.fillMaxWidth(),
        sub = str(if (remote) R.string.play_unplayable_remote else R.string.play_unplayable_local, what),
        action = if (remote) null else str(R.string.play_open_other),
        onAction = onOpen,
      )
    }
    is Stage.Prep.Failed -> StatusLine(str(R.string.play_failed), Tone.Err, Sym.exclamationmarkCircle, modifier.fillMaxWidth(), sub = prep.why, action = str(R.string.job_retry), onAction = onRetry)
    else -> {}
  }
}

/**
 封面往上的延伸（iOS `backgroundExtensionEffect()`）：把封面上下翻过来、底边对着封面的顶边，再模糊，铺满导航栏和状态栏那一段。
 这样接缝两边是同一排像素，往上越来越糊。安卓 12 以下没有模糊，只铺翻过来的图再盖一层淡淡的底色。
 */
@Composable
private fun CoverExtension(thumb: String?, height: Dp, modifier: Modifier = Modifier) {
  val res = stillRes(thumb)
  val cover = rememberCover(if (res == null) thumb else null).image
  Box(
    modifier
      .fillMaxWidth()
      .height(height)
      .clipToBounds()
      .then(if (Build.VERSION.SDK_INT >= 31) Modifier.blur(24.dp, BlurredEdgeTreatment.Rectangle) else Modifier),
  ) {
    val painter = when {
      res != null -> painterResource(res)
      cover != null -> remember(cover) { BitmapPainter(cover) }
      else -> null
    }
    if (painter != null) {
      Image(
        painter,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier
          .align(Alignment.BottomCenter)
          .fillMaxWidth()
          .wrapContentHeight(align = Alignment.Bottom, unbounded = true)
          .aspectRatio(16f / 9f)
          .graphicsLayer { scaleY = -1f },
      )
    }
    if (Build.VERSION.SDK_INT < 31) Box(Modifier.matchParentSize().background(Palette.paper.copy(alpha = 0.35f)))
  }
}

/** 手机上的素材：一排四个方块（白卡、图标在上、字在下；字长时自己换行，四块一样高） */
@Composable
private fun LocalActions(asset: Asset, modifier: Modifier = Modifier) {
  val act = LocalAssetActions.current
  // 四个一排；一格里放不下最长的那个词（系统字号调大、「Supprimer」「Computer」）时折成两排，字不从词中间断开
  EqualGrid(modifier.fillMaxWidth(), gap = 8.dp, wrap = true) {
    ActionTile(str(R.string.ctx_share), Sym.squareAndArrowUp) { act.share(asset) }
    ActionTile(str(R.string.ctx_send_mac), Sym.squareAndArrowDown) { act.transfer(asset, false) }
    ActionTile(str(R.string.ctx_show_files), Sym.folder) { act.showFiles(asset) }
    ActionTile(str(R.string.ctx_delete), Sym.trash, danger = true) { act.delete(asset) }
  }
}

@Composable
private fun ActionTile(label: String, sf: String, danger: Boolean = false, onClick: () -> Unit = {}) {
  val c = if (danger) Palette.err else Palette.ink
  // 方块按下缩到 .98（MOTION 1.2）
  val source = remember { MutableInteractionSource() }
  Column(
    Modifier
      .pressScale(source, 0.98f)
      .heightIn(min = 76.dp)
      .cardShadow(Radius.lg)
      .clip(RoundedCornerShape(Radius.lg))
      .background(Palette.card)
      .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
      .padding(horizontal = 4.dp, vertical = 12.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
    verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
  ) {
    Icon(sf, size = 24.dp, tint = c)
    Text(label, style = CaptaeType.footnote, color = if (danger) Palette.err else Palette.ink2, textAlign = TextAlign.Center)
  }
}

/** 电脑上的素材：「存到手机」主按钮（存的时候变成进度；电脑连不上时点不了）+ 分享链接（有来源网页或下载链接才有） */
@Composable
private fun RemoteActions(asset: Asset, saving: Float?, saved: Boolean, online: Boolean, modifier: Modifier = Modifier) {
  val act = LocalAssetActions.current
  Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
    when {
      // 存到手机：从电脑下载（RemoteHub.saveToPhone，断点续传），下完存进相册 / 音乐
      saved -> SecondaryButton(str(R.string.asset_saved_phone), onClick = {}, sf = Sym.checkmarkCircle, modifier = Modifier.fillMaxWidth())
      saving == null -> PrimaryButton(str(R.string.ctx_save_phone), onClick = { act.transfer(asset, true) }, sf = Sym.squareAndArrowDown, modifier = Modifier.fillMaxWidth(), enabled = online)
      else -> SavingProgress(saving, onCancel = { act.cancelSave(asset) })
    }
    if (asset.link.isNotEmpty() || asset.url.isNotEmpty()) SecondaryButton(str(R.string.asset_share_link), onClick = { act.shareLink(asset) }, sf = Sym.link, modifier = Modifier.fillMaxWidth())
  }
}

/** 正在存到手机：主按钮的位置换成一条浅灰胶囊，里面一句话、百分比、进度条，右边「取消」 */
@Composable
private fun SavingProgress(p: Float, onCancel: () -> Unit = {}) {
  val savingLabel = str(R.string.asset_saving_a11y, (p * 100).toInt())
  val cancelSource = remember { MutableInteractionSource() }
  // 「正在存到手机 62%」加右边的「取消」：系统字号调大、译文长（Enregistrement sur votre téléphone）时左边被挤到三行、一个词拆成两截，
  // 这时「取消」换到下面一行、靠右（TrailingAction，1.0 第 5 阶段 E2）
  TrailingAction(
    Modifier
      .fillMaxWidth()
      .heightIn(min = 48.dp)
      .clip(RoundedCornerShape(24.dp))
      .background(Palette.select)
      .padding(start = 18.dp, end = 8.dp, top = 8.dp, bottom = 8.dp)
      .semantics { contentDescription = savingLabel },
    gap = 12.dp,
    actionAtEnd = true,
    action = {
      Box(
        Modifier.pressScale(cancelSource, 0.97f).clip(RoundedCornerShape(16.dp)).background(Palette.card).clickable(interactionSource = cancelSource, indication = null, role = Role.Button, onClick = onCancel).padding(horizontal = 12.dp, vertical = 7.dp),
      ) {
        Text(str(R.string.job_cancel), style = CaptaeType.footnote.weight(FontWeight.SemiBold))
      }
    },
  ) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
      Row {
        Text(str(R.string.asset_saving), style = CaptaeType.subheadline.weight(FontWeight.SemiBold), modifier = Modifier.weight(1f))
        Text("${(p * 100).toInt()}%", style = CaptaeType.subheadline.monospacedDigit().weight(FontWeight.SemiBold))
      }
      ProgressBar(p)
    }
  }
}

/** 信息（桌面端右栏「信息」：左边灰字标签、右边值；来源是蓝色等宽网址） */
@Composable
private fun Info(a: Asset) {
  val src = str(R.string.asset_src)
  val rows = listOfNotNull(
    src to (a.url.ifEmpty { localSiteName(a.src) }),
    str(R.string.asset_fmt) to a.fmt,
    a.res.takeIf { it.isNotEmpty() }?.let { str(R.string.asset_res) to it },
    a.dur.takeIf { it.isNotEmpty() }?.let { str(R.string.asset_dur) to it },
    str(R.string.asset_size) to a.size,
    a.category?.let { str(R.string.asset_category) to it },
    a.downloadedAt.takeIf { it.isNotEmpty() }?.let { str(R.string.asset_when) to it },
    a.location.takeIf { it.isNotEmpty() }?.let { str(R.string.asset_where) to it },
  )
  // 标签那一列按最宽的那个标签量：中文两三个字是 64，英文的 Resolution、Downloaded 要宽些（定死 64 时从词中间折成两行），
  // 系统字号放大也跟着；最多 140，再长的才折行
  val measurer = rememberTextMeasurer()
  val density = LocalDensity.current
  val labelWidth = remember(rows, density.density, density.fontScale) {
    with(density) { rows.maxOf { measurer.measure(it.first, CaptaeType.subheadline, maxLines = 1).size.width }.toDp() + 1.dp }.coerceIn(64.dp, 140.dp)
  }
  GroupedSection(header = str(R.string.asset_info)) {
    Column(Modifier.padding(vertical = 8.dp)) {
      for ((k, v) in rows) InfoRow(k, v, link = k == src && a.url.isNotEmpty(), labelWidth = labelWidth)
    }
  }
}

@Composable
private fun InfoRow(label: String, value: String, link: Boolean, labelWidth: Dp = 64.dp) {
  Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
    Text(label, style = CaptaeType.subheadline, color = Palette.ink3, modifier = Modifier.width(labelWidth))
    Text(
      value,
      style = if (link) CaptaeType.footnote.monospaced() else CaptaeType.subheadline.monospacedDigit(),
      color = if (link) Palette.accentInk else Palette.ink,
      modifier = Modifier.weight(1f).padding(top = if (link) 1.dp else 0.dp),
    )
  }
}

/** 标签（桌面端「短片 ×」「动画 ×」：浅灰胶囊） */
@Composable
private fun Tags(tags: List<String>) {
  Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
    Text(str(R.string.asset_tags), style = CaptaeType.footnote.weight(FontWeight.Medium), color = Palette.ink3, modifier = Modifier.padding(start = 4.dp))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
      for (t in tags) {
        Box(Modifier.clip(CircleShape).background(Palette.select).padding(horizontal = 12.dp, vertical = 6.dp)) {
          Text(t, style = CaptaeType.footnote.weight(FontWeight.Medium), color = Palette.ink2)
        }
      }
      Row(
        Modifier.clip(CircleShape).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
      ) {
        Icon(Sym.plus, size = 14.dp, tint = Palette.ink3)
        Text(str(R.string.asset_tags), style = CaptaeType.footnote, color = Palette.ink3)
      }
    }
  }
}
