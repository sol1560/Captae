package app.captae.app.ui.search

import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import kotlinx.coroutines.delay

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import app.captae.app.R
import app.captae.app.core.RemoteRuntime
import app.captae.app.core.clock
import app.captae.app.model.CueHit
import app.captae.app.model.FrameHit
import app.captae.app.ui.parts.SectionLabel
import app.captae.glass.controls.pressScale
import app.captae.glass.theme.PressFill
import app.captae.glass.theme.monospaced
import uniffi.captae_mobile.Capability
import app.captae.app.model.Asset
import app.captae.app.model.Computer
import app.captae.app.model.DownloadItem
import app.captae.app.model.Where
import app.captae.app.model.percent
import app.captae.app.ui.downloads.JobView
import app.captae.app.ui.downloads.siteLabel
import app.captae.app.ui.downloads.viewOf
import app.captae.app.ui.parts.Thumb
import app.captae.app.ui.parts.WaveformCover
import app.captae.app.ui.parts.dotJoin
import app.captae.app.ui.parts.plural
import app.captae.app.ui.parts.str
import app.captae.glass.controls.Radius
import app.captae.glass.controls.cardShadow
import app.captae.glass.icons.Icon
import app.captae.glass.icons.Sym
import app.captae.glass.nav.GlassScaffold
import app.captae.glass.nav.TitleMode
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import app.captae.glass.theme.monospacedDigit
import app.captae.glass.theme.weight

/** 一条搜索结果：在哪台设备上（电脑 / 这台手机） */
private class Hit(val thumb: String?, val audio: Boolean, val title: String, val onMac: Boolean, val device: String, val detail: String, val onClick: () -> Unit)

/**
 搜索标签（BRIEF 2.2、5.1 的 12；1.0 照 iOS 的 `SearchView.swift`）：一个框，四种命中，分开摆：
 - 下载（任务的标题、来源）、素材库（标题、来源、标签）：手机上的自己搜，电脑上的交给电脑搜（不受素材库分页影响）；
 - 台词（哪一句、第几秒）、画面相近的（哪一帧、第几秒）：手机不建索引，发给电脑去搜。点一条就打开那条素材、从那一秒播。
   画面是按画面内容找的，不一定都对，所以单独一组、标成「画面相近的」，不当成精确结果摆。
 台词、画面这两组只在有电脑会的时候才有（[can]）：电脑端太旧时提示里不写、结果里没有，只搜标题。
 结果每条注明在哪台设备（图标 + 设备名）和状态 / 格式。搜索框在内容最上面（内容层的浅灰框，不是玻璃）。
 跟着打字变的东西不做动画（MOTION 1.4）；封面、那一帧的小图读到时淡入（[Thumb]）。
 */
@Composable
fun SearchScreen(
  initialQuery: String,
  items: List<DownloadItem>,
  phone: List<Asset>,
  /** 现在看的那台电脑（提示里写它的名字） */
  mac: Computer?,
  /** 配对过的每一台（搜在线的那几台；电脑上的结果写各自的名字） */
  macs: List<Computer>,
  macAssets: List<Asset>,
  /** 真数据：手机素材库按词查（核心搜标题、简介、标签、来源）；演示数据时为空，就在 phone、macAssets 里筛 */
  searchPhone: (suspend (String) -> List<Asset>)? = null,
  /** 这台电脑会不会搜台词、搜画面（演示数据时都不会） */
  can: (device: String, Capability) -> Boolean = { _, _ -> false },
  onOpenJob: (DownloadItem) -> Unit,
  /** seek：从第几秒播（台词、画面命中） */
  onOpenAsset: (Asset, remote: Boolean, seek: Double?) -> Unit,
) {
  var query by rememberSaveable { mutableStateOf(initialQuery) }
  val q = query.trim()
  val real = searchPhone != null
  fun hit(vararg s: String) = s.any { it.contains(q, ignoreCase = true) }
  // 按词查手机素材库：打字停 200 毫秒再查（跟着打字变的东西不动画，MOTION 1.4）
  var found by remember { mutableStateOf<List<Asset>>(emptyList()) }
  if (searchPhone != null) LaunchedEffect(q) {
    if (q.isEmpty()) { found = emptyList(); return@LaunchedEffect }
    delay(200)
    found = searchPhone(q)
  }
  // 电脑那一半：标题、台词、画面。打字停 250 毫秒再搜；哪几台在线变了再搜一次
  val online = macs.filter { it.online && it.id.isNotEmpty() }.map { it.id }
  var remote by remember { mutableStateOf(RemoteRuntime.Found()) }
  if (real) LaunchedEffect(q, online.joinToString()) {
    if (q.isEmpty() || online.isEmpty()) { remote = RemoteRuntime.Found(); return@LaunchedEffect }
    delay(250)
    val r = RemoteRuntime.search(q, online)
    remote = r
    // 封面、画面命中的那一帧：一张张要，要到一张换上一张（那一帧没取到之前垫着封面）
    val covers = mutableMapOf<Pair<String?, Long>, String?>()
    suspend fun cover(a: Asset): String? = a.thumb ?: covers.getOrPut(a.device to a.id) { a.device?.let { RemoteRuntime.thumbnail(it, a.id) } }
    for ((i, a) in r.assets.withIndex()) {
      if (a.thumb != null || a.kind == "audio") continue
      val t = cover(a) ?: continue
      remote = remote.copy(assets = remote.assets.mapIndexed { j, x -> if (j == i) x.copy(thumb = t) else x })
    }
    for ((i, f) in r.frames.withIndex()) {
      val t = cover(f.asset)
      if (t != null && f.asset.thumb == null) remote = remote.copy(frames = remote.frames.mapIndexed { j, x -> if (j == i) x.copy(asset = x.asset.copy(thumb = t)) else x })
      val shot = f.asset.device?.let { RemoteRuntime.frame(it, f.asset, f.time) } ?: continue
      remote = remote.copy(frames = remote.frames.mapIndexed { j, x -> if (j == i) x.copy(thumb = shot) else x })
    }
  }
  val canCues = macs.any { can(it.id, Capability.CUES_SEARCH) }
  val canFrames = macs.any { can(it.id, Capability.FRAMES_SEARCH) }
  val phoneName = str(R.string.device_phone)
  fun macName(id: String?) = macs.firstOrNull { it.id == id }?.name ?: mac?.name.orEmpty()
  val jobHits = if (q.isEmpty()) emptyList() else items.filter { hit(it.job.title, siteLabel(it.job), it.job.src) }.map { item ->
    val onMac = item.where == Where.Computer
    Hit(item.job.thumb, item.job.audio, item.job.title, onMac, if (onMac) macName(item.device) else phoneName, jobState(item)) { onOpenJob(item) }
  }
  // 素材：先手机上的、再电脑上的；同名的两台都列出来（在哪台设备上不一样）
  val macHits = if (real) remote.assets else if (mac == null) emptyList() else macAssets.filter { hit(it.title, it.src) }
  val assetHits = if (q.isEmpty()) emptyList() else
    (if (real) found else phone.filter { hit(it.title, it.src) }).map { a -> Hit(a.thumb, a.kind == "audio", a.title, false, phoneName, dotJoin(a.fmt, a.dur)) { onOpenAsset(a, false, null) } } +
      macHits.map { a -> Hit(a.thumb, a.kind == "audio", a.title, true, macName(a.device), dotJoin(a.fmt, a.dur)) { onOpenAsset(a, true, null) } }
  val cueHits = if (q.isEmpty()) emptyList() else remote.cues
  val frameHits = if (q.isEmpty()) emptyList() else remote.frames
  val state = rememberLazyListState()
  GlassScaffold(title = str(R.string.search_title), titleMode = TitleMode.Inline) { padding ->
    LazyColumn(
      Modifier.fillMaxSize(),
      state = state,
      contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = padding.calculateTopPadding() + 6.dp, bottom = padding.calculateBottomPadding() + 20.dp),
    ) {
      // 搜索框里的提示：电脑会搜什么就写什么（电脑端太旧时只搜得了标题）
      item(key = "field") { SearchField(query, { query = it }, str(if (canFrames) R.string.search_prompt_frames else if (canCues) R.string.search_prompt_cues else R.string.search_placeholder)) }
      when {
        q.isEmpty() -> item(key = "hint") { SearchHint(mac, canCues, canFrames) }
        jobHits.isEmpty() && assetHits.isEmpty() && cueHits.isEmpty() && frameHits.isEmpty() -> item(key = "none") {
          Column(Modifier.fillMaxWidth().padding(top = 80.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(Sym.magnifyingglass, size = 36.dp, tint = Palette.ink4)
            Text(str(R.string.search_none, q), style = CaptaeType.headline, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp))
          }
        }
        else -> {
          if (jobHits.isNotEmpty()) {
            item(key = "h-jobs") { SectionLabel(str(R.string.search_downloads), str(R.string.search_count_jobs, jobHits.size), LabelPad) }
            item(key = "jobs") { ResultCard(jobHits) }
          }
          if (assetHits.isNotEmpty()) {
            item(key = "h-assets") { SectionLabel(str(R.string.search_library), plural(R.plurals.search_count_assets, assetHits.size), LabelPad) }
            item(key = "assets") { ResultCard(assetHits) }
          }
          if (cueHits.isNotEmpty()) {
            item(key = "h-cues") { SectionLabel(str(R.string.search_cues), plural(R.plurals.search_count_cues, cueHits.size), LabelPad) }
            item(key = "cues") {
              Column(Modifier.fillMaxWidth().cardShadow().clip(RoundedCornerShape(Radius.lg)).background(Palette.card)) {
                cueHits.forEachIndexed { i, h ->
                  if (i > 0) Box(Modifier.padding(start = 12.dp).fillMaxWidth().height(0.5.dp).background(Palette.line2))
                  CueHitRow(h, q) { onOpenAsset(h.asset, true, h.cue.start) }
                }
              }
            }
          }
          if (frameHits.isNotEmpty()) {
            // 标题右边那句照 iOS：按画面内容找的，不一定都对
            item(key = "h-frames") { SectionLabel(str(R.string.search_frames), str(R.string.search_frames_note), LabelPad) }
            item(key = "frames") {
              Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for (row in frameHits.chunked(2)) {
                  Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    // 图片素材的命中没有「第几秒」：只是打开它
                    for (h in row) FrameTile(h, Modifier.weight(1f)) { onOpenAsset(h.asset, true, if (h.asset.kind == "image") null else h.time) }
                    if (row.size == 1) Box(Modifier.weight(1f))
                  }
                }
              }
            }
          }
          // 最下面一行：台词和画面是哪台搜的
          if (mac != null && (cueHits.isNotEmpty() || frameHits.isNotEmpty())) item(key = "note") {
            Text(
              str(if (frameHits.isEmpty()) R.string.search_note_cues else R.string.search_note_all, mac.name),
              style = CaptaeType.caption, color = Palette.ink4, modifier = Modifier.padding(start = 4.dp, top = 14.dp),
            )
          }
        }
      }
    }
  }
}

/** 一段小标题的位置 */
private val LabelPad = Modifier.padding(start = 4.dp, top = 18.dp, bottom = 8.dp)

/** 还没打字：说清楚能搜什么、台词和画面是谁搜的（照 iOS；电脑不会的那一行不出现） */
@Composable
private fun SearchHint(mac: Computer?, canCues: Boolean, canFrames: Boolean) {
  Column(Modifier.padding(start = 4.dp, end = 4.dp, top = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
    Text(str(R.string.search_hint_title), style = CaptaeType.subheadline.weight(FontWeight.Medium), color = Palette.ink2)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
      HintLine(Sym.textAlignleft, str(R.string.search_hint_basic))
      if (canCues) HintLine(Sym.captionsBubble, str(R.string.search_hint_cues))
      if (canFrames) HintLine(Sym.photo, str(R.string.search_hint_frames))
    }
    if (mac == null) Text(str(R.string.search_hint_pair), style = CaptaeType.footnote, color = Palette.ink3)
    // 电脑端太旧（不会搜台词）时这一行不出现：只搜得了标题
    else if (canCues) Text(str(if (canFrames) R.string.search_hint_remote_all else R.string.search_hint_remote_cues, mac.name), style = CaptaeType.footnote, color = Palette.ink3)
  }
}

@Composable
private fun HintLine(sf: String, text: String) {
  Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
    Box(Modifier.width(20.dp).padding(top = 2.dp), contentAlignment = Alignment.Center) { Icon(sf, size = 16.dp, tint = Palette.ink3) }
    Text(text, style = CaptaeType.subheadline, color = Palette.ink2)
  }
}

/** 一句台词命中：左边是第几秒（等宽数字的小凹面），右边这一句（搜的词加重，不上色）和下面一行哪条素材 */
@Composable
private fun CueHitRow(h: CueHit, query: String, onClick: () -> Unit) {
  val sentence = remember(h.cue.text, query) {
    buildAnnotatedString {
      append(h.cue.text)
      var from = 0
      while (query.isNotEmpty()) {
        val i = h.cue.text.indexOf(query, from, ignoreCase = true)
        if (i < 0) break
        addStyle(SpanStyle(fontWeight = FontWeight.Medium, color = Palette.ink), i, i + query.length)
        from = i + query.length
      }
    }
  }
  Row(
    Modifier.fillMaxWidth().clickable(interactionSource = null, indication = PressFill, role = Role.Button, onClick = onClick).padding(horizontal = 12.dp, vertical = 10.dp).semantics(mergeDescendants = true) {},
    horizontalArrangement = Arrangement.spacedBy(10.dp),
  ) {
    Box(Modifier.padding(top = 1.dp).clip(RoundedCornerShape(5.dp)).background(Palette.well).padding(horizontal = 6.dp, vertical = 3.dp)) {
      Text(clock(h.cue.start), style = CaptaeType.caption2.monospaced().weight(FontWeight.Medium), color = Palette.ink2, maxLines = 1)
    }
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
      Text(sentence, style = CaptaeType.subheadline, color = Palette.ink2)
      Text(h.asset.title, style = CaptaeType.footnote, color = Palette.ink3, maxLines = 1)
    }
  }
}

/** 画面相近的一张：那一帧的小图（没取到之前垫素材的封面）+ 右下角第几秒，下面一行素材名。按下缩到 .98（素材卡，MOTION j） */
@Composable
private fun FrameTile(h: FrameHit, modifier: Modifier = Modifier, onClick: () -> Unit) {
  val label = str(R.string.search_frame_a11y, h.asset.title, clock(h.time))
  val source = remember { MutableInteractionSource() }
  Column(
    modifier
      .pressScale(source, 0.98f)
      .clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
      .clearAndSetSemantics { contentDescription = label },
    verticalArrangement = Arrangement.spacedBy(4.dp),
  ) {
    Thumb(h.thumb ?: h.asset.thumb, Modifier.fillMaxWidth().aspectRatio(16f / 9f), dur = if (h.asset.kind == "image") "" else clock(h.time), plat = h.asset.plat, corner = Radius.sm)
    Text(h.asset.title, style = CaptaeType.caption, color = Palette.ink3, maxLines = 1)
  }
}

/** 任务在搜索结果里的一句状态（和 iOS 同一套说法） */
@Composable
private fun jobState(item: DownloadItem): String = when (viewOf(item.job)) {
  JobView.Dl, JobView.Merge -> item.job.percent()
  JobView.Pause -> str(R.string.job_paused)
  JobView.Queue, JobView.Starting -> str(R.string.job_queued)
  JobView.Pick -> str(R.string.search_state_pick)
  JobView.Choose -> str(R.string.search_state_choose)
  JobView.Probe -> str(R.string.search_state_probe)
  JobView.Done -> str(R.string.search_state_done)
  else -> str(R.string.search_state_failed)
}

/** 搜索框：浅灰圆角框（内容里的，不是玻璃），左边放大镜，有字时右边清除 */
@Composable
private fun SearchField(value: String, onChange: (String) -> Unit, placeholder: String) {
  val clear = str(R.string.search_clear)
  Row(
    Modifier
      .fillMaxWidth()
      .heightIn(min = 44.dp)
      .clip(RoundedCornerShape(22.dp))
      .background(Palette.select)
      .padding(start = 14.dp, end = 6.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Icon(Sym.magnifyingglass, size = 18.dp, tint = Palette.ink3)
    BasicTextField(
      value = value,
      onValueChange = onChange,
      singleLine = true,
      textStyle = CaptaeType.body.copy(color = Palette.ink),
      cursorBrush = SolidColor(Palette.accent),
      keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
      modifier = Modifier.weight(1f).padding(vertical = 10.dp).semantics { contentDescription = placeholder },
      decorationBox = { inner ->
        Box(contentAlignment = Alignment.CenterStart) {
          // 提示放不下时折成两行（系统字号调大、「Titres, dialogues, images」），框跟着长高
          if (value.isEmpty()) Text(placeholder, style = CaptaeType.body, color = Palette.ink3, maxLines = 2)
          inner()
        }
      },
    )
    if (value.isNotEmpty()) {
      Box(
        Modifier.size(32.dp).clip(CircleShape).clickable(role = Role.Button) { onChange("") }.semantics { contentDescription = clear },
        contentAlignment = Alignment.Center,
      ) {
        Icon(Sym.xmarkCircle, size = 18.dp, tint = Palette.ink3)
      }
    }
  }
}

/** 一张白卡里的一组结果，行间细线 */
@Composable
private fun ResultCard(hits: List<Hit>) {
  Column(Modifier.fillMaxWidth().cardShadow().clip(RoundedCornerShape(Radius.lg)).background(Palette.card)) {
    hits.forEachIndexed { i, h ->
      if (i > 0) Box(Modifier.padding(start = 88.dp).fillMaxWidth().height(0.5.dp).background(Palette.line2))
      ResultRow(h, h.device)
    }
  }
}

/** 一条：封面小图 + 标题 +「设备图标 设备名 · 状态或格式」+ 右边小箭头 */
@Composable
private fun ResultRow(h: Hit, device: String) {
  Row(
    Modifier
      .fillMaxWidth()
      .clickable(interactionSource = null, indication = PressFill, role = Role.Button, onClick = h.onClick)
      .padding(horizontal = 12.dp, vertical = 10.dp)
      .semantics(mergeDescendants = true) {},
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
  ) {
    val cover = Modifier.width(64.dp).height(36.dp)
    if (h.audio) WaveformCover(cover, corner = 6.dp) else Thumb(h.thumb, cover, corner = 6.dp)
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
      Text(h.title, style = CaptaeType.subheadline.weight(FontWeight.Medium), maxLines = 2)
      Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
        Icon(if (h.onMac) Sym.laptopcomputer else Sym.iphone, size = 13.dp, tint = Palette.ink3, modifier = Modifier.padding(top = 2.dp))
        Text(dotJoin(device, h.detail), style = CaptaeType.footnote.monospacedDigit(), color = Palette.ink3, maxLines = 2)
      }
    }
    Icon(Sym.chevronRight, size = 15.dp, weight = FontWeight.SemiBold, tint = Palette.ink4)
  }
}
