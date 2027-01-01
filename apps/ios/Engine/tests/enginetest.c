// 在 Linux 上直接测引擎（scripts/mobile/ios-engine/build-engine.sh 编）。
//   enginetest <python 目录> <app 目录> <脚本>
// 脚本一行一条，空格分隔（参数里不能有空格）：
//   run <输出文件> <工具> <参数…>          运行完再往下
//   bg <输出文件> <工具> <参数…>           后台运行，编号从 1 数
//   sleep <毫秒> / kill <编号> / int <编号> / wait
// 标准输出写进 <输出文件>，标准错误写进 <输出文件>.err；每次结束打印编号、退出码、用时
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>

#include "captae_engine.h"

typedef struct {
  uint32_t id;
  int argc;
  char *argv[128];
  pthread_t th;
} job;

static double now(void) {
  struct timeval t;
  gettimeofday(&t, NULL);
  return t.tv_sec + t.tv_usec / 1e6;
}

static void *go(void *p) {
  job *j = p;
  char e[1024];
  snprintf(e, sizeof e, "%s.err", j->argv[0]);
  int in = open("/dev/null", O_RDONLY), out = open(j->argv[0], O_WRONLY | O_CREAT | O_TRUNC, 0644), err = open(e, O_WRONLY | O_CREAT | O_TRUNC, 0644);
  double t = now();
  int r = captae_engine_run(j->id, j->argv[1], j->argc - 2, (const char *const *)j->argv + 2, in, out, err);
  printf("#%u %s %s -> %d  %.2fs\n", j->id, j->argv[0], j->argv[1], r, now() - t);
  fflush(stdout);
  close(in), close(out), close(err);
  return NULL;
}

int main(int argc, char **argv) {
  if (argc < 4) return 2;
  double t = now();
  const char *bad = captae_engine_init(argv[1], argv[2]);
  printf("init %s %.2fs\n", bad ? bad : "ok", now() - t);
  if (bad) return 1;
  FILE *f = fopen(argv[3], "r");
  static char line[65536];
  static job jobs[256];
  int n = 0;
  pthread_attr_t at;
  pthread_attr_init(&at);
  pthread_attr_setstacksize(&at, 16 << 20);
  while (f && fgets(line, sizeof line, f)) {
    char *w = strtok(line, " \n");
    if (!w || *w == '#') continue;
    if (!strcmp(w, "sleep")) usleep(1000 * atoi(strtok(NULL, " \n")));
    else if (!strcmp(w, "kill")) captae_engine_kill(atoi(strtok(NULL, " \n")));
    else if (!strcmp(w, "int")) printf("int -> %d\n", captae_engine_interrupt(atoi(strtok(NULL, " \n"))));
    else if (!strcmp(w, "wait")) {
      for (int i = 0; i < n; i++)
        if (jobs[i].th) pthread_join(jobs[i].th, NULL), jobs[i].th = 0;
    } else {
      job *j = &jobs[n++];
      j->id = n;
      for (char *a; (a = strtok(NULL, " \n"));) j->argv[j->argc++] = strdup(a);
      pthread_create(&j->th, &at, go, j);
      if (!strcmp(w, "run")) pthread_join(j->th, NULL), j->th = 0;
    }
  }
  return 0;
}
