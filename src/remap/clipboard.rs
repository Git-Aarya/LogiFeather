use crate::types::ClipboardAction;
use windows::{
    core::{w, HSTRING},
    Data::Json::JsonValue,
    Security::Cryptography::CryptographicBuffer as Buffer,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{DataExchange::*, Memory::*},
        UI::WindowsAndMessaging::*,
    },
};
const TEXT: u32 = 13;
struct Clipboard(HWND);
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Locked(HGLOBAL, *mut u16);
impl Locked {
    fn new(h: HGLOBAL) -> Option<Self> {
        let p = unsafe { GlobalLock(h) }.cast::<u16>();
        if p.is_null() {
            None
        } else {
            Some(Self(h, p))
        }
    }
}
impl Drop for Locked {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}
impl Clipboard {
    fn open() -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .ok()?;
            for _ in 0..5 {
                if OpenClipboard(hwnd).is_ok() {
                    return Some(Self(hwnd));
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = DestroyWindow(hwnd);
            None
        }
    }
    fn read(&self) -> Option<String> {
        unsafe {
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("Clipboard Viewer Ignore"),
            ] {
                if IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok() {
                    return None;
                }
            }
            let h = HGLOBAL(GetClipboardData(TEXT).ok()?.0);
            let size = GlobalSize(h) / 2;
            if size > 8 * 1024 * 1024 {
                return None;
            }
            let locked = Locked::new(h)?;
            let data = std::slice::from_raw_parts(locked.1, size);
            String::from_utf16(&data[..data.iter().position(|&v| v == 0).unwrap_or(size)]).ok()
        }
    }
    fn write(&self, text: &str) -> Option<()> {
        if text.contains('\0') {
            return None;
        }
        let units: Vec<_> = text.encode_utf16().chain([0]).collect();
        self.write_bytes(TEXT, unsafe {
            std::slice::from_raw_parts(units.as_ptr().cast(), units.len() * 2)
        })
    }
    fn write_bytes(&self, format: u32, bytes: &[u8]) -> Option<()> {
        if bytes.is_empty() {
            return None;
        }
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            if let Some(locked) = Locked::new(h) {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), locked.1.cast(), bytes.len());
                drop(locked);
                if EmptyClipboard().is_ok() && SetClipboardData(format, HANDLE(h.0)).is_ok() {
                    return Some(());
                }
            }
            let _ = GlobalFree(h);
            None
        }
    }
}
pub fn write_dib(bytes: &[u8]) -> Option<()> {
    const CF_DIB: u32 = 8;
    Clipboard::open()?.write_bytes(CF_DIB, bytes)
}
pub fn copy_selection_or_read() -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_C, VK_CONTROL};
    let before = unsafe { GetClipboardSequenceNumber() };
    super::executor::send(&super::executor::chord_inputs(&[VK_CONTROL, VK_C]));
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if unsafe { GetClipboardSequenceNumber() } != before {
            break;
        }
    }
    read()
}
pub(super) fn read() -> Option<String> {
    Clipboard::open()?.read()
}
pub(super) fn write(s: &str) -> Option<()> {
    Clipboard::open()?.write(s)
}
pub(super) fn apply(action: ClipboardAction) -> Option<()> {
    let cb = Clipboard::open()?;
    if action == ClipboardAction::Clear {
        return unsafe { EmptyClipboard().ok() };
    }
    cb.write(&transform(action, &cb.read()?)?)
}
pub(super) fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char)
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
fn decode(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let a = (bytes.next()? as char).to_digit(16)?;
            let b = (bytes.next()? as char).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}
fn pretty(s: &str) -> Option<String> {
    // Validate first, preserving original numeric precision and property order.
    JsonValue::Parse(&HSTRING::from(s)).ok()?;
    let mut result = String::new();
    let (mut quoted, mut escape, mut depth, mut prev) = (false, false, 0usize, ' ');
    let newline = |out: &mut String, d: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(d))
    };
    for c in s.chars() {
        if quoted {
            if !escape && c == '"' {
                quoted = false
            }
            escape = !escape && c == '\\';
            result.push(c);
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        let closing = matches!(c, ']' | '}');
        let opening = matches!(prev, '[' | '{');
        if closing {
            depth = depth.checked_sub(1)?;
        }
        if (opening != closing) || prev == ',' {
            newline(&mut result, depth)
        }
        match c {
            '[' | '{' => {
                depth += 1;
                if depth > 128 {
                    return None;
                }
            }
            '"' => quoted = true,
            _ => {}
        }
        result.push(c);
        if c == ':' {
            result.push(' ')
        }
        prev = c;
        if result.len() > 16 * 1024 * 1024 {
            return None;
        }
    }
    Some(result)
}
fn transform(action: ClipboardAction, s: &str) -> Option<String> {
    use ClipboardAction::*;
    Some(match action {
        Clear => String::new(),
        Unformat | PastePlainText => s.to_owned(),
        Lowercase => s.to_lowercase(),
        Uppercase => s.to_uppercase(),
        TitleCase => {
            let mut start = true;
            let mut out = String::new();
            for c in s.chars() {
                if start {
                    out.extend(c.to_uppercase())
                } else {
                    out.extend(c.to_lowercase())
                }
                start = c.is_whitespace();
            }
            out
        }
        ToggleCase => {
            let mut out = String::new();
            for c in s.chars() {
                if c.is_uppercase() {
                    out.extend(c.to_lowercase())
                } else {
                    out.extend(c.to_uppercase())
                }
            }
            out
        }
        TrimWhitespace => s.trim().into(),
        UrlEncode => encode(s),
        UrlDecode => decode(s)?,
        HtmlEncode => s
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;"),
        HtmlDecode => s
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
        Base64Encode => {
            Buffer::EncodeToBase64String(&Buffer::CreateFromByteArray(s.as_bytes()).ok()?)
                .ok()?
                .to_string()
        }
        Base64Decode => {
            let data = Buffer::DecodeFromBase64String(&HSTRING::from(s)).ok()?;
            let mut bytes = windows::core::Array::new();
            Buffer::CopyToByteArray(&data, &mut bytes).ok()?;
            String::from_utf8(bytes.to_vec()).ok()?
        }
        FormatJson => pretty(s)?,
    })
}
#[test]
fn transforms() {
    use ClipboardAction::*;
    for (action, input, expected) in [
        (Clear, "a", ""),
        (Unformat, "a", "a"),
        (PastePlainText, "a", "a"),
        (Lowercase, "AB", "ab"),
        (Uppercase, "ab", "AB"),
        (TitleCase, "tWO  words", "Two  Words"),
        (ToggleCase, "Ab", "aB"),
        (TrimWhitespace, " a ", "a"),
        (UrlEncode, "a \u{fc}", "a%20%C3%BC"),
        (UrlDecode, "%2B", "+"),
        (HtmlEncode, "<&", "&lt;&amp;"),
        (HtmlDecode, "&amp;lt;", "&lt;"),
        (Base64Encode, "hi", "aGk="),
        (Base64Decode, "aGk=", "hi"),
        (
            FormatJson,
            r#"{"a":[1,"x, y"],"b":{}}"#,
            "{\n  \"a\": [\n    1,\n    \"x, y\"\n  ],\n  \"b\": {}\n}",
        ),
    ] {
        assert_eq!(
            transform(action, input).as_deref(),
            Some(expected),
            "{action:?}"
        )
    }
    assert!(transform(FormatJson, "{").is_none());
    assert!(decode("%ZZ").is_none());
}
