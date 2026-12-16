// SPDX-License-Identifier: GPL-3.0-only
// Native guest drag source for synthetic archives and public URLs.
#import <AppKit/AppKit.h>

@interface PackSource : NSView <NSDraggingSource>
@property(nonatomic, strong) NSArray<id<NSPasteboardWriting>> *payload;
@end

@implementation PackSource
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (void)mouseDragged:(NSEvent *)event {
    NSMutableArray<NSDraggingItem *> *items = [NSMutableArray array];
    for (id<NSPasteboardWriting> writer in self.payload) {
        NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:writer];
        [item setDraggingFrame:NSMakeRect(0, 0, 32, 32) contents:[NSImage imageNamed:NSImageNameFolder]];
        [items addObject:item];
    }
    [self beginDraggingSessionWithItems:items event:event source:self];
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
        if (argc < 2) return 1;
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSRect screen = NSScreen.mainScreen.frame;
        NSRect rect = NSMakeRect(30, NSMidY(screen) - 40, 100, 80);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskBorderless
                                                       backing:NSBackingStoreBuffered defer:NO];
        PackSource *source = [[PackSource alloc] initWithFrame:NSMakeRect(0, 0, 100, 80)];
        NSMutableArray<id<NSPasteboardWriting>> *payload = [NSMutableArray array];
        if (argc == 3 && !strcmp(argv[1], "--text")) {
            NSPasteboardItem *text = [NSPasteboardItem new];
            [text setString:@(argv[2]) forType:NSPasteboardTypeString];
            [payload addObject:text];
        } else {
            for (int i = 1; i < argc; i++) {
                NSString *value = @(argv[i]);
                [payload addObject:value.isAbsolutePath ? [NSURL fileURLWithPath:value] : [NSURL URLWithString:value]];
            }
        }
        source.payload = payload;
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
