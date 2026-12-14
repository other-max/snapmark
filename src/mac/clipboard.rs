//! Clipboard and notifications on macOS.

use std::process::{Command, Stdio};

use objc2_app_kit::{NSPasteboard, NSPasteboardTypePNG};
use objc2_foundation::NSData;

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

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A banner through osascript: needs no notification entitlement of our own.
pub fn notify(title: &str, body: &str) {
    let script = format!("display notification {} with title \"Snapmark\" subtitle {}", quote(body), quote(title));
    let _ = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
