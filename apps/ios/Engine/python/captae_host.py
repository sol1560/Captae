"""iOS 完整版：在 App 自己的进程里反复运行 yt-dlp（Captae 自己写的，AGPL-3.0-or-later）。

桌面端和 Android 每次下载起一个 yt-dlp 进程，iOS 不让起进程，所以这里做三件事：
1. 每次运行有自己的标准输出、标准错误（``Run``），几个任务同时下互不串行。
2. yt-dlp 要调用 ffmpeg、ffprobe、QuickJS 时，把 ``subprocess.Popen`` 换成在进程里运行的 ``HostPopen``。
3. 取消：往运行着的线程里抛 KeyboardInterrupt（和 Ctrl-C 一样），同时断开它的网络连接、停掉它起的 ffmpeg。

C 那头（captae_engine.c）提供内置模块 ``_captae``，并调用这里的 ``run`` / ``kill`` / ``interrupt``。
"""

import contextvars
import io
import os
import subprocess
import sys
import threading
import time
import weakref

import _captae

_current = contextvars.ContextVar('captae_run', default=None)
_runs = {}
_lock = threading.Lock()
_TOOLS = ('ffmpeg', 'ffprobe', 'qjs')


class Run:
    """一次 yt-dlp 运行"""

    def __init__(self, run_id, out_fd, err_fd):
        self.id = run_id
        self.thread = threading.get_ident()
        self.out = _stream(out_fd)
        self.err = _stream(err_fd)
        self.killed = False
        self.done = threading.Event()
        self.procs = weakref.WeakSet()
        self.socks = weakref.WeakSet()

    def raise_interrupt(self):
        # 只在还没结束时抛：结束以后同一个线程可能已经在做别的事
        with _lock:
            if _runs.get(self.id) is self:
                _captae.raise_in(self.thread, KeyboardInterrupt)


def _stream(fd):
    # 自己复制一份描述符，关了也不影响调用方那份。一行一刷：Rust 那头按行读进度
    return io.TextIOWrapper(
        os.fdopen(os.dup(fd), 'wb', buffering=0), encoding='utf-8', errors='replace', write_through=True)


class _Routed:
    """sys.stdout / sys.stderr 的替身：写到现在这次运行自己的输出里，不在运行里时丢掉"""

    def __init__(self, name):
        self._name = name

    def _target(self):
        run = _current.get()
        return getattr(run, self._name) if run else None

    def write(self, s):
        t = self._target()
        return t.write(s) if t else len(s)

    def flush(self):
        t = self._target()
        if t:
            t.flush()

    def isatty(self):
        return False

    def writable(self):
        return True

    encoding = 'utf-8'
    errors = 'replace'

    def __getattr__(self, name):
        t = self._target()
        if t is None:
            raise AttributeError(name)
        return getattr(t, name)


class HostPopen:
    """``subprocess.Popen`` 里 yt-dlp 用得到的那部分，程序在进程里运行"""

    def __init__(self, args, bufsize=-1, executable=None, stdin=None, stdout=None, stderr=None,
                 preexec_fn=None, close_fds=True, shell=False, cwd=None, env=None, universal_newlines=None,
                 startupinfo=None, creationflags=0, *, text=None, encoding=None, errors=None, **_):
        self.args = args
        self.returncode = None
        self.stdin = self.stdout = self.stderr = None
        args = [os.fspath(a) for a in ([args] if isinstance(args, (str, bytes, os.PathLike)) else args)]
        args = [os.fsdecode(a) for a in args]
        name = os.path.basename(args[0])
        if shell or name not in _TOOLS:
            raise FileNotFoundError(2, 'No such file or directory', args[0])

        run = _current.get()
        is_text = bool(text or universal_newlines or encoding or errors)
        self._ours = []      # 调用方这头
        self._theirs = []    # 程序那头，结束以后关掉

        def readable(spec, inherit):
            if spec == subprocess.PIPE:
                r, w = os.pipe()
                self._theirs.append(w)
                f = os.fdopen(r, 'rb')
                self._ours.append(f)
                return w, io.TextIOWrapper(f, encoding=encoding or 'utf-8', errors=errors or 'strict') if is_text else f
            if spec is None:
                fd = os.dup(inherit.fileno()) if inherit else os.open(os.devnull, os.O_WRONLY)
            elif spec == subprocess.DEVNULL:
                fd = os.open(os.devnull, os.O_WRONLY)
            else:
                fd = os.dup(spec if isinstance(spec, int) else spec.fileno())
            self._theirs.append(fd)
            return fd, None

        # 程序的标准输入：没有哪一处真的往里送数据，只有录直播时写一个 q 让 ffmpeg 收尾（见 communicate）
        in_fd = os.open(os.devnull, os.O_RDONLY)
        self._theirs.append(in_fd)
        out_fd, self.stdout = readable(stdout, run and run.out)
        if stderr == subprocess.STDOUT:
            err_fd = os.dup(out_fd)
            self._theirs.append(err_fd)
        else:
            err_fd, self.stderr = readable(stderr, run and run.err)

        self.pid = _captae.new_id()
        self._exited = threading.Event()
        if run:
            run.procs.add(self)
            if run.killed:
                self._close_theirs()
                raise KeyboardInterrupt
        threading.Thread(target=self._main, args=(name, args, in_fd, out_fd, err_fd), daemon=True).start()

    def _main(self, name, args, *fds):
        try:
            code = _captae.run_tool(self.pid, name, args[1:], *fds)
        except BaseException:
            code = 1
        self._code = code
        self._close_theirs()
        self._exited.set()

    def _close_theirs(self):
        for fd in self._theirs:
            try:
                os.close(fd)
            except OSError:
                pass
        self._theirs = []

    def poll(self):
        if self.returncode is None and self._exited.is_set():
            self.returncode = self._code
        return self.returncode

    def wait(self, timeout=None):
        end = None if timeout is None else time.monotonic() + timeout
        # 一小段一小段地等：取消时往线程里抛的异常，要回到 Python 代码才会生效
        while not self._exited.wait(0.1):
            if end is not None and time.monotonic() >= end:
                raise subprocess.TimeoutExpired(self.args, timeout)
        return self.poll()

    def communicate(self, input=None, timeout=None):
        if input in (b'q', 'q'):
            _captae.stop_tool(self.pid, False)
        got = {}

        def drain(key, f):
            try:
                got[key] = f.read()
            except (OSError, ValueError):
                pass

        threads = [threading.Thread(target=drain, args=(k, f), daemon=True)
                   for k, f in (('out', self.stdout), ('err', self.stderr)) if f]
        for t in threads:
            t.start()
        self.wait(timeout)
        for t in threads:
            while t.is_alive():
                t.join(0.1)
        return got.get('out'), got.get('err')

    def send_signal(self, sig):
        if self.poll() is None:
            _captae.stop_tool(self.pid, True)

    def kill(self):
        self.send_signal(9)

    terminate = kill

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.wait()
        for f in self._ours:
            try:
                f.close()
            except OSError:
                pass


def _patch():
    sys.stdout = _Routed('out')
    sys.stderr = _Routed('err')
    sys.stdin = io.StringIO()
    # 要在导入 yt_dlp 之前换：它的 Popen 继承 subprocess.Popen
    subprocess.Popen = HostPopen

    # 记下每次运行开的连接，取消时直接断开，不用等超时
    import socket
    init = socket.socket.__init__

    def tracked(self, *a, **k):
        init(self, *a, **k)
        run = _current.get()
        if run:
            run.socks.add(self)
            if run.killed:
                self.close()
                raise KeyboardInterrupt

    socket.socket.__init__ = tracked


def setup(app_dir):
    """引擎打开时调一次"""
    ca = os.path.join(app_dir, 'cacert.pem')
    if os.path.isfile(ca):
        os.environ.setdefault('SSL_CERT_FILE', ca)
    # 测试时可以直接用官方的 zipapp；App 里是拆开、编译好的 yt_dlp 目录（打开快得多）
    zipapp = os.path.join(app_dir, 'yt-dlp')
    if os.path.isfile(zipapp) and not os.path.isdir(os.path.join(app_dir, 'yt_dlp')):
        sys.path.insert(0, zipapp)
    _patch()


def _wait_for_killed():
    """刚取消的那次还在收拾时先等它：暂停以后马上继续，两次写的是同一个半截文件"""
    end = time.monotonic() + 15
    for r in list(_runs.values()):
        if r.killed:
            r.done.wait(max(0, end - time.monotonic()))


def run(run_id, args, out_fd, err_fd):
    """运行一次 yt-dlp，返回退出码"""
    _wait_for_killed()
    r = Run(run_id, out_fd, err_fd)
    # 自己的一份上下文：yt-dlp 开的线程跟着继承（PyConfig.thread_inherit_context）
    return contextvars.copy_context().run(_run, r, args)


def _run(r, args):
    _current.set(r)
    code = 1
    try:
        with _lock:
            _runs[r.id] = r
        try:
            if not _captae.is_killed(r.id):
                code = _main(args)
        finally:
            # 先从表里拿掉，之后不会再有异常抛进来
            with _lock:
                _runs.pop(r.id, None)
    except KeyboardInterrupt:
        code = 255
    finally:
        r.done.set()
        for f in (r.out, r.err):
            try:
                f.close()
            except (OSError, ValueError):
                pass
    return 255 if r.killed else code


def _main(args):
    import yt_dlp
    try:
        yt_dlp.main(list(args))
    except SystemExit as e:
        if e.code is None:
            return 0
        if isinstance(e.code, int):
            return e.code & 0xff or (1 if e.code else 0)
        sys.stderr.write(f'{e.code}\n')
        return 1
    except Exception:
        import traceback
        traceback.print_exc()
        return 1
    return 0


def kill(run_id):
    r = _runs.get(run_id)
    if not r or r.killed:
        return
    r.killed = True

    def reap():
        # 异常可能正好被 yt-dlp 的重试吞掉，没停就再来一次
        while not r.done.is_set():
            for p in list(r.procs):
                p.kill()
            for s in list(r.socks):
                try:
                    s.shutdown(2)
                except OSError:
                    pass
            r.raise_interrupt()
            r.done.wait(1)

    threading.Thread(target=reap, daemon=True).start()


def interrupt(run_id):
    r = _runs.get(run_id)
    if not r:
        return False
    r.raise_interrupt()
    return True
