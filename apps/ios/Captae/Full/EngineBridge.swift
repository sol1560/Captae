// 完整版（编译条件 CAPTAE_FULL，工程用 project-full.yml 生成）：手机自己的下载引擎。
// yt-dlp（内嵌的 Python 运行）、ffmpeg、ffprobe、QuickJS 都在 App 自己的进程里（iOS 不让 App 起子进程），
// C 接口在 apps/ios/Engine/captae_engine.h。Rust 在专门的线程上调 `run`，一直占到那个程序结束。
// App 里的布局（scripts/mobile/ios-engine/stage.sh 和 scripts/embed-python.sh 放进去的）：
//   engine/app   yt-dlp、captae_host.py、根证书
//   engine/bin   占位文件（核心库按文件在不在判断有没有这个工具）和 yt-dlp 的版本号
//   python       Python 标准库
#if CAPTAE_FULL
  import CaptaeEngine
  import CaptaeKit
  import Foundation
  import VideoToolbox
  import os

  nonisolated final class EngineBridge: EngineHost {
    private static let log = Logger(subsystem: "app.captae.mobile", category: "engine")

    static var binDir: String { Bundle.main.bundleURL.appending(path: "engine/bin").path(percentEncoded: false) }

    /// 打开 Python（只做一次，第一次用到时）。为空是好的，不然是原因
    private static let broken: String? = {
      let root = Bundle.main.bundleURL
      let start = Date.now
      let why = captae_engine_init(
        root.appending(path: "python").path(percentEncoded: false), root.appending(path: "engine/app").path(percentEncoded: false)
      ).map { String(cString: $0) }
      if let why {
        log.error("下载引擎打不开：\(why, privacy: .public)")
      } else {
        log.info("下载引擎打开了，用了 \(Date.now.timeIntervalSince(start), privacy: .public) 秒")
      }
      return why
    }()

    /// 登记给核心库。要在 `MobileCore(o:)` 之前调
    static func install() {
      installEngine(binDir: binDir, host: EngineBridge())
      // YouTube 的 1440p、4K 只有 AV1。这台设备解不了 AV1 的话，下回来的相册存不进、也放不了，这时先挑 H.264
      preferH264(on: !VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1))
    }

    func run(id: UInt32, tool: String, args: [String], stdin: Int32, stdout: Int32, stderr: Int32) -> Int32 {
      if let why = Self.broken {
        let line = Array("ERROR: Captae engine: \(why)\n".utf8)
        _ = write(stderr, line, line.count)
        return 127
      }
      let owned = args.map { strdup($0) }
      defer { owned.forEach { free($0) } }
      let argv = owned.map { UnsafePointer<CChar>($0) }
      return argv.withUnsafeBufferPointer { captae_engine_run(id, tool, Int32($0.count), $0.baseAddress, stdin, stdout, stderr) }
    }

    func kill(id: UInt32) { captae_engine_kill(id) }

    func interrupt(id: UInt32) -> Bool { captae_engine_interrupt(id) != 0 }
  }
#endif
