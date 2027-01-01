// iOS 完整版的下载引擎：在 App 自己的进程里运行 yt-dlp（内嵌 Python）、ffmpeg、ffprobe、QuickJS。
// iOS 不让 App 起子进程，所以每个「程序」是一次函数调用：给参数和三个文件描述符，返回退出码。
// Rust 那头（crates/captae-core/src/tools/inproc.rs）把它包成和子进程一样的 `Proc`，上面的下载代码不用分平台。
#ifndef CAPTAE_ENGINE_H
#define CAPTAE_ENGINE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CAPTAE_API __attribute__((visibility("default")))

/// 打开引擎（只要一次，再调直接返回第一次的结果）。
///   python_home  标准库的上一级，里面是 lib/python3.14
///   app_dir      captae_host.py、yt-dlp（官方 zipapp）、cacert.pem 所在的目录
/// 返回 NULL 表示好了，否则是给日志看的原因（不用释放）
CAPTAE_API const char *captae_engine_init(const char *python_home, const char *app_dir);

/// 运行一个程序，结束才返回（在调用方自己的线程上运行，栈至少要 8 MB）。
///   id    调用方给的编号，不能是 0，运行期间不重复；取消时用它
///   tool  yt-dlp / ffmpeg / ffprobe / qjs
///   argv  不含程序名
///   三个描述符由调用方开、调用方关；in 可以是 -1
/// 返回退出码；被取消时是 255
CAPTAE_API int captae_engine_run(uint32_t id, const char *tool, int argc, const char *const *argv, int in, int out, int err);

/// 结束它：尽快停，不保证写完文件
CAPTAE_API void captae_engine_kill(uint32_t id);

/// 请它自己收尾（像在终端里按 Ctrl-C）：ffmpeg 写完文件再停。返回送没送到
CAPTAE_API int captae_engine_interrupt(uint32_t id);

#ifdef __cplusplus
}
#endif
#endif
