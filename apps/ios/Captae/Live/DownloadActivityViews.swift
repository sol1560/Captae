// 下载进度的 Live Activity（PLAN 3B）：锁屏上的一块和灵动岛里的几种样子。
// 这里只有画面（SwiftUI 视图），内容是「第一个正在下的 + 总进度」，和下载条说的是同一件事。
// Widget 扩展目标 CaptaeLive（apps/ios/CaptaeLive/）用 `ActivityConfiguration` 把这几个视图挂上去
// （锁屏 → `LiveLockScreen`，灵动岛的 compact / minimal / expanded → 下面对应的几个）；App 里在任务开始、进度变化、结束时更新
// （Live/LiveActivityController.swift）。这个文件 App 和扩展各编一份。
// iPhone Duo 上灵动岛沿侧边竖着放，摄像头在上，compact 的两半一上一下。模拟器上量到整块是 37×79 点（展开横放，离上边 24、离右边 30），
// 每半格里放得下的不到 20 点宽，所以环和百分比都写成「最大这么大，不够就缩」。
// 设计稿里这些视图由 Demo/LiveDemo.swift 摆在一页上截图。
import SwiftUI
import UIKit

/// Live Activity 上显示的内容（就是 ActivityKit 的 ContentState，要能编解码）
nonisolated struct LiveDownload: Hashable, Codable, Sendable {
  /// 第一个正在下的
  var title: String
  /// 封面：App Group 目录里的一张小图的路径（扩展读不到 App 自己的目录、也不能联网取图）；演示数据里是资源名
  var thumb: String?
  /// 0…1
  var progress: Double
  /// 「6.4 MB/s」
  var speed: String
  /// 「剩余 26 秒」
  var remaining: String
  /// 一共几个在下
  var count: Int
  /// 在哪台设备上下（「Sol 的 MacBook Pro」「这台 iPhone」）
  var device: String
}

/// 锁屏上的那一块（底是系统给的，这里只管内容）：封面、标题、进度条、速度和剩余时间，右上角是一共几个
struct LiveLockScreen: View {
  var d: LiveDownload
  /// 好一阵没更新了（App 被系统挂起，两分钟以后系统把它标成过期）：不再报速度和剩余时间，说一句怎么看最新的
  var stale = false

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(spacing: 10) {
        LiveThumb(name: d.thumb)
          .frame(width: 52, height: 30)
        VStack(alignment: .leading, spacing: 1) {
          Text(verbatim: d.title)
            .font(.cpSecondaryMedium)
            .foregroundStyle(Palette.ink)
            .lineLimit(1)
          Text(verbatim: d.device)
            .font(.cpSmall)
            .foregroundStyle(Palette.ink3)
            .lineLimit(1)
        }
        Spacer(minLength: 8)
        if d.count > 1 {
          Text("正在下 \(d.count) 个")
            .font(.cpSmall)
            .foregroundStyle(Palette.ink2)
        }
      }
      ProgressBar(value: d.progress, label: String(localized: "下载进度"))
      HStack(spacing: 10) {
        Text(Fmt.percent(d.progress)).foregroundStyle(stale ? Palette.ink3 : Palette.ink)
        if stale {
          Text("打开 Captae 看最新进度")
        } else {
          Text(verbatim: d.speed)
          Text(verbatim: d.remaining)
        }
        Spacer(minLength: 0)
      }
      .font(.cpMeta)
      .monospacedDigit()
      .foregroundStyle(Palette.ink3)
    }
    .padding(14)
  }
}

/// 封面小图。Live Activity 的画面是一次画出来的、不能等异步读图，所以这里直接读文件（没有就是占位的那一块）
struct LiveThumb: View {
  var name: String?

  var body: some View {
    if let name, let image = name.hasPrefix("/") ? UIImage(contentsOfFile: name) : UIImage(named: name) {
      Color.clear
        .overlay { Image(uiImage: image).resizable().scaledToFill() }
        .clipShape(.rect(cornerRadius: 7, style: .continuous))
        .accessibilityHidden(true)
    } else {
      Thumb(name: nil, radius: 7)
    }
  }
}

/// 灵动岛里的小环：总进度（黑底上，环用强调色，底圈是白的一成）
struct LiveRing: View {
  var progress: Double
  var size: CGFloat = 20
  /// 好一阵没更新了：环变灰，不再像还在走
  var stale = false

  var body: some View {
    ZStack {
      Circle().stroke(.white.opacity(0.22), lineWidth: 2.5)
      Circle()
        .trim(from: 0, to: max(0.02, progress))
        .stroke(stale ? Color.white.opacity(0.55) : Palette.accent, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
        .rotationEffect(.degrees(-90))
    }
    // 最大这么大，地方不够就跟着缩（iPhone Duo 展开时灵动岛竖着贴在侧边，实测只有 37 点宽，每半格里能用的更窄）
    .padding(1.25)
    .aspectRatio(1, contentMode: .fit)
    .frame(maxWidth: size, maxHeight: size)
    .accessibilityHidden(true)
  }
}

/// 灵动岛 compact：左边环，右边百分比
struct LiveIslandCompactLeading: View {
  var d: LiveDownload
  var stale = false
  var body: some View { LiveRing(progress: d.progress, stale: stale) }
}

struct LiveIslandCompactTrailing: View {
  var d: LiveDownload
  var stale = false
  var body: some View {
    Text(Fmt.percent(d.progress))
      .font(.cpMono(13, relativeTo: .footnote, weight: .monoMedium))
      .foregroundStyle(.white.opacity(stale ? 0.55 : 1))
      // 放不下时缩小，不被灵动岛的边切掉（竖着的灵动岛里「100%」放不下 13 点的字）
      .lineLimit(1)
      .minimumScaleFactor(0.5)
  }
}

/// 灵动岛 expanded（长按展开）：封面和标题、右边百分比，下面进度条、速度和剩余时间
struct LiveIslandExpanded: View {
  var d: LiveDownload

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack(spacing: 10) {
        LiveThumb(name: d.thumb)
          .frame(width: 52, height: 30)
        VStack(alignment: .leading, spacing: 1) {
          Text(verbatim: d.title)
            .font(.cpSecondaryMedium)
            .foregroundStyle(.white)
            .lineLimit(1)
          Text(verbatim: d.count > 1 ? "\(d.device) · \(String(localized: "正在下 \(d.count) 个"))" : d.device)
            .font(.cpSmall)
            .foregroundStyle(.white.opacity(0.6))
            .lineLimit(1)
        }
        Spacer(minLength: 8)
        Text(Fmt.percent(d.progress))
          .font(.cpMono(17, relativeTo: .body, weight: .monoMedium))
          .foregroundStyle(.white)
      }
      GeometryReader { geo in
        ZStack(alignment: .leading) {
          Capsule().fill(.white.opacity(0.2))
          Capsule().fill(Palette.accent).frame(width: geo.size.width * d.progress)
        }
      }
      .frame(height: 4)
      HStack(spacing: 10) {
        Text(verbatim: d.speed)
        Text(verbatim: d.remaining)
        Spacer(minLength: 0)
      }
      .font(.cpMeta)
      .monospacedDigit()
      .foregroundStyle(.white.opacity(0.6))
    }
  }
}

/// iPhone Duo 合上：灵动岛沿侧边竖着。从上到下是环、百分比（示意）
struct LiveIslandSide: View {
  var d: LiveDownload

  var body: some View {
    VStack(spacing: 8) {
      LiveRing(progress: d.progress, size: 22)
      Text(Fmt.percent(d.progress))
        .font(.cpMono(11, relativeTo: .caption2, weight: .monoMedium))
        .foregroundStyle(.white)
    }
  }
}
