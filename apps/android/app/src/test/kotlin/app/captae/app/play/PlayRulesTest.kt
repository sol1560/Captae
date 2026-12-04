package app.captae.app.play

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 电脑上的素材在这台手机上怎么放（[PlayRules.judge]）。电脑报的 mode / reason 是 `crates/captae-core/src/ops/play.rs` 的 `judge` 对同一条素材会给的值
 （按 iOS 判断的），这里核对 Android 这头按 Media3 重新判断以后走哪条路。解码器用一张固定的表：一台普通手机有的那几种。
 */
class PlayRulesTest {
  /** Android 兼容性要求里必须有的，加上 AV1（Android 14 起必须有） */
  private val phone = setOf(
    "video/avc", "video/hevc", "video/x-vnd.on2.vp8", "video/x-vnd.on2.vp9", "video/av01", "video/mp4v-es", "video/3gpp",
    "audio/mp4a-latm", "audio/mpeg", "audio/opus", "audio/vorbis", "audio/flac", "audio/3gpp", "audio/amr-wb",
  )
  private fun judge(mode: String, reason: String?, container: String, video: String?, audio: String?, decoders: Set<String> = phone) =
    PlayRules.judge(PlayInfo(mode, reason, container, video, audio)) { it in decoders }

  private val mp4 = "mov,mp4,m4a,3gp,3g2,mj2"
  private val mkv = "matroska,webm"

  @Test fun `MP4 里的 H264 加 AAC 直接放`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("direct", null, mp4, "h264", "aac"))
  }

  @Test fun `MKV 里的 H264 加 AAC：iOS 要换封装，Android 直接放原文件`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("remux", "container", mkv, "h264", "aac"))
  }

  @Test fun `MP4 里标成 hev1 的 HEVC：iOS 要改标记，Android 直接放`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("remux", "video", mp4, "hevc", "aac"))
  }

  @Test fun `WebM 里的 VP9 加 Vorbis、MKV 里的 AV1 加 Opus：iOS 放不了，Android 直接放`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("no", "video", mkv, "vp9", "vorbis"))
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("no", "video", mkv, "av1", "opus"))
  }

  @Test fun `MP4 里的 H264 加 Opus：iOS 说声音不认，Android 直接放`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("no", "audio", mp4, "h264", "opus"))
  }

  @Test fun `FLV、TS 里的 H264 加 AAC：等电脑换封装`() {
    assertEquals(PlayVerdict(PlayRoute.Remux), judge("remux", "container", "flv", "h264", "aac"))
    assertEquals(PlayVerdict(PlayRoute.Remux), judge("remux", "container", "mpegts", "h264", "aac"))
  }

  @Test fun `TS 里的 MPEG2：电脑不肯换封装，这台手机有解码器就直接放原文件`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("no", "video", "mpegts", "mpeg2video", "mp3", phone + "video/mpeg2"))
    // 没有 MPEG-2 解码器的手机：放不了，说的是画面的编码
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Video, "MPEG2VIDEO"), judge("no", "video", "mpegts", "mpeg2video", "mp3"))
  }

  @Test fun `FLV 里 iOS 不认的声音：电脑不肯换，Media3 又拖不了 FLV，说封装放不了`() {
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Container, "FLV"), judge("no", "audio", "flv", "h264", "vorbis"))
  }

  @Test fun `10 位的 H264：MediaCodec 只按类型答有解码器，信电脑说的放不了`() {
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Video, "H264"), judge("no", "video", mp4, "h264", "aac"))
  }

  @Test fun `ProRes、ALAC：系统没有解码器`() {
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Video, "PRORES"), judge("no", "video", mp4, "prores", "aac"))
    // ALAC iOS 认、Android 不认：电脑说直接能放，这头还是放不了
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Audio, "ALAC"), judge("direct", null, mp4, "h264", "alac"))
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Audio, "ALAC"), judge("direct", null, mp4, null, "alac"))
  }

  @Test fun `手机上没有这种解码器（老手机没有 AV1）`() {
    assertEquals(PlayVerdict(PlayRoute.No, PlayBlock.Video, "AV1"), judge("no", "video", mkv, "av1", "opus", phone - "video/av01"))
  }

  @Test fun `纯声音`() {
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("direct", null, "mp3", null, "mp3"))
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("direct", null, "wav", null, "pcm_s16le"))
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("direct", null, "flac", null, "flac"))
    // Ogg 里的 Opus：iOS 放不了，Android 直接放
    assertEquals(PlayVerdict(PlayRoute.Direct), judge("no", "audio", "ogg", null, "opus"))
  }

  @Test fun `图片不是能放的东西`() {
    assertEquals(PlayRoute.No, judge("no", "image", "image2", null, null).route)
  }

  @Test fun `电脑端太旧时按扩展名试`() {
    for (f in listOf("MP4", "mov", "M4V", "M4A", "MP3", "AAC", "WAV", "MKV", "WEBM", "OGG", "OPUS", "FLAC")) assertTrue(f, PlayRules.playsByName(f))
    for (f in listOf("FLV", "TS", "AVI", "WMV", "JPG", "")) assertFalse(f, PlayRules.playsByName(f))
  }
}
