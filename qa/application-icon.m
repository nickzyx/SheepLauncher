// SPDX-License-Identifier: GPL-3.0-only
// Return only the installed Sheep icon image, never a display or another app.
#import <AppKit/AppKit.h>
int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 2 && argc != 4) return 2;
        NSString *path = [NSHomeDirectory() stringByAppendingPathComponent:@"SheepQA/runtime/SheepLauncher.app"];
        NSString *mode = [NSString stringWithUTF8String:argv[1]];
        NSAppearance *appearance = [NSAppearance appearanceNamed:
            [mode isEqualToString:@"Dark"] ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
        __block NSData *png = nil;
        [appearance performAsCurrentDrawingAppearance:^{
            NSImage *icon = nil;
            if (argc == 4) {
                NSData *binary = [NSData dataWithContentsOfFile:
                    [path stringByAppendingPathComponent:@"Contents/MacOS/SheepLauncher"]
                    options:NSDataReadingMappedIfSafe error:nil];
                NSUInteger start = strtoull(argv[2], NULL, 10);
                NSUInteger size = strtoull(argv[3], NULL, 10);
                if (start > binary.length || size < 8 || size > binary.length - start) return;
                NSData *data = [binary subdataWithRange:NSMakeRange(start, size)];
                if (memcmp(data.bytes, "icns", 4) != 0) return;
                icon = [[NSImage alloc] initWithData:data];
            } else if ([mode isEqualToString:@"Running"]) {
                for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
                    if ([app.bundleURL.path isEqualToString:path]) {
                        icon = app.icon;
                        break;
                    }
                }
            } else {
                icon = [NSWorkspace.sharedWorkspace iconForFile:path];
            }
            if (!icon.isValid) return;
            NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                pixelsWide:256 pixelsHigh:256 bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES
                isPlanar:NO colorSpaceName:NSCalibratedRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
            [icon drawInRect:NSMakeRect(0,0,256,256) fromRect:NSZeroRect operation:NSCompositingOperationCopy fraction:1.0];
            [NSGraphicsContext restoreGraphicsState];
            png = [rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        }];
        if (!png.length) return 3;
        puts([png base64EncodedStringWithOptions:0].UTF8String);
        return 0;
    }
}
