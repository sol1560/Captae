// 打包脚本用的小程序：加载一个 libmpv，建一个 mpv 实例再销毁，打印版本。缺一个符号、少一个它依赖的库都加载不了。
// scripts/fetch-sidecars.sh（刚编完）、sign-macos.sh（签完以后，hardened runtime 下的库校验）、check-bundle.sh（安装包里的那一份）
// 都在看不到 Homebrew 的环境里编它、跑它。用法：mpvload <libmpv.2.dylib 的路径>
#include <dlfcn.h>
#include <stdio.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "用法：mpvload <libmpv.2.dylib>\n");
        return 2;
    }
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        fprintf(stderr, "%s\n", dlerror());
        return 1;
    }
    unsigned long (*ver)(void) = (unsigned long (*)(void))dlsym(h, "mpv_client_api_version");
    void *(*create)(void) = (void *(*)(void))dlsym(h, "mpv_create");
    int (*init)(void *) = (int (*)(void *))dlsym(h, "mpv_initialize");
    int (*opt)(void *, const char *, const char *) = (int (*)(void *, const char *, const char *))dlsym(h, "mpv_set_option_string");
    char *(*get)(void *, const char *) = (char *(*)(void *, const char *))dlsym(h, "mpv_get_property_string");
    void (*destroy)(void *) = (void (*)(void *))dlsym(h, "mpv_terminate_destroy");
    // 播放器用的是渲染接口，也要在
    if (!ver || !create || !init || !opt || !get || !destroy || !dlsym(h, "mpv_render_context_create")) {
        fprintf(stderr, "库里缺 mpv 的函数\n");
        return 1;
    }
    void *m = create();
    if (!m) {
        fprintf(stderr, "mpv_create 失败\n");
        return 1;
    }
    opt(m, "config", "no");
    opt(m, "vo", "null");
    opt(m, "ao", "null");
    opt(m, "idle", "yes");
    if (init(m) < 0) {
        fprintf(stderr, "mpv_initialize 失败\n");
        return 1;
    }
    unsigned long v = ver();
    printf("%s，客户端接口 %lu.%lu，FFmpeg %s\n", get(m, "mpv-version"), v >> 16, v & 0xffff, get(m, "ffmpeg-version"));
    destroy(m);
    return 0;
}
