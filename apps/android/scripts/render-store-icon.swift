// 商店用的图标（F-Droid 元数据里的 images/icon.png，512×512）：照 App 的自适应图标画成一张方图。
// 背景是 ic_launcher_background.xml 的竖向渐变铺满，前景是 ic_launcher_foreground.xml 的取景框和圆点；
// 自适应图标的画布是 108，露出来的是中间 72，这里画的就是露出来的那一块。两个 XML 改了要跟着改这里的数再重新出图。
// 用法：swift apps/android/scripts/render-store-icon.swift <输出.png> [边长，默认 512]
import AppKit
import CoreGraphics

let args = CommandLine.arguments
guard args.count >= 2 else {
  FileHandle.standardError.write("用法：swift render-store-icon.swift <输出.png> [边长]\n".data(using: .utf8)!)
  exit(2)
}
let size = args.count > 2 ? Int(args[2]) ?? 512 : 512
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
// 坐标换成「上面是 0」，和 Android 的矢量图一样
ctx.translateBy(x: 0, y: CGFloat(size))
ctx.scaleBy(x: 1, y: -1)

// 背景：上 #2E2E30 到下 #0E0E0F（整张 108 的画布上的渐变，露出来的是 18…90 那一段）
func gray(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat) -> CGColor { CGColor(colorSpace: space, components: [r / 255, g / 255, b / 255, 1])! }
let gradient = CGGradient(colorsSpace: space, colors: [gray(0x2e, 0x2e, 0x30), gray(0x0e, 0x0e, 0x0f)] as CFArray, locations: [0, 1])!
let unit = CGFloat(size) / 72
ctx.saveGState()
ctx.scaleBy(x: unit, y: unit)
ctx.translateBy(x: -18, y: -18)
ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: 0), end: CGPoint(x: 0, y: 108), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])

// 前景：<group translateX=32 translateY=32 scaleX=1.8333 scaleY=1.8333>，24 的格子，白色描边 2.1，圆头圆角
ctx.translateBy(x: 32, y: 32)
ctx.scaleBy(x: 1.8333, y: 1.8333)
ctx.setStrokeColor(CGColor(colorSpace: space, components: [1, 1, 1, 1])!)
ctx.setLineWidth(2.1)
ctx.setLineCap(.round)
ctx.setLineJoin(.round)
let mark = CGMutablePath()
// M4,8V5a1,1 0,0 1,1 -1h3
mark.move(to: CGPoint(x: 4, y: 8)); mark.addLine(to: CGPoint(x: 4, y: 5))
mark.addArc(tangent1End: CGPoint(x: 4, y: 4), tangent2End: CGPoint(x: 5, y: 4), radius: 1); mark.addLine(to: CGPoint(x: 8, y: 4))
// M16,4h3a1,1 0,0 1,1 1v3
mark.move(to: CGPoint(x: 16, y: 4)); mark.addLine(to: CGPoint(x: 19, y: 4))
mark.addArc(tangent1End: CGPoint(x: 20, y: 4), tangent2End: CGPoint(x: 20, y: 5), radius: 1); mark.addLine(to: CGPoint(x: 20, y: 8))
// M20,16v3a1,1 0,0 1,-1 1h-3
mark.move(to: CGPoint(x: 20, y: 16)); mark.addLine(to: CGPoint(x: 20, y: 19))
mark.addArc(tangent1End: CGPoint(x: 20, y: 20), tangent2End: CGPoint(x: 19, y: 20), radius: 1); mark.addLine(to: CGPoint(x: 16, y: 20))
// M8,20H5a1,1 0,0 1,-1 -1v-3
mark.move(to: CGPoint(x: 8, y: 20)); mark.addLine(to: CGPoint(x: 5, y: 20))
mark.addArc(tangent1End: CGPoint(x: 4, y: 20), tangent2End: CGPoint(x: 4, y: 19), radius: 1); mark.addLine(to: CGPoint(x: 4, y: 16))
// 圆点：圆心 (12,12)，半径 2.6 的圆描边
mark.addEllipse(in: CGRect(x: 12 - 2.6, y: 12 - 2.6, width: 5.2, height: 5.2))
ctx.addPath(mark)
ctx.strokePath()
ctx.restoreGState()

let image = ctx.makeImage()!
let rep = NSBitmapImageRep(cgImage: image)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[1]))
