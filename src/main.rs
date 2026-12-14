//! snapmark: region screenshot → annotate → save + copy (with drop shadow).
//!
//! `snapmark`                 capture a region, then annotate (Linux); on macOS, start
//!                            the menu-bar app that owns the capture hotkey
//! `snapmark --shot`          capture a region, then annotate (both)
//! `snapmark --render-test OUT.png`  draw one of every annotation onto a test card

#[cfg(target_os = "linux")]
mod capture;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac::capture;
mod config;
mod doc;
mod editor;
mod export;
mod icons;
mod keys;
mod render;

fn render_test(out: &str) {
    use doc::{p, Obj, PALETTE};
    let (w, h) = (900u32, 520u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let v = if ((x / 40) + (y / 40)) % 2 == 0 { 236 } else { 246 };
            data.extend_from_slice(&[v, v, (v as u32 + 4).min(255) as u8, 255]);
        }
    }
    let base = render::pixmap_from_rgba(w, h, data);
    let mut objs = vec![
        Obj::Arrow { pts: vec![p(60.0, 80.0), p(200.0, 40.0), p(330.0, 140.0)], color: PALETTE[0], width: 5.0, head: true, from: None },
        Obj::Arrow { pts: vec![p(60.0, 200.0), p(330.0, 230.0)], color: PALETTE[4], width: 3.0, head: true, from: None },
        Obj::Arrow { pts: vec![p(60.0, 300.0), p(160.0, 260.0), p(240.0, 340.0), p(330.0, 290.0)], color: PALETTE[3], width: 5.0, head: false, from: None },
        Obj::Rect { center: p(520.0, 110.0), size: (180.0, 100.0), rot: 0.0, color: PALETTE[0], width: 5.0, cross: false },
        Obj::Rect { center: p(760.0, 120.0), size: (150.0, 90.0), rot: 0.3, color: PALETTE[6], width: 5.0, cross: true },
        Obj::Step { n: 1, center: p(470.0, 300.0), tip: p(470.0 - 27.0, 300.0 + 36.0), color: PALETTE[0], r: 17.0 },
        Obj::Step { n: 2, center: p(560.0, 300.0), tip: p(650.0, 380.0), color: PALETTE[4], r: 17.0 },
        Obj::Step { n: 12, center: p(470.0, 430.0), tip: p(520.0, 430.0), color: PALETTE[2], r: 23.0 },
        Obj::Text { center: p(220.0, 430.0), text: "Click here to\nsubmit the form".into(), size: 22.0, rot: 0.0, color: PALETTE[0], measured: (0.0, 0.0), tid: 1 },
        Obj::Text { center: p(760.0, 300.0), text: "Rotated note".into(), size: 18.0, rot: -0.25, color: PALETTE[2], measured: (0.0, 0.0), tid: 2 },
        Obj::Arrow { pts: vec![p(0.0, 0.0), p(330.0, 380.0), p(380.0, 300.0)], color: PALETTE[0], width: 5.0, head: true, from: Some(1) },
        Obj::Emoji { center: p(640.0, 450.0), ch: "✅".into(), size: 56.0, rot: 0.0, measured: (0.0, 0.0) },
        Obj::Emoji { center: p(760.0, 440.0), ch: "🔥".into(), size: 84.0, rot: 0.4, measured: (0.0, 0.0) },
    ];
    let mut r = render::Renderer::new();
    r.render(&base, &mut objs, None); // measure text
    doc::resolve_attachments(&mut objs);
    let pm = r.render(&base, &mut objs, None);
    let img = export::Rgba { width: w, height: h, data: render::rgba_from_pixmap(&pm) };
    let sh = config::ShadowCfg::default();
    let img = export::with_drop_shadow(&img, &export::Shadow { radius: sh.radius, offset: (0, sh.offset_y), opacity: sh.opacity });
    std::fs::write(out, export::encode_png(&img)).expect("write");
    println!("{out}");
}

/// Runs after the overlay has closed: shadow, PNG, save, clipboard, notification.
/// `save: false` copies to the clipboard only.
fn save_and_copy(img: export::Rgba, save: bool, config: &config::Config) {
    let sh = &config.shadow;
    let out = if sh.enabled {
        export::with_drop_shadow(&img, &export::Shadow { radius: sh.radius, offset: (0, sh.offset_y), opacity: sh.opacity })
    } else {
        img
    };
    let png = export::encode_png(&out);
    if !save {
        if let Err(e) = export::copy_to_clipboard(&png) {
            eprintln!("snapmark: clipboard failed: {e}");
        }
        export::notify_copied();
        return;
    }
    let saved = match export::save(&png, &config.save_dir()) {
        Ok(path) => {
            println!("{}", path.display());
            Some(path)
        }
        Err(e) => {
            eprintln!("snapmark: save failed: {e}");
            None
        }
    };
    // Path first, then the image: Ctrl+V pastes the image and the path sits one entry
    // back in clipboard history (same as the old flameshot-copy "both").
    // (macOS keeps no clipboard history, so there the image alone is copied.)
    #[cfg(target_os = "linux")]
    if let Some(path) = &saved {
        export::copy_text(&path.display().to_string());
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    if let Err(e) = export::copy_to_clipboard(&png) {
        eprintln!("snapmark: clipboard failed: {e}");
    }
    if let Some(path) = &saved {
        export::notify(path);
    }
}

fn keymap(config: &config::Config) -> keys::Keymap {
    let (km, warnings) = keys::Keymap::new(config.left_handed, &config.keys);
    for w in warnings {
        eprintln!("snapmark: {w}");
    }
    km
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().collect();
    let config = config::Config::load();
    match args.get(1).map(String::as_str) {
        Some("--render-test") => render_test(args.get(2).map_or("render-test.png", |s| s)),
        Some("--shot") => shot(&config),
        #[cfg(target_os = "linux")]
        Some("--serve-clipboard") => export::serve_clipboard(args.get(2).map_or("image/png", |s| s)),
        #[cfg(target_os = "linux")]
        None => shot(&config),
        #[cfg(target_os = "macos")]
        None => mac::agent::run(&config),
        Some(other) => eprintln!("snapmark: unknown argument {other}"),
    }
}

fn shot(config: &config::Config) {
    match capture::capture_all() {
        Ok(images) => {
            if let Some((img, save)) = editor::run(images, keymap(config)) {
                save_and_copy(img, save, config);
            }
        }
        Err(e) => {
            eprintln!("snapmark: capture failed: {e}");
            #[cfg(target_os = "macos")]
            {
                mac::clipboard::notify("Capture failed", &e);
                if !capture::has_permission() {
                    mac::agent::open_screen_recording_settings();
                }
            }
        }
    }
}
