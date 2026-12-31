// ffmpeg、ffprobe 的入口共用的部分：还原全局变量、接好输出、接住 exit。
// 由 captae_ffmpeg.c、captae_ffprobe.c 在包含了 FFmpeg 的源码之后再包含
#include <errno.h>
#include <setjmp.h>

// 下面这些不归「每次还原」的段管
#pragma clang section bss = "" data = ""

#ifdef __APPLE__
#define CAPTAE_BOUND(var, which, sec) extern char var[] __asm("section$" which "$__DATA$" sec)
#else
#define CAPTAE_BOUND(var, which, sec) extern char var[] __asm("__" which "_" sec)
#endif

#if CAPTAE_IS_FFPROBE
#ifdef __APPLE__
CAPTAE_BOUND(sec_b0, "start", "__cap_ffp_b");
CAPTAE_BOUND(sec_b1, "end", "__cap_ffp_b");
CAPTAE_BOUND(sec_d0, "start", "__cap_ffp_d");
CAPTAE_BOUND(sec_d1, "end", "__cap_ffp_d");
#else
CAPTAE_BOUND(sec_b0, "start", "cap_ffp_b");
CAPTAE_BOUND(sec_b1, "stop", "cap_ffp_b");
CAPTAE_BOUND(sec_d0, "start", "cap_ffp_d");
CAPTAE_BOUND(sec_d1, "stop", "cap_ffp_d");
#endif
#else
#ifdef __APPLE__
CAPTAE_BOUND(sec_b0, "start", "__cap_ffm_b");
CAPTAE_BOUND(sec_b1, "end", "__cap_ffm_b");
CAPTAE_BOUND(sec_d0, "start", "__cap_ffm_d");
CAPTAE_BOUND(sec_d1, "end", "__cap_ffm_d");
#else
CAPTAE_BOUND(sec_b0, "start", "cap_ffm_b");
CAPTAE_BOUND(sec_b1, "stop", "cap_ffm_b");
CAPTAE_BOUND(sec_d0, "start", "cap_ffm_d");
CAPTAE_BOUND(sec_d1, "stop", "cap_ffm_d");
#endif
#endif

captae_prog captae_self;
static char *captae_snap;
static jmp_buf captae_jmp;
static int captae_code;

void captae_fftools_exit(int code) {
  captae_code = code;
  longjmp(captae_jmp, 1);
}

/// 第一次运行前把两个段原样记下来，以后每次运行前照着还原
static int captae_restore(void) {
  size_t d = (size_t)(sec_d1 - sec_d0), b = (size_t)(sec_b1 - sec_b0);
  if (!captae_snap) {
    captae_snap = (malloc)(d + b + 1);
    if (!captae_snap) return -1;
    memcpy(captae_snap, sec_d0, d);
    memcpy(captae_snap + d, sec_b0, b);
    return 0;
  }
  memcpy(sec_d0, captae_snap, d);
  memcpy(sec_b0, captae_snap + d, b);
  return 0;
}

/// 命令行里指「标准输入 / 输出」的写法换成这一次给的描述符：App 自己的 0、1 不是给它用的
static char *captae_pipe_arg(const char *a, const char *prev, int in, int out) {
  char buf[32];
  int fd = -2;
  if (!strcmp(a, "-")) fd = prev && !strcmp(prev, "-i") ? in : out;
  else if (!strcmp(a, "pipe:1")) fd = out;
  else if (!strcmp(a, "pipe:0")) fd = in;
  else if (!strcmp(a, "pipe:")) fd = prev && !strcmp(prev, "-i") ? in : out;
  if (fd == -2) return strdup(a);
  snprintf(buf, sizeof buf, "pipe:%d", fd);
  return strdup(buf);
}

/// argv[0] 是程序名。之前要先 captae_restore
static int captae_enter(int (*volatile fn)(int, char **), int argc, char **argv, int in, int out, int err) {
  int o = dup(out), e = dup(err);
  captae_self.out = o >= 0 ? fdopen(o, "w") : NULL;
  captae_self.err = e >= 0 ? fdopen(e, "w") : NULL;
  captae_self.level = AV_LOG_INFO;
  captae_self.flags = 0;
  captae_self.print_prefix = 1;
  captae_self.to_out = 0;
  if (!captae_self.out || !captae_self.err) return 1;
  setvbuf(captae_self.err, NULL, _IONBF, 0);
  // ffmpeg 会就地改参数里的字符串，每次给它一份新的
  char **volatile av = calloc((size_t)argc + 1, sizeof(char *));
  if (!av) return 1;
  for (int i = 0; i < argc; i++) av[i] = captae_pipe_arg(argv[i], i ? argv[i - 1] : NULL, in, out);
  captae_log_install();
  if (setjmp(captae_jmp) == 0) captae_code = fn(argc, av);
  int code = captae_code;
  for (int i = 0; i < argc; i++) (free)(av[i]);
  (free)(av);
  fclose(captae_self.out);
  FILE *was = captae_self.err;
  captae_self.err = NULL;
  captae_self.out = NULL;
  fclose(was);
  // 和进程的退出码一样只看低 8 位（AVERROR 是负数）；负数低 8 位正好是 0 时也不能当成功
  int low = code & 0xff;
  return code && !low ? 1 : low;
}
