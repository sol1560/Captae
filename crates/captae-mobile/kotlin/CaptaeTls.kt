// Captae 核心库（libcaptae_mobile.so）的 Android 初始化：让 Rust 用系统的证书校验
// （认用户装的证书、企业代理的根证书）。在建 MobileCore 之前调一次：
//
//     CaptaeTls.init(applicationContext)
//
// 没调也能用，只是证书校验退回编进程序的 Mozilla 根证书。
// 需要 rustls-platform-verifier 的 Kotlin 部分（Maven：org.rustls:rustls-platform-verifier，版本见 build-rust-android.sh 的输出，现在是 0.2.0）。
// 这个文件由 scripts/mobile/build-rust-android.sh 复制到 Kotlin 绑定旁边，源文件在 crates/captae-mobile/kotlin/。
//
// 连自己部署的服务器时多一道（appTrusts）：上面那个库拿「系统证书 + 用户装的证书」直接校验，不看 App 的网络安全配置，
// 正式版也会认用户装的根证书。所以 Rust 在它过了以后回头问这里，这里用 Android 默认的信任管理器再判一次，
// 那个是照 App 的网络安全配置来的：正式版只认系统自带的根证书，debug 包（app/src/debug/res/xml/network_security_config.xml）
// 另外认用户装的。下载不过这一道。
package app.captae.core

import android.content.Context
import android.net.http.X509TrustManagerExtensions
import android.util.Log
import java.io.ByteArrayInputStream
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509TrustManager

object CaptaeTls {
    init {
        System.loadLibrary("captae_mobile")
    }

    /** 成功返回 true。重复调没关系（只有第一次生效） */
    @JvmStatic
    external fun init(context: Context): Boolean

    /** Android 默认的信任管理器：`init(null)` 拿到的是照 App 的网络安全配置建的那个（不是「系统 + 用户」全都认的那个） */
    private val appTrust: X509TrustManagerExtensions? by lazy {
        try {
            val f = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
            f.init(null as KeyStore?)
            f.trustManagers.filterIsInstance<X509TrustManager>().firstOrNull()?.let { X509TrustManagerExtensions(it) }
        } catch (e: Exception) {
            Log.w("CaptaeTls", "拿不到默认的信任管理器：$e")
            null
        }
    }

    /**
     * Rust 回头问的（`crates/captae-mobile/src/android.rs` 的 `app_trusts`，名字和参数不能改）：
     * 照 App 的网络安全配置，这条证书链（DER，第一张是服务器的）在这个主机名上认不认。出任何错都算不认。
     */
    @JvmStatic
    fun appTrusts(chain: Array<ByteArray>, host: String): Boolean {
        val tm = appTrust ?: return false
        return try {
            val cf = CertificateFactory.getInstance("X.509")
            val certs = Array(chain.size) { cf.generateCertificate(ByteArrayInputStream(chain[it])) as X509Certificate }
            // 第二个参数（密钥交换的名字）Android 的实现不看，rustls-platform-verifier 也是给的 "RSA"
            tm.checkServerTrusted(certs, "RSA", host)
            true
        } catch (e: Exception) {
            Log.i("CaptaeTls", "照 App 的网络安全配置不认 $host 的证书：${e.message}")
            false
        }
    }
}
