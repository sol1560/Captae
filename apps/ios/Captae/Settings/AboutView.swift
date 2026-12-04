// 关于：logo、版本、许可证列表。Captae 自己是 AGPL-3.0；随 App 发的第三方东西逐条列出来（字体、网站图标、Rust 核心的依赖），
// 点一项看全文。全文是包里的文件：Captae 的 LICENSE 和 Rust 依赖的清单来自仓库根（project.yml 的资源），
// iOS App 不用第三方 Swift 包，没有别的要列（licenses/README.md「手机 App 的第三方库」）。
import SwiftUI

struct AboutView: View {
  private struct License: Identifiable {
    var name: String
    var detail: String
    var license: String
    /// 包里那份全文的文件名
    var file: String
    var id: String { name }
  }

  private var licenses: [License] {
    var list = [
      License(name: "Captae", detail: "github.com/sol1560/Captae", license: "AGPL-3.0", file: "LICENSE"),
      License(name: String(localized: "Geist、Geist Mono"), detail: String(localized: "字体 · The Geist Project Authors"), license: "OFL 1.1", file: "OFL.txt"),
      License(name: "Simple Icons", detail: String(localized: "YouTube、哔哩哔哩、X 等网站的图标"), license: "CC0 1.0", file: "SITE-ICONS-CREDITS.md"),
      License(name: String(localized: "Rust 库"), detail: String(localized: "Captae 核心用到的开源库"), license: "MIT · Apache 2.0", file: "rust-crates-mobile.md"),
    ]
    #if DEBUG
      // 演示用的剧照只在 Debug 包里（project.yml 的 EXCLUDED_SOURCE_FILE_NAMES）
      list.append(License(name: String(localized: "Blender 开放电影剧照"), detail: "Big Buck Bunny、Sintel、Tears of Steel、Elephants Dream", license: "CC BY", file: "DEMO-CREDITS.md"))
    #endif
    return list
  }

  var body: some View {
    ScrollView {
      VStack(spacing: 0) {
        CaptaeLogo(size: 72)
        Text("Captae")
          .font(Typo.font(.bold, 24, relativeTo: .title2))
          .foregroundStyle(Palette.ink)
          .padding(.top, 14)
        Text("版本 \(version)")
          .font(.cpSecondary)
          .monospacedDigit()
          .foregroundStyle(Palette.ink3)
          .padding(.top, 4)
        Text("开源、免费的视频下载工具")
          .font(.cpMeta)
          .foregroundStyle(Palette.ink3)
          .padding(.top, 2)

        VStack(alignment: .leading, spacing: 8) {
          SectionLabel(title: "开源许可")
          VStack(spacing: 0) {
            ForEach(Array(licenses.enumerated()), id: \.offset) { i, l in
              // 点一行看这一项的许可证全文
              NavigationLink(value: Route.license(title: l.name, file: l.file)) {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                  VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: l.name).font(.cpSecondaryMedium).foregroundStyle(Palette.ink)
                    Text(verbatim: l.detail).font(.cpMeta).foregroundStyle(Palette.ink3).fixedSize(horizontal: false, vertical: true)
                  }
                  Spacer(minLength: 8)
                  Text(verbatim: l.license)
                    .font(.cpMono(12, relativeTo: .caption, weight: .monoMedium))
                    .foregroundStyle(Palette.ink2)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .well(radius: 6)
                  Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Palette.ink4)
                    .accessibilityHidden(true)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 11)
                .contentShape(.rect)
              }
              .buttonStyle(.plain)
              .accessibilityElement(children: .combine)
              .accessibilityHint("看许可证全文")
              if i < licenses.count - 1 { RowDivider(leading: 14) }
            }
          }
          .card()
        }
        .padding(.top, 32)

        Text("下载用户自己有权保存的内容。网站的标识归各自的所有者，界面里只用来指代来源网站。")
          .font(.cpSmall)
          .foregroundStyle(Palette.ink3)
          .multilineTextAlignment(.center)
          .padding(.top, 16)
          .padding(.horizontal, 8)
      }
      .padding(.horizontal, Spacing.page)
      .padding(.top, 28)
      .padding(.bottom, 32)
    }
    // 滚动边缘：柔和的渐隐模糊，不要硬分界线（BRIEF 2.7）
    .scrollEdgeEffectStyle(.soft, for: .all)
    .pageBackground()
    .navigationTitle("关于")
    .navigationBarTitleDisplayMode(.inline)
  }

  private var version: String {
    Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
  }
}

/// 许可证全文：包里的一个文件，原样显示。原文是排好版的纯文本，用等宽字；按空行分段，只画看得见的（Rust 依赖那一份一千六百多行）
struct LicenseTextView: View {
  var title: String
  var file: String
  @State private var paragraphs: [String] = []

  var body: some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 10) {
        ForEach(Array(paragraphs.enumerated()), id: \.offset) { _, p in
          Text(verbatim: p)
            .font(.cpMono(12, relativeTo: .caption))
            .foregroundStyle(Palette.ink2)
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
        }
      }
      .padding(.horizontal, Spacing.page)
      .padding(.vertical, 16)
    }
    .scrollEdgeEffectStyle(.soft, for: .all)
    .pageBackground()
    .navigationTitle(Text(verbatim: title))
    .navigationBarTitleDisplayMode(.inline)
    .task(id: file) {
      let name = file
      paragraphs = await Task.detached { Self.load(name) }.value
    }
  }

  /// 读包里的文件，按空行分段
  nonisolated private static func load(_ file: String) -> [String] {
    let url = Bundle.main.bundleURL.appending(path: file)
    guard let text = try? String(contentsOf: url, encoding: .utf8) else { return [] }
    return text.replacing("\r\n", with: "\n").split(separator: /\n[ \t]*\n/).map { String($0).trimmingCharacters(in: .newlines) }.filter { !$0.isEmpty }
  }
}
