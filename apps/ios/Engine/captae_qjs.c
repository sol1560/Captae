// QuickJS 的命令行，只做 yt-dlp 解 YouTube 验证用得到的：
//   qjs --help            打印版本（yt-dlp 靠它认版本，退出码是 1，和真的 qjs 一样）
//   qjs --script <文件>   执行一个脚本，console.log / print 写到标准输出，出错写到标准错误
// 不给脚本读文件、联网、起程序的能力（真的 qjs 带 std、os 两个模块）：执行的是网站给的代码
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "captae_internal.h"
#include "quickjs.h"

typedef struct {
  FILE *out;
  volatile int *stop;
} qjs_run;

static JSValue js_print(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv) {
  (void)self;
  qjs_run *r = JS_GetContextOpaque(ctx);
  for (int i = 0; i < argc; i++) {
    size_t n;
    const char *s = JS_ToCStringLen(ctx, &n, argv[i]);
    if (!s) return JS_EXCEPTION;
    if (i) fputc(' ', r->out);
    fwrite(s, 1, n, r->out);
    JS_FreeCString(ctx, s);
  }
  fputc('\n', r->out);
  return JS_UNDEFINED;
}

static int js_stop(JSRuntime *rt, void *opaque) {
  (void)rt;
  return *((qjs_run *)opaque)->stop;
}

static void dump_error(JSContext *ctx, FILE *err) {
  JSValue e = JS_GetException(ctx);
  const char *s = JS_ToCString(ctx, e);
  fprintf(err, "%s\n", s ? s : "[exception]");
  JS_FreeCString(ctx, s);
  if (JS_IsError(ctx, e)) {
    JSValue st = JS_GetPropertyStr(ctx, e, "stack");
    if (!JS_IsUndefined(st)) {
      const char *t = JS_ToCString(ctx, st);
      if (t) fprintf(err, "%s", t);
      JS_FreeCString(ctx, t);
    }
    JS_FreeValue(ctx, st);
  }
  JS_FreeValue(ctx, e);
}

static char *read_all(const char *path, size_t *len) {
  FILE *f = fopen(path, "rb");
  if (!f) return NULL;
  size_t cap = 1 << 20, n = 0, r;
  char *b = malloc(cap + 1);
  while (b && (r = fread(b + n, 1, cap - n, f)) > 0) {
    n += r;
    if (n == cap) {
      char *g = realloc(b, (cap *= 2) + 1);
      if (!g) free(b);
      b = g;
    }
  }
  fclose(f);
  if (b) b[n] = 0; // JS_Eval 要求结尾有 0
  *len = n;
  return b;
}

int captae_qjs_main(int argc, char **argv, int out, int err, volatile int *stop) {
  int o = dup(out), e = dup(err);
  FILE *fo = o >= 0 ? fdopen(o, "w") : NULL, *fe = e >= 0 ? fdopen(e, "w") : NULL;
  if (!fo || !fe) return 1;
  int code = 1;
  const char *file = NULL;
  for (int i = 1; i < argc; i++)
    if (argv[i][0] != '-') file = argv[i];
  if (!file) {
    fprintf(fo, "QuickJS version " CAPTAE_QJS_VERSION "\nusage: qjs --script file\n");
    goto done;
  }
  size_t n = 0;
  char *src = read_all(file, &n);
  if (!src) {
    fprintf(fe, "%s: %s\n", file, strerror(errno));
    goto done;
  }
  qjs_run r = {fo, stop};
  JSRuntime *rt = JS_NewRuntime();
  JSContext *ctx = rt ? JS_NewContext(rt) : NULL;
  if (ctx) {
    // 引擎的线程栈是 16 MB（Rust 那头开的），yt-dlp 的解析器递归得很深，给它一半
    JS_SetMaxStackSize(rt, 8 << 20);
    JS_UpdateStackTop(rt);
    JS_SetInterruptHandler(rt, js_stop, &r);
    JS_SetContextOpaque(ctx, &r);
    JSValue g = JS_GetGlobalObject(ctx), con = JS_NewObject(ctx);
    JS_SetPropertyStr(ctx, con, "log", JS_NewCFunction(ctx, js_print, "log", 1));
    JS_SetPropertyStr(ctx, g, "console", con);
    JS_SetPropertyStr(ctx, g, "print", JS_NewCFunction(ctx, js_print, "print", 1));
    JS_FreeValue(ctx, g);
    JSValue v = JS_Eval(ctx, src, n, file, JS_EVAL_TYPE_GLOBAL);
    code = 0;
    if (JS_IsException(v)) {
      dump_error(ctx, fe);
      code = 1;
    }
    JS_FreeValue(ctx, v);
    JSContext *c1;
    int j = 0;
    while (!code && (j = JS_ExecutePendingJob(rt, &c1)) > 0) {
    }
    if (j < 0) {
      dump_error(c1, fe);
      code = 1;
    }
    JS_FreeContext(ctx);
  }
  if (rt) JS_FreeRuntime(rt);
  free(src);
done:
  fclose(fo);
  fclose(fe);
  return *stop ? 255 : code;
}
