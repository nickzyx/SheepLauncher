// SPDX-License-Identifier: GPL-3.0-only
// Synthetic desktop beneath Sheep. No window capture or accessibility access.
#import <AppKit/AppKit.h>

@interface Stripes : NSView
@end
@implementation Stripes
- (void)drawRect:(NSRect)dirty {
    for (int x = 0; x < self.bounds.size.width; x += 48) {
        [(x % 96 ? NSColor.systemOrangeColor : NSColor.systemBlueColor) setFill];
        NSRectFill(NSMakeRect(x, 0, 48, self.bounds.size.height));
    }
}
@end

int main(void) {
    @autoreleasepool {
        NSFileManager *files = NSFileManager.defaultManager;
        if (![files fileExistsAtPath:@"../.guest-only"]) return 1;
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSScreen.mainScreen.frame
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        window.contentView = [Stripes new];
        window.ignoresMouseEvents = YES;
        window.level = NSNormalWindowLevel - 1;
        [window orderFrontRegardless];
        double deadline = NSProcessInfo.processInfo.systemUptime + 600;
        [NSTimer scheduledTimerWithTimeInterval:0.5 repeats:YES block:^(NSTimer *timer) {
            if (![files fileExistsAtPath:@"glass-running"] || NSProcessInfo.processInfo.systemUptime > deadline)
                [NSApp terminate:nil];
        }];
        [NSApp run];
        [window orderOut:nil];
    }
}
