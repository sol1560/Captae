// 简单剪辑（PLAN 3D）：标出要留的几段，或者在逐句字幕上选几句删掉；不动原文件，存成一份剪辑方案。
// 手机和 iPad 上只做方案：电脑 / 服务器上的素材发回去导出，这台设备上的素材在本机导出（AVFoundation 直通，不重新编码）。
// 方案的读写、撤销、导出在 App/AppModel+Edit.swift；按字幕删句子的换算只有核心库那一份。
// 手指就能做完全部操作；Apple Pencil 做的是同样的事，只是更方便（手势只看笔尖在哪，不要压感和悬停，
// 所以 iPhone Duo 支持的 USB-C 那支也能用）：
//   在时间轴上拖：标出一段。  在一句字幕上横着划一道：删掉这一句。  圈住几句：一起选中。（Edit/Ink.swift、InkLayer.swift）
// iPad 配 Apple Pencil Pro 时多三样，都只是额外的：捏一下出工具盘、悬停在时间轴上预览那一帧、双击换工具。
//
// 排布：两块，画面一块、逐句字幕一块，用系统的 ArrangementView（split）。
//   宽大于高（iPhone Duo 展开横放、iPad 横放）：左画面，右字幕；时间轴在画面下面。分界对齐折痕。
//   高大于宽（合上、展开竖放）：上画面，下字幕；时间轴挪到字幕那一块的最上面。
//   半折平放在桌上：系统让两块各占折痕的一边，正好是上半屏画面、下半屏字幕、时间轴和控制。
//   上下分、又没有折痕（合上竖放）：上面那块只占画面和控制要的高度（最多一半），宽银幕的片子下面不留一截空的。
//   又宽又矮（外屏横放、普通 iPhone 横放）：实测系统的 split 这时只剩画面一块，字幕和导出栏都没了，改用普通的左右分栏。
//   iOS 26 / 27.0 上没有 ArrangementView，用同样规则的普通左右 / 上下分栏。
// 撤销、重做、时间轴放大缩小放在工具栏里：iPhone Duo 上工具栏在右侧那一列，和别的控件在同一边。
// 时间轴（胶片条 + 波形）是这个产品特有的，系统控件里没有，自己画；别的都是系统控件和现成的部件。
// 动效（docs/MOTION.md 4.1「手机端的剪辑」）：时间轴上拖段、拖两端 1:1 跟手，没有缓动、松手不带惯性；
// 波形、刻度、段的增删、划掉和恢复都直接变；导出栏几种样子之间用状态互换（弹簧 0.3s，减少动态效果时只淡入淡出）。
import AVFoundation
import CaptaeKit
import SwiftUI

struct EditView: View {
  var ref: AssetRef

  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduce
  @State private var fold = FoldMetrics()

  private var asset: Asset { ref.asset }
  /// 宽大于高：时间轴跟着画面；不然跟着字幕
  private var wide: Bool { fold.size.width > fold.size.height }

  var body: some View {
    ZStack {
      Color.clear.readFold { fold = $0 }
      // Apple Pencil Pro：捏一下出工具盘（再捏一下收起）、双击换工具
      PencilProHost { at in
        model.edit.paletteAt = model.edit.paletteAt == nil ? (at ?? CGPoint(x: fold.size.width / 2, y: fold.size.height / 2)) : nil
      } onDoubleTap: {
        let all = InkTool.allCases
        model.edit.tool = all[((all.firstIndex(of: model.edit.tool) ?? 0) + 1) % all.count]
      }
      EditSplit(aspect: editAspect(model, ref)) {
        EditCanvas(ref: ref, showsTimeline: wide)
      } secondary: {
        EditScript(ref: ref, showsTimeline: !wide)
      }
      if let at = model.edit.paletteAt, fold.measured {
        // 开在笔尖旁边，不出这一页的边
        PencilPalette(ref: ref)
          .position(x: min(max(at.x, 130), max(130, fold.size.width - 130)), y: min(max(at.y - 44, 40), max(40, fold.size.height - 40)))
          // 从笔尖那一侧（它的下沿）长出来，不是从自己的中心（课程 01/09：弹出来的东西从触发它的地方出来）；收起只淡出、更短
          .transition(.palette(reduce: reduce))
      }
    }
    .animation(Motion.swap, value: model.edit.paletteAt)
    .pageBackground()
    .navigationTitle("剪辑")
    .navigationSubtitle(asset.title)
    .navigationBarTitleDisplayMode(.inline)
    // 剪辑是一件专心做的事：底部的标签栏和下载条收起来，把地方让给时间轴和字幕（返回键还在原位）
    .toolbarVisibility(.hidden, for: .tabBar)
    .toolbar {
      ToolbarItemGroup(placement: .topBarTrailing) {
        Button("撤销", systemImage: "arrow.uturn.backward") { model.editUndo(ref) }
          .disabled(model.edit.undo.isEmpty)
        Button("重做", systemImage: "arrow.uturn.forward") { model.editRedo(ref) }
          .disabled(model.edit.redo.isEmpty)
        EditMenu(ref: ref)
      }
    }
    .task(id: model.key(ref)) {
      // 画面用的是整个 App 那一个播放器：从预览点进来接着刚才的位置
      if ref.same(model.stage.current) {
        model.stage.player.pause()
        if !model.isDemo { model.edit.playhead = model.stage.position }
      } else {
        var at = ref
        at.seek = model.isDemo || model.editing(ref) ? model.edit.playhead : 0
        model.play(at, paused: true)
      }
      await model.openEdit(ref)
    }
    // 离开这一页：这条要不是素材库、搜索里正选着的那一条（从长按菜单直接进来的），就把它停下来。
    // 不然返回以后声音还在响，却没有哪里显示它、能让它停（`settleStage` 就是管这件事的；选着的那一条它不动，回到详情接着放）
    .onDisappear { model.settleStage() }
    // 播着的时候播放头跟着走（播放器半秒报一次位置）。这里只改数，不带动画：「中间匀速带过去」只挂在播放头那根线自己身上
    // （EditTimeline 里的 Playhead）。原来是在这里 withAnimation，读这个数的别处（现在第几秒那几个字、正在说的一句的高亮、
    // 放大以后这一屏跟过去）也跟着做半秒的匀速过渡：数字在糊着换、高亮慢慢淡过去，都不该动（MOTION 1.4：跟着播放变的数据不动）
    .onChange(of: model.stage.position) { _, t in
      guard ref.same(model.stage.current), !model.stage.still else { return }
      model.edit.playhead = t
    }
  }
}

/// 跳到这一秒：播放头马上到位，不带过去
@MainActor
func editSeek(_ model: AppModel, _ t: Double) {
  var tx = Transaction()
  tx.disablesAnimations = true
  withTransaction(tx) { model.edit.playhead = t }
  model.stage.seek(t)
}

/// 工具栏里的「时间轴」菜单：放大、缩小、看整条；按字幕剪时的留白
private struct EditMenu: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model

  private var total: Double { max(ref.asset.duration ?? 1, 1) }

  var body: some View {
    Menu("时间轴", systemImage: "plus.magnifyingglass") {
      Button("放大", systemImage: "plus.magnifyingglass") { model.zoomTimeline(total: total, by: 2) }
        .disabled(model.timelineSpan(total: total) <= EditState.minSpan)
      Button("缩小", systemImage: "minus.magnifyingglass") { model.zoomTimeline(total: total, by: 0.5) }
        .disabled(model.edit.viewTo == 0)
      Button("看整条", systemImage: "arrow.left.and.right") { model.zoomTimeline(total: total, by: 0) }
        .disabled(model.edit.viewTo == 0)
      // 留白：按字幕删句子、只留几句时，留下的句子前后各多留几秒（只管之后的操作，已经减过的不重算）
      Section("按字幕剪时的留白") {
        Picker("留白", selection: Binding(get: { model.edit.pad }, set: { v in model.editChange(ref) { $0.pad = v } })) {
          Text("不留").tag(0.0)
          Text("0.3 秒").tag(0.3)
          Text("0.5 秒").tag(0.5)
          Text("1 秒").tag(1.0)
        }
      }
      .disabled(!model.edit.loaded && !model.isDemo)
    }
  }
}

extension EditState {
  /// 时间轴最多放大到一屏这么多秒
  static let minSpan = 6.0
}

extension AppModel {
  /// 时间轴现在一屏是多少秒
  func timelineSpan(total: Double) -> Double {
    edit.viewTo > 0 ? edit.viewTo - edit.viewFrom : total
  }

  /// 放大（factor > 1）、缩小（< 1）、看整条（0）。以播放头为中心
  func zoomTimeline(total: Double, by factor: Double) {
    guard factor > 0 else {
      edit.viewFrom = 0
      edit.viewTo = 0
      return
    }
    setTimelineSpan(total: total, span: timelineSpan(total: total) / factor, around: edit.playhead)
  }

  func setTimelineSpan(total: Double, span: Double, around center: Double) {
    let span = max(min(EditState.minSpan, total), span)
    guard span < total * 0.98 else {
      edit.viewFrom = 0
      edit.viewTo = 0
      return
    }
    let from = min(max(0, center - span / 2), total - span)
    edit.viewFrom = from
    edit.viewTo = from + span
  }
}

// MARK: - 两块怎么分

/// 画面一块、字幕一块。iOS 27.1 以上是系统的 ArrangementView，分界按折痕现算（S4b 5.2 的写法）；以下是同样规则的普通分栏
private struct EditSplit<Primary: View, Secondary: View>: View {
  /// 画面的宽高比（上下分时算上面那块要多高）
  var aspect: CGFloat
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  var body: some View {
    if #available(iOS 27.1, *) {
      CreaseAligned(aspect: aspect) { primary } secondary: { secondary }
    } else {
      GeometryReader { geo in
        PlainSplit(size: geo.size, aspect: aspect) { primary } secondary: { secondary }
      }
    }
  }
}

/// 上下分、没有折痕时，上面那块（画面 + 播放那一行）占整页高度的几成：够放就行，最多一半。
/// 76 = 上边距 8 + 画面和控制之间 10 + 控制那一行 46 + 下边距 12；算少了也不要紧，画面会让（`layoutPriority(-1)`）
@MainActor
private func stackedShare(_ size: CGSize, aspect: CGFloat) -> CGFloat {
  guard size.height > 0, aspect > 0 else { return 0.5 }
  return min(0.5, ((size.width - Spacing.page * 2) / aspect + 76) / size.height)
}

/// 不用系统 split 时的分栏：宽大于高左右平分，不然上下分
private struct PlainSplit<Primary: View, Secondary: View>: View {
  var size: CGSize
  var aspect: CGFloat
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  var body: some View {
    if size.width > size.height {
      HStack(spacing: 0) {
        primary.frame(maxWidth: .infinity, maxHeight: .infinity)
        secondary.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    } else {
      VStack(spacing: 0) {
        primary.frame(maxWidth: .infinity).frame(height: size.height * stackedShare(size, aspect: aspect))
        secondary.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
  }
}

/// split 的分界对齐折痕。比例用折痕区域现算（没生效的也算），放平时分界就已经在折痕边上，折起来第一块不动。
/// 没有折痕（iPad、合上）时比例是空的，系统照默认平分
@available(iOS 27.1, *)
private struct CreaseAligned<Primary: View, Secondary: View>: View {
  var aspect: CGFloat
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  var body: some View {
    GeometryReader { geo in
      if geo.size.width > geo.size.height, geo.size.height < 500 {
        // 又宽又矮（iPhone Duo 外屏横放）：系统的 split 只留下第一块，自己左右分
        PlainSplit(size: geo.size, aspect: aspect) { primary } secondary: { secondary }
      } else {
        arranged(geo)
      }
    }
  }

  private func arranged(_ geo: GeometryProxy) -> some View {
    Group {
      // frame 是相对这个 GeometryReader 的坐标
      let crease = geo.reservedRegions(kind: .division, options: [.includeInactive]).first?.frame
      // 折痕要整个在容器里面才算数（分屏时窗口边上只有一小条折痕区域）
      let h: CGFloat? = crease.flatMap { c in
        c.height > c.width && c.minX > 0 && c.maxX < geo.size.width ? c.minX / geo.size.width : nil
      }
      let v: CGFloat? = crease.flatMap { c in
        c.width > c.height && c.minY > 0 && c.maxY < geo.size.height ? c.minY / geo.size.height : nil
      }
      // 上下分又没有折痕：上面那块只要画面和控制那么高
      let fit: CGFloat? = h == nil && v == nil && geo.size.height > geo.size.width ? stackedShare(geo.size, aspect: aspect) : nil
      ArrangementView {
        primary.splitArrangementLayoutRatio(idealHorizontal: h, idealVertical: v ?? fit)
      } secondary: {
        secondary
      }
      .arrangementViewStyle(.split)
    }
  }
}

/// 画面的宽高比：片子自己的（读到了用读到的，没读到先用素材记着的宽高，都没有按 16:9）。
/// 和桌面端放大后的预览同一个规矩：按片子的比例摆在页面的底色上，不垫黑底，宽银幕上下没有黑边、竖屏两边也没有；
/// 比例夹在 0.4 到 3 之间，特别扁、特别瘦的片子不至于缩成一条线。声音没有画面，是一条扁的波形（3.2）
@MainActor
private func editAspect(_ model: AppModel, _ ref: AssetRef) -> CGFloat {
  let a = ref.asset
  if a.kind == .audio { return 3.2 }
  var r: CGFloat = 16 / 9
  if ref.same(model.stage.current), let s = model.stage.videoSize {
    r = s.width / s.height
  } else if let w = a.width, let h = a.height, w > 0, h > 0 {
    r = CGFloat(w) / CGFloat(h)
  }
  return min(max(r, 0.4), 3)
}

// MARK: - 画面这一块

private struct EditCanvas: View {
  var ref: AssetRef
  var showsTimeline: Bool
  @Environment(AppModel.self) private var model

  private var ratio: CGFloat { editAspect(model, ref) }

  @ViewBuilder
  private var screen: some View {
    if ref.asset.kind == .audio {
      // 声音没有画面：一条扁的波形（素材库里声音素材的那一种）
      Thumb(name: nil, radius: 0, audio: true)
        .aspectRatio(3.2, contentMode: .fit)
    } else {
      PlayerSurface(player: model.stage.player)
        // 第一帧出来之前先垫着封面，不留一块空的
        .background {
          if model.stage.videoSize == nil || !ref.same(model.stage.current) {
            Thumb(name: ref.asset.thumb, radius: 0)
          }
        }
        .aspectRatio(ratio, contentMode: .fit)
    }
  }

  var body: some View {
    VStack(spacing: 10) {
      screen
        .clipShape(.rect(cornerRadius: Radius.lg, style: .continuous))
        // 画面让位给下面的控制：这一块矮的时候（合上、半折平放的上半屏）画面跟着缩
        .layoutPriority(-1)
      Transport(ref: ref)
      if showsTimeline {
        EditTimeline(ref: ref)
          .padding(.top, 4)
        SpanList(ref: ref)
      }
      Spacer(minLength: 0)
    }
    .padding(.horizontal, Spacing.page)
    .padding(.top, 8)
    .padding(.bottom, 12)
  }
}

/// 播放画面：不带系统的控制条（剪辑页的控制在下面那一行和时间轴上）
struct PlayerSurface: UIViewRepresentable {
  let player: AVPlayer

  func makeUIView(context: Context) -> PlayerLayerView {
    let v = PlayerLayerView()
    v.playerLayer.player = player
    v.playerLayer.videoGravity = .resizeAspect
    // 不画底：画面按片子自己的比例摆，四周露出的是页面的底色
    v.backgroundColor = .clear
    return v
  }

  func updateUIView(_ v: PlayerLayerView, context: Context) {
    if v.playerLayer.player !== player { v.playerLayer.player = player }
  }
}

final class PlayerLayerView: UIView {
  override class var layerClass: AnyClass { AVPlayerLayer.self }
  var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
}

/// 画面下面一行：播放 / 暂停、现在在哪、标起点和终点
private struct Transport: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduce

  private var total: Double { ref.asset.duration ?? 0 }
  private var playing: Bool { model.stage.playing && ref.same(model.stage.current) }

  var body: some View {
    // 放不下带字的两颗按钮时（外屏横放的半边）只剩图标，名字还在旁白里
    ViewThatFits(in: .horizontal) {
      row.labelStyle(.titleAndIcon)
      row.labelStyle(.iconOnly)
    }
  }

  private var row: some View {
    HStack(spacing: 10) {
      Button {
        let p = model.stage.player
        if p.rate == 0 { p.play() } else { p.pause() }
      } label: {
        Image(systemName: playing ? "pause.fill" : "play.fill")
          .font(.system(size: 14, weight: .semibold))
          .foregroundStyle(.white)
          .frame(width: 36, height: 36)
          .background(Palette.ink, in: .circle)
          // 画出来 36 点，点按区 44 点（课程 01/09「Appropriate target area」），位置不变
          .padding(4)
          .contentShape(.circle)
          .padding(-4)
          // 图标互换（暂停 ↔ 继续）：100ms，缩到 .5 加一点模糊（MOTION c7）
          .id(playing)
          .transition(.iconSwap(reduce: reduce))
      }
      .buttonStyle(.circle)
      .animation(Motion.iconSwap, value: playing)
      .accessibilityLabel(playing ? Text("暂停") : Text("播放"))
      Text(verbatim: "\(Fmt.clock(model.edit.playhead)) / \(Fmt.clock(total))")
        .font(.cpMono(13, relativeTo: .footnote))
        .foregroundStyle(Palette.ink2)
        .lineLimit(1)
        // 辅助功能的大字号下这一行放不下「0:00 / 12:14」：宁可缩小也不把总长截掉（0.8 时只剩「0:00 /…」）
        .minimumScaleFactor(0.5)
        // 字只跟到 accessibility1（和下面片段的胶囊、导出条一样）：iPhone Duo 合上、最大字号时缩到一半也放不下，总长被截成「14:…」
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
      Spacer(minLength: 4)
      // 标一段：先点「起点」，再点「终点」。和在时间轴上拖出一段是一回事
      Group {
        Button("起点", systemImage: "arrow.right.to.line") { mark(start: true) }
          .buttonStyle(.secondary)
        Button("终点", systemImage: "arrow.left.to.line") { mark(start: false) }
          .buttonStyle(.secondary)
      }
      // 方案读到之前不让标（免得拿空的把存着的盖掉）
      .disabled(!model.edit.loaded && !model.isDemo)
    }
  }

  private func mark(start: Bool) {
    let t = model.edit.playhead
    if start {
      model.addSpan(ref, from: t, to: min(total, t + 10))
    } else if let id = model.edit.activeSpan {
      let before = model.edit.snapshot
      model.resizeSpan(ref, id: id, end: t)
      model.resizeSpan(ref, id: id, from: before)
    }
  }
}

/// 标出来的几段：一段一颗胶囊（起止时间），点一颗选中它；选中的那一段可以去掉。放得下才出现（宽的时候在时间轴下面）
private struct SpanList: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model

  var body: some View {
    ViewThatFits(in: .vertical) {
      // 一行：几颗胶囊，最右边一颗「去掉这一段」（选中了一段才有）。
      // 全都放得下：按钮带字。放不下（段多、译文长、字大）：胶囊横着滚，按钮只留图标，把地方让给胶囊，名字还在读屏里。
      // 原来是按钮一直带字，德文、西文、日文为了不挤掉第三颗胶囊换成了短说法
      ViewThatFits(in: .horizontal) {
        HStack(spacing: 6) {
          capsules
          Spacer(minLength: 0)
          if let id = model.edit.activeSpan { removeButton(id).labelStyle(.titleOnly).fixedSize() }
        }
        HStack(spacing: 6) {
          ScrollView(.horizontal, showsIndicators: false) { capsules }
          if let id = model.edit.activeSpan { removeButton(id).labelStyle(.iconOnly) }
        }
      }
      // 多出来的点按区（上下各 7 点）算在这一行里（不然被裁掉），外面收回去：位置和原来一样
      .padding(.vertical, -7)
      // 胶囊上是「第几段、几分几秒到几分几秒」，时间轴上本来就看得到；辅助功能的大字号下不再跟着一直放大
      // （放到最大时一屏只看得到一颗多），和上面那排刻度一样有个上限
      .dynamicTypeSize(...DynamicTypeSize.accessibility1)
      .padding(.top, 4)
      // 放不下：不出现（时间轴上照样看得到、点得到每一段）
      Color.clear.frame(height: 0)
    }
  }

  private var capsules: some View {
    HStack(spacing: 6) {
      ForEach(Array(model.edit.spans.enumerated()), id: \.element.id) { i, s in
        let on = s.id == model.edit.activeSpan
        Button {
          model.edit.activeSpan = s.id
          editSeek(model, s.start)
        } label: {
          HStack(spacing: 6) {
            Text(verbatim: "\(i + 1)")
              .font(.cpMono(11, relativeTo: .caption2, weight: .monoSemibold))
              .foregroundStyle(on ? Palette.accentInk : Palette.ink3)
            Text(verbatim: "\(Fmt.clock(s.start))–\(Fmt.clock(s.end))")
              .font(.cpMono(12, relativeTo: .caption))
              .foregroundStyle(on ? Palette.ink : Palette.ink2)
          }
          .lineLimit(1)
          .fixedSize()
          .padding(.horizontal, 10)
          .padding(.vertical, 7)
          .background(on ? Palette.accentSoft : Palette.well, in: .capsule)
          // 画出来 30 点高，点按区上下各多 7 点（44 点）
          .padding(.vertical, 7)
          .contentShape(.rect)
        }
        // 小胶囊：按下缩到 .97（.98 是给整张卡片那样的大块用的，MOTION 1.2）
        .buttonStyle(.press)
        .accessibilityAddTraits(on ? .isSelected : [])
      }
    }
  }

  private func removeButton(_ id: Int) -> some View {
    Button("去掉这一段", systemImage: "minus.circle") { model.removeSpan(ref, id: id) }
      .buttonStyle(.link)
      // 只剩图标时点按区也有 44 点；画出来的高度和胶囊那一行一样
      .frame(minWidth: 44, minHeight: 44)
      .contentShape(.rect)
  }
}

// MARK: - 时间轴

/// 时间轴：上面一排刻度，中间胶片条，下面波形。标出来要留的几段描强调色的边、两头各一个把手，没标的地方盖一层淡的白；
/// 删掉的句子在段里是一条缝。一根播放头。
/// 手指或者笔：点一下跳到那里；横着拖 = 标出一段；拖一段的两头 = 改起止（无损时起点落在关键帧上）；两指捏 = 放大缩小；
/// 放大以后拖上面那排刻度 = 左右挪。都是 1:1 跟手，没有缓动，松手不带惯性。
/// 胶片条和波形按现在看的这一段向电脑要（按缩放分级、取过的有缓存，挪走了的那一批取消）；这台设备上的素材自己取。
/// 演示数据里胶片条是几张剧照，波形是固定的一组数
struct EditTimeline: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model
  /// 正在拖出来的那一段（还没松手）
  @State private var draft: ClosedRange<Double>?
  /// 这一次拖动在干什么
  @State private var dragging: Dragging?
  /// 拖两头之前方案的样子（松手时记一步撤销）
  @State private var before: EditSnapshot?
  /// 捏之前一屏是多少秒
  @State private var pinchSpan: Double?
  /// 挪之前这一屏从哪开始
  @State private var panFrom: Double?
  @State private var width: CGFloat = 320
  @State private var frames: [String: UIImage] = [:]
  @State private var firstBatch = true
  @State private var wave: [Float] = []
  /// Apple Pencil Pro（或者指针）悬停在时间轴上：在哪、那一帧
  @State private var hoverX: CGFloat?
  @State private var hoverImage: UIImage?
  /// 抓住把手的那一下，端点离手指差多少（点）：拖的时候一直带着
  @State private var grabOffset: CGFloat = 0
  /// 手指正拖着时间轴、正捏着、正拖着刻度。和上面那几个自己记的状态不一样：手势被系统中途收走时（来了电话、
  /// 系统手势、被别的手势抢走）它们会自己回到 false，而 `onEnded` 那时候不来。拖到一半的状态靠它们收掉
  @GestureState private var tracking = false
  @GestureState private var pinching = false
  @GestureState private var panning = false
  /// 第几次拖（收尾时认还是不是那一次）
  @State private var dragSerial = 0
  @Environment(\.accessibilityReduceMotion) private var reduce

  private enum Dragging: Equatable {
    case start(Int)
    case end(Int)
    case new
  }

  /// 要取的这一批小图说的是哪一段
  private struct Window: Hashable {
    var key: String
    var from: Double
    var to: Double
    var count: Int
  }

  private var total: Double { max(ref.asset.duration ?? 1, 1) }
  private var from: Double { model.edit.viewTo > 0 ? model.edit.viewFrom : 0 }
  private var to: Double { model.edit.viewTo > 0 ? model.edit.viewTo : total }
  private var span: Double { max(to - from, 0.001) }
  private var cues: [Cue] { model.cues(for: ref) }
  /// 一屏放几张小图
  private var count: Int { min(40, max(4, Int(width / 62))) }
  private var window: Window { Window(key: model.key(ref), from: from, to: to, count: count) }
  private var plan: FramePlan { framePlan(from: from, to: to, count: UInt32(count), duration: total) }

  var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      ruler
      ZStack(alignment: .topLeading) {
        VStack(spacing: 3) {
          filmstrip.frame(height: 40)
          waveform.frame(height: 24)
        }
        // 没标的地方：盖一层淡的白，留下来的几段保持原样。还没标过段时整条都在，不盖
        Canvas { ctx, size in
          let w = size.width
          if !model.edit.spans.isEmpty || draft != nil {
            var dim = Path(CGRect(origin: .zero, size: size))
            for s in model.edit.spans {
              dim.addRect(CGRect(x: x(s.start, w), y: 0, width: x(s.end, w) - x(s.start, w), height: size.height))
            }
            ctx.fill(dim, with: .color(Palette.main.opacity(0.72)), style: FillStyle(eoFill: true))
          }
          // 删掉的句子：一条缝
          for c in cues where model.edit.removedCues.contains(c.id) && c.end > from && c.start < to {
            ctx.fill(
              Path(CGRect(x: x(c.start, w), y: 0, width: max(2, x(c.end, w) - x(c.start, w)), height: size.height)),
              with: .color(Palette.main.opacity(0.85)))
          }
        }
        .allowsHitTesting(false)
        ForEach(model.edit.spans.filter { $0.end > from && $0.start < to }) { s in
          SpanFrame(active: s.id == model.edit.activeSpan)
            .frame(width: max(14, x(s.end, width) - x(s.start, width)))
            .offset(x: x(s.start, width))
        }
        if let draft {
          SpanFrame(active: true)
            .frame(width: max(14, x(draft.upperBound, width) - x(draft.lowerBound, width)))
            .offset(x: x(draft.lowerBound, width))
        }
        if model.edit.demoPencilPro {
          // 设计稿：摆出悬停预览的样子
          HoverPreview(thumb: ref.asset.thumb, image: nil, time: total * 0.62)
            .offset(x: x(total * 0.62, width) - 52, y: -74)
        } else if let hoverX {
          HoverPreview(thumb: ref.asset.thumb, image: hoverImage, time: time(hoverX, width))
            .offset(x: min(max(hoverX - 55, 0), max(0, width - 110)), y: -74)
        }
        if model.edit.playhead >= from && model.edit.playhead <= to {
          Playhead()
            .offset(x: x(model.edit.playhead, width) - 5, y: -4)
            // 播着的时候在两次报位置之间（半秒）匀速带过去：匀速的东西用 linear（MOTION 1.1）。只有这根线跟着走；
            // 拖、点一下跳转是不带动画改的（editSeek），直接到位。减少动态效果时一步一步跳
            .animation(model.stage.playing && !reduce ? .linear(duration: 0.5) : nil, value: model.edit.playhead)
        }
      }
      // 宽度钉在外面给的那么宽，不跟着里面的东西变：放大以后一段可能比这一屏还宽，没有这一行的话它把这一层撑宽，
      // 量到的宽度变大、段跟着按新的宽度再算宽、再撑……几轮以后宽度大到转不成整数，App 就崩了（实测放大 5 次必崩）。
      // 要写 minWidth: 0：只写 maxWidth 的话，里面比外面给的宽时这一层还是照里面的宽
      .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
      .frame(height: 67)
      .clipShape(.rect)
      .contentShape(.rect)
      .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
      .gesture(trackDrag)
      // 拖动结束了。正常松手的在 onEnded 里已经收好；被中途收走的 onEnded 不来，在这里收（晚一拍，等 onEnded 先跑完）
      .onChange(of: tracking) { _, on in
        guard !on else { return }
        let serial = dragSerial
        Task { abandonDrag(serial) }
      }
      .onChange(of: pinching) { _, on in if !on { pinchSpan = nil } }
      .simultaneousGesture(
        SpatialTapGesture().onEnded { g in
          let t = time(g.location.x, width)
          model.edit.activeSpan = model.edit.spans.first { t >= $0.start && t <= $0.end }?.id
          editSeek(model, t)
        }
      )
      .simultaneousGesture(pinch)
      // Apple Pencil Pro 悬停（iPad 上接了触控板的指针也算）：预览那一帧。额外的，不依赖它
      .onContinuousHover(coordinateSpace: .local) { phase in
        switch phase {
        case let .active(p): hoverX = min(max(0, p.x), width)
        case .ended:
          hoverX = nil
          hoverImage = nil
        }
      }
      .task(id: hoverX.map { Int(time($0, width)) }) { await loadHover() }
      .accessibilityElement()
      .accessibilityLabel(Text("时间轴，标了 \(model.edit.spans.count) 段"))
      .accessibilityValue(Text(verbatim: Fmt.clock(model.edit.playhead)))
      // 读屏：上下轻扫前后挪 5 秒
      .accessibilityAdjustableAction { direction in
        let step = direction == .increment ? 5.0 : -5.0
        editSeek(model, min(max(0, model.edit.playhead + step), total))
      }
    }
    // 放大以后播放头走出了这一屏：这一屏跟过去
    .onChange(of: model.edit.playhead) { _, t in
      guard model.edit.viewTo > 0, dragging == nil, panFrom == nil, t < from || t > to else { return }
      model.setTimelineSpan(total: total, span: span, around: t)
    }
    .task(id: window) { await loadFrames() }
    .task(id: Window(key: window.key, from: from, to: to, count: Int(width / 3))) {
      guard !model.isDemo else { return }
      // 拖着挪的途中不一格一格要：停一下再要
      try? await Task.sleep(for: .milliseconds(120))
      guard !Task.isCancelled else { return }
      let w = await TimelineData.wave(model, ref, count: max(8, Int(width / 3)), from: from, to: to)
      if !Task.isCancelled { wave = w }
    }
  }

  private func x(_ t: Double, _ w: CGFloat) -> CGFloat { CGFloat((t - from) / span) * w }
  private func time(_ x: CGFloat, _ w: CGFloat) -> Double { from + min(max(0, Double(x / max(w, 1))), 1) * span }

  // MARK: 手势

  /// 横着拖：落在某一段的把手上是改它的起止，别的地方是拖出新的一段
  private var trackDrag: some Gesture {
    DragGesture(minimumDistance: 6)
      .updating($tracking) { _, on, _ in on = true }
      .onChanged { g in
        if dragging == nil {
          dragSerial += 1
          dragging = grab(g.startLocation.x)
          before = model.edit.snapshot
          // 把手两边各 22 点都算抓到，按下的地方多半不正在端点上；系统认出「这是在拖」之前手指又已经挪了几点。
          // 记下这一刻端点离手指差多少，拖的时候一直带着：端点跟着手指挪多少走多少，不会在这一下先跳到手指底下
          // （跟手的东西 1:1，抓哪儿就是哪儿，gesture-ui / Apple「Designing Fluid Interfaces」；桌面端的时间轴同一处改过，MOTION j）
          switch dragging {
          case let .start(id): grabOffset = (model.edit.spans.first { $0.id == id }.map { x($0.start, width) } ?? g.location.x) - g.location.x
          case let .end(id): grabOffset = (model.edit.spans.first { $0.id == id }.map { x($0.end, width) } ?? g.location.x) - g.location.x
          default: grabOffset = 0
          }
        }
        switch dragging {
        case let .start(id):
          model.edit.activeSpan = id
          model.resizeSpan(ref, id: id, start: time(g.location.x + grabOffset, width))
        case let .end(id):
          model.edit.activeSpan = id
          model.resizeSpan(ref, id: id, end: time(g.location.x + grabOffset, width))
        case .new:
          let a = time(min(g.startLocation.x, g.location.x), width)
          let b = time(max(g.startLocation.x, g.location.x), width)
          draft = model.snapStart(a)...max(a + 0.2, b)
        case nil:
          break
        }
      }
      .onEnded { _ in
        switch dragging {
        case let .start(id), let .end(id):
          // 松手：记一步撤销、存回去
          model.resizeSpan(ref, id: id, from: before)
        case .new:
          if let d = draft { model.addSpan(ref, from: d.lowerBound, to: d.upperBound) }
        case nil:
          break
        }
        draft = nil
        dragging = nil
        before = nil
      }
  }

  /// 拖动没有正常收尾（手势被中途收走，`onEnded` 没来）：拖到一半的不作数。改到一半的那一段回到拖之前的起止，
  /// 拖出来还没松手的新段不要了。不收的话「正在拖」会一直留着：下一次拖接着改的是上一次那一段，
  /// 放大以后这一屏也不再跟着播放头走
  private func abandonDrag(_ serial: Int) {
    // 正常松手的已经收好了（dragging 是空的）；这期间又开始了新的一次拖动的，不动它
    guard serial == dragSerial, dragging != nil else { return }
    if dragging != .new, let before { model.edit.spans = before.spans }
    draft = nil
    dragging = nil
    before = nil
  }

  /// 起手的地方离哪个把手近（16 点以内，选中的那一段优先）
  private func grab(_ sx: CGFloat) -> Dragging {
    let active = model.edit.activeSpan
    let spans = model.edit.spans.filter { $0.id == active } + model.edit.spans.filter { $0.id != active }
    for s in spans {
      let (a, b) = (x(s.start, width), x(s.end, width))
      // 段很窄时两头的把手挨着：起手在左半算起点，右半算终点
      // 把手两边各 22 点都算抓到它（一共 44 点）
      if abs(sx - a) <= 22 && (abs(sx - a) <= abs(sx - b)) { return .start(s.id) }
      if abs(sx - b) <= 22 { return .end(s.id) }
    }
    return .new
  }

  /// 两指捏：放大、缩小（以播放头为中心）
  private var pinch: some Gesture {
    MagnifyGesture()
      .updating($pinching) { _, on, _ in on = true }
      .onChanged { g in
        let base = pinchSpan ?? span
        pinchSpan = base
        model.setTimelineSpan(total: total, span: base / max(0.05, g.magnification), around: model.edit.playhead)
      }
      .onEnded { _ in pinchSpan = nil }
  }

  // MARK: 刻度

  /// 刻度：这一屏的开头、几个整点、结尾。放大以后拖它左右挪；关键帧够疏的时候在底下画小刻度
  private var ruler: some View {
    HStack(spacing: 0) {
      ForEach(0..<5, id: \.self) { i in
        Text(verbatim: Fmt.clock(from + span * Double(i) / 4))
          .frame(maxWidth: .infinity, alignment: i == 0 ? .leading : i == 4 ? .trailing : .center)
      }
    }
    .font(.cpMono(10, relativeTo: .caption2))
    .foregroundStyle(Palette.ink3)
    .dynamicTypeSize(...DynamicTypeSize.xLarge)
    .padding(.bottom, 3)
    .overlay(alignment: .bottom) {
      Canvas { ctx, size in
        // 关键帧：这一屏里不超过每 5 点一个时才画（再密就是一条线，没有用）
        let keys = model.edit.keys.filter { $0 >= from && $0 <= to }
        guard !keys.isEmpty, CGFloat(keys.count) <= size.width / 5 else { return }
        for k in keys {
          ctx.fill(Path(CGRect(x: x(k, size.width) - 0.5, y: 0, width: 1, height: size.height)), with: .color(Palette.ink4))
        }
      }
      .frame(height: 3)
      .allowsHitTesting(false)
      .accessibilityHidden(true)
    }
    .contentShape(.rect)
    // 拖刻度被中途收走时 onEnded 不来：起点照样要清，不然下一次挪是照旧的起点算的
    .onChange(of: panning) { _, on in if !on { panFrom = nil } }
    .gesture(
      DragGesture(minimumDistance: 4)
        .updating($panning) { _, on, _ in on = true }
        .onChanged { g in
          guard model.edit.viewTo > 0 else { return }
          let base = panFrom ?? from
          panFrom = base
          let next = min(max(0, base - Double(g.translation.width / max(width, 1)) * span), total - span)
          model.edit.viewTo = next + span
          model.edit.viewFrom = next
        }
        .onEnded { _ in panFrom = nil }
    )
  }

  // MARK: 胶片条和波形

  /// 胶片条：一排小图，每一格是这一级里固定的一张（取到之前垫着封面）
  private var filmstrip: some View {
    let p = plan
    return HStack(spacing: 1) {
      ForEach(Array(p.slots.enumerated()), id: \.offset) { _, slot in
        Thumb(name: ref.asset.thumb, radius: 0, audio: ref.asset.kind == .audio)
          .overlay {
            if let image = frames["\(p.tierMs)/\(slot.index)"] {
              Color.clear.overlay { Image(uiImage: image).resizable().scaledToFill() }.clipped()
            }
          }
      }
    }
    .clipShape(.rect(cornerRadius: Radius.sm, style: .continuous))
    .accessibilityHidden(true)
  }

  /// 取这一屏的小图。换了一屏（放大、挪动）这个任务被取消，还没取到的那几张跟着取消
  private func loadFrames() async {
    guard !model.isDemo, ref.asset.kind == .video else { return }
    // 拖着挪、捏着的途中不一格一格要：停一下再要
    try? await Task.sleep(for: .milliseconds(120))
    guard !Task.isCancelled else { return }
    let p = plan
    let cancel = CancelToken()
    var seen = Set<UInt64>()
    let slots = p.slots.filter { seen.insert($0.index).inserted && frames["\(p.tierMs)/\($0.index)"] == nil }
    // 这一屏的几张一起要（电脑那头同时最多取 4 张），要到一张换上一张
    let loads = slots.map { slot in
      Task { (slot.index, await TimelineData.frame(model, ref, tierMs: p.tierMs, slot: slot, cancel: cancel)) }
    }
    await withTaskCancellationHandler {
      for load in loads {
        let (index, image) = await load.value
        guard let image, !Task.isCancelled else { continue }
        // 第一批从封面淡入 300ms（只动透明度）；之后放大、挪动换上来的直接换（MOTION j）
        withAnimation(firstBatch ? Motion.reveal : nil) { frames["\(p.tierMs)/\(index)"] = image }
      }
    } onCancel: {
      cancel.cancel()
      for load in loads { load.cancel() }
    }
    if !Task.isCancelled { firstBatch = false }
    // 别的级的小图留着占内存：只留现在这一级的
    if frames.count > 160 { frames = frames.filter { $0.key.hasPrefix("\(p.tierMs)/") } }
  }

  @ViewBuilder
  private var waveform: some View {
    if model.isDemo {
      TimelineWave(peaks: [])
    } else {
      TimelineWave(peaks: wave)
    }
  }

  private func loadHover() async {
    guard let hoverX, !model.isDemo, ref.asset.kind == .video else { return }
    let t = time(hoverX, width)
    // 一秒一级里的那一张（悬停着挪的时候同一秒不重复取）
    let slot = FrameSlot(index: UInt64(max(0, t)), time: min(t.rounded(.down) + 0.5, max(0, total - 0.5)))
    let image = await TimelineData.frame(model, ref, tierMs: 1000, slot: slot, cancel: CancelToken())
    if !Task.isCancelled, self.hoverX != nil { hoverImage = image }
  }
}

/// 标出来的一段：强调色的边，两头各一个把手（选中的那一段把手是实心的）
private struct SpanFrame: View {
  var active: Bool

  var body: some View {
    RoundedRectangle(cornerRadius: Radius.sm, style: .continuous)
      .strokeBorder(Palette.accent, lineWidth: active ? 2.5 : 1.5)
      .background(Palette.accent.opacity(active ? 0.1 : 0.04), in: .rect(cornerRadius: Radius.sm, style: .continuous))
      .overlay(alignment: .leading) { handle }
      .overlay(alignment: .trailing) { handle }
      .frame(height: 67)
      .allowsHitTesting(false)
  }

  private var handle: some View {
    Capsule()
      .fill(active ? Palette.accent : Palette.card)
      .overlay { Capsule().strokeBorder(Palette.accent, lineWidth: 1.5) }
      .frame(width: 7, height: 26)
      .offset(x: 0)
  }
}

private struct Playhead: View {
  var body: some View {
    VStack(spacing: 0) {
      Circle().fill(Palette.ink).frame(width: 10, height: 10)
      Rectangle().fill(Palette.ink).frame(width: 2, height: 67)
    }
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }
}

/// 波形：一排竖条。`peaks` 是这一屏的峰值（0…1）；空的时候演示数据画一组固定的起伏，真数据什么都不画（还没取到、没有声音）
private struct TimelineWave: View {
  var peaks: [Float]
  @Environment(AppModel.self) private var model

  var body: some View {
    Canvas { ctx, size in
      let n = max(1, Int(size.width / 3))
      guard model.isDemo || !peaks.isEmpty else { return }
      for i in 0..<n {
        let a: Double
        if peaks.isEmpty {
          // 看着像人声的起伏：几个不同周期叠在一起
          a = abs(sin(Double(i) * 0.37)) * 0.5 + abs(sin(Double(i) * 0.11 + 1.3)) * 0.35 + abs(sin(Double(i) * 1.9)) * 0.15
        } else {
          a = Double(peaks[min(peaks.count - 1, i * peaks.count / n)])
        }
        let h = max(2, CGFloat(a) * size.height)
        ctx.fill(
          Path(roundedRect: CGRect(x: CGFloat(i) * 3, y: (size.height - h) / 2, width: 2, height: h), cornerRadius: 1),
          with: .color(Palette.ink3.opacity(0.7)))
      }
    }
    .accessibilityHidden(true)
  }
}

/// 悬停时的那一帧：小图 + 第几秒，下面一根细线指着时间轴上的位置。`image` 是取到的那一帧，没取到先垫封面
private struct HoverPreview: View {
  var thumb: String?
  var image: UIImage?
  var time: Double

  var body: some View {
    VStack(spacing: 0) {
      Thumb(name: thumb, duration: Fmt.clock(time), radius: Radius.sm)
        .overlay {
          if let image {
            Color.clear.overlay { Image(uiImage: image).resizable().scaledToFill() }
              .clipShape(.rect(cornerRadius: Radius.sm, style: .continuous))
              .overlay(alignment: .bottomTrailing) { DurationBadge(text: Fmt.clock(time)).padding(5) }
          }
        }
        .frame(width: 104, height: 58)
        .padding(3)
        .glassEffect(.regular, in: .rect(cornerRadius: Radius.md))
      Rectangle().fill(Palette.ink3).frame(width: 1, height: 78)
    }
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }
}

// MARK: - 逐句字幕这一块

private struct EditScript: View {
  var ref: AssetRef
  var showsTimeline: Bool
  @Environment(AppModel.self) private var model
  @Environment(\.accessibilityReduceMotion) private var reduce
  @Environment(\.dynamicTypeSize) private var typeSize
  @State private var ink = InkSession()

  private var cues: [Cue] { model.cues(for: ref) }
  private var picked: Set<Int> { model.edit.pickedCues }
  /// 这台设备上的素材、又不是直通导出写得了的格式：剪不了
  private var localOnlyNote: Bool { ref.source == .phone && !AppModel.exportsLocally(ref.asset) && !model.isDemo }

  /// 留下来的一共多长。演示数据照设计稿：标出来的几段，减去段里删掉的句子
  private var keptSeconds: Double {
    guard model.isDemo else { return model.keptSeconds(ref) }
    let spans = model.edit.spans
    let whole = spans.reduce(0) { $0 + ($1.end - $1.start) }
    let cut = cues.filter { model.edit.removedCues.contains($0.id) }.reduce(0.0) { sum, c in
      sum + spans.reduce(0.0) { $0 + max(0, min($1.end, c.end) - max($1.start, c.start)) }
    }
    return max(0, whole - cut)
  }

  /// 导出按钮上的字：电脑 / 服务器上的素材发回去导出，这台设备上的在本机导出
  private var exportTitle: String {
    guard ref.source == .computer else { return String(localized: "导出") }
    let name = model.computers.first { $0.id == model.deviceID(of: ref) }?.name ?? model.computerName ?? String(localized: "电脑")
    return named(name) { String(localized: "在\($0)上导出") }
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        if showsTimeline {
          EditTimeline(ref: ref)
            .padding(.top, 14)
        }
        if let problem = model.edit.problem {
          StatusRow(tone: .err, icon: "exclamationmark.circle.fill", title: problem, hint: nil) {
            Button("重试") {
              Task {
                if model.edit.loaded { await model.saveEdit(ref) } else { await model.openEdit(ref) }
              }
            }
              .buttonStyle(.secondary)
          }
        }
        VStack(alignment: .leading, spacing: 8) {
          SectionLabel(title: "逐句字幕", detail: cues.isEmpty ? nil : String(localized: "点一句跳到那里，选几句可以一起删"))
          if cues.isEmpty {
            Text(verbatim: ref.source == .computer ? String(localized: "这条素材还没有字幕。在电脑上生成以后，这里可以按句子剪") : String(localized: "这条素材没有字幕。时间轴上照样可以标出要留的几段"))
              .font(.cpMeta)
              .foregroundStyle(Palette.ink3)
              .padding(.horizontal, 4)
          } else {
            CueList(
              cues: cues, position: model.edit.playhead, picked: picked, removed: model.edit.removedCues, selectable: true
            ) { cue in
              // 刚画完一笔，松手那一下不当成点了这一句
              guard !ink.justEnded else { return }
              if model.edit.pickedCues.contains(cue.id) {
                model.edit.pickedCues.remove(cue.id)
              } else {
                model.edit.pickedCues.insert(cue.id)
              }
              editSeek(model, cue.start)
            }
            // 笔画：横着划一道删掉这一句，圈住几句一起选中。手指和 Apple Pencil 一样（Edit/InkLayer.swift）
            .gesture(InkGesture(session: ink) { stroke(of: $0) })
            .overlayPreferenceValue(CueRowKey.self) { rows in
              GeometryReader { geo in
                if model.edit.demoInk {
                  // 设计稿：摆出笔画的样子
                  let struck = model.edit.removedCues.sorted().first.flatMap { rows[$0] }.map { geo[$0] }
                  let circled = model.edit.pickedCues.compactMap { rows[$0] }.map { geo[$0] }
                  InkDemo(strike: struck, lasso: circled.dropFirst().reduce(circled.first) { $0?.union($1) })
                } else {
                  InkLayer(session: ink, rows: rows.map { InkRow(id: $0.key, rect: geo[$0.value]) }.sorted { $0.id < $1.id })
                }
              }
            }
          }
        }
      }
      .padding(.horizontal, Spacing.page)
      .padding(.top, showsTimeline ? 0 : 8)
      .padding(.bottom, 16)
    }
    .scrollEdgeEffectStyle(.soft, for: .all)
    // 浮在字幕上面的一条：选了几句时给「删掉」「只留」，右边是留下多长和导出。浮着的东西用系统玻璃，里面是普通按钮
    .safeAreaInset(edge: .bottom, spacing: 0) { actionBar }
    .overlay(alignment: .topTrailing) {
      // 设计稿：Apple Pencil Pro 捏一下，笔尖旁边出工具盘
      if model.edit.demoPencilPro {
        PencilPalette(ref: ref)
          .padding(.trailing, 28)
          .padding(.top, 150)
      }
    }
    // 取消了的导出：这一条收起来，回到平时的样子
    .onChange(of: model.edit.export?.phase) { _, phase in
      if phase == .cancelled { model.edit.export = nil }
    }
  }

  /// 画完一笔：认出来是什么就照做，笔画淡出去（换成列表自己的划线和勾选）
  private func stroke(of points: [CGPoint]) {
    switch Ink.recognize(points, rows: ink.rows, tool: model.edit.tool) {
    case let .strike(ids):
      model.cutCues(ref, Set(ids))
    case let .lasso(ids):
      model.edit.pickedCues.formUnion(ids)
    case .none:
      break
    }
    // 淡出 150ms（只动透明度，减少动态效果时也一样）
    withAnimation(Motion.exit) { ink.fading = true } completion: {
      ink.points = []
      ink.fading = false
    }
  }

  // MARK: 底下那一条

  /// 这一条现在是哪种样子（换的时候做一次状态互换）
  private var barKind: Int {
    if let e = model.edit.export {
      switch e.phase {
      case .running: return 3
      case .done: return 4
      case .failed: return 5
      case .cancelled: return 0
      }
    }
    return picked.isEmpty ? 0 : 1
  }

  private var actionBar: some View {
    // 说明折成两行时这一条会高一些：底是圆角的块，半径大到平常那么高时就是原来胶囊的样子，高了也不会把字挤进圆弧里
    let shape = RoundedRectangle(cornerRadius: 26, style: .circular)
    return ZStack {
      HStack(spacing: 8) {
        switch barKind {
        case 3: exporting
        case 4: exported
        case 5: exportFailed
        case 1: pickedTools
        default: summary
        }
      }
      .id(barKind)
      .transition(.statusSwap(reduce: reduce))
    }
    // 减少动态效果：只有里面的内容淡入淡出，这一条的高度直接到位（MOTION 1.5）
    .animation(Motion.swap, value: barKind, when: reduce)
    .padding(.leading, 14)
    .padding(.trailing, 8)
    .padding(.vertical, 8)
    .glassEffect(.regular, in: shape)
    // 几种样子互换（MOTION 4.1）：里面的内容交叉着换，这一条的高度用同一个弹簧跟过去（一个东西一个节奏，课程 05/04）。
    // 原来动画只管到里面那一层：内容在换，外面的玻璃底一下子跳到新的高度
    .animation(Motion.swap, value: barKind, when: !reduce)
    .padding(.horizontal, Spacing.page)
    .padding(.bottom, 8)
    // 浮在内容上面的一条，和系统的工具栏、下载条一样不跟着辅助功能的大字号一直放大：放到最大时它盖住字幕列表的大半。
    // 到这一档为止；字放不下时折行、上下排（见 summary），读屏照样读全
    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
  }

  /// 平时：留下多长、怎么导出、导出。
  /// 平常左边两行字、右边「导出选项」和导出；辅助功能的大字号下字在上面占满一行，两颗按钮在下面靠右（并排的话字只剩一小条）
  @ViewBuilder
  private var summary: some View {
    if typeSize.isAccessibilitySize {
      VStack(alignment: .leading, spacing: 8) {
        summaryText
        if !localOnlyNote {
          HStack(spacing: 8) {
            Spacer(minLength: 0)
            exportControls
          }
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    } else {
      summaryText
      Spacer(minLength: 4)
      if !localOnlyNote { exportControls }
    }
  }

  /// 「留 3 段 · 共 4:12」和下面一句说明。一行放不下就折成两行：说明是「这样导出会怎样」，不截
  /// （原来只有一行，英文在 iPhone Duo 展开时截成「No re-encoding. The original file stays untouch…」，另外几种语言为此换了短说法）
  private var summaryText: some View {
    let spans = model.edit.spans.count
    return VStack(alignment: .leading, spacing: 1) {
      Text(verbatim: spans > 0 ? String(localized: "留 \(spans) 段 · 共 \(Fmt.clock(keptSeconds))") : String(localized: "还没标要留的片段"))
        .font(.cpMetaMedium)
        .monospacedDigit()
        .foregroundStyle(Palette.ink)
      Text(verbatim: summaryNote)
        .font(.cpSmall)
        .foregroundStyle(Palette.ink2)
    }
    .lineLimit(2)
    .fixedSize(horizontal: false, vertical: true)
  }

  /// 「导出选项」和导出按钮
  @ViewBuilder
  private var exportControls: some View {
    let spans = model.edit.spans.count
      exportOptions
      Button {
        model.startExport(ref)
      } label: {
        // 电脑的名字长、放不下时换成短的说法，不截成「在 Sol 的 MacBook…」
        ViewThatFits(in: .horizontal) {
          Text(verbatim: exportTitle)
          Text(verbatim: ref.source == .computer ? String(localized: "在电脑上导出") : String(localized: "导出"))
          Text("导出")
        }
          .font(.cpMetaMedium)
          .foregroundStyle(.white)
          .lineLimit(1)
          .padding(.horizontal, 14)
          .padding(.vertical, 9)
          .background(spans > 0 ? Palette.ink : Color(hex: 0xD4D4D4), in: .capsule)
          .contentShape(.capsule)
      }
      .buttonStyle(.press)
      .disabled(spans == 0 || (!model.online(ref) && !model.isDemo))
  }

  private var summaryNote: String {
    #if DEBUG
      // 调试：启动参数 `-captaeEditNote <seam|exact|offline|local>` 直接摆出某一种说明（演示数据是这台设备上的素材，
      // 这几种要电脑上的素材、电脑不在线才有，平时上不了屏；看各语言放不放得下时用）
      switch UserDefaults.standard.string(forKey: "captaeEditNote") {
      case "seam": return String(localized: "不重新编码，接缝处会顿一下")
      case "exact": return String(localized: "精确到帧，要重新编码")
      case "offline": return String(localized: "电脑不在线，连上以后才能导出")
      case "local": return String(localized: "这种格式在这台设备上导不出，可以发到电脑上剪")
      default: break
      }
    #endif
    if localOnlyNote { return String(localized: "这种格式在这台设备上导不出，可以发到电脑上剪") }
    if model.edit.spans.isEmpty { return String(localized: "在时间轴上拖出一段，或者删掉几句") }
    if !model.online(ref) && !model.isDemo { return String(localized: "电脑不在线，连上以后才能导出") }
    if !model.edit.lossless && ref.source == .computer { return String(localized: "精确到帧，要重新编码") }
    // 无损把几段拼成一条：每个接缝会顿一下（照搬原来的包，docs/DESIGN.md 6.2）
    if model.edit.join && model.edit.spans.count > 1 && ref.source == .computer { return String(localized: "不重新编码，接缝处会顿一下") }
    return String(localized: "不重新编码，原文件不动")
  }

  /// 怎么导出：无损 / 精确（这台设备上的素材只有无损，不出这一组）、拼成一条 / 各自导出
  private var exportOptions: some View {
    Menu {
      if ref.source == .computer {
        Picker("怎么切", selection: Binding(get: { model.edit.lossless }, set: { model.edit.lossless = $0 })) {
          Text("无损（从关键帧开始，不重新编码）").tag(true)
          Text("精确（从标的那一帧开始，重新编码）").tag(false)
        }
      }
      Picker("导出成", selection: Binding(get: { model.edit.join }, set: { model.edit.join = $0 })) {
        Text("拼成一条").tag(true)
        Text("每段各自一个文件").tag(false)
      }
    } label: {
      Image(systemName: "slider.horizontal.3")
        .font(.system(size: 15, weight: .medium))
        .foregroundStyle(Palette.ink)
        .frame(width: 36, height: 36)
        .padding(4)
        .contentShape(.circle)
        .padding(-4)
    }
    .accessibilityLabel(Text("导出选项"))
  }

  /// 选了几句：删掉、只留、恢复（选中的里面有删掉的才有）
  @ViewBuilder
  private var pickedTools: some View {
    let removed = picked.intersection(model.edit.removedCues)
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 8) { pickedButtons(removed: removed, short: false) }
      HStack(spacing: 8) { pickedButtons(removed: removed, short: true) }
    }
    Spacer(minLength: 4)
    Button("取消选择", systemImage: "xmark") { model.edit.pickedCues = [] }
      .labelStyle(.iconOnly)
      .buttonStyle(.secondary)
  }

  @ViewBuilder
  private func pickedButtons(removed: Set<Int>, short: Bool) -> some View {
    if removed.count < picked.count {
      Button(short ? String(localized: "删掉") : String(localized: "删掉这 \(picked.count - removed.count) 句")) { model.cutCues(ref, picked) }
        .buttonStyle(.secondary)
    }
    Button(short ? String(localized: "只留") : String(localized: "只留这几句")) { model.keepCues(ref, picked) }
      .buttonStyle(.secondary)
    if !removed.isEmpty {
      Button(short ? String(localized: "恢复") : String(localized: "恢复这 \(removed.count) 句")) { model.restoreCues(ref, removed) }
        .buttonStyle(.secondary)
    }
  }

  /// 导出中：做到第几段、进度、取消
  @ViewBuilder
  private var exporting: some View {
    let e = model.edit.export ?? ExportProgress()
    VStack(alignment: .leading, spacing: 5) {
      HStack(spacing: 6) {
        Text(verbatim: exportingTitle(e))
          .font(.cpMetaMedium)
          .foregroundStyle(Palette.ink)
          .lineLimit(2)
          .fixedSize(horizontal: false, vertical: true)
        Text(Fmt.percent(e.fraction))
          .font(.cpMeta)
          .monospacedDigit()
          .foregroundStyle(Palette.ink2)
      }
      ProgressBar(value: e.fraction, label: String(localized: "导出进度"), height: 3)
    }
    Spacer(minLength: 4)
    Button("取消") { model.cancelEditExport(ref) }
      .buttonStyle(.secondary)
  }

  private func exportingTitle(_ e: ExportProgress) -> String {
    if let k = e.step, let n = e.steps, n > 1 { return String(localized: "正在导出第 \(k) 段，共 \(n) 段") }
    return ref.source == .computer ? String(localized: "正在电脑上导出") : String(localized: "正在导出")
  }

  /// 导出好了：去看新的那一条
  @ViewBuilder
  private var exported: some View {
    Label {
      Text(verbatim: ref.source == .computer ? String(localized: "导出好了，在电脑的素材库里") : String(localized: "导出好了，在素材库里"))
        .font(.cpMetaMedium)
        .foregroundStyle(Palette.ink)
        .lineLimit(2)
        .fixedSize(horizontal: false, vertical: true)
    } icon: {
      Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
    }
    Spacer(minLength: 4)
    Button("查看") { model.showExported(ref) }
      .buttonStyle(.secondary)
    Button("好") { model.edit.export = nil }
      .buttonStyle(.secondary)
  }

  @ViewBuilder
  private var exportFailed: some View {
    Label {
      Text(verbatim: failure)
        .font(.cpMeta)
        .foregroundStyle(Palette.ink)
        .lineLimit(2)
        .fixedSize(horizontal: false, vertical: true)
    } icon: {
      Image(systemName: "exclamationmark.circle.fill").foregroundStyle(Palette.err)
    }
    Spacer(minLength: 4)
    Button("好") { model.edit.export = nil }
      .buttonStyle(.secondary)
  }

  private var failure: String {
    if case let .failed(why) = model.edit.export?.phase { return why }
    return ""
  }
}

// MARK: - 笔画的样子（设计稿用）

/// 摆出两种笔画：在一句上横着划一道（删掉这一句），圈住几句（一起选中）。
/// 只给设计稿截图用；正式版里是 Apple Pencil 或手指实际画的轨迹，松手以后笔画淡出、换成划线和勾选
private struct InkDemo: View {
  /// 划掉的那一句在哪
  var strike: CGRect?
  /// 圈住的几句合起来在哪
  var lasso: CGRect?

  var body: some View {
    Canvas { ctx, _ in
      let ink = StrokeStyle(lineWidth: 2.4, lineCap: .round, lineJoin: .round)
      if let r = strike {
        // 划一道：从左到右压在字上，带一点手抖，两头各冲出去一点
        var p = Path()
        p.move(to: CGPoint(x: r.minX + 84, y: r.midY + 2))
        p.addCurve(
          to: CGPoint(x: min(r.maxX - 18, r.minX + 330), y: r.midY - 3),
          control1: CGPoint(x: r.minX + 160, y: r.midY - 5), control2: CGPoint(x: r.minX + 250, y: r.midY + 6))
        ctx.stroke(p, with: .color(Palette.ink), style: ink)
      }
      if let r = lasso?.insetBy(dx: 5, dy: -3) {
        // 圈住几句：一笔画的圈，收笔时和起笔错开一点
        var p = Path()
        p.move(to: CGPoint(x: r.midX - 30, y: r.minY + 1))
        p.addCurve(
          to: CGPoint(x: r.maxX, y: r.midY),
          control1: CGPoint(x: r.maxX - r.width * 0.2, y: r.minY - 5), control2: CGPoint(x: r.maxX + 3, y: r.minY + r.height * 0.15))
        p.addCurve(
          to: CGPoint(x: r.midX, y: r.maxY + 2),
          control1: CGPoint(x: r.maxX - 2, y: r.maxY - r.height * 0.12), control2: CGPoint(x: r.maxX - r.width * 0.2, y: r.maxY + 5))
        p.addCurve(
          to: CGPoint(x: r.minX, y: r.midY + 3),
          control1: CGPoint(x: r.minX + r.width * 0.2, y: r.maxY), control2: CGPoint(x: r.minX - 2, y: r.maxY - r.height * 0.1))
        p.addCurve(
          to: CGPoint(x: r.midX - 8, y: r.minY + 7),
          control1: CGPoint(x: r.minX + 2, y: r.minY + r.height * 0.14), control2: CGPoint(x: r.minX + r.width * 0.22, y: r.minY - 2))
        ctx.stroke(p, with: .color(Palette.ink), style: ink)
      }
    }
    .allowsHitTesting(false)
    .accessibilityHidden(true)
  }
}

/// Apple Pencil Pro 捏一下出来的工具盘：标一段、划掉、圈选、撤销。系统玻璃，浮在笔尖旁边。
/// 「划掉」「圈选」是把笔画固定当成哪一种（再点一下回到看形状）；双击笔身也是换这个
private struct PencilPalette: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model

  var body: some View {
    HStack(spacing: 2) {
      tool("timeline.selection", "标一段", on: false) {
        let t = model.edit.playhead
        model.addSpan(ref, from: t, to: min(ref.asset.duration ?? t + 10, t + 10))
      }
      // 设计稿里「划掉」是亮着的
      tool("strikethrough", "划掉", on: model.edit.tool == .strike || model.edit.demoPencilPro) {
        model.edit.tool = model.edit.tool == .strike ? .auto : .strike
      }
      tool("lasso", "圈选", on: model.edit.tool == .lasso) {
        model.edit.tool = model.edit.tool == .lasso ? .auto : .lasso
      }
      Rectangle().fill(Palette.line2).frame(width: 0.5, height: 22).padding(.horizontal, 4)
      tool("arrow.uturn.backward", "撤销", on: false) { model.editUndo(ref) }
        .disabled(model.edit.undo.isEmpty && !model.edit.demoPencilPro)
    }
    .padding(6)
    .glassEffect(.regular, in: .capsule)
  }

  private func tool(_ icon: String, _ name: LocalizedStringKey, on: Bool, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      Image(systemName: icon)
        .font(.system(size: 16, weight: .medium))
        .foregroundStyle(on ? .white : Palette.ink)
        .frame(width: 38, height: 38)
        .background(on ? Palette.ink : .clear, in: .circle)
        .contentShape(.circle)
    }
    .buttonStyle(.circle)
    .accessibilityLabel(Text(name))
    .accessibilityAddTraits(on ? .isSelected : [])
  }
}
