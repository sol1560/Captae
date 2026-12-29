// 读、点 Captae 窗口里的东西（辅助功能接口）。用法：ax <pid> dump | ax <pid> press <文字的正则>
import ApplicationServices
import Foundation
let pid = pid_t(CommandLine.arguments[1])!, cmd = CommandLine.arguments[2]
let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 5)
func attr(_ e: AXUIElement, _ k: String) -> Any? { var v: CFTypeRef?; return AXUIElementCopyAttributeValue(e, k as CFString, &v) == .success ? v : nil }
var out: [String] = [], hit: AXUIElement?
let re = CommandLine.arguments.count > 3 ? try! NSRegularExpression(pattern: CommandLine.arguments[3]) : nil
func text(_ e: AXUIElement) -> String { [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute].compactMap { attr(e, $0 as String) as? String }.filter { !$0.isEmpty }.joined(separator: " ") }
func all(_ e: AXUIElement, _ d: Int = 0) -> String { d > 6 ? "" : ([text(e)] + ((attr(e, kAXChildrenAttribute as String) as? [AXUIElement]) ?? []).map { all($0, d + 1) }).filter { !$0.isEmpty }.joined(separator: " ") }
func walk(_ e: AXUIElement, _ d: Int) {
  if d > 60 { return }
  let role = attr(e, kAXRoleAttribute as String) as? String ?? ""
  if role == "AXButton" { let t = all(e); out.append("[按钮] " + t); if let re, re.firstMatch(in: t, range: NSRange(t.startIndex..., in: t)) != nil { hit = e } } else { let t = text(e); if !t.isEmpty { out.append(t) } }
  for c in (attr(e, kAXChildrenAttribute as String) as? [AXUIElement]) ?? [] { walk(c, d + 1) }
}
if !AXIsProcessTrusted() { print("没有辅助功能权限") }
for w in (attr(app, kAXWindowsAttribute as String) as? [AXUIElement]) ?? [] { walk(w, 0) }
if cmd == "dump" { print(out.joined(separator: "\n")) } else if let hit { print("点了", all(hit), AXUIElementPerformAction(hit, kAXPressAction as CFString).rawValue) } else { print("没找到"); exit(1) }
