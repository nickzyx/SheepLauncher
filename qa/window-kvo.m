// SPDX-License-Identifier: GPL-3.0-only
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

typedef uint8_t (^URLDropHandler)(uint8_t, double, double, const char *const *, size_t);
extern void mw_accept_library_url_drops(void *nativeView, URLDropHandler handler);

@interface GPUIWindow : NSWindow
@end

@implementation GPUIWindow
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender { return NSDragOperationLink; }
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender { return NSDragOperationLink; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender { return NO; }
- (void)draggingExited:(id<NSDraggingInfo>)sender {}
- (void)concludeDragOperation:(id<NSDraggingInfo>)sender {}
@end

static GPUIWindow *makeWindow(void) {
    GPUIWindow *window = [[GPUIWindow alloc] initWithContentRect:NSMakeRect(0, 0, 100, 100)
                                                     styleMask:NSWindowStyleMaskTitled
                                                       backing:NSBackingStoreBuffered
                                                         defer:NO];
    window.releasedWhenClosed = NO;
    return window;
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        GPUIWindow *library = makeWindow();
        GPUIWindow *other = makeWindow();
        __attribute__((objc_precise_lifetime)) NSObject *observer = [NSObject new];
        [library addObserver:observer forKeyPath:@"title" options:0 context:NULL];
        Class observedClass = object_getClass(library);
        mw_accept_library_url_drops((__bridge void *)library.contentView,
                                    ^uint8_t(uint8_t phase, double x, double y, const char *const *urls, size_t count) {
                                        return 0;
                                    });
        if (object_getClass(library) != observedClass) return 1;
        if ([other draggingEntered:nil] != NSDragOperationLink ||
            [other draggingUpdated:nil] != NSDragOperationLink || [other performDragOperation:nil]) return 2;
        [library removeObserver:observer forKeyPath:@"title"];
        [library close];
        [other close];
    }
    return 0;
}
