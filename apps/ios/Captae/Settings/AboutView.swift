// 关于：logo、版本、许可证列表。Captae 自己是 AGPL-3.0；随 App 发的第三方东西逐条列出来（字体、网站图标、Rust 核心的依赖），
// 点一项看全文。全文是包里的文件：Captae 的 LICENSE 和 Rust 依赖的清单来自仓库根（project.yml 的资源），
// iOS App 不用第三方 Swift 包，没有别的要列（licenses/README.md「手机 App 的第三方库」）。
import SwiftUI

struct AboutView: View {
  @Environment(\.dynamicTypeSize) private var typeSize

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
    #if CAPTAE_FULL
      list.append(License(name: String(localized: "下载引擎"), detail: "yt-dlp、Python、FFmpeg、QuickJS、OpenSSL、LAME、dav1d", license: "LGPL · MIT", file: "ios-engine.md"))
    #endif
    #if DEBUG
      // 演示用的剧照只在 Debug 包里（project.yml 的 EXCLUDED_SOURCE_FILE_NAMES）
      list.append(License(name: String(localized: "Blender 开放电影剧照"), detail: "Big Buck Bunny、Sintel、Tears of Steel、Elephants Dream", license: "CC BY", file: "DEMO-CREDITS.md"))
    #endif
    return list
  }

  @State private var twoColumns = false

  // 有竖着的折痕时（iPhone Duo 展开横放、像书一样半开）分成左右两列，中缝就是折痕：左边 logo 和版本，右边许可列表；
  // 没有折痕时接成一列，很宽的时候（iPad）最宽 640、居中（Design/PaneSplit.swift 的 CreaseColumns，和设置页同一个做法）
  var body: some View {
    CreaseColumns(twoColumns: $twoColumns) {
      ScrollView {
        VStack(spacing: 0) {
          header
          if !twoColumns { licenseList.padding(.top, 32) }
        }
        .padding(.horizontal, Spacing.page)
        .padding(.top, 28)
        .padding(.bottom, 32)
      }
      .scrollEdgeEffectStyle(.soft, for: .all)
    } trailing: {
      ScrollView {
        licenseList
          .padding(.horizontal, Spacing.page)
          .padding(.top, 28)
          .padding(.bottom, 32)
      }
      .scrollEdgeEffectStyle(.soft, for: .all)
    }
    .pageBackground()
    .navigationTitle("关于")
    .navigationBarTitleDisplayMode(.inline)
  }

  private var header: some View {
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
    }
    .frame(maxWidth: .infinity)
  }

  private var licenseList: some View {
    VStack(spacing: 0) {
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
                  // 辅助功能的大字号下许可证的名字放到下面一行（并排时名字那一列窄得一个词折成三行）
                  if typeSize.isAccessibilitySize { badge(l.license).padding(.top, 4) }
                }
                Spacer(minLength: 8)
                if !typeSize.isAccessibilitySize { badge(l.license) }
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

      Text("下载用户自己有权保存的内容。网站的标识归各自的所有者，界面里只用来指代来源网站。")
        .font(.cpSmall)
        .foregroundStyle(Palette.ink3)
        .multilineTextAlignment(.center)
        .padding(.top, 16)
        .padding(.horizontal, 8)
    }
  }

  private var version: String {
    Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
  }

  /// 许可证的名字：等宽小字，浅灰凹面
  private func badge(_ license: String) -> some View {
    Text(verbatim: license)
      .font(.cpMono(12, relativeTo: .caption, weight: .monoMedium))
      .foregroundStyle(Palette.ink2)
      .padding(.horizontal, 7)
      .padding(.vertical, 3)
      .well(radius: 6)
  }
}

/// 许可证全文：包里的一个文件，原样显示。原文是排好版的纯文本，用等宽字；按空行分段，只画看得见的（Rust 依赖那一份一千六百多行）
struct LicenseTextView: View {
  var title: String
  var file: String
  @State private var paragraphs: [String] = []

  @State private var twoColumns = false

  // 要读的字不压在折痕上：有竖着的折痕时只用左半边（右半边空着），没有折痕时一列、最宽 640 居中（iPad 上一行不会拉到整屏宽）
  var body: some View {
    CreaseColumns(twoColumns: $twoColumns) {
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
    } trailing: {
      Color.clear
    }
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
