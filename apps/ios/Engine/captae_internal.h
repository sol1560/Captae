// 引擎内部几个文件之间用的，不对外
#ifndef CAPTAE_INTERNAL_H
#define CAPTAE_INTERNAL_H

#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>

/// ffmpeg、ffprobe 各一份：现在这次运行往哪写、日志级别多少。
/// libav* 的日志回调整个进程只有一个，靠它分清是谁的
typedef struct {
  FILE *out;
  FILE *err;
  int level;
  int flags;
  int print_prefix;
  int to_out;
} captae_prog;

/// 装上共用的日志回调（多调几次没关系）
void captae_log_install(void);
/// 这个线程上的日志归哪个程序；没设过的（ffmpeg 自己起的那些线程）归 ffmpeg
void captae_log_bind(captae_prog *p);
void captae_log_default(captae_prog *p);

// 两个入口分别在 captae_ffmpeg.c、captae_ffprobe.c（各自连同 fftools 编成一个只露出这几个名字的目标文件）
// 用 ld -r 合成一个目标文件时，隐藏的名字变成文件私有，只有这几个要留给引擎（最后的动态库另有一张露出去的名单，不会露到外面）
#pragma GCC visibility push(default)
/// 每次运行之前调：把全局变量还原。返回 0 表示好了
int captae_ffmpeg_prepare(void);
int captae_ffmpeg_main(int argc, char **argv, int in, int out, int err);
void captae_ffmpeg_stop(int hard);
int captae_ffprobe_main(int argc, char **argv, int in, int out, int err);
#pragma GCC visibility pop

int captae_qjs_main(int argc, char **argv, int out, int err, volatile int *stop);

#endif
