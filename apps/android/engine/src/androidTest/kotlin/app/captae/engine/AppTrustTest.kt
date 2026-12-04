// 连自己部署的服务器时多的那一道检查（CaptaeTls.appTrusts，docs/DESIGN.md 18.9）的仪器测试：
// 照 App 的网络安全配置，这条证书链在这个主机名上认不认。这一道用的是 Android 自己的信任管理器，行为跟着系统版本走，
// 所以要在低版本的系统上也跑一遍（最低支持 Android 8，API 26）：
//   ./gradlew :engine:assembleDebugAndroidTest
//   adb -s <设备> install -r -t engine/build/outputs/apk/androidTest/debug/engine-debug-androidTest.apk
//   adb -s <设备> shell am instrument -w -r -e class app.captae.engine.AppTrustTest app.captae.engine.test/androidx.test.runner.AndroidJUnitRunner
//   adb -s <设备> logcat -d -s CaptaeAppTrust CaptaeTls
//
// 测试 APK 没有加信任的证书：照系统默认（targetSdk ≥ 24）只认系统自带的根证书，用户装的不认，和 App 的 release 包一样。
// 所以最后一条（c）测的就是 release 包的规矩：设备上装了用户根证书、服务器的证书是它签的，这里照样不认。
// 那一条要一台用本机现造的根证书的 https 服务（默认 127.0.0.1:18943，主机名 localhost；用 adb reverse 转过来，
// 换地址加 `-e localTls 主机:端口 -e localName 主机名`），连不上就跳过；要让它有意义，先把那张根证书装进设备的「用户」证书。
package app.captae.engine

import android.util.Log
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.captae.core.CaptaeTls
import java.io.ByteArrayInputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.FixMethodOrder
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.MethodSorters

@RunWith(AndroidJUnit4::class)
@FixMethodOrder(MethodSorters.NAME_ASCENDING)
class AppTrustTest {
  private companion object {
    const val TAG = "CaptaeAppTrust"
    // Let's Encrypt 官方的测试站（证书有效），和 badssl.com 的自签证书站
    const val PUBLIC = "valid-isrgrootx1.letsencrypt.org"
    const val SELF_SIGNED = "self-signed.badssl.com"
  }

  private fun log(s: String) {
    Log.i(TAG, s)
  }

  /**
   把对方的证书链取下来（DER，第一张是服务器的）。这一步故意不校验：认不认是下面 appTrusts 的事，这里只要拿到它出示的那几张。
   name 是握手时报的主机名（SNI），连 127.0.0.1 上的测试服务时要它才拿得到对的证书。
   */
  private fun chainOf(host: String, port: Int, name: String = host): Array<ByteArray> {
    val takeAnything = arrayOf<TrustManager>(object : X509TrustManager {
      override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {}
      override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {}
      override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    })
    val ctx = SSLContext.getInstance("TLS").apply { init(null, takeAnything, null) }
    // 先连好普通的套接字，再在上面套 TLS、把主机名交给它：这样握手里报的名字（SNI）就是 name。
    // 不用 SSLParameters.serverNames：Android 8 上那样设了握手里也不带名字，对方（Caddy）找不到对应的证书会直接断开
    val plain = Socket().apply { connect(InetSocketAddress(host, port), 10_000) }
    (ctx.socketFactory.createSocket(plain, name, port, true) as SSLSocket).use { s ->
      s.soTimeout = 10_000
      s.startHandshake()
      return s.session.peerCertificates.map { it.encoded }.toTypedArray()
    }
  }

  @Test
  fun a_public_certificate_is_trusted() {
    val chain = chainOf(PUBLIC, 443)
    val ok = CaptaeTls.appTrusts(chain, PUBLIC)
    log("Android ${android.os.Build.VERSION.RELEASE}（API ${android.os.Build.VERSION.SDK_INT}）公开签发的证书（$PUBLIC，${chain.size} 张）：$ok")
    assertTrue("公开签发的证书没认", ok)
  }

  // 这里不测「主机名对不上」：Android 的信任管理器拿主机名只是去找这个域名的配置（按域名的信任、钉证书），不核对证书是不是发给它的
  // （实测：同一条链换成 example.invalid 照样回 true）。主机名由前一道查：rustls-platform-verifier 那头在系统的校验过了以后自己核对名字，
  // appTrusts 只在那一道过了以后才被问到（crates/captae-remote 的 AlsoAsk）。

  @Test
  fun b_self_signed_is_rejected() {
    val chain = chainOf(SELF_SIGNED, 443)
    val ok = CaptaeTls.appTrusts(chain, SELF_SIGNED)
    log("自签证书（$SELF_SIGNED）：$ok")
    assertFalse("自签证书认了", ok)
  }

  @Test
  fun c_user_installed_root_is_not_trusted() {
    val args = InstrumentationRegistry.getArguments()
    val (host, port) = (args.getString("localTls") ?: "127.0.0.1:18943").split(":").let { it[0] to it[1].toInt() }
    val name = args.getString("localName") ?: "localhost"
    val chain = try {
      chainOf(host, port, name)
    } catch (e: Exception) {
      log("本机的测试服务（$host:$port）连不上，跳过：$e；${generateSequence(e.cause) { it.cause }.joinToString(" ← ")}")
      assumeTrue("本机的测试服务连不上", false)
      return
    }
    // 对照：同一条链拿「系统 + 用户装的」证书库直接校验（rustls-platform-verifier 就是这么做的）。过了才说明根证书确实装进了用户证书、
    // 链本身没问题，下面的「不认」只差在照不照网络安全配置；没过的话这一条没有意义，跳过
    val installed = try {
      val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
      val factory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }
      val certs = CertificateFactory.getInstance("X.509").let { cf -> chain.map { cf.generateCertificate(ByteArrayInputStream(it)) as X509Certificate } }
      factory.trustManagers.filterIsInstance<X509TrustManager>().first().checkServerTrusted(certs.toTypedArray(), "RSA")
      true
    } catch (e: Exception) {
      log("拿「系统 + 用户」的证书库校验没过：$e")
      false
    }
    log("对照：拿「系统 + 用户装的」证书库直接校验：$installed")
    assumeTrue("根证书没装进设备的用户证书，这一条没有意义", installed)
    val ok = CaptaeTls.appTrusts(chain, name)
    log("照 App 的网络安全配置（没有加信任的证书）：用户装的根证书签的（$host:$port，主机名 $name，${chain.size} 张）：$ok")
    assertFalse("没有加信任的配置下认了用户装的根证书", ok)
  }
}
