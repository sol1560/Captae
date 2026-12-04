# libmpv（mpv 0.42.0）

素材库里的播放器用它（macOS 桌面端；Windows、Linux 这一版还是系统的 `<video>`，不带它）。
和上面几个「独立程序」不一样：它是一个动态库，`Captae.app/Contents/Frameworks/libmpv.2.dylib`，Captae 的主程序在第一次播放时把它**加载进自己的进程**
（`dlopen`，`apps/desktop/src-tauri/src/player/mpv.rs`）。Captae 自己是 AGPL-3.0-or-later，和它合在一起分发没有冲突。

- 许可证：这份 mpv 是 GPL 版（`-Dgpl=true`），**GPL-2.0-or-later**，全文见 `COPYING.GPLv2`；mpv 里按 LGPL 授权的那部分见 `COPYING.LGPLv2.1`，
  哪些文件是哪种见 `mpv-Copyright.txt`（mpv 源码里的 `Copyright`）。
- 上游源码：https://github.com/mpv-player/mpv/archive/refs/tags/v0.42.0.tar.gz
  （SHA256 `bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd`）
- 怎么编的：`scripts/fetch-sidecars.sh` 的 `build_libmpv`，从下面的官方源码包编，按 macOS 12.3（脚本里的 `MACOS_MIN`）、arm64；脚本里写死了每个源码包的校验值和全部编译参数，
  照着运行就能得到同样的库。下面这些库都编成静态库链进 `libmpv.2.dylib`，它只动态依赖 macOS 自带的库和框架
  （libSystem、libc++、libiconv、libz、CoreAudio、VideoToolbox、OpenGL、CoreText 等）。
- 只带播放要的东西：FFmpeg 只留解码器、解封装器和 VideoToolbox 硬解，没有编码器（除了截一帧用的 PNG）、封装器、网络、设备；
  mpv 不带命令行播放器、Lua / JavaScript 脚本、Vulkan、它自己开窗口用的 cocoa 部分。

## 对 mpv 源码的改动

只改了构建脚本 `meson.build`，三小段（`scripts/fetch-sidecars.sh` 里用 perl 改，并逐条核对改上了没有）；C 代码没有改。

1. `videotoolbox-gl`（VideoToolbox 零拷贝硬解，`video/out/hwdec/hwdec_mac_gl.c`）的条件从「开着 `gl-cocoa` 或 `ios-gl`」改成「找得到 OpenGL 框架或 `ios-gl`」。
2. 上面这个文件编进来时把 OpenGL 框架加进依赖（`dependencies += GL`）。
3. `osdep/utils-mac.c`（CoreAudio 输出用到的两个字符串小函数）从「开着 `cocoa` 才编」改成「开着 `coreaudio` 就编」。

原因：我们关掉了 mpv 的 `cocoa`（它自己开窗口、接媒体键、读剪贴板的那部分，嵌进别的应用用不上）。mpv 0.42.0 里上面两个文件本身和 cocoa 无关，
只是构建脚本把它们挂在 cocoa 下面。

## 静态链接进去的库

| 库 | 版本 | 许可证 | 源码 |
|---|---|---|---|
| FFmpeg 的库（libavcodec、libavformat、libavutil、libavfilter、libswscale、libswresample） | 9.1（没开 `--enable-gpl`、`--enable-version3`、`--enable-nonfree`） | LGPL-2.1-or-later（`libs/FFmpeg-LICENSE.md`，全文 `COPYING.LGPLv2.1`） | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz |
| libass | 0.17.5 | ISC（`libs/libass-COPYING.txt`） | https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz |
| FreeType | 2.15.0 | FreeType License（FTL）或 GPL-2.0 二选一，这里按 FTL（`libs/FreeType-LICENSE.txt`、`libs/FreeType-FTL.txt`） | https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz |
| FriBidi | 1.0.18 | LGPL-2.1-or-later（`libs/FriBidi-COPYING.LGPLv2.1.txt`） | https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz |
| HarfBuzz | 15.2.0 | MIT（「Old MIT」，`libs/HarfBuzz-COPYING.txt`） | https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz |
| dav1d | 1.5.5 | BSD-2-Clause（`libs/dav1d-COPYING.txt`） | https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz |
| libplacebo | 7.387.0（只编 OpenGL 那部分） | LGPL-2.1-or-later（`libs/libplacebo-LICENSE.LGPLv2.1.txt`） | https://code.videolan.org/videolan/libplacebo/-/archive/v7.387.0/libplacebo-v7.387.0.tar.gz |
| fast_float（只有头文件，编进 libplacebo） | 9.0.0 | MIT、Apache-2.0、BSL-1.0 三选一，这里按 MIT（`libs/fast_float-LICENSE-MIT.txt`） | https://github.com/fastfloat/fast_float/archive/refs/tags/v9.0.0.tar.gz |
| glad 生成的 OpenGL 加载代码（编进 libplacebo） | glad2 2.0.8 生成 | 生成器 MIT；生成出来的代码照 glad 的说明可以任意使用，其中来自 Khronos 的规范和头文件是 Apache-2.0（`libs/glad-LICENSE.txt`） | https://pypi.org/project/glad2/2.0.8/ |

只在编译时用、没有代码进库的：Vulkan-Headers 1.4.363（Apache-2.0 或 MIT；关掉了 Vulkan，libplacebo 的头文件照样要引它，
https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/v1.4.363.tar.gz ）、meson 1.9.1、ninja 1.13.2、Jinja2 3.1.6、MarkupSafe 3.0.4。

各源码包的 SHA256 写在 `scripts/fetch-sidecars.sh` 开头。
