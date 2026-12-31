// 设置：系统分组列表（Form），从下载页右上角「更多」进。对照桌面端 `dialogs/Settings.tsx`、`screenshots/settings.png`：
// 白卡里一行一项。底色换成和其他页一样的 #f7f7f7（系统列表的默认底色是偏蓝的灰）。
// 分组：下载、电脑、网络、关于（BRIEF 第 4 节 07）。代理只有「不用」和「手动填写」（手机上没有「跟随系统」，计划 1）。
// 1.0（PLAN 3B）：这一页不分栏。有竖着的折痕时（iPhone Duo 展开横放、像书一样半开）分成左右两列，中缝就是系统给的折痕区域：
// 左边「下载」，右边「电脑和服务器」「网络」「关于」，折痕里不放可点的东西和要读的字。没有折痕时还是一列。
import SwiftUI

struct SettingsView: View {
  @Environment(AppModel.self) private var model
  @State private var twoColumns = false

  var body: some View {
    CreaseColumns(twoColumns: $twoColumns) {
      Form {
        downloadSection
        // 没有折痕：接成一列
        if !twoColumns { otherSections }
      }
      .formLook()
    } trailing: {
      Form {
        otherSections
      }
      .formLook()
    }
    .pageBackground()
    .navigationTitle("设置")
    // 改了就存（核心的 settings.json + mobile.json，「存到」在 UserDefaults）。代理地址打字时不每个字存一次，离开这页时存
    .onChange(of: model.settings) { old, new in
      var a = old, b = new
      a.proxyURL = ""
      b.proxyURL = ""
      if a != b { model.saveSettings() }
    }
    .onDisappear { model.saveSettings() }
  }

  @ViewBuilder
  private var downloadSection: some View {
    @Bindable var model = model
      Section {
        Picker("存到", selection: $model.settings.saveTo) {
          ForEach(PhoneSettings.SaveTo.allCases) { Text(LocalizedStringKey($0.rawValue)).tag($0) }
        }
        .wrappingValue()
        // 默认清晰度、格式只对网页链接有用（直链、M3U8 照原样下）
        Picker("默认清晰度", selection: $model.settings.quality) {
          ForEach(PhoneSettings.qualities, id: \.label) { Text(LocalizedStringKey($0.label)).tag($0.label) }
        }
        .wrappingValue()
        Picker("格式", selection: $model.settings.format) {
          ForEach(PhoneSettings.formats, id: \.label) { Text(LocalizedStringKey($0.label)).tag($0.label) }
        }
        .wrappingValue()
        Picker("同时下载", selection: $model.settings.concurrency) {
          ForEach(1...5, id: \.self) { Text("\($0) 个").tag($0) }
        }
        .wrappingValue()
        Picker("选清晰度等", selection: $model.settings.pickSeconds) {
          ForEach(Set([3, 6, 10, 15, 30, model.settings.pickSeconds]).sorted(), id: \.self) { Text("\($0) 秒").tag($0) }
        }
        .wrappingValue()
      } header: {
        Text("下载").font(.cpMeta)
      } footer: {
        Text(model.settings.saveTo == .photosAndFiles ? "视频和图片存进相册，声音存到「文件」› Captae" : "全部存到「文件」› Captae")
          .font(.cpMeta)
      }
  }

  @ViewBuilder
  private var otherSections: some View {
    @Bindable var model = model
      #if CAPTAE_FULL
        Section {
          NavigationLink("已登录的网站", value: Route.logins)
        } header: {
          Text("网站").font(.cpMeta)
        }
      #endif

      Section {
        // 打开「管理设备」sheet（和标题菜单里的「管理设备…」是同一张）
        Button {
          model.managePath = []
          model.manageComputers = true
        } label: {
          // 名字长（日文、德文这些）时名字自己折行，右边的「1 台 ›」留在第一行不动
          // （原来用系统的 LabeledContent：名字一折行，值就被挤到下一行；日文为此换了短说法）
          HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("已配对的电脑和服务器")
              .fixedSize(horizontal: false, vertical: true)
              .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 6) {
              Text(model.computers.isEmpty ? "还没有" : "\(model.computers.count) 台")
              Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.ink4)
                .accessibilityHidden(true)
            }
            .fixedSize()
          }
          // 读屏：这一行是一个落点，名字只读一遍，后面跟着「几台」
          .accessibilityElement(children: .combine)
        }
        .foregroundStyle(Palette.ink)
      } header: {
        Text("电脑和服务器").font(.cpMeta)
      }

      Section {
        Picker("代理", selection: $model.settings.proxy) {
          ForEach(PhoneSettings.Proxy.allCases) { Text(LocalizedStringKey($0.rawValue)).tag($0) }
        }
        .wrappingValue()
        if model.settings.proxy == .manual {
          TextField("代理地址", text: $model.settings.proxyURL, prompt: Text("http://127.0.0.1:7890"))
            .font(.cpMono(15, relativeTo: .body))
            .keyboardType(.URL)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
        }
      } header: {
        Text("网络").font(.cpMeta)
      } footer: {
        Text(verbatim: proxyFooter)
          .font(.cpMeta)
      }

      Section {
        LabeledContent("版本", value: appVersion)
        NavigationLink("开源许可", value: Route.about)
        Link(destination: URL(string: "https://github.com/sol1560/Captae")!) {
          LabeledContent("源代码") {
            Text(verbatim: "github.com/sol1560/Captae").font(.cpMono(13, relativeTo: .footnote))
          }
        }
      } header: {
        Text("关于").font(.cpMeta)
      }
  }

  /// 「网络」底下那句。这里的代理管的是这台设备自己发出去的请求：自己下载、连自己部署的服务器（经公网）；
  /// 连局域网里的电脑不走代理；交给电脑、服务器下的，用的是它们自己的网络。配了哪种就说哪种
  private var proxyFooter: String {
    let servers = model.computers.contains { $0.kind == .server }
    let computers = model.computers.contains { $0.kind == .computer }
    if model.settings.proxy == .manual {
      let format = String(localized: "要写成 协议://地址:端口，比如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080")
      return servers ? format + String(localized: "。连服务器也走这个代理") : format
    }
    switch (computers, servers) {
    case (_, false): return String(localized: "不经过代理，直接连接。交给电脑下的不受这里影响")
    case (false, true): return String(localized: "不经过代理，直接连接，连服务器也是。交给服务器下的用服务器自己的网络")
    case (true, true): return String(localized: "不经过代理，直接连接，连服务器也是。交给电脑、服务器下的用它们自己的网络")
    }
  }

  private var appVersion: String {
    Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
  }
}

/// 设置里的选择器：平常是系统的菜单样式（点一下出菜单）。辅助功能的大字号下系统的菜单样式只给选中的值一行，
/// 长一点的被截成「Fotos…teien」「Best…ualität」；这时换成系统的另一种样式（点进去是一页列表），值在行里能折行
private struct WrappingValue: ViewModifier {
  @Environment(\.dynamicTypeSize) private var typeSize

  func body(content: Content) -> some View {
    if typeSize.isAccessibilitySize {
      content.pickerStyle(.navigationLink)
    } else {
      content
    }
  }
}

extension View {
  fileprivate func wrappingValue() -> some View { modifier(WrappingValue()) }

  /// 设置页里系统分组列表的样子：底色换成和其他页一样的 #f7f7f7，滚动边缘用柔和的渐隐（BRIEF 2.7）
  fileprivate func formLook() -> some View {
    scrollEdgeEffectStyle(.soft, for: .all)
      .headerProminence(.standard)
      .scrollContentBackground(.hidden)
  }
}
