package app.captae.app.play

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.common.PlaybackException
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSourceException
import androidx.media3.datasource.DataSpec
import kotlinx.coroutines.runBlocking
import uniffi.captae_mobile.MobileException
import uniffi.captae_mobile.RemoteHub
import java.io.IOException
import java.io.InterruptedIOException
import java.util.concurrent.atomic.AtomicLong
import kotlin.math.min

/**
 电脑上的素材边下边播（docs/DESIGN.md 18.3，和 iOS 的 `RemoteMediaLoader` 是同一件事）。
 播放器自己去连电脑行不通：电脑端是自签证书（手机按配对时的指纹钉死），每个请求要带设备令牌，这两样都在 Rust 那头。
 所以给 Media3 写一个 [DataSource]：播放器要哪一段，这里就经 `RemoteHub.remoteMediaRange` 取哪一段，地址不交给播放器。
 拖进度条就是播放器换一个位置重新 open，和读本地文件一样。remuxed：取的是电脑上换好封装的那一份。

 读是在 Media3 的加载线程上（不是主线程），所以用 runBlocking 等 Rust 的异步方法；
 播放器不要这一段了（拖走了、换了素材）会打断这个线程，等待跟着取消，Rust 那头的请求断开。
 */
@UnstableApi
class RemoteMediaDataSource private constructor(
  private val hub: RemoteHub,
  private val device: String,
  private val id: Long,
  private val remuxed: Boolean,
  /** 整个文件多大（取过一次就知道；同一条素材的几次 open 共用） */
  private val total: AtomicLong,
) : BaseDataSource(/* isNetwork = */ true) {
  private var uri: Uri? = null
  /** 下一次向电脑取从哪儿开始 */
  private var next = 0L
  /** 这次 open 还剩多少字节没交给播放器 */
  private var remaining = 0L
  private var chunk = ByteArray(0)
  private var chunkAt = 0
  /** 头一块小一点（播放器先要文件头，早点给它），后面一块 1 MB（和 iOS 一样） */
  private var size = FIRST
  private var opened = false

  override fun open(dataSpec: DataSpec): Long {
    uri = dataSpec.uri
    transferInitializing(dataSpec)
    next = dataSpec.position
    chunk = ByteArray(0)
    chunkAt = 0
    size = FIRST
    val known = total.get()
    if (known in 0..<next) throw DataSourceException(PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE)
    // 还不知道多大，或者这一段里还有东西：先取一块（顺便知道总大小）
    if (known < 0 || next < known) fill()
    val all = total.get()
    if (all in 0..<dataSpec.position) throw DataSourceException(PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE)
    val rest = (all - dataSpec.position).coerceAtLeast(0)
    remaining = if (dataSpec.length != C.LENGTH_UNSET.toLong()) min(dataSpec.length, rest) else rest
    opened = true
    transferStarted(dataSpec)
    return remaining
  }

  override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
    if (length == 0) return 0
    if (remaining <= 0) return C.RESULT_END_OF_INPUT
    if (chunkAt >= chunk.size) {
      fill()
      if (chunk.isEmpty()) return C.RESULT_END_OF_INPUT
    }
    val n = min(min(length, chunk.size - chunkAt).toLong(), remaining).toInt()
    System.arraycopy(chunk, chunkAt, buffer, offset, n)
    chunkAt += n
    remaining -= n
    bytesTransferred(n)
    return n
  }

  /** 向电脑取下一块 */
  private fun fill() {
    val c = try {
      runBlocking { hub.remoteMediaRange(device, id, remuxed, next.toULong(), size.toUInt()) }
    } catch (e: InterruptedException) {
      // 播放器不要这一段了：照 Media3 的约定报「被打断」，线程的打断标记留着
      Thread.currentThread().interrupt()
      throw InterruptedIOException()
    } catch (e: MobileException.Failed) {
      // 文件在电脑上换过了、请求的位置超出去了
      if (e.detail.code == "range") throw DataSourceException(PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE)
      // 电脑离线了、被撤销了……给人看的那句话带出去（播放器报错时界面显示它）
      throw IOException(e.detail.message, e)
    }
    total.set(c.total.toLong())
    chunk = c.data
    chunkAt = 0
    next += chunk.size
    size = CHUNK
  }

  override fun getUri(): Uri? = uri

  override fun close() {
    uri = null
    chunk = ByteArray(0)
    chunkAt = 0
    if (opened) {
      opened = false
      transferEnded()
    }
  }

  /** 一条素材一个：几次 open（开头、拖进度条、读文件尾的索引）共用总大小 */
  class Factory(private val hub: RemoteHub, private val device: String, private val id: Long, private val remuxed: Boolean) : DataSource.Factory {
    private val total = AtomicLong(-1)
    override fun createDataSource(): DataSource = RemoteMediaDataSource(hub, device, id, remuxed, total)
  }

  companion object {
    private const val FIRST = 256 * 1024
    private const val CHUNK = 1024 * 1024

    /** 只是让播放器认得这是哪一条，不是真的网络地址：`captae-media://<file|stream>/<素材编号>` */
    fun uri(id: Long, remuxed: Boolean): Uri = Uri.parse("captae-media://${if (remuxed) "stream" else "file"}/$id")
  }
}
