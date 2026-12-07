package app.captae.app.ui.computer

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors
import kotlin.math.max
import kotlin.math.roundToInt

// 扫配对二维码：CameraX 取景 + ZXing（只用 core，Apache-2.0）解码。也能从一张图片里认（模拟器没有真相机时用截图，
// 也给拿到二维码截图的人用）。只认 QR，解码在后台线程，同一个内容只报一次
// （这里的「只报一次」只管相机开着的这一段；配对失败以后不拿同一张码反复重试是 ScanScreen 管的）。

private val hints = mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE), DecodeHintType.TRY_HARDER to true)

/** 相机取景，认出二维码就回调 onText（主线程）。相机画面上不放玻璃（SurfaceView 采不到） */
@Composable
fun QrCameraPreview(onText: (String) -> Unit, modifier: Modifier = Modifier) {
  val context = LocalContext.current
  val owner = LocalLifecycleOwner.current
  val latest by rememberUpdatedState(onText)
  val executor = remember { Executors.newSingleThreadExecutor() }
  val view = remember { PreviewView(context).apply { scaleType = PreviewView.ScaleType.FILL_CENTER } }
  DisposableEffect(owner) {
    val future = ProcessCameraProvider.getInstance(context)
    var provider: ProcessCameraProvider? = null
    // 已经离开这一页了。相机是异步拿到的：打开扫码页马上返回时，下面的回调在离开以后才来，
    // 那时 provider 还是空的、onDispose 什么都没解绑，回调照样会把相机绑到 Activity 上，相机就一直开着
    var left = false
    var last: String? = null
    val reader = MultiFormatReader().apply { setHints(hints) }
    future.addListener({
      if (left) return@addListener
      val p = runCatching { future.get() }.getOrElse { Log.w("CaptaeScan", "拿不到相机", it); return@addListener }
      provider = p
      val preview = Preview.Builder().build().also { it.surfaceProvider = view.surfaceProvider }
      val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
      analysis.setAnalyzer(executor) { img: ImageProxy ->
        try {
          val plane = img.planes[0]
          val buf = plane.buffer
          val data = ByteArray(buf.remaining()).also { buf.get(it) }
          val src = PlanarYUVLuminanceSource(data, plane.rowStride, img.height, 0, 0, img.width, img.height, false)
          val text = runCatching { reader.decodeWithState(BinaryBitmap(HybridBinarizer(src))).text }.getOrNull()
          reader.reset()
          if (text != null && text != last) {
            last = text
            ContextCompat.getMainExecutor(context).execute { latest(text) }
          }
        } finally {
          img.close()
        }
      }
      try {
        p.unbindAll()
        p.bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
      } catch (e: Exception) {
        // 没有后置相机（模拟器的设置、平板）：换前置再试
        runCatching { p.bindToLifecycle(owner, CameraSelector.DEFAULT_FRONT_CAMERA, preview, analysis) }.onFailure { Log.w("CaptaeScan", "开不了相机", e) }
      }
    }, ContextCompat.getMainExecutor(context))
    onDispose {
      left = true
      provider?.unbindAll()
      executor.shutdown()
    }
  }
  AndroidView({ view }, modifier)
}

/** 从图片里认二维码时，解码出来的图最长边不超过这么多像素（二维码的截图缩到这么大照样认得出） */
private const val IMAGE_MAX_SIDE = 2000

/**
 最长边 [longest] 的图要缩到 [limit] 以内，[android.graphics.BitmapFactory.Options.inSampleSize] 取多少：
 2 的整数次幂里最小的够用的那个（系统只认 2 的幂，给别的数会往小里取、缩得不够）。本来就不超过的是 1。
 够不够按整除算（4001 缩 2 倍算 2000）：上限只是为了不占太多内存，差一个像素不计较
 */
internal fun sampleSizeFor(longest: Int, limit: Int): Int {
  var s = 1
  while (longest / s > limit) s *= 2
  return s
}

/**
 从一张图片里认二维码（相册里的截图）。认不出返回 null。
 在后台线程上做，解码时就把最长边缩到 [IMAGE_MAX_SIDE] 以内：原来在主线程上照原尺寸解码、再开一个同样大的像素数组，
 相机拍的大图（一亿像素的要 400 MB 再乘二）会卡住界面、把内存撑爆；内存不够抛的是 Error，所以接的是 Throwable。
 */
suspend fun decodeQrFromImage(context: Context, uri: Uri): String? = withContext(Dispatchers.Default) {
  try {
    val resolver = context.contentResolver
    val bmp: Bitmap = if (Build.VERSION.SDK_INT >= 28) {
      ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { d, info, _ ->
        d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val longest = max(info.size.width, info.size.height)
        if (longest > IMAGE_MAX_SIDE) {
          val scale = IMAGE_MAX_SIDE.toFloat() / longest
          d.setTargetSize((info.size.width * scale).roundToInt().coerceAtLeast(1), (info.size.height * scale).roundToInt().coerceAtLeast(1))
        }
      }
    } else {
      // Android 8.x：先只读尺寸，再按 2 的幂缩着解码
      val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
      val o = BitmapFactory.Options().apply { inSampleSize = sampleSizeFor(max(bounds.outWidth, bounds.outHeight), IMAGE_MAX_SIDE) }
      resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, o) } ?: return@withContext null
    }
    val px = IntArray(bmp.width * bmp.height)
    bmp.getPixels(px, 0, bmp.width, 0, 0, bmp.width, bmp.height)
    val src = RGBLuminanceSource(bmp.width, bmp.height, px)
    bmp.recycle()
    MultiFormatReader().apply { setHints(hints) }.decodeWithState(BinaryBitmap(HybridBinarizer(src))).text
  } catch (e: Throwable) {
    Log.w("CaptaeScan", "图片里没认出二维码", e)
    null
  }
}
