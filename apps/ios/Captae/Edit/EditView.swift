// 简单剪辑（PLAN 3D）：标出要留的几段，或者在逐句字幕上选几句删掉；不动原文件，存成一份剪辑方案。
// 手机和 iPad 上只做方案：电脑 / 服务器上的素材发回去导出，这台设备上的素材在本机导出（AVFoundation 直通，不重新编码）。
// 手指就能做完全部操作；Apple Pencil 做的是同样的事，只是更方便（手势只看笔尖在哪，不要压感和悬停，
// 所以 iPhone Duo 支持的 USB-C 那支也能用）：
//   在时间轴上拖：标出一段。  在一句字幕上横着划一道：删掉这一句。  圈住几句：一起选中。
// iPad 配 Apple Pencil Pro 时多三样，都只是额外的：捏一下出工具盘、悬停在时间轴上预览那一帧、双击换工具。
//
// 排布：两块，画面一块、逐句字幕一块，用系统的 ArrangementView（split）。
//   宽大于高（iPhone Duo 展开横放、iPad 横放）：左画面，右字幕；时间轴在画面下面。分界对齐折痕。
//   高大于宽（合上、展开竖放）：上画面，下字幕；时间轴挪到字幕那一块的最上面。
//   半折平放在桌上：系统让两块各占折痕的一边，正好是上半屏画面、下半屏字幕、时间轴和控制。
//   iOS 26 / 27.0 上没有 ArrangementView，用同样规则的普通左右 / 上下分栏。
// 时间轴（胶片条 + 波形）是这个产品特有的，系统控件里没有，自己画；别的都是系统控件和现成的部件。
import AVFoundation
import SwiftUI

struct EditView: View {
  var ref: AssetRef

  @Environment(AppModel.self) private var model
  @State private var fold = FoldMetrics()

  private var asset: Asset { ref.asset }
  /// 宽大于高：时间轴跟着画面；不然跟着字幕
  private var wide: Bool { fold.size.width > fold.size.height }

  var body: some View {
    ZStack {
      Color.clear.readFold { fold = $0 }
      EditSplit {
        EditCanvas(ref: ref, showsTimeline: wide)
      } secondary: {
        EditScript(ref: ref, showsTimeline: !wide)
      }
    }
    .pageBackground()
    .navigationTitle("剪辑")
    .navigationSubtitle(asset.title)
    .navigationBarTitleDisplayMode(.inline)
    // 剪辑是一件专心做的事：底部的标签栏和下载条收起来，把地方让给时间轴和字幕（返回键还在原位）
    .toolbarVisibility(.hidden, for: .tabBar)
    .onAppear {
      // 画面用的是整个 App 那一个播放器：从预览点进来接着刚才的位置
      if !ref.same(model.stage.current) {
        var at = ref
        at.seek = model.edit.playhead
        model.stage.play(at, url: model.mediaURL(for: ref), paused: true)
      } else {
        model.stage.player.pause()
        model.edit.playhead = model.stage.position
      }
      if model.edit.spans.isEmpty, let d = asset.duration, !model.isDemo {
        model.edit.spans = [EditSpan(id: 1, start: 0, end: d)]
      }
    }
  }
}

// MARK: - 两块怎么分

/// 画面一块、字幕一块。iOS 27.1 以上是系统的 ArrangementView，分界按折痕现算（S4b 5.2 的写法）；以下是同样规则的普通分栏
private struct EditSplit<Primary: View, Secondary: View>: View {
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  var body: some View {
    if #available(iOS 27.1, *) {
      CreaseAligned { primary } secondary: { secondary }
    } else {
      GeometryReader { geo in
        let layout = geo.size.width > geo.size.height ? AnyLayout(HStackLayout(spacing: 0)) : AnyLayout(VStackLayout(spacing: 0))
        layout {
          primary.frame(maxWidth: .infinity, maxHeight: .infinity)
          secondary.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
      }
    }
  }
}

/// split 的分界对齐折痕。比例用折痕区域现算（没生效的也算），放平时分界就已经在折痕边上，折起来第一块不动。
/// 没有折痕（iPad、合上）时比例是空的，系统照默认平分
@available(iOS 27.1, *)
private struct CreaseAligned<Primary: View, Secondary: View>: View {
  @ViewBuilder var primary: Primary
  @ViewBuilder var secondary: Secondary

  var body: some View {
    GeometryReader { geo in
      // frame 是相对这个 GeometryReader 的坐标
      let crease = geo.reservedRegions(kind: .division, options: [.includeInactive]).first?.frame
      // 折痕要整个在容器里面才算数（分屏时窗口边上只有一小条折痕区域）
      let h: CGFloat? = crease.flatMap { c in
        c.height > c.width && c.minX > 0 && c.maxX < geo.size.width ? c.minX / geo.size.width : nil
      }
      let v: CGFloat? = crease.flatMap { c in
        c.width > c.height && c.minY > 0 && c.maxY < geo.size.height ? c.minY / geo.size.height : nil
      }
      ArrangementView {
        primary.splitArrangementLayoutRatio(idealHorizontal: h, idealVertical: v)
      } secondary: {
        secondary
      }
      .arrangementViewStyle(.split)
    }
  }
}

// MARK: - 画面这一块

private struct EditCanvas: View {
  var ref: AssetRef
  var showsTimeline: Bool
  @Environment(AppModel.self) private var model

  /// 画面的宽高比：片子自己的（读到了用读到的，没读到先用素材记着的宽高，都没有按 16:9）。
  /// 和桌面端放大后的预览同一个规矩：按片子的比例摆在页面的底色上，不垫黑底，宽银幕上下没有黑边、竖屏两边也没有；
  /// 比例夹在 0.4 到 3 之间，特别扁、特别瘦的片子不至于缩成一条线
  private var ratio: CGFloat {
    let a = ref.asset
    var r: CGFloat = 16 / 9
    if ref.same(model.stage.current), let s = model.stage.videoSize {
      r = s.width / s.height
    } else if let w = a.width, let h = a.height, w > 0, h > 0 {
      r = CGFloat(w) / CGFloat(h)
    }
    return min(max(r, 0.4), 3)
  }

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

  private var total: Double { ref.asset.duration ?? 0 }

  var body: some View {
    HStack(spacing: 10) {
      Button {
        let p = model.stage.player
        if p.rate == 0 { p.play() } else { p.pause() }
      } label: {
        Image(systemName: "play.fill")
          .font(.system(size: 14, weight: .semibold))
          .foregroundStyle(.white)
          .frame(width: 36, height: 36)
          .background(Palette.ink, in: .circle)
          .contentShape(.circle)
      }
      .buttonStyle(.circle)
      .accessibilityLabel("播放")
      Text(verbatim: "\(Fmt.clock(model.edit.playhead)) / \(Fmt.clock(total))")
        .font(.cpMono(13, relativeTo: .footnote))
        .foregroundStyle(Palette.ink2)
        .lineLimit(1)
        .minimumScaleFactor(0.8)
      Spacer(minLength: 4)
      // 标一段：先点「起点」，再点「终点」。和在时间轴上拖出一段是一回事
      Button("起点", systemImage: "arrow.right.to.line") { mark(start: true) }
        .buttonStyle(.secondary)
      Button("终点", systemImage: "arrow.left.to.line") { mark(start: false) }
        .buttonStyle(.secondary)
    }
    .labelStyle(.titleAndIcon)
  }

  private func mark(start: Bool) {
    let t = model.edit.playhead
    if start {
      let id = (model.edit.spans.map(\.id).max() ?? 0) + 1
      model.edit.spans.append(EditSpan(id: id, start: t, end: min(total, t + 10)))
      model.edit.activeSpan = id
    } else if let id = model.edit.activeSpan, let i = model.edit.spans.firstIndex(where: { $0.id == id }) {
      model.edit.spans[i].end = max(model.edit.spans[i].start + 1, t)
    }
  }
}

/// 标出来的几段：一段一颗胶囊（起止时间），点一颗选中它；选中的那一段可以去掉。放得下才出现（宽的时候在时间轴下面）
private struct SpanList: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model

  var body: some View {
    ViewThatFits(in: .vertical) {
      HStack(spacing: 6) {
        ForEach(Array(model.edit.spans.enumerated()), id: \.element.id) { i, s in
          let on = s.id == model.edit.activeSpan
          Button {
            model.edit.activeSpan = s.id
            model.edit.playhead = s.start
            model.stage.seek(s.start)
          } label: {
            HStack(spacing: 6) {
              Text(verbatim: "\(i + 1)")
                .font(.cpMono(11, relativeTo: .caption2, weight: .monoSemibold))
                .foregroundStyle(on ? Palette.accentInk : Palette.ink3)
              Text(verbatim: "\(Fmt.clock(s.start))–\(Fmt.clock(s.end))")
                .font(.cpMono(12, relativeTo: .caption))
                .foregroundStyle(on ? Palette.ink : Palette.ink2)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(on ? Palette.accentSoft : Palette.well, in: .capsule)
            .contentShape(.capsule)
          }
          .buttonStyle(.cardPress)
          .accessibilityAddTraits(on ? .isSelected : [])
        }
        Spacer(minLength: 0)
        if model.edit.activeSpan != nil {
          Button("去掉这一段", systemImage: "minus.circle") {
            model.edit.spans.removeAll { $0.id == model.edit.activeSpan }
            model.edit.activeSpan = nil
          }
          .buttonStyle(.link)
          .labelStyle(.titleOnly)
        }
      }
      .padding(.top, 4)
      // 放不下：不出现（时间轴上照样看得到、点得到每一段）
      Color.clear.frame(height: 0)
    }
  }
}

// MARK: - 时间轴

/// 时间轴：上面一排刻度，中间胶片条，下面波形。标出来要留的几段描强调色的边、两头各一个把手，没标的地方盖一层淡的白；
/// 删掉的句子在段里是一条斜纹的缝。一根播放头。手指或者笔在上面横着拖 = 标出一段。
/// 胶片条和波形从电脑 / 服务器取（按缩放分级、按需生成）；演示数据里胶片条是几张剧照，波形是固定的一组数
struct EditTimeline: View {
  var ref: AssetRef
  @Environment(AppModel.self) private var model
  /// 正在拖的那一段（还没松手）
  @State private var draft: ClosedRange<Double>?

  private var total: Double { max(ref.asset.duration ?? 1, 1) }
  private var cues: [Cue] { model.cues[ref.asset.id] ?? [] }

  var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      ruler
      GeometryReader { geo in
        let w = geo.size.width
        ZStack(alignment: .topLeading) {
          VStack(spacing: 3) {
            filmstrip.frame(height: 40)
            TimelineWave().frame(height: 24)
          }
          // 没标的地方：盖一层淡的白，留下来的几段保持原样
          Canvas { ctx, size in
            var dim = Path(CGRect(origin: .zero, size: size))
            for s in model.edit.spans {
              dim.addRect(CGRect(x: x(s.start, w), y: 0, width: x(s.end, w) - x(s.start, w), height: size.height))
            }
            ctx.fill(dim, with: .color(Palette.main.opacity(0.72)), style: FillStyle(eoFill: true))
            // 删掉的句子：段里的一条缝
            for c in cues where model.edit.removedCues.contains(c.id) {
              ctx.fill(
                Path(CGRect(x: x(c.start, w), y: 0, width: max(2, x(c.end, w) - x(c.start, w)), height: size.height)),
                with: .color(Palette.main.opacity(0.85)))
            }
          }
          .allowsHitTesting(false)
          ForEach(model.edit.spans) { s in
            SpanFrame(active: s.id == model.edit.activeSpan)
              .frame(width: max(14, x(s.end, w) - x(s.start, w)))
              .offset(x: x(s.start, w))
          }
          if let draft {
            SpanFrame(active: true)
              .frame(width: max(14, x(draft.upperBound, w) - x(draft.lowerBound, w)))
              .offset(x: x(draft.lowerBound, w))
          }
          // Apple Pencil Pro：悬停在时间轴上，预览那一帧（额外的，不依赖它）
          if model.edit.demoPencilPro {
            HoverPreview(thumb: ref.asset.thumb, time: total * 0.62)
              .offset(x: x(total * 0.62, w) - 52, y: -74)
          }
          Playhead()
            .offset(x: x(model.edit.playhead, w) - 5, y: -4)
        }
        .contentShape(.rect)
        // 横着拖出一段（手指和 Apple Pencil 都行，只看位置）
        .gesture(
          DragGesture(minimumDistance: 6)
            .onChanged { g in
              let a = time(min(g.startLocation.x, g.location.x), w)
              let b = time(max(g.startLocation.x, g.location.x), w)
              draft = a...max(a + 1, b)
            }
            .onEnded { _ in
              if let d = draft {
                let id = (model.edit.spans.map(\.id).max() ?? 0) + 1
                model.edit.spans.append(EditSpan(id: id, start: d.lowerBound, end: d.upperBound))
                model.edit.activeSpan = id
              }
              draft = nil
            }
        )
        .accessibilityElement()
        .accessibilityLabel(Text("时间轴，标了 \(model.edit.spans.count) 段"))
      }
      .frame(height: 67)
    }
  }

  private func x(_ t: Double, _ w: CGFloat) -> CGFloat { CGFloat(t / total) * w }
  private func time(_ x: CGFloat, _ w: CGFloat) -> Double { min(max(0, Double(x / max(w, 1))), 1) * total }

  /// 刻度：开头、几个整点、结尾
  private var ruler: some View {
    HStack(spacing: 0) {
      ForEach(0..<5, id: \.self) { i in
        Text(verbatim: Fmt.clock(total * Double(i) / 4))
          .frame(maxWidth: .infinity, alignment: i == 0 ? .leading : i == 4 ? .trailing : .center)
      }
    }
    .font(.cpMono(10, relativeTo: .caption2))
    .foregroundStyle(Palette.ink3)
    .dynamicTypeSize(...DynamicTypeSize.xLarge)
  }

  /// 胶片条：一排小图。演示数据里用这条素材的封面（真数据是每隔一段取的一帧）
  private var filmstrip: some View {
    GeometryReader { geo in
      let n = max(4, Int(geo.size.width / 62))
      HStack(spacing: 1) {
        ForEach(0..<n, id: \.self) { _ in
          Thumb(name: ref.asset.thumb, radius: 0, audio: ref.asset.kind == .audio)
        }
      }
      .clipShape(.rect(cornerRadius: Radius.sm, style: .continuous))
    }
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

/// 波形：一排竖条（演示数据里是固定的一组数）
private struct TimelineWave: View {
  var body: some View {
    Canvas { ctx, size in
      let n = Int(size.width / 3)
      for i in 0..<max(n, 1) {
        // 看着像人声的起伏：几个不同周期叠在一起
        let a = abs(sin(Double(i) * 0.37)) * 0.5 + abs(sin(Double(i) * 0.11 + 1.3)) * 0.35 + abs(sin(Double(i) * 1.9)) * 0.15
        let h = max(2, CGFloat(a) * size.height)
        ctx.fill(
          Path(roundedRect: CGRect(x: CGFloat(i) * 3, y: (size.height - h) / 2, width: 2, height: h), cornerRadius: 1),
          with: .color(Palette.ink3.opacity(0.7)))
      }
    }
    .accessibilityHidden(true)
  }
}

/// Apple Pencil Pro 悬停时的那一帧：小图 + 第几秒，下面一根细线指着时间轴上的位置
private struct HoverPreview: View {
  var thumb: String?
  var time: Double

  var body: some View {
    VStack(spacing: 0) {
      Thumb(name: thumb, duration: Fmt.clock(time), radius: Radius.sm)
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

  private var cues: [Cue] { model.cues[ref.asset.id] ?? [] }
  private var picked: Set<Int> { model.edit.pickedCues }

  /// 留下来的一共多长：标出来的几段，减去段里删掉的句子
  private var keptSeconds: Double {
    let spans = model.edit.spans
    let whole = spans.reduce(0) { $0 + ($1.end - $1.start) }
    let cut = cues.filter { model.edit.removedCues.contains($0.id) }.reduce(0.0) { sum, c in
      sum + spans.reduce(0.0) { $0 + max(0, min($1.end, c.end) - max($1.start, c.start)) }
    }
    return max(0, whole - cut)
  }

  /// 导出按钮上的字：电脑 / 服务器上的素材发回去导出，这台设备上的在本机导出
  private var exportTitle: String {
    ref.source == .computer ? cjk("在", model.computerName ?? String(localized: "电脑"), String(localized: "上导出")) : String(localized: "导出")
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        if showsTimeline {
          EditTimeline(ref: ref)
            .padding(.top, 14)
        }
        VStack(alignment: .leading, spacing: 8) {
          SectionLabel(title: "逐句字幕", detail: String(localized: "点一句跳到那里，选几句可以一起删"))
          if cues.isEmpty {
            Text("这条素材还没有字幕。在电脑上生成以后，这里可以按句子剪")
              .font(.cpMeta)
              .foregroundStyle(Palette.ink3)
              .padding(.horizontal, 4)
          } else {
            CueList(
              cues: cues, position: model.edit.playhead, picked: picked, removed: model.edit.removedCues, selectable: true
            ) { cue in
              if model.edit.pickedCues.contains(cue.id) {
                model.edit.pickedCues.remove(cue.id)
              } else {
                model.edit.pickedCues.insert(cue.id)
              }
              model.edit.playhead = cue.start
              model.stage.seek(cue.start)
            }
            // 设计稿：摆出笔画的样子。划一道 = 删掉这一句，圈住几句 = 一起选中
            .overlayPreferenceValue(CueRowKey.self) { rows in
              if model.edit.demoInk {
                GeometryReader { geo in
                  let struck = model.edit.removedCues.sorted().first.flatMap { rows[$0] }.map { geo[$0] }
                  let circled = model.edit.pickedCues.compactMap { rows[$0] }.map { geo[$0] }
                  InkDemo(strike: struck, lasso: circled.dropFirst().reduce(circled.first) { $0?.union($1) })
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
      // Apple Pencil Pro：捏一下，笔尖旁边出工具盘（额外的，不依赖它）
      if model.edit.demoPencilPro {
        PencilPalette()
          .padding(.trailing, 28)
          .padding(.top, 150)
      }
    }
  }

  private var actionBar: some View {
    HStack(spacing: 8) {
      if picked.isEmpty {
        VStack(alignment: .leading, spacing: 1) {
          Text("留 \(model.edit.spans.count) 段 · 共 \(Fmt.clock(keptSeconds))")
            .font(.cpMetaMedium)
            .monospacedDigit()
            .foregroundStyle(Palette.ink)
          Text("不重新编码，原文件不动")
            .font(.cpSmall)
            .foregroundStyle(Palette.ink2)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.85)
      } else {
        Button("删掉这 \(picked.count) 句") {
          model.edit.removedCues.formUnion(picked)
          model.edit.pickedCues = []
        }
        .buttonStyle(.secondary)
        Button("只留这几句") {
          let keep = cues.filter { picked.contains($0.id) }
          model.edit.spans = keep.enumerated().map { EditSpan(id: $0.offset + 1, start: $0.element.start, end: $0.element.end) }
          model.edit.pickedCues = []
        }
        .buttonStyle(.secondary)
      }
      Spacer(minLength: 4)
      Button {} label: {
        Text(verbatim: exportTitle)
          .font(.cpMetaMedium)
          .foregroundStyle(.white)
          .lineLimit(1)
          .padding(.horizontal, 14)
          .padding(.vertical, 9)
          .background(Palette.ink, in: .capsule)
          .contentShape(.capsule)
      }
      .buttonStyle(.cardPress)
    }
    .padding(.leading, 14)
    .padding(.trailing, 8)
    .padding(.vertical, 8)
    .glassEffect(.regular, in: .capsule)
    .padding(.horizontal, Spacing.page)
    .padding(.bottom, 8)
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

/// Apple Pencil Pro 捏一下出来的工具盘：标一段、划掉、圈选、撤销。系统玻璃，浮在笔尖旁边
private struct PencilPalette: View {
  var body: some View {
    HStack(spacing: 2) {
      tool("timeline.selection", "标一段", on: false)
      tool("strikethrough", "划掉", on: true)
      tool("lasso", "圈选", on: false)
      Rectangle().fill(Palette.line2).frame(width: 0.5, height: 22).padding(.horizontal, 4)
      tool("arrow.uturn.backward", "撤销", on: false)
    }
    .padding(6)
    .glassEffect(.regular, in: .capsule)
    .accessibilityHidden(true)
  }

  private func tool(_ icon: String, _ name: LocalizedStringKey, on: Bool) -> some View {
    Image(systemName: icon)
      .font(.system(size: 16, weight: .medium))
      .foregroundStyle(on ? .white : Palette.ink)
      .frame(width: 38, height: 38)
      .background(on ? Palette.ink : .clear, in: .circle)
      .accessibilityLabel(Text(name))
  }
}
