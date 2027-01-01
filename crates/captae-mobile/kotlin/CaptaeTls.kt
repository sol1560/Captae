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
//
// 库说「已吊销」时再查一遍（notRevoked）：没写 OCSP 地址的证书，吊销列表一下不到库就当成已吊销，
// 见 crates/captae-mobile/src/revoked.rs。
package app.captae.core

import android.content.Context
import android.net.http.X509TrustManagerExtensions
import android.os.Build
import android.util.Log
import java.io.ByteArrayInputStream
import java.security.KeyStore
import java.security.cert.CertPathValidator
import java.security.cert.CertificateFactory
import java.security.cert.PKIXBuilderParameters
import java.security.cert.PKIXRevocationChecker
import java.security.cert.X509Certificate
import java.util.EnumSet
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

    /** 「系统 + 用户装的」全都认的那个信任管理器和它的证书库，和 rustls-platform-verifier 用的一样 */
    private val systemTrust: Pair<X509TrustManagerExtensions, KeyStore>? by lazy {
        try {
            val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
            val f = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
            f.init(store)
            f.trustManagers.filterIsInstance<X509TrustManager>().firstOrNull()?.let { X509TrustManagerExtensions(it) to store }
        } catch (e: Exception) {
            Log.w("CaptaeTls", "拿不到系统的信任管理器：$e")
            null
        }
    }

    /**
     * Rust 回头问的（`not_revoked`，名字和参数不能改）：只按吊销列表（CRL）再查一次。证书链可信、列表里没有它，或者列表下不到，返回 true；
     * 列表里有它、证书写了 OCSP 地址（那种库自己分得清）、出了别的错，都返回 false。不查主机名，Rust 那头查。
     */
    @JvmStatic
    fun notRevoked(chain: Array<ByteArray>, host: String): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return false
        val (tm, store) = systemTrust ?: return false
        return try {
            val cf = CertificateFactory.getInstance("X.509")
            val certs = Array(chain.size) { cf.generateCertificate(ByteArrayInputStream(chain[it])) as X509Certificate }
            if (hasOcsp(certs[0])) return false
            val full = tm.checkServerTrusted(certs, "RSA", host)
            val v = CertPathValidator.getInstance("PKIX")
            val check = v.revocationChecker as PKIXRevocationChecker
            // PREFER_CRLS 加 NO_FALLBACK 就是「只看 CRL」，这样 SOFT_FAIL 才管用：列表下不到不算错，列表里有它照样抛
            check.options = EnumSet.of(
                PKIXRevocationChecker.Option.PREFER_CRLS,
                PKIXRevocationChecker.Option.NO_FALLBACK,
                PKIXRevocationChecker.Option.SOFT_FAIL,
                PKIXRevocationChecker.Option.ONLY_END_ENTITY,
            )
            val p = PKIXBuilderParameters(store, null)
            p.certPathCheckers = listOf(check)
            p.isRevocationEnabled = false
            v.validate(cf.generateCertPath(full), p)
            true
        } catch (e: Exception) {
            Log.i("CaptaeTls", "再查一遍，$host 的证书还是不行：$e")
            false
        }
    }

    /** 证书的「签发者信息」（AIA）里有没有写 OCSP：找 OCSP 的 OID（1.3.6.1.5.5.7.48.1）编出来的那一串 */
    private fun hasOcsp(c: X509Certificate): Boolean {
        val aia = c.getExtensionValue("1.3.6.1.5.5.7.1.1") ?: return false
        val oid = byteArrayOf(0x06, 0x08, 0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x30, 0x01)
        return (0..aia.size - oid.size).any { i -> oid.indices.all { aia[i + it] == oid[it] } }
    }
}
