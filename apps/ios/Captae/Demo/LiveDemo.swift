// 设计稿 E4-live：把 Live Activity 的几种样子摆在一页上（示意）。
// 模拟器上出不来真的 Live Activity（还没有 Widget 扩展目标），所以这一页自己画了锁屏卡片的底和灵动岛的黑色外形，
// 里面的内容是 Live/DownloadActivityViews.swift 里的正式视图。只在 Debug 里。
#if DEBUG
import SwiftUI

struct LiveDemoPage: View {
  // 「剩余 26 秒」和真数据同一句、同一个拼法（跟着界面语言走；原来是写死的中文，别的语言的截图里会露出来）
  private let d = LiveDownload(
    title: "Sintel · 完整版短片", thumb: "sintel-1", progress: 0.45, speed: "6.4 MB/s", remaining: String(localized: "剩余 \(Fmt.dur(26))"), count: 3,
    device: "Sol 的 MacBook Pro")

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 22) {
        Text("下载进度的 Live Activity（示意）")
          .font(.cpTitle)
          .foregroundStyle(Palette.ink)
        block("锁屏") {
          LiveLockScreen(d: d)
            .background(Palette.card, in: .rect(cornerRadius: 22, style: .continuous))
            .overlay { RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(Palette.line, lineWidth: 0.5) }
        }
        block("灵动岛：平常") {
          HStack(spacing: 0) {
            LiveIslandCompactLeading(d: d)
            Spacer(minLength: 0)
            LiveIslandCompactTrailing(d: d)
          }
          .padding(.horizontal, 10)
          .frame(width: 216, height: 37)
          .background(.black, in: .capsule)
          .frame(maxWidth: .infinity)
        }
        block("灵动岛：长按展开") {
          LiveIslandExpanded(d: d)
            .padding(18)
            .background(.black, in: .rect(cornerRadius: 40, style: .continuous))
        }
        block("iPhone Duo 合上：灵动岛沿右侧那一列竖着，摄像头在上") {
          HStack(alignment: .top, spacing: 16) {
            VStack(spacing: 10) {
              // 摄像头
              Circle().fill(Color(hex: 0x1C1C1E)).frame(width: 12, height: 12).padding(.top, 13)
              LiveIslandSide(d: d)
              Spacer(minLength: 0)
            }
            .frame(width: 44, height: 112)
            .background(.black, in: .capsule)
            Text("环是总进度，下面是百分比。系统给这一列多大地方、展开时往哪边长，还没有在真机上量过，正式做的时候照实测的来")
              .font(.cpMeta)
              .foregroundStyle(Palette.ink3)
              .fixedSize(horizontal: false, vertical: true)
          }
        }
      }
      .padding(.horizontal, Spacing.page)
      .padding(.top, 8)
      .padding(.bottom, 24)
    }
    .pageBackground()
    .preferredColorScheme(.light)
  }

  private func block<Content: View>(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      SectionLabel(title: title)
      content()
    }
  }
}
#endif
