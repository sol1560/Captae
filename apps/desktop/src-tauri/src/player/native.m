// Captae 播放器的原生画面层（macOS）：主窗口里、webview 下面的一个视图，自己托管一个 CAOpenGLLayer，mpv 经渲染接口（mpv_render_context，OpenGL）画进去。
// 控制条是网页画的，浮在上面；鼠标都归网页（这个视图的 hitTest: 返回 nil）。做法和量到的数见 docs/DESIGN.md 第 9.4 节。
//
// 结构参考 IINA（GPL-3.0，https://github.com/iina/iina）的 iina/ViewLayer.swift、iina/VideoView.swift、iina/MPVController.swift：
//   - CAOpenGLLayer 子类，自己建 CGL 上下文交给图层（先要半浮点的颜色缓冲给 10bit 用，不行退回 8bit）
//   - mpv 的更新回调里把 display 派到专门的串行队列
//   - canDraw 里用 mpv_render_context_update 问有没有新帧，CVDisplayLink 回调里 mpv_render_context_report_swap
//   - 图层设 sRGB（不设的话半浮点缓冲里的值被系统当成线性的，画面发灰，实测平均偏 37 个色阶）
// 没有照抄代码，照它的结构用 Objective-C 重写的。Captae 是 AGPL-3.0-or-later。
//
// libmpv 是运行时才加载的（找不到时播放器整个不可用、应用照常启动），所以这里不链接它：
// mpv 的函数由 Rust 那头（player/mpv.rs）加载好以后把指针交过来。下面这几个结构和编号照 mpv 的头文件 render.h、render_gl.h（ISC 许可）写的。

#import <Cocoa/Cocoa.h>
#import <CoreVideo/CoreVideo.h>
#import <OpenGL/OpenGL.h>
#import <OpenGL/gl3.h>
#import <QuartzCore/QuartzCore.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#include <stdatomic.h>

// ───────────────────────── mpv 渲染接口里用到的那一点 ─────────────────────────

typedef struct mpv_render_context mpv_render_context;
typedef struct {
    int type;
    void *data;
} mpv_render_param;
typedef struct {
    void *(*get_proc_address)(void *ctx, const char *name);
    void *get_proc_address_ctx;
} mpv_opengl_init_params;
typedef struct {
    int fbo;
    int w, h;
    int internal_format;
} mpv_opengl_fbo;
enum {
    MPV_RENDER_PARAM_INVALID = 0,
    MPV_RENDER_PARAM_API_TYPE = 1,
    MPV_RENDER_PARAM_OPENGL_INIT_PARAMS = 2,
    MPV_RENDER_PARAM_OPENGL_FBO = 3,
    MPV_RENDER_PARAM_FLIP_Y = 4,
    MPV_RENDER_PARAM_DEPTH = 5,
    MPV_RENDER_PARAM_ADVANCED_CONTROL = 10,
    MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME = 12,
    MPV_RENDER_PARAM_SKIP_RENDERING = 13,
};
#define MPV_RENDER_UPDATE_FRAME 1ULL

/// Rust 那头加载好的 mpv 函数（和 player/mpv.rs 的 RenderFns 一一对应）
typedef struct {
    int (*create)(mpv_render_context **res, void *mpv, mpv_render_param *params);
    void (*set_update_callback)(mpv_render_context *ctx, void (*cb)(void *), void *ud);
    uint64_t (*update)(mpv_render_context *ctx);
    int (*render)(mpv_render_context *ctx, mpv_render_param *params);
    void (*report_swap)(mpv_render_context *ctx);
    void (*free)(mpv_render_context *ctx);
} CapRenderFns;

/// 窗口看得见 / 看不见了（被完全挡住、最小化、锁屏、显示器睡了）。在主线程上调
typedef void (*CapVisibleFn)(int visible, void *ud);

// ───────────────────────── 图层 ─────────────────────────

@interface CapGLLayer : CAOpenGLLayer {
@public
    CapRenderFns fns;
    mpv_render_context *rc;
    CGLPixelFormatObj pf;
    CGLContextObj cgl;
    dispatch_queue_t q;
    NSLock *displayLock;
    CVDisplayLinkRef link;
    atomic_bool forceRender;
    atomic_bool closing;
    int bitDepth;                 // 上下文实际是 8 还是 16（半浮点）
    // 下面三个只在 displayLock 里读写
    BOOL noBlock;                 // 这一次是补画（大小变了），不等「这一帧该显示的时刻」
    BOOL sawCanDraw;              // 这一次 display 里系统有没有来问 canDraw（图层这会儿画不画得了）
    // 统计（测试时读）
    atomic_ullong drawCount;      // 真正画了多少次
    atomic_ullong skipCount;      // 图层画不了（窗口看不见、视图藏着）、把帧从 mpv 那里收走没画的次数
}
@end

static void *cap_get_proc(void *ctx, const char *name) {
    // 和 IINA 一样从 OpenGL.framework 里按名字找函数
    CFStringRef s = CFStringCreateWithCString(kCFAllocatorDefault, name, kCFStringEncodingASCII);
    void *p = CFBundleGetFunctionPointerForName(CFBundleGetBundleWithIdentifier(CFSTR("com.apple.opengl")), s);
    CFRelease(s);
    return p;
}

@interface CapGLLayer ()
- (void)drawOnQueue;
@end
static void cap_on_mpv_update(void *ctx);
static CVReturn cap_on_display_link(CVDisplayLinkRef l, const CVTimeStamp *now, const CVTimeStamp *out, CVOptionFlags fi, CVOptionFlags *fo, void *ctx);

@implementation CapGLLayer

/// soft：不试硬件加速的渲染器，直接用软件的（只有调试版的测试开关会给 1，见 mac.rs）。
/// 成功时 err 是 0；退到软件渲染器时是 1（调用方记一句日志）
- (instancetype)initWithMpv:(void *)mpv fns:(const CapRenderFns *)f soft:(int)soft error:(int *)err {
    self = [super init];
    if (!self) return nil;
    fns = *f;
    displayLock = [NSLock new];
    q = dispatch_queue_create("app.captae.player.gl", dispatch_queue_attr_make_with_qos_class(DISPATCH_QUEUE_SERIAL, QOS_CLASS_USER_INTERACTIVE, 0));
    self.asynchronous = NO;
    self.opaque = YES;
    // 大小变了不让系统在主线程上同步重画：那样主线程要等绘制队列手里的锁，而绘制队列可能正卡在 mpv「等到这一帧该显示的时刻」里
    // （30 帧每秒的片子一等 33 毫秒），改位置的调用全堵在后面，画面就跟不上网页（实测最长错位 0.5 秒）。
    // 改成在绘制队列上补画一次（setBounds:），补画之前图层把旧内容拉伸到新大小（画面区域的宽高比不变，拉伸出来就是对的）
    self.needsDisplayOnBoundsChange = NO;
    self.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
    self.backgroundColor = CGColorGetConstantColor(kCGColorBlack);
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    self.colorspace = cs;
    CGColorSpaceRelease(cs);

    CGLPixelFormatAttribute a10[] = {
        kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,
        kCGLPFAAccelerated, kCGLPFADoubleBuffer, kCGLPFAAllowOfflineRenderers, kCGLPFASupportsAutomaticGraphicsSwitching,
        kCGLPFAColorSize, (CGLPixelFormatAttribute)64, kCGLPFAColorFloat, (CGLPixelFormatAttribute)0};
    CGLPixelFormatAttribute a8[] = {
        kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,
        kCGLPFAAccelerated, kCGLPFADoubleBuffer, kCGLPFAAllowOfflineRenderers, kCGLPFASupportsAutomaticGraphicsSwitching,
        (CGLPixelFormatAttribute)0};
    // 没有硬件加速的 OpenGL 渲染器时（虚拟机里：2026-12-18 Devin 的 macOS 虚拟机上上面两种都报 kCGLBadPixelFormat，
    // 播放器报「原生画面层没接上（错误码 -11002）」、什么都放不了）退到系统的软件渲染器（Apple Software Renderer，GL 4.1）。
    // 慢、费 CPU，但放得出来。本机实测（work/release-1.0/softgl/）：随包的 libmpv 在它上面建得了渲染上下文、画得出画面，硬解照常用 videotoolbox
    CGLPixelFormatAttribute aSoft[] = {
        kCGLPFAOpenGLProfile, (CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,
        kCGLPFARendererID, (CGLPixelFormatAttribute)kCGLRendererGenericFloatID, kCGLPFADoubleBuffer,
        (CGLPixelFormatAttribute)0};
    GLint n = 0;
    CGLError e = kCGLBadPixelFormat;
    pf = NULL;
    if (!soft) {
        e = CGLChoosePixelFormat(a10, &pf, &n);
        bitDepth = 16;
        if (e != kCGLNoError || !pf) {
            pf = NULL;
            e = CGLChoosePixelFormat(a8, &pf, &n);
            bitDepth = 8;
        }
    }
    BOOL software = NO;
    if (e != kCGLNoError || !pf) {
        CGLError hw = e;
        pf = NULL;
        e = CGLChoosePixelFormat(aSoft, &pf, &n);
        bitDepth = 8;
        software = YES;
        // 软件的也要不到：报硬件那次的错（-11002 这类，查起来是同一个原因）
        if (e != kCGLNoError || !pf) e = soft ? e : hw;
    }
    if (e != kCGLNoError || !pf) {
        if (err) *err = -1000 - (int)e;
        return nil;
    }
    e = CGLCreateContext(pf, NULL, &cgl);
    if (e != kCGLNoError || !cgl) {
        if (err) *err = -2000 - (int)e;
        return nil;
    }
    GLint one = 1;
    CGLSetParameter(cgl, kCGLCPSwapInterval, &one);
    CGLEnable(cgl, kCGLCEMPEngine);
    CGLSetCurrentContext(cgl);
    mpv_opengl_init_params gl = {.get_proc_address = cap_get_proc, .get_proc_address_ctx = NULL};
    int advanced = 1;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_API_TYPE, (void *)"opengl"},
        {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &gl},
        {MPV_RENDER_PARAM_ADVANCED_CONTROL, &advanced},
        {MPV_RENDER_PARAM_INVALID, NULL}};
    int r = fns.create(&rc, mpv, params);
    CGLSetCurrentContext(NULL);
    if (r < 0) {
        rc = NULL;
        if (err) *err = r;
        return nil;
    }
    fns.set_update_callback(rc, cap_on_mpv_update, (__bridge void *)self);

    // CVDisplayLink 从 macOS 15 起标为弃用（建议 NSView.displayLink，那个要 macOS 14），Captae 最低 12.3，照 IINA 先用它
    CVDisplayLinkCreateWithActiveCGDisplays(&link);
    if (link) {
        CVDisplayLinkSetOutputCallback(link, cap_on_display_link, (__bridge void *)self);
        CVDisplayLinkStart(link);
    }
    if (err) *err = software ? 1 : 0;
    return self;
}

static void cap_on_mpv_update(void *ctx) {
    CapGLLayer *layer = (__bridge CapGLLayer *)ctx;
    if (atomic_load(&layer->closing)) return;
    dispatch_async(layer->q, ^{ [layer drawOnQueue]; });
}

static CVReturn cap_on_display_link(CVDisplayLinkRef l, const CVTimeStamp *now, const CVTimeStamp *out, CVOptionFlags fi, CVOptionFlags *fo, void *ctx) {
    CapGLLayer *layer = (__bridge CapGLLayer *)ctx;
    if (layer->rc && !atomic_load(&layer->closing)) layer->fns.report_swap(layer->rc);
    return kCVReturnSuccess;
}

/// 在绘制队列上：让图层画一次。图层这会儿画不了（窗口看不见、视图藏着）时系统不来问 canDraw，这一帧就一直留在 mpv 手里，
/// 它会等到超时、记成掉帧；这时自己把这一帧收走、不画
- (void)drawOnQueue {
    if (atomic_load(&closing)) return;
    [displayLock lock];
    sawCanDraw = NO;
    [super display];
    BOOL saw = sawCanDraw;
    if (!saw && rc && !atomic_load(&closing)) {
        CGLSetCurrentContext(cgl);
        uint64_t flags = fns.update(rc);
        if (flags & MPV_RENDER_UPDATE_FRAME) {
            int skip = 1;
            mpv_render_param params[] = {{MPV_RENDER_PARAM_SKIP_RENDERING, &skip}, {MPV_RENDER_PARAM_INVALID, NULL}};
            fns.render(rc, params);
            atomic_fetch_add(&skipCount, 1);
        }
        CGLSetCurrentContext(NULL);
    }
    [displayLock unlock];
    // 不在主线程上 display，要自己把这次隐式事务推出去，不然要等下一轮主循环
    [CATransaction flush];
}

- (CGLPixelFormatObj)copyCGLPixelFormatForDisplayMask:(uint32_t)mask { return CGLRetainPixelFormat(pf); }
- (CGLContextObj)copyCGLContextForPixelFormat:(CGLPixelFormatObj)p { return CGLRetainContext(cgl); }

- (void)setBounds:(CGRect)b {
    BOOL changed = !CGSizeEqualToSize(b.size, self.bounds.size);
    [super setBounds:b];
    if (!changed || atomic_load(&closing)) return;
    atomic_store(&forceRender, true);   // 大小变了，没有新帧也要按新大小重画当前帧
    dispatch_async(q, ^{ [self drawOnQueue]; });
}

/// 别处（系统、主线程）直接调 display 时也走同一把锁
- (void)display {
    [displayLock lock];
    [super display];
    [displayLock unlock];
}

- (BOOL)canDrawInCGLContext:(CGLContextObj)ctx pixelFormat:(CGLPixelFormatObj)p forLayerTime:(CFTimeInterval)t displayTime:(const CVTimeStamp *)ts {
    sawCanDraw = YES;
    if (!rc || atomic_load(&closing)) return NO;
    BOOL force = atomic_exchange(&forceRender, false);
    uint64_t flags = fns.update(rc);
    BOOL frame = (flags & MPV_RENDER_UPDATE_FRAME) != 0;
    noBlock = force && !frame;
    return force || frame;
}

- (void)drawInCGLContext:(CGLContextObj)ctx pixelFormat:(CGLPixelFormatObj)p forLayerTime:(CFTimeInterval)t displayTime:(const CVTimeStamp *)ts {
    GLint fbo = 0;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &fbo);
    GLint vp[4] = {0, 0, 0, 0};
    glGetIntegerv(GL_VIEWPORT, vp);
    mpv_opengl_fbo f = {.fbo = fbo, .w = vp[2], .h = vp[3], .internal_format = 0};
    int flip = 1;
    int depth = bitDepth;
    int block = noBlock ? 0 : 1;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_OPENGL_FBO, &f},
        {MPV_RENDER_PARAM_FLIP_Y, &flip},
        {MPV_RENDER_PARAM_DEPTH, &depth},
        {MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, &block},
        {MPV_RENDER_PARAM_INVALID, NULL}};
    fns.render(rc, params);
    glFlush();
    atomic_fetch_add(&drawCount, 1);
}

/// 关掉：先摘掉更新回调、等绘制队列空、在它的 GL 上下文里释放渲染上下文。之后 mpv 才能退出
- (void)shutdown {
    atomic_store(&closing, true);
    if (link) {
        CVDisplayLinkStop(link);
        CVDisplayLinkRelease(link);
        link = NULL;
    }
    if (rc) fns.set_update_callback(rc, NULL, NULL);
    dispatch_sync(q, ^{});
    [displayLock lock];
    if (rc) {
        CGLSetCurrentContext(cgl);
        fns.free(rc);
        CGLSetCurrentContext(NULL);
        rc = NULL;
    }
    [displayLock unlock];
}

- (void)dealloc {
    if (cgl) CGLReleaseContext(cgl);
    if (pf) CGLReleasePixelFormat(pf);
}
@end

// ───────────────────────── 视图 ─────────────────────────

@interface CapVideoView : NSView
@property(nonatomic, strong) CapGLLayer *gl;
@property(nonatomic, weak) WKWebView *web;
@property(nonatomic) CapVisibleFn onVisible;
@property(nonatomic) void *onVisibleData;
@property(nonatomic) int lastVisible;
/// 全屏：钉在父视图上、跟着窗口变大小，不听网页报的位置（见 cap_player_set_rect）
@property(nonatomic) BOOL fill;
/// 说了要钉、在等窗口开始进全屏并且变了大小
@property(nonatomic) BOOL fillPending;
@property(nonatomic) int fillGen;
/// 窗口正在进全屏（willEnter 到 didEnter 之间），和开始进的那一刻父视图多大
@property(nonatomic) BOOL fsEntering;
@property(nonatomic) NSSize sizeAtWillEnter;
/// 钉着的时候窗口的底色换成黑的，这里记着原来的；keepBg = 不换（调试版量位置同步时要留着洋红）
@property(nonatomic, strong) NSColor *savedBg;
@property(nonatomic) BOOL keepBg;
@end

static void cap_pin(CapVideoView *v);

@implementation CapVideoView
- (BOOL)isOpaque { return YES; }
- (NSView *)hitTest:(NSPoint)p { return nil; }   // 鼠标都让给上面的网页
- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    if (self.window && self.layer) self.layer.contentsScale = self.window.backingScaleFactor;
}
- (void)occlusionChanged:(NSNotification *)n {
    NSWindow *w = self.window;
    if (!w) return;
    int v = (w.occlusionState & NSWindowOcclusionStateVisible) != 0 && !w.isMiniaturized;
    if (v == self.lastVisible) return;
    self.lastVisible = v;
    if (self.onVisible) self.onVisible(v, self.onVisibleData);
}
- (void)fsWillEnter:(NSNotification *)n {
    self.fsEntering = YES;
    self.sizeAtWillEnter = self.superview.bounds.size;
}
/// 父视图变了大小、窗口进完了全屏：在等的话现在钉上
- (void)parentResized:(NSNotification *)n {
    if ([n.name isEqualToString:NSWindowDidEnterFullScreenNotification]) self.fsEntering = NO;
    if (self.fillPending) cap_pin(self);
}
@end

/// 钉在整个父视图上，之后跟着窗口自己变大小；窗口的底色换成黑的。
/// 换底色是因为钉着的时候网页在整个窗口里都不画底，原生层有哪一帧没盖住（系统退出全屏的过渡一开头先把内容区缩回去，窗口还是全屏那么大），
/// 露出来的就是窗口的底色：全屏时四周本来是黑的，露黑看不出来，露浅灰是闪一下
static void cap_pin(CapVideoView *v) {
    NSView *parent = v.superview;
    if (!parent) return;
    v.fillPending = NO;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    v.fill = YES;
    v.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    v.frame = parent.bounds;
    v.hidden = NO;
    [CATransaction commit];
    NSWindow *w = v.window;
    if (w && !v.savedBg && !v.keepBg) {
        v.savedBg = w.backgroundColor ?: NSColor.windowBackgroundColor;
        w.backgroundColor = NSColor.blackColor;
    }
}

/// 网页给的是视口左上角为原点的坐标；AppKit 的视图默认左下角为原点。
/// 还要加上标题栏那一段：tao 建的窗口不管标题栏什么样式都是 fullSizeContentView，标题栏是普通样式时 WebKit 自己把网页内容往下让出标题栏的高度，
/// 网页的 y=0 不在视图顶边（Captae 主窗口是 Overlay 样式，这一段是 0）。用「视图高度 − 网页的 innerHeight」算，不用 safeAreaInsets（两种样式下它都是 32）
static NSRect cap_rect_in_parent(NSView *parent, WKWebView *web, double x, double y, double w, double h, double viewportH) {
    double top = (web && viewportH > 0) ? MAX(0, web.bounds.size.height - viewportH) : 0;
    y += top;
    if (parent.isFlipped) return NSMakeRect(x, y, w, h);
    return NSMakeRect(x, parent.bounds.size.height - y - h, w, h);
}

/// 在主线程调用。把画面视图放进 webview 的父视图里、webview 的下面，先藏着（网页报了位置才显示）。
/// 成功返回视图指针（调用方拿着，最后交给 cap_player_detach），失败返回 NULL、err 里是错误码（负的小数字是 mpv 的错误码）
void *cap_player_attach(void *wk, void *mpv, const CapRenderFns *fns, CapVisibleFn onVisible, void *ud, int soft, int *err) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSView *parent = web.superview;
    if (!parent) {
        if (err) *err = -1;
        return NULL;
    }
    CapGLLayer *layer = [[CapGLLayer alloc] initWithMpv:mpv fns:fns soft:soft error:err];
    if (!layer) return NULL;
    CapVideoView *v = [[CapVideoView alloc] initWithFrame:NSMakeRect(0, 0, 16, 9)];
    v.gl = layer;
    v.web = web;
    v.onVisible = onVisible;
    v.onVisibleData = ud;
    v.layer = layer;          // 先给图层再 wantsLayer：自己托管图层
    v.wantsLayer = YES;
    v.wantsBestResolutionOpenGLSurface = YES;
    layer.contentsScale = web.window.backingScaleFactor;
    v.hidden = YES;
    // 贴着父视图的顶边：窗口变高变矮时，它到顶边的距离不变（和网页内容一样）。父视图不是翻转坐标时默认贴着底边，
    // 窗口一变高矮、网页还没报新位置，画面就先上下跳一下（实测拖窗口边时贴底边最大错 8–9 点，贴顶边 5 点）
    v.autoresizingMask = parent.isFlipped ? NSViewNotSizable : NSViewMinYMargin;
    [parent addSubview:v positioned:NSWindowBelow relativeTo:web];
    NSWindow *win = web.window;
    v.lastVisible = win ? ((win.occlusionState & NSWindowOcclusionStateVisible) != 0 && !win.isMiniaturized) : 0;
    [NSNotificationCenter.defaultCenter addObserver:v selector:@selector(parentResized:) name:NSViewFrameDidChangeNotification object:parent];
    if (win) {
        NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
        [nc addObserver:v selector:@selector(fsWillEnter:) name:NSWindowWillEnterFullScreenNotification object:win];
        [nc addObserver:v selector:@selector(parentResized:) name:NSWindowDidEnterFullScreenNotification object:win];
        [nc addObserver:v selector:@selector(occlusionChanged:) name:NSWindowDidChangeOcclusionStateNotification object:win];
        [nc addObserver:v selector:@selector(occlusionChanged:) name:NSWindowDidMiniaturizeNotification object:win];
        [nc addObserver:v selector:@selector(occlusionChanged:) name:NSWindowDidDeminiaturizeNotification object:win];
    }
    return (__bridge_retained void *)v;
}

/// 在主线程调用。坐标是网页里的（左上角原点，CSS 像素 = 点）；宽或高不到 1 就藏起来。
/// fill 是几个标记：1 = 钉在整个父视图上（放大后的预览进了全屏），不看坐标，之后跟着窗口自己变大小（autoresizing），黑边由 mpv 画；
/// 2 = 窗口这会儿还不是全屏、正要进：等系统开始进全屏、把内容区变成全屏那么大了才钉（已经变了就马上钉；2 秒没等到也钉）。
///     不能在窗口还是原来大小、还看得见的时候钉：那样旧版式的那一块里露出来的是放大了一圈的画面。
///     也不能等到 didEnter 才钉：系统的过渡做完、把窗口亮出来的那一刻比 didEnter 早（2026-12-04 逐帧量：早 50–360 毫秒，机器越忙越早），
///     这段时间整个窗口里只有老地方的一小块画面；
/// 4 = 钉着时窗口底色不换成黑的、已经换了的换回来（页面在放开之前先发一次；调试版量位置同步时也用它留着洋红）。
/// 为什么要钉：窗口进出系统全屏时大小由系统在改，这时要是还等网页量了再报，每一步都晚一拍、边上露出窗口的底色；钉住以后和网页无关
void cap_player_set_rect(void *view, double x, double y, double w, double h, double viewportH, int fill) {
    CapVideoView *v = (__bridge CapVideoView *)view;
    NSView *parent = v.superview;
    if (!parent) return;
    if (fill & 1) {
        v.keepBg = (fill & 4) != 0;
        if (v.keepBg && v.savedBg) {
            v.window.backgroundColor = v.savedBg;
            v.savedBg = nil;
        }
        if ((fill & 2) && !v.fill) {
            // 系统已经开始把窗口弄进全屏、内容区也已经变成全屏那么大了：现在就钉（实测 willEnter 以后 4 毫秒内容区就变了，页面的这条请求再晚 2 毫秒到）
            if (v.fsEntering && !NSEqualSizes(parent.bounds.size, v.sizeAtWillEnter)) {
                cap_pin(v);
                return;
            }
            if (v.fillPending) return;
            v.fillPending = YES;
            int gen = ++v.fillGen;
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(2.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
                if (v.fillPending && v.fillGen == gen) cap_pin(v);
            });
            return;
        }
        cap_pin(v);
        return;
    }
    v.fillPending = NO;
    v.fillGen++;
    if (v.savedBg) {
        v.window.backgroundColor = v.savedBg;
        v.savedBg = nil;
    }
    [CATransaction begin];
    [CATransaction setDisableActions:YES];   // 不要隐式动画，不然会慢慢滑过去
    if (v.fill) {
        v.fill = NO;
        v.autoresizingMask = parent.isFlipped ? NSViewNotSizable : NSViewMinYMargin;
    }
    if (w < 1 || h < 1) {
        v.hidden = YES;
    } else {
        v.frame = cap_rect_in_parent(parent, v.web, x, y, w, h, viewportH);
        v.hidden = NO;
    }
    [CATransaction commit];
}

/// 窗口现在看不看得见（1 / 0）
int cap_player_visible(void *view) {
    CapVideoView *v = (__bridge CapVideoView *)view;
    return v.lastVisible;
}

/// out：画了多少次、图层画不了时收走没画的次数、颜色缓冲是 8 还是 16 位、视图藏没藏着、视图的 x y 宽 高（父视图坐标，左下角原点）
void cap_player_stats(void *view, double *out) {
    CapVideoView *v = (__bridge CapVideoView *)view;
    out[0] = (double)atomic_load(&v.gl->drawCount);
    out[1] = (double)atomic_load(&v.gl->skipCount);
    out[2] = v.gl->bitDepth;
    out[3] = v.hidden ? 1 : 0;
    out[4] = v.frame.origin.x;
    out[5] = v.frame.origin.y;
    out[6] = v.frame.size.width;
    out[7] = v.frame.size.height;
}

/// 在主线程调用。之后这个指针不能再用
void cap_player_detach(void *view) {
    CapVideoView *v = (__bridge_transfer CapVideoView *)view;
    [NSNotificationCenter.defaultCenter removeObserver:v];
    v.onVisible = NULL;
    [v.gl shutdown];
    [v removeFromSuperview];
}

/// 读 / 改 WKWebView 的 drawsBackground（私有的 KVC 键，wry 用的是同一个）。set < 0 只读。返回改之前的值（1 画背景，0 不画，-1 读不到）。
/// 主窗口在 tauri.conf.json 里配了背景色，wry 0.57 建 webview 时就把它关了；原生画面层靠这个才透得上来，所以启动时核对一次（player/mod.rs）
int cap_webview_draws_background(void *wk, int set) {
    WKWebView *web = (__bridge WKWebView *)wk;
    int before = -1;
    @try {
        id v = [web valueForKey:@"drawsBackground"];
        if ([v respondsToSelector:@selector(boolValue)]) before = [v boolValue] ? 1 : 0;
        if (set >= 0) [web setValue:@(set != 0) forKey:@"drawsBackground"];
    } @catch (NSException *e) {
        before = -1;
    }
    return before;
}

/// 播放期间向系统声明「正在做用户要的事」：系统不会因为没人动鼠标就睡下去，这个进程也不会被 App Nap 降速（窗口被挡住时放声音）。
/// display != 0：连显示器也不让熄（正在放视频、窗口看得见时）；看长片时没人碰电脑，不声明的话十分钟就熄屏了。
/// mpv 自己的 cocoa 部分会做这件事，我们没编那部分（只用渲染接口），所以由这里做。返回的东西交给 cap_activity_end
void *cap_activity_begin(int display) {
    NSActivityOptions o = NSActivityUserInitiated;
    if (display) o |= NSActivityIdleDisplaySleepDisabled;
    id t = [NSProcessInfo.processInfo beginActivityWithOptions:o reason:@"Captae is playing media"];
    return (__bridge_retained void *)t;
}

void cap_activity_end(void *token) {
    if (!token) return;
    id t = (__bridge_transfer id)token;
    [NSProcessInfo.processInfo endActivity:t];
}

// ───────────────────────── 主窗口进出全屏 ─────────────────────────

/// 主窗口的全屏状态变了：0 平常的窗口，1 正在进全屏，2 全屏，3 正在退出。在主线程上调
typedef void (*CapFsFn)(int state);

@interface CapFsWatcher : NSObject
@property(nonatomic) CapFsFn fn;
@end
@implementation CapFsWatcher
- (void)willEnter:(NSNotification *)n { if (self.fn) self.fn(1); }
- (void)didEnter:(NSNotification *)n { if (self.fn) self.fn(2); }
- (void)willExit:(NSNotification *)n { if (self.fn) self.fn(3); }
- (void)didExit:(NSNotification *)n { if (self.fn) self.fn(0); }
@end

/// 在主线程调用，启动时一次：听主窗口进出全屏（不管是页面让它进的，还是用户点了绿色按钮、菜单里的「进入全屏幕」）。
/// 返回现在的状态（0 或 2）
int cap_fs_observe(void *wk, CapFsFn fn) {
    static CapFsWatcher *watcher;
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    if (!w) return 0;
    if (!watcher) {
        watcher = [CapFsWatcher new];
        NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
        [nc addObserver:watcher selector:@selector(willEnter:) name:NSWindowWillEnterFullScreenNotification object:w];
        [nc addObserver:watcher selector:@selector(didEnter:) name:NSWindowDidEnterFullScreenNotification object:w];
        [nc addObserver:watcher selector:@selector(willExit:) name:NSWindowWillExitFullScreenNotification object:w];
        [nc addObserver:watcher selector:@selector(didExit:) name:NSWindowDidExitFullScreenNotification object:w];
    }
    watcher.fn = fn;
    return (w.styleMask & NSWindowStyleMaskFullScreen) ? 2 : 0;
}

// ───────────────────────── 菜单栏的「撤销 / 重做」（src/menu.rs） ─────────────────────────

/// 这个 webview 所在的窗口是不是应用现在的键窗口（用户正在里面打字的那个）。在主线程调用
int cap_window_is_key(void *wk) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    return (w && NSApp.keyWindow == w) ? 1 : 0;
}

/// 照系统「撤销 / 重做」菜单项的老办法做：把 undo: / redo: 发给第一响应者（输入框、登录窗口里的网页自己撤销文字）。在主线程调用
void cap_send_undo(int redo) {
    [NSApp sendAction:(redo ? @selector(redo:) : @selector(undo:)) to:nil from:nil];
}

// ───────────────────────── 下面几个只在调试版里调（别人正用着的电脑上验证画面，docs/DESIGN.md 第 11 节） ─────────────────────────

/// 窗口显示出来但不抢焦点：tao 在应用启动完成时固定调 -[NSApplication activateIgnoringOtherApps:]，Tauri 没把它的开关露出来，
/// 这里把这两个方法换成空的（S1 验证时的办法）。要在应用启动之前调
static void cap_noop_activate(id self, SEL _cmd, BOOL flag) {}
static void cap_noop_activate0(id self, SEL _cmd) {}
void cap_debug_block_activation(void) {
    Method m = class_getInstanceMethod([NSApplication class], @selector(activateIgnoringOtherApps:));
    if (m) method_setImplementation(m, (IMP)cap_noop_activate);
    Method m2 = class_getInstanceMethod([NSApplication class], NSSelectorFromString(@"activate"));
    if (m2) method_setImplementation(m2, (IMP)cap_noop_activate0);
}

/// 台前调度开着时，没激活的应用的窗口会被收进侧边条：让窗口留在桌面上。返回窗口号（按窗口取画面用）
long cap_debug_window_setup(void *wk) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    if (!w) return 0;
    if (@available(macOS 13.0, *)) w.collectionBehavior = w.collectionBehavior | NSWindowCollectionBehaviorCanJoinAllApplications;
    return (long)w.windowNumber;
}

/// 改窗口内容区的大小，左上角不动、不带动画（一步步调它就是在模拟拖窗口边）
void cap_debug_window_resize(void *wk, double w, double h) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *nw = web.window;
    if (!nw) return;
    NSRect f = nw.frame;
    NSRect c = [nw contentRectForFrameRect:f];
    double dw = w - c.size.width, dh = h - c.size.height;
    f.size.width += dw;
    f.size.height += dh;
    f.origin.y -= dh;
    [nw setFrame:f display:YES animate:NO];
}

/// 合成一次鼠标事件直接交给 webview（不经过系统，不动真的鼠标指针，不激活窗口）。kind：0 按下，1 抬起，2 移动（没按着），3 拖动（按着移动）。
/// 坐标是网页里的（左上角原点）。用来验证「控制条浮在画面上能点」、悬停时的样子、拖进度条和时间轴上的段：
/// 事件走的是 webview 自己的命中和分发，原生画面层在它下面
void cap_debug_mouse(void *wk, int kind, double x, double y) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    if (!w) return;
    NSPoint inView = web.isFlipped ? NSMakePoint(x, y) : NSMakePoint(x, web.bounds.size.height - y);
    NSPoint inWin = [web convertPoint:inView toView:nil];
    NSEventType ty = kind == 0 ? NSEventTypeLeftMouseDown : kind == 1 ? NSEventTypeLeftMouseUp : kind == 2 ? NSEventTypeMouseMoved : NSEventTypeLeftMouseDragged;
    NSEvent *e = [NSEvent mouseEventWithType:ty location:inWin modifierFlags:0
                                   timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil eventNumber:0
                                  clickCount:(kind == 2 ? 0 : 1) pressure:((kind == 0 || kind == 3) ? 1 : 0)];
    if (kind == 0) [web mouseDown:e];
    else if (kind == 1) [web mouseUp:e];
    else if (kind == 2) [web mouseMoved:e];
    else [web mouseDragged:e];
}

/// 这个点（网页坐标）上最上面的原生视图是哪个类，用来确认鼠标归网页
void cap_debug_hit_class(void *wk, double x, double y, char *buf, size_t n) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSView *parent = web.superview;
    NSPoint p = parent.isFlipped ? NSMakePoint(x, y) : NSMakePoint(x, parent.bounds.size.height - y);
    NSView *hit = [parent hitTest:[parent convertPoint:p toView:parent.superview]];
    strlcpy(buf, hit ? NSStringFromClass(hit.class).UTF8String : "nil", n);
}

/// 菜单栏里的菜单项真的发出了动作（不管是点的还是快捷键触发的）就记一笔：验证「⌘Z 有没有被系统菜单的撤销抢走」用
static atomic_int cap_menu_actions;
static char cap_menu_last[96];
/// 往测试窗口自己发一次按键（按下再抬起），不经过系统、不动真键盘。合成的 DOM 事件不经过菜单，说明不了「菜单会不会抢走 ⌘Z」，所以要有这个。
///
/// 真按键的路（Apple《Cocoa Event Handling Guide》的「Handling Key Equivalents」）：带 ⌘ 的按下，NSApplication 先问键窗口里的视图
/// （performKeyEquivalent:，WKWebView 在这一步把按键交给页面），没人要才问菜单栏；页面没拦的，WebKit 把同一个事件再发一遍，这一遍才走到菜单栏。
/// 难处：测试窗口不激活（别人正用着电脑），应用没激活时系统里没有键窗口，NSApplication 会跳过第一步直接问菜单栏、菜单发的动作也找不到第一响应者，
/// 和用户真的在用时不是一回事（实测过：把事件放进队列让它自己分发，页面一次 ⌘Z 都收不到）。所以带 ⌘ 的按键这里替它走第一步：
/// 1. 直接问 webview 要不要（[webview performKeyEquivalent:]，真的键窗口里轮到的就是它）；它不要，再问菜单栏；都不要，当普通按键发给窗口。
/// 2. 发按键后的一秒里 -[NSApplication keyWindow] / mainWindow 回答测试窗口：WebKit 再发的那一遍走 NSApplication 原来的路到菜单栏，
///    菜单发的动作（undo:）靠这个找到 webview（输入框里的 ⌘Z 就是这么撤销文字的）。
/// 不带 ⌘ 的按键放进本进程自己的事件队列，照普通按键分发（它本来就不经过菜单）。都不激活应用、不抢用户的键盘焦点。
/// keyCode 是 macOS 的虚拟键码（Z = 6）；flags：1 = ⌘，2 = ⇧，4 = 不发按键、直接点菜单栏里快捷键是这个的那一项。chars / raw 照真键盘的给法：按着 ⌘ 时 chars 是小写，raw（不算修饰键的那个字）带上 ⇧ 的大小写
static __weak NSWindow *cap_fake_key_window;
/// 最近一次带 ⌘ 的按键：1 webview 要了（交给页面）；2 webview 不要，菜单栏要了；3 都没要；5 直接点的菜单项；6 要点的菜单项没找到
static atomic_int cap_key_path;
/// 我们发的按键被 WebKit 再发了几遍（页面没拦）
static atomic_int cap_key_resent;
static double cap_key_ts;
void cap_debug_key(void *wk, int keyCode, const char *chars, const char *raw, int flags) {
    // 用块来听、来换，不另写一个类：这一段只有调试版调得到，正式版链接时连同这个函数一起去掉
    static id spy;
    if (!spy) {
        spy = [NSNotificationCenter.defaultCenter addObserverForName:NSMenuDidSendActionNotification object:nil queue:nil usingBlock:^(NSNotification *n) {
            NSMenuItem *it = n.userInfo[@"MenuItem"];
            atomic_fetch_add(&cap_menu_actions, 1);
            strlcpy(cap_menu_last, (it.action ? NSStringFromSelector(it.action).UTF8String : "?"), sizeof(cap_menu_last));
        }];
        for (NSString *name in @[@"keyWindow", @"mainWindow"]) {
            Method m = class_getInstanceMethod([NSApplication class], NSSelectorFromString(name));
            if (!m) continue;
            NSWindow *(*orig)(id, SEL) = (NSWindow *(*)(id, SEL))method_getImplementation(m);
            SEL sel = NSSelectorFromString(name);
            method_setImplementation(m, imp_implementationWithBlock(^NSWindow *(id me) {
                NSWindow *fake = cap_fake_key_window;
                return fake ?: orig(me, sel);
            }));
        }
        // 数一数 WebKit 把我们的按键再发了几遍（它调的是应用对象的 sendEvent:；tao 自己有一个子类）
        Method sm = class_getInstanceMethod(object_getClass(NSApp), @selector(sendEvent:));
        if (sm) {
            void (*orig)(id, SEL, NSEvent *) = (void (*)(id, SEL, NSEvent *))method_getImplementation(sm);
            method_setImplementation(sm, imp_implementationWithBlock(^(id me, NSEvent *e) {
                if (e.type == NSEventTypeKeyDown && cap_key_ts != 0 && e.timestamp == cap_key_ts) atomic_fetch_add(&cap_key_resent, 1);
                orig(me, @selector(sendEvent:), e);
            }));
        }
    }
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    if (!w) return;
    if (w.firstResponder != web) [w makeFirstResponder:web];
    cap_fake_key_window = w;
    atomic_store(&cap_key_path, 0);
    NSEventModifierFlags mods = 0;
    if (flags & 1) mods |= NSEventModifierFlagCommand;
    if (flags & 2) mods |= NSEventModifierFlagShift;
    NSString *c = [NSString stringWithUTF8String:chars ?: ""];
    NSString *r = [NSString stringWithUTF8String:raw ?: ""];
    NSTimeInterval t = NSProcessInfo.processInfo.systemUptime;
    NSEvent *down = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:mods timestamp:t
                                 windowNumber:w.windowNumber context:nil characters:c charactersIgnoringModifiers:r isARepeat:NO keyCode:(unsigned short)keyCode];
    NSEvent *up = [NSEvent keyEventWithType:NSEventTypeKeyUp location:NSZeroPoint modifierFlags:mods timestamp:t + 0.03
                               windowNumber:w.windowNumber context:nil characters:c charactersIgnoringModifiers:r isARepeat:NO keyCode:(unsigned short)keyCode];
    if (!down || !up) return;
    if (flags & 4) {
        // 不发按键，直接「点」菜单栏里快捷键是这个的那一项（和用户用鼠标点、或者菜单认了快捷键以后做的是同一件事）。
        // 合成的 ⇧⌘Z 菜单栏认不出来（实测；真键盘没这个问题），「重做」那一项就靠这个来验
        NSEventModifierFlags want = mods & (NSEventModifierFlagCommand | NSEventModifierFlagShift | NSEventModifierFlagOption | NSEventModifierFlagControl);
        for (NSMenuItem *top in NSApp.mainMenu.itemArray) {
            NSMenu *sub = top.submenu;
            for (NSInteger i = 0; i < sub.numberOfItems; i++) {
                NSMenuItem *it = [sub itemAtIndex:i];
                if ([it.keyEquivalent caseInsensitiveCompare:r] == NSOrderedSame && it.keyEquivalentModifierMask == want) {
                    atomic_store(&cap_key_path, 5);
                    [sub performActionForItemAtIndex:i];
                    goto done;
                }
            }
        }
        atomic_store(&cap_key_path, 6);   // 菜单栏里没有这个快捷键
    } else if (mods & NSEventModifierFlagCommand) {
        cap_key_ts = down.timestamp;
        if ([web performKeyEquivalent:down]) atomic_store(&cap_key_path, 1);
        else if ([NSApp.mainMenu performKeyEquivalent:down]) atomic_store(&cap_key_path, 2);
        else {
            atomic_store(&cap_key_path, 3);
            [w sendEvent:down];
        }
        [w sendEvent:up];
    } else {
        [NSApp postEvent:down atStart:NO];
        [NSApp postEvent:up atStart:NO];
    }
done:;
    // 页面处理按键是异步的（WebKit 要问一圈网页进程，没拦的再发一遍给菜单）：留一秒再把键窗口还回去
    static int gen;
    int mine = ++gen;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(1.0 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        if (mine == gen) cap_fake_key_window = nil;   // 这一秒里又发了一次按键的话，由后面那一次来还
    });
}

/// out：菜单项发过几次动作、测试窗口是不是键窗口、焦点是不是在 webview 上、应用是不是激活着；last 里是最近一次菜单动作的名字
void cap_debug_key_stat(void *wk, double *out, char *last, size_t n) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    out[0] = atomic_load(&cap_menu_actions);
    out[1] = (NSApp.keyWindow == w) ? 1 : 0;
    out[2] = (w.firstResponder == web) ? 1 : 0;
    out[3] = NSApp.isActive ? 1 : 0;
    out[4] = atomic_load(&cap_key_path);
    out[5] = atomic_load(&cap_key_resent);
    strlcpy(last, cap_menu_last, n);
}

/// out：是不是全屏、在不在当前的桌面（空间）上、看不看得见、窗口的 x y 宽 高（屏幕坐标，左下角原点）、所在屏幕的宽 高、屏幕的缩放、内容区的宽 高
void cap_debug_window_info(void *wk, double *out) {
    WKWebView *web = (__bridge WKWebView *)wk;
    NSWindow *w = web.window;
    if (!w) return;
    out[0] = (w.styleMask & NSWindowStyleMaskFullScreen) ? 1 : 0;
    out[1] = w.isOnActiveSpace ? 1 : 0;
    out[2] = (w.occlusionState & NSWindowOcclusionStateVisible) ? 1 : 0;
    out[3] = w.frame.origin.x;
    out[4] = w.frame.origin.y;
    out[5] = w.frame.size.width;
    out[6] = w.frame.size.height;
    out[7] = w.screen.frame.size.width;
    out[8] = w.screen.frame.size.height;
    out[9] = w.backingScaleFactor;
    out[10] = w.contentView.bounds.size.width;
    out[11] = w.contentView.bounds.size.height;
}
