// ffmpeg 命令行在进程里的入口。直接包含 FFmpeg 的 fftools/ffmpeg.c：停止要用到它里面的两个静态变量。
// 编译时带 -include captae_fftools.h
#define main captae_real_main
#include "fftools/ffmpeg.c"
#undef main
#include "captae_fftools_entry.h"

int captae_ffmpeg_prepare(void) { return captae_restore(); }

int captae_ffmpeg_main(int argc, char **argv, int in, int out, int err) {
  captae_log_default(&captae_self);
  // 不从键盘读命令，要不要覆盖也不问：App 的标准输入上没有人
  stdin_interaction = 0;
  return captae_enter(captae_real_main, argc, argv, in, out, err);
}

/// 和收到信号时做的一样（sigterm_handler）。收到一次：停止读输入、把文件写完；
/// 收到两次：正在等网络的读写也打断（decode_interrupt_cb）
void captae_ffmpeg_stop(int hard) {
  received_sigterm = hard ? SIGTERM : SIGINT;
  received_nb_signals += hard ? 2 : 1;
}
