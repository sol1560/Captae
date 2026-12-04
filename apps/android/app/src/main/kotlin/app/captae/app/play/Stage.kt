package app.captae.app.play

import android.content.Context
import android.media.MediaCodecList
import android.util.Log
import android.view.SurfaceView
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil
import androidx.media3.exoplayer.mediacodec.MediaCodecRenderer
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import androidx.media3.extractor.DefaultExtractorsFactory
import app.captae.app.R
import app.captae.app.core.CaptaeRuntime
import app.captae.app.core.MediaSaver
import app.captae.app.core.RemoteRuntime
import app.captae.app.model.Asset
import app.captae.app.ui.parts.Str
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.captae_mobile.Capability
import uniffi.captae_mobile.MobileException
import uniffi.captae_mobile.PlayMode
import java.io.IOException

/** 这台手机有没有某种类型的解码器（Media3 不自带解码器，用的是系统的 MediaCodec）。问一次记下来 */
object Decoders {
  private val types: Set<String> by lazy {
    runCatching {
      MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder }.flatMap { it.supportedTypes.map { t -> t.lowercase() } }.toSet()
    }.getOrDefault(emptySet())
  }

  fun has(mime: String): Boolean = mime.lowercase() in types
}

/**
 预览和播放：整个 App 只有这一个播放器（和 iOS 的 `StageSession` 一样），素材详情里放的就是它。
 - 这台手机上的素材放文件（存进系统相册的那一份）；
 - 电脑上的素材：先问电脑封装和编码（[PlayRules]），直接放的经 [RemoteMediaDataSource] 一段段取，要换封装的先等电脑换好，放不了的说明是哪一样；
   电脑端太旧（问不了）时按扩展名试。
 状态是 Compose 的状态，只在主线程上改；界面读它来画。播到哪每 250 毫秒记一次（给时间和字幕高亮用），进度条自己在绘制时问播放器。
 离开详情页就停（[stop]）；App 到后台时暂停（没有后台播放、没有通知栏的控制，这一版不做）。

 解码器卡住时的兜底（[watch]）：拖动以后数据已经到了、解码器却一直不出东西，就把这一条换成系统的软解重新起一次。
 来由（2026-12-04 在 Android 17 的模拟器上查到的，证据在 work/1.0/p4/c/RESULT.md）：ffmpeg 封出来的 MKV 会把「非 IDR 的 I 帧」也标成关键帧、写进索引
 （MP4 的同步帧表里只有 IDR），Media3 拖动时会从这种帧起解；模拟器的硬解（c2.goldfish.h264.decoder）从它起解时收下十几帧就不吐也不收，一直转圈。
 同一个落点换成软解（c2.android.avc.decoder）一秒多就出画面。真机的硬解多半没有这个毛病，这一层只是保证遇到了不会卡死。
 */
@UnstableApi
object Stage {
  /** 哪一条素材：在哪台电脑上（null = 这台手机）、素材编号 */
  data class Key(val device: String?, val id: Long)

  /** 点了播放以后、放起来之前（或者放不成） */
  sealed interface Prep {
    /** 正在问电脑这条能不能放 */
    data object Checking : Prep
    /** 电脑正在换成能放的封装（0–1） */
    data class Preparing(val fraction: Float) : Prep
    /** 放不了：哪一样不认、它叫什么 */
    data class Unplayable(val block: PlayBlock, val name: String) : Prep
    /** 没放成（电脑离线了、文件不在了），一句话 */
    data class Failed(val why: String) : Prep
  }

  /** 播放器里装的是哪条 */
  var current by mutableStateOf<Key?>(null)
    private set
  /** 下面那个状态说的是哪一条 */
  var prepFor by mutableStateOf<Key?>(null)
    private set
  var prep by mutableStateOf<Prep?>(null)
    private set
  /** 是不是在放（播放键跟着换图标） */
  var playing by mutableStateOf(false)
    private set
  /** 正在等数据 */
  var buffering by mutableStateOf(false)
    private set
  /** 放到头了 */
  var ended by mutableStateOf(false)
    private set
  /** 画面出来了（声音是可以放了）：在这之前预览上垫着封面 */
  var started by mutableStateOf(false)
    private set
  /** 这条有没有画面（纯声音的没有） */
  var hasVideo by mutableStateOf(false)
    private set
  /** 画面的宽高比（读到了才有） */
  var aspect by mutableStateOf<Float?>(null)
    private set
  /** 播到哪（毫秒），250 毫秒记一次 */
  var positionMs by mutableLongStateOf(0)
    private set
  /** 一共多长（毫秒）；还没读到时是 0 */
  var durationMs by mutableLongStateOf(0)
    private set

  private var player: ExoPlayer? = null
  private var surface: SurfaceView? = null
  private val scope = MainScope()
  private var task: Job? = null
  private var ticker: Job? = null
  /** 这一条已经换成软解了（硬解卡住过，见 [watch]）。解码器是在播放线程上挑的，所以标成 Volatile */
  @Volatile private var softwareVideo = false
  /** 连着多少次（250 毫秒一次）看到「数据到了、解码器没出东西」；上一次看到解码器一共出了多少帧 */
  private var stallTicks = 0
  private var stallOutput = -1
  /** 当前这条的扩展名（放不了、又说不出是哪一样时显示它） */
  private var currentFmt = ""

  fun isCurrent(key: Key) = current == key
  fun prepOf(key: Key): Prep? = if (prepFor == key) prep else null

  private fun ensure(context: Context): ExoPlayer {
    player?.let { return it }
    // 挑解码器：平常照系统给的顺序（硬解在前）；这一条的硬解卡住过，就把只用软件的排到前面
    val renderers = DefaultRenderersFactory(context.applicationContext).setMediaCodecSelector { mime, secure, tunneling ->
      val all = MediaCodecUtil.getDecoderInfos(mime, secure, tunneling)
      if (softwareVideo && MimeTypes.isVideo(mime)) all.sortedBy { if (it.softwareOnly) 0 else 1 } else all
    }
    val p = ExoPlayer.Builder(context.applicationContext, renderers)
      // 声音：照「看片」的用法占音频焦点（来电话、别的 App 出声时让开）；拔耳机就暂停
      .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
      .setHandleAudioBecomingNoisy(true)
      .build()
    p.addListener(listener)
    surface?.let { p.setVideoSurfaceView(it) }
    player = p
    return p
  }

  private val listener = object : Player.Listener {
    override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) { sync() }
    override fun onPlaybackStateChanged(playbackState: Int) {
      sync()
      val p = player ?: return
      if (playbackState == Player.STATE_READY) {
        p.duration.takeIf { it != C.TIME_UNSET && it > 0 }?.let { durationMs = it }
        // 纯声音没有「第一帧」：能放了就算开始
        if (!hasVideo) started = true
      }
    }
    override fun onVideoSizeChanged(videoSize: VideoSize) {
      if (videoSize.width > 0 && videoSize.height > 0) aspect = videoSize.width * videoSize.pixelWidthHeightRatio / videoSize.height
    }
    override fun onRenderedFirstFrame() { started = true }
    override fun onTracksChanged(tracks: Tracks) {
      val video = tracks.groups.filter { it.type == C.TRACK_TYPE_VIDEO }
      val audio = tracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }
      hasVideo = video.isNotEmpty()
      // 有画面（或声音）、可是没有一条这台手机解得了：照实说放不了，不放一半（只有声音没有画面那种）
      val bad = video.takeIf { it.isNotEmpty() && it.none { g -> g.isSupported } }?.let { PlayBlock.Video to it }
        ?: audio.takeIf { it.isNotEmpty() && it.none { g -> g.isSupported } }?.let { PlayBlock.Audio to it }
      if (bad != null) {
        val mime = bad.second.first().getTrackFormat(0).sampleMimeType.orEmpty()
        giveUp(Prep.Unplayable(bad.first, codecName(mime)))
      }
    }
    override fun onPlayerError(error: PlaybackException) {
      val init = generateSequence<Throwable>(error) { it.cause }.filterIsInstance<MediaCodecRenderer.DecoderInitializationException>().firstOrNull()
      val decoding = error.errorCode in PlaybackException.ERROR_CODE_DECODER_INIT_FAILED..PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED
      val parsing = error.errorCode in PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED..PlaybackException.ERROR_CODE_PARSING_MANIFEST_UNSUPPORTED
      giveUp(
        when {
          init != null -> Prep.Unplayable(if (init.mimeType?.startsWith("audio") == true) PlayBlock.Audio else PlayBlock.Video, codecName(init.mimeType.orEmpty()))
          decoding -> Prep.Unplayable(if (hasVideo) PlayBlock.Video else PlayBlock.Audio, currentFmt)
          parsing -> Prep.Unplayable(PlayBlock.Container, currentFmt)
          // 取数据时出的错（电脑离线了、被撤销了）：RemoteMediaDataSource 把 Rust 给的那句话带在 IOException 里
          else -> Prep.Failed(generateSequence<Throwable>(error) { it.cause }.filterIsInstance<IOException>().mapNotNull { it.message?.takeIf { m -> m.isNotBlank() } }.firstOrNull() ?: Str.get(R.string.play_failed_generic))
        },
      )
    }
  }

  /** 类型（video/avc）→ 给人看的编码名（H264） */
  private fun codecName(mime: String): String = when (mime.lowercase()) {
    "video/avc" -> "H264"
    "video/hevc" -> "HEVC"
    "video/x-vnd.on2.vp8" -> "VP8"
    "video/x-vnd.on2.vp9" -> "VP9"
    "video/av01" -> "AV1"
    "audio/mp4a-latm" -> "AAC"
    "audio/mpeg" -> "MP3"
    "" -> currentFmt
    else -> mime.substringAfter('/').removePrefix("x-").removePrefix("vnd.").uppercase()
  }

  private fun sync() {
    val p = player ?: return
    ended = p.playbackState == Player.STATE_ENDED
    buffering = p.playbackState == Player.STATE_BUFFERING
    playing = p.playWhenReady && !ended
  }

  /**
   解码器卡住了没有（每 250 毫秒看一次）。算卡住：在等画面（BUFFERING、没暂停）、后面至少 1.5 秒的数据已经在手里（不是网络慢），
   而解码器连着 [STALL_TICKS] 次一帧都没出（画出来的、跳过的、丢掉的都算出了）。这时把这一条换成软解，从现在的位置重新起（位置和播放状态都留着）。
   一条只换一次；这台手机没有这种编码的软解就不换。慢但在出帧的解码器不算卡住
   */
  private fun watch(p: ExoPlayer) {
    val waiting = p.playbackState == Player.STATE_BUFFERING && p.playWhenReady && hasVideo && !softwareVideo && p.bufferedPosition - p.currentPosition >= 1500
    val output = p.videoDecoderCounters?.let { it.ensureUpdated(); it.renderedOutputBufferCount + it.skippedOutputBufferCount + it.droppedBufferCount } ?: 0
    if (!waiting || output != stallOutput) {
      stallTicks = 0
      stallOutput = output
      return
    }
    if (++stallTicks < STALL_TICKS) return
    stallTicks = 0
    val mime = p.videoFormat?.sampleMimeType ?: return
    val hasSoftware = runCatching { MediaCodecUtil.getDecoderInfos(mime, false, false).any { it.softwareOnly } }.getOrDefault(false)
    if (!hasSoftware) return
    Log.w("Captae", "解码器 ${STALL_TICKS / 4} 秒没出画面（$mime，播到 ${p.currentPosition} 毫秒），这一条换成软解重新起")
    softwareVideo = true
    p.stop()
    p.prepare()
  }

  /** 连着这么多次（× 250 毫秒 = 5 秒）没出帧算卡住。在缓冲里拖动、要从前一个关键帧解过来，慢的机器上也就一两秒 */
  private const val STALL_TICKS = 20

  /** 放不成：播放器清掉，把原因挂在这条素材上 */
  private fun giveUp(why: Prep) {
    val key = current ?: prepFor ?: return
    clear()
    prepFor = key
    prep = why
  }

  private fun clear() {
    ticker?.cancel()
    ticker = null
    player?.run {
      stop()
      clearMediaItems()
    }
    current = null
    playing = false
    buffering = false
    ended = false
    started = false
    hasVideo = false
    aspect = null
    positionMs = 0
    durationMs = 0
  }

  private fun start(context: Context, key: Key, asset: Asset, source: DataSource.Factory, item: MediaItem, at: Double?) {
    val p = ensure(context)
    clear()
    currentFmt = asset.fmt.uppercase()
    softwareVideo = false
    stallTicks = 0
    // 没有索引的 MP3、ADTS AAC：按固定码率估位置，不然拖不了
    val extractors = DefaultExtractorsFactory().setConstantBitrateSeekingEnabled(true)
    p.setMediaSource(ProgressiveMediaSource.Factory(source, extractors).createMediaSource(item))
    p.prepare()
    val from = ((at ?: 0.0) * 1000).toLong().coerceAtLeast(0)
    if (from > 0) p.seekTo(from)
    p.playWhenReady = true
    current = key
    prepFor = null
    prep = null
    positionMs = from
    durationMs = (asset.seconds * 1000).toLong()
    hasVideo = asset.kind != "audio"
    ticker = scope.launch {
      while (isActive) {
        delay(250)
        player?.let {
          positionMs = it.currentPosition.coerceAtLeast(0)
          watch(it)
        }
      }
    }
  }

  /**
   点了播放（或者点一句字幕、点搜索命中：[at] 是从第几秒开始）。已经在放这一条就只是跳过去。
   [device]：在哪台电脑上；null 是这台手机上的素材
   */
  fun play(context: Context, device: String?, asset: Asset, at: Double? = null) {
    val key = Key(device, asset.id)
    if (current == key) {
      if (at != null) seek(at)
      player?.let { if (ended && at == null) it.seekTo(0); it.playWhenReady = true }
      return
    }
    task?.cancel()
    clear()
    prepFor = key
    prep = Prep.Checking
    task = scope.launch {
      try {
        if (device == null) playLocal(context, key, asset, at) else playRemote(context, key, device, asset, at)
      } catch (e: CancellationException) {
        throw e
      } catch (e: MobileException.Failed) {
        if (prepFor == key) prep = Prep.Failed(e.detail.message)
      } catch (e: Exception) {
        if (prepFor == key) prep = Prep.Failed(e.message?.takeIf { it.isNotBlank() } ?: Str.get(R.string.play_failed_generic))
      }
    }
  }

  private suspend fun playLocal(context: Context, key: Key, asset: Asset, at: Double?) {
    val uri = CaptaeRuntime.asset(asset.id)?.let { MediaSaver.uriFor(it) }
    if (uri == null) {
      if (prepFor == key) prep = Prep.Failed(Str.get(R.string.play_file_gone))
      return
    }
    if (prepFor != key) return
    start(context, key, asset, DefaultDataSource.Factory(context.applicationContext), MediaItem.fromUri(uri), at)
  }

  private suspend fun playRemote(context: Context, key: Key, device: String, asset: Asset, at: Double?) {
    val hub = RemoteRuntime.hub ?: return
    var remuxed = false
    if (RemoteRuntime.can(device, Capability.PLAYABLE)) {
      val p = hub.remotePlayable(device, asset.id)
      val info = PlayInfo(
        mode = when (p.mode) { PlayMode.DIRECT -> "direct"; PlayMode.REMUX -> "remux"; PlayMode.NO -> "no" },
        reason = p.reason, container = p.container, video = p.video, audio = p.audio,
      )
      val v = PlayRules.judge(info, Decoders::has)
      when (v.route) {
        PlayRoute.Direct -> {}
        PlayRoute.Remux -> {
          // 电脑照搬成一份 MP4（不重新编码，一般几秒），好了再放
          remuxed = true
          while (true) {
            val s = hub.remotePrepare(device, asset.id)
            if (s.ready) break
            if (prepFor == key) prep = Prep.Preparing((s.percent / 100).toFloat().coerceIn(0f, 1f))
            delay(500)
          }
        }
        PlayRoute.No -> {
          if (prepFor == key) prep = Prep.Unplayable(v.block ?: PlayBlock.Container, v.name)
          return
        }
      }
    } else if (!PlayRules.playsByName(asset.fmt)) {
      // 旧的电脑端问不了编码：只有 Media3 多半认的那几种按直接能放试
      if (prepFor == key) prep = Prep.Unplayable(PlayBlock.Container, asset.fmt.uppercase())
      return
    }
    if (prepFor != key) return
    start(context, key, asset, RemoteMediaDataSource.Factory(hub, device, asset.id, remuxed), MediaItem.fromUri(RemoteMediaDataSource.uri(asset.id, remuxed)), at)
  }

  /** 跳到某一秒（点一句字幕、松开进度条） */
  fun seek(seconds: Double) = seekMs((seconds * 1000).toLong())

  fun seekMs(ms: Long) {
    val p = player ?: return
    val to = ms.coerceAtLeast(0).let { if (durationMs > 0) it.coerceAtMost(durationMs) else it }
    positionMs = to
    p.seekTo(to)
    // 放到头以后往回拖：接着放
    if (ended) p.playWhenReady = true
  }

  /** 前后跳几秒 */
  fun skip(deltaMs: Long) {
    val p = player ?: return
    seekMs(p.currentPosition + deltaMs)
  }

  /** 播放 / 暂停；放到头了再点是从头放 */
  fun toggle() {
    val p = player ?: return
    if (ended) {
      p.seekTo(0)
      p.playWhenReady = true
    } else {
      p.playWhenReady = !p.playWhenReady
    }
  }

  /** 进度条画的时候问：现在播到哪、缓冲到哪（毫秒）。主线程上调 */
  fun positionNow(): Long = player?.currentPosition?.coerceAtLeast(0) ?: 0
  fun bufferedNow(): Long = player?.bufferedPosition?.coerceAtLeast(0) ?: 0

  /** 画面画在哪（详情页里的那个 SurfaceView）。离开时 [detach] */
  fun attach(view: SurfaceView) {
    surface = view
    player?.setVideoSurfaceView(view)
  }

  fun detach(view: SurfaceView) {
    if (surface === view) {
      surface = null
      player?.clearVideoSurfaceView(view)
    }
  }

  /** App 到后台：暂停（这一版没有后台播放） */
  fun background() { player?.playWhenReady = false }

  /** 不看这一条了（离开详情页、换了素材）：停下来，「正在准备」「放不了」的状态也清掉。[only] 给了就只在放的是它时停 */
  fun stop(only: Key? = null) {
    if (only != null && current != only && prepFor != only) return
    task?.cancel()
    task = null
    clear()
    prepFor = null
    prep = null
  }
}
