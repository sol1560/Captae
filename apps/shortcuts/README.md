# iOS 快捷指令

iPhone、iPad 上的 Captae App 还没发布，先用快捷指令顶上。在抖音、小红书、B 站这些 App 里点「分享」，选下面的一个就行；也可以先复制链接再运行。

| 快捷指令 | 做什么 | 要准备什么 |
|---|---|---|
| [Captae 存到相册](https://github.com/sol1560/Captae/raw/main/apps/shortcuts/dist/Captae%20%E5%AD%98%E5%88%B0%E7%9B%B8%E5%86%8C.shortcut) | 抖音、小红书的视频和图文，B 站的视频，直接存进「照片」 | 什么都不用 |
| [发到 Mac 上的 Captae](https://github.com/sol1560/Captae/raw/main/apps/shortcuts/dist/%E5%8F%91%E5%88%B0%20Mac%20%E4%B8%8A%E7%9A%84%20Captae.shortcut) | 把链接交给你 Mac 上的 Captae 下载，Captae 支持的网站都行 | Mac 上打开「远程登录」 |
| [发到 Captae 服务器](https://github.com/sol1560/Captae/raw/main/apps/shortcuts/dist/%E5%8F%91%E5%88%B0%20Captae%20%E6%9C%8D%E5%8A%A1%E5%99%A8.shortcut) | 把链接交给你[自己部署的网页版](../../docs/DEPLOY.md)下载 | 一台设置好的服务器 |
| [Captae 服务器进度](https://github.com/sol1560/Captae/raw/main/apps/shortcuts/dist/Captae%20%E6%9C%8D%E5%8A%A1%E5%99%A8%E8%BF%9B%E5%BA%A6.shortcut) | 看交给服务器的任务下到哪了 | 先运行过一次上面那个 |

## 怎么装

在 iPhone 的 Safari 里点上面的名字，下载完点开，选「添加快捷指令」。第一次运行时系统会问能不能连某个网站、能不能存到「照片」，都要点允许。

想让它排在分享菜单前面：分享菜单拉到最下面，「编辑操作」，把它加进个人收藏。

## Captae 存到相册

- 不登录，也不经过 Captae 或别人的服务器，手机直接问这几个网站要。
- 抖音是没有水印的，最高 1080p；B 站最高 720p，番剧、大会员的不行；多 P 的下链接里写的那一 P。
- 小红书要用 App 里「分享 › 复制链接」拿到的链接，自己拼的网址多半打不开。实况照片只存得下那张图。
- 直播、主页、合集不行。网站改版了会突然读不到，等我们更新以后重新装一次。

## 发到 Mac 上的 Captae

1. Mac 上打开「系统设置 › 通用 › 共享 › 远程登录」，记下那里写的 `ssh 用户名@地址`。
2. iPhone 上打开「设置 › App › 快捷指令 › 高级」里的「允许运行脚本」（iOS 17 和更早的在「设置 › 快捷指令 › 高级」），默认是关的，不开运行不了。
3. 装快捷指令时照着填地址、用户名和 Mac 的登录密码。
   不想存密码的话先留空，装好以后在「快捷指令」里长按它点「编辑」，在「通过 SSH 运行脚本」那一步把「认证」改成「SSH 密钥」，把公钥加进 Mac 的 `~/.ssh/authorized_keys`。
4. 手机和 Mac 在同一个 Wi-Fi 里才连得上；出门也想用，两边装 Tailscale，地址填 Mac 的 Tailscale 名字。

第一次连会问要不要信任这台 Mac（写着一串指纹），点「连接」，以后不再问。

密码是明着存在这个快捷指令里的：点「编辑」就看得到，也会跟着 iCloud 同步到你自己的设备。填好以后不要再分享给别人，介意的话用上面说的 SSH 密钥。

Captae 开着时任务进它的下载列表；没开也能下，只是看不到进度。8 秒里就有结果的（下好了、读不了）手机上直接告诉你，更久的在 Mac 上看。

## 发到 Captae 服务器

第一次先在「快捷指令」App 里点一下它：填服务器的地址，它会显示一个配对码，再打开服务器的网页。登录，核对网页上的配对码和手机上的一样，点「允许」，回到快捷指令点「好」。
地址要用 `https://`。`http://` 的也连得上，但令牌是明着传的，只在自己家的网络里这样用，连之前会提醒一次。
网页上写的是「浏览器插件」，因为用的是同一个入口；连上以后在服务器的「浏览器插件」页里能看到「iOS 快捷指令」，也在那里撤销。

手机上要登录了 iCloud、开着 iCloud 云盘：服务器的地址和令牌存在云盘的「快捷指令 › captae-server.json」。这个令牌能加下载、看进度，取消或移除手机和插件加的任务，查一个链接下载过没有，交网站的登录状态；看不了素材库，也下不走文件。要换一台服务器，删掉这个文件再运行。

## 改快捷指令

`build.py` 生成 `unsigned/`，`sign.sh` 在 Mac 上签名放进 `dist/`（iPhone 只认签过名的）。改完：

```sh
python3 apps/shortcuts/build.py          # 重新生成
python3 apps/shortcuts/test.py           # 不联网的检查
python3 apps/shortcuts/test.py run save-to-photos '<链接>'   # 用真链接走一遍
apps/shortcuts/sign.sh                   # 要在登录了 iCloud 的 Mac 上
```

`dist/` 里的文件名就是装到手机上以后的名字。
