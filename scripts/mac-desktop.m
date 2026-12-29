// Drives the real app on a Mac for a check (mac-desktop.mjs), from within: macOS lets no program press
// keys in another or picture it unless its user allowed that in System Settings, while an app may do both
// to itself. The check has the app load this library as it starts (DYLD_INSERT_LIBRARIES), which a build
// that is not hardened allows. Each line read from the socket is a request and each line written its
// answer, both JSON. Places are in points from the top left of the main display, as the pointer's are.
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <ImageIO/ImageIO.h>
#import <QuartzCore/CAMetalLayer.h>
#import <dlfcn.h>
#import <objc/runtime.h>
#import <sys/socket.h>
#import <sys/un.h>
#import <unistd.h>

typedef NSDictionary<NSString *, id> Request;

static NSString *const FAILED = @"error";

static CGFloat screenHeight(void) { return NSScreen.screens.firstObject.frame.size.height; }

/// A point of the screen as AppKit has it, whose origin is at the bottom left.
static NSPoint turned(NSPoint at) { return NSMakePoint(at.x, screenHeight() - at.y); }

static NSDictionary *boxOf(NSRect frame) {
  return @{
    @"x" : @(frame.origin.x),
    @"y" : @(screenHeight() - NSMaxY(frame)),
    @"width" : @(frame.size.width),
    @"height" : @(frame.size.height),
  };
}

static NSWindow *windowNumbered(id number) { return [NSApp windowWithWindowNumber:[number integerValue]]; }

static NSDictionary *described(NSWindow *window) {
  NSMutableDictionary *told = [boxOf(window.frame) mutableCopy];
  [told addEntriesFromDictionary:@{
    @"window" : @(window.windowNumber),
    @"class" : NSStringFromClass(window.class),
    @"title" : window.title ?: @"",
    @"visible" : @((BOOL)(window.visible && !NSApp.hidden && !window.miniaturized)),
    @"minimized" : @(window.miniaturized),
    @"key" : @(window.keyWindow),
    @"main" : @(window.mainWindow),
    @"seen" : @((BOOL)((window.occlusionState & NSWindowOcclusionStateVisible) != 0)),
    @"fullscreen" : @((BOOL)((window.styleMask & NSWindowStyleMaskFullScreen) != 0)),
    @"scale" : @(window.backingScaleFactor),
    @"level" : @(window.level),
  }];
  return told;
}

/// The window in front at a point of the screen, of those that take presses.
static NSWindow *windowAt(NSPoint at) {
  NSInteger number = [NSWindow windowNumberAtPoint:turned(at) belowWindowWithWindowNumber:0];
  NSWindow *found = [NSApp windowWithWindowNumber:number];
  if (found) return found;
  // Another program's window lies over it: the app takes the press all the same.
  for (NSWindow *window in NSApp.orderedWindows)
    if (window.visible && !window.ignoresMouseEvents && NSPointInRect(turned(at), window.frame)) return window;
  return nil;
}

static NSPoint placeOf(Request *request) {
  return NSMakePoint([request[@"x"] doubleValue], [request[@"y"] doubleValue]);
}

static NSEventModifierFlags flagsOf(Request *request) {
  NSEventModifierFlags flags = 0;
  for (NSString *held in request[@"held"]) {
    if ([held isEqual:@"cmd"]) flags |= NSEventModifierFlagCommand;
    if ([held isEqual:@"ctrl"]) flags |= NSEventModifierFlagControl;
    if ([held isEqual:@"alt"]) flags |= NSEventModifierFlagOption;
    if ([held isEqual:@"shift"]) flags |= NSEventModifierFlagShift;
    if ([held isEqual:@"fn"]) flags |= NSEventModifierFlagFunction;
  }
  return flags;
}

static void postMouse(NSEventType type, NSWindow *window, NSPoint at, NSEventModifierFlags flags, NSInteger clicks) {
  static NSInteger number = 0;
  BOOL moves = type == NSEventTypeMouseMoved || type == NSEventTypeLeftMouseDragged;
  NSEvent *event = [NSEvent mouseEventWithType:type
                                      location:[window convertPointFromScreen:turned(at)]
                                 modifierFlags:flags
                                     timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:window.windowNumber
                                       context:nil
                                   eventNumber:++number
                                    clickCount:moves ? 0 : clicks
                                      pressure:type == NSEventTypeLeftMouseDown ? 1 : 0];
  BOOL right = type == NSEventTypeRightMouseDown || type == NSEventTypeRightMouseUp;
  if (right || type == NSEventTypeOtherMouseDown || type == NSEventTypeOtherMouseUp) {
    // AppKit makes every press one of button 0, which only the event beneath can change.
    CGEventRef own = CGEventCreateCopy(event.CGEvent);
    CGEventSetIntegerValueField(own, kCGMouseEventButtonNumber, right ? kCGMouseButtonRight : kCGMouseButtonCenter);
    event = [NSEvent eventWithCGEvent:own];
    CFRelease(own);
  }
  [NSApp postEvent:event atStart:NO];
}

/// Runs `next` on the main thread once `seconds` went by, with the app's own events in between.
static void later(double seconds, dispatch_block_t next) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)), dispatch_get_main_queue(), next);
}

/// Runs `next` once the app has taken every event that was given it before.
static void afterEvents(dispatch_block_t next) {
  static const short MARK = 0x4d44;
  static NSMutableArray<dispatch_block_t> *waiting;
  if (!waiting) {
    waiting = [NSMutableArray new];
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskApplicationDefined
                                          handler:^NSEvent *(NSEvent *event) {
                                            if (event.subtype != MARK || !waiting.count) return event;
                                            dispatch_block_t first = waiting.firstObject;
                                            [waiting removeObjectAtIndex:0];
                                            first();
                                            return nil;
                                          }];
  }
  [waiting addObject:next];
  [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:MARK data1:0 data2:0]
           atStart:NO];
}

typedef void (^Answer)(id result);

static void click(Request *request, Answer answer) {
  NSPoint at = placeOf(request);
  NSWindow *window = windowAt(at);
  if (!window) return answer(@{FAILED : @"no window is there"});
  NSEventModifierFlags flags = flagsOf(request);
  NSInteger clicks = MAX(1, [request[@"count"] integerValue]);
  NSString *button = request[@"button"] ?: @"left";
  BOOL right = [button isEqual:@"right"], middle = [button isEqual:@"middle"];
  NSEventType down = right ? NSEventTypeRightMouseDown : middle ? NSEventTypeOtherMouseDown : NSEventTypeLeftMouseDown;
  NSEventType up = right ? NSEventTypeRightMouseUp : middle ? NSEventTypeOtherMouseUp : NSEventTypeLeftMouseUp;
  NSDictionary *told = described(window);
  postMouse(NSEventTypeMouseMoved, window, at, flags, 0);
  __block void (^press)(NSInteger) = nil;
  press = ^(NSInteger count) {
    postMouse(down, window, at, flags, count);
    later(0.06, ^{
      postMouse(up, window, at, flags, count);
      if (count < clicks) later(0.06, ^{ press(count + 1); });
      else later(0.05, ^{ press = nil; answer(told); });
    });
  };
  later(0.1, ^{ press(1); });
}

/// Presses at one point, goes to another and lets go there.
static void drag(Request *request, Answer answer) {
  NSPoint from = placeOf(request), to = NSMakePoint([request[@"toX"] doubleValue], [request[@"toY"] doubleValue]);
  NSWindow *window = windowAt(from);
  if (!window) return answer(@{FAILED : @"no window is there"});
  NSInteger steps = 12;
  postMouse(NSEventTypeMouseMoved, window, from, 0, 0);
  later(0.05, ^{ postMouse(NSEventTypeLeftMouseDown, window, from, 0, 1); });
  for (NSInteger step = 1; step <= steps; step++)
    later(0.1 + step * 0.016, ^{
      double part = (double)step / steps;
      NSPoint at = NSMakePoint(from.x + (to.x - from.x) * part, from.y + (to.y - from.y) * part);
      postMouse(NSEventTypeLeftMouseDragged, window, at, 0, 1);
    });
  later(0.2 + steps * 0.016, ^{
    postMouse(NSEventTypeLeftMouseUp, window, to, 0, 1);
    later(0.05, ^{ answer(@YES); });
  });
}

/// An event of the wheel or a touchpad, at a place of the window it is given with.
@interface DriverScroll : NSEvent
@end
static NSWindow *scrolledWindow;
static NSPoint scrolledAt;
@implementation DriverScroll
- (NSPoint)locationInWindow {
  return scrolledAt;
}
- (NSWindow *)window {
  return scrolledWindow;
}
- (NSInteger)windowNumber {
  return scrolledWindow.windowNumber;
}
@end

static void scrollBy(NSWindow *window, NSPoint at, double x, double y, BOOL precise, int64_t phase, int64_t momentum) {
  CGEventRef event = CGEventCreateScrollWheelEvent(NULL, precise ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine, 2, (int32_t)y, (int32_t)x);
  CGEventSetLocation(event, CGPointMake(at.x, at.y));
  if (precise) CGEventSetIntegerValueField(event, kCGScrollWheelEventIsContinuous, 1);
  CGEventSetIntegerValueField(event, kCGScrollWheelEventScrollPhase, phase);
  CGEventSetIntegerValueField(event, kCGScrollWheelEventMomentumPhase, momentum);
  NSEvent *own = [NSEvent eventWithCGEvent:event];
  CFRelease(event);
  object_setClass(own, DriverScroll.class);
  scrolledWindow = window;
  scrolledAt = [window convertPointFromScreen:turned(at)];
  NSView *root = window.contentView.superview ?: window.contentView;
  NSView *view = [root hitTest:[root.superview ?: root convertPoint:scrolledAt fromView:nil]] ?: window.contentView;
  [view scrollWheel:own];
}

/// `notches` turns of a wheel, or with `points` a stroke of two fingers on a touchpad, with what it goes on by.
static void wheel(Request *request, Answer answer) {
  NSPoint at = placeOf(request);
  NSWindow *window = windowAt(at);
  if (!window) return answer(@{FAILED : @"no window is there"});
  postMouse(NSEventTypeMouseMoved, window, at, 0, 0);
  NSInteger notches = [request[@"notches"] integerValue];
  if (notches) {
    NSInteger turns = labs(notches);
    for (NSInteger turn = 0; turn < turns; turn++)
      later(0.05 + turn * 0.03, ^{ scrollBy(window, at, 0, notches > 0 ? 3 : -3, NO, 0, 0); });
    return later(0.1 + turns * 0.03, ^{ answer(@YES); });
  }
  double x = [request[@"pointsX"] doubleValue], y = [request[@"points"] doubleValue];
  NSInteger steps = MAX(2, [request[@"steps"] integerValue]);
  for (NSInteger step = 0; step < steps; step++)
    later(0.05 + step / 60., ^{ scrollBy(window, at, x / steps, y / steps, YES, step ? kCGScrollPhaseChanged : kCGScrollPhaseBegan, 0); });
  later(0.05 + steps / 60., ^{ scrollBy(window, at, 0, 0, YES, kCGScrollPhaseEnded, 0); });
  // It goes on by itself, ever slower.
  NSInteger rest = [request[@"momentum"] boolValue] ? 40 : 0;
  for (NSInteger step = 0; step < rest; step++)
    later(0.07 + (steps + step) / 60., ^{
      double left = pow(0.9, step + 1);
      scrollBy(window, at, x / steps * left, y / steps * left, YES, 0, step ? kCGMomentumScrollPhaseContinue : kCGMomentumScrollPhaseBegin);
    });
  if (rest) later(0.07 + (steps + rest) / 60., ^{ scrollBy(window, at, 0, 0, YES, 0, kCGMomentumScrollPhaseEnd); });
  later(0.15 + (steps + rest) / 60., ^{ answer(@YES); });
}

/// Two fingers that part or close on a touchpad, at a place of the window it is given with.
@interface DriverPinch : DriverScroll
@end
static CGFloat pinched;
static NSEventPhase pinchPhase;
@implementation DriverPinch
- (NSEventType)type {
  return NSEventTypeMagnify;
}
- (CGFloat)magnification {
  return pinched;
}
- (NSEventPhase)phase {
  return pinchPhase;
}
@end

/// Makes what lies there `by` times as large, in steps as a touchpad tells them.
static void pinch(Request *request, Answer answer) {
  NSPoint at = placeOf(request);
  NSWindow *window = windowAt(at);
  if (!window) return answer(@{FAILED : @"no window is there"});
  postMouse(NSEventTypeMouseMoved, window, at, 0, 0);
  NSInteger steps = 20;
  double each = pow([request[@"by"] doubleValue], 1. / steps) - 1;
  for (NSInteger step = 0; step <= steps + 1; step++)
    later(0.05 + step / 60., ^{
      CGEventRef event = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 1, 0);
      CGEventSetLocation(event, CGPointMake(at.x, at.y));
      NSEvent *own = [NSEvent eventWithCGEvent:event];
      CFRelease(event);
      object_setClass(own, DriverPinch.class);
      scrolledWindow = window;
      scrolledAt = [window convertPointFromScreen:turned(at)];
      pinchPhase = step == 0 ? NSEventPhaseBegan : step > steps ? NSEventPhaseEnded : NSEventPhaseChanged;
      pinched = step == 0 || step > steps ? 0 : each;
      NSView *root = window.contentView.superview ?: window.contentView;
      [[root hitTest:[root.superview ?: root convertPoint:scrolledAt fromView:nil]] ?: window.contentView magnifyWithEvent:own];
    });
  later(0.2 + steps / 60., ^{ answer(@YES); });
}

/// Files dragged from another program, as the system tells a window of them, from a pasteboard of their own: the
/// one of the system's drags and the user's clipboard are left alone.
@interface DriverDrag : NSObject
@property NSPasteboard *draggingPasteboard;
@property NSPoint draggingLocation;
@end
@implementation DriverDrag
- (NSDragOperation)draggingSourceOperationMask {
  return NSDragOperationCopy;
}
- (NSInteger)draggingSequenceNumber {
  return 1;
}
/// None of this app's.
- (id)draggingSource {
  return nil;
}
@end

/// Drags `paths` over a place, and with `end` "drop" lets go of them there, or with "leave" goes away with them.
static void dragFiles(Request *request, Answer answer) {
  static DriverDrag *dragged;
  NSPoint at = placeOf(request);
  id window = windowAt(at);
  if (!window) return answer(@{FAILED : @"no window is there"});
  BOOL enters = !dragged;
  if (enters) {
    dragged = [DriverDrag new];
    dragged.draggingPasteboard = [NSPasteboard pasteboardWithUniqueName];
    [dragged.draggingPasteboard declareTypes:@[ NSFilenamesPboardType ] owner:nil];
    [dragged.draggingPasteboard setPropertyList:request[@"paths"] forType:NSFilenamesPboardType];
  }
  dragged.draggingLocation = [window convertPointFromScreen:turned(at)];
  if (enters) [window draggingEntered:(id)dragged];
  NSDragOperation takes = [window draggingUpdated:(id)dragged];
  NSString *end = request[@"end"];
  if (end) {
    if ([end isEqual:@"drop"]) {
      [window performDragOperation:(id)dragged];
      [window concludeDragOperation:(id)dragged];
    } else {
      [window draggingExited:(id)dragged];
    }
    [dragged.draggingPasteboard releaseGlobally];
    dragged = nil;
  }
  later(0.2, ^{ answer(@{@"takes" : @((BOOL)(takes != NSDragOperationNone))}); });
}

static void postKey(CGKeyCode code, BOOL down, NSEventModifierFlags flags, NSString *text) {
  CGEventRef event = CGEventCreateKeyboardEvent(NULL, code, down);
  CGEventSetFlags(event, (CGEventFlags)flags);
  if (text) {
    unichar letters[8];
    NSUInteger length = MIN(text.length, 8);
    [text getCharacters:letters range:NSMakeRange(0, length)];
    CGEventKeyboardSetUnicodeString(event, length, letters);
  }
  NSEvent *own = [NSEvent eventWithCGEvent:event];
  CFRelease(event);
  if (own) [NSApp postEvent:own atStart:NO];
}

/// Presses a key by its code on the keyboard, with others held.
static void press(Request *request, Answer answer) {
  CGKeyCode code = [request[@"key"] unsignedShortValue];
  NSEventModifierFlags flags = flagsOf(request);
  postKey(code, YES, flags, nil);
  later(0.08, ^{
    postKey(code, NO, flags, nil);
    later(0.08, ^{ answer(@YES); });
  });
}

/// The key and what is held with it by which this keyboard's layout writes a letter, or no.
static BOOL keyFor(NSString *letter, CGKeyCode *code, NSEventModifierFlags *flags) {
  TISInputSourceRef source = TISCopyCurrentKeyboardLayoutInputSource();
  CFDataRef data = source ? TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) : NULL;
  BOOL found = NO;
  if (data) {
    const UCKeyboardLayout *layout = (const UCKeyboardLayout *)CFDataGetBytePtr(data);
    for (UInt32 held = 0; held < 4 && !found; held++)
      for (CGKeyCode key = 0; key < 128 && !found; key++) {
        UInt32 modifiers = ((held & 1 ? shiftKey : 0) | (held & 2 ? optionKey : 0)) >> 8, dead = 0;
        UniChar letters[8];
        UniCharCount length = 0;
        OSStatus status = UCKeyTranslate(layout, key, kUCKeyActionDown, modifiers, LMGetKbdType(), 0, &dead, 8, &length, letters);
        if (status || dead || !length || ![letter isEqual:[NSString stringWithCharacters:letters length:length]]) continue;
        *code = key;
        *flags = (held & 1 ? NSEventModifierFlagShift : 0) | (held & 2 ? NSEventModifierFlagOption : 0);
        found = YES;
      }
  }
  if (source) CFRelease(source);
  return found;
}

/// Types each letter by its own key, or gives one that no key writes to what has the keyboard.
static void type(Request *request, Answer answer) {
  NSString *text = request[@"text"];
  double every = MAX(8, [request[@"every"] doubleValue]) / 1000;
  __block double at = 0;
  [text enumerateSubstringsInRange:NSMakeRange(0, text.length)
                           options:NSStringEnumerationByComposedCharacterSequences
                        usingBlock:^(NSString *letter, NSRange own, NSRange around, BOOL *stop) {
                          NSString *asked = [letter isEqual:@"\n"] ? @"\r" : letter;
                          later(at, ^{
                            CGKeyCode code = 0;
                            NSEventModifierFlags flags = 0;
                            if (keyFor(asked, &code, &flags)) {
                              postKey(code, YES, flags, nil);
                              postKey(code, NO, flags, nil);
                              return;
                            }
                            // After the keys before it, which wait for their turn.
                            afterEvents(^{
                              id<NSTextInputClient, NSObject> field = (id)NSApp.keyWindow.firstResponder;
                              if ([field respondsToSelector:@selector(insertText:replacementRange:)])
                                [field insertText:letter replacementRange:NSMakeRange(NSNotFound, 0)];
                            });
                          });
                          at += every;
                        }];
  later(at, ^{ afterEvents(^{ answer(@YES); }); });
}

/// A window as it shows, in the display's pixels, with nothing around it.
static id picture(Request *request) {
  typedef CGImageRef (*Take)(CGRect, uint32_t, uint32_t, uint32_t);
  Take take = (Take)dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
  if (!take) return @{FAILED : @"this macOS takes no pictures of windows this way"};
  // kCGWindowListOptionIncludingWindow; kCGWindowImageBoundsIgnoreFraming | kCGWindowImageBestResolution
  CGImageRef image = take(CGRectNull, 1 << 3, [request[@"window"] unsignedIntValue], (1 << 0) | (1 << 3));
  if (!image) return @{FAILED : @"no picture was taken"};
  NSURL *file = [NSURL fileURLWithPath:request[@"path"]];
  CGImageDestinationRef target = CGImageDestinationCreateWithURL((__bridge CFURLRef)file, CFSTR("public.png"), 1, NULL);
  if (!target) return @{FAILED : @"no such folder"};
  CGImageDestinationAddImage(target, image, NULL);
  BOOL kept = CGImageDestinationFinalize(target);
  NSDictionary *told = @{ @"width" : @(CGImageGetWidth(image)), @"height" : @(CGImageGetHeight(image)), @"kept" : @(kept) };
  CFRelease(target);
  CGImageRelease(image);
  return told;
}

/// What a part tells assistive technology, and how deep it lies.
static void walk(id part, NSInteger depth, NSMutableArray *found) {
  NSMutableDictionary *told = [@{ @"depth" : @(depth) } mutableCopy];
  id (^ask)(SEL) = ^id(SEL selector) {
    if (![part respondsToSelector:selector]) return nil;
    // Some answer only what they said they do.
    if ([part respondsToSelector:@selector(isAccessibilitySelectorAllowed:)] && ![part isAccessibilitySelectorAllowed:selector]) return nil;
    return ((id(*)(id, SEL))[part methodForSelector:selector])(part, selector);
  };
  told[@"role"] = ask(@selector(accessibilityRole));
  told[@"subrole"] = ask(@selector(accessibilitySubrole));
  told[@"title"] = ask(@selector(accessibilityTitle));
  told[@"help"] = ask(@selector(accessibilityHelp));
  id value = ask(@selector(accessibilityValue));
  if ([value isKindOfClass:NSAttributedString.class]) value = [value string];
  if ([value isKindOfClass:NSString.class] || [value isKindOfClass:NSNumber.class]) told[@"value"] = value;
  if ([part respondsToSelector:@selector(isAccessibilityEnabled)]) told[@"enabled"] = @([part isAccessibilityEnabled]);
  if ([part respondsToSelector:@selector(isAccessibilityFocused)]) told[@"focused"] = @([part isAccessibilityFocused]);
  if ([part respondsToSelector:@selector(isAccessibilitySelected)] && [part isAccessibilitySelected]) told[@"selected"] = @YES;
  if ([part respondsToSelector:@selector(isAccessibilityExpanded)] && [part isAccessibilityExpanded]) told[@"expanded"] = @YES;
  if ([part respondsToSelector:@selector(accessibilityFrame)]) [told addEntriesFromDictionary:boxOf([part accessibilityFrame])];
  told[@"class"] = NSStringFromClass([part class]);
  [found addObject:told];
  NSArray *children = ask(@selector(accessibilityChildren));
  if ([children isKindOfClass:NSArray.class])
    for (id child in children) walk(child, depth + 1, found);
}

static NSArray *menuOf(NSMenu *menu) {
  NSMutableArray *items = [NSMutableArray new];
  // As AppKit does before it opens one.
  [menu update];
  for (NSMenuItem *item in menu.itemArray) {
    if (item.separatorItem) {
      [items addObject:@{@"separator" : @YES}];
      continue;
    }
    if (item.hidden) continue;
    NSMutableDictionary *told = [@{ @"title" : item.title, @"enabled" : @(item.enabled), @"on" : @((BOOL)(item.state == NSControlStateValueOn)) } mutableCopy];
    if (item.keyEquivalent.length) {
      told[@"key"] = item.keyEquivalent;
      told[@"held"] = @(item.keyEquivalentModifierMask);
    }
    if (item.alternate) told[@"alternate"] = @YES;
    if (item.action) told[@"action"] = NSStringFromSelector(item.action);
    if (item.submenu) told[@"items"] = menuOf(item.submenu);
    [items addObject:told];
  }
  return items;
}

static id picture(Request *request);

/// Opens a menu of the bar for a moment, over the window, and tells and pictures what is in it then: macOS adds some
/// items of its own only as it opens.
static void openMenu(Request *request, Answer answer) {
  NSMenu *menu = [NSApp.mainMenu itemWithTitle:request[@"title"]].submenu;
  if (!menu) return answer(@{FAILED : @"no such menu"});
  __block NSDictionary *told = nil;
  later(0.6, ^{
    NSMutableArray *pictures = [NSMutableArray new];
    for (NSWindow *window in NSApp.windows)
      if (window.visible && window.level == NSPopUpMenuWindowLevel)
        [pictures addObject:picture(@{@"window" : @(window.windowNumber), @"path" : request[@"path"]})];
    told = @{@"items" : menuOf(menu), @"pictures" : pictures};
    [menu cancelTrackingWithoutAnimation];
  });
  // Goes on once the menu closed. What `later` runs waits for whatever else the main queue is at, so this is not of it.
  afterEvents(^{
    [menu popUpMenuPositioningItem:nil atLocation:turned(placeOf(request)) inView:nil];
    later(0.2, ^{ answer(told ?: @{FAILED : @"it did not open"}); });
  });
}

/// Chooses the item at the end of `path`, by the titles that lead there.
static id choose(NSMenu *menu, NSArray<NSString *> *path) {
  for (NSUInteger at = 0; at < path.count; at++) {
    [menu update];
    NSInteger index = [menu indexOfItemWithTitle:path[at]];
    if (index < 0) return @{FAILED : [@"no item " stringByAppendingString:path[at]]};
    if (at + 1 == path.count) {
      if (![menu itemAtIndex:index].enabled) return @{FAILED : [path[at] stringByAppendingString:@" cannot be chosen"]};
      // After the answer: it may end the app.
      dispatch_async(dispatch_get_main_queue(), ^{ [menu performActionForItemAtIndex:index]; });
      return @YES;
    }
    menu = [menu itemAtIndex:index].submenu;
  }
  return @{FAILED : @"nothing was named"};
}

/// What the app shows in the menu bar's other end: its icon there, and its menu where that has one.
static NSArray *statusItems(void) {
  NSMutableArray *found = [NSMutableArray new];
  for (NSWindow *window in NSApp.windows) {
    if (![NSStringFromClass(window.class) containsString:@"StatusBar"]) continue;
    NSMutableDictionary *told = [described(window) mutableCopy];
    id item = [window respondsToSelector:NSSelectorFromString(@"statusItem")] ? [window valueForKey:@"statusItem"] : nil;
    if ([item isKindOfClass:NSStatusItem.class]) {
      NSStatusBarButton *button = [item button];
      told[@"image"] = @((BOOL)(button.image != nil));
      told[@"template"] = @(button.image.template);
      told[@"imageWidth"] = @(button.image.size.width);
      told[@"imageHeight"] = @(button.image.size.height);
      told[@"tooltip"] = button.toolTip ?: @"";
      if ([item menu]) told[@"items"] = menuOf([item menu]);
    }
    [found addObject:told];
  }
  return found;
}

/// When the display showed each frame since this was asked last, in seconds: told of what the window draws with Metal
/// by the system itself. The first time begins it.
static NSArray *framesShown(void) {
  static NSMutableArray<NSNumber *> *shown;
  if (!shown) {
    shown = [NSMutableArray new];
    Method method = class_getInstanceMethod(CAMetalLayer.class, @selector(nextDrawable));
    id (*next)(id, SEL) = (id (*)(id, SEL))method_getImplementation(method);
    method_setImplementation(method, imp_implementationWithBlock(^id(CAMetalLayer *layer) {
      id<CAMetalDrawable> drawable = next(layer, @selector(nextDrawable));
      [drawable addPresentedHandler:^(id<MTLDrawable> own) {
        @synchronized(shown) { [shown addObject:@(own.presentedTime)]; }
      }];
      return drawable;
    }));
  }
  @synchronized(shown) {
    NSArray *told = [shown copy];
    [shown removeAllObjects];
    return told;
  }
}

static void answerTo(Request *request, Answer answer) {
  NSString *action = request[@"action"];
  NSWindow *window = request[@"window"] ? windowNumbered(request[@"window"]) : nil;
  if ([action isEqual:@"windows"]) {
    NSMutableArray *all = [NSMutableArray new];
    for (NSWindow *own in NSApp.windows) [all addObject:described(own)];
    return answer(all);
  }
  if ([action isEqual:@"click"]) return click(request, answer);
  if ([action isEqual:@"drag"]) return drag(request, answer);
  if ([action isEqual:@"wheel"]) return wheel(request, answer);
  if ([action isEqual:@"pinch"]) return pinch(request, answer);
  if ([action isEqual:@"drag files"]) return dragFiles(request, answer);
  // Told to this app alone, as the system tells every one.
  if ([action isEqual:@"sleep"] || [action isEqual:@"wake"]) {
    NSNotificationName name = [action isEqual:@"sleep"] ? NSWorkspaceWillSleepNotification : NSWorkspaceDidWakeNotification;
    [NSWorkspace.sharedWorkspace.notificationCenter postNotificationName:name object:NSWorkspace.sharedWorkspace];
    return later(0.2, ^{ answer(@YES); });
  }
  if ([action isEqual:@"cancel panel"]) {
    BOOL found = NO;
    for (NSWindow *own in NSApp.windows)
      if (own.visible && [own isKindOfClass:NSSavePanel.class]) found = YES, [(NSSavePanel *)own cancel:nil];
    return later(0.5, ^{ answer(@(found)); });
  }
  if ([action isEqual:@"press"]) return press(request, answer);
  if ([action isEqual:@"type"]) return type(request, answer);
  if ([action isEqual:@"move"]) {
    NSWindow *under = windowAt(placeOf(request));
    if (!under) return answer(@{FAILED : @"no window is there"});
    postMouse(NSEventTypeMouseMoved, under, placeOf(request), 0, 0);
    return later(0.05, ^{ answer(described(under)); });
  }
  if ([action isEqual:@"activate"]) {
    [NSApp activateIgnoringOtherApps:YES];
    [window makeKeyAndOrderFront:nil];
    return later(0.15, ^{ answer(@{@"active" : @(NSApp.active), @"key" : @(window.keyWindow)}); });
  }
  if ([action isEqual:@"picture"]) return answer(picture(request));
  if ([action isEqual:@"parts"]) {
    // The first time wakes it in the app, which then tells it with its next frame.
    NSMutableArray *found = [NSMutableArray new];
    walk(window, 0, found);
    return answer(found);
  }
  if ([action isEqual:@"place"]) {
    NSRect frame = NSMakeRect([request[@"x"] doubleValue], 0, [request[@"width"] doubleValue], [request[@"height"] doubleValue]);
    frame.origin.y = screenHeight() - [request[@"y"] doubleValue] - frame.size.height;
    [window setFrame:frame display:YES];
    return later(0.1, ^{ answer(described(window)); });
  }
  if ([action isEqual:@"minimize"]) {
    window.miniaturized ? [window deminiaturize:nil] : [window miniaturize:nil];
    return later(0.8, ^{ answer(described(window)); });
  }
  if ([action isEqual:@"fullscreen"]) {
    [window toggleFullScreen:nil];
    return later(1.5, ^{ answer(described(window)); });
  }
  if ([action isEqual:@"hide"]) {
    [NSApp hide:nil];
    return later(0.3, ^{ answer(@{@"hidden" : @(NSApp.hidden)}); });
  }
  if ([action isEqual:@"unhide"]) {
    [NSApp unhide:nil];
    return later(0.3, ^{ answer(@{@"hidden" : @(NSApp.hidden)}); });
  }
  // As a click on the app's icon in the Dock does.
  if ([action isEqual:@"reopen"]) {
    BOOL shows = NO;
    for (NSWindow *own in NSApp.windows) shows |= own.visible && ![NSStringFromClass(own.class) containsString:@"StatusBar"];
    if (NSApp.hidden) [NSApp unhide:nil];
    [NSApp activateIgnoringOtherApps:YES];
    BOOL goes = [NSApp.delegate respondsToSelector:@selector(applicationShouldHandleReopen:hasVisibleWindows:)] &&
                [NSApp.delegate applicationShouldHandleReopen:NSApp hasVisibleWindows:shows];
    return later(0.3, ^{ answer(@{@"goes" : @(goes)}); });
  }
  // As the Dock's own Quit and the end of a session do: by the run loop, as the event for that comes. An app may
  // have the system wait until it has ended itself, and a block of the main queue would keep the others from it.
  if ([action isEqual:@"terminate"]) {
    answer(@YES);
    return later(0.05, ^{
      CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, ^{ [NSApp terminate:nil]; });
      CFRunLoopWakeUp(CFRunLoopGetMain());
    });
  }
  if ([action isEqual:@"app"]) {
    return answer(@{
      @"active" : @(NSApp.active), @"hidden" : @(NSApp.hidden), @"policy" : @(NSApp.activationPolicy),
      @"badge" : NSApp.dockTile.badgeLabel ?: @"", @"appearance" : NSApp.effectiveAppearance.name,
      @"name" : NSProcessInfo.processInfo.processName, @"bundle" : NSBundle.mainBundle.bundleIdentifier ?: @"",
      @"reduceMotion" : @(NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion),
    });
  }
  if ([action isEqual:@"appearance"]) {
    id dark = request[@"dark"];
    NSApp.appearance = [dark isKindOfClass:NSNumber.class]
                           ? [NSAppearance appearanceNamed:[dark boolValue] ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua]
                           : nil;
    return later(0.2, ^{ answer(NSApp.effectiveAppearance.name); });
  }
  if ([action isEqual:@"frames"]) return answer(framesShown());
  if ([action isEqual:@"menu"]) return answer(NSApp.mainMenu ? menuOf(NSApp.mainMenu) : @[]);
  if ([action isEqual:@"open menu"]) return openMenu(request, answer);
  if ([action isEqual:@"choose"]) return answer(choose(NSApp.mainMenu, request[@"path"]));
  if ([action isEqual:@"status"]) return answer(statusItems());
  if ([action isEqual:@"clipboard"]) {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    return answer(@{@"types" : board.types ?: @[], @"text" : [board stringForType:NSPasteboardTypeString] ?: @""});
  }
  answer(@{FAILED : [@"unknown request " stringByAppendingString:action ?: @""]});
}

static void serve(const char *path) {
  int listener = socket(AF_UNIX, SOCK_STREAM, 0);
  struct sockaddr_un address = {.sun_family = AF_UNIX};
  strlcpy(address.sun_path, path, sizeof address.sun_path);
  unlink(path);
  if (bind(listener, (struct sockaddr *)&address, sizeof address) || listen(listener, 4)) {
    perror("mac-desktop");
    return;
  }
  for (;;) {
    int connection = accept(listener, NULL, NULL);
    if (connection < 0) return;
    int on = 1;
    setsockopt(connection, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
    FILE *from = fdopen(connection, "r");
    char *line = NULL;
    size_t room = 0;
    ssize_t length;
    while ((length = getline(&line, &room, from)) > 0) {
      @autoreleasepool {
        NSData *text = [NSData dataWithBytes:line length:length];
        Request *request = [NSJSONSerialization JSONObjectWithData:text options:0 error:nil];
        dispatch_semaphore_t answered = dispatch_semaphore_create(0);
        __block id result = nil;
        dispatch_async(dispatch_get_main_queue(), ^{
          @try {
            answerTo(request, ^(id told) {
              result = told ?: NSNull.null;
              dispatch_semaphore_signal(answered);
            });
          } @catch (NSException *failure) {
            result = @{FAILED : failure.reason ?: failure.name};
            dispatch_semaphore_signal(answered);
          }
        });
        BOOL late = dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 30 * NSEC_PER_SEC)) != 0;
        NSString *failed = late ? @"the app's main thread did not answer" : [result isKindOfClass:NSDictionary.class] ? result[FAILED] : nil;
        NSDictionary *told = failed ? @{@"error" : failed} : @{@"result" : result};
        NSMutableData *answer = [[NSJSONSerialization dataWithJSONObject:told options:0 error:nil] mutableCopy];
        [answer appendBytes:"\n" length:1];
        const char *bytes = answer.bytes;
        for (NSUInteger sent = 0; sent < answer.length;) {
          ssize_t wrote = write(connection, bytes + sent, answer.length - sent);
          if (wrote <= 0) break;
          sent += wrote;
        }
      }
    }
    free(line);
    fclose(from);
  }
}

__attribute__((constructor)) static void begin(void) {
  const char *path = getenv("MAC_DESKTOP_SOCKET");
  if (!path) return;
  char *own = strdup(path);
  // What the app starts is not driven.
  unsetenv("MAC_DESKTOP_SOCKET");
  unsetenv("DYLD_INSERT_LIBRARIES");
  [NSThread detachNewThreadWithBlock:^{ serve(own); }];
}
