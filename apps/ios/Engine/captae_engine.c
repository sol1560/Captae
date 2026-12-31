// 下载引擎的总入口：内嵌 Python，把 yt-dlp、ffmpeg、ffprobe、QuickJS 都变成「给参数、返回退出码」的函数。
// 说明见 captae_engine.h；Python 那头是 python/captae_host.py
#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include <pthread.h>
#include <signal.h>
#include <string.h>

#include "captae_engine.h"
#include "captae_internal.h"
#include "libavutil/log.h"

// ------------------------------------------------------------------ 日志

static _Thread_local captae_prog *tl_prog;
static captae_prog *def_prog;
static pthread_mutex_t log_mu = PTHREAD_MUTEX_INITIALIZER;

void captae_log_bind(captae_prog *p) { tl_prog = p; }
void captae_log_default(captae_prog *p) { def_prog = p; }

static void log_line(void *avcl, int level, const char *fmt, va_list vl) {
  char line[4096];
  if (level >= 0) level &= 0xff;
  pthread_mutex_lock(&log_mu);
  captae_prog *p = tl_prog ? tl_prog : def_prog;
  if (p && p->to_out && p->out) {
    vfprintf(p->out, fmt, vl);
  } else if (p && p->err && level <= p->level) {
    av_log_format_line2(avcl, level, fmt, vl, line, sizeof line, &p->print_prefix);
    // 控制字符换成问号（退格、换行这些 0x08 到 0x0d 留着），和 FFmpeg 自己打印时一样
    for (unsigned char *c = (unsigned char *)line; *c; c++)
      if (*c < 0x08 || (*c > 0x0d && *c < 0x20)) *c = '?';
    fputs(line, p->err);
  }
  pthread_mutex_unlock(&log_mu);
}

void captae_log_install(void) { av_log_set_callback(log_line); }

// ------------------------------------------------------------------ 正在运行的

typedef struct node {
  uint32_t id;
  volatile int stop;
  int is_ffmpeg, is_python, active;
  struct node *next;
} node;

static node *nodes;
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
// ffmpeg、ffprobe 的状态在全局变量里，各自一次只运行一个，后来的排队
static pthread_cond_t turn = PTHREAD_COND_INITIALIZER;
static int ffmpeg_busy;
static pthread_mutex_t ffprobe_mu = PTHREAD_MUTEX_INITIALIZER;

static node *find(uint32_t id) {
  for (node *n = nodes; n; n = n->next)
    if (n->id == id) return n;
  return NULL;
}

static void leave(node *n) {
  pthread_mutex_lock(&mu);
  for (node **p = &nodes; *p; p = &(*p)->next)
    if (*p == n) {
      *p = n->next;
      break;
    }
  pthread_mutex_unlock(&mu);
}

static int run_ffmpeg(node *n, int argc, char **argv, int in, int out, int err) {
  pthread_mutex_lock(&mu);
  while (ffmpeg_busy && !n->stop) pthread_cond_wait(&turn, &mu);
  if (n->stop) {
    pthread_mutex_unlock(&mu);
    return 255;
  }
  ffmpeg_busy = 1;
  // 先还原全局变量再标成「在运行」：反过来的话，正好这时来的停止会被还原抹掉
  int ready = captae_ffmpeg_prepare();
  n->active = ready == 0;
  pthread_mutex_unlock(&mu);
  int r = ready == 0 ? captae_ffmpeg_main(argc, argv, in, out, err) : 1;
  pthread_mutex_lock(&mu);
  n->active = 0;
  ffmpeg_busy = 0;
  pthread_cond_broadcast(&turn);
  pthread_mutex_unlock(&mu);
  return r;
}

/// 在进程里运行 ffmpeg / ffprobe / qjs。argv 不含程序名
static int run_native(uint32_t id, const char *tool, int argc, const char *const *args, int in, int out, int err) {
  char **argv = calloc((size_t)argc + 2, sizeof(char *));
  if (!argv) return 1;
  argv[0] = (char *)tool;
  for (int i = 0; i < argc; i++) argv[i + 1] = (char *)args[i];
  node n = {.id = id, .is_ffmpeg = !strcmp(tool, "ffmpeg")};
  pthread_mutex_lock(&mu);
  n.next = nodes;
  nodes = &n;
  pthread_mutex_unlock(&mu);
  int r = 127;
  if (n.is_ffmpeg) {
    r = run_ffmpeg(&n, argc + 1, argv, in, out, err);
  } else if (!strcmp(tool, "ffprobe")) {
    pthread_mutex_lock(&ffprobe_mu);
    r = n.stop ? 255 : captae_ffprobe_main(argc + 1, argv, in, out, err);
    pthread_mutex_unlock(&ffprobe_mu);
  } else if (!strcmp(tool, "qjs")) {
    r = captae_qjs_main(argc + 1, argv, out, err, &n.stop);
  }
  leave(&n);
  free(argv);
  return n.stop ? 255 : r;
}

/// 停一个 ffmpeg / ffprobe / qjs。返回找没找到
static int stop_native(uint32_t id, int hard) {
  pthread_mutex_lock(&mu);
  node *n = find(id);
  if (n) {
    if (n->is_ffmpeg && n->active) captae_ffmpeg_stop(hard);
    // 请 ffmpeg 收尾时它的退出码要照实给，不记成被取消；还在排队的没有东西可收，直接算取消
    if (hard || (n->is_ffmpeg && !n->active)) n->stop = 1;
    pthread_cond_broadcast(&turn);
  }
  pthread_mutex_unlock(&mu);
  return n != NULL;
}

// ------------------------------------------------------------------ 给 Python 的内置模块 _captae

static PyObject *m_run_tool(PyObject *self, PyObject *a) {
  (void)self;
  unsigned int id;
  const char *tool;
  PyObject *list;
  int in, out, err;
  if (!PyArg_ParseTuple(a, "IsOiii", &id, &tool, &list, &in, &out, &err)) return NULL;
  PyObject *seq = PySequence_Fast(list, "args");
  if (!seq) return NULL;
  Py_ssize_t n = PySequence_Fast_GET_SIZE(seq);
  const char **argv = calloc((size_t)n + 1, sizeof(char *));
  if (!argv) {
    Py_DECREF(seq);
    return PyErr_NoMemory();
  }
  for (Py_ssize_t i = 0; i < n; i++) {
    argv[i] = PyUnicode_AsUTF8(PySequence_Fast_GET_ITEM(seq, i));
    if (!argv[i]) {
      free(argv);
      Py_DECREF(seq);
      return NULL;
    }
  }
  int r;
  Py_BEGIN_ALLOW_THREADS
  r = run_native(id, tool, (int)n, argv, in, out, err);
  Py_END_ALLOW_THREADS
  free(argv);
  Py_DECREF(seq);
  return PyLong_FromLong(r);
}

static PyObject *m_stop_tool(PyObject *self, PyObject *a) {
  (void)self;
  unsigned int id;
  int hard;
  if (!PyArg_ParseTuple(a, "Ip", &id, &hard)) return NULL;
  return PyBool_FromLong(stop_native(id, hard));
}

static PyObject *m_new_id(PyObject *self, PyObject *a) {
  (void)self;
  (void)a;
  // 和 Rust 给的编号分开：那边从 1 数
  static uint32_t next = 0x40000000;
  return PyLong_FromUnsignedLong(__atomic_add_fetch(&next, 1, __ATOMIC_RELAXED));
}

static PyObject *m_raise_in(PyObject *self, PyObject *a) {
  (void)self;
  unsigned long tid;
  PyObject *exc;
  if (!PyArg_ParseTuple(a, "kO", &tid, &exc)) return NULL;
  return PyLong_FromLong(PyThreadState_SetAsyncExc(tid, exc));
}

static PyObject *m_is_killed(PyObject *self, PyObject *a) {
  (void)self;
  unsigned int id;
  if (!PyArg_ParseTuple(a, "I", &id)) return NULL;
  pthread_mutex_lock(&mu);
  node *n = find(id);
  int k = n && n->stop;
  pthread_mutex_unlock(&mu);
  return PyBool_FromLong(k);
}

static PyMethodDef methods[] = {
    {"run_tool", m_run_tool, METH_VARARGS, NULL}, {"stop_tool", m_stop_tool, METH_VARARGS, NULL},
    {"new_id", m_new_id, METH_NOARGS, NULL},      {"raise_in", m_raise_in, METH_VARARGS, NULL},
    {"is_killed", m_is_killed, METH_VARARGS, NULL}, {NULL, NULL, 0, NULL}};
static struct PyModuleDef module = {PyModuleDef_HEAD_INIT, .m_name = "_captae", .m_size = -1, .m_methods = methods};
static PyObject *make_module(void) { return PyModule_Create(&module); }

// ------------------------------------------------------------------ Python

static PyObject *host;

/// 取出 Python 的异常，写成一行（给日志）
static void take_error(char *buf, size_t n) {
  PyObject *e = PyErr_GetRaisedException();
  PyObject *s = e ? PyObject_Repr(e) : NULL;
  const char *c = s ? PyUnicode_AsUTF8(s) : NULL;
  snprintf(buf, n, "python: %s", c ? c : "unknown error");
  Py_XDECREF(s);
  Py_XDECREF(e);
  PyErr_Clear();
}

static const char *open_python(const char *home, const char *app) {
  static char why[512];
  char path[2048];
  PyPreConfig pre;
  PyPreConfig_InitIsolatedConfig(&pre);
  pre.utf8_mode = 1;
  PyStatus st = Py_PreInitialize(&pre);
  if (PyStatus_Exception(st)) goto bad;
  PyImport_AppendInittab("_captae", make_module);

  PyConfig c;
  PyConfig_InitIsolatedConfig(&c);
  c.install_signal_handlers = 0;
  c.write_bytecode = 0;
  c.buffered_stdio = 0;
  c.thread_inherit_context = 1;
  c.module_search_paths_set = 1;
  st = PyConfig_SetBytesString(&c, &c.home, home);
  const char *fmt[] = {"%s/lib/python3.14", "%s/lib/python3.14/lib-dynload"};
  for (int i = 0; i < 2 && !PyStatus_Exception(st); i++) {
    snprintf(path, sizeof path, fmt[i], home);
    wchar_t *w = Py_DecodeLocale(path, NULL);
    if (w) st = PyWideStringList_Append(&c.module_search_paths, w);
    PyMem_RawFree(w);
  }
  if (!PyStatus_Exception(st)) {
    wchar_t *w = Py_DecodeLocale(app, NULL);
    if (w) st = PyWideStringList_Append(&c.module_search_paths, w);
    PyMem_RawFree(w);
  }
  if (!PyStatus_Exception(st)) st = Py_InitializeFromConfig(&c);
  PyConfig_Clear(&c);
  if (PyStatus_Exception(st)) goto bad;

  host = PyImport_ImportModule("captae_host");
  PyObject *r = host ? PyObject_CallMethod(host, "setup", "s", app) : NULL;
  if (!r) take_error(why, sizeof why);
  Py_XDECREF(r);
  // 放开锁，以后各个线程自己拿
  PyEval_SaveThread();
  return r ? NULL : why;
bad:
  snprintf(why, sizeof why, "python: %s", st.err_msg ? st.err_msg : "init failed");
  return why;
}

const char *captae_engine_init(const char *python_home, const char *app_dir) {
  static pthread_mutex_t once = PTHREAD_MUTEX_INITIALIZER;
  static int done;
  static const char *result;
  pthread_mutex_lock(&once);
  if (!done) {
    // 读的那头先关了（任务取消）时要拿到写出错，不能让整个 App 被信号结束
    signal(SIGPIPE, SIG_IGN);
    captae_log_install();
    result = open_python(python_home, app_dir);
    done = 1;
  }
  pthread_mutex_unlock(&once);
  return result;
}

static int run_ytdlp(uint32_t id, int argc, const char *const *argv, int out, int err) {
  if (!host) return 127;
  node n = {.id = id, .is_python = 1};
  pthread_mutex_lock(&mu);
  n.next = nodes;
  nodes = &n;
  pthread_mutex_unlock(&mu);
  int code = 1;
  PyGILState_STATE g = PyGILState_Ensure();
  PyObject *list = PyList_New(argc);
  for (int i = 0; list && i < argc; i++) {
    PyObject *s = PyUnicode_DecodeFSDefault(argv[i]);
    if (!s) {
      Py_CLEAR(list);
      break;
    }
    PyList_SET_ITEM(list, i, s);
  }
  PyObject *r = list ? PyObject_CallMethod(host, "run", "IOii", (unsigned)id, list, out, err) : NULL;
  if (r) {
    code = (int)PyLong_AsLong(r);
    Py_DECREF(r);
  } else {
    char why[512];
    take_error(why, sizeof why);
    dprintf(err, "%s\n", why);
  }
  Py_XDECREF(list);
  PyGILState_Release(g);
  leave(&n);
  return code;
}

int captae_engine_run(uint32_t id, const char *tool, int argc, const char *const *argv, int in, int out, int err) {
  if (!strcmp(tool, "yt-dlp")) return run_ytdlp(id, argc, argv, out, err);
  return run_native(id, tool, argc, argv, in, out, err);
}

/// 通知 Python 那头。返回送没送到
static int tell_python(const char *what, uint32_t id) {
  if (!host) return 0;
  PyGILState_STATE g = PyGILState_Ensure();
  PyObject *r = PyObject_CallMethod(host, what, "I", (unsigned)id);
  int ok = r && PyObject_IsTrue(r);
  if (!r) PyErr_Clear();
  Py_XDECREF(r);
  PyGILState_Release(g);
  return ok;
}

static int is_python(uint32_t id, int kill) {
  pthread_mutex_lock(&mu);
  node *n = find(id);
  int py = n && n->is_python;
  // 还没轮到它运行时，Python 那头查 is_killed
  if (py && kill) n->stop = 1;
  pthread_mutex_unlock(&mu);
  return py;
}

void captae_engine_kill(uint32_t id) {
  if (is_python(id, 1)) tell_python("kill", id);
  else stop_native(id, 1);
}

int captae_engine_interrupt(uint32_t id) {
  if (is_python(id, 0)) return tell_python("interrupt", id);
  return stop_native(id, 0);
}
