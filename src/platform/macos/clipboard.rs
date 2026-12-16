//! Clipboard on macOS.

use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG, NSPasteboardTypeString};
use objc2_foundation::{NSData, NSString};

/// Puts the PNG on the general pasteboard. The pasteboard server keeps a copy, so it
/// stays pasteable after snapmark exits.
pub fn copy_png(png: &[u8]) -> std::io::Result<()> {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    let data = NSData::with_bytes(png);
    if pb.setData_forType(Some(&data), unsafe { NSPasteboardTypePNG }) {
        Ok(())
    } else {
        Err(std::io::Error::other("the pasteboard refused the image"))
    }
}

/// Puts plain text on the general pasteboard.
pub fn copy_text(text: &str) -> std::io::Result<()> {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    if pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }) {
        Ok(())
    } else {
        Err(std::io::Error::other("the pasteboard refused the text"))
    }
}

/// The pasteboard's plain text, if any.
pub fn paste_text() -> Option<String> {
    let pb = NSPasteboard::generalPasteboard();
    pb.stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string())
}
