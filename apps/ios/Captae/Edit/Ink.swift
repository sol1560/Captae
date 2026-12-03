// 逐句字幕上的笔画认成什么（PLAN 3B「Pencil」）：横着划一道 = 删掉这一句，圈住几句 = 一起选中。
// 只看笔尖（或手指）走过的位置，不要压感、不要悬停、不分是笔还是手指，所以 iPhone Duo 支持的 USB-C 那支笔和手指做的是同一件事。
// 这个文件只用 CoreGraphics，不碰界面：能单独编出来在电脑上测（apps/ios/scripts/test-ink.sh，例子在 apps/ios/Tests/InkTests.swift）。
// 和列表上下滚动怎么分：界面那头先看起笔的方向（Edit/InkLayer.swift），横着起笔才交到这里来认，竖着起笔是滚动。
//
// 规则（数都是点，不是像素）：
// - 圈：收笔回到了起笔附近（两头的距离不超过这一笔走过的总长的 32%，差不多是画了四分之三以上），而且真的绕了
//   （绕着外框的中心转了半圈以上，来回涂的一道不算）；或者绕着外框的中心转了八成以上。
//   圈没画到头、留一个口也算；只画了半个、六成的不算。
//   圈住的是哪几句：这一句的高度有一半以上落在圈的上下范围里。圈只蹭到小半句的不算。
// - 划一道：整体是横的（上下占的地方不超过左右的六成，大约 31 度以内，也不超过一句半高多一点），至少 36 点长。来回涂几下也算。
//   划掉的是哪几句：笔在这一句的高度范围里横着走了不少（占这一笔横着走的 35% 以上，而且够 24 点）。
//   斜着划、主要压在一句上的只算那一句；一笔压过两句、两句都占了不少的，两句都算。
// - 两样都不像的（竖着拉一道、开口太大的半个圈、太短的一点）：不认，什么都不做。
import CoreGraphics
import Foundation

/// 笔画当成什么（Apple Pencil 双击换；手指也一样）
nonisolated enum InkTool: String, CaseIterable, Hashable, Sendable {
  /// 看形状：横着划一道是删掉这一句，圈住几句是选中
  case auto
  /// 不管什么形状，划到、圈到的句子都删掉
  case strike
  /// 不管什么形状，划到、圈到的句子都选中
  case lasso
}

/// 列表里的一句在哪（和笔画同一个坐标系）
nonisolated struct InkRow: Equatable, Sendable {
  var id: Int
  var rect: CGRect
}

/// 认出来的结果：句子的编号，照从上到下的顺序
nonisolated enum InkStroke: Equatable, Sendable {
  /// 删掉这几句
  case strike([Int])
  /// 选中这几句
  case lasso([Int])
  case none
}

nonisolated enum Ink {
  /// 起笔以后先走这么远再看方向（界面那头用）
  static let decideAfter: CGFloat = 10
  /// 起笔的方向：横着走的比竖着走的多出两成，算横着起笔（交给笔画）；不然是滚动
  static func startsSideways(dx: CGFloat, dy: CGFloat) -> Bool { abs(dx) > abs(dy) * 1.2 }

  static func recognize(_ pts: [CGPoint], rows: [InkRow], tool: InkTool = .auto) -> InkStroke {
    guard pts.count >= 3, !rows.isEmpty, let first = pts.first, let last = pts.last else { return .none }
    let box = bounds(pts)
    let gap = hypot(last.x - first.x, last.y - first.y)
    let length = zip(pts, pts.dropFirst()).reduce(CGFloat(0)) { $0 + hypot($1.1.x - $1.0.x, $1.1.y - $1.0.y) }
    let turns = abs(winding(pts, around: CGPoint(x: box.midX, y: box.midY)))
    let loop = box.width >= 24 && box.height >= 14 && ((gap <= length * 0.32 && turns >= 0.5) || turns >= 0.8)
    let sorted = rows.sorted { $0.rect.minY < $1.rect.minY }
    // 圈住的：这一句的高度有一半以上在圈的上下范围里（左右要碰得到）
    let covered = sorted.filter { r in
      let overlap = min(box.maxY, r.rect.maxY) - max(box.minY, r.rect.minY)
      return r.rect.height > 0 && overlap >= r.rect.height * 0.5 && box.maxX > r.rect.minX && box.minX < r.rect.maxX
    }.map(\.id)
    let crossed = struck(pts, rows: sorted)
    switch tool {
    case .strike:
      let ids = loop ? covered : crossed
      return ids.isEmpty ? .none : .strike(ids)
    case .lasso:
      let ids = loop || crossed.isEmpty ? covered : crossed
      return ids.isEmpty ? .none : .lasso(ids)
    case .auto:
      if loop { return covered.isEmpty ? .none : .lasso(covered) }
      // 整体是横的、够长（上下占的地方不超过左右的六成），而且上下不超过一句半高多一点：
      // 开口很大的半个圈上下两条边也是横的，不能把它压着的上下两句当成划掉
      let heights = sorted.map(\.rect.height).sorted()
      let rowHeight = heights[heights.count / 2]
      guard box.width >= 36, box.height <= box.width * 0.6, box.height <= rowHeight * 1.75 else { return .none }
      return crossed.isEmpty ? .none : .strike(crossed)
    }
  }

  private static func bounds(_ pts: [CGPoint]) -> CGRect {
    var (x0, y0, x1, y1) = (CGFloat.infinity, CGFloat.infinity, -CGFloat.infinity, -CGFloat.infinity)
    for p in pts {
      x0 = min(x0, p.x); y0 = min(y0, p.y); x1 = max(x1, p.x); y1 = max(y1, p.y)
    }
    return CGRect(x: x0, y: y0, width: x1 - x0, height: y1 - y0)
  }

  /// 绕着这个点转了几圈（带正负）。来回涂的一道是 0 上下，画一个圈是 1 上下
  private static func winding(_ pts: [CGPoint], around c: CGPoint) -> CGFloat {
    let (cx, cy) = (c.x, c.y)
    var total: CGFloat = 0
    var prev: CGFloat?
    for p in pts {
      // 正好压在中心上的点没有方向，跳过
      guard hypot(p.x - cx, p.y - cy) > 2 else { continue }
      let a = atan2(p.y - cy, p.x - cx)
      if let prev {
        var d = a - prev
        while d > .pi { d -= 2 * .pi }
        while d < -.pi { d += 2 * .pi }
        total += d
      }
      prev = a
    }
    return total / (2 * .pi)
  }

  /// 笔在每一句的高度范围里横着走了多少；够多的那几句
  private static func struck(_ pts: [CGPoint], rows: [InkRow]) -> [Int] {
    var along = [CGFloat](repeating: 0, count: rows.count)
    var total: CGFloat = 0
    for (a, b) in zip(pts, pts.dropFirst()) {
      let dx = abs(b.x - a.x)
      total += dx
      guard dx > 0 else { continue }
      let (y0, y1) = (min(a.y, b.y), max(a.y, b.y))
      for (i, r) in rows.enumerated() {
        // 这一小段有多大一部分落在这一句的高度范围里
        let part: CGFloat
        if y1 - y0 < 0.0001 {
          part = y0 >= r.rect.minY && y0 < r.rect.maxY ? 1 : 0
        } else {
          part = max(0, min(y1, r.rect.maxY) - max(y0, r.rect.minY)) / (y1 - y0)
        }
        along[i] += dx * part
      }
    }
    guard total > 0 else { return [] }
    return rows.indices.filter { along[$0] >= total * 0.35 && along[$0] >= 24 }.map { rows[$0].id }
  }
}
