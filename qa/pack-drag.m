// SPDX-License-Identifier: GPL-3.0-only
// Native guest drag source for synthetic archives and public URLs.
#import <AppKit/AppKit.h>

@interface PackSource : NSView <NSDraggingSource>
@property(nonatomic, strong) NSURL *url;
@end

@implementation PackSource
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDragged:(NSEvent *)event {
    NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:self.url];
    [item setDraggingFrame:NSMakeRect(0, 0, 32, 32) contents:[NSImage imageNamed:NSImageNameFolder]];
    [self beginDraggingSessionWithItems:@[item] event:event source:self];
}
- (NSDragOperation)draggingSession:(NSDraggingSession *)session
    sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return NSDragOperationCopy;
}
- (void)draggingSession:(NSDraggingSession *)session endedAtPoint:(NSPoint)point
    operation:(NSDragOperation)operation {
    [NSApp terminate:nil];
}
@end

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 2) return 1;
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSRect screen = NSScreen.mainScreen.frame;
        NSRect rect = NSMakeRect(30, NSMidY(screen) - 40, 100, 80);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskBorderless
                                                       backing:NSBackingStoreBuffered defer:NO];
        PackSource *source = [[PackSource alloc] initWithFrame:NSMakeRect(0, 0, 100, 80)];
        NSString *value = @(argv[1]);
        source.url = value.isAbsolutePath ? [NSURL fileURLWithPath:value] : [NSURL URLWithString:value];
        window.contentView = source;
        window.level = NSFloatingWindowLevel;
        window.backgroundColor = NSColor.systemBlueColor;
        [window orderFrontRegardless];
        printf("%d %d %d %d\n", 80, (int)NSMidY(screen), (int)NSMidX(screen), (int)NSMidY(screen));
        fflush(stdout);
        alarm(20);
        [NSApp run];
    }
}
