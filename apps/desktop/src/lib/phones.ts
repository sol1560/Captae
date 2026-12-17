// 手机 App（iOS / Android）发布了没有：界面里和手机有关的入口都看这一个开关。
// 2026-12-17 用户定：1.0 不发手机 App，代码留在仓库里、照旧能编，入口先藏起来（不删）：
//   - 设置 › 手机（桌面端 dialogs/Settings.tsx、网页版 web/Settings.tsx，组件在 dialogs/SettingsPhones.tsx）
//   - 网页版上手清单里的「给手机配对」（dialogs/onboarding/state.ts）
//   - 网页版首次设置「好了」那一页的「给手机配对 · 现在去配」（web/first/Setup.tsx），和它跳过来用的 ?open=phone（shell/Window.tsx）
// 桌面端启动时也不打开「让手机连接这台电脑」：apps/desktop/src-tauri/src/remote_cmds.rs 的 PHONES_ENABLED。
// **手机 App 发布时两边一起改成 true**，README、docs/DEPLOY 里配手机的段落从 git 历史放回来（推迟手机版的那一次提交之前的版本）。
export const PHONES_ENABLED: boolean = false;
