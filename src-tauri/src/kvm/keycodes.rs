//! Shared PS/2 Set 1 `(scancode, extended)` <-> Windows `vk` <-> Linux `evdev` keycode <-> Web `KeyboardEvent.code` table.
//! Single source of truth used by X11, Wayland EIS, evdev/uinput, and "Ver tela" remote viewer input.

pub struct KeyEntry {
    pub scan: u16,
    pub extended: bool,
    #[cfg_attr(windows, allow(dead_code))]
    pub vk: u16,
    #[cfg_attr(windows, allow(dead_code))]
    pub evdev: u16,
    pub code: &'static str,
}

// evdev keycodes match `<linux/input-event-codes.h>`.
pub const KEY_TABLE: &[KeyEntry] = &[
    KeyEntry { scan: 0x01, extended: false, vk: 0x1B, evdev: 1, code: "Escape" },
    KeyEntry { scan: 0x02, extended: false, vk: 0x31, evdev: 2, code: "Digit1" },
    KeyEntry { scan: 0x03, extended: false, vk: 0x32, evdev: 3, code: "Digit2" },
    KeyEntry { scan: 0x04, extended: false, vk: 0x33, evdev: 4, code: "Digit3" },
    KeyEntry { scan: 0x05, extended: false, vk: 0x34, evdev: 5, code: "Digit4" },
    KeyEntry { scan: 0x06, extended: false, vk: 0x35, evdev: 6, code: "Digit5" },
    KeyEntry { scan: 0x07, extended: false, vk: 0x36, evdev: 7, code: "Digit6" },
    KeyEntry { scan: 0x08, extended: false, vk: 0x37, evdev: 8, code: "Digit7" },
    KeyEntry { scan: 0x09, extended: false, vk: 0x38, evdev: 9, code: "Digit8" },
    KeyEntry { scan: 0x0A, extended: false, vk: 0x39, evdev: 10, code: "Digit9" },
    KeyEntry { scan: 0x0B, extended: false, vk: 0x30, evdev: 11, code: "Digit0" },
    KeyEntry { scan: 0x0C, extended: false, vk: 0xBD, evdev: 12, code: "Minus" },
    KeyEntry { scan: 0x0D, extended: false, vk: 0xBB, evdev: 13, code: "Equal" },
    KeyEntry { scan: 0x0E, extended: false, vk: 0x08, evdev: 14, code: "Backspace" },
    KeyEntry { scan: 0x0F, extended: false, vk: 0x09, evdev: 15, code: "Tab" },
    KeyEntry { scan: 0x10, extended: false, vk: 0x51, evdev: 16, code: "KeyQ" },
    KeyEntry { scan: 0x11, extended: false, vk: 0x57, evdev: 17, code: "KeyW" },
    KeyEntry { scan: 0x12, extended: false, vk: 0x45, evdev: 18, code: "KeyE" },
    KeyEntry { scan: 0x13, extended: false, vk: 0x52, evdev: 19, code: "KeyR" },
    KeyEntry { scan: 0x14, extended: false, vk: 0x54, evdev: 20, code: "KeyT" },
    KeyEntry { scan: 0x15, extended: false, vk: 0x59, evdev: 21, code: "KeyY" },
    KeyEntry { scan: 0x16, extended: false, vk: 0x55, evdev: 22, code: "KeyU" },
    KeyEntry { scan: 0x17, extended: false, vk: 0x49, evdev: 23, code: "KeyI" },
    KeyEntry { scan: 0x18, extended: false, vk: 0x4F, evdev: 24, code: "KeyO" },
    KeyEntry { scan: 0x19, extended: false, vk: 0x50, evdev: 25, code: "KeyP" },
    KeyEntry { scan: 0x1A, extended: false, vk: 0xDB, evdev: 26, code: "BracketLeft" },  // ABNT2: acute accent / grave
    KeyEntry { scan: 0x1B, extended: false, vk: 0xDD, evdev: 27, code: "BracketRight" }, // ABNT2: [ / {
    KeyEntry { scan: 0x1C, extended: false, vk: 0x0D, evdev: 28, code: "Enter" },
    KeyEntry { scan: 0x1D, extended: false, vk: 0xA2, evdev: 29, code: "ControlLeft" },
    KeyEntry { scan: 0x1E, extended: false, vk: 0x41, evdev: 30, code: "KeyA" },
    KeyEntry { scan: 0x1F, extended: false, vk: 0x53, evdev: 31, code: "KeyS" },
    KeyEntry { scan: 0x20, extended: false, vk: 0x44, evdev: 32, code: "KeyD" },
    KeyEntry { scan: 0x21, extended: false, vk: 0x46, evdev: 33, code: "KeyF" },
    KeyEntry { scan: 0x22, extended: false, vk: 0x47, evdev: 34, code: "KeyG" },
    KeyEntry { scan: 0x23, extended: false, vk: 0x48, evdev: 35, code: "KeyH" },
    KeyEntry { scan: 0x24, extended: false, vk: 0x4A, evdev: 36, code: "KeyJ" },
    KeyEntry { scan: 0x25, extended: false, vk: 0x4B, evdev: 37, code: "KeyK" },
    KeyEntry { scan: 0x26, extended: false, vk: 0x4C, evdev: 38, code: "KeyL" },
    KeyEntry { scan: 0x27, extended: false, vk: 0xBA, evdev: 39, code: "Semicolon" },    // ABNT2: Ç
    KeyEntry { scan: 0x28, extended: false, vk: 0xDE, evdev: 40, code: "Quote" },        // ABNT2: ~ / ^
    KeyEntry { scan: 0x29, extended: false, vk: 0xC0, evdev: 41, code: "Backquote" },    // ABNT2: ' / "
    KeyEntry { scan: 0x2A, extended: false, vk: 0xA0, evdev: 42, code: "ShiftLeft" },
    KeyEntry { scan: 0x2B, extended: false, vk: 0xDC, evdev: 43, code: "Backslash" },    // ABNT2: ] / }
    KeyEntry { scan: 0x2C, extended: false, vk: 0x5A, evdev: 44, code: "KeyZ" },
    KeyEntry { scan: 0x2D, extended: false, vk: 0x58, evdev: 45, code: "KeyX" },
    KeyEntry { scan: 0x2E, extended: false, vk: 0x43, evdev: 46, code: "KeyC" },
    KeyEntry { scan: 0x2F, extended: false, vk: 0x56, evdev: 47, code: "KeyV" },
    KeyEntry { scan: 0x30, extended: false, vk: 0x42, evdev: 48, code: "KeyB" },
    KeyEntry { scan: 0x31, extended: false, vk: 0x4E, evdev: 49, code: "KeyN" },
    KeyEntry { scan: 0x32, extended: false, vk: 0x4D, evdev: 50, code: "KeyM" },
    KeyEntry { scan: 0x33, extended: false, vk: 0xBC, evdev: 51, code: "Comma" },
    KeyEntry { scan: 0x34, extended: false, vk: 0xBE, evdev: 52, code: "Period" },
    KeyEntry { scan: 0x35, extended: false, vk: 0xBF, evdev: 53, code: "Slash" },        // ABNT2: ; / :
    KeyEntry { scan: 0x36, extended: false, vk: 0xA1, evdev: 54, code: "ShiftRight" },
    KeyEntry { scan: 0x37, extended: false, vk: 0x6A, evdev: 55, code: "NumpadMultiply" },
    KeyEntry { scan: 0x38, extended: false, vk: 0xA4, evdev: 56, code: "AltLeft" },
    KeyEntry { scan: 0x39, extended: false, vk: 0x20, evdev: 57, code: "Space" },
    KeyEntry { scan: 0x3A, extended: false, vk: 0x14, evdev: 58, code: "CapsLock" },
    KeyEntry { scan: 0x3B, extended: false, vk: 0x70, evdev: 59, code: "F1" },
    KeyEntry { scan: 0x3C, extended: false, vk: 0x71, evdev: 60, code: "F2" },
    KeyEntry { scan: 0x3D, extended: false, vk: 0x72, evdev: 61, code: "F3" },
    KeyEntry { scan: 0x3E, extended: false, vk: 0x73, evdev: 62, code: "F4" },
    KeyEntry { scan: 0x3F, extended: false, vk: 0x74, evdev: 63, code: "F5" },
    KeyEntry { scan: 0x40, extended: false, vk: 0x75, evdev: 64, code: "F6" },
    KeyEntry { scan: 0x41, extended: false, vk: 0x76, evdev: 65, code: "F7" },
    KeyEntry { scan: 0x42, extended: false, vk: 0x77, evdev: 66, code: "F8" },
    KeyEntry { scan: 0x43, extended: false, vk: 0x78, evdev: 67, code: "F9" },
    KeyEntry { scan: 0x44, extended: false, vk: 0x79, evdev: 68, code: "F10" },
    KeyEntry { scan: 0x45, extended: true, vk: 0x90, evdev: 69, code: "NumLock" },
    KeyEntry { scan: 0x46, extended: false, vk: 0x91, evdev: 70, code: "ScrollLock" },
    KeyEntry { scan: 0x47, extended: false, vk: 0x67, evdev: 71, code: "Numpad7" },
    KeyEntry { scan: 0x48, extended: false, vk: 0x68, evdev: 72, code: "Numpad8" },
    KeyEntry { scan: 0x49, extended: false, vk: 0x69, evdev: 73, code: "Numpad9" },
    KeyEntry { scan: 0x4A, extended: false, vk: 0x6D, evdev: 74, code: "NumpadSubtract" },
    KeyEntry { scan: 0x4B, extended: false, vk: 0x64, evdev: 75, code: "Numpad4" },
    KeyEntry { scan: 0x4C, extended: false, vk: 0x65, evdev: 76, code: "Numpad5" },
    KeyEntry { scan: 0x4D, extended: false, vk: 0x66, evdev: 77, code: "Numpad6" },
    KeyEntry { scan: 0x4E, extended: false, vk: 0x6B, evdev: 78, code: "NumpadAdd" },
    KeyEntry { scan: 0x4F, extended: false, vk: 0x61, evdev: 79, code: "Numpad1" },
    KeyEntry { scan: 0x50, extended: false, vk: 0x62, evdev: 80, code: "Numpad2" },
    KeyEntry { scan: 0x51, extended: false, vk: 0x63, evdev: 81, code: "Numpad3" },
    KeyEntry { scan: 0x52, extended: false, vk: 0x60, evdev: 82, code: "Numpad0" },
    KeyEntry { scan: 0x53, extended: false, vk: 0x6E, evdev: 83, code: "NumpadDecimal" },
    KeyEntry { scan: 0x56, extended: false, vk: 0xE2, evdev: 86, code: "IntlBackslash" }, // ABNT2: \ |
    KeyEntry { scan: 0x57, extended: false, vk: 0x7A, evdev: 87, code: "F11" },
    KeyEntry { scan: 0x58, extended: false, vk: 0x7B, evdev: 88, code: "F12" },
    KeyEntry { scan: 0x73, extended: false, vk: 0xC1, evdev: 89, code: "IntlRo" },        // ABNT2: / ?
    KeyEntry { scan: 0x1C, extended: true, vk: 0x0D, evdev: 96, code: "NumpadEnter" },
    KeyEntry { scan: 0x1D, extended: true, vk: 0xA3, evdev: 97, code: "ControlRight" },
    KeyEntry { scan: 0x35, extended: true, vk: 0x6F, evdev: 98, code: "NumpadDivide" },
    KeyEntry { scan: 0x37, extended: true, vk: 0x2C, evdev: 99, code: "PrintScreen" },
    KeyEntry { scan: 0x38, extended: true, vk: 0xA5, evdev: 100, code: "AltRight" },     // AltGr
    KeyEntry { scan: 0x47, extended: true, vk: 0x24, evdev: 102, code: "Home" },
    KeyEntry { scan: 0x48, extended: true, vk: 0x26, evdev: 103, code: "ArrowUp" },
    KeyEntry { scan: 0x49, extended: true, vk: 0x21, evdev: 104, code: "PageUp" },
    KeyEntry { scan: 0x4B, extended: true, vk: 0x25, evdev: 105, code: "ArrowLeft" },
    KeyEntry { scan: 0x4D, extended: true, vk: 0x27, evdev: 106, code: "ArrowRight" },
    KeyEntry { scan: 0x4F, extended: true, vk: 0x23, evdev: 107, code: "End" },
    KeyEntry { scan: 0x50, extended: true, vk: 0x28, evdev: 108, code: "ArrowDown" },
    KeyEntry { scan: 0x51, extended: true, vk: 0x22, evdev: 109, code: "PageDown" },
    KeyEntry { scan: 0x52, extended: true, vk: 0x2D, evdev: 110, code: "Insert" },
    KeyEntry { scan: 0x53, extended: true, vk: 0x2E, evdev: 111, code: "Delete" },
    KeyEntry { scan: 0x20, extended: true, vk: 0xAD, evdev: 113, code: "AudioVolumeMute" },
    KeyEntry { scan: 0x2E, extended: true, vk: 0xAE, evdev: 114, code: "AudioVolumeDown" },
    KeyEntry { scan: 0x30, extended: true, vk: 0xAF, evdev: 115, code: "AudioVolumeUp" },
    KeyEntry { scan: 0x59, extended: false, vk: 0x92, evdev: 117, code: "NumpadEqual" },
    KeyEntry { scan: 0x45, extended: false, vk: 0x13, evdev: 119, code: "Pause" },
    KeyEntry { scan: 0x7E, extended: false, vk: 0xC2, evdev: 121, code: "NumpadComma" },  // ABNT2 numpad .
    KeyEntry { scan: 0x7D, extended: false, vk: 0xFF, evdev: 124, code: "IntlYen" },
    KeyEntry { scan: 0x5B, extended: true, vk: 0x5B, evdev: 125, code: "MetaLeft" },
    KeyEntry { scan: 0x5C, extended: true, vk: 0x5C, evdev: 126, code: "MetaRight" },
    KeyEntry { scan: 0x5D, extended: true, vk: 0x5D, evdev: 127, code: "ContextMenu" },
    KeyEntry { scan: 0x19, extended: true, vk: 0xB0, evdev: 163, code: "MediaTrackNext" },
    KeyEntry { scan: 0x22, extended: true, vk: 0xB3, evdev: 164, code: "MediaPlayPause" },
    KeyEntry { scan: 0x10, extended: true, vk: 0xB1, evdev: 165, code: "MediaTrackPrevious" },
    KeyEntry { scan: 0x24, extended: true, vk: 0xB2, evdev: 166, code: "MediaStop" },
    KeyEntry { scan: 0x64, extended: false, vk: 0x7C, evdev: 183, code: "F13" },
    KeyEntry { scan: 0x65, extended: false, vk: 0x7D, evdev: 184, code: "F14" },
    KeyEntry { scan: 0x66, extended: false, vk: 0x7E, evdev: 185, code: "F15" },
    KeyEntry { scan: 0x67, extended: false, vk: 0x7F, evdev: 186, code: "F16" },
    KeyEntry { scan: 0x68, extended: false, vk: 0x80, evdev: 187, code: "F17" },
    KeyEntry { scan: 0x69, extended: false, vk: 0x81, evdev: 188, code: "F18" },
    KeyEntry { scan: 0x6A, extended: false, vk: 0x82, evdev: 189, code: "F19" },
    KeyEntry { scan: 0x6B, extended: false, vk: 0x83, evdev: 190, code: "F20" },
    KeyEntry { scan: 0x6C, extended: false, vk: 0x84, evdev: 191, code: "F21" },
    KeyEntry { scan: 0x6D, extended: false, vk: 0x85, evdev: 192, code: "F22" },
    KeyEntry { scan: 0x6E, extended: false, vk: 0x86, evdev: 193, code: "F23" },
    KeyEntry { scan: 0x76, extended: false, vk: 0x87, evdev: 194, code: "F24" },
];

#[cfg(any(target_os = "linux", test))]
pub fn scancode_to_evdev(scan: u16, extended: bool, vk: u16) -> Option<u16> {
    if scan != 0 {
        if let Some(e) = KEY_TABLE
            .iter()
            .find(|k| k.scan == scan && k.extended == extended)
        {
            return Some(e.evdev);
        }
        if !extended {
            if let Some(e) = KEY_TABLE.iter().find(|k| k.scan == scan) {
                return Some(e.evdev);
            }
        }
    }
    let norm_vk = match vk {
        0x10 => 0xA0, // VK_SHIFT -> LShift
        0x11 => 0xA2, // VK_CONTROL -> LCtrl
        0x12 => 0xA4, // VK_MENU -> LAlt
        _ => vk,
    };
    if norm_vk != 0 {
        return KEY_TABLE.iter().find(|k| k.vk == norm_vk).map(|k| k.evdev);
    }
    None
}

#[cfg(any(target_os = "linux", test))]
pub fn evdev_to_scancode(evdev_code: u16) -> Option<(u16, bool, u16)> {
    KEY_TABLE
        .iter()
        .find(|k| k.evdev == evdev_code)
        .map(|k| (k.scan, k.extended, k.vk))
}

pub fn browser_code_to_scancode(code: &str) -> Option<(u16, bool)> {
    if code == "OSLeft" {
        return Some((0x5B, true));
    }
    if code == "OSRight" {
        return Some((0x5C, true));
    }
    KEY_TABLE
        .iter()
        .find(|k| k.code == code)
        .map(|k| (k.scan, k.extended))
}

#[cfg(any(target_os = "linux", test))]
pub fn x11_keycode_to_evdev(keycode: u8) -> u16 {
    (keycode as u16).saturating_sub(8)
}

#[cfg(any(target_os = "linux", test))]
pub fn evdev_to_x11_keycode(evdev_code: u16) -> Option<u8> {
    let kc = evdev_code.checked_add(8)?;
    u8::try_from(kc).ok()
}

#[cfg(target_os = "linux")]
pub fn is_ctrl_evdev(evdev_code: u16) -> bool {
    matches!(evdev_code, 29 | 97)
}

#[cfg(target_os = "linux")]
pub fn is_alt_evdev(evdev_code: u16) -> bool {
    matches!(evdev_code, 56 | 100)
}

#[cfg(target_os = "linux")]
pub fn is_esc_evdev(evdev_code: u16) -> bool {
    evdev_code == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn key_table_has_unique_mappings_and_round_trips() {
        let mut evdevs = HashSet::new();
        let mut scans = HashSet::new();
        for entry in KEY_TABLE {
            assert!(
                evdevs.insert(entry.evdev),
                "duplicate evdev {} for {}",
                entry.evdev,
                entry.code
            );
            assert!(
                scans.insert((entry.scan, entry.extended)),
                "duplicate scancode ({:#x}, {}) for {}",
                entry.scan,
                entry.extended,
                entry.code
            );
            let mapped = scancode_to_evdev(entry.scan, entry.extended, entry.vk)
                .expect("scancode_to_evdev must find table entry");
            assert_eq!(mapped, entry.evdev, "failed scancode -> evdev for {}", entry.code);
            let (s, ext, vk) =
                evdev_to_scancode(mapped).expect("evdev_to_scancode must find table entry");
            assert_eq!((s, ext, vk), (entry.scan, entry.extended, entry.vk));
        }
    }

    #[test]
    fn abnt2_modifiers_numpad_and_media_round_trip() {
        // ABNT2 key set: Ç (Semicolon 0x27), ´ (BracketLeft 0x1A), ~ (Quote 0x28), ' (Backquote 0x29),
        // \ | (IntlBackslash 0x56), / ? (IntlRo 0x73), Numpad . (NumpadComma 0x7E), AltGr (AltRight 0x38 ext)
        let abnt2_and_special = [
            (0x27, false, 0xBA, 39),  // Ç
            (0x1A, false, 0xDB, 26),  // ´
            (0x28, false, 0xDE, 40),  // ~
            (0x29, false, 0xC0, 41),  // '
            (0x56, false, 0xE2, 86),  // IntlBackslash \ |
            (0x73, false, 0xC1, 89),  // IntlRo / ?
            (0x7E, false, 0xC2, 121), // NumpadComma
            (0x38, true, 0xA5, 100),  // AltGr
            (0x1D, true, 0xA3, 97),   // CtrlRight
            (0x36, false, 0xA1, 54),  // ShiftRight
            (0x5B, true, 0x5B, 125),  // MetaLeft
            (0x1C, true, 0x0D, 96),   // NumpadEnter
            (0x30, true, 0xAF, 115),  // VolumeUp
            (0x2E, true, 0xAE, 114),  // VolumeDown
            (0x20, true, 0xAD, 113),  // VolumeMute
            (0x22, true, 0xB3, 164),  // MediaPlayPause
            (0x01, false, 0x1B, 1),   // Escape
        ];
        for (scan, ext, vk, ev) in abnt2_and_special {
            assert_eq!(scancode_to_evdev(scan, ext, 0), Some(ev));
            assert_eq!(evdev_to_scancode(ev), Some((scan, ext, vk)));
            let x11 = evdev_to_x11_keycode(ev).unwrap();
            assert_eq!(x11_keycode_to_evdev(x11), ev);
        }
        assert_eq!(browser_code_to_scancode("IntlRo"), Some((0x73, false)));
        assert_eq!(browser_code_to_scancode("AltRight"), Some((0x38, true)));
    }

    #[test]
    fn browser_code_table_matches_legacy() {
        let legacy: &[(&str, u16, bool)] = &[
            ("Escape", 0x01, false),
            ("Digit1", 0x02, false),
            ("Digit2", 0x03, false),
            ("Digit3", 0x04, false),
            ("Digit4", 0x05, false),
            ("Digit5", 0x06, false),
            ("Digit6", 0x07, false),
            ("Digit7", 0x08, false),
            ("Digit8", 0x09, false),
            ("Digit9", 0x0A, false),
            ("Digit0", 0x0B, false),
            ("Minus", 0x0C, false),
            ("Equal", 0x0D, false),
            ("Backspace", 0x0E, false),
            ("Tab", 0x0F, false),
            ("KeyQ", 0x10, false),
            ("KeyW", 0x11, false),
            ("KeyE", 0x12, false),
            ("KeyR", 0x13, false),
            ("KeyT", 0x14, false),
            ("KeyY", 0x15, false),
            ("KeyU", 0x16, false),
            ("KeyI", 0x17, false),
            ("KeyO", 0x18, false),
            ("KeyP", 0x19, false),
            ("BracketLeft", 0x1A, false),
            ("BracketRight", 0x1B, false),
            ("Enter", 0x1C, false),
            ("ControlLeft", 0x1D, false),
            ("KeyA", 0x1E, false),
            ("KeyS", 0x1F, false),
            ("KeyD", 0x20, false),
            ("KeyF", 0x21, false),
            ("KeyG", 0x22, false),
            ("KeyH", 0x23, false),
            ("KeyJ", 0x24, false),
            ("KeyK", 0x25, false),
            ("KeyL", 0x26, false),
            ("Semicolon", 0x27, false),
            ("Quote", 0x28, false),
            ("Backquote", 0x29, false),
            ("ShiftLeft", 0x2A, false),
            ("Backslash", 0x2B, false),
            ("KeyZ", 0x2C, false),
            ("KeyX", 0x2D, false),
            ("KeyC", 0x2E, false),
            ("KeyV", 0x2F, false),
            ("KeyB", 0x30, false),
            ("KeyN", 0x31, false),
            ("KeyM", 0x32, false),
            ("Comma", 0x33, false),
            ("Period", 0x34, false),
            ("Slash", 0x35, false),
            ("ShiftRight", 0x36, false),
            ("NumpadMultiply", 0x37, false),
            ("AltLeft", 0x38, false),
            ("Space", 0x39, false),
            ("CapsLock", 0x3A, false),
            ("F1", 0x3B, false),
            ("F2", 0x3C, false),
            ("F3", 0x3D, false),
            ("F4", 0x3E, false),
            ("F5", 0x3F, false),
            ("F6", 0x40, false),
            ("F7", 0x41, false),
            ("F8", 0x42, false),
            ("F9", 0x43, false),
            ("F10", 0x44, false),
            ("NumLock", 0x45, true),
            ("ScrollLock", 0x46, false),
            ("Numpad7", 0x47, false),
            ("Numpad8", 0x48, false),
            ("Numpad9", 0x49, false),
            ("NumpadSubtract", 0x4A, false),
            ("Numpad4", 0x4B, false),
            ("Numpad5", 0x4C, false),
            ("Numpad6", 0x4D, false),
            ("NumpadAdd", 0x4E, false),
            ("Numpad1", 0x4F, false),
            ("Numpad2", 0x50, false),
            ("Numpad3", 0x51, false),
            ("Numpad0", 0x52, false),
            ("NumpadDecimal", 0x53, false),
            ("IntlBackslash", 0x56, false),
            ("F11", 0x57, false),
            ("F12", 0x58, false),
            ("IntlRo", 0x73, false),
            ("NumpadComma", 0x7E, false),
            ("NumpadEnter", 0x1C, true),
            ("ControlRight", 0x1D, true),
            ("NumpadDivide", 0x35, true),
            ("PrintScreen", 0x37, true),
            ("AltRight", 0x38, true),
            ("Home", 0x47, true),
            ("ArrowUp", 0x48, true),
            ("PageUp", 0x49, true),
            ("ArrowLeft", 0x4B, true),
            ("ArrowRight", 0x4D, true),
            ("End", 0x4F, true),
            ("ArrowDown", 0x50, true),
            ("PageDown", 0x51, true),
            ("Insert", 0x52, true),
            ("Delete", 0x53, true),
            ("MetaLeft", 0x5B, true),
            ("OSLeft", 0x5B, true),
            ("MetaRight", 0x5C, true),
            ("OSRight", 0x5C, true),
            ("ContextMenu", 0x5D, true),
            ("F13", 0x64, false),
            ("F14", 0x65, false),
            ("F15", 0x66, false),
            ("F16", 0x67, false),
            ("F17", 0x68, false),
            ("F18", 0x69, false),
            ("F19", 0x6A, false),
            ("F20", 0x6B, false),
            ("F21", 0x6C, false),
            ("F22", 0x6D, false),
            ("F23", 0x6E, false),
            ("F24", 0x76, false),
        ];
        assert_eq!(legacy.len(), 120); // 118 legacy match arms (+2 OSLeft/OSRight aliases)
        for &(code, scan, ext) in legacy {
            assert_eq!(
                browser_code_to_scancode(code),
                Some((scan, ext)),
                "mismatch for legacy code {code}"
            );
        }
        assert_eq!(browser_code_to_scancode("UnknownKey"), None);
    }
}
