#import <AppKit/AppKit.h>

#include "dock_tile_preferences.h"

@interface SheepDockTilePlugIn : NSObject <NSDockTilePlugIn>
@property (nonatomic, strong) NSDockTile *tile;
@property (nonatomic, copy) NSString *applicationID;
@end

@implementation SheepDockTilePlugIn

- (void)setDockTile:(NSDockTile *)tile {
    [NSDistributedNotificationCenter.defaultCenter removeObserver:self];
    self.tile = tile;
    if (!tile) return;

    NSBundle *plugin = [NSBundle bundleForClass:self.class];
    // The plug-in sits inside the app at Contents/PlugIns/SheepDockTile.docktileplugin.
    NSURL *applicationURL = plugin.bundleURL.URLByDeletingLastPathComponent
        .URLByDeletingLastPathComponent.URLByDeletingLastPathComponent;
    self.applicationID = [NSBundle bundleWithURL:applicationURL].bundleIdentifier;
    if (!self.applicationID) return;

    [NSDistributedNotificationCenter.defaultCenter addObserver:self
        selector:@selector(iconChanged:) name:SHEEP_DOCK_TILE_CHANGED object:self.applicationID];
    [self applySavedIcon];
}

- (void)dealloc {
    [NSDistributedNotificationCenter.defaultCenter removeObserver:self];
}

- (void)iconChanged:(NSNotification *)notification {
    (void)notification;
    [self applySavedIcon];
}

- (void)applySavedIcon {
    NSDockTile *tile = self.tile;
    if (!tile) return;

    CFStringRef domain = (__bridge CFStringRef)self.applicationID;
    CFPreferencesSynchronize(domain, kCFPreferencesCurrentUser, kCFPreferencesAnyHost);
    id value = CFBridgingRelease(CFPreferencesCopyValue(SHEEP_DOCK_TILE_ICON_KEY, domain,
        kCFPreferencesCurrentUser, kCFPreferencesAnyHost));

    NSImageView *view = nil;
    NSCharacterSet *invalid = [NSCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyz"].invertedSet;
    if ([value isKindOfClass:NSString.class] && [value length] > 0 &&
        [value rangeOfCharacterFromSet:invalid].location == NSNotFound) {
        NSBundle *plugin = [NSBundle bundleForClass:self.class];
        NSURL *url = [plugin URLForResource:value withExtension:@"png"];
        NSImage *image = url ? [[NSImage alloc] initWithContentsOfURL:url] : nil;
        if (image.isValid) {
            NSSize size = tile.size;
            view = [[NSImageView alloc] initWithFrame:NSMakeRect(0, 0, size.width, size.height)];
            view.imageScaling = NSImageScaleProportionallyUpOrDown;
            view.image = image;
        }
    }
    tile.contentView = view;
    [tile display];
}

@end
