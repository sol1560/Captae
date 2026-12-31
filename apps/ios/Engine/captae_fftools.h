// 编 FFmpeg 的 fftools（ffmpeg.c、ffprobe.c 那一套命令行）时强制先包含的头文件（clang -include）。
// 命令行程序假设「一个进程只运行一次」：状态放在全局变量里、往标准输出打印、出错就 exit。这里不改 FFmpeg 的源码，
// 用编译器的办法让它能在一个进程里反复运行：
//   1. 全局变量放进单独的段，每次运行之前整段还原成刚加载时的样子（captae_fftools_entry.h）
//   2. 标准输出、标准错误换成这一次运行自己的 FILE*
//   3. exit 换成跳回入口
//   4. 不装信号处理、不动终端
//   5. 日志级别各记各的（libavutil 里那个是整个进程共用的）
#ifndef CAPTAE_FFTOOLS_H
#define CAPTAE_FFTOOLS_H

#include <fcntl.h>
#include <math.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "captae_internal.h"

// CAPTAE_PROG：ffm 或 ffp，编译时用 -D 给。两个程序的段分开，互相不影响
#define CAPTAE_CAT_(a, b) a##b
#define CAPTAE_CAT(a, b) CAPTAE_CAT_(a, b)
#define captae_self CAPTAE_CAT(captae_self_, CAPTAE_PROG)
extern captae_prog captae_self;

#undef stdout
#undef stderr
#define stdout (captae_self.out)
#define stderr (captae_self.err)
#undef printf
#define printf(...) fprintf(captae_self.out, __VA_ARGS__)
#undef vprintf
#define vprintf(fmt, vl) vfprintf(captae_self.out, fmt, vl)

_Noreturn void captae_fftools_exit(int code);
#define exit(code) captae_fftools_exit(code)

#undef signal
#define signal(sig, fn) ((void)(fn))
#define sigaction(sig, act, old) ((void)(act))

// 只换 fftools 里直接调用的这几个；头文件里的声明在这之前就读过了
#include "libavutil/log.h"
// -version、-bsfs 这些：FFmpeg 换成 log_callback_help，把日志原样写到标准输出
#define av_log_set_callback(cb) ((void)(cb), captae_self.to_out = !strcmp(#cb, "log_callback_help"))
#define av_log_get_level() (captae_self.level)
#define av_log_set_level(l) ((void)(captae_self.level = (l)))
#define av_log_get_flags() (captae_self.flags)
#define av_log_set_flags(f) ((void)(captae_self.flags = (f)))

// 从这里往后的全局变量、静态变量（函数里的 static 也算）都进这两个段
#ifdef __APPLE__
#if CAPTAE_IS_FFPROBE
#pragma clang section bss = "__DATA,__cap_ffp_b" data = "__DATA,__cap_ffp_d"
#else
#pragma clang section bss = "__DATA,__cap_ffm_b" data = "__DATA,__cap_ffm_d"
#endif
#else
#if CAPTAE_IS_FFPROBE
#pragma clang section bss = "cap_ffp_b" data = "cap_ffp_d"
#else
#pragma clang section bss = "cap_ffm_b" data = "cap_ffm_d"
#endif
#endif

#endif
