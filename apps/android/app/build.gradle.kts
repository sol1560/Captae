plugins {
  alias(libs.plugins.android.application)
  alias(libs.plugins.kotlin.compose)
}

// Rust 核心（crates/captae-mobile）编出来的东西：各 ABI 的 libcaptae_mobile.so 和 UniFFI 生成的 Kotlin 绑定。
// 由 scripts/mobile/build-rust-android.sh 生成到仓库根的 target/mobile/，不入库。
val mobileOut = rootProject.layout.projectDirectory.dir("../../target/mobile")
val coreJniLibs = mobileOut.dir("jniLibs")
val coreKotlin = mobileOut.dir("kotlin")

// 版本号只有一个出处：仓库根 Cargo.toml 的 [workspace.package] version（桌面端、命令行、服务器、iOS 都是它），发版时只改那一处。
// versionCode = 主*10000 + 次*100 + 修订，再乘 10 加一位 ABI（1 = arm64-v8a，2 = x86_64）：按 ABI 分了包，
// F-Droid 这类仓库要每个包的 versionCode 都不一样。0.5.0 → 5001 / 5002，1.0.0 → 100001 / 100002。
// iOS 那头同一个数由 scripts/mobile/version.sh 写成 xcconfig。
val captaeVersion: String = run {
  val toml = providers.fileContents(rootProject.layout.projectDirectory.file("../../Cargo.toml")).asText.get()
  val pkg = toml.substringAfter("[workspace.package]", "").substringBefore("\n[")
  Regex("""(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"""").find(pkg)?.groupValues?.get(1)
    ?: throw GradleException("仓库根 Cargo.toml 的 [workspace.package] version 读不出来，或者不是 主.次.修订 三段数字")
}
val captaeVersionCode: Int = captaeVersion.split(".").map(String::toInt).let { (major, minor, patch) -> major * 10000 + minor * 100 + patch }
val abiCodes = mapOf("arm64-v8a" to 1, "x86_64" to 2)

android {
  namespace = "app.captae.app"
  compileSdk = 37
  defaultConfig {
    applicationId = "app.captae"
    minSdk = 26
    targetSdk = 36
    versionCode = captaeVersionCode * 10
    versionName = captaeVersion
  }
  compileOptions {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
  }
  buildFeatures {
    compose = true
    // 关于页显示版本号
    buildConfig = true
  }
  // Rust 核心和下载引擎都只编了 arm64-v8a、x86_64（M1.md 第 7 节、M3-android-engine.md 第 9 节）：按 ABI 分包，
  // 别的 ABI（JNA 自带的那些）不打进去，那些手机装上就崩
  splits {
    abi {
      isEnable = true
      reset()
      include("arm64-v8a", "x86_64")
      isUniversalApk = false
    }
  }
  packaging {
    // = extractNativeLibs=true：引擎的 yt-dlp、ffmpeg 等是 lib*.so，要解压到原生库目录才能执行
    jniLibs { useLegacyPackaging = true }
  }
  sourceSets {
    getByName("main") {
      kotlin.directories.add(coreKotlin.asFile.path)
      jniLibs.directories.add(coreJniLibs.asFile.path)
    }
  }
}

// 每个 ABI 的包各有自己的 versionCode（见上面版本号那一段）
androidComponents {
  onVariants { variant ->
    variant.outputs.forEach { output ->
      val abi = output.filters.find { it.filterType == com.android.build.api.variant.FilterConfiguration.FilterType.ABI }?.identifier
      output.versionCode.set(captaeVersionCode * 10 + (abiCodes[abi] ?: 0))
    }
  }
}

// 许可证全文随 APK 发（「设置 › 关于 › 开源许可」里点开看）。出处只有仓库根的 licenses/ 和 LICENSE 一份，
// 这里把 Android 的包里实际带着的那几样收进 assets/licenses/：引擎的四样（Python、yt-dlp、QuickJS、FFmpeg，含 FFmpeg 的源码获取方式）、
// Rust 核心的依赖、Maven 依赖的清单、Apache-2.0 全文（OpenSSL 3 的许可证就是它，原样的一份）、Captae 自己的 AGPL-3.0。
// 字体和图标的两份在 :glass 的 assets/licenses/ 里。licenses/README.md「手机 App 的第三方库」一节列着这些文件。
val repoRoot = rootProject.layout.projectDirectory.dir("../..")
val licenseAssets = layout.buildDirectory.dir("generated/captaeLicenses")
val collectLicenses = tasks.register<Sync>("collectLicenses") {
  into(licenseAssets)
  from(repoRoot.dir("licenses")) {
    include("android-libraries.md", "rust-crates-mobile.md", "python/**", "yt-dlp-android/**", "quickjs/**", "ffmpeg-android/**")
    into("licenses")
  }
  from(repoRoot.file("licenses/python/LICENSE.OpenSSL.txt")) {
    rename { "Apache-2.0.txt" }
    into("licenses")
  }
  from(repoRoot.file("LICENSE")) {
    rename { "Captae-AGPL-3.0.txt" }
    into("licenses")
  }
  from(rootProject.layout.projectDirectory.file("glass/NOTICE")) {
    rename { "glass-NOTICE.txt" }
    into("licenses")
  }
}
android.sourceSets.getByName("main").assets.directories.add(licenseAssets.get().asFile.path)
tasks.named("preBuild") { dependsOn(collectLicenses) }

// 编译前检查 Rust 核心和绑定在不在；缺了就停下，告诉人跑哪个脚本
val checkCaptaeCore = tasks.register("checkCaptaeCore") {
  val so = coreJniLibs.file("arm64-v8a/libcaptae_mobile.so").asFile
  val so86 = coreJniLibs.file("x86_64/libcaptae_mobile.so").asFile
  val bindings = coreKotlin.file("uniffi/captae_mobile/captae_mobile.kt").asFile
  val tls = coreKotlin.file("app/captae/core/CaptaeTls.kt").asFile
  val maven = mobileOut.dir("maven/org/rustls/rustls-platform-verifier").asFile
  inputs.files(so, so86, bindings, tls).optional()
  doLast {
    val missing = listOf(so, so86, bindings, tls, maven).filterNot { it.exists() }
    if (missing.isNotEmpty()) {
      throw GradleException(
        "缺少 Rust 核心或 Kotlin 绑定：\n" + missing.joinToString("\n") { "  $it" } +
          "\n先在仓库根目录跑 scripts/mobile/build-rust-android.sh（生成 target/mobile/jniLibs、kotlin、maven）",
      )
    }
  }
}
tasks.named("preBuild") { dependsOn(checkCaptaeCore) }

dependencies {
  implementation(project(":glass"))
  // 下载引擎（Python + yt-dlp + QuickJS + FFmpeg），同事负责的模块
  implementation(project(":engine"))
  implementation(libs.activity.compose)
  implementation(libs.core.ktx)
  implementation(libs.kotlinx.coroutines.android)
  implementation(libs.compose.ui.tooling.preview)
  debugImplementation(libs.compose.ui.tooling)
  // UniFFI 生成的 Kotlin 绑定通过 JNA 调 .so（Apache-2.0 / LGPL-2.1 双许可，用 Apache-2.0）
  implementation("net.java.dev.jna:jna:5.17.0@aar")
  // 扫配对二维码：CameraX 取景（Apache-2.0）+ ZXing 解码（Apache-2.0，只用 core，纯 Java、不联网）
  implementation("androidx.camera:camera-camera2:1.5.0")
  implementation("androidx.camera:camera-lifecycle:1.5.0")
  implementation("androidx.camera:camera-view:1.5.0")
  implementation("com.google.zxing:core:3.5.3")
  // 素材详情里播放（1.0）：电脑上的素材经 RemoteHub 一段段取着放，这台手机上的放文件。只要 exoplayer 一个模块，见 libs.versions.toml
  implementation(libs.media3.exoplayer)
  // Rust 用系统证书校验的 Kotlin 部分（MIT / Apache-2.0），本地 Maven 仓库见 settings.gradle.kts
  implementation("org.rustls:rustls-platform-verifier:0.2.0")
  // 纯计算的那几块（哪些封装直接放、只下一段的时间怎么读）在电脑上跑的测试：./gradlew :app:testDebugUnitTest。只在测试里用，不进包
  testImplementation("junit:junit:4.13.2")
}
