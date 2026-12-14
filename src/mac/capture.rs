//! Screen capture on macOS through ScreenCaptureKit (macOS 14+).
//!
//! Each display is captured at its size in points, so one image pixel is one unit of the
//! overlay's coordinate space, as on Linux at 100% scale. ScreenCaptureKit does the
//! downscaling on Retina displays.

use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDisplayBounds, CGImage, CGImageAlphaInfo,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};

/// One captured display: tightly packed RGBA8, `width * height * 4` bytes.
pub struct OutputImage {
    #[allow(dead_code)] // Wayland matches outputs by name; here `pos` comes with the image.
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Top-left corner in global desktop coordinates (points, origin at the main
    /// display's top-left corner, y down).
    pub pos: Option<(f32, f32)>,
}

const TIMEOUT: Duration = Duration::from_secs(5);

/// True once the user has allowed Screen Recording for this app.
pub fn has_permission() -> bool {
    CGPreflightScreenCaptureAccess()
}

/// Shows the system prompt the first time; afterwards macOS only points the user to
/// System Settings. Returns whether access is already granted.
pub fn request_permission() -> bool {
    CGRequestScreenCaptureAccess()
}

fn ns_error(e: *mut NSError) -> String {
    match unsafe { e.as_ref() } {
        Some(e) => e.localizedDescription().to_string(),
        None => "unknown error".into(),
    }
}

fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel::<Result<Retained<SCShareableContent>, String>>();
    let block = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let r = match unsafe { Retained::retain(content) } {
            Some(c) => Ok(c),
            None => Err(ns_error(err)),
        };
        let _ = tx.send(r);
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&block) };
    rx.recv_timeout(TIMEOUT).map_err(|_| "timed out listing displays".to_string())?
}

/// Wrapper so a CGImage can cross from ScreenCaptureKit's queue to ours.
struct SendImage(Option<objc2_core_foundation::CFRetained<CGImage>>);
unsafe impl Send for SendImage {}

fn screenshot(display: &SCDisplay, w: usize, h: usize) -> Result<objc2_core_foundation::CFRetained<CGImage>, String> {
    let filter = unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), display, &NSArray::new())
    };
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(w);
        config.setHeight(h);
        config.setShowsCursor(false);
    }
    let (tx, rx) = mpsc::channel::<(SendImage, String)>();
    let block = RcBlock::new(move |img: *mut CGImage, err: *mut NSError| {
        let img = NonNull::new(img).map(|p| unsafe { objc2_core_foundation::CFRetained::retain(p) });
        let msg = if img.is_none() { ns_error(err) } else { String::new() };
        let _ = tx.send((SendImage(img), msg));
    });
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &config, Some(&block));
    }
    let (img, msg) = rx.recv_timeout(TIMEOUT).map_err(|_| "timed out capturing a display".to_string())?;
    img.0.ok_or(msg)
}

/// Draws `img` into a `w × h` RGBA buffer (scaling if the sizes differ).
fn to_rgba(img: &CGImage, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; w * h * 4];
    let space = CGColorSpace::new_device_rgb().ok_or("no RGB colour space")?;
    // Byte order default + premultiplied-last = R, G, B, A in memory. Screens are opaque,
    // so premultiplied and straight alpha are the same here.
    let info = CGImageAlphaInfo::PremultipliedLast.0;
    let ctx = unsafe {
        CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info)
    }
    .ok_or("could not create a bitmap context")?;
    CGContext::draw_image(
        Some(&ctx),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)),
        Some(img),
    );
    drop(ctx);
    Ok(buf)
}

/// Captures every display.
pub fn capture_all() -> Result<Vec<OutputImage>, String> {
    let content = shareable_content().map_err(|e| {
        if has_permission() {
            e
        } else {
            format!("Screen Recording permission is off ({e})")
        }
    })?;
    let displays = unsafe { content.displays() };
    let mut out = Vec::new();
    for display in displays.iter() {
        let id = unsafe { display.displayID() };
        let b = CGDisplayBounds(id);
        let (w, h) = (b.size.width.round().max(1.0) as usize, b.size.height.round().max(1.0) as usize);
        let img = screenshot(&display, w, h)?;
        let rgba = to_rgba(&img, w, h)?;
        out.push(OutputImage {
            name: format!("display{id}"),
            width: w as u32,
            height: h as u32,
            rgba,
            pos: Some((b.origin.x as f32, b.origin.y as f32)),
        });
    }
    if out.is_empty() {
        return Err("no displays found".into());
    }
    Ok(out)
}
