import java.util.Properties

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

// 发布签名：密钥和密码都在仓库外面，这里只读。两种给法，环境变量优先：
//   环境变量  CAPTAE_ANDROID_KEYSTORE（密钥库文件的路径）、CAPTAE_ANDROID_KEYSTORE_PASSWORD、CAPTAE_ANDROID_KEY_ALIAS、CAPTAE_ANDROID_KEY_PASSWORD
//   文件      ~/.config/captae/android-signing.properties，四行：storeFile=、storePassword=、keyAlias=、keyPassword=
//             （文件放在别处时用环境变量 CAPTAE_ANDROID_SIGNING_PROPERTIES 指过去）
// 都没有时 assembleRelease 照旧出没签名的包（app-*-release-unsigned.apk），不报错：F-Droid 自己编、自己签，用的就是这种。
// 给了一半、或者密钥库文件不在：停下说清楚缺什么，不悄悄出一个没签名的包。
// 这把密钥决定以后所有更新认不认，只由维护者自己建、自己保管（docs/DESIGN.md 18.10）。
data class ReleaseSigning(val storeFile: File, val storePassword: String, val keyAlias: String, val keyPassword: String)
val releaseSigning: ReleaseSigning? = run {
  val env = mapOf(
    "storeFile" to "CAPTAE_ANDROID_KEYSTORE",
    "storePassword" to "CAPTAE_ANDROID_KEYSTORE_PASSWORD",
    "keyAlias" to "CAPTAE_ANDROID_KEY_ALIAS",
    "keyPassword" to "CAPTAE_ANDROID_KEY_PASSWORD",
  ).mapValues { providers.environmentVariable(it.value).orNull?.takeIf(String::isNotBlank) }
  val home = providers.systemProperty("user.home").get()
  val propsFile = providers.environmentVariable("CAPTAE_ANDROID_SIGNING_PROPERTIES").orNull?.takeIf(String::isNotBlank)?.let(::File)
    ?: File(home, ".config/captae/android-signing.properties")
  val fromEnv = env.values.any { it != null }
  val values: Map<String, String?> = when {
    fromEnv -> env
    propsFile.isFile -> {
      val props = Properties().apply { providers.fileContents(layout.file(provider { propsFile })).asText.get().reader().use { load(it) } }
      env.keys.associateWith { props.getProperty(it)?.trim()?.takeIf(String::isNotEmpty) }
    }
    else -> return@run null
  }
  val where = if (fromEnv) "环境变量 CAPTAE_ANDROID_*" else propsFile.path
  val missing = values.filterValues { it == null }.keys
  if (missing.isNotEmpty()) throw GradleException("发布签名给得不全（$where）：缺 ${missing.joinToString("、")}。要么四样都给，要么都不给（出没签名的包）")
  val store = File(values.getValue("storeFile")!!.replaceFirst(Regex("^~"), home))
  if (!store.isFile) throw GradleException("发布签名的密钥库文件不在：$store（$where）")
  ReleaseSigning(store, values.getValue("storePassword")!!, values.getValue("keyAlias")!!, values.getValue("keyPassword")!!)
}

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
  signingConfigs {
    releaseSigning?.let { s ->
      create("release") {
        storeFile = s.storeFile
        storePassword = s.storePassword
        keyAlias = s.keyAlias
        keyPassword = s.keyPassword
      }
    }
  }
  buildTypes {
    release {
      // 没给密钥时是 null：出没签名的包
      signingConfig = signingConfigs.findByName("release")
      // R8：去掉没用到的代码（Media3 带进来的 Guava 大半用不到）、没用到的资源。按名字找的那几样在 proguard-rules.pro 里留着
      isMinifyEnabled = true
      isShrinkResources = true
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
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
  androidResources {
    // 包里只留支持的 8 种语言（docs/I18N.md 第 1 节）：依赖库（Compose、Media3、CameraX……）各带着几十种语言的字，
    // 不筛的话系统语言是别的语言时，界面是英文、读屏念的「已选中」「关闭」却是那种语言。默认资源是英文，筛的时候也要列上。
    // 中文要连地区的写法一起列：自己的字放在 b+zh+Hans / b+zh+Hant（按文字分，新加坡、香港、澳门都落得到），
    // 依赖库的中文却是 zh-rCN、zh-rTW、zh-rHK 这三份，只写前两项的话它们会被筛掉，中文界面里读屏念的就成了英文（实测过）。
    // 加语言时这里、各模块的 res/values-xx/、scripts/check-strings.py 的 LOCALES / FILTERS 一起改
    localeFilters += listOf("en", "b+zh+Hans", "b+zh+Hant", "zh-rCN", "zh-rTW", "zh-rHK", "ja", "ko", "de", "es", "fr")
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
  // App 里的网页：登录网站、读抖音（core/SiteWeb.kt）
  implementation(libs.webkit)
  // Rust 用系统证书校验的 Kotlin 部分（MIT / Apache-2.0），本地 Maven 仓库见 settings.gradle.kts
  implementation("org.rustls:rustls-platform-verifier:0.2.0")
  // 纯计算的那几块（哪些封装直接放、只下一段的时间怎么读）在电脑上跑的测试：./gradlew :app:testDebugUnitTest。只在测试里用，不进包
  testImplementation("junit:junit:4.13.2")
}
