#ifndef MW_PANE_CORNERS_H
#define MW_PANE_CORNERS_H

#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>

static inline void mw_clip_pane_bottom(NSView *view, CGFloat radius) {
    CALayer *layer = view.layer;
    if (!layer) return;
    NSPoint bottom = NSMakePoint(NSMidX(view.bounds), view.isFlipped ? NSMaxY(view.bounds) : NSMinY(view.bounds));
    BOOL bottomIsMaxY = [view convertPointToLayer:bottom].y > CGRectGetMidY(layer.bounds);
    CACornerMask corners = bottomIsMaxY
        ? kCALayerMinXMaxYCorner | kCALayerMaxXMaxYCorner
        : kCALayerMinXMinYCorner | kCALayerMaxXMinYCorner;
    if (layer.cornerRadius == radius && layer.maskedCorners == corners && layer.masksToBounds) return;

    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.maskedCorners = corners;
    layer.cornerRadius = radius;
    layer.masksToBounds = YES;
    [CATransaction commit];
}

static inline CGFloat mw_pane_corner_radius(CGRect pane) {
    return CGRectEqualToRect(pane, CGRectMake(0, 0, 1, 1)) ? 0 : 13;
}

#endif
