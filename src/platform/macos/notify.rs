//! Notification banners from Snapmark itself (UserNotifications), so they carry its icon
//! and name. A saved screenshot's banner shows a thumbnail, and clicking it shows the file
//! in Finder.
//!
//! The first banner asks for permission (macOS asks once; it can be changed in System
//! Settings → Notifications). Run outside Snapmark.app, as `cargo run` does, there is no
//! bundle to post as, so banners go through osascript instead, under Script Editor's
//! icon.

use std::cell::RefCell;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSArray, NSBundle, NSError, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAttachment,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

/// Request identifiers for a saved screenshot start with this, followed by its path.
const FILE_PREFIX: &str = "file:";

/// Shows a banner titled "Snapmark". With `file` (a saved screenshot), the banner shows
/// its thumbnail and clicking it shows the file in Finder.
///
/// Waits briefly for macOS to take the banner, because a capture process exits right
/// after posting; never longer than that, so a permission prompt left open doesn't hold
/// anything up (the banner then appears once it is answered).
pub fn notify(title: &str, body: &str, file: Option<&Path>) {
    if !in_app_bundle() {
        osascript(title, body);
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str("Snapmark"));
    content.setSubtitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let file = file.filter(|f| f.is_file());
    if let Some(attachment) = file.and_then(thumbnail) {
        content.setAttachments(&NSArray::from_retained_slice(&[attachment]));
    }
    let id = match file {
        Some(f) => format!("{FILE_PREFIX}{}", f.display()),
        None => format!("{}-{}", std::process::id(), unique()),
    };
    let id = NSString::from_str(&id);
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);

    let (done, posted) = mpsc::channel::<()>();
    let authorized = RcBlock::new(move |granted: Bool, _err: *mut NSError| {
        // Turned off for Snapmark in System Settings: respect that, no fallback.
        if !granted.as_bool() {
            let _ = done.send(());
            return;
        }
        let done = done.clone();
        let added = RcBlock::new(move |_err: *mut NSError| {
            let _ = done.send(());
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&added));
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &authorized,
    );
    let _ = posted.recv_timeout(Duration::from_secs(3));
}

/// Running from Snapmark.app (rather than a bare binary): UserNotifications needs a
/// bundle identifier, and raises an exception without one.
fn in_app_bundle() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

/// A thumbnail for the banner. macOS moves an attachment's file into its own store, so it
/// gets a copy.
fn thumbnail(file: &Path) -> Option<Retained<UNNotificationAttachment>> {
    let copy = std::env::temp_dir().join(format!("snapmark-notification-{}-{}.png", std::process::id(), unique()));
    std::fs::copy(file, &copy).ok()?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&copy.to_string_lossy()));
    // SAFETY: no options dictionary.
    let id = NSString::from_str("shot");
    match unsafe { UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(&id, &url, None) } {
        Ok(a) => Some(a),
        Err(_) => {
            let _ = std::fs::remove_file(&copy);
            None
        }
    }
}

fn unique() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The fallback outside the app bundle.
fn osascript(title: &str, body: &str) {
    let script = format!("display notification {} with title \"Snapmark\" subtitle {}", quote(body), quote(title));
    let _ =
        Command::new("/usr/bin/osascript").args(["-e", &script]).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

thread_local! {
    /// The notification center holds its delegate weakly, so it lives here.
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

/// The menu-bar app handles clicks on banners: macOS hands them to the running app with
/// Snapmark's bundle identifier. Call before the app finishes launching, so a click that
/// launched it is handled too.
pub fn handle_clicks() {
    if !in_app_bundle() {
        return;
    }
    let delegate = Delegate::new();
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    DELEGATE.with(|d| *d.borrow_mut() = Some(delegate));
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SnapmarkNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// A click on a saved screenshot's banner shows the file in Finder.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            if let Some(path) = id.strip_prefix(FILE_PREFIX).filter(|p| Path::new(p).exists()) {
                let url = NSURL::fileURLWithPath(&NSString::from_str(path));
                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
            done.call(());
        }

        /// Banners also show while Snapmark is the active app (its "running" note).
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
