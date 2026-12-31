// ffprobe 命令行在进程里的入口。编译时带 -include captae_fftools.h -DCAPTAE_IS_FFPROBE=1
#define main captae_real_main
#include "fftools/ffprobe.c"
#undef main
#include "captae_fftools_entry.h"

int captae_ffprobe_main(int argc, char **argv, int in, int out, int err) {
  if (captae_restore() < 0) return 1;
  captae_log_bind(&captae_self);
  int r = captae_enter(captae_real_main, argc, argv, in, out, err);
  captae_log_bind(NULL);
  return r;
}
