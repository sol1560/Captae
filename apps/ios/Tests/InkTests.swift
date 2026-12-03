// 笔画识别的例子（Captae/Edit/Ink.swift）。不用模拟器：scripts/test-ink.sh 把这两个文件编成电脑上的一个小程序跑。
// 点是照手画的样子生成的（一道线带一点上下抖，圈是一笔画的椭圆、收笔和起笔错开），不是从真笔上录的：
// 模拟器上接不了 Apple Pencil。真笔、真手指画出来的认不认得准，要在真机上再看（work/1.0/p4/a/RESULT.md）。
import CoreGraphics
import Foundation

// 五句字幕，每句高 44、宽 360，从 y = 0 往下排（和剪辑页逐句列表里的一行差不多大）
let rows = (0..<5).map { InkRow(id: $0 + 1, rect: CGRect(x: 0, y: CGFloat($0) * 44, width: 360, height: 44)) }

/// 从 a 划到 b，中间带一点手抖
func line(_ a: CGPoint, _ b: CGPoint, wobble: CGFloat = 2, n: Int = 24) -> [CGPoint] {
  (0...n).map { i in
    let t = CGFloat(i) / CGFloat(n)
    return CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t + sin(t * 9) * wobble)
  }
}

/// 一笔画的圈：框在 rect 里，从正上方起笔顺时针走 `sweep` 圈（1 = 正好闭合，0.85 = 留一个口）
func loop(_ rect: CGRect, sweep: CGFloat = 1.03, n: Int = 48) -> [CGPoint] {
  (0...n).map { i in
    let a = -CGFloat.pi / 2 + 2 * .pi * sweep * CGFloat(i) / CGFloat(n)
    return CGPoint(x: rect.midX + cos(a) * rect.width / 2, y: rect.midY + sin(a) * rect.height / 2)
  }
}

var failed = 0
@MainActor func check(_ name: String, _ got: InkStroke, _ want: InkStroke) {
  if got == want {
    print("过  \(name)")
  } else {
    failed += 1
    print("不过 \(name)：得到 \(got)，应该是 \(want)")
  }
}

// ---- 划一道
check("横着划一道：删掉这一句", Ink.recognize(line(CGPoint(x: 70, y: 66), CGPoint(x: 300, y: 64)), rows: rows), .strike([2]))
check("从右往左划也一样", Ink.recognize(line(CGPoint(x: 300, y: 110), CGPoint(x: 80, y: 112)), rows: rows), .strike([3]))
check("斜着划（约 12 度），主要压在一句上：只删这一句", Ink.recognize(line(CGPoint(x: 60, y: 50), CGPoint(x: 240, y: 86)), rows: rows), .strike([2]))
check("一笔压过两句、两句都占了不少：两句都删", Ink.recognize(line(CGPoint(x: 40, y: 56), CGPoint(x: 320, y: 122)), rows: rows), .strike([2, 3]))
check("斜得太厉害（约 45 度）：不认", Ink.recognize(line(CGPoint(x: 60, y: 20), CGPoint(x: 200, y: 160)), rows: rows), .none)
check("在一句上来回涂几下：也是删掉这一句", Ink.recognize(line(CGPoint(x: 80, y: 62), CGPoint(x: 280, y: 66)) + line(CGPoint(x: 280, y: 70), CGPoint(x: 90, y: 72)) + line(CGPoint(x: 90, y: 74), CGPoint(x: 270, y: 70)), rows: rows), .strike([2]))
check("太短的一点：不认", Ink.recognize(line(CGPoint(x: 100, y: 66), CGPoint(x: 122, y: 66), n: 6), rows: rows), .none)
check("竖着拉一道：不认（那是滚动）", Ink.recognize(line(CGPoint(x: 120, y: 10), CGPoint(x: 124, y: 200), wobble: 0), rows: rows), .none)
check("划在列表外面：不认", Ink.recognize(line(CGPoint(x: 70, y: 300), CGPoint(x: 300, y: 300)), rows: rows), .none)

// ---- 圈
check("圈住三句：选中这三句", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120)), rows: rows), .lasso([2, 3, 4]))
check("圈不闭合（留一成五的口）：照样算圈", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120), sweep: 0.85), rows: rows), .lasso([2, 3, 4]))
// 收笔离起笔的距离不超过走过的总长的 32% 就算回来了：四分之三个圈还算（懒得画完的一个「C」），半个的不算
check("画了四分之三个圈：还算圈", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120), sweep: 0.75), rows: rows), .lasso([2, 3, 4]))
check("只画了六成：不认", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120), sweep: 0.6), rows: rows), .none)
check("圆一点的圈画了四分之三：也算", Ink.recognize(loop(CGRect(x: 60, y: 50, width: 130, height: 120), sweep: 0.75), rows: rows), .lasso([2, 3, 4]))
check("圆一点的圈只画了六成五：不认", Ink.recognize(loop(CGRect(x: 60, y: 50, width: 130, height: 120), sweep: 0.65), rows: rows), .none)
check("只画了半个圈：不认", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120), sweep: 0.5), rows: rows), .none)
// 圈从 y = 48 到 150：第 2 句（44–88）几乎全在里面，第 3 句（88–132）全在，第 4 句（132–176）只有 18 点（四成）在
check("圈里只有小半句的不算", Ink.recognize(loop(CGRect(x: 30, y: 48, width: 280, height: 102)), rows: rows), .lasso([2, 3]))
// 圈从 y = 48 到 158：第 4 句有 26 点（六成）在里面
check("圈里有大半句的算", Ink.recognize(loop(CGRect(x: 30, y: 48, width: 280, height: 110)), rows: rows), .lasso([2, 3, 4]))
check("只圈一句", Ink.recognize(loop(CGRect(x: 60, y: 90, width: 200, height: 40)), rows: rows), .lasso([3]))
check("逆时针画的圈也一样", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120)).reversed(), rows: rows), .lasso([2, 3, 4]))

// ---- 指定了工具（Apple Pencil 双击换的）
check("工具是「划掉」：圈住的也删", Ink.recognize(loop(CGRect(x: 30, y: 50, width: 280, height: 120)), rows: rows, tool: .strike), .strike([2, 3, 4]))
check("工具是「圈选」：划到的也选中", Ink.recognize(line(CGPoint(x: 70, y: 66), CGPoint(x: 300, y: 64)), rows: rows, tool: .lasso), .lasso([2]))

// ---- 起笔的方向（和上下滚动怎么分）
check("横着起笔：交给笔画", Ink.startsSideways(dx: 10, dy: 3) ? .lasso([1]) : .none, .lasso([1]))
check("竖着起笔：是滚动", Ink.startsSideways(dx: 3, dy: 10) ? .lasso([1]) : .none, .none)
check("四十五度起笔：算滚动（横的要多出两成才算）", Ink.startsSideways(dx: 8, dy: 8) ? .lasso([1]) : .none, .none)

print(failed == 0 ? "笔画识别：全过" : "笔画识别：\(failed) 项不过")
exit(failed == 0 ? 0 : 1)
