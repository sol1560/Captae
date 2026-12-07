// 加入 Apple Music 用到的几个系统接口（macOS），Rust 那头在 music_mac.rs。做法见 docs/DESIGN.md 6.4「系统接口」。
//   - ShazamKit 认一段声音：读 WAV（44.1kHz 单声道 float32，核心库用 ffmpeg 切好），逐段 append 进 SHSignatureGenerator，SHSession 的 delegate 认。
//     从整个文件生成签名的那条路（SHSignatureGenerator signatureFromAsset）签名太长，一律报 201，不用（S1）。
//   - 查控制「音乐」的权限（AEDeterminePermissionToAutomateTarget）：不弹窗地查；没问过时也可以弹窗问，会一直等到用户点。
//   - 在后台打开「音乐」（NSWorkspace，activates = NO，不抢到前面），等它能接 Apple 事件。
// 这几个函数都会等（联网认歌、等用户点系统窗口、等「音乐」起来），只从后台线程调，不在主线程上调。
// 返回的字符串都是 malloc 的，Rust 那头用 free 释放。

#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <CoreServices/CoreServices.h>
#import <Foundation/Foundation.h>
#import <ShazamKit/ShazamKit.h>

static NSString *const kMusicID = @"com.apple.Music";

static char *dup_str(NSString *s) {
    return s ? strdup(s.UTF8String) : NULL;
}

// ───────────────────────── ShazamKit ─────────────────────────

@interface CapShazamWaiter : NSObject <SHSessionDelegate>
@property(strong) SHMatch *match;
@property(strong) NSError *error;
@property(strong) dispatch_semaphore_t sem;
@end

@implementation CapShazamWaiter
- (void)session:(SHSession *)session didFindMatch:(SHMatch *)match {
    self.match = match;
    dispatch_semaphore_signal(self.sem);
}
- (void)session:(SHSession *)session didNotFindMatchForSignature:(SHSignature *)signature error:(NSError *)error {
    self.error = error;
    dispatch_semaphore_signal(self.sem);
}
@end

/// 认一段声音。认出来：返回 JSON（字段和核心库 music::host::ShazamHit 一样）；没认出来：返回 NULL、*err 也是 NULL；
/// ShazamKit 或读文件出错：返回 NULL，*err 是说明（带错误码，比如 202：没开通 ShazamKit 的标识、偶尔的网络问题）
char *cap_shazam_match(const char *wav, double timeout_secs, char **err) {
    *err = NULL;
    @autoreleasepool {
        NSError *e = nil;
        AVAudioFile *f = [[AVAudioFile alloc] initForReading:[NSURL fileURLWithPath:@(wav)] error:&e];
        if (!f) {
            *err = dup_str([NSString stringWithFormat:@"读不了这段声音（%@ %ld）：%@", e.domain, (long)e.code, e.localizedDescription]);
            return NULL;
        }
        AVAudioFormat *fmt = f.processingFormat;
        SHSignatureGenerator *gen = [[SHSignatureGenerator alloc] init];
        const AVAudioFrameCount chunk = 8192;
        while (f.framePosition < f.length) {
            AVAudioPCMBuffer *buf = [[AVAudioPCMBuffer alloc] initWithPCMFormat:fmt frameCapacity:chunk];
            if (![f readIntoBuffer:buf frameCount:chunk error:&e]) {
                *err = dup_str([NSString stringWithFormat:@"读不了这段声音（%@ %ld）：%@", e.domain, (long)e.code, e.localizedDescription]);
                return NULL;
            }
            if (buf.frameLength == 0) break;
            if (![gen appendBuffer:buf atTime:nil error:&e]) {
                *err = dup_str([NSString stringWithFormat:@"ShazamKit 生成签名出错（%@ %ld）：%@", e.domain, (long)e.code, e.localizedDescription]);
                return NULL;
            }
        }
        SHSignature *sig = [gen signature];
        CapShazamWaiter *w = [[CapShazamWaiter alloc] init];
        w.sem = dispatch_semaphore_create(0);
        SHSession *session = [[SHSession alloc] init];
        // delegate 是弱引用：w 和 session 都留在这个函数里，等到有结果
        session.delegate = w;
        [session matchSignature:sig];
        long r = dispatch_semaphore_wait(w.sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(timeout_secs * NSEC_PER_SEC)));
        session.delegate = nil;
        if (r != 0) {
            *err = dup_str([NSString stringWithFormat:@"ShazamKit %.0f 秒没有回应", timeout_secs]);
            return NULL;
        }
        SHMatchedMediaItem *it = w.match.mediaItems.firstObject;
        if (!it) {
            if (w.error) {
                *err = dup_str([NSString stringWithFormat:@"ShazamKit 出错（%@ %ld）：%@", w.error.domain, (long)w.error.code, w.error.localizedDescription]);
            }
            return NULL;
        }
        NSMutableDictionary *o = [NSMutableDictionary dictionary];
        o[@"title"] = it.title ?: @"";
        o[@"artist"] = it.artist ?: @"";
        if (it.appleMusicID) o[@"appleMusicId"] = it.appleMusicID;
        if (it.isrc) o[@"isrc"] = it.isrc;
        if (it.artworkURL) o[@"artworkUrl"] = it.artworkURL.absoluteString;
        o[@"genres"] = it.genres ?: @[];
        o[@"explicit"] = @(it.explicitContent);
        o[@"matchOffset"] = @(it.matchOffset);
        NSData *d = [NSJSONSerialization dataWithJSONObject:o options:0 error:&e];
        if (!d) {
            *err = dup_str(@"ShazamKit 的结果转不成 JSON");
            return NULL;
        }
        return dup_str([[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding]);
    }
}

// ───────────────────────── 控制「音乐」的权限 ─────────────────────────

/// 0 已允许；-1743 没允许；-1744 还没问过；-600 「音乐」没开（查不了）。ask 为真时没问过就弹系统窗口问，一直等到用户点
int cap_music_permission(int ask) {
    AEAddressDesc addr;
    const char *bid = kMusicID.UTF8String;
    if (AECreateDesc(typeApplicationBundleID, bid, strlen(bid), &addr) != noErr) return -1;
    OSStatus st = AEDeterminePermissionToAutomateTarget(&addr, typeWildCard, typeWildCard, ask != 0);
    AEDisposeDesc(&addr);
    return (int)st;
}

int cap_music_running(void) {
    @autoreleasepool {
        return [NSRunningApplication runningApplicationsWithBundleIdentifier:kMusicID].count > 0;
    }
}

/// 在后台打开「音乐」（不抢到前面、不进「最近使用」），等它能接 Apple 事件（查权限不再是 -600）。
/// 返回 0 好了；1 这台 Mac 上找不到「音乐」；2 等了 timeout_secs 秒还没好；3 打不开（*detail 是系统的说明）。给人看的说法在 Rust 那头
int cap_music_launch(double timeout_secs, char **detail) {
    *detail = NULL;
    @autoreleasepool {
        NSDate *until = [NSDate dateWithTimeIntervalSinceNow:timeout_secs];
        if (!cap_music_running()) {
            NSURL *url = [[NSWorkspace sharedWorkspace] URLForApplicationWithBundleIdentifier:kMusicID];
            if (!url) return 1;
            NSWorkspaceOpenConfiguration *cfg = [NSWorkspaceOpenConfiguration configuration];
            cfg.activates = NO;
            cfg.addsToRecentItems = NO;
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            __block NSString *launchErr = nil;
            [[NSWorkspace sharedWorkspace] openApplicationAtURL:url
                                                  configuration:cfg
                                              completionHandler:^(NSRunningApplication *app, NSError *error) {
                                                if (error) launchErr = [error.localizedDescription copy];
                                                dispatch_semaphore_signal(sem);
                                              }];
            if (dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(timeout_secs * NSEC_PER_SEC))) != 0) return 2;
            if (launchErr) {
                *detail = dup_str(launchErr);
                return 3;
            }
        }
        // 刚起来时还接不了 Apple 事件（查权限是 -600）：等到能接
        while (cap_music_permission(0) == procNotFound) {
            if ([until timeIntervalSinceNow] < 0) return 2;
            [NSThread sleepForTimeInterval:0.1];
        }
        return 0;
    }
}

/// 「音乐」偏好里的媒体文件夹（media-folder-url，file:// 开头的网址）；没打开过「音乐」时没有，返回 NULL
char *cap_music_media_folder(void) {
    @autoreleasepool {
        CFPropertyListRef v = CFPreferencesCopyAppValue(CFSTR("media-folder-url"), (__bridge CFStringRef)kMusicID);
        if (!v) return NULL;
        NSString *s = nil;
        id o = CFBridgingRelease(v);
        if ([o isKindOfClass:[NSString class]]) s = o;
        else if ([o isKindOfClass:[NSURL class]]) s = [(NSURL *)o absoluteString];
        return dup_str(s);
    }
}
