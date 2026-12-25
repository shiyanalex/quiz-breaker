#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>

#include <math.h>
#include <stdint.h>

typedef void (*TriviaRegionCallback)(
    void *userdata,
    int32_t accepted,
    uint32_t monitor_id,
    uint32_t x,
    uint32_t y,
    uint32_t w,
    uint32_t h
);

@interface TriviaRegionWindow : NSWindow
@end

@implementation TriviaRegionWindow

- (BOOL)canBecomeKeyWindow {
    return YES;
}

- (BOOL)canBecomeMainWindow {
    return NO;
}

- (NSTouchBar *)touchBar {
    return nil;
}

@end

@interface TriviaRegionView : NSView
@property (nonatomic, assign) BOOL dragging;
@property (nonatomic, assign) NSPoint dragStart;
@property (nonatomic, assign) NSPoint dragCurr;
@property (nonatomic, assign) uint32_t monitorId;
@property (nonatomic, assign) TriviaRegionCallback callback;
@property (nonatomic, assign) void *userdata;
- (void)finishWithAccepted:(BOOL)accepted rect:(NSRect)rect;
@end

static TriviaRegionWindow *gPickerWindow = nil;
static TriviaRegionView *gPickerView = nil;

static NSRect normalizedRect(NSPoint a, NSPoint b) {
    CGFloat x = fmin(a.x, b.x);
    CGFloat y = fmin(a.y, b.y);
    CGFloat w = fabs(b.x - a.x);
    CGFloat h = fabs(b.y - a.y);
    return NSMakeRect(x, y, w, h);
}

@implementation TriviaRegionView

- (BOOL)isFlipped {
    return YES;
}

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    (void)event;
    return YES;
}

- (NSTouchBar *)touchBar {
    return nil;
}

- (void)resetCursorRects {
    [self discardCursorRects];
    [self addCursorRect:self.bounds cursor:[NSCursor crosshairCursor]];
}

- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;

    NSRect bounds = self.bounds;

    // Dimmed scrim with even-odd cutout for the selected rectangle.
    NSBezierPath *scrim = [NSBezierPath bezierPathWithRect:bounds];
    NSRect sel = NSZeroRect;
    BOOL hasSel = self.dragging;
    if (hasSel) {
        sel = normalizedRect(self.dragStart, self.dragCurr);
        if (sel.size.width >= 2.0 && sel.size.height >= 2.0) {
            [scrim appendBezierPathWithRect:sel];
            scrim.windingRule = NSWindingRuleEvenOdd;
        } else {
            hasSel = NO;
        }
    }
    [[NSColor colorWithCalibratedRed:0.0 green:0.0 blue:0.0 alpha:0.38] setFill];
    [scrim fill];

    // Draw selection border and size badge.
    if (hasSel) {
        NSColor *cyan = [NSColor colorWithCalibratedRed:0.22 green:0.74 blue:0.97 alpha:1.0];
        [cyan setStroke];
        NSBezierPath *border = [NSBezierPath bezierPathWithRect:NSInsetRect(sel, 1.0, 1.0)];
        border.lineWidth = 2.0;
        [border stroke];

        NSString *dimText = [NSString stringWithFormat:@"%.0f × %.0f", sel.size.width, sel.size.height];
        NSDictionary *dimAttrs = @{
            NSFontAttributeName: [NSFont monospacedDigitSystemFontOfSize:11.0 weight:NSFontWeightSemibold],
            NSForegroundColorAttributeName: cyan,
        };
        NSSize dimSize = [dimText sizeWithAttributes:dimAttrs];
        CGFloat badgeW = dimSize.width + 12.0;
        CGFloat badgeH = dimSize.height + 6.0;
        CGFloat badgeX = sel.origin.x;
        CGFloat badgeY = (sel.origin.y >= badgeH + 6.0)
            ? (sel.origin.y - badgeH - 4.0)
            : (sel.origin.y + 4.0);
        NSRect badgeRect = NSMakeRect(badgeX, badgeY, badgeW, badgeH);
        NSBezierPath *badgeBg = [NSBezierPath bezierPathWithRoundedRect:badgeRect xRadius:4.0 yRadius:4.0];
        [[NSColor colorWithCalibratedRed:0.06 green:0.09 blue:0.16 alpha:0.92] setFill];
        [badgeBg fill];
        [dimText drawAtPoint:NSMakePoint(badgeX + 6.0, badgeY + 3.0) withAttributes:dimAttrs];
    }

    // Top-center hint banner.
    NSString *hint = @"Выделите зону вопроса мышкой  •  Esc — отмена";
    NSDictionary *hintAttrs = @{
        NSFontAttributeName: [NSFont systemFontOfSize:13.0 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName: [NSColor colorWithCalibratedRed:0.95 green:0.96 blue:0.98 alpha:1.0],
    };
    NSSize hintSize = [hint sizeWithAttributes:hintAttrs];
    CGFloat bannerW = hintSize.width + 28.0;
    CGFloat bannerH = hintSize.height + 16.0;
    CGFloat bannerX = (bounds.size.width - bannerW) * 0.5;
    CGFloat bannerY = 36.0;
    NSRect bannerRect = NSMakeRect(bannerX, bannerY, bannerW, bannerH);
    NSBezierPath *bannerBg = [NSBezierPath bezierPathWithRoundedRect:bannerRect xRadius:8.0 yRadius:8.0];
    [[NSColor colorWithCalibratedRed:0.07 green:0.09 blue:0.14 alpha:0.94] setFill];
    [bannerBg fill];
    [[NSColor colorWithCalibratedRed:0.22 green:0.74 blue:0.97 alpha:0.9] setStroke];
    bannerBg.lineWidth = 1.0;
    [bannerBg stroke];
    [hint drawAtPoint:NSMakePoint(bannerX + 14.0, bannerY + 8.0) withAttributes:hintAttrs];
}

- (void)finishWithAccepted:(BOOL)accepted rect:(NSRect)rect {
    TriviaRegionCallback cb = self.callback;
    void *ud = self.userdata;
    uint32_t mid = self.monitorId;

    self.callback = NULL;
    self.userdata = NULL;
    self.dragging = NO;

    // Never close or deallocate the window; orderOut avoids macOS 15 Touch Bar KVO crashes.
    if (self.window) {
        [self.window orderOut:nil];
    }
    [[NSCursor arrowCursor] set];

    if (cb) {
        if (accepted) {
            uint32_t x = (uint32_t)fmax(0.0, round(rect.origin.x));
            uint32_t y = (uint32_t)fmax(0.0, round(rect.origin.y));
            uint32_t w = (uint32_t)fmax(0.0, round(rect.size.width));
            uint32_t h = (uint32_t)fmax(0.0, round(rect.size.height));
            cb(ud, 1, mid, x, y, w, h);
        } else {
            cb(ud, 0, mid, 0, 0, 0, 0);
        }
    }
}

- (void)mouseDown:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    self.dragging = YES;
    self.dragStart = p;
    self.dragCurr = p;
    [self setNeedsDisplay:YES];
}

- (void)mouseDragged:(NSEvent *)event {
    if (!self.dragging) {
        return;
    }
    self.dragCurr = [self convertPoint:event.locationInWindow fromView:nil];
    [self setNeedsDisplay:YES];
}

- (void)mouseUp:(NSEvent *)event {
    if (!self.dragging) {
        return;
    }
    self.dragCurr = [self convertPoint:event.locationInWindow fromView:nil];
    NSRect sel = normalizedRect(self.dragStart, self.dragCurr);
    if (sel.size.width >= 20.0 && sel.size.height >= 20.0) {
        [self finishWithAccepted:YES rect:sel];
    } else {
        [self finishWithAccepted:NO rect:NSZeroRect];
    }
}

- (void)rightMouseDown:(NSEvent *)event {
    (void)event;
    [self finishWithAccepted:NO rect:NSZeroRect];
}

- (void)keyDown:(NSEvent *)event {
    if (event.keyCode == 53) { // Escape
        [self finishWithAccepted:NO rect:NSZeroRect];
    }
}

@end

static NSScreen *screenUnderCursor(void) {
    NSPoint mouse = [NSEvent mouseLocation];
    for (NSScreen *screen in [NSScreen screens]) {
        if (NSPointInRect(mouse, screen.frame)) {
            return screen;
        }
    }
    return [NSScreen mainScreen] ?: [NSScreen screens].firstObject;
}

static uint32_t displayIdForScreen(NSScreen *screen) {
    id num = screen.deviceDescription[@"NSScreenNumber"];
    if ([num respondsToSelector:@selector(unsignedIntValue)]) {
        return [num unsignedIntValue];
    }
    return 0;
}

static void showPickerOnMainThread(TriviaRegionCallback cb, void *userdata) {
    if (!gPickerWindow) {
        gPickerWindow = [[TriviaRegionWindow alloc]
            initWithContentRect:NSMakeRect(0, 0, 100, 100)
                      styleMask:NSWindowStyleMaskBorderless
                        backing:NSBackingStoreBuffered
                          defer:NO];
        gPickerWindow.opaque = NO;
        gPickerWindow.backgroundColor = [NSColor clearColor];
        gPickerWindow.hasShadow = NO;
        gPickerWindow.releasedWhenClosed = NO;
        gPickerWindow.level = NSScreenSaverWindowLevel;
        gPickerWindow.collectionBehavior =
            NSWindowCollectionBehaviorCanJoinAllSpaces |
            NSWindowCollectionBehaviorFullScreenAuxiliary;

        gPickerView = [[TriviaRegionView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)];
        gPickerView.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        gPickerWindow.contentView = gPickerView;
    }

    // Complete any stale callback so Rust never leaks its boxed closure.
    if (gPickerView.callback) {
        TriviaRegionCallback oldCb = gPickerView.callback;
        void *oldUd = gPickerView.userdata;
        gPickerView.callback = NULL;
        gPickerView.userdata = NULL;
        oldCb(oldUd, 0, gPickerView.monitorId, 0, 0, 0, 0);
    }

    NSScreen *screen = screenUnderCursor();
    if (!screen) {
        if (cb) {
            cb(userdata, 0, 0, 0, 0, 0, 0);
        }
        return;
    }

    NSRect frame = screen.frame;
    gPickerView.monitorId = displayIdForScreen(screen);
    gPickerView.callback = cb;
    gPickerView.userdata = userdata;
    gPickerView.dragging = NO;
    gPickerView.dragStart = NSZeroPoint;
    gPickerView.dragCurr = NSZeroPoint;

    [gPickerWindow setFrame:frame display:NO];
    [gPickerView setFrame:NSMakeRect(0, 0, frame.size.width, frame.size.height)];
    [gPickerWindow invalidateCursorRectsForView:gPickerView];
    [gPickerView setNeedsDisplay:YES];

    [NSApp activateIgnoringOtherApps:YES];
    [gPickerWindow makeKeyAndOrderFront:nil];
    [gPickerWindow makeFirstResponder:gPickerView];
    [[NSCursor crosshairCursor] set];
}

void trivia_region_picker_show(TriviaRegionCallback cb, void *userdata) {
    if ([NSThread isMainThread]) {
        showPickerOnMainThread(cb, userdata);
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            showPickerOnMainThread(cb, userdata);
        });
    }
}
