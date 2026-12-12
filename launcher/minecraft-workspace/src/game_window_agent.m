#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <objc/runtime.h>
#include <libproc.h>
#include <limits.h>
#include <notify.h>
#include <errno.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#include "live_pane.h"
#include "shortcut_keys.h"
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#include "game_gl_preview.h"
#pragma clang diagnostic pop

typedef struct {
    int phase;
    unsigned long long token;
    int pid;
    unsigned long long revision;
} MWPreviewRequest;

static BOOL gameArea(const char *path, CGWindowID overview, double topInset,
                     NSRect *result, NSInteger *level, BOOL *fullScreen,
                     MWPreviewRequest *preview) {
    FILE *stream = fopen(path, "r");
    if (!stream) {
        return NO;
    }
    unsigned int windowID;
    int visible, hostFullScreen = 0;
    double x, y, width, height;
    long windowLevel;
    MWPreviewRequest request = {0};
    int fields = fscanf(stream, "%u %d %lf %lf %lf %lf %ld %d",
        &windowID, &visible, &x, &y, &width, &height, &windowLevel, &hostFullScreen);
    if (fields < 7 || windowID != overview || !visible) {
        fclose(stream);
        return NO;
    }

    *result = NSMakeRect(x + 1, y + 1, width - 2, height - topInset - 1);
    *level = windowLevel;
    *fullScreen = hostFullScreen != 0;
    if (preview) {
        while (fscanf(stream, "%d %llu %d %llu", &request.phase, &request.token,
                &request.pid, &request.revision) == 4) {
            if (request.pid == getpid() && request.phase >= MWLivePanePrewarm && request.phase <= MWLivePaneResume) {
                *preview = request;
                break;
            }
        }
    }
    fclose(stream);
    // AeroSpace parks hidden workspaces just off-screen. Ignore those slivers.
    for (NSScreen *screen in NSScreen.screens) {
        NSRect visible = NSIntersectionRect(*result, screen.frame);
        if (visible.size.width > 64 && visible.size.height > 64) {
            return YES;
        }
    }
    return NO;
}

static NSWindowCollectionBehavior windowedPaneBehavior(NSWindowCollectionBehavior behavior) {
    behavior &= ~(NSWindowCollectionBehaviorFullScreenPrimary | NSWindowCollectionBehaviorFullScreenAuxiliary |
                  NSWindowCollectionBehaviorFullScreenAllowsTiling);
    return behavior | NSWindowCollectionBehaviorFullScreenNone | NSWindowCollectionBehaviorFullScreenDisallowsTiling;
}

static NSWindowCollectionBehavior fullScreenPaneBehavior(NSWindowCollectionBehavior behavior) {
    behavior &= ~(NSWindowCollectionBehaviorFullScreenNone | NSWindowCollectionBehaviorFullScreenPrimary |
        NSWindowCollectionBehaviorFullScreenAllowsTiling | NSWindowCollectionBehaviorCanJoinAllSpaces);
    behavior |= NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorFullScreenDisallowsTiling |
        NSWindowCollectionBehaviorMoveToActiveSpace;
    if (@available(macOS 13, *)) {
        behavior &= ~(NSWindowCollectionBehaviorPrimary | NSWindowCollectionBehaviorAuxiliary);
        behavior |= NSWindowCollectionBehaviorCanJoinAllApplications;
    }
    return behavior;
}

static BOOL isMinecraftTitle(NSString *title) {
    return [title localizedCaseInsensitiveContainsString:@"Minecraft"];
}

static char savedAlphaKey;
static char paneAccessibilityKey;
static char originalBehaviorKey;
static char parkingPaneKey;
static char managedPaneStyleKey;
static char paletteMouseEventsKey;
static void (^prepareStartupSpace)(NSWindow *);
static BOOL suppressStartupWindow = YES;

static void markPaneAccessibility(NSWindow *window) {
    objc_setAssociatedObject(window, &paneAccessibilityKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    // The launcher owns this pane's placement, including across workspaces.
    window.accessibilitySubrole = NSAccessibilityUnknownSubrole;
}

static void concealWindow(NSWindow *window) {
    if (!objc_getAssociatedObject(window, &savedAlphaKey)) {
        objc_setAssociatedObject(window, &savedAlphaKey, @(window.alphaValue), OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    window.alphaValue = 0;
}

static void concealStartupWindow(NSWindow *window) {
    if (suppressStartupWindow && window && ![window isKindOfClass:NSPanel.class]) {
        // Legacy LWJGL orders the window before setting its title. Make it
        // transparent at creation, but let it order in and attach its renderer.
        concealWindow(window);
        markPaneAccessibility(window);
        if (NSApp.activationPolicy == NSApplicationActivationPolicyRegular) {
            [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        }
        if (prepareStartupSpace) {
            prepareStartupSpace(window);
        }
    }
}

@interface NSWindow (MWStartup)
- (instancetype)initMWWithContentRect:(NSRect)rect styleMask:(NSWindowStyleMask)style
                               backing:(NSBackingStoreType)backing defer:(BOOL)defer;
- (instancetype)initMWWithContentRect:(NSRect)rect styleMask:(NSWindowStyleMask)style
                               backing:(NSBackingStoreType)backing defer:(BOOL)defer screen:(NSScreen *)screen;
- (void)mw_makeKeyAndOrderFront:(id)sender;
- (void)mw_toggleFullScreen:(id)sender;
- (void)mw_setStyleMask:(NSWindowStyleMask)style;
- (NSRect)mw_constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen;
@end

@implementation NSWindow (MWStartup)
- (instancetype)initMWWithContentRect:(NSRect)rect styleMask:(NSWindowStyleMask)style
                               backing:(NSBackingStoreType)backing defer:(BOOL)defer {
    self = [self initMWWithContentRect:rect styleMask:style backing:backing defer:defer];
    concealStartupWindow(self);
    return self;
}

- (instancetype)initMWWithContentRect:(NSRect)rect styleMask:(NSWindowStyleMask)style
                               backing:(NSBackingStoreType)backing defer:(BOOL)defer screen:(NSScreen *)screen {
    self = [self initMWWithContentRect:rect styleMask:style backing:backing defer:defer screen:screen];
    concealStartupWindow(self);
    return self;
}

- (void)mw_makeKeyAndOrderFront:(id)sender {
    if (objc_getAssociatedObject(self, &paneAccessibilityKey) ||
        (![self isKindOfClass:NSPanel.class] && isMinecraftTitle(self.title))) {
        markPaneAccessibility(self);
    }
    if (objc_getAssociatedObject(self, &paletteMouseEventsKey)) {
        return;
    }
    if (suppressStartupWindow && objc_getAssociatedObject(self, &savedAlphaKey)) {
        // SDL replaces collectionBehavior after constructing the window.
        // Reapply the host's Space policy before SDL shows it.
        prepareStartupSpace(self);
        // Allow drawable initialization without stealing focus from the launcher.
        [self orderFront:sender];
    } else {
        [self mw_makeKeyAndOrderFront:sender];
    }
}

- (void)mw_toggleFullScreen:(id)sender {
    // Only the launcher owns a fullscreen Space. A renderer can request one
    // while the game is still hidden and waiting for its first drawable.
    if (!(self.styleMask & NSWindowStyleMaskFullScreen) &&
        (objc_getAssociatedObject(self, &managedPaneStyleKey) ||
         (suppressStartupWindow && objc_getAssociatedObject(self, &savedAlphaKey)))) {
        return;
    }
    [self mw_toggleFullScreen:sender];
}

- (void)mw_setStyleMask:(NSWindowStyleMask)style {
    if ((style & NSWindowStyleMaskResizable) && objc_getAssociatedObject(self, &managedPaneStyleKey)) {
        style &= ~NSWindowStyleMaskResizable;
        if (style == self.styleMask) {
            return;
        }
    }
    [self mw_setStyleMask:style];
}

- (NSRect)mw_constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    NSValue *parkingFrame = objc_getAssociatedObject(self, &parkingPaneKey);
    if (parkingFrame && NSEqualRects(frame, parkingFrame.rectValue)) {
        return frame;
    }
    return [self mw_constrainFrameRect:frame toScreen:screen];
}
@end

static void restoreWindowOpacity(NSWindow *window) {
    NSNumber *alpha = objc_getAssociatedObject(window, &savedAlphaKey);
    if (alpha) {
        window.alphaValue = alpha.doubleValue;
        objc_setAssociatedObject(window, &savedAlphaKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
}

static void setPaneUnderPalette(NSWindow *window, BOOL underPalette) {
    NSNumber *savedMouseEvents = objc_getAssociatedObject(window, &paletteMouseEventsKey);
    if (underPalette) {
        if (!savedMouseEvents) {
            objc_setAssociatedObject(window, &paletteMouseEventsKey, @(window.ignoresMouseEvents),
                OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
        if (!window.ignoresMouseEvents) {
            window.ignoresMouseEvents = YES;
        }
    } else if (savedMouseEvents) {
        window.ignoresMouseEvents = savedMouseEvents.boolValue;
        objc_setAssociatedObject(window, &paletteMouseEventsKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
}

static NSWindow *findGameWindow(BOOL includeHidden) {
    NSWindow *game = nil;
    CGFloat largest = 0;
    for (NSWindow *window in NSApp.windows) {
        CGFloat area = NSWidth(window.frame) * NSHeight(window.frame);
        if ((includeHidden || window.isVisible) && window.canBecomeKeyWindow &&
            isMinecraftTitle(window.title) && area > largest) {
            game = window;
            largest = area;
        }
    }
    return game;
}

static BOOL isChildOf(pid_t pid, pid_t parentPID) {
    struct proc_bsdinfo info;
    return pid > 0 && proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) == sizeof(info) &&
        info.pbi_ppid == (uint32_t)parentPID;
}

static BOOL launcherOwnsGame(pid_t launcherPID, pid_t gameParentPID) {
    return getppid() == gameParentPID &&
        (gameParentPID == launcherPID || isChildOf(gameParentPID, launcherPID));
}

static void watchLauncherExit(pid_t launcherPID, pid_t gameParentPID, NSString *selectionPath) {
    NSString *closePath = [NSString stringWithFormat:@"%@.close-%d", selectionPath, getpid()];
    dispatch_queue_t queue = dispatch_get_global_queue(QOS_CLASS_UTILITY, 0);
    dispatch_source_t watch = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
    dispatch_source_set_timer(watch, DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC, 20 * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(watch, ^{
        if (launcherOwnsGame(launcherPID, gameParentPID) && access(closePath.fileSystemRepresentation, F_OK) != 0) {
            return;
        }
        dispatch_source_cancel(watch);
        dispatch_async(dispatch_get_main_queue(), ^{
            NSWindow *game = findGameWindow(YES);
            [game orderOut:nil];
            id<NSWindowDelegate> delegate = game.delegate;
            if ([delegate respondsToSelector:@selector(windowShouldClose:)]) {
                // Both LWJGL and SDL use the close request to let Minecraft save and exit.
                [delegate windowShouldClose:game];
            }
        });
        // A stalled client or a JVM that has not created a window still belongs to the launcher.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC), queue, ^{
            kill(getpid(), SIGTERM);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC), queue, ^{
                kill(getpid(), SIGKILL);
            });
        });
    });
    dispatch_resume(watch);
}

@interface MWLegacyWindowPlacement : NSObject
@property (nonatomic, weak) NSWindow *window;
@property (nonatomic) NSRect frame;
@property (atomic) BOOL pending;
- (void)applyPendingFrame;
@end

@implementation MWLegacyWindowPlacement
- (void)applyPendingFrame {
    if (!self.pending) {
        return;
    }
    dispatch_block_t apply = ^{
        if (self.pending) {
            self.pending = NO;
            [self.window setFrame:self.frame display:NO];
        }
    };
    if (NSThread.isMainThread) {
        apply();
    } else {
        // LWJGL 2 redraws on the Java client thread, but setFrame synchronously
        // reattaches its OpenGL drawable on AppKit's thread. Keep the render
        // thread at the buffer-swap boundary until that resize has finished.
        dispatch_sync(dispatch_get_main_queue(), apply);
    }
}
@end

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static char legacyPlacementKey;
static _Atomic bool hasLegacyPlacement;
static _Atomic bool previewRequested;
static _Atomic double thumbnailDeadline;
static _Atomic bool thumbnailWriting;
static _Atomic unsigned long thumbnailSerial;
static _Atomic CGWindowID previewWindowID;
static _Atomic CGWindowID awaitingGLWindowID;
static void capturePresentedPreview(NSOpenGLContext *context, NSWindow *legacyWindow);

@interface NSOpenGLContext (MWWindowPlacement)
- (void)mw_flushBuffer;
@end

@implementation NSOpenGLContext (MWWindowPlacement)
- (void)mw_flushBuffer {
    MWLegacyWindowPlacement *placement = atomic_load_explicit(&hasLegacyPlacement, memory_order_acquire)
        ? objc_getAssociatedObject(self, &legacyPlacementKey) : nil;
    if (atomic_load_explicit(&previewRequested, memory_order_relaxed) ||
        atomic_load_explicit(&thumbnailDeadline, memory_order_relaxed) ||
        atomic_load_explicit(&awaitingGLWindowID, memory_order_relaxed)) {
        capturePresentedPreview(self, placement.window);
    }
    [self mw_flushBuffer];
    [placement applyPendingFrame];
}
@end

static void installSwapHook(void) {
    static dispatch_once_t installed;
    dispatch_once(&installed, ^{
        method_exchangeImplementations(
            class_getInstanceMethod(NSOpenGLContext.class, @selector(flushBuffer)),
            class_getInstanceMethod(NSOpenGLContext.class, @selector(mw_flushBuffer)));
    });
}

static MWLegacyWindowPlacement *legacyWindowPlacement(NSWindow *window) {
    NSView *view = window.contentView;
    if (![view isKindOfClass:NSClassFromString(@"MacOSXOpenGLView")]) {
        return nil;
    }
    NSOpenGLContext *context = [(NSOpenGLView *)view openGLContext];
    if (!context) {
        return nil;
    }
    MWLegacyWindowPlacement *placement = [MWLegacyWindowPlacement new];
    placement.window = window;
    objc_setAssociatedObject(context, &legacyPlacementKey, placement, OBJC_ASSOCIATION_RETAIN);
    return placement;
}
#pragma clang diagnostic pop

typedef struct {
    int pid;
    unsigned long long revision;
    int previousPID;
    int mode;
    BOOL split;
    BOOL ownPaneVisible;
    CGRect ownPane;
} TabSelection;

static TabSelection tabSelection(const char *path) {
    __block TabSelection selection = {0};
    bool split;
    MWTabSelection header = mw_read_tab_selection(path, ^(pid_t pid, CGRect pane) {
        if (pid == getpid()) {
            selection.ownPaneVisible = YES;
            selection.ownPane = pane;
        }
    }, &split);
    selection.pid = header.pid;
    selection.previousPID = header.previousPID;
    selection.revision = header.revision;
    selection.mode = header.mode;
    selection.split = split;
    return selection;
}

static NSString *presentationPath(NSString *selectionPath, pid_t pid) {
    return [NSString stringWithFormat:@"%@.presented-%d", selectionPath, pid];
}

static BOOL framesMatch(CGRect actual, CGRect target) {
    // WindowServer can round a fractional point to the nearest backing pixel.
    return fabs(CGRectGetMinX(actual) - CGRectGetMinX(target)) < 1 &&
        fabs(CGRectGetMinY(actual) - CGRectGetMinY(target)) < 1 &&
        fabs(CGRectGetWidth(actual) - CGRectGetWidth(target)) < 1 &&
        fabs(CGRectGetHeight(actual) - CGRectGetHeight(target)) < 1;
}

static BOOL paneIsAtFrame(NSWindow *game, NSRect frame) {
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow,
        (CGWindowID)game.windowNumber));
    NSDictionary *bounds = windows.firstObject[(__bridge NSString *)kCGWindowBounds];
    CGRect actual;
    if (!bounds || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, &actual)) {
        return NO;
    }
    // Quartz measures down from the top of the primary screen on all displays.
    frame.origin.y = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(frame);
    return framesMatch(actual, frame);
}

static BOOL paneIsUncoveredBelowHost(NSArray<NSDictionary *> *windows, NSDictionary *pane, CGWindowID overview,
                                     BOOL fullScreen) {
    NSDictionary *host = windows.firstObject;
    NSString *layerKey = (__bridge NSString *)kCGWindowLayer;
    NSString *boundsKey = (__bridge NSString *)kCGWindowBounds;
    NSInteger hostLayer = [host[layerKey] integerValue];
    NSInteger paneLayer = [pane[layerKey] integerValue];
    NSDictionary *paneBounds = pane[boundsKey];
    CGRect paneFrame;
    if ([host[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] != overview ||
        paneLayer != hostLayer - fullScreen || !paneBounds ||
        !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)paneBounds, &paneFrame)) {
        return NO;
    }
    for (NSDictionary *window in windows) {
        if (window == pane) {
            break;
        }
        NSInteger layer = [window[layerKey] integerValue];
        if (window == host || layer < paneLayer || layer > hostLayer ||
            [window[(__bridge NSString *)kCGWindowAlpha] doubleValue] <= 0) {
            continue;
        }
        NSDictionary *bounds = window[boundsKey];
        CGRect frame;
        if (bounds && CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, &frame) &&
            CGRectIntersectsRect(frame, paneFrame)) {
            return NO;
        }
    }
    return YES;
}

static BOOL paneIsPresented(CGWindowID pane, CGWindowID overview, pid_t pid, BOOL underPalette, BOOL fullScreen) {
    CGWindowListOption placement = underPalette ? kCGWindowListOptionOnScreenBelowWindow | kCGWindowListOptionIncludingWindow
        : kCGWindowListOptionOnScreenAboveWindow;
    NSArray<NSDictionary *> *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(placement, overview));
    for (NSDictionary *window in windows) {
        if ([window[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] == pane &&
            [window[(__bridge NSString *)kCGWindowOwnerPID] intValue] == pid &&
            [window[(__bridge NSString *)kCGWindowAlpha] doubleValue] > 0) {
            return !underPalette || paneIsUncoveredBelowHost(windows, window, overview, fullScreen);
        }
    }
    return NO;
}

// With tiled apps, the entire pane can be exposed while the menu bar still
// belongs to a different process. Protect that pane on the first tab click,
// but don't let it float across another application's overlapping window.
static BOOL paneAreaIsUncovered(CGWindowID overview, NSRect frame, pid_t previousPID) {
    CGWindowListOption options = kCGWindowListOptionOnScreenAboveWindow | kCGWindowListOptionIncludingWindow;
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(options, overview));
    NSDictionary *host = windows.lastObject;
    if ([host[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] != overview) {
        return NO;
    }
    CGRect pane = frame;
    pane.origin.y = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(frame);
    pane = CGRectInset(pane, 0.5, 0.5);
    NSInteger hostLevel = [host[(__bridge NSString *)kCGWindowLayer] integerValue];
    for (NSDictionary *window in windows) {
        pid_t owner = [window[(__bridge NSString *)kCGWindowOwnerPID] intValue];
        NSInteger layer = [window[(__bridge NSString *)kCGWindowLayer] integerValue];
        if (window == host || owner == getpid() || owner == previousPID ||
            layer > hostLevel + 1 || [window[(__bridge NSString *)kCGWindowAlpha] doubleValue] <= 0) {
            continue;
        }
        CGRect bounds;
        if (CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)window[(__bridge NSString *)kCGWindowBounds], &bounds) &&
            CGRectIntersectsRect(pane, bounds)) {
            return NO;
        }
    }
    return YES;
}

static BOOL selectionIsPresented(NSString *selectionPath, TabSelection selection, CGWindowID overview, BOOL fullScreen) {
    NSString *path = presentationPath(selectionPath, selection.pid);
    FILE *stream = fopen(path.fileSystemRepresentation, "r");
    if (!stream) {
        return NO;
    }
    unsigned long long revision;
    unsigned int pane;
    int fields = fscanf(stream, "%llu %u", &revision, &pane);
    fclose(stream);
    return fields == 2 && revision == selection.revision &&
        paneIsPresented(pane, overview, selection.pid, selection.mode == MWPaneBehindPalette, fullScreen);
}

// Going through Home clears previousPID, but macOS can still have the
// previously selected accessory application active during the next switch.
static void activateGame(NSWindow *game, NSRunningApplication *from) {
    [game makeKeyAndOrderFront:nil];
    if (NSApp.isActive) {
        return;
    }
    BOOL activated = NO;
    if (@available(macOS 14, *)) {
        activated = [NSRunningApplication.currentApplication activateFromApplication:from options:0];
    }
    if (!activated) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [NSRunningApplication.currentApplication activateWithOptions:NSApplicationActivateIgnoringOtherApps];
#pragma clang diagnostic pop
    }
}

static BOOL mouseAtLauncherTop(NSWindow *game, NSRect area) {
    NSScreen *screen = game.screen;
    if (!screen || NSEvent.pressedMouseButtons != 0) {
        return NO;
    }
    NSPoint mouse = NSEvent.mouseLocation;
    CGFloat distance = NSMaxY(screen.frame) - mouse.y;
    return mouse.x >= NSMinX(area) - 1 && mouse.x < NSMaxX(area) + 1 &&
        distance >= 0 && distance * screen.backingScaleFactor < 1;
}

typedef NS_ENUM(NSUInteger, MWPaneVisibility) {
    MWPaneHidden,
    MWPaneOrdering,
    MWPaneShown,
};

@interface MWShortcut : NSObject {
@public
    MWShortcutModifiers modifiers;
    NSString *key;
    NSString *action;
    BOOL printable;
}
@end

@implementation MWShortcut
@end

static MWShortcut *makeShortcut(NSString *action, NSString *mask, NSString *key) {
    NSUInteger modifiers = mask.integerValue;
    if (modifiers > 15 || ![mask isEqualToString:[@(modifiers) stringValue]] ||
        key.length == 0 || action.length == 0 ||
        [key rangeOfCharacterFromSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].location != NSNotFound) {
        return nil;
    }
    MWShortcut *shortcut = [MWShortcut new];
    shortcut->action = action;
    shortcut->modifiers = modifiers;
    shortcut->key = key;
    shortcut->printable = [key lengthOfBytesUsingEncoding:NSUTF32LittleEndianStringEncoding] == 4;
    return shortcut;
}

static NSArray<MWShortcut *> *legacyShortcutBindings(NSArray<NSString *> *lines) {
    NSArray<NSString *> *actions = @[@"new-tab", @"close-tab", @"next-tab", @"previous-tab", @"palette", @"settings"];
    NSArray<NSString *> *defaults = @[@"1 t", @"1 w", @"8 tab", @"10 tab", @"3 p", @"1 ,"];
    NSMutableArray<MWShortcut *> *bindings = [NSMutableArray array];
    for (NSUInteger index = 0; index < actions.count; index++) {
        NSString *row = index < lines.count ? lines[index] : defaults[index];
        if ([row isEqualToString:@"0 -"]) {
            continue;
        }
        NSArray<NSString *> *fields = [row componentsSeparatedByString:@" "];
        MWShortcut *shortcut = fields.count == 2 ? makeShortcut(actions[index], fields[0], fields[1]) : nil;
        if (!shortcut) {
            return nil;
        }
        [bindings addObject:shortcut];
    }
    return bindings;
}

static NSArray<MWShortcut *> *readShortcutBindings(NSString *path) {
    NSString *contents = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    NSArray<NSString *> *lines = [contents componentsSeparatedByString:@"\n"];
    if (![lines.lastObject isEqualToString:@""]) {
        return nil;
    }
    if ([lines.firstObject isEqualToString:@"MW_SHORTCUTS_2"]) {
        NSMutableArray<MWShortcut *> *bindings = [NSMutableArray array];
        for (NSUInteger index = 1; index + 1 < lines.count; index++) {
            NSArray<NSString *> *fields = [lines[index] componentsSeparatedByString:@" "];
            MWShortcut *shortcut = fields.count == 3 ? makeShortcut(fields[0], fields[1], fields[2]) : nil;
            if (!shortcut) {
                return nil;
            }
            [bindings addObject:shortcut];
        }
        return bindings;
    }
    NSUInteger count = lines.count - 1;
    return count == 4 || count == 6
        ? legacyShortcutBindings([lines subarrayWithRange:NSMakeRange(0, count)])
        : nil;
}

static NSString *specialShortcutKey(unichar character) {
    switch (character) {
        case ' ': return @"space";
        case NSTabCharacter:
        case NSBackTabCharacter: return @"tab";
        case NSCarriageReturnCharacter:
        case NSEnterCharacter: return @"enter";
        case NSDeleteCharacter: return @"backspace";
        case 0x1b: return @"escape";
        case NSUpArrowFunctionKey: return @"up";
        case NSDownArrowFunctionKey: return @"down";
        case NSLeftArrowFunctionKey: return @"left";
        case NSRightArrowFunctionKey: return @"right";
        case NSPageUpFunctionKey: return @"pageup";
        case NSPageDownFunctionKey: return @"pagedown";
        case NSHomeFunctionKey: return @"home";
        case NSEndFunctionKey: return @"end";
        case NSDeleteFunctionKey: return @"delete";
        case NSHelpFunctionKey: return @"insert";
        default:
            if (character >= NSF1FunctionKey && character <= NSF35FunctionKey) {
                return [NSString stringWithFormat:@"f%d", character - NSF1FunctionKey + 1];
            }
            return nil;
    }
}

static NSString *workspaceShortcut(NSEvent *event, NSArray<MWShortcut *> *bindings) {
    NSEventModifierFlags flags = event.modifierFlags;
    MWShortcutModifiers modifiers = 0;
    if (flags & NSEventModifierFlagCommand) modifiers |= MWShortcutCommand;
    if (flags & NSEventModifierFlagShift) modifiers |= MWShortcutShift;
    if (flags & NSEventModifierFlagOption) modifiers |= MWShortcutOption;
    if (flags & NSEventModifierFlagControl) modifiers |= MWShortcutControl;

    // Skip layout translation when the modifiers only match shortcuts such as Ctrl-Tab or F1.
    BOOL specialCandidate = NO;
    BOOL printableCandidate = NO;
    for (MWShortcut *binding in bindings) {
        MWShortcutModifiers configured = binding->modifiers;
        if (binding->printable) {
            printableCandidate |= configured == modifiers || configured == (modifiers & ~MWShortcutShift);
        } else {
            specialCandidate |= configured == modifiers;
        }
    }
    if (!specialCandidate && !printableCandidate) {
        return nil;
    }

    NSString *characters = event.charactersIgnoringModifiers;
    unichar character = characters.length ? [characters characterAtIndex:0] : 0;
    // macOS reports the Function flag on navigation and numbered function keys too.
    if ((flags & NSEventModifierFlagFunction) &&
        !(character >= NSUpArrowFunctionKey && character <= NSModeSwitchFunctionKey)) {
        return nil;
    }
    NSString *key = specialShortcutKey(character);
    if (!key && printableCandidate) {
        TISInputSourceRef source = TISCopyCurrentKeyboardLayoutInputSource();
        key = printableShortcutKey(shortcutKeyboardLayout(source), event.keyCode, &modifiers);
        if (source) {
            CFRelease(source);
        }
    }
    for (MWShortcut *binding in bindings) {
        if (binding->modifiers == modifiers && [binding->key isEqualToString:key]) {
            return binding->action;
        }
    }
    return nil;
}

static dispatch_queue_t liveSampleQueue(void) {
    static dispatch_once_t once;
    static dispatch_queue_t queue;
    dispatch_once(&once, ^{
        queue = dispatch_queue_create("com.minecraft-workspace.live-preview", DISPATCH_QUEUE_SERIAL);
    });
    return queue;
}

static BOOL paneIsOffscreen(NSWindow *game) {
    for (NSScreen *screen in NSScreen.screens) {
        if (NSIntersectsRect(game.frame, screen.frame)) {
            return NO;
        }
    }
    return YES;
}

static BOOL parkPane(NSWindow *game) {
    NSRect original = game.frame;
    NSRect parkingFrame = original;
    CGFloat left = NSMinX(original);
    for (NSScreen *screen in NSScreen.screens) {
        left = MIN(left, NSMinX(screen.frame));
    }
    // AppKit normally keeps part of a titled window on screen.
    parkingFrame.origin.x = left - NSWidth(original) - 64;
    objc_setAssociatedObject(game, &parkingPaneKey, [NSValue valueWithRect:parkingFrame],
                             OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [game setFrameOrigin:parkingFrame.origin];
    if (game.isVisible && paneIsOffscreen(game)) {
        return YES;
    }
    objc_setAssociatedObject(game, &parkingPaneKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [game setFrameOrigin:original.origin];
    return NO;
}

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"

static char liveCaptureKey;
static char glReadbackKey;
static char glPreviewPathKey;
static char glThumbnailPathKey;

static void registerPreviewWindow(NSWindow *window, NSString *path, NSString *thumbnailPath) {
    CGWindowID windowID = (CGWindowID)window.windowNumber;
    objc_setAssociatedObject(window, &glPreviewPathKey, path, OBJC_ASSOCIATION_COPY);
    objc_setAssociatedObject(window, &glThumbnailPathKey, thumbnailPath, OBJC_ASSOCIATION_COPY);
    atomic_store(&thumbnailDeadline, 0);
    atomic_store(&awaitingGLWindowID, 0);
    CGWindowID previous = atomic_exchange(&previewWindowID, windowID);
    dispatch_async(liveSampleQueue(), ^{
        // Discard the previous window's capability only after its writer stops.
        if (previous) {
            unlink(path.fileSystemRepresentation);
            unlink(thumbnailPath.fileSystemRepresentation);
        }
        if (atomic_load(&previewWindowID) == windowID) {
            atomic_store(&awaitingGLWindowID, windowID);
        }
    });
}

@interface MWGLReadbackState : NSObject {
@public
    MWGLReadback state;
    MWGLReadback thumbnail;
}
@end

@implementation MWGLReadbackState
@end

static void normalizeFrame(uint32_t *pixels, size_t width, size_t height) {
    for (size_t y = 0; y < (height + 1) / 2; y++) {
        uint32_t *top = pixels + y * width;
        uint32_t *bottom = pixels + (height - y - 1) * width;
        for (size_t x = 0; x < width; x++) {
            uint32_t value = top[x] | 0xff000000;
            top[x] = bottom[x] | 0xff000000;
            bottom[x] = value;
        }
    }
}

static void publishThumbnail(NSString *path, NSData *data) {
    // Stage beside the destination so publication does not depend on Java's
    // temporary directory or expose an incomplete image to the launcher.
    char *temporaryPath = strdup([path stringByAppendingString:@".XXXXXX"].fileSystemRepresentation);
    if (!temporaryPath) {
        return;
    }
    int fd = mkstemp(temporaryPath);
    if (fd >= 0) {
        const uint8_t *bytes = data.bytes;
        size_t remaining = data.length;
        while (remaining) {
            ssize_t count = write(fd, bytes, remaining);
            if (count < 0 && errno == EINTR) {
                continue;
            }
            if (count <= 0) {
                break;
            }
            bytes += count;
            remaining -= (size_t)count;
        }
        if (close(fd) != 0 || remaining || rename(temporaryPath, path.fileSystemRepresentation) != 0) {
            unlink(temporaryPath);
        } else {
            atomic_fetch_add(&thumbnailSerial, 1);
        }
    }
    free(temporaryPath);
}

static void encodeThumbnail(NSString *path, CGImageRef image, BOOL preserveAlpha) {
    NSMutableData *data = [NSMutableData data];
    CGImageDestinationRef destination = CGImageDestinationCreateWithData(
        (__bridge CFMutableDataRef)data, preserveAlpha ? CFSTR("public.png") : CFSTR("public.jpeg"), 1, NULL);
    if (destination) {
        NSDictionary *properties = preserveAlpha ? nil : @{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality: @0.85};
        CGImageDestinationAddImage(destination, image, (__bridge CFDictionaryRef)properties);
        if (CGImageDestinationFinalize(destination)) {
            publishThumbnail(path, data);
        }
        CFRelease(destination);
    }
}

// A Metal-backed window never calls NSOpenGLContext.flushBuffer. Ask only
// this JVM for its own managed window, never for a display or another app.
static void captureOwnWindow(CGWindowID windowID, NSString *path) API_AVAILABLE(macos(14.4)) {
    [SCShareableContent getCurrentProcessShareableContentWithCompletionHandler:^(SCShareableContent *content, NSError *error) {
        for (SCWindow *window in content.windows) {
            if (window.windowID != windowID || atomic_load(&previewWindowID) != windowID) continue;
            CGSize size = window.frame.size;
            if (size.width <= 0 || size.height <= 0) break;
            double scale = MIN(1.0, MIN(512.0 / size.width, 320.0 / size.height));
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.width = MAX(1, lround(size.width * scale));
            config.height = MAX(1, lround(size.height * scale));
            config.showsCursor = NO;
            config.ignoreShadowsSingleWindow = YES;
            // AppKit clips the window corners. Preserve that mask through to
            // GPUI instead of flattening the transparent pixels against white.
            config.shouldBeOpaque = NO;
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:window];
            [SCScreenshotManager captureImageWithFilter:filter configuration:config completionHandler:^(CGImageRef image, NSError *err) {
                CGImageRef frame = image && !err ? CGImageRetain(image) : NULL;
                dispatch_async(liveSampleQueue(), ^{
                    if (frame && atomic_load(&previewWindowID) == windowID) {
                        encodeThumbnail(path, frame, YES);
                    }
                    if (frame) CGImageRelease(frame);
                    atomic_store(&thumbnailWriting, false);
                });
            }];
            return;
        }
        atomic_store(&thumbnailWriting, false);
    }];
}

static void requestThumbnail(NSWindow *window, NSString *path, double now) {
    if (!window.isVisible) return;
    unsigned long serial = atomic_load(&thumbnailSerial);
    atomic_store(&thumbnailDeadline, now + 0.3);
    if (@available(macOS 14.4, *)) {
        CGWindowID windowID = (CGWindowID)window.windowNumber;
        // Give the normal OpenGL path a chance to finish before using the fallback.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            if (serial == atomic_load(&thumbnailSerial) && window.isVisible &&
                windowID == atomic_load(&previewWindowID) && !atomic_exchange(&thumbnailWriting, true)) {
                captureOwnWindow(windowID, path);
            }
        });
    }
}

static void writeThumbnail(NSString *path, uint8_t *pixels, size_t width, size_t height) {
    normalizeFrame((uint32_t *)pixels, width, height);
    CGDataProviderRef provider = CGDataProviderCreateWithData(NULL, pixels, width * height * 4, NULL);
    if (!provider) {
        return;
    }
    CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGImageRef image = color ? CGImageCreate(width, height, 8, 32, width * 4, color,
        kCGBitmapByteOrder32Little | kCGImageAlphaNoneSkipFirst, provider, NULL, true,
        kCGRenderingIntentDefault) : NULL;
    CGDataProviderRelease(provider);
    if (color) {
        CGColorSpaceRelease(color);
    }
    if (!image) {
        return;
    }
    encodeThumbnail(path, image, NO);
    CGImageRelease(image);
}

static void captureThumbnail(CGLContextObj context, MWGLReadback *readback,
                             CGWindowID windowID, NSString *path) {
    GLint hasDrawable = 0;
    if ((CGLGetParameter(context, kCGLCPHasDrawable, &hasDrawable) == kCGLNoError && !hasDrawable) ||
        atomic_exchange(&thumbnailWriting, true)) {
        return;
    }
    uint8_t *pixels = NULL;
    size_t capacity = 0, width = 0, height = 0;
    if (!mwGLReadFrame(context, readback, 512, 320, &pixels, &capacity, &width, &height)) {
        free(pixels);
        atomic_store(&thumbnailWriting, false);
        return;
    }
    dispatch_async(liveSampleQueue(), ^{
        if (atomic_load(&previewWindowID) == windowID) {
            writeThumbnail(path, pixels, width, height);
        }
        free(pixels);
        atomic_store(&thumbnailWriting, false);
    });
}

@interface MWLivePaneCapture : NSObject
@property(nonatomic, readonly) unsigned long long token;
@property(atomic) BOOL acceptingFrames;
@property(atomic) CFTimeInterval lastHealthyFrame;
- (instancetype)initWithWindow:(NSWindow *)window
                          path:(NSString *)path
                         token:(unsigned long long)token;
- (void)captureContext:(CGLContextObj)context readback:(MWGLReadback *)readback;
- (void)stop;
@end

@implementation MWLivePaneCapture {
    __weak NSWindow *_window;
    NSString *_path;
    MWLiveWriter _writer;
    _Atomic bool _pixelsInUse;
    CFTimeInterval _lastAttempt;
    uint8_t *_pixels;
    size_t _capacity;
}

- (instancetype)initWithWindow:(NSWindow *)window
                          path:(NSString *)path
                         token:(unsigned long long)token {
    self = [super init];
    if (self) {
        _window = window;
        _path = [path copy];
        _token = token;
        atomic_init(&_pixelsInUse, false);
        self.acceptingFrames = YES;
        objc_setAssociatedObject(window, &liveCaptureKey, self, OBJC_ASSOCIATION_RETAIN);
        atomic_store_explicit(&previewRequested, true, memory_order_release);
    }
    return self;
}

- (void)captureContext:(CGLContextObj)context readback:(MWGLReadback *)readback {
    bool free = false;
    if (!self.acceptingFrames || !atomic_compare_exchange_strong(&_pixelsInUse, &free, true)) {
        return;
    }
    CFTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    size_t width = 0, height = 0;
    if (now - _lastAttempt < 1.0 / 30.0) {
        atomic_store(&_pixelsInUse, false);
        return;
    }
    _lastAttempt = now;
    if (!mwGLReadFrame(context, readback, MW_LIVE_MAX_WIDTH, MW_LIVE_MAX_HEIGHT,
                       &_pixels, &_capacity, &width, &height)) {
        atomic_store(&_pixelsInUse, false);
        return;
    }
    // Do the row flip, alpha normalization and IPC on the writer queue.
    // The render thread can always drop a frame rather than wait for this.
    dispatch_async(liveSampleQueue(), ^{
        uint32_t *pixels = (uint32_t *)self->_pixels;
        if (self.acceptingFrames) {
            normalizeFrame(pixels, width, height);
            if (mw_live_writer_open(&self->_writer, self->_path.fileSystemRepresentation) &&
                mw_live_write_frame(&self->_writer, self.token, pixels, width, height, width * 4)) {
                self.lastHealthyFrame = NSProcessInfo.processInfo.systemUptime;
            }
        }
        atomic_store(&self->_pixelsInUse, false);
    });
}

- (void)stop {
    self.acceptingFrames = NO;
    atomic_store_explicit(&previewRequested, false, memory_order_release);
    NSWindow *window = _window;
    if (window && objc_getAssociatedObject(window, &liveCaptureKey) == self) {
        objc_setAssociatedObject(window, &liveCaptureKey, nil, OBJC_ASSOCIATION_RETAIN);
    }
    dispatch_async(liveSampleQueue(), ^{
        mw_live_writer_close(&self->_writer);
    });
}

- (void)dealloc {
    free(_pixels);
}

@end

static void capturePresentedPreview(NSOpenGLContext *context, NSWindow *legacyWindow) {
    CGLContextObj cgl = context.CGLContextObj;
    if (!cgl || CGLGetCurrentContext() != cgl) {
        return;
    }
    NSWindow *window = legacyWindow ?: context.view.window;
    if (!window) {
        return;
    }
    MWLivePaneCapture *capture = objc_getAssociatedObject(window, &liveCaptureKey);
    CGWindowID windowID = (CGWindowID)window.windowNumber;
    CGWindowID pending = atomic_load(&awaitingGLWindowID);
    BOOL matches = pending && windowID == pending;
    double deadline = atomic_load_explicit(&thumbnailDeadline, memory_order_relaxed);
    NSString *thumbnailPath = (deadline || matches) && windowID && windowID == atomic_load(&previewWindowID)
        ? objc_getAssociatedObject(window, &glThumbnailPathKey) : nil;
    if (!capture && !matches && !thumbnailPath) {
        return;
    }
    MWGLReadbackState *readback = objc_getAssociatedObject(context, &glReadbackKey);
    if (!readback) {
        readback = [MWGLReadbackState new];
        objc_setAssociatedObject(context, &glReadbackKey, readback, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    BOOL firstSwap = NO;
    if (matches) {
        if (atomic_compare_exchange_strong(&awaitingGLWindowID, &pending, 0) &&
            mwGLPrepareReadback(cgl, &readback->state)) {
            firstSwap = YES;
            NSString *path = objc_getAssociatedObject(window, &glPreviewPathKey);
            dispatch_async(liveSampleQueue(), ^{
                if (atomic_load(&previewWindowID) == windowID) {
                    // The untouched file advertises OpenGL support. The frame
                    // writer initializes its contents only during a gesture.
                    int fd = open(path.fileSystemRepresentation,
                                  O_WRONLY | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0600);
                    if (fd >= 0) {
                        close(fd);
                    }
                }
            });
        }
    }
    [capture captureContext:cgl readback:&readback->state];
    if (thumbnailPath) {
        BOOL requested = deadline && atomic_compare_exchange_strong(&thumbnailDeadline, &deadline, 0) &&
            NSProcessInfo.processInfo.systemUptime < deadline;
        // The drawable can swap before native pane placement has settled.
        if (firstSwap || requested) {
            captureThumbnail(cgl, &readback->thumbnail, windowID, thumbnailPath);
        }
    }
}
#pragma clang diagnostic pop

// This agent arranges Minecraft's Cocoa window and shares its preview during a drag.
__attribute__((visibility("default")))
int Agent_OnLoad(__unused void *vm, char *options, __unused void *reserved) {
    unsigned int overview;
    int launcherPID;
    double topInset;
    const char *path = getenv("MINECRAFT_WORKSPACE_TAB_SELECTION");
    if (!path || !options || sscanf(options, "%u,%d,%lf", &overview, &launcherPID, &topInset) != 3) {
        return 0;
    }
    pid_t gameParentPID = launcherPID;
    const char *backendPID = getenv("MINECRAFT_WORKSPACE_BACKEND_PID");
    if (backendPID) {
        char *end = NULL;
        long value = strtol(backendPID, &end, 10);
        if (end == backendPID || *end != '\0' || value <= 0 || value > INT_MAX) {
            return 0;
        }
        gameParentPID = (pid_t)value;
    }
    NSString *selectionPath = [NSString stringWithUTF8String:path];
    NSString *geometryPath = [selectionPath stringByAppendingString:@".geometry"];
    NSString *keybindingsPath = [selectionPath stringByAppendingString:@".keybindings"];
    NSString *presentedPath = presentationPath(selectionPath, getpid());
    NSString *livePath = [NSString stringWithFormat:@"%@.live-%d", selectionPath, getpid()];
    NSString *thumbnailPath = [NSString stringWithFormat:@"%@.thumbnail-%d", selectionPath, getpid()];
    NSString *resumedPath = [NSString stringWithFormat:@"%@.resumed-%d", selectionPath, getpid()];
    // A newly launched client can order its first window before the placement
    // timer runs. Give that window its fullscreen role before macOS assigns it
    // to a desktop or switches Spaces to activate the client.
    prepareStartupSpace = ^(NSWindow *window) {
        NSRect frame;
        NSInteger level;
        BOOL fullScreen;
        if (!gameArea(geometryPath.fileSystemRepresentation, overview, topInset,
                      &frame, &level, &fullScreen, NULL) || !fullScreen) {
            // Set this before AppKit orders the window, not after the renderer
            // settles. Otherwise the second game is briefly eligible for tiling.
            NSWindowCollectionBehavior behavior = windowedPaneBehavior(window.collectionBehavior);
            if (window.collectionBehavior != behavior) window.collectionBehavior = behavior;
            objc_setAssociatedObject(window, &originalBehaviorKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
            return;
        }
        NSWindowCollectionBehavior current = window.collectionBehavior;
        if (!objc_getAssociatedObject(window, &originalBehaviorKey)) {
            objc_setAssociatedObject(window, &originalBehaviorKey, @(current), OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
        NSWindowCollectionBehavior behavior = fullScreenPaneBehavior(current);
        if (current != behavior) {
            window.collectionBehavior = behavior;
        }
        TabSelection selection = tabSelection(selectionPath.fileSystemRepresentation);
        NSInteger paneLevel = selection.ownPaneVisible && selection.mode == MWPaneBehindPalette ? level - 1 : level + 1;
        if (window.level != paneLevel) {
            window.level = paneLevel;
        }
    };
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(initWithContentRect:styleMask:backing:defer:)),
        class_getInstanceMethod(NSWindow.class, @selector(initMWWithContentRect:styleMask:backing:defer:)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(initWithContentRect:styleMask:backing:defer:screen:)),
        class_getInstanceMethod(NSWindow.class, @selector(initMWWithContentRect:styleMask:backing:defer:screen:)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(makeKeyAndOrderFront:)),
        class_getInstanceMethod(NSWindow.class, @selector(mw_makeKeyAndOrderFront:)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(toggleFullScreen:)),
        class_getInstanceMethod(NSWindow.class, @selector(mw_toggleFullScreen:)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(setStyleMask:)),
        class_getInstanceMethod(NSWindow.class, @selector(mw_setStyleMask:)));
    method_exchangeImplementations(
        class_getInstanceMethod(NSWindow.class, @selector(constrainFrameRect:toScreen:)),
        class_getInstanceMethod(NSWindow.class, @selector(mw_constrainFrameRect:toScreen:)));
    installSwapHook();
    watchLauncherExit(launcherPID, gameParentPID, selectionPath);

    dispatch_async(dispatch_get_main_queue(), ^{
        __block __weak NSWindow *managedWindow = nil;
        __block __weak NSWindow *pendingWindow = nil;
        __block CFTimeInterval windowFoundAt = 0;
        __block unsigned long long lastRevision = 0;
        __block unsigned long long focusHandoffRevision = 0;
        __block double focusHandoffDeadline = 0;
        __block unsigned long long presentedRevision = 0;
        __block double visualHandoffDeadline = 0;
        __block double focusDeadline = 0;
        __block MWPaneVisibility visibility = MWPaneHidden;
        __block NSWindowCollectionBehavior windowedBehavior = 0;
        __block BOOL inFullScreenSpace = NO;
        __block BOOL wasSplit = NO;
        __block MWLegacyWindowPlacement *legacyPlacement = nil;
        __block NSSize observedPaneSize = NSZeroSize;
        __block double sizeChangedAt = 0;
        __block MWLivePaneCapture *liveCapture = nil;
        __block unsigned long long parkedToken = 0;
        __block unsigned long long failedParkingToken = 0;
        __block unsigned long long resumedToken = 0;
        __block int geometryNotification = -1;
        __block int keybindingsNotification = -1;
        __block int thumbnailNotification = -1;
        __block double thumbnailRefreshAt = 0;
        __block NSArray<MWShortcut *> *shortcutBindings = nil;
        __block id shortcutMonitor = nil;

        NSMutableIndexSet *shortcutKeys = [NSMutableIndexSet indexSet];
        NSEvent *(^handleShortcut)(NSEvent *) = ^NSEvent *(NSEvent *event) {
            NSWindow *game = managedWindow;
            BOOL underPalette = objc_getAssociatedObject(game, &paletteMouseEventsKey) != nil;
            NSUInteger keyCode = event.keyCode;
            BOOL captured = [shortcutKeys containsIndex:keyCode];
            if (event.type == NSEventTypeKeyUp) {
                [shortcutKeys removeIndex:keyCode];
                return captured || underPalette ? nil : event;
            }
            if (underPalette) {
                return nil;
            }
            if (event.type != NSEventTypeKeyDown) {
                return event;
            }
            if (captured && event.isARepeat) {
                return nil;
            }
            // The launcher may have received the key up after taking focus.
            [shortcutKeys removeIndex:keyCode];

            if (visibility != MWPaneShown || !game.isKeyWindow || !NSApp.isActive) {
                return event;
            }
            NSString *shortcut = workspaceShortcut(event, shortcutBindings);
            if (!shortcut) {
                return event;
            }
            TabSelection selection = tabSelection(selectionPath.fileSystemRepresentation);
            if (!selection.ownPaneVisible || selection.mode == MWPaneBehindPalette) {
                return event;
            }
            if (!event.isARepeat) {
                [shortcutKeys addIndex:keyCode];
                if (@available(macOS 14, *)) {
                    NSRunningApplication *launcher = [NSRunningApplication runningApplicationWithProcessIdentifier:launcherPID];
                    if (launcher) {
                        [NSApp yieldActivationToApplication:launcher];
                    }
                }
                NSString *notification = [NSString stringWithFormat:@"com.minecraft-workspace.%@.%d", shortcut, launcherPID];
                notify_post(notification.UTF8String);
            }
            return nil;
        };

        dispatch_source_t timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
        dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 50 * NSEC_PER_MSEC, 10 * NSEC_PER_MSEC);
        dispatch_block_t placePane = ^{
            NSApplication *application = NSApp;
            if (!application) {
                return;
            }
            NSRunningApplication *launcher = [NSRunningApplication runningApplicationWithProcessIdentifier:launcherPID];
            NSWindow *game = managedWindow;
            if (!launcherOwnsGame(launcherPID, gameParentPID)) {
                legacyPlacement.pending = NO;
                if (game && parkedToken) {
                    objc_setAssociatedObject(game, &parkingPaneKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                }
                [liveCapture stop];
                liveCapture = nil;
                atomic_store(&thumbnailDeadline, 0);
                if (geometryNotification >= 0) {
                    notify_cancel(geometryNotification);
                    geometryNotification = -1;
                }
                if (keybindingsNotification >= 0) {
                    notify_cancel(keybindingsNotification);
                    keybindingsNotification = -1;
                }
                if (thumbnailNotification >= 0) {
                    notify_cancel(thumbnailNotification);
                    thumbnailNotification = -1;
                }
                if (shortcutMonitor) {
                    [NSEvent removeMonitor:shortcutMonitor];
                    shortcutMonitor = nil;
                }
                dispatch_source_cancel(timer);
                return;
            }
            if (!shortcutMonitor) {
                shortcutMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:
                    NSEventMaskKeyDown | NSEventMaskKeyUp | NSEventMaskFlagsChanged
                    handler:handleShortcut];
            }
            if (application.activationPolicy == NSApplicationActivationPolicyRegular) {
                [application setActivationPolicy:NSApplicationActivationPolicyAccessory];
            }

            if (!game) {
                game = findGameWindow(NO);
                if (!game) {
                    return;
                }
                if (pendingWindow != game) {
                    pendingWindow = game;
                    windowFoundAt = NSProcessInfo.processInfo.systemUptime;
                    return;
                }
                // Legacy LWJGL creates its OpenGL context on a different thread just
                // after it orders the window in. Let the renderer finish attaching.
                if (NSProcessInfo.processInfo.systemUptime - windowFoundAt < 0.30) {
                    return;
                }
                managedWindow = game;
                // Renderers can reapply their window style after startup.
                // Keep native edge drags out of the launcher's resize path.
                objc_setAssociatedObject(game, &managedPaneStyleKey, @YES, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                NSWindowStyleMask paneStyle = game.styleMask & ~NSWindowStyleMaskResizable;
                if (paneStyle & NSWindowStyleMaskTitled) {
                    paneStyle |= NSWindowStyleMaskFullSizeContentView;
                }
                game.styleMask = paneStyle;
                markPaneAccessibility(game);
                // Tab switches order this window in and out as a pane.
                game.animationBehavior = NSWindowAnimationBehaviorNone;
                NSNumber *originalBehavior = objc_getAssociatedObject(game, &originalBehaviorKey);
                NSWindowCollectionBehavior original = originalBehavior ? originalBehavior.unsignedIntegerValue : game.collectionBehavior;
                windowedBehavior = windowedPaneBehavior(original);
                inFullScreenSpace = originalBehavior != nil;
                game.collectionBehavior = inFullScreenSpace ? fullScreenPaneBehavior(windowedBehavior) : windowedBehavior;
                game.titleVisibility = NSWindowTitleHidden;
                game.titlebarAppearsTransparent = YES;
                game.hasShadow = NO;
                game.hidesOnDeactivate = NO;
                game.movable = NO;
                game.movableByWindowBackground = NO;
                for (NSWindowButton button = NSWindowCloseButton; button <= NSWindowZoomButton; button++) {
                    [game standardWindowButton:button].hidden = YES;
                }
                legacyPlacement.pending = NO;
                legacyPlacement = legacyWindowPlacement(game);
                atomic_store_explicit(&hasLegacyPlacement, legacyPlacement != nil, memory_order_release);
                observedPaneSize = NSZeroSize;
                [liveCapture stop];
                liveCapture = nil;
                registerPreviewWindow(game, livePath, thumbnailPath);
                thumbnailRefreshAt = 0;
                parkedToken = 0;
                visibility = MWPaneHidden;
                presentedRevision = 0;
            }

            TabSelection selection = tabSelection(selectionPath.fileSystemRepresentation);
            BOOL underPalette = selection.ownPaneVisible && selection.mode == MWPaneBehindPalette;
            BOOL wasUnderPalette = objc_getAssociatedObject(game, &paletteMouseEventsKey) != nil;
            setPaneUnderPalette(game, underPalette);
            BOOL wasShown = visibility == MWPaneShown;
            double now = NSProcessInfo.processInfo.systemUptime;
            // Retain recent pixels for a game that stops drawing after its
            // tab is hidden. Native window placement is independent of swaps.
            if (selection.ownPaneVisible && game.isVisible && !liveCapture && now >= thumbnailRefreshAt) {
                requestThumbnail(game, thumbnailPath, now);
                thumbnailRefreshAt = now + 2;
            }
            if (!selection.ownPaneVisible && !wasShown && !game.isVisible && !application.isActive && !liveCapture) {
                return;
            }
            NSRect frame = NSZeroRect;
            NSInteger level;
            BOOL fullScreen = NO;
            MWPreviewRequest preview = {0};
            BOOL overviewVisible = gameArea(geometryPath.fileSystemRepresentation, overview, topInset,
                                            &frame, &level, &fullScreen, &preview);
            BOOL show = selection.ownPaneVisible && overviewVisible;
            NSRect area = frame;
            if (show) {
                frame = mw_pane_rect(area, selection.ownPane, NO);
            }
            if (@available(macOS 14, *)) {
                BOOL changingFocus = overviewVisible && selection.pid > 0 && selection.pid != getpid() &&
                    selection.mode == MWPaneFocusGame && (!show || selection.previousPID == getpid());
                if (changingFocus && application.isActive) {
                    if (focusHandoffRevision != selection.revision) {
                        focusHandoffRevision = selection.revision;
                        focusHandoffDeadline = now + 0.25;
                    }
                    NSRunningApplication *next = [NSRunningApplication runningApplicationWithProcessIdentifier:selection.pid];
                    if (next && !next.isTerminated && now < focusHandoffDeadline) {
                        [application yieldActivationToApplication:next];
                    }
                }
            }
            BOOL continuingCapture = liveCapture && preview.token == liveCapture.token;
            if (!show || underPalette || !preview.token ||
                (preview.revision != selection.revision && !continuingCapture)) {
                preview = (MWPreviewRequest){0};
            }
            if (liveCapture && preview.token != liveCapture.token) {
                [liveCapture stop];
                liveCapture = nil;
            }
            if (preview.phase == MWLivePanePrewarm && wasShown && !liveCapture) {
                liveCapture = [[MWLivePaneCapture alloc] initWithWindow:game path:livePath token:preview.token];
            }
            BOOL cover = preview.phase == MWLivePaneShown && preview.token == liveCapture.token;
            BOOL captureHealthy = cover && liveCapture.acceptingFrames && liveCapture.lastHealthyFrame &&
                now - liveCapture.lastHealthyFrame < 2.0;
            if (parkedToken) {
                if (parkedToken == preview.token && captureHealthy && game.isVisible && paneIsOffscreen(game)) {
                    return;
                }
                if (cover && parkedToken == preview.token) {
                    // Restore the real pane if updates stop while it is parked.
                    // Do not retry this handoff until the next drag.
                    failedParkingToken = parkedToken;
                }
                parkedToken = 0;
                objc_setAssociatedObject(game, &parkingPaneKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                concealWindow(game);
            }
            if (captureHealthy && wasShown && preview.token != failedParkingToken) {
                legacyPlacement.pending = NO;
                if (parkPane(game)) {
                    parkedToken = preview.token;
                    visibility = MWPaneOrdering;
                    focusDeadline = 0;
                    return;
                }
                failedParkingToken = preview.token;
            }
            if (!show) {
                legacyPlacement.pending = NO;
                if (overviewVisible && selection.pid > 0 && selection.pid != getpid()) {
                    if (wasShown && !wasSplit && !selection.split && game.isVisible && kill(selection.pid, 0) == 0) {
                        // Reuse the deadline when another tab is selected before
                        // the first destination has appeared.
                        if (visualHandoffDeadline == 0) {
                            visualHandoffDeadline = now + 0.45;
                        }
                        if (now < visualHandoffDeadline && !selectionIsPresented(selectionPath, selection, overview, fullScreen)) {
                            return;
                        }
                    }
                }
                if (game.isVisible) {
                    [game orderOut:nil];
                }
                concealWindow(game);
                visibility = MWPaneHidden;
                visualHandoffDeadline = 0;
                return;
            }

            visualHandoffDeadline = 0;
            BOOL splitting = wasSplit || selection.split;
            wasSplit = selection.split;
            if (fullScreen != inFullScreenSpace) {
                // macOS puts the launcher in a separate Space. Order the game
                // back into that Space with the role of a companion window.
                [game orderOut:nil];
                concealWindow(game);
                game.collectionBehavior = fullScreen ? fullScreenPaneBehavior(windowedBehavior) : windowedBehavior;
                inFullScreenSpace = fullScreen;
                visibility = MWPaneHidden;
                wasShown = NO;
                presentedRevision = 0;
            }
            if (!NSEqualSizes(observedPaneSize, frame.size)) {
                observedPaneSize = frame.size;
                sizeChangedAt = now;
            }
            // Debounce windowed resize drags. In fullscreen, moving the menu
            // bar changes the pane height while its bottom stays fixed.
            BOOL sizeSettling = !fullScreen && !splitting && !NSEqualSizes(game.frame.size, frame.size) &&
                now - sizeChangedAt < 0.20 && preview.phase != MWLivePaneResume;
            if (sizeSettling && wasShown) {
                // Keep the last rendered size attached to the top of the pane during the drag.
                frame.origin.y = NSMaxY(frame) - NSHeight(game.frame);
                frame.size = game.frame.size;
            }
            BOOL matchesFrame = framesMatch(game.frame, frame);
            if (matchesFrame || (sizeSettling && !wasShown)) {
                legacyPlacement.pending = NO;
            } else if (NSEqualSizes(game.frame.size, frame.size)) {
                legacyPlacement.pending = NO;
                [game setFrameOrigin:frame.origin];
                matchesFrame = framesMatch(game.frame, frame);
            } else if (legacyPlacement) {
                legacyPlacement.frame = frame;
                legacyPlacement.pending = YES;
            } else {
                [game setFrame:frame display:YES];
                matchesFrame = framesMatch(game.frame, frame);
            }
            if (!wasShown && !matchesFrame) {
                return;
            }
            suppressStartupWindow = NO;
            if (visibility == MWPaneHidden) {
                concealWindow(game);
            }

            NSRunningApplication *foreground = NSWorkspace.sharedWorkspace.frontmostApplication;
            pid_t frontPID = foreground.processIdentifier;
            // The tab strip and the drawable live in separate applications. At the
            // same window level, clicking the strip raises the entire GPUI window
            // over the drawable before either application receives a mouse event.
            BOOL foregroundIsClient = frontPID == getpid() || (frontPID > 0 && frontPID == selection.previousPID) ||
                isChildOf(frontPID, gameParentPID);
            BOOL workspaceActive = frontPID == launcherPID || foregroundIsClient ||
                application.isActive || launcher.isActive;
            BOOL keepAboveHost = !underPalette &&
                (workspaceActive || paneAreaIsUncovered(overview, frame, selection.previousPID));
            NSInteger paneLevel = keepAboveHost ? level + 1 : level;
            if (underPalette && fullScreen) {
                // Fullscreen companions can stay above the host at equal levels.
                paneLevel = level - 1;
            }
            BOOL levelChanged = game.level != paneLevel;
            if (levelChanged) {
                game.level = paneLevel;
            }
            NSWindowOrderingMode placement = underPalette ? NSWindowBelow : NSWindowAbove;
            if (fullScreen && !wasShown && (visibility == MWPaneHidden || !game.isOnActiveSpace)) {
                // Giving the client focus on its previous desktop would switch
                // Spaces. Order it beside the host before requesting focus.
                [game orderWindow:placement relativeTo:overview];
                visibility = MWPaneOrdering;
                return;
            }
            if (selection.revision != lastRevision || (wasUnderPalette && !underPalette)) {
                focusDeadline = now + 0.4;
                lastRevision = selection.revision;
            }
            if (frontPID == getpid() || !keepAboveHost || selection.pid != getpid() || selection.mode != MWPaneFocusGame) {
                focusDeadline = 0;
            }
            // AppKit reveals fullscreen chrome for the active application.
            // Give the launcher its menu back when the pointer reaches its edge.
            if (!underPalette && fullScreen && wasShown && frontPID == getpid() && game.isOnActiveSpace &&
                mouseAtLauncherTop(game, area)) {
                if (@available(macOS 14, *)) {
                    [application yieldActivationToApplication:launcher];
                    [launcher activateFromApplication:NSRunningApplication.currentApplication options:0];
                } else {
                    [launcher activateWithOptions:0];
                }
            } else if (now < focusDeadline) {
                activateGame(game, foregroundIsClient ? foreground : launcher);
            }
            BOOL underlayNeedsOrdering = underPalette && (!wasUnderPalette || levelChanged || !game.isVisible ||
                !paneIsPresented((CGWindowID)game.windowNumber, overview, getpid(), YES, fullScreen));
            if (underPalette) {
                // Keep the live drawable behind the launcher's translucent content.
                if (underlayNeedsOrdering) {
                    [game orderWindow:placement relativeTo:overview];
                }
            } else if (keepAboveHost && !game.isVisible) {
                [game orderFront:nil];
            } else if (!keepAboveHost && !paneIsPresented((CGWindowID)game.windowNumber, overview, getpid(), NO, fullScreen)) {
                [game orderWindow:placement relativeTo:overview];
            }
            if (!wasShown) {
                // Ordering or activating a hidden game can move its native
                // window. Let AppKit finish that work before exposing a frame.
                if (visibility == MWPaneHidden) {
                    visibility = MWPaneOrdering;
                    return;
                }
                if (!game.isVisible || !framesMatch(game.frame, frame) || !paneIsAtFrame(game, frame)) {
                    return;
                }
                restoreWindowOpacity(game);
                visibility = MWPaneShown;
            }
            BOOL shouldResume = preview.phase == MWLivePaneResume && preview.token != resumedToken;
            if ((selection.revision != presentedRevision || shouldResume) &&
                !underlayNeedsOrdering &&
                paneIsAtFrame(game, frame) &&
                (underPalette || paneIsPresented((CGWindowID)game.windowNumber, overview, getpid(), NO, fullScreen))) {
                if (selection.revision != presentedRevision) {
                    NSString *presentation = [NSString stringWithFormat:@"%llu %u\n", selection.revision, (CGWindowID)game.windowNumber];
                    if ([presentation writeToFile:presentedPath atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
                        presentedRevision = selection.revision;
                    }
                }
                if (shouldResume) {
                    NSString *ack = [NSString stringWithFormat:@"%llu\n", preview.token];
                    if ([ack writeToFile:resumedPath atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
                        resumedToken = preview.token;
                        [liveCapture stop];
                        liveCapture = nil;
                    }
                }
            }
        };
        dispatch_source_set_event_handler(timer, placePane);
        NSString *notificationName = [NSString stringWithFormat:@"com.minecraft-workspace.geometry.%d", launcherPID];
        int token;
        if (notify_register_dispatch(notificationName.UTF8String, &token, dispatch_get_main_queue(),
                                     ^(__unused int _) { placePane(); }) == NOTIFY_STATUS_OK) {
            geometryNotification = token;
        }
        NSString *keybindingsName = [NSString stringWithFormat:@"com.minecraft-workspace.keybindings.%d", launcherPID];
        if (notify_register_dispatch(keybindingsName.UTF8String, &token, dispatch_get_main_queue(),
                                     ^(__unused int _) { shortcutBindings = readShortcutBindings(keybindingsPath); }) == NOTIFY_STATUS_OK) {
            keybindingsNotification = token;
        }
        NSString *thumbnailName = [NSString stringWithFormat:@"com.minecraft-workspace.thumbnail.%d.%d", launcherPID, getpid()];
        if (notify_register_dispatch(thumbnailName.UTF8String, &token, dispatch_get_main_queue(),
                                     ^(__unused int _) {
            if (managedWindow && !liveCapture) {
                double now = NSProcessInfo.processInfo.systemUptime;
                requestThumbnail(managedWindow, thumbnailPath, now);
                thumbnailRefreshAt = now + 2;
            }
        }) == NOTIFY_STATUS_OK) {
            thumbnailNotification = token;
        }
        shortcutBindings = readShortcutBindings(keybindingsPath);
        dispatch_resume(timer);
    });
    return 0;
}
