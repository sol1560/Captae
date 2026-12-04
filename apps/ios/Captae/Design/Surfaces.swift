// 内容层的面：白卡、凹面、分组标题。都不透明，不做玻璃（BRIEF 第 1 节：玻璃只给浮在内容上的东西）。
import SwiftUI

/// 并排的两三颗按钮（或者一行字加一颗按钮）：放得下就并排，放不下（译文长、字号大）就上下排。
/// 谁让位的规矩（1.0 第 5 阶段）：标题、主机名这类可以省略；按钮上的字和状态不截，放不下就换行、上下排。
/// 并排那一种里每颗都要是「有多宽占多宽」的（按钮样式里一行的字本来就是），这样才量得出放不放得下
struct FitRow<Content: View>: View {
  var spacing: CGFloat = 10
  /// 上下排时靠哪边
  var alignment: HorizontalAlignment = .center
  /// 并排时后面要不要顶一个弹簧（靠左排）
  var leading = false
  @ViewBuilder var content: Content

  var body: some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: spacing) {
        content
        if leading { Spacer(minLength: 0) }
      }
      VStack(alignment: alignment, spacing: spacing) { content }
    }
  }
}

extension View {
  /// 白卡：圆角 14，投影 `0 0 0 .5px rgba(0,0,0,.08), 0 1px 2px rgba(0,0,0,.04)`（桌面端 `--sh-card`）
  func card(radius: CGFloat = Radius.lg) -> some View {
    background {
      RoundedRectangle(cornerRadius: radius, style: .continuous)
        .fill(Palette.card)
        .shadow(color: .black.opacity(0.04), radius: 1, y: 1)
        .overlay {
          RoundedRectangle(cornerRadius: radius, style: .continuous)
            .strokeBorder(Color.black.opacity(0.08), lineWidth: 0.5)
        }
    }
  }

  /// 凹面：卡片里的浅灰底（状态行、分段控件的底）
  func well(radius: CGFloat = Radius.md) -> some View {
    background(Palette.well, in: .rect(cornerRadius: radius, style: .continuous))
  }

  /// 页面底色 #f7f7f7，铺满到屏幕边缘（导航栏、标签栏下面也是这个色，系统玻璃透出来的就是它）
  func pageBackground() -> some View {
    background(Palette.main.ignoresSafeArea())
  }
}

extension View {
  /// 在滚动视图上方固定一块（封面、预览），内容从它下面滚过。
  /// iOS 27 起用 `safeAreaBar`（系统按顶栏给柔和的渐隐边缘，BRIEF 2.7）；26 上用 `safeAreaInset`：
  /// 实测 iPad（iOS 26.5）上 `safeAreaBar` 放在并排的一格里时位置会偏、下面的内容被它压住一截
  @ViewBuilder
  func pinnedTop<Bar: View>(@ViewBuilder _ bar: () -> Bar) -> some View {
    if #available(iOS 27.0, *) {
      safeAreaBar(edge: .top, spacing: 0, content: bar)
    } else {
      safeAreaInset(edge: .top, spacing: 0, content: bar)
    }
  }
}

/// 分组标题：卡片上方的一行小字（「在手机上」「进行到哪一步」）
struct SectionLabel: View {
  var title: Text
  /// 后半句（个数、在线状态）：调用处已经是本地化好的字符串
  var detail: String?

  /// 界面文字：字面量会进 Localizable.xcstrings
  init(title: LocalizedStringKey, detail: String? = nil) {
    self.title = Text(title)
    self.detail = detail
  }

  /// 数据（设备名）：原样显示，不进本地化
  init(verbatim title: String, detail: String? = nil) {
    self.title = Text(verbatim: title)
    self.detail = detail
  }

  var body: some View {
    // 拼成一段文字：大字号时整句自然换行，不会把后半截挤到右边一列
    Text("\(title.font(.cpSection).foregroundStyle(Palette.ink2))\(Text(verbatim: detail.map { "  ·  \($0)" } ?? "").font(.cpMeta).foregroundStyle(Palette.ink3))")
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 4)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(.isHeader)
  }
}

/// 白卡里一行「名字 … 值」（素材信息、关于页）
struct InfoRow: View {
  var label: String
  var value: String
  var mono = false
  var link = false

  var body: some View {
    HStack(alignment: .firstTextBaseline, spacing: 12) {
      Text(label)
        .font(.cpSecondary)
        .foregroundStyle(Palette.ink3)
        .frame(minWidth: 64, alignment: .leading)
      Text(value)
        .font(mono ? .cpMono(14, relativeTo: .subheadline) : .cpSecondary)
        .foregroundStyle(link ? Palette.accentInk : Palette.ink)
        .frame(maxWidth: .infinity, alignment: .leading)
        .multilineTextAlignment(.leading)
    }
    .padding(.vertical, 11)
    .accessibilityElement(children: .combine)
  }
}

/// 白卡里行与行之间的分隔线（左边对齐文字）
struct RowDivider: View {
  var leading: CGFloat = 0
  var body: some View {
    Rectangle().fill(Palette.line).frame(height: 0.5).padding(.leading, leading)
  }
}
