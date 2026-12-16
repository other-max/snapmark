//! Automatic updates through Sparkle (https://sparkle-project.org), the usual updater for
//! Mac apps outside the App Store.
//!
//! Once a day Sparkle reads the appcast (an RSS feed published with each release, at the
//! `SUFeedURL` in Info.plist), and when there is a newer version it downloads the disk
//! image, checks its EdDSA signature against `SUPublicEDKey`, then quits Snapmark,
//! replaces it and opens the new one.
//!
//! macos/bundle.sh puts Sparkle.framework in the app's Contents/Frameworks. It is loaded
//! at run time rather than linked, so `cargo build` and `cargo run` need no Sparkle; a
//! binary run outside the app bundle just has no updater, and its menu item opens the
//! releases page instead.
//!
//! Snapmark has no windows of its own, so an update found by the daily check must not
//! jump in front of whatever the person is typing into (Return would press "Install").
//! Sparkle shows it behind the other apps; this module adds a notification and renames
//! the menu item to "Install Update…", which brings it to the front.

use std::cell::{Cell, RefCell};
use std::process::Command;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSString};
use tray_icon::menu::MenuItem;


const RELEASES_URL: &str = "https://github.com/other-max/snapmark/releases/latest";

/// The menu item's text when no update is waiting.
pub const CHECK_LABEL: &str = "Check for Updates…";

thread_local! {
    /// The updater and its delegate. Sparkle holds the delegate weakly, so it lives here.
    static UPDATER: RefCell<Option<(Retained<AnyObject>, Retained<Delegate>)>> = const { RefCell::new(None) };
    /// The menu's "Check for Updates…" item, renamed while an update is waiting.
    static MENU_ITEM: RefCell<Option<MenuItem>> = const { RefCell::new(None) };
    /// Sparkle is about to show a scheduled update in front of the other apps.
    static IN_FOCUS: Cell<bool> = const { Cell::new(false) };
}

/// Loads Sparkle and starts its daily check. Call once the app has finished launching.
/// `item` is the menu item that calls [`check_now`].
pub fn start(mtm: MainThreadMarker, item: MenuItem) {
    MENU_ITEM.with(|m| *m.borrow_mut() = Some(item));
    let Some(class) = load_sparkle() else { return };
    let delegate = Delegate::new(mtm);
    // SAFETY: -[SPUStandardUpdaterController initWithStartingUpdater:updaterDelegate:
    // userDriverDelegate:] (Sparkle 2). Nil updater delegate; ours for the user driver.
    let controller: Option<Retained<AnyObject>> = unsafe {
        let obj: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![
            obj,
            initWithStartingUpdater: true,
            updaterDelegate: std::ptr::null::<AnyObject>(),
            userDriverDelegate: &*delegate
        ]
    };
    match controller {
        Some(c) => UPDATER.with(|u| *u.borrow_mut() = Some((c, delegate))),
        None => log::warn!("Sparkle's updater controller failed to start"),
    }
}

/// Finds Sparkle.framework inside the app bundle and loads it.
fn load_sparkle() -> Option<&'static AnyClass> {
    let frameworks = NSBundle::mainBundle().privateFrameworksPath()?;
    let path = frameworks.stringByAppendingPathComponent(&NSString::from_str("Sparkle.framework"));
    let bundle = NSBundle::bundleWithPath(&path)?;
    // SAFETY: loads code that runs its initializers; this is Sparkle, shipped inside the
    // signed app bundle by macos/bundle.sh.
    if !unsafe { bundle.load() } {
        log::warn!("Sparkle.framework is in the app but didn't load; no automatic updates");
        return None;
    }
    let class = AnyClass::get(c"SPUStandardUpdaterController");
    if class.is_none() {
        log::warn!("Sparkle loaded without SPUStandardUpdaterController; no automatic updates");
    }
    class
}

/// "Check for Updates…" (or "Install Update…") in the menu. Brings Snapmark forward so
/// Sparkle's window opens in front, not behind the app that has focus.
pub fn check_now(mtm: MainThreadMarker) {
    let Some(controller) = UPDATER.with(|u| u.borrow().as_ref().map(|(c, _)| c.clone())) else {
        // Not running from Snapmark.app (or Sparkle failed): the releases page will do.
        let _ = Command::new("/usr/bin/open").arg(RELEASES_URL).spawn();
        return;
    };
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    // SAFETY: -[SPUStandardUpdaterController checkForUpdates:], sender may be nil.
    let () = unsafe { msg_send![&*controller, checkForUpdates: std::ptr::null::<AnyObject>()] };
}

fn set_label(text: &str) {
    MENU_ITEM.with(|m| {
        if let Some(item) = m.borrow().as_ref() {
            item.set_text(text);
        }
    });
}

define_class!(
    /// Sparkle's SPUStandardUserDriverDelegate: the "gentle reminders" Sparkle suggests
    /// for apps that run in the background.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SnapmarkUpdaterDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    impl Delegate {
        #[unsafe(method(supportsGentleScheduledUpdateReminders))]
        fn supports_gentle_reminders(&self) -> bool {
            true
        }

        /// A scheduled check found an update. Sparkle shows it in front only when it
        /// thinks that's welcome (just after launch, or after the Mac sat idle);
        /// otherwise it goes behind the other apps. Sparkle still shows it either way.
        #[unsafe(method(standardUserDriverShouldHandleShowingScheduledUpdate:andInImmediateFocus:))]
        fn should_handle_scheduled(&self, _update: &AnyObject, immediate_focus: bool) -> bool {
            IN_FOCUS.with(|f| f.set(immediate_focus));
            true
        }

        /// An update is about to be shown. When it goes behind the other apps, the
        /// notification and the renamed menu item point to it.
        #[unsafe(method(standardUserDriverWillHandleShowingUpdate:forUpdate:state:))]
        fn will_show_update(&self, _handled: bool, update: &AnyObject, state: &AnyObject) {
            // SAFETY: SPUUserUpdateState.userInitiated and SUAppcastItem.displayVersionString.
            let user_initiated: bool = unsafe { msg_send![state, userInitiated] };
            let version: Option<Retained<NSString>> = unsafe { msg_send![update, displayVersionString] };
            let version = version.map(|v| v.to_string()).unwrap_or_default();
            set_label(&format!("Install Update {version}…"));
            if !user_initiated && !IN_FOCUS.with(Cell::get) {
                super::notify(
                    "Snapmark update available",
                    &format!("Version {version} is ready. Choose Install Update… in Snapmark's menu-bar menu."),
                    None,
                );
            }
        }

        #[unsafe(method(standardUserDriverWillFinishUpdateSession))]
        fn will_finish(&self) {
            set_label(CHECK_LABEL);
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
