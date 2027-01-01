# release 包开着 R8（去掉没用到的代码、改短名字）。下面是不能被裁、不能改名的：都是「按名字找」的，R8 从 Kotlin 代码里看不出有人在用。
# 加了新的 JNI 入口、新的反射用法，要回来补；改完装 release 包把主路走一遍（配对、播放、存到手机、连服务器），裁坏了是运行时才崩。

# ── Rust 核心的绑定（UniFFI 生成的 uniffi.captae_mobile.*）经 JNA 调 libcaptae_mobile.so ──
# JNA 按名字反射：Library 接口的方法名就是 C 函数名，Structure 的字段名和顺序就是内存布局，Callback 接口的方法由原生代码回调。
# 绑定整包留着、不改名（它本来就都在用，留着也省不了多少）。
-keep class uniffi.captae_mobile.** { *; }
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { *; }
# JNA 里给桌面系统用的部分引用了 Android 上没有的 java.awt
-dontwarn java.awt.**

# ── Rust 经 JNI 按名字找的 ──
# CaptaeTls.init 是原生方法（Java_app_captae_core_CaptaeTls_init），appTrusts、notRevoked 由 Rust 按名字和签名回调（crates/captae-mobile/src/android.rs）
-keep class app.captae.core.CaptaeTls { *; }
# rustls-platform-verifier 的 Kotlin 部分：Rust 那头按类名、方法名调它（它的 AAR 没有自带规则，这一条是它的说明里要求加的）
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }

# Media3、CameraX、Compose、backdrop 的 AAR 自带规则，不用在这里写。
