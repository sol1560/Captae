# 第三方 yt-dlp 插件

Captae 的网页下载走附带的 [yt-dlp](https://github.com/yt-dlp/yt-dlp)。yt-dlp 启动时会扫描用户级插件目录，加载里面的 extractor。所以给 Captae 加新站点不用改 Captae 本体、不用重新打包：把插件放进去，重启 Captae 就生效。

插件和 Captae 的更新互不影响。Captae 每天检查 yt-dlp 更新，更新后仍然读同一份插件目录。

## 插件目录

| 系统 | 目录 |
| --- | --- |
| Windows | `%APPDATA%\yt-dlp\plugins\<插件名>\yt_dlp_plugins\extractor\*.py` |
| macOS | `~/Library/Application Support/yt-dlp/plugins/<插件名>/yt_dlp_plugins/extractor/*.py` |
| Linux | `${XDG_CONFIG_HOME:-~/.config}/yt-dlp/plugins/<插件名>/yt_dlp_plugins/extractor/*.py` |

`<插件名>` 这一层不能省。yt-dlp 只在 `<插件目录>/<插件名>/yt_dlp_plugins/` 里找，直接把 `yt_dlp_plugins` 放在 `plugins` 下不会被加载。

## 安装

以「每日大赛」插件 [`yt-dlp-mrds66`](https://github.com/Yabuki0707/yt-dlp-mrds66) 为例。

Windows（PowerShell）：

```powershell
irm https://raw.githubusercontent.com/Yabuki0707/yt-dlp-mrds66/main/install-captae.ps1 | iex
```

macOS / Linux：

```sh
curl -fsSL https://raw.githubusercontent.com/Yabuki0707/yt-dlp-mrds66/main/install-captae.sh | bash
```

脚本只写用户级插件目录，不碰 Captae 的安装目录。手动安装同理：把插件的 `yt_dlp_plugins` 文件夹整个复制到上表的 `<插件名>` 下面。

## 验证

装完重启 Captae，用 Captae 自己的解析接口确认：

```sh
captae probe "https://www.mrds66.com/archives/200543/" --json
```

输出里出现 `"site": "Mrds66"` 就是加载成功。也可以直接看 yt-dlp 的启动日志：

```sh
yt-dlp --verbose --simulate "https://www.mrds66.com/archives/200543/"
```

`--verbose` 的输出里有一行 `Extractor Plugins: ...`，列出本次加载的插件。

## 排错

- **装完没反应**：请完全退出 Captae 再打开（不是关窗口），重启会清掉内存中的链接探测缓存并让新装插件立刻生效。
- **`--list-extractors` 里看不到**：插件不列在这个命令的输出里，用上面的 `--verbose` 确认。
- **全部插件都不见了**：环境变量 `YTDLP_NO_PLUGINS=1` 会禁用所有插件，检查 Captae 的启动环境里有没有这一项。
- **插件是普通 Python 代码**，运行在 Captae 的下载引擎进程里，权限和 Captae 相同。只装你信任的插件。

## 卸载

删掉 `<插件名>` 这一层目录，重启 Captae：

Windows（PowerShell）：

```powershell
Remove-Item -Recurse -Force "$env:APPDATA\yt-dlp\plugins\yt-dlp-mrds66"
```

macOS：

```sh
rm -rf "$HOME/Library/Application Support/yt-dlp/plugins/yt-dlp-mrds66"
```

Linux：

```sh
rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/yt-dlp/plugins/yt-dlp-mrds66"
```
