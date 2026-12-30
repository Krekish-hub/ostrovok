//! Exact root-window class checks with a stack buffer and no persistent cache.
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetClassNameW, GA_ROOT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Desktop,
    Widget,
    Other,
}

fn ascii_class(name: &[u16], expected: &[u8]) -> bool {
    name.len() == expected.len()
        && name.iter().zip(expected).all(|(&wide, &byte)| wide == u16::from(byte))
}

fn classify(name: &[u16]) -> Kind {
    if ascii_class(name, b"OstrovokWid") {
        Kind::Widget
    } else if ascii_class(name, b"Progman")
        || ascii_class(name, b"WorkerW")
        || ascii_class(name, b"OstrovokPal")
    {
        Kind::Desktop
    } else {
        Kind::Other
    }
}

// Caller has already resolved GA_ROOT. Never allocate a decoded String, and do
// not retain HWND results: a window can be destroyed or its handle recycled.
unsafe fn root_kind(root: HWND) -> Kind {
    let mut name = [0u16; 64];
    let count = GetClassNameW(root, &mut name);
    if count <= 0 {
        Kind::Other
    } else {
        classify(&name[..count as usize])
    }
}

/// Desktop hosts and island satellites, based solely on the root class.
pub fn on_desk(h: HWND) -> bool {
    if h.is_invalid() {
        return false;
    }
    unsafe { matches!(root_kind(GetAncestor(h, GA_ROOT)), Kind::Desktop | Kind::Widget) }
}

/// Preserve the explicit host shortcut, including root == desk == null.
pub(super) unsafe fn is_desk(h: HWND, desk: HWND) -> bool {
    if h.is_invalid() {
        return false;
    }
    let root = GetAncestor(h, GA_ROOT);
    root == desk || matches!(root_kind(root), Kind::Desktop | Kind::Widget)
}

/// Widgets suppress wallpaper taps; other desktop satellites do not.
pub(super) unsafe fn is_widget(h: HWND) -> bool {
    if h.is_invalid() {
        return false;
    }
    root_kind(GetAncestor(h, GA_ROOT)) == Kind::Widget
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(text: &str) -> Kind {
        let mut name = [0u16; 64];
        let mut count = 0;
        for unit in text.encode_utf16() {
            name[count] = unit;
            count += 1;
        }
        classify(&name[..count])
    }

    #[test]
    fn exact_supported_classes() {
        for name in ["Progman", "WorkerW", "OstrovokPal"] {
            assert_eq!(class(name), Kind::Desktop);
        }
        assert_eq!(class("OstrovokWid"), Kind::Widget);
    }

    #[test]
    fn prefixes_suffixes_case_and_nuls_do_not_match() {
        for name in ["", "Progma", "ProgmanX", "progman", "Workerw", "OstrovokWi", "OstrovokWidExtra", "OstrovokWid\0", "Other"] {
            assert_eq!(class(name), Kind::Other, "{name:?}");
        }
    }

    #[test]
    fn malformed_and_non_ascii_utf16_do_not_match() {
        assert_eq!(classify(&[0xd800]), Kind::Other);
        assert_eq!(classify(&[0xdc00]), Kind::Other);
        assert_eq!(class("Prögman"), Kind::Other);
        let mut name = [0u16; 7];
        for (unit, byte) in name.iter_mut().zip(b"Progman") {
            *unit = u16::from(*byte);
        }
        name[0] = 0xd800;
        assert_eq!(classify(&name), Kind::Other);
    }
}