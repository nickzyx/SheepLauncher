#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
#include <libproc.h>
#include <notify.h>
#include <signal.h>

#include "dock_tile_preferences.h"
#include "live_pane.h"
#include "pane_corners.h"
#include "shortcut_keys.h"

bool mw_copy_screenshots(const char *const *paths, size_t count, bool image) {
    if (count == 0 || (image && count != 1)) {
        return false;
    }
    NSMutableArray<id<NSPasteboardWriting>> *items = [NSMutableArray array];
    for (size_t index = 0; index < count; ++index) {
        NSString *path = [NSString stringWithUTF8String:paths[index]];
        if (!path || ![[NSFileManager.defaultManager attributesOfItemAtPath:path error:nil].fileType isEqual:NSFileTypeRegular]) {
            return false;
        }
        NSURL *url = [NSURL fileURLWithPath:path];
        if (image) {
            NSImage *picture = [[NSImage alloc] initWithContentsOfURL:url];
            if (!picture.isValid) {
                return false;
            }
            [items addObject:picture];
        } else {
            [items addObject:url];
        }
    }
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    [board clearContents];
    return [board writeObjects:items];
}

bool mw_reduce_motion(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

@interface NSWindow (MWKeyAppearance)
- (BOOL)hasKeyAppearance;
- (void)_sendForcedWindowChangedKeyState;
@end

static __weak NSWindow *boundOverview;
static __weak NSView *boundOverviewView;
static NSDictionary<NSNumber *, NSValue *> *selectedPanes;
static BOOL overviewWasBound;
static pid_t backendPID;

typedef uint8_t (^MWLibraryURLDropHandler)(uint8_t, double, double, const char *const *, size_t);

@interface MWLibraryURLDrop : NSObject
@property (nonatomic, copy) MWLibraryURLDropHandler handler;
@property (nonatomic) NSDragOperation operation;
@end

@implementation MWLibraryURLDrop
@end

static char libraryURLDropKey;
static NSDragOperation (*originalDragEntered)(id, SEL, id);
static NSDragOperation (*originalDragUpdated)(id, SEL, id);
static BOOL (*originalDragSubmitted)(id, SEL, id);
static void (*originalDragExited)(id, SEL, id);
static void (*originalDragConcluded)(id, SEL, id);

static NSPoint mw_url_drop_position(NSWindow *window, id<NSDraggingInfo> sender) {
    NSPoint location = sender.draggingLocation;
    return NSMakePoint(location.x, NSHeight(window.contentView.frame) - location.y);
}

static NSDragOperation mw_url_drag_entered(NSWindow *window, SEL selector, id<NSDraggingInfo> sender) {
    MWLibraryURLDrop *drop = objc_getAssociatedObject(window, &libraryURLDropKey);
    if (!drop) return originalDragEntered(window, selector, sender);
    drop.operation = NSDragOperationNone;
    NSPasteboard *board = sender.draggingPasteboard;
    __attribute__((objc_precise_lifetime)) NSMutableArray<NSString *> *urls = [NSMutableArray array];
    BOOL containsRemoteURL = NO;
    for (NSPasteboardItem *item in board.pasteboardItems) {
        NSString *url = [item stringForType:NSPasteboardTypeURL] ?: [item stringForType:NSPasteboardTypeFileURL];
        if (url.length) {
            [urls addObject:url];
            containsRemoteURL |= ![NSURL URLWithString:url].isFileURL;
        }
    }

    if (!urls.count || (!containsRemoteURL && [board availableTypeFromArray:@[@"NSFilenamesPboardType"]])) {
        return originalDragEntered(window, selector, sender);
    }

    NSDragOperation allowed = sender.draggingSourceOperationMask;
    NSDragOperation operation = allowed & NSDragOperationCopy ? NSDragOperationCopy
        : allowed & NSDragOperationLink ? NSDragOperationLink
        : allowed & NSDragOperationGeneric ? NSDragOperationGeneric
        : NSDragOperationNone;
    if (operation == NSDragOperationNone) return operation;

    size_t count = urls.count;
    __attribute__((objc_precise_lifetime)) NSMutableData *storage =
        [NSMutableData dataWithLength:count * sizeof(const char *)];
    const char **items = storage.mutableBytes;
    for (size_t index = 0; index < count; index++) {
        items[index] = urls[index].UTF8String;
        if (!items[index]) return NSDragOperationNone;
    }
    NSPoint point = mw_url_drop_position(window, sender);
    if (drop.handler(0, point.x, point.y, items, count)) drop.operation = operation;
    return drop.operation;
}

static NSDragOperation mw_url_drag_updated(NSWindow *window, SEL selector, id<NSDraggingInfo> sender) {
    MWLibraryURLDrop *drop = objc_getAssociatedObject(window, &libraryURLDropKey);
    if (drop.operation != NSDragOperationNone) {
        NSPoint point = mw_url_drop_position(window, sender);
        return drop.handler(1, point.x, point.y, NULL, 0) ? drop.operation : NSDragOperationNone;
    }
    return originalDragUpdated(window, selector, sender);
}

static BOOL mw_url_drag_submitted(NSWindow *window, SEL selector, id<NSDraggingInfo> sender) {
    MWLibraryURLDrop *drop = objc_getAssociatedObject(window, &libraryURLDropKey);
    if (drop.operation != NSDragOperationNone) {
        NSPoint point = mw_url_drop_position(window, sender);
        BOOL handled = drop.handler(2, point.x, point.y, NULL, 0);
        drop.handler(3, 0, 0, NULL, 0);
        return handled;
    }
    return originalDragSubmitted(window, selector, sender);
}

static void mw_url_drag_ended(NSWindow *window, SEL selector, id<NSDraggingInfo> sender) {
    MWLibraryURLDrop *drop = objc_getAssociatedObject(window, &libraryURLDropKey);
    if (drop.operation != NSDragOperationNone) {
        drop.operation = NSDragOperationNone;
        drop.handler(3, 0, 0, NULL, 0);
        return;
    }
    void (*original)(id, SEL, id) = selector == @selector(draggingExited:) ? originalDragExited : originalDragConcluded;
    original(window, selector, sender);
}

void mw_accept_library_url_drops(void *nativeView, MWLibraryURLDropHandler handler) {
    NSWindow *window = [(__bridge NSView *)nativeView window];
    if (!window || objc_getAssociatedObject(window, &libraryURLDropKey)) return;

    Class windowClass = NSClassFromString(@"GPUIWindow");
    if (!windowClass || ![window isKindOfClass:windowClass]) return;

    static BOOL installed;
    if (!installed) {
        SEL selectors[] = {@selector(draggingEntered:), @selector(draggingUpdated:), @selector(performDragOperation:),
                           @selector(draggingExited:), @selector(concludeDragOperation:)};
        IMP replacements[] = {(IMP)mw_url_drag_entered, (IMP)mw_url_drag_updated, (IMP)mw_url_drag_submitted,
                              (IMP)mw_url_drag_ended, (IMP)mw_url_drag_ended};
        Method originals[sizeof(selectors) / sizeof(selectors[0])];
        for (size_t index = 0; index < sizeof(selectors) / sizeof(selectors[0]); index++) {
            originals[index] = class_getInstanceMethod(windowClass, selectors[index]);
            if (!originals[index]) return;
        }
        originalDragEntered = (void *)method_getImplementation(originals[0]);
        originalDragUpdated = (void *)method_getImplementation(originals[1]);
        originalDragSubmitted = (void *)method_getImplementation(originals[2]);
        originalDragExited = (void *)method_getImplementation(originals[3]);
        originalDragConcluded = (void *)method_getImplementation(originals[4]);

        for (size_t index = 0; index < sizeof(selectors) / sizeof(selectors[0]); index++) {
            class_replaceMethod(windowClass, selectors[index], replacements[index], method_getTypeEncoding(originals[index]));
        }
        installed = YES;
    }

    MWLibraryURLDrop *drop = [MWLibraryURLDrop new];
    drop.handler = handler;
    objc_setAssociatedObject(window, &libraryURLDropKey, drop, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    [window registerForDraggedTypes:@[@"NSFilenamesPboardType", NSPasteboardTypeURL, NSPasteboardTypeFileURL]];
}

void mw_set_backend_pid(pid_t pid) {
    backendPID = pid;
}

static char settingsWindowDelegateKey;

static void mw_anchor_settings_drawable(CALayer* layer, BOOL bottom) {
    CALayerContentsGravity gravity = bottom == layer.contentsAreFlipped ? kCAGravityTopLeft : kCAGravityBottomLeft;
    if (!layer || [layer.contentsGravity isEqualToString:gravity])
        return;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.contentsGravity = gravity;
    [CATransaction commit];
}

@interface MWSettingsWindowDelegate : NSObject <NSWindowDelegate>
@property (nonatomic, weak) id<NSWindowDelegate> gpuiDelegate;
@property(nonatomic, weak) CALayer* settingsDrawable;
@property (nonatomic) NSWindowLevel normalLevel;
@end

static BOOL mw_forwards_window_method(id delegate, SEL selector) {
    Method method = class_getInstanceMethod(object_getClass(delegate), selector);
    if (!method) return NO;
    return ![delegate isKindOfClass:NSWindow.class] || method != class_getInstanceMethod(NSWindow.class, selector);
}

@implementation MWSettingsWindowDelegate
- (BOOL)respondsToSelector:(SEL)selector {
    return [super respondsToSelector:selector] || mw_forwards_window_method(self.gpuiDelegate, selector);
}

- (id)forwardingTargetForSelector:(SEL)selector {
    id delegate = self.gpuiDelegate;
    return mw_forwards_window_method(delegate, selector) ? delegate : [super forwardingTargetForSelector:selector];
}

- (NSRect)windowWillUseStandardFrame:(NSWindow *)window defaultFrame:(NSRect)frame {
    frame.origin.x = NSMinX(window.frame);
    frame.size.width = NSWidth(window.frame);
    return frame;
}

- (void)updateLevel:(NSWindow *)window {
    NSWindowLevel level = self.normalLevel;
    if (window.isKeyWindow && boundOverview && selectedPanes.count) {
        level = MAX(level, boundOverview.level + 2);
    }
    if (window.level != level) window.level = level;
}

- (void)keyChanged:(NSNotification *)notification {
    NSWindow *window = notification.object;
    if (window.delegate == self && window.isVisible) {
        [self updateLevel:window];
    }
}

- (void)liveResizeStarted:(NSNotification*)notification {
    NSWindow* window = notification.object;
    CGFloat topDistance = NSHeight(window.frame) - window.mouseLocationOutsideOfEventStream.y;
    mw_anchor_settings_drawable(self.settingsDrawable, topDistance <= 14.0);
}

- (void)liveResizeEnded:(NSNotification*)notification {
    mw_anchor_settings_drawable(self.settingsDrawable, NO);
}

- (void)detachFromWindow:(NSWindow *)window {
    mw_anchor_settings_drawable(self.settingsDrawable, NO);
    [NSNotificationCenter.defaultCenter removeObserver:self name:nil object:window];
    if (window.delegate == self) {
        window.delegate = self.gpuiDelegate;
    }
    objc_setAssociatedObject(window, &settingsWindowDelegateKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

- (void)windowClosing:(NSNotification *)notification {
    [self detachFromWindow:notification.object];
}
@end

void mw_prepare_settings_windows_for_shutdown(void) {
    for (NSWindow *window in NSApp.windows) {
        MWSettingsWindowDelegate *delegate = objc_getAssociatedObject(window, &settingsWindowDelegateKey);
        [delegate detachFromWindow:window];
    }
}

static void mw_place_settings_titlebar_buttons(NSWindow* window) {
    NSButton* close = [window standardWindowButton:NSWindowCloseButton];
    NSView* frame = window.contentView.superview;
    SEL setHeight = NSSelectorFromString(@"setCustomTitlebarHeight:");
    SEL getOffset = NSSelectorFromString(@"standardWindowButtonGroupOffset");
    SEL setOffset = NSSelectorFromString(@"setStandardWindowButtonGroupOffset:");
    if (!close || ![frame respondsToSelector:setHeight] || ![window respondsToSelector:getOffset] || ![window respondsToSelector:setOffset])
        return;

    void (*setTitlebarHeight)(id, SEL, CGFloat) = (void*)[frame methodForSelector:setHeight];
    CGSize (*buttonGroupOffset)(id, SEL) = (void*)[window methodForSelector:getOffset];
    void (*setButtonGroupOffset)(id, SEL, CGSize) = (void*)[window methodForSelector:setOffset];
    NSRect buttonFrame = [close convertRect:close.bounds toView:nil];
    CGSize offset = buttonGroupOffset(window, getOffset);
    setTitlebarHeight(frame, setHeight, NSHeight(buttonFrame) + 38.0);
    setButtonGroupOffset(window, setOffset, CGSizeMake(offset.width + 20.0 - NSMinX(buttonFrame), 0.0));
}

void mw_configure_settings_window(void* nativeView, bool positionTitlebarButtons, double maxWidth) {
    NSView* view = (__bridge NSView*)nativeView;
    NSWindow* window = view.window;
    if (!window) return;
    NSWindowCollectionBehavior behavior = window.collectionBehavior;
    behavior &= ~(NSWindowCollectionBehaviorFullScreenPrimary | NSWindowCollectionBehaviorFullScreenNone |
                  NSWindowCollectionBehaviorFullScreenAllowsTiling);
    window.collectionBehavior = behavior | NSWindowCollectionBehaviorFullScreenAuxiliary |
                                NSWindowCollectionBehaviorFullScreenDisallowsTiling;
    window.maxSize = NSMakeSize(maxWidth, window.maxSize.height);

    if (objc_getAssociatedObject(window, &settingsWindowDelegateKey)) return;
    MWSettingsWindowDelegate *delegate = [[MWSettingsWindowDelegate alloc] init];
    delegate.gpuiDelegate = window.delegate;
    delegate.normalLevel = window.level;
    objc_setAssociatedObject(window, &settingsWindowDelegateKey, delegate, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    window.delegate = delegate;
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:delegate selector:@selector(keyChanged:) name:NSWindowDidBecomeKeyNotification object:window];
    [center addObserver:delegate selector:@selector(keyChanged:) name:NSWindowDidResignKeyNotification object:window];
    [center addObserver:delegate selector:@selector(windowClosing:) name:NSWindowWillCloseNotification object:window];
    if (positionTitlebarButtons) {
        CALayer* layer = view.layer;
        if ([layer isKindOfClass:CAMetalLayer.class]) {
            delegate.settingsDrawable = layer;
            mw_anchor_settings_drawable(layer, NO);
            [center addObserver:delegate selector:@selector(liveResizeStarted:) name:NSWindowWillStartLiveResizeNotification object:window];
            [center addObserver:delegate selector:@selector(liveResizeEnded:) name:NSWindowDidEndLiveResizeNotification object:window];
        }
        mw_place_settings_titlebar_buttons(window);
    }
    [delegate updateLevel:window];
}

static void mw_publish_dock_icon(NSBundle *bundle, NSString *iconID) {
    NSString *identifier = bundle.bundleIdentifier;
    if (!identifier || ![bundle objectForInfoDictionaryKey:@"NSDockTilePlugIn"]) return;

    CFStringRef domain = (__bridge CFStringRef)identifier;
    CFPreferencesSetValue(SHEEP_DOCK_TILE_ICON_KEY, (__bridge CFStringRef)iconID, domain,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    if (CFPreferencesSynchronize(domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost)) {
        [NSDistributedNotificationCenter.defaultCenter postNotificationName:SHEEP_DOCK_TILE_CHANGED
            object:identifier userInfo:nil deliverImmediately:YES];
    }
}

void mw_set_dock_icon(const uint8_t *bytes, size_t length, const uint8_t *idBytes, size_t idLength) {
    NSBundle *bundle = NSBundle.mainBundle;
    bool systemDefault = idLength == 0;
    if (systemDefault && ([bundle objectForInfoDictionaryKey:@"CFBundleIconName"] ||
                          [bundle objectForInfoDictionaryKey:@"CFBundleIconFile"])) {
        NSApp.applicationIconImage = nil;
        mw_publish_dock_icon(bundle, nil);
        return;
    }
    NSImage *icon = [[NSImage alloc] initWithData:[NSData dataWithBytes:bytes length:length]];
    if (icon.isValid) {
        NSApp.applicationIconImage = icon;
        NSString *iconID = systemDefault ? nil : [[NSString alloc] initWithBytes:idBytes
            length:idLength encoding:NSUTF8StringEncoding];
        mw_publish_dock_icon(bundle, iconID);
    }
}

bool mw_copy_application_icon(uint8_t *pixels, size_t side) {
    NSRect bounds = NSMakeRect(0, 0, side, side);
    CGImageRef image = [NSApp.applicationIconImage CGImageForProposedRect:&bounds context:nil hints:nil];
    if (!image) return false;

    CGColorSpaceRef colorSpace = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef context = CGBitmapContextCreate(pixels, side, side, 8, side * 4, colorSpace,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(colorSpace);
    if (!context) return false;
    CGContextSetInterpolationQuality(context, kCGInterpolationHigh);
    CGContextDrawImage(context, CGRectMake(0, 0, side, side), image);
    CGContextRelease(context);
    return true;
}

void mw_bind_overview_window(void *nativeView) {
    NSView *view = (__bridge NSView *)nativeView;
    boundOverview = view.window;
    boundOverviewView = view;
    overviewWasBound = boundOverview != nil;
}

static NSWindow *overviewWindow(void) {
    if (overviewWasBound) {
        return boundOverview;
    }
    return NSApp.keyWindow ?: NSApp.mainWindow ?: NSApp.windows.firstObject;
}

@interface NSObject (SheepGlassFilter)
+ (id)filterWithType:(NSString *)type;
@end

static char glassBaseRadius;

typedef struct CAColorMatrix {
    float m11, m12, m13, m14, m15;
    float m21, m22, m23, m24, m25;
    float m31, m32, m33, m34, m35;
    float m41, m42, m43, m44, m45;
} CAColorMatrix;

static BOOL updateGlassColor(NSMutableArray *filters, float saturation, float brightness) {
    NSUInteger index = NSNotFound;
    for (NSUInteger i = 0; i < filters.count; ++i) {
        if ([[filters[i] valueForKey:@"name"] isEqual:@"SheepGlassColor"]) {
            index = i;
            break;
        }
    }
    if (saturation == 1.0f && brightness == 0.0f) {
        if (index == NSNotFound) return NO;
        [filters removeObjectAtIndex:index];
        return YES;
    }
    float red = 0.2126f * (1.0f - saturation);
    float green = 0.7152f * (1.0f - saturation);
    float blue = 0.0722f * (1.0f - saturation);
    CAColorMatrix matrix = {
        red + saturation, green, blue, 0, brightness,
        red, green + saturation, blue, 0, brightness,
        red, green, blue + saturation, 0, brightness,
        0, 0, 0, 1, 0,
    };
    NSValue *value = [NSValue valueWithBytes:&matrix objCType:@encode(CAColorMatrix)];
    if (index != NSNotFound && [[filters[index] valueForKey:@"inputColorMatrix"] isEqual:value]) return NO;
    id filter = [NSClassFromString(@"CAFilter") filterWithType:@"colorMatrix"];
    if (!filter) return NO;
    [filter setValue:@"SheepGlassColor" forKey:@"name"];
    [filter setValue:value forKey:@"inputColorMatrix"];
    if (index == NSNotFound) {
        [filters addObject:filter];
    } else {
        filters[index] = filter;
    }
    return YES;
}

static void adjustGlassLayer(CALayer *layer, float blur, float saturation, float brightness) {
    if ([layer isKindOfClass:NSClassFromString(@"CABackdropLayer")]) {
        @try {
            NSMutableArray *filters = [NSMutableArray arrayWithArray:layer.filters ?: @[]];
            BOOL changed = NO;
            for (NSUInteger index = 0; index < filters.count; ++index) {
                id filter = filters[index];
                if (![[filter description] localizedCaseInsensitiveContainsString:@"gaussianBlur"]) continue;
                NSNumber *radius = [filter valueForKey:@"inputRadius"];
                if (![radius isKindOfClass:NSNumber.class]) continue;
                NSNumber *base = objc_getAssociatedObject(layer, &glassBaseRadius);
                if (!base) {
                    base = radius;
                    objc_setAssociatedObject(layer, &glassBaseRadius, base, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                }
                float target = base.floatValue * blur;
                if (radius.floatValue != target) {
                    id adjusted = [filter copy];
                    [adjusted setValue:@(target) forKey:@"inputRadius"];
                    filters[index] = adjusted;
                    changed = YES;
                }
                break;
            }
            changed |= updateGlassColor(filters, saturation, brightness);
            if (changed) layer.filters = filters;
        } @catch (NSException *exception) {
        }
    }
    for (CALayer *child in layer.sublayers) adjustGlassLayer(child, blur, saturation, brightness);
}

void mw_adjust_glass(float blur, float saturation, float brightness) {
    static float pendingBlur, pendingSaturation, pendingBrightness;
    static BOOL queued;
    pendingBlur = blur;
    pendingSaturation = saturation;
    pendingBrightness = brightness;
    if (queued) return;
    queued = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
        queued = NO;
        NSView *content = boundOverview.contentView;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        for (NSView *view in content.subviews) {
            if ([view isKindOfClass:NSVisualEffectView.class]) {
                adjustGlassLayer(view.layer, pendingBlur, pendingSaturation, pendingBrightness);
            }
        }
        [CATransaction commit];
    });
}

void mw_mask_game_blur(const float (*rects)[4], size_t count, float top, float radius) {
    static CAShapeLayer *mask;
    NSView *content = boundOverview.contentView;
    for (NSView *view in content.subviews) {
        if (![view isKindOfClass:NSVisualEffectView.class]) continue;
        CALayer *layer = view.layer;
        if (!layer || (layer.mask && layer.mask != mask)) continue;
        if (!count) {
            if (layer.mask == mask) layer.mask = nil;
            return;
        }
        if (!mask) {
            mask = [CAShapeLayer layer];
            mask.fillRule = kCAFillRuleEvenOdd;
        }
        CGMutablePathRef path = CGPathCreateMutable();
        CGPathAddRect(path, NULL, layer.bounds);
        for (size_t i = 0; i < count; ++i) {
            const float *r = rects[i];
            NSRect rect = NSMakeRect(r[0], content.isFlipped ? top + r[1] : NSHeight(content.bounds) - top - r[3],
                                     r[2] - r[0], r[3] - r[1]);
            CGRect opening = [view convertRectToLayer:[view convertRect:rect fromView:content]];
            CGFloat corner = MIN(radius, MIN(CGRectGetWidth(opening), CGRectGetHeight(opening)) / 2);
            if (corner <= 0) {
                CGPathAddRect(path, NULL, opening);
                continue;
            }
            NSPoint bottomPoint = NSMakePoint(NSMidX(rect), content.isFlipped ? NSMaxY(rect) : NSMinY(rect));
            CGPoint layerBottom = [view convertPointToLayer:[view convertPoint:bottomPoint fromView:content]];
            BOOL bottomIsMaxY = layerBottom.y > CGRectGetMidY(opening);
            CGFloat bottom = bottomIsMaxY ? CGRectGetMaxY(opening) : CGRectGetMinY(opening);
            CGFloat header = bottomIsMaxY ? CGRectGetMinY(opening) : CGRectGetMaxY(opening);
            CGFloat left = CGRectGetMinX(opening), right = CGRectGetMaxX(opening);
            CGPathMoveToPoint(path, NULL, left, header);
            CGPathAddLineToPoint(path, NULL, right, header);
            CGPathAddArcToPoint(path, NULL, right, bottom, left, bottom, corner);
            CGPathAddArcToPoint(path, NULL, left, bottom, left, header, corner);
            CGPathCloseSubpath(path);
        }
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        mask.frame = layer.bounds;
        mask.path = path;
        if (layer.mask != mask) layer.mask = mask;
        [CATransaction commit];
        CGPathRelease(path);
        return;
    }
}

static NSColor *hintColor(uint32_t rgba) {
    return [NSColor colorWithSRGBRed:(rgba >> 24) / 255.0 green:((rgba >> 16) & 255) / 255.0
                                blue:((rgba >> 8) & 255) / 255.0 alpha:(rgba & 255) / 255.0];
}

bool mw_pane_hint(const char *text, double x, double y, float opacity, uint32_t bg, uint32_t ink, uint32_t border) {
    static NSPanel *panel;
    static NSTextField *label;
    NSWindow *host = boundOverview;
    if (!text || !host.isVisible || !host.isOnActiveSpace || host.isMiniaturized) {
        if (panel.parentWindow) [panel.parentWindow removeChildWindow:panel];
        [panel orderOut:nil];
        return false;
    }
    if (!panel) {
        panel = [[NSPanel alloc] initWithContentRect:NSZeroRect
            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
            backing:NSBackingStoreBuffered defer:NO];
        panel.opaque = NO;
        panel.backgroundColor = NSColor.clearColor;
        panel.ignoresMouseEvents = YES;
        panel.hidesOnDeactivate = NO;
        panel.hasShadow = NO;
        panel.animationBehavior = NSWindowAnimationBehaviorNone;
        panel.collectionBehavior = NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
        panel.contentView.wantsLayer = YES;
        panel.contentView.layer.cornerRadius = 6;
        panel.contentView.layer.borderWidth = 1;
        label = [NSTextField labelWithString:@""];
        label.font = [NSFont systemFontOfSize:11];
        [panel.contentView addSubview:label];
    }
    label.stringValue = [NSString stringWithUTF8String:text];
    label.textColor = hintColor(ink);
    [label sizeToFit];
    [label setFrameOrigin:NSMakePoint(9, 6)];
    panel.contentView.layer.backgroundColor = hintColor(bg).CGColor;
    panel.contentView.layer.borderColor = hintColor(border).CGColor;
    NSView *view = host.contentView;
    CGFloat w = ceil(NSWidth(label.frame)) + 18, h = ceil(NSHeight(label.frame)) + 12;
    x = MAX(2, MIN(round(x - w / 2), NSWidth(view.bounds) - w - 2));
    if (y + h > NSHeight(view.bounds)) y -= h + 42;
    NSRect rect = NSMakeRect(x, view.isFlipped ? y : NSHeight(view.bounds) - y - h, w, h);
    [panel setFrame:[host convertRectToScreen:[view convertRect:rect toView:nil]] display:YES];
    panel.alphaValue = opacity;
    if (panel.parentWindow != host) {
        [host addChildWindow:panel ordered:NSWindowAbove];
    }
    if (panel.level != host.level + 2) panel.level = host.level + 2;
    return true;
}

void mw_set_tab_preview_bounds(double x, double y, double width, double height, double radius) {
    static char previewMaskKey;
    static char previewAlphaKey;
    static BOOL masked;
    NSWindow *window = boundOverview;
    BOOL preview = width > 0 && height > 0 && !(window.styleMask & NSWindowStyleMaskFullScreen);
    if (!preview && !masked) return;

    NSView *content = window.contentView;
    NSRect card = NSMakeRect(x, content.isFlipped ? y : NSHeight(content.bounds) - y - height, width, height);
    masked = NO;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    for (NSWindowButton kind = NSWindowCloseButton; kind <= NSWindowZoomButton; kind++) {
        NSButton *button = [window standardWindowButton:kind];
        if (!button) continue;
        CAShapeLayer *mask = objc_getAssociatedObject(button, &previewMaskKey);
        NSNumber *alpha = objc_getAssociatedObject(button, &previewAlphaKey);
        NSRect local = preview && button.window == window ? [button convertRect:card fromView:content] : NSZeroRect;
        if (!NSIntersectsRect(button.bounds, local)) {
            if (mask) {
                if (button.layer.mask == mask) button.layer.mask = nil;
                objc_setAssociatedObject(button, &previewMaskKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
            }
            if (alpha) {
                button.alphaValue = alpha.doubleValue;
                objc_setAssociatedObject(button, &previewAlphaKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
            }
            continue;
        }

        masked = YES;
        CALayer *layer = button.layer;
        if (!layer || alpha || (layer.mask && layer.mask != mask)) {
            if (!alpha) {
                objc_setAssociatedObject(button, &previewAlphaKey, @(button.alphaValue), OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                button.alphaValue = 0;
            }
            continue;
        }
        if (!mask) {
            mask = [CAShapeLayer layer];
            mask.fillRule = kCAFillRuleEvenOdd;
            objc_setAssociatedObject(button, &previewMaskKey, mask, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
        mask.frame = layer.bounds;
        CGMutablePathRef path = CGPathCreateMutable();
        CGPathAddRect(path, NULL, mask.bounds);
        CGPathAddRoundedRect(path, NULL, [button convertRectToLayer:local], radius, radius);
        mask.path = path;
        CGPathRelease(path);
        if (layer.mask != mask) layer.mask = mask;
    }
    [CATransaction commit];
}

uint32_t mw_system_accent(void) {
    NSColor *accent = [NSColor.controlAccentColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    if (!accent) return UINT32_MAX;
    return ((uint32_t)lround(accent.redComponent * 255) << 16)
        | ((uint32_t)lround(accent.greenComponent * 255) << 8)
        | (uint32_t)lround(accent.blueComponent * 255);
}

bool mw_system_light(void) {
    NSString *style = [NSUserDefaults.standardUserDefaults persistentDomainForName:NSGlobalDomain][@"AppleInterfaceStyle"];
    return ![style isEqualToString:@"Dark"];
}

uint32_t mw_overview_window_id(void) {
    return (uint32_t)MAX(0, overviewWindow().windowNumber);
}

bool mw_fit_overview_content(double *width, double *height, bool maximized) {
    NSWindow *window = overviewWindow();
    NSScreen *screen = window.screen;
    if (!screen || window.zoomed || window.miniaturized || (window.styleMask & NSWindowStyleMaskFullScreen)) {
        return false;
    }

    NSRect visible = screen.visibleFrame;
    NSSize maxSize = [window contentRectForFrameRect:visible].size;
    NSSize minSize = window.contentMinSize;
    NSSize content = maximized ? maxSize :
        NSMakeSize(MIN(MAX(*width, minSize.width), maxSize.width),
                   MIN(MAX(*height, minSize.height), maxSize.height));
    NSRect current = window.frame;
    NSRect frame = [window frameRectForContentRect:(NSRect){NSZeroPoint, content}];
    frame.origin.x = MIN(MAX(NSMinX(current), NSMinX(visible)), NSMaxX(visible) - NSWidth(frame));
    frame.origin.y = MIN(MAX(NSMaxY(current) - NSHeight(frame), NSMinY(visible)), NSMaxY(visible) - NSHeight(frame));

    *width = content.width;
    *height = content.height;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (overviewWindow() == window && !window.zoomed && !window.miniaturized &&
            !(window.styleMask & NSWindowStyleMaskFullScreen)) {
            [window setFrame:frame display:YES];
        }
    });
    return true;
}

pid_t mw_frontmost_pid(void) {
    return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
}

void *mw_observe_pane_focus(void (^callback)(pid_t)) {
    id observer = [NSWorkspace.sharedWorkspace.notificationCenter
        addObserverForName:NSWorkspaceDidActivateApplicationNotification object:nil
        queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
            NSRunningApplication *application = note.userInfo[NSWorkspaceApplicationKey];
            callback(application.processIdentifier);
        }];
    return (__bridge_retained void *)observer;
}

void mw_stop_observing_pane_focus(void *observer) {
    if (observer) {
        [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:(__bridge_transfer id)observer];
    }
}

uint32_t mw_listen_for_shortcut(const char *name, int *token, notify_handler_t handler) {
    return notify_register_dispatch(name, token, dispatch_get_main_queue(), handler);
}

void mw_keybindings_changed(void) {
    NSString *name = [NSString stringWithFormat:@"com.minecraft-workspace.keybindings.%d", getpid()];
    notify_post(name.UTF8String);
}

void mw_yield_to_game(pid_t pid) {
    if (@available(macOS 14, *)) {
        NSRunningApplication *game = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (game && NSApp.isActive) {
            [NSApp yieldActivationToApplication:game];
        }
    }
}

static __weak NSWindow *geometryWindow;
static NSTimer *geometryTimer;
static NSString *geometryFile;
static NSString *selectionFile;
static NSString *lastGeometry;
static CGFloat paneTopInset;
static NSArray *geometryObservers;

@interface MWLivePaneView : NSView
@end

@implementation MWLivePaneView
- (NSView *)hitTest:(__unused NSPoint)point {
    return nil;
}
@end

@interface MWLivePresentation : NSObject {
@public
    MWLiveReader reader;
    CGImageRef preparedImage;
}
@property pid_t pid;
@property NSRect bounds;
@property MWLivePanePhase phase;
@property unsigned long long token;
@property CFTimeInterval deadline;
@property (copy) NSString *streamPath;
@property (copy) NSString *resumePath;
@property (strong) MWLivePaneView *view;
@end

@implementation MWLivePresentation
- (void)dealloc {
    [_view removeFromSuperview];
    if (preparedImage) CGImageRelease(preparedImage);
    mw_live_reader_close(&reader);
}
@end

static MWTabSelection tabSelection;
static NSMutableDictionary<NSNumber *, MWLivePresentation *> *livePanes;
static NSTimer *liveFrameTimer;
static unsigned long long nextLiveToken;
static unsigned long long coldFenceTimeoutRevision;
static CFTimeInterval retryColdFenceAfter;
static BOOL windowDrag;
static BOOL windowResize;
static BOOL pointerInDragRegion;
static NSPoint prewarmPointer;

static void publishOverviewGeometry(void);

void mw_minimize_fullscreen_window(void) {
    NSWindow *window = geometryWindow ?: overviewWindow();
    if (!(window.styleMask & NSWindowStyleMaskFullScreen)) {
        [window miniaturize:nil];
        return;
    }

    static __weak NSWindow *pendingWindow;
    static id exitObserver;
    if (pendingWindow == window) {
        return;
    }
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    if (exitObserver) {
        [center removeObserver:exitObserver];
    }
    pendingWindow = window;
    exitObserver = [center addObserverForName:NSWindowDidExitFullScreenNotification
        object:window queue:nil usingBlock:^(NSNotification *note) {
            [NSNotificationCenter.defaultCenter removeObserver:exitObserver];
            exitObserver = nil;
            pendingWindow = nil;
            __weak NSWindow *exited = note.object;
            dispatch_async(dispatch_get_main_queue(), ^{
                [exited miniaturize:nil];
            });
        }];
    [window toggleFullScreen:nil];
}

static BOOL workspaceIsFrontmost;
static BOOL (*nativeKeyAppearance)(NSWindow *, SEL);

static BOOL workspaceKeyAppearance(NSWindow *window, SEL selector) {
    if (window == geometryWindow && workspaceIsFrontmost && !window.attachedSheet &&
        (!NSApp.keyWindow || NSApp.keyWindow == window)) {
        return YES;
    }
    return nativeKeyAppearance(window, selector);
}

static void updateWorkspaceAppearance(NSRunningApplication *front) {
    pid_t pid = front.processIdentifier;
    struct proc_bsdinfo info;
    BOOL active = pid == getpid();
    if (!active && pid > 0 &&
        proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) == sizeof(info)) {
        if (info.pbi_ppid == (uint32_t)getpid()) {
            active = YES;
        } else if (backendPID > 0 && info.pbi_ppid == (uint32_t)backendPID) {
            struct proc_bsdinfo backend;
            active = proc_pidinfo(backendPID, PROC_PIDTBSDINFO, 0, &backend, sizeof(backend)) == sizeof(backend) &&
                backend.pbi_ppid == (uint32_t)getpid();
        }
    }
    if (workspaceIsFrontmost == active) {
        return;
    }
    workspaceIsFrontmost = active;
    [geometryWindow _sendForcedWindowChangedKeyState];
}

static void observeWorkspaceAppearance(NSWindow *window) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        Class cls = NSClassFromString(@"GPUIWindow");
        SEL selector = @selector(hasKeyAppearance);
        Method method = class_getInstanceMethod(cls, selector);
        if (![window isKindOfClass:cls] || !method ||
            ![window respondsToSelector:@selector(_sendForcedWindowChangedKeyState)]) {
            return;
        }
        nativeKeyAppearance = (BOOL (*)(NSWindow *, SEL))method_getImplementation(method);
        if (!class_addMethod(cls, selector, (IMP)workspaceKeyAppearance, method_getTypeEncoding(method))) {
            return;
        }
        NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
        updateWorkspaceAppearance(workspace.frontmostApplication);
        [workspace.notificationCenter addObserverForName:NSWorkspaceDidActivateApplicationNotification
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
                updateWorkspaceAppearance(note.userInfo[NSWorkspaceApplicationKey]);
            }];
    });
}

static CGFloat fullScreenMenuInset(NSWindow *window) {
    if (!(window.styleMask & NSWindowStyleMaskFullScreen) || !window.isOnActiveSpace || !NSMenu.menuBarVisible) {
        return 0;
    }
    NSView *content = window.contentView;
    NSRect bounds = [window convertRectToScreen:[content convertRect:content.bounds toView:nil]];
    CGFloat menuBottom = NSMaxY(window.screen.frame) - NSApp.mainMenu.menuBarHeight;
    return MAX(0, NSMaxY(bounds) - menuBottom);
}

static BOOL updateFullScreenMenu(NSWindow *window, BOOL fullScreen, CGFloat tabHeight) {
    static __weak NSWindow *revealedWindow;
    static NSApplicationPresentationOptions saved, revealed;
    static NSInteger trackingMenus;
    NSPoint mouse = NSEvent.mouseLocation;
    CGFloat distance = NSMaxY(window.screen.frame) - mouse.y;
    BOOL inside = fullScreen && NSApp.isActive && window.isOnActiveSpace &&
        mouse.x >= NSMinX(window.frame) && mouse.x < NSMaxX(window.frame) && distance >= 0;

    if (revealedWindow) {
        if (revealedWindow == window && inside &&
            (distance <= NSApp.mainMenu.menuBarHeight + tabHeight || trackingMenus > 0 || NSEvent.pressedMouseButtons)) {
            return NSMenu.menuBarVisible;
        }
        if (saved != revealed && (revealedWindow.styleMask & NSWindowStyleMaskFullScreen) &&
            NSApp.presentationOptions == revealed) {
            NSApp.presentationOptions = saved;
        }
        revealedWindow = nil;
    }
    NSApplicationPresentationOptions options = NSApp.presentationOptions;
    if (!inside || distance * window.screen.backingScaleFactor >= 1 || NSEvent.pressedMouseButtons) {
        return NO;
    }
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
        [center addObserverForName:NSMenuDidBeginTrackingNotification object:nil queue:nil
            usingBlock:^(__unused NSNotification *note) { trackingMenus++; }];
        [center addObserverForName:NSMenuDidEndTrackingNotification object:nil queue:nil
            usingBlock:^(__unused NSNotification *note) { if (trackingMenus > 0) trackingMenus--; }];
        [center addObserverForName:NSWindowWillExitFullScreenNotification object:nil queue:nil
            usingBlock:^(NSNotification *note) {
                if (note.object == revealedWindow) {
                    if (saved != revealed && NSApp.presentationOptions == revealed) NSApp.presentationOptions = saved;
                    revealedWindow = nil;
                }
            }];
    });
    saved = options;
    revealed = options;
    revealedWindow = window;
    if ((options & NSApplicationPresentationFullScreen) && (options & NSApplicationPresentationAutoHideMenuBar)) {
        revealed &= ~(NSApplicationPresentationAutoHideMenuBar | NSApplicationPresentationAutoHideToolbar);
        NSApp.presentationOptions = revealed;
    }
    return NSMenu.menuBarVisible;
}

bool mw_fullscreen_chrome(double tabHeight, bool *hover, double *inset) {
    NSWindow *window = geometryWindow ?: overviewWindow();
    BOOL fullScreen = (window.styleMask & NSWindowStyleMaskFullScreen) != 0;
    *hover = updateFullScreenMenu(window, fullScreen, tabHeight);
    static __weak NSWindow *passThroughTitlebar;
    NSWindow *buttons = fullScreen && NSMenu.menuBarVisible ?
        [window standardWindowButton:NSWindowCloseButton].window : nil;
    NSWindow *titlebar = buttons != window ? buttons : nil;
    if (passThroughTitlebar != titlebar) {
        passThroughTitlebar.ignoresMouseEvents = NO;
        passThroughTitlebar = nil;
        if (titlebar && !titlebar.ignoresMouseEvents) {
            titlebar.ignoresMouseEvents = YES;
            passThroughTitlebar = titlebar;
        }
    }
    if (!fullScreen) {
        return false;
    }
    *inset = fullScreenMenuInset(window);
    return true;
}

static void clearLivePanes(void) {
    [liveFrameTimer invalidate];
    liveFrameTimer = nil;
    [livePanes removeAllObjects];
}

static void readTabSelection(void) {
    NSMutableDictionary<NSNumber *, NSValue *> *panes = [NSMutableDictionary dictionary];
    tabSelection = mw_read_tab_selection(selectionFile.fileSystemRepresentation, ^(pid_t pid, CGRect bounds) {
        panes[@(pid)] = [NSValue valueWithRect:bounds];
    }, NULL);
    selectedPanes = panes;
    NSWindow *key = NSApp.keyWindow;
    if ([key.delegate isKindOfClass:MWSettingsWindowDelegate.class]) {
        [(MWSettingsWindowDelegate *)key.delegate updateLevel:key];
    }
}

static BOOL canShowLivePane(NSWindow *window) {
    return window.isVisible && window.isOnActiveSpace && !NSApp.isHidden && !window.isMiniaturized &&
        !(window.styleMask & NSWindowStyleMaskFullScreen) && !window.attachedSheet;
}

static BOOL pointerNearDragRegion(NSWindow *window, NSPoint mouse) {
    if (!NSApp.isActive && !workspaceIsFrontmost) {
        return NO;
    }
    NSRect frame = window.frame;
    const CGFloat border = 6;
    if (!NSPointInRect(mouse, NSInsetRect(frame, -border, -border))) {
        return NO;
    }
    return mouse.y >= NSMaxY(frame) - paneTopInset || mouse.y <= NSMinY(frame) + border ||
        mouse.x <= NSMinX(frame) + border || mouse.x >= NSMaxX(frame) - border;
}

static BOOL hasLivePaneInPhase(MWLivePanePhase phase) {
    for (MWLivePresentation *pane in livePanes.objectEnumerator) {
        if (pane.phase == phase) return YES;
    }
    return NO;
}

static void beginLivePrewarm(CFTimeInterval now) {
    for (NSNumber *key in selectedPanes) {
        if (livePanes[key]) continue;
        NSString *path = [NSString stringWithFormat:@"%@.live-%d", selectionFile, key.intValue];
        if (access(path.fileSystemRepresentation, F_OK) != 0) continue;
        MWLivePresentation *pane = [MWLivePresentation new];
        pane.pid = key.intValue;
        pane.bounds = selectedPanes[key].rectValue;
        pane.streamPath = path;
        pane.resumePath = [NSString stringWithFormat:@"%@.resumed-%d", selectionFile, pane.pid];
        do {
            pane.token = ++nextLiveToken;
        } while (!pane.token);
        pane.phase = MWLivePanePrewarm;
        pane.deadline = now + 0.55;
        livePanes[key] = pane;
    }
}

static CGImageRef readLiveImage(MWLivePresentation *pane) {
    if (!mw_live_reader_open(&pane->reader, pane.streamPath.fileSystemRepresentation)) return NULL;
    return mw_live_read_image(&pane->reader, pane.token);
}

static void updateLiveImages(void) {
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    for (MWLivePresentation *pane in livePanes.objectEnumerator) {
        if (!pane.view) continue;
        CGImageRef image = readLiveImage(pane);
        if (image) {
            pane.view.layer.contents = (__bridge id)image;
            CGImageRelease(image);
        }
    }
    [CATransaction commit];
}

static NSRect livePaneBounds(NSView *content, NSRect rect) {
    NSRect bounds = content.bounds;
    CGFloat topInset = paneTopInset + fullScreenMenuInset(content.window);
    NSRect area = NSMakeRect(NSMinX(bounds) + 1, NSMinY(bounds) + (content.isFlipped ? topInset : 1),
        MAX(0, NSWidth(bounds) - 2), MAX(0, NSHeight(bounds) - topInset - 1));
    return mw_pane_rect(area, rect, content.isFlipped);
}

typedef enum : uint8_t {
    MWPaneResizeCursorNone = 0,
    MWPaneResizeCursorColumn = 1,
    MWPaneResizeCursorRow = 2,
    MWPaneResizeCursorUpLeftDownRight = 3,
    MWPaneResizeCursorUpRightDownLeft = 4,
} MWPaneResizeCursor;

@interface NSCursor (MWLegacyFrameResize)
+ (NSCursor *)_windowResizeNorthWestSouthEastCursor;
+ (NSCursor *)_windowResizeNorthEastSouthWestCursor;
@end

static NSCursor *nativePaneResizeCursor(MWPaneResizeCursor cursor) {
    switch (cursor) {
        case MWPaneResizeCursorColumn:
            if (@available(macOS 15.0, *)) return NSCursor.columnResizeCursor;
            return NSCursor.resizeLeftRightCursor;
        case MWPaneResizeCursorRow:
            if (@available(macOS 15.0, *)) return NSCursor.rowResizeCursor;
            return NSCursor.resizeUpDownCursor;
        case MWPaneResizeCursorUpLeftDownRight:
        case MWPaneResizeCursorUpRightDownLeft: {
            BOOL upLeftDownRight = cursor == MWPaneResizeCursorUpLeftDownRight;
            if (@available(macOS 15.0, *)) {
                NSCursorFrameResizePosition corner = upLeftDownRight
                    ? NSCursorFrameResizePositionTopLeft : NSCursorFrameResizePositionTopRight;
                return [NSCursor frameResizeCursorFromPosition:corner
                                                 inDirections:NSCursorFrameResizeDirectionsAll];
            }
            if (upLeftDownRight && [NSCursor respondsToSelector:@selector(_windowResizeNorthWestSouthEastCursor)]) {
                return [NSCursor _windowResizeNorthWestSouthEastCursor];
            }
            if (!upLeftDownRight && [NSCursor respondsToSelector:@selector(_windowResizeNorthEastSouthWestCursor)]) {
                return [NSCursor _windowResizeNorthEastSouthWestCursor];
            }
            return NSCursor.crosshairCursor;
        }
        case MWPaneResizeCursorNone:
            return nil;
    }
}

void mw_pane_resize_cursor(MWPaneResizeCursor cursor) {
    static NSCursor *resizeCursor;
    static BOOL suspendedRects;
    static BOOL pending;
    NSWindow *window = boundOverview;
    if (cursor == MWPaneResizeCursorNone || !window || window.attachedSheet) {
        if (!resizeCursor) return;
        if (NSCursor.currentCursor == resizeCursor) [NSCursor.arrowCursor set];
        resizeCursor = nil;
        if (suspendedRects) {
            suspendedRects = NO;
            [window enableCursorRects];
            if (boundOverviewView) [window invalidateCursorRectsForView:boundOverviewView];
        }
        return;
    }

    if (!resizeCursor && window.areCursorRectsEnabled) {
        [window disableCursorRects];
        suspendedRects = YES;
    }
    resizeCursor = nativePaneResizeCursor(cursor);
    [resizeCursor set];
    if (!pending) {
        pending = YES;
        dispatch_async(dispatch_get_main_queue(), ^{
            pending = NO;
            [resizeCursor set];
        });
    }
}

pid_t mw_hovered_game_pane(void) {
    NSWindow *window = geometryWindow;
    NSView *content = window.contentView;
    if (!content || !window.isVisible || !window.isOnActiveSpace || NSApp.isHidden ||
        window.isMiniaturized || window.attachedSheet || (!NSApp.isActive && !workspaceIsFrontmost) ||
        tabSelection.mode == MWPaneBehindPalette) {
        return 0;
    }
    NSPoint mouse = [content convertPoint:window.mouseLocationOutsideOfEventStream fromView:nil];
    for (NSNumber *pid in selectedPanes) {
        if (NSMouseInRect(mouse, livePaneBounds(content, selectedPanes[pid].rectValue), content.isFlipped)) {
            return pid.intValue;
        }
    }
    return 0;
}

static BOOL showLivePane(NSWindow *window, MWLivePresentation *pane) {
    NSView *content = window.contentView;
    NSRect bounds = livePaneBounds(content, pane.bounds);
    if (!content || NSIsEmptyRect(bounds)) return NO;
    MWLivePaneView *view = [[MWLivePaneView alloc] initWithFrame:bounds];
    view.wantsLayer = YES;
    mw_clip_pane_bottom(view, mw_pane_corner_radius(pane.bounds));
    view.layer.contentsGravity = kCAGravityResize;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    view.layer.contents = (__bridge id)pane->preparedImage;
    [content addSubview:view positioned:NSWindowAbove relativeTo:nil];
    [CATransaction commit];
    [CATransaction flush];
    pane.view = view;
    CGImageRelease(pane->preparedImage);
    pane->preparedImage = NULL;
    if (!liveFrameTimer) {
        liveFrameTimer = [NSTimer timerWithTimeInterval:1.0 / 60.0 repeats:YES block:^(__unused NSTimer *timer) {
            updateLiveImages();
        }];
        [[NSRunLoop mainRunLoop] addTimer:liveFrameTimer forMode:NSRunLoopCommonModes];
    }
    return YES;
}

static BOOL livePaneHasResumed(MWLivePresentation *pane) {
    unsigned long long token = 0;
    FILE *file = fopen(pane.resumePath.fileSystemRepresentation, "r");
    if (!file) return NO;
    BOOL resumed = fscanf(file, "%llu", &token) == 1 && token == pane.token;
    fclose(file);
    return resumed;
}

static void updateLivePanes(NSWindow *window) {
    if (!canShowLivePane(window) || tabSelection.mode == MWPaneBehindPalette || selectedPanes.count == 0) {
        clearLivePanes();
        pointerInDragRegion = NO;
        return;
    }
    if (!(NSEvent.pressedMouseButtons & 1)) windowDrag = NO;
    BOOL dragging = windowDrag || windowResize || window.inLiveResize;
    NSPoint mouse = NSEvent.mouseLocation;
    BOOL near = pointerNearDragRegion(window, mouse);
    BOOL prewarm = near && (!pointerInDragRegion ||
        fabs(mouse.x - prewarmPointer.x) + fabs(mouse.y - prewarmPointer.y) > 6);
    pointerInDragRegion = near;

    CFTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    if (livePanes.count == 0 && (dragging || prewarm)) {
        prewarmPointer = mouse;
        beginLivePrewarm(now);
    }
    for (NSNumber *key in livePanes.allKeys) {
        MWLivePresentation *pane = livePanes[key];
        if (kill(pane.pid, 0) != 0) {
            [livePanes removeObjectForKey:key];
            continue;
        }
        if (pane.phase == MWLivePanePrewarm) {
            if (!dragging && (!near || now >= pane.deadline)) {
                prewarmPointer = mouse;
                [livePanes removeObjectForKey:key];
                continue;
            }
            CGImageRef image = readLiveImage(pane);
            if (image) {
                if (pane->preparedImage) CGImageRelease(pane->preparedImage);
                pane->preparedImage = image;
            }
            if (dragging && pane->preparedImage && showLivePane(window, pane)) {
                pane.phase = MWLivePaneShown;
            }
        } else if (pane.phase == MWLivePaneShown && !dragging) {
            pane.phase = MWLivePaneResume;
            pane.deadline = now + 1.5;
        } else if (pane.phase == MWLivePaneResume && (livePaneHasResumed(pane) || now >= pane.deadline)) {
            prewarmPointer = mouse;
            [livePanes removeObjectForKey:key];
        }
    }
    if (!livePanes.count) clearLivePanes();
}

static void notifyPanePlacement(void) {
    NSString *name = [NSString stringWithFormat:@"com.minecraft-workspace.geometry.%d", getpid()];
    notify_post(name.UTF8String);
}

static void writeOverviewGeometry(void) {
    NSWindow *window = geometryWindow;
    if (!window || !geometryFile) {
        return;
    }
    NSRect frame = window.frame;
    frame.size.height -= fullScreenMenuInset(window);
    NSMutableString *geometry = [NSMutableString stringWithFormat:@"%ld %d %.3f %.3f %.3f %.3f %ld %d",
        (long)window.windowNumber, window.isOnActiveSpace && !NSApp.isHidden && !window.isMiniaturized,
        NSMinX(frame), NSMinY(frame), NSWidth(frame), NSHeight(frame), (long)window.level,
        (window.styleMask & NSWindowStyleMaskFullScreen) != 0];
    if (!livePanes.count) {
        [geometry appendString:@" 0 0 0 0"];
    } else {
        for (MWLivePresentation *pane in livePanes.objectEnumerator) {
            if (pane.view) pane.view.frame = livePaneBounds(window.contentView, pane.bounds);
            [geometry appendFormat:@" %u %llu %d %llu", (unsigned)pane.phase,
                pane.token, pane.pid, tabSelection.revision];
        }
    }
    [geometry appendString:@"\n"];
    if (![geometry isEqualToString:lastGeometry] &&
        [geometry writeToFile:geometryFile atomically:YES encoding:NSUTF8StringEncoding error:NULL]) {
        lastGeometry = geometry;
        notifyPanePlacement();
    }
}

void mw_selection_changed(bool behindPalette) {
    if (geometryWindow) {
        readTabSelection();
        if (behindPalette) {
            clearLivePanes();
        } else {
            for (NSNumber *key in livePanes.allKeys) {
                NSValue *bounds = selectedPanes[key];
                if (bounds) {
                    livePanes[key].bounds = bounds.rectValue;
                } else {
                    [livePanes removeObjectForKey:key];
                }
            }
        }
        writeOverviewGeometry();
    }
    notifyPanePlacement();
}

static void publishOverviewGeometry(void) {
    NSWindow *window = geometryWindow;
    if (window) {
        updateLivePanes(window);
        writeOverviewGeometry();
    }
}

static CGWindowID presentedLiveWindow(pid_t pid) {
    NSString *path = [NSString stringWithFormat:@"%@.presented-%d", selectionFile, pid];
    FILE *file = fopen(path.fileSystemRepresentation, "r");
    if (!file) return kCGNullWindowID;
    unsigned long long revision;
    unsigned int window;
    BOOL matches = fscanf(file, "%llu %u", &revision, &window) == 2 && revision == tabSelection.revision;
    fclose(file);
    return matches ? window : kCGNullWindowID;
}

static BOOL liveWindowBounds(NSDictionary *window, pid_t pid, CGRect *frame) {
    NSDictionary *bounds = window[(__bridge NSString *)kCGWindowBounds];
    return [window[(__bridge NSString *)kCGWindowOwnerPID] intValue] == pid &&
        bounds && CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, frame);
}

static CGWindowID visibleLiveWindow(NSWindow *host, NSScreen *primaryScreen, pid_t pid) {
    NSRect hostFrame = host.frame;
    CGFloat top = paneTopInset + fullScreenMenuInset(host);
    NSValue *bounds = selectedPanes[@(pid)];
    if (!bounds) return kCGNullWindowID;
    CGRect area = CGRectMake(NSMinX(hostFrame) + 1, NSMaxY(primaryScreen.frame) - NSMaxY(hostFrame) + top,
        NSWidth(hostFrame) - 2, NSHeight(hostFrame) - top - 1);
    CGRect pane = mw_pane_rect(area, bounds.rectValue, YES);
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
    for (NSDictionary *window in windows) {
        CGRect frame;
        if (liveWindowBounds(window, pid, &frame) &&
            [window[(__bridge NSString *)kCGWindowAlpha] doubleValue] > 0 &&
            fabs(CGRectGetMinX(frame) - CGRectGetMinX(pane)) < 1 &&
            fabs(CGRectGetMinY(frame) - CGRectGetMinY(pane)) < 1 &&
            fabs(CGRectGetWidth(frame) - CGRectGetWidth(pane)) < 1 &&
            fabs(CGRectGetHeight(frame) - CGRectGetHeight(pane)) < 1) {
            return [window[(__bridge NSString *)kCGWindowNumber] unsignedIntValue];
        }
    }
    return kCGNullWindowID;
}

bool mw_game_pane_is_visible(pid_t pid) {
    if (!geometryWindow) {
        return false;
    }
    NSScreen *screen = NSScreen.screens.firstObject;
    return screen && visibleLiveWindow(geometryWindow, screen, pid) != kCGNullWindowID;
}

static BOOL liveWindowIsParked(CGWindowID windowID, pid_t pid, NSArray<NSScreen *> *screens) {
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, windowID));
    NSDictionary *window = windows.firstObject;
    CGRect frame;
    if ([window[(__bridge NSString *)kCGWindowNumber] unsignedIntValue] != windowID ||
        !liveWindowBounds(window, pid, &frame)) {
        return NO;
    }
    BOOL checkedDisplay = NO;
    for (NSScreen *screen in screens) {
        CGDirectDisplayID display = [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
        if (display != kCGNullDirectDisplay) {
            if (CGRectIntersectsRect(frame, CGDisplayBounds(display))) {
                return NO;
            }
            checkedDisplay = YES;
        }
    }
    return checkedDisplay;
}

static void waitForLiveWindowParking(void) {
    BOOL cold = hasLivePaneInPhase(MWLivePanePrewarm);
    if ((!cold && !hasLivePaneInPhase(MWLivePaneShown)) || !(NSEvent.pressedMouseButtons & 1)) return;
    CFTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    if (cold && coldFenceTimeoutRevision == tabSelection.revision && now < retryColdFenceAfter) return;
    NSArray<NSScreen *> *screens = NSScreen.screens;
    if (screens.count == 0) return;
    NSMutableDictionary<NSNumber *, NSNumber *> *pending = [NSMutableDictionary dictionary];
    for (MWLivePresentation *pane in livePanes.objectEnumerator) {
        CGWindowID window = presentedLiveWindow(pane.pid);
        if (window == kCGNullWindowID) {
            window = visibleLiveWindow(geometryWindow, screens.firstObject, pane.pid);
        }
        if (window != kCGNullWindowID) pending[@(pane.pid)] = @(window);
    }
    if (pending.count == 0) return;
    CFTimeInterval deadline = now + (cold ? 0.140 : 0.068);
    while ((NSEvent.pressedMouseButtons & 1) && NSProcessInfo.processInfo.systemUptime < deadline) {
        BOOL preparing = hasLivePaneInPhase(MWLivePanePrewarm);
        if (preparing) publishOverviewGeometry();
        for (NSNumber *key in pending.allKeys) {
            MWLivePresentation *pane = livePanes[key];
            if (!pane || (pane.phase == MWLivePaneShown && liveWindowIsParked(pending[key].unsignedIntValue, pane.pid, screens))) {
                [pending removeObjectForKey:key];
            }
        }
        if (pending.count == 0) return;
        usleep(preparing ? 4000 : 2000);
    }
    if (hasLivePaneInPhase(MWLivePanePrewarm) && (NSEvent.pressedMouseButtons & 1)) {
        coldFenceTimeoutRevision = tabSelection.revision;
        retryColdFenceAfter = NSProcessInfo.processInfo.systemUptime + 5;
    }
}

void mw_prepare_window_drag(void) {
    if (!geometryWindow || windowDrag || !(NSEvent.pressedMouseButtons & 1)) {
        return;
    }
    windowDrag = YES;
    publishOverviewGeometry();
    waitForLiveWindowParking();
}

static void stopTrackingOverview(void) {
    [geometryTimer invalidate];
    geometryTimer = nil;
    for (id observer in geometryObservers) {
        [NSNotificationCenter.defaultCenter removeObserver:observer];
    }
    geometryObservers = nil;
    clearLivePanes();
    livePanes = nil;
    selectedPanes = nil;
    tabSelection = (MWTabSelection){0};
    geometryWindow = nil;
    geometryFile = nil;
    selectionFile = nil;
    lastGeometry = nil;
    windowDrag = NO;
    windowResize = NO;
    pointerInDragRegion = NO;
    coldFenceTimeoutRevision = 0;
    retryColdFenceAfter = 0;
}

static void observeOverviewMovement(NSWindow *window) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    geometryObservers = @[
        [center addObserverForName:NSWindowWillMoveNotification object:window queue:nil
            usingBlock:^(__unused NSNotification *note) { mw_prepare_window_drag(); }],
        [center addObserverForName:NSWindowDidMoveNotification object:window queue:nil
            usingBlock:^(__unused NSNotification *note) {
                if (!windowDrag && (NSEvent.pressedMouseButtons & 1)) {
                    windowDrag = YES;
                    publishOverviewGeometry();
                } else {
                    writeOverviewGeometry();
                }
            }],
        [center addObserverForName:NSWindowWillStartLiveResizeNotification object:window queue:nil
            usingBlock:^(__unused NSNotification *note) {
                windowResize = YES;
                publishOverviewGeometry();
                waitForLiveWindowParking();
            }],
        [center addObserverForName:NSWindowDidResizeNotification object:window queue:nil
            usingBlock:^(NSNotification *note) {
                NSWindow *resized = note.object;
                if (!windowResize && resized.inLiveResize) {
                    windowResize = YES;
                    publishOverviewGeometry();
                } else {
                    writeOverviewGeometry();
                }
            }],
        [center addObserverForName:NSWindowDidEndLiveResizeNotification object:window queue:nil
            usingBlock:^(__unused NSNotification *note) {
                windowResize = NO;
                publishOverviewGeometry();
            }],
        [center addObserverForName:NSWindowWillCloseNotification object:window queue:nil
            usingBlock:^(__unused NSNotification *note) { stopTrackingOverview(); }],
    ];
}

bool mw_track_overview_geometry(const char *selectionPath, double topInset) {
    NSWindow *window = overviewWindow();
    NSString *selection = [NSString stringWithUTF8String:selectionPath];
    NSString *path = [selection stringByAppendingString:@".geometry"];
    if (!window || !path) {
        return false;
    }
    if (window != geometryWindow || ![path isEqualToString:geometryFile]) {
        stopTrackingOverview();
        window.hidesOnDeactivate = NO;
        geometryWindow = window;
        geometryFile = path;
        selectionFile = selection;
        livePanes = [NSMutableDictionary dictionary];
        readTabSelection();
        paneTopInset = topInset;
        observeWorkspaceAppearance(window);
        observeOverviewMovement(window);
        geometryTimer = [NSTimer timerWithTimeInterval:0.03 repeats:YES block:^(__unused NSTimer *timer) {
            publishOverviewGeometry();
        }];
        [[NSRunLoop mainRunLoop] addTimer:geometryTimer forMode:NSRunLoopCommonModes];
    }
    publishOverviewGeometry();
    return lastGeometry != nil;
}

void mw_focus_tabs(void) {
    NSWindow *window = overviewWindow();
    [window deminiaturize:nil];
    [window makeKeyAndOrderFront:nil];
    [NSRunningApplication.currentApplication activateWithOptions:NSApplicationActivateAllWindows];

    __weak NSWindow *overview = window;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 150 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        NSWindow *window = overview;
        if (!window || !window.isVisible || NSApp.isActive || window.level != NSNormalWindowLevel) {
            return;
        }
        window.level = NSFloatingWindowLevel;
        [window orderFrontRegardless];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            NSWindow *window = overview;
            if (window.level == NSFloatingWindowLevel) {
                window.level = NSNormalWindowLevel;
            }
        });
    });
}

static EventHotKeyRef tabsHotkey;
static EventHotKeyID tabsHotkeyID = { 'MCWS', 0 };
static UInt32 tabsHotkeyCode;
static UInt32 tabsHotkeyModifiers;
static NSString *tabsHotkeyBinding;

static OSStatus showTabs(__unused EventHandlerCallRef next, EventRef event, __unused void *context) {
    EventHotKeyID hotKey;
    if (!tabsHotkey || GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                          NULL, sizeof(hotKey), NULL, &hotKey) != noErr ||
        hotKey.signature != tabsHotkeyID.signature || hotKey.id != tabsHotkeyID.id) {
        return eventNotHandledErr;
    }
    mw_focus_tabs();
    NSString *name = [NSString stringWithFormat:@"com.minecraft-workspace.focus-tab-bar.%d", getpid()];
    notify_post(name.UTF8String);
    return noErr;
}

static BOOL resolveTabsHotkey(NSString *binding, UInt32 *code, UInt32 *carbonModifiers) {
    NSArray<NSString *> *fields = [binding componentsSeparatedByString:@" "];
    if (fields.count != 2) {
        return NO;
    }
    NSString *key = fields[1];
    MWShortcutModifiers modifiers = fields[0].integerValue;
    NSDictionary<NSString *, NSNumber *> *specialKeys = @{
        @"space": @(kVK_Space), @"tab": @(kVK_Tab), @"enter": @(kVK_Return),
        @"backspace": @(kVK_Delete), @"delete": @(kVK_ForwardDelete), @"escape": @(kVK_Escape),
        @"up": @(kVK_UpArrow), @"down": @(kVK_DownArrow), @"left": @(kVK_LeftArrow), @"right": @(kVK_RightArrow),
        @"pageup": @(kVK_PageUp), @"pagedown": @(kVK_PageDown), @"home": @(kVK_Home), @"end": @(kVK_End),
        @"insert": @(kVK_Help),
        @"f1": @(kVK_F1), @"f2": @(kVK_F2), @"f3": @(kVK_F3), @"f4": @(kVK_F4), @"f5": @(kVK_F5),
        @"f6": @(kVK_F6), @"f7": @(kVK_F7), @"f8": @(kVK_F8), @"f9": @(kVK_F9), @"f10": @(kVK_F10),
        @"f11": @(kVK_F11), @"f12": @(kVK_F12), @"f13": @(kVK_F13), @"f14": @(kVK_F14), @"f15": @(kVK_F15),
        @"f16": @(kVK_F16), @"f17": @(kVK_F17), @"f18": @(kVK_F18), @"f19": @(kVK_F19), @"f20": @(kVK_F20),
    };
    NSNumber *specialCode = specialKeys[key];
    if (specialCode) {
        *code = specialCode.unsignedIntValue;
    } else {
        TISInputSourceRef source = TISCopyCurrentKeyboardLayoutInputSource();
        const UCKeyboardLayout *layout = shortcutKeyboardLayout(source);
        BOOL found = NO;
        for (UInt16 candidate = 0; layout && !found && candidate < 128; candidate++) {
            for (MWShortcutModifiers shift = 0; shift <= MWShortcutShift; shift += MWShortcutShift) {
                MWShortcutModifiers physicalModifiers = modifiers | shift;
                MWShortcutModifiers normalizedModifiers = physicalModifiers;
                NSString *translated = printableShortcutKey(layout, candidate, &normalizedModifiers);
                if (normalizedModifiers == modifiers && [translated isEqualToString:key]) {
                    *code = candidate;
                    modifiers = physicalModifiers;
                    found = YES;
                    break;
                }
            }
        }
        if (source) {
            CFRelease(source);
        }
        if (!found) {
            return NO;
        }
    }
    *carbonModifiers = ((modifiers & MWShortcutCommand) ? cmdKey : 0) |
        ((modifiers & MWShortcutShift) ? shiftKey : 0) |
        ((modifiers & MWShortcutOption) ? optionKey : 0) |
        ((modifiers & MWShortcutControl) ? controlKey : 0);
    return YES;
}

static BOOL replaceTabsHotkey(NSString *binding) {
    if (!binding) {
        if (tabsHotkey && UnregisterEventHotKey(tabsHotkey) != noErr) {
            return NO;
        }
        tabsHotkey = NULL;
        return YES;
    }
    UInt32 code, modifiers;
    if (!resolveTabsHotkey(binding, &code, &modifiers)) {
        return NO;
    }
    if (tabsHotkey && code == tabsHotkeyCode && modifiers == tabsHotkeyModifiers) {
        return YES;
    }

    EventTargetRef target = GetApplicationEventTarget();
    static EventHandlerRef handler;
    EventTypeSpec event = { kEventClassKeyboard, kEventHotKeyPressed };
    if (!handler && InstallEventHandler(target, showTabs, 1, &event, NULL, &handler) != noErr) {
        return NO;
    }
    EventHotKeyID identifier = { tabsHotkeyID.signature, tabsHotkeyID.id + 1 };
    EventHotKeyRef replacement = NULL;
    if (RegisterEventHotKey(code, modifiers, identifier, target, 0, &replacement) != noErr) {
        return NO;
    }
    if (tabsHotkey && UnregisterEventHotKey(tabsHotkey) != noErr) {
        UnregisterEventHotKey(replacement);
        return NO;
    }
    tabsHotkey = replacement;
    tabsHotkeyID = identifier;
    tabsHotkeyCode = code;
    tabsHotkeyModifiers = modifiers;
    return YES;
}

bool mw_register_tabs_hotkey(const char *binding) {
    NSString *row = binding ? [NSString stringWithUTF8String:binding] : nil;
    if ((binding && !row) || !replaceTabsHotkey(row)) {
        return false;
    }
    tabsHotkeyBinding = row;
    static id layoutObserver;
    if (row && !layoutObserver) {
        layoutObserver = [NSDistributedNotificationCenter.defaultCenter
            addObserverForName:(__bridge NSString *)kTISNotifySelectedKeyboardInputSourceChanged
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(__unused NSNotification *note) {
                if (!replaceTabsHotkey(tabsHotkeyBinding)) {
                    replaceTabsHotkey(nil);
                }
            }];
    }
    return true;
}

@interface MWContextMenuTarget : NSObject
@property (nonatomic) NSUInteger selection;
- (void)selectItem:(NSMenuItem *)sender;
@end

@implementation MWContextMenuTarget
- (void)selectItem:(NSMenuItem *)sender {
    self.selection = (NSUInteger)sender.tag;
}
@end

void mw_pick_paths(void *nativeView, const char *directory,
                   bool multiple, bool chooseDirectory, void (^onPath)(const char *)) {
    NSWindow *window = [(__bridge NSView *)nativeView window];
    if (!window) {
        onPath(NULL);
        return;
    }
    NSOpenPanel *panel = NSOpenPanel.openPanel;
    if (!panel) {
        onPath(NULL);
        return;
    }
    panel.directoryURL = [NSURL fileURLWithFileSystemRepresentation:directory isDirectory:YES relativeToURL:nil];
    panel.canChooseFiles = !chooseDirectory;
    panel.canChooseDirectories = chooseDirectory || multiple;
    if (chooseDirectory) {
        panel.canCreateDirectories = YES;
        panel.resolvesAliases = NO;
    }
    panel.allowsMultipleSelection = multiple;
    [panel beginSheetModalForWindow:window completionHandler:^(NSModalResponse result) {
        if (result == NSModalResponseOK) {
            for (NSURL *url in panel.URLs)
                onPath(url.fileSystemRepresentation);
        }
        onPath(NULL);
    }];
}

void mw_show_context_menu(void *nativeView, float x, float y,
    const char *const *titles, const bool *enabled, size_t count, size_t checked,
    void (^onSelect)(size_t)) {
    NSView *view = (__bridge NSView *)nativeView;
    __weak NSWindow *window = view.window;
    MWContextMenuTarget *target = [[MWContextMenuTarget alloc] init];
    target.selection = NSNotFound;
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    for (size_t index = 0; index < count; index++) {
        NSString *title = [NSString stringWithUTF8String:titles[index]];
        if (!title.length) {
            [menu addItem:NSMenuItem.separatorItem];
        } else {
            NSMenuItem *item = [menu addItemWithTitle:title
                action:@selector(selectItem:) keyEquivalent:@""];
            item.tag = (NSInteger)index;
            item.target = target;
            item.enabled = enabled[index];
            if (index == checked) {
                item.state = NSControlStateValueOn;
            }
        }
    }

    dispatch_async(dispatch_get_main_queue(), ^{
        NSWindow *owner = window;
        NSView *content = owner.contentView;
        if (!owner.isVisible || !content) {
            return;
        }
        NSRect bounds = content.bounds;
        NSPoint origin = NSMakePoint(NSMinX(bounds) + x,
            content.isFlipped ? NSMinY(bounds) + y : NSMaxY(bounds) - y);
        origin.x = MIN(MAX(origin.x, NSMinX(bounds)), NSMaxX(bounds));
        origin.y = MIN(MAX(origin.y, NSMinY(bounds)), NSMaxY(bounds));
        [menu popUpMenuPositioningItem:nil atLocation:origin inView:content];
        if (target.selection != NSNotFound) {
            onSelect(target.selection);
        }
    });
}

char *mw_language_name(const char *code) {
    @autoreleasepool {
        NSString *identifier = [NSString stringWithUTF8String:code];
        NSLocale *locale = [NSLocale localeWithLocaleIdentifier:identifier];
        NSString *name = [locale displayNameForKey:NSLocaleIdentifier value:identifier];
        return strdup((name ?: identifier).UTF8String);
    }
}
