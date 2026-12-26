//! US keyboard layout: HID usage IDs, names and key positions.

use crate::types::SilhouetteKind;
use crate::ui::theme::RectF;

/// One run of keys: top and left edge in key units, then `(usage, name, width)`.
type Run = (f32, f32, &'static [(u8, &'static str, f32)]);

/// Names match those used in key bindings.
const MAIN: &[Run] = &[
    (
        1.25,
        0.0,
        &[
            (0x35, "`", 1.0),
            (0x1E, "1", 1.0),
            (0x1F, "2", 1.0),
            (0x20, "3", 1.0),
            (0x21, "4", 1.0),
            (0x22, "5", 1.0),
            (0x23, "6", 1.0),
            (0x24, "7", 1.0),
            (0x25, "8", 1.0),
            (0x26, "9", 1.0),
            (0x27, "0", 1.0),
            (0x2D, "Minus", 1.0),
            (0x2E, "Plus", 1.0),
            (0x2A, "Backspace", 2.0),
        ],
    ),
    (
        2.25,
        0.0,
        &[
            (0x2B, "Tab", 1.5),
            (0x14, "Q", 1.0),
            (0x1A, "W", 1.0),
            (0x08, "E", 1.0),
            (0x15, "R", 1.0),
            (0x17, "T", 1.0),
            (0x1C, "Y", 1.0),
            (0x18, "U", 1.0),
            (0x0C, "I", 1.0),
            (0x12, "O", 1.0),
            (0x13, "P", 1.0),
            (0x2F, "[", 1.0),
            (0x30, "]", 1.0),
            (0x31, "\\", 1.5),
        ],
    ),
    (
        3.25,
        0.0,
        &[
            (0x39, "CapsLock", 1.75),
            (0x04, "A", 1.0),
            (0x16, "S", 1.0),
            (0x07, "D", 1.0),
            (0x09, "F", 1.0),
            (0x0A, "G", 1.0),
            (0x0B, "H", 1.0),
            (0x0D, "J", 1.0),
            (0x0E, "K", 1.0),
            (0x0F, "L", 1.0),
            (0x33, ";", 1.0),
            (0x34, "'", 1.0),
            (0x28, "Enter", 2.25),
        ],
    ),
    (
        4.25,
        0.0,
        &[
            (0xE1, "Shift", 2.25),
            (0x1D, "Z", 1.0),
            (0x1B, "X", 1.0),
            (0x06, "C", 1.0),
            (0x19, "V", 1.0),
            (0x05, "B", 1.0),
            (0x11, "N", 1.0),
            (0x10, "M", 1.0),
            (0x36, ",", 1.0),
            (0x37, "Period", 1.0),
            (0x38, "/", 1.0),
            (0xE5, "RShift", 2.75),
        ],
    ),
    (
        5.25,
        0.0,
        &[
            (0xE0, "Ctrl", 1.25),
            (0xE3, "Win", 1.25),
            (0xE2, "Alt", 1.25),
            (0x2C, "Space", 6.25),
            (0xE6, "RAlt", 1.25),
            (0xE7, "RWin", 1.25),
            (0x65, "Menu", 1.25),
            (0xE4, "RCtrl", 1.25),
        ],
    ),
];

const FUNCTION: &[Run] = &[
    (0.0, 0.0, &[(0x29, "Esc", 1.0)]),
    (
        0.0,
        2.0,
        &[
            (0x3A, "F1", 1.0),
            (0x3B, "F2", 1.0),
            (0x3C, "F3", 1.0),
            (0x3D, "F4", 1.0),
        ],
    ),
    (
        0.0,
        6.5,
        &[
            (0x3E, "F5", 1.0),
            (0x3F, "F6", 1.0),
            (0x40, "F7", 1.0),
            (0x41, "F8", 1.0),
        ],
    ),
    (
        0.0,
        11.0,
        &[
            (0x42, "F9", 1.0),
            (0x43, "F10", 1.0),
            (0x44, "F11", 1.0),
            (0x45, "F12", 1.0),
        ],
    ),
];

const NAVIGATION: &[Run] = &[
    (
        0.0,
        15.25,
        &[
            (0x46, "PrintScreen", 1.0),
            (0x47, "ScrollLock", 1.0),
            (0x48, "Pause", 1.0),
        ],
    ),
    (
        1.25,
        15.25,
        &[
            (0x49, "Insert", 1.0),
            (0x4A, "Home", 1.0),
            (0x4B, "PageUp", 1.0),
        ],
    ),
    (
        2.25,
        15.25,
        &[
            (0x4C, "Delete", 1.0),
            (0x4D, "End", 1.0),
            (0x4E, "PageDown", 1.0),
        ],
    ),
    (4.25, 16.25, &[(0x52, "Up", 1.0)]),
    (
        5.25,
        15.25,
        &[
            (0x50, "Left", 1.0),
            (0x51, "Down", 1.0),
            (0x4F, "Right", 1.0),
        ],
    ),
];

const NUMPAD: &[Run] = &[
    (
        1.25,
        18.5,
        &[
            (0x53, "NumLock", 1.0),
            (0x54, "NumDivide", 1.0),
            (0x55, "NumMultiply", 1.0),
            (0x56, "NumMinus", 1.0),
        ],
    ),
    (
        2.25,
        18.5,
        &[
            (0x5F, "Num7", 1.0),
            (0x60, "Num8", 1.0),
            (0x61, "Num9", 1.0),
            (0x57, "NumPlus", 1.0),
        ],
    ),
    (
        3.25,
        18.5,
        &[
            (0x5C, "Num4", 1.0),
            (0x5D, "Num5", 1.0),
            (0x5E, "Num6", 1.0),
        ],
    ),
    (
        4.25,
        18.5,
        &[
            (0x59, "Num1", 1.0),
            (0x5A, "Num2", 1.0),
            (0x5B, "Num3", 1.0),
            (0x58, "NumEnter", 1.0),
        ],
    ),
    (5.25, 18.5, &[(0x62, "Num0", 2.0), (0x63, "NumPeriod", 1.0)]),
];

pub struct Key {
    pub usage: u8,
    pub name: &'static str,
    /// Position inside the drawing, in the units of [`size`].
    pub rect: RectF,
}

fn blocks(kind: SilhouetteKind) -> &'static [&'static [Run]] {
    match kind {
        SilhouetteKind::FullKeyboard => &[FUNCTION, MAIN, NAVIGATION, NUMPAD],
        SilhouetteKind::CompactKeyboard => &[FUNCTION, MAIN],
        _ => &[FUNCTION, MAIN, NAVIGATION],
    }
}

/// Width and height of the layout in key units.
pub fn size(kind: SilhouetteKind) -> (f32, f32) {
    let width = match kind {
        SilhouetteKind::FullKeyboard => 22.5,
        SilhouetteKind::CompactKeyboard => 15.0,
        _ => 18.25,
    };
    (width, 6.25)
}

pub fn layout(kind: SilhouetteKind) -> impl Iterator<Item = Key> {
    let runs = blocks(kind).iter().copied().flatten();
    runs.flat_map(|&(y, start, keys)| {
        let mut x = start;
        keys.iter().map(move |&(usage, name, w)| {
            let rect = RectF::xywh(x, y, w, 1.0);
            x += w;
            Key { usage, name, rect }
        })
    })
}

pub fn usage_name(usage: u8) -> Option<&'static str> {
    layout(SilhouetteKind::FullKeyboard)
        .find(|key| key.usage == usage)
        .map(|key| key.name)
}

/// Finds a key by the name that recordings and bindings use.
pub fn usage_of(name: &str) -> Option<u8> {
    layout(SilhouetteKind::FullKeyboard)
        .find(|key| key.name.eq_ignore_ascii_case(name))
        .map(|key| key.usage)
}

/// Text that fits on a key cap.
pub fn cap(name: &str) -> &str {
    match name {
        "Backspace" => "Bksp",
        "CapsLock" => "Caps",
        "PrintScreen" => "Prt",
        "ScrollLock" => "Scr",
        "Pause" => "Pse",
        "Insert" => "Ins",
        "Home" => "Hm",
        "PageUp" => "PU",
        "PageDown" => "PD",
        "Delete" => "Del",
        "Minus" | "NumMinus" => "-",
        "Plus" => "=",
        "Period" | "NumPeriod" => ".",
        "Menu" => "Mnu",
        "Up" => "\u{2191}",
        "Down" => "\u{2193}",
        "Left" => "\u{2190}",
        "Right" => "\u{2192}",
        "RShift" => "Shift",
        "RCtrl" => "Ctrl",
        "RAlt" => "Alt",
        "RWin" => "Win",
        "Space" => "",
        "NumLock" => "Num",
        "NumDivide" => "/",
        "NumMultiply" => "*",
        "NumPlus" => "+",
        "NumEnter" => "Ent",
        other => other.strip_prefix("Num").unwrap_or(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_do_not_overlap() {
        for kind in [
            SilhouetteKind::FullKeyboard,
            SilhouetteKind::TklKeyboard,
            SilhouetteKind::CompactKeyboard,
        ] {
            let keys: Vec<Key> = layout(kind).collect();
            let (w, h) = size(kind);
            for (i, key) in keys.iter().enumerate() {
                assert!(key.rect.right <= w && key.rect.bottom <= h, "{}", key.name);
                for other in &keys[..i] {
                    assert_ne!(key.usage, other.usage);
                    let shared = key.rect.intersect(&other.rect);
                    assert!(shared.width() * shared.height() < 1e-3, "{}", key.name);
                }
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for key in layout(SilhouetteKind::FullKeyboard) {
            assert_eq!(usage_of(key.name), Some(key.usage));
            assert_eq!(usage_name(key.usage), Some(key.name));
        }
        assert_eq!(usage_of("a"), Some(0x04));
        assert_eq!(usage_of("F12"), Some(0x45));
    }
}
