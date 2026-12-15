// SPDX-License-Identifier: GPL-3.0-only
// Guest-only checks. Report only geometry for the designated test process.
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 2) return 1;
        if (!strcmp(argv[1], "screen") || !strcmp(argv[1], "visible")) {
            NSScreen *screen = NSScreen.mainScreen;
            if (!screen) return 7;
            NSRect area = !strcmp(argv[1], "screen") ? screen.frame : screen.visibleFrame;
            printf("%.0f %.0f\n", area.size.width, area.size.height);
            return 0;
        }
        pid_t pid = atoi(argv[1]);
        BOOL fullscreenControl = !strcmp(argv[1], "fullscreen-control");
        BOOL prefsClose = !strcmp(argv[1], "prefs-close");
        BOOL editorClose = !strcmp(argv[1], "editor-close");
        BOOL preferences = strcmp(argv[1], "preferences") == 0;
        if (prefsClose || editorClose || preferences || fullscreenControl || strcmp(argv[1], "sheep") == 0) {
            NSString *path = [NSHomeDirectory() stringByAppendingPathComponent:@"SheepQA/runtime/SheepLauncher.app/Contents/MacOS/SheepLauncher"];
            for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
                if ([app.executableURL.path isEqualToString:path]) {
                    if (pid) return 2;
                    pid = app.processIdentifier;
                }
            }
        }
        if (pid <= 0) return 3;
        NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
        CGRect largest = CGRectZero, editor = CGRectZero, prefs = CGRectZero;
        int prefsID = 0;
        for (NSDictionary *window in windows) {
            if ([window[(id)kCGWindowOwnerPID] intValue] != pid ||
                [window[(id)kCGWindowAlpha] doubleValue] <= 0) continue;
            CGRect rect;
            if (!CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)window[(id)kCGWindowBounds], &rect)) continue;
            if ((preferences || editorClose) && rect.size.width == 1010) editor = rect;
            if ((prefsClose || preferences) && rect.size.width == 900) {
                if (prefsID) return 4;
                prefs = rect;
                prefsID = [window[(id)kCGWindowNumber] intValue];
            }
            if (rect.size.width * rect.size.height > largest.size.width * largest.size.height) largest = rect;
        }
        if (prefsClose) {
            if (CGRectIsEmpty(prefs)) return 10;
            printf("%.0f %.0f\n", prefs.origin.x+14, prefs.origin.y+14);
            return 0;
        }
        if (editorClose) {
            if (CGRectIsEmpty(editor)) return 9;
            printf("%.0f %.0f\n", editor.origin.x + 14, editor.origin.y + 14);
            return 0;
        }
        if (preferences) {
            if (!prefsID || CGRectIsEmpty(editor)) return 5;
            CGPoint point = CGPointMake(CGRectGetMaxX(editor)-20, CGRectGetMidY(editor));
            if (CGRectContainsPoint(prefs, point)) return 6;
            printf("%d %.0f %.0f %.0f %.0f\n", prefsID, point.x, point.y, prefs.origin.x+14, prefs.origin.y+14);
            return 0;
        }
        if (fullscreenControl) {
            if (CGRectIsEmpty(largest)) return 8;
            printf("%.0f %.0f\n", largest.origin.x+54, largest.origin.y+15);
            return 0;
        }
        printf("%.0f %.0f\n", largest.size.width, largest.size.height);
    }
    return 0;
}
