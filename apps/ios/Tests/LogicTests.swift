// 两块纯计算的例子：存到手机时文件叫什么（Captae/Model/SaveName.swift）、扫码页认到的内容要不要交出去（Captae/Pairing/ScanGate.swift）。
// 不用模拟器：scripts/test-logic.sh 把它们编成电脑上的一个小程序跑。相机扫码模拟器上试不了，规矩对不对只能靠这里的例子；
// 真机上系统什么时候报「认到了」「点了它」，要拿真机再看。
import Foundation

var failed = 0
@MainActor func check<T: Equatable>(_ name: String, _ got: T, _ want: T) {
  if got == want {
    print("过  \(name)")
  } else {
    failed += 1
    print("不过 \(name)：得到 \(got)，应该是 \(want)")
  }
}

// ---- 存到手机的文件名

/// 这些名字已经被占了
func name(_ title: String, _ format: String, taken: Set<String> = []) -> String {
  SaveName.pick(title: title, format: format) { taken.contains($0) }
}

check("照标题起名", name("Sintel 预告片", "MP4"), "Sintel 预告片.mp4")
check("没写格式的当 MP4", name("Sintel", ""), "Sintel.mp4")
check("标题里的斜杠换掉", name("AC/DC 现场", "MKV"), "AC-DC 现场.mkv")
check("标题自己带着扩展名：不再加一层", name("trailer_1080p.MP4", "MP4"), "trailer_1080p.mp4")
check("带的是别的扩展名：照加", name("trailer.mov", "MP4"), "trailer.mov.mp4")
check("标题最多 80 个字", name(String(repeating: "长", count: 100), "MP4"), String(repeating: "长", count: 80) + ".mp4")
check("标题是空的：不出以点开头的名字", name("", "MP4"), "Captae.mp4")
check("标题只有一个扩展名：也不出以点开头的名字", name(".mp4", "MP4"), "Captae.mp4")
// 电脑上两条标题、格式一样的素材先后存：后一条换个名字，不动前一条的文件
check("重名：后面加 2", name("Sintel", "MP4", taken: ["Sintel.mp4"]), "Sintel 2.mp4")
check("加了 2 的也被占了：加 3", name("Sintel", "MP4", taken: ["Sintel.mp4", "Sintel 2.mp4"]), "Sintel 3.mp4")
check("中间空着的先用", name("Sintel", "MP4", taken: ["Sintel.mp4", "Sintel 3.mp4"]), "Sintel 2.mp4")
check("格式不一样不算重名", name("Sintel", "MKV", taken: ["Sintel.mp4"]), "Sintel.mkv")
check("带扩展名的标题重名：序号加在扩展名前面", name("a.mp4", "MP4", taken: ["a.mp4"]), "a 2.mp4")

// ---- 扫码页：认到的内容要不要交出去

let t0 = Date(timeIntervalSince1970: 1_000_000)
func at(_ seconds: TimeInterval) -> Date { t0.addingTimeInterval(seconds) }
let code = "captae://pair?h=192.168.1.5&p=47863&fp=ab&c=123456"
let other = "captae://server?u=https://example.com&c=654321&n=srv"

do {
  var g = ScanGate()
  check("头一次认到：交出去", g.offer(code, now: at(0)), true)
  check("码还在取景框里、系统又报了一次：不重复交", g.offer(code, now: at(0.3)), false)
  check("这时候不算「只是没到点」（提醒框还没开关过）", g.retryAt(code), nil)
  check("换了一张码：交出去", g.offer(other, now: at(0.5)), true)
}

do {
  // 取消：扫到 → 问「连接…？」→ 点了取消 → 同一张码再扫
  var g = ScanGate()
  _ = g.offer(code, now: at(0))
  g.setHeld(true, now: at(0.1))
  check("提醒框开着：同一张不交", g.offer(code, now: at(1)), false)
  check("提醒框开着：别的码也不交", g.offer(other, now: at(1)), false)
  check("提醒框开着：点了它也不交", g.offer(code, tapped: true, now: at(1)), false)
  check("提醒框开着的不算「只是没到点」", g.retryAt(code), nil)
  g.setHeld(true, now: at(2))
  g.setHeld(false, now: at(5))
  check("刚关掉提醒框（1 秒）：同一张先不认", g.offer(code, now: at(6)), false)
  check("告诉外面什么时候到点：关掉以后 3 秒", g.retryAt(code), at(5 + ScanGate.quiet))
  check("别的码不用等", g.retryAt(other), nil)
  check("隔够了（3 秒）：同一张码再认", g.offer(code, now: at(5 + ScanGate.quiet)), true)
  check("再认到以后又回到不重复交", g.offer(code, now: at(5 + ScanGate.quiet + 0.2)), false)
}

do {
  // 配对没成：连接 → 提醒框关（很短的一下）→ 正在配对 → 「没能配对」→ 点了好
  var g = ScanGate()
  _ = g.offer(code, now: at(0))
  g.setHeld(true, now: at(0.1))
  g.setHeld(false, now: at(2))
  g.setHeld(true, now: at(2.05))
  check("正在配对：不交", g.offer(code, now: at(4)), false)
  g.setHeld(false, now: at(10))
  check("从最后一次关掉算起：还没隔够", g.offer(code, now: at(10 + ScanGate.quiet - 0.5)), false)
  check("点了这张码：不用等，马上再认", g.offer(code, tapped: true, now: at(10.5)), true)
}

do {
  // 一张配不上的码一直对着：每一轮都要过一次提醒框、再隔几秒，不会一秒弹一回
  var g = ScanGate()
  var handed = 0
  var t: TimeInterval = 0
  // 系统每 0.2 秒报一次「又认到了」，一共 20 秒；每次交出去以后提醒框开 1 秒
  var closeAt: TimeInterval?
  while t < 20 {
    if let c = closeAt, t >= c {
      g.setHeld(false, now: at(t))
      closeAt = nil
    }
    if g.offer(code, now: at(t)) {
      handed += 1
      g.setHeld(true, now: at(t))
      closeAt = t + 1
    }
    t += 0.2
  }
  // 每一轮 = 提醒框 1 秒 + 隔 3 秒：20 秒里最多 5 轮
  check("对着同一张码 20 秒：交出去不超过 5 次", handed <= 5, true)
  check("对着同一张码 20 秒：也不是只认一次", handed >= 2, true)
}

do {
  // 交出去以后一直没见到提醒框（按理不会有）：隔久一点也放开，不会从此认不了这张码
  var g = ScanGate()
  _ = g.offer(code, now: at(0))
  check("没见过提醒框、还没到 6 秒：不交", g.offer(code, now: at(ScanGate.fallback - 1)), false)
  check("没见过提醒框、过了 6 秒：放开", g.offer(code, now: at(ScanGate.fallback)), true)
}

print(failed == 0 ? "全部通过" : "有 \(failed) 个不过")
exit(failed == 0 ? 0 : 1)
