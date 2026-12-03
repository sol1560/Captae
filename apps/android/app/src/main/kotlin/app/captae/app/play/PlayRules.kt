package app.captae.app.play

// 电脑上的一条素材在这台手机上怎么放：直接取原文件放、等电脑换好封装再放、还是放不了。纯计算，不碰播放器（app/src/test 里有例子）。
//
// 电脑端的 `playable`（crates/captae-core/src/ops/play.rs）是按 iOS 的系统播放器判断的，同时把封装和编码的名字原样带过来。
// Android 用的是 Media3（ExoPlayer），认得比 AVPlayer 多，所以这里按 Media3 自己的能力重新判断一遍：
//
// 封装（Media3「Supported formats › Progressive container formats」，对应 DefaultExtractorsFactory 里的那几个 Extractor）：
// - 直接放、能拖：MP4 / MOV / M4A（Mp4Extractor、FragmentedMp4Extractor）、Matroska / WebM（MatroskaExtractor，靠文件里的 Cues 拖）、
//   Ogg、WAV、FLAC、MP3、ADTS AAC（后两种没有索引时按固定码率估位置，建播放器时打开了这个开关）。
// - MPEG-TS、MPEG-PS、AVI：Media3 也能放（TS / PS 拖动是按时间戳二分着找，隔着网络要来回取十来次），
//   所以电脑肯换封装时（编码 iOS 也认）用换好的那份 MP4，拖起来和普通 MP4 一样；电脑不肯换（编码 iOS 不认、这台手机认）时才直接放原文件。
// - FLV：Media3 能放但文档写明不能拖（FlvExtractor 不支持 seeking），只走换封装；电脑不肯换就说放不了。
// - 别的（ASF / WMV、RealMedia……）：Media3 没有对应的 Extractor，放不了。
//
// 编码：Media3 不自带解码器，用的是这台手机的 MediaCodec，所以问系统有没有这种类型的解码器（[Decoders]），不写死一张表。
// H.264、HEVC、VP8、VP9、AAC、MP3、Opus、Vorbis、FLAC 是 Android 兼容性要求里必须有的，AV1 从 Android 14 起必须有；PCM 不用解码。
// ALAC、ProRes、DTS 这类系统没有解码器的（不带 FFmpeg 扩展），照实说放不了。
// 一个例外：电脑说 H.264 / HEVC 的「画面的编码」不行，那只可能是像素格式（10 位的 H.264、4:2:2、4:4:4）。
// 这些手机的硬解同样不认，MediaCodec 又只按类型答「有 H.264 解码器」，所以这种情况信电脑的。

/** 怎么放 */
enum class PlayRoute {
  /** 按素材编号一段段取原文件 */
  Direct,
  /** 先让电脑换成 MP4（不重新编码），取换好的那一份 */
  Remux,
  /** 放不了 */
  No,
}

/** 放不了时是哪一样不认 */
enum class PlayBlock { Video, Audio, Container }

/** [name] 是那一样的名字（编码或封装，大写），界面上写「画面的编码（PRORES）」 */
data class PlayVerdict(val route: PlayRoute, val block: PlayBlock? = null, val name: String = "")

/** 电脑报的：按 iOS 判断的结果，加上封装和编码的名字（ffprobe 的叫法） */
data class PlayInfo(
  /** direct / remux / no */
  val mode: String,
  /** video / audio / container / image */
  val reason: String?,
  /** ffprobe 的 format_name：`mov,mp4,m4a,3gp,3g2,mj2`、`matroska,webm`…… */
  val container: String,
  val video: String?,
  val audio: String?,
)

object PlayRules {
  /** Media3 直接放、拖得动的封装（ffprobe 的名字） */
  private val seekable = setOf("mov", "mp4", "m4a", "3gp", "3g2", "mj2", "matroska", "webm", "ogg", "wav", "flac", "mp3", "aac")
  /** Media3 也放得了，但隔着网络拖起来慢：电脑肯换封装就用换好的 */
  private val playable = setOf("mpegts", "mpeg", "avi")

  /** ffprobe 的编码名 → Android 的媒体类型（MIME）。没列的就是系统没有这一种 */
  fun videoMime(codec: String): String? = when (codec.lowercase()) {
    "h264" -> "video/avc"
    "hevc" -> "video/hevc"
    "vp8" -> "video/x-vnd.on2.vp8"
    "vp9" -> "video/x-vnd.on2.vp9"
    "av1" -> "video/av01"
    "mpeg4" -> "video/mp4v-es"
    "h263" -> "video/3gpp"
    "mpeg2video" -> "video/mpeg2"
    else -> null
  }

  fun audioMime(codec: String): String? = when (codec.lowercase()) {
    "aac" -> "audio/mp4a-latm"
    "mp3" -> "audio/mpeg"
    "opus" -> "audio/opus"
    "vorbis" -> "audio/vorbis"
    "flac" -> "audio/flac"
    "ac3" -> "audio/ac3"
    "eac3" -> "audio/eac3"
    "amr_nb" -> "audio/3gpp"
    "amr_wb" -> "audio/amr-wb"
    "dts" -> "audio/vnd.dts"
    else -> null
  }

  /** 不用解码器的声音：各种 PCM（Media3 自己转） */
  private fun raw(codec: String) = codec.lowercase().startsWith("pcm_")

  /**
   按封装和编码判断。[canDecode]：这台手机有没有这种类型的解码器（[Decoders.has]；测试里给一张固定的表）。
   */
  fun judge(p: PlayInfo, canDecode: (mime: String) -> Boolean): PlayVerdict {
    val parts = p.container.split(',').map { it.trim().lowercase() }.filter { it.isNotEmpty() }
    val v = p.video
    val a = p.audio
    // 不是能放的东西（图片）
    if (v == null && a == null) return PlayVerdict(PlayRoute.No, PlayBlock.Container, p.container.uppercase())
    if (v != null) {
      // 电脑说 H.264 / HEVC 的画面不行：是像素格式（10 位 H.264、4:2:2、4:4:4），手机的硬解也不认
      val profile = p.mode == "no" && p.reason == "video" && v.lowercase() in setOf("h264", "hevc")
      val mime = videoMime(v)
      if (profile || mime == null || !canDecode(mime)) return PlayVerdict(PlayRoute.No, PlayBlock.Video, v.uppercase())
    }
    if (a != null && !raw(a)) {
      val mime = audioMime(a)
      if (mime == null || !canDecode(mime)) return PlayVerdict(PlayRoute.No, PlayBlock.Audio, a.uppercase())
    }
    return when {
      parts.any { it in seekable } -> PlayVerdict(PlayRoute.Direct)
      // 编码这台手机认、封装拖起来不行：电脑肯换（编码 iOS 也认）就等它换
      p.mode == "remux" -> PlayVerdict(PlayRoute.Remux)
      parts.any { it in playable } -> PlayVerdict(PlayRoute.Direct)
      else -> PlayVerdict(PlayRoute.No, PlayBlock.Container, parts.firstOrNull().orEmpty().uppercase())
    }
  }

  /**
   电脑端太旧（0.5.0）、问不了封装和编码时：按扩展名猜，这几种直接试（Media3 自己看文件头认封装；编码真不认时播放器会报出来，再说放不了）。
   比 iOS 那一份多 MKV、WebM、Ogg、Opus、FLAC：Media3 认这些封装，里面常见的编码 Android 都有解码器
   */
  fun playsByName(fmt: String): Boolean =
    fmt.uppercase() in setOf("MP4", "MOV", "M4V", "M4A", "MP3", "AAC", "WAV", "MKV", "WEBM", "OGG", "OPUS", "FLAC")
}
