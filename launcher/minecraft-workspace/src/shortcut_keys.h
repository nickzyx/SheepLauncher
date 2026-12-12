#pragma once

#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>

typedef NS_OPTIONS(NSUInteger, MWShortcutModifiers) {
    MWShortcutCommand = 1 << 0,
    MWShortcutShift = 1 << 1,
    MWShortcutOption = 1 << 2,
    MWShortcutControl = 1 << 3,
};

static inline NSString *shortcutCharacters(const UCKeyboardLayout *layout, UInt16 code, UInt32 modifiers) {
    UInt32 deadKeyState = 0;
    UniChar characters[4];
    UniCharCount length = 0;
    UCKeyTranslate(layout, code, kUCKeyActionDown, modifiers, LMGetKbdType(), 0,
        &deadKeyState, sizeof characters / sizeof characters[0], &length, characters);
    if (deadKeyState != 0) {
        UCKeyTranslate(layout, kVK_Space, kUCKeyActionDown, modifiers, LMGetKbdType(), 0,
            &deadKeyState, sizeof characters / sizeof characters[0], &length, characters);
    }
    return [NSString stringWithCharacters:characters length:length];
}

static inline BOOL isLowercaseASCII(NSString *key) {
    for (NSUInteger index = 0; index < key.length; index++) {
        unichar character = [key characterAtIndex:index];
        if (character < 'a' || character > 'z') {
            return NO;
        }
    }
    return YES;
}

static inline const UCKeyboardLayout *shortcutKeyboardLayout(TISInputSourceRef source) {
    CFDataRef data = source ? TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) : NULL;
    return data ? (const UCKeyboardLayout *)CFDataGetBytePtr(data) : NULL;
}

static inline NSString *printableShortcutKey(const UCKeyboardLayout *layout, UInt16 code,
                                            MWShortcutModifiers *modifiers) {
    if (!layout) {
        return nil;
    }

    // Match GPUI's macOS keystrokes, including layouts with a separate Command layer.
    UInt32 command = cmdKey >> 8;
    UInt32 shift = shiftKey >> 8;
    BOOL useCommand = (*modifiers & MWShortcutCommand) ||
        (![shortcutCharacters(layout, kVK_ANSI_A, 0) canBeConvertedToEncoding:NSASCIIStringEncoding] &&
          [shortcutCharacters(layout, kVK_ANSI_A, command) canBeConvertedToEncoding:NSASCIIStringEncoding]);
    NSString *key = shortcutCharacters(layout, code, useCommand ? command : 0);
    if ((*modifiers & MWShortcutShift) && !isLowercaseASCII(key)) {
        NSString *shifted = shortcutCharacters(layout, code, shift);
        if (useCommand) {
            NSString *commandShifted = shortcutCharacters(layout, code, command | shift);
            if (![commandShifted isEqualToString:key]) {
                shifted = commandShifted;
            }
        }
        // GPUI keeps Shift for ASCII letters and folds it into the key for symbols.
        *modifiers &= ~MWShortcutShift;
        key = shifted;
    }
    return key;
}
