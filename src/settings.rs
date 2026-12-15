//! The Settings window (`snapmark --settings`): the everyday settings with controls, and
//! a live preview of the drop shadow. Every change is written to config.toml right away,
//! in place: comments and settings the window doesn't show (such as `[keys]`) are kept.
//!
//! It runs in a process of its own, like a capture: the event loop can only start once
//! per process, and the macOS and Windows tray apps must stay responsive meanwhile.

use cosmic::app::{Settings, Task};
use cosmic::iced::{Alignment, Length, Size};
use cosmic::widget::{self, settings};
use cosmic::{ApplicationExt, Core, Element};

use crate::config::{self, Config, ShadowCfg};
use crate::export::Rgba;

/// Slider ranges. The config accepts more (radius up to 200, offset ±200); a value
/// outside the slider's range shows at its end and is kept until the slider is moved.
const RADIUS_MAX: u32 = 60;
const OFFSET_MAX: i32 = 40;

/// Opens the Settings window and returns once it is closed.
pub fn run() {
    let settings = Settings::default()
        .size(Size::new(560.0, 860.0))
        .size_limits(cosmic::iced::Limits::NONE.min_width(420.0).min_height(360.0))
        // macOS and Windows: the system's own title bar, like any other window there.
        .client_decorations(cfg!(target_os = "linux"));
    if let Err(e) = cosmic::app::run::<Window>(settings, ()) {
        crate::platform::report_error("The Settings window failed", &e);
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    SaveDir(String),
    LeftHanded(bool),
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    Hotkey(String),
    ShadowOn(bool),
    Radius(u32),
    Offset(i32),
    Opacity(u32),
    /// A slider was let go: save what it set.
    Commit,
    EditFile,
    /// Reread the file (after editing it by hand).
    Reload,
}

struct Window {
    core: Core,
    /// What the controls show.
    shown: Config,
    /// What the file holds, as far as this window knows: only settings that differ from
    /// it are written, so the file doesn't fill up with defaults.
    saved: Config,
    /// The hotkey field as typed; it is saved only while it parses.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    hotkey_text: String,
    /// Problems in the file as it was read; the last save's error.
    warnings: Vec<String>,
    error: Option<String>,
    preview: widget::image::Handle,
}

impl Window {
    fn load(&mut self) {
        let (c, warnings) = Config::load();
        self.hotkey_text = c.hotkey.clone().unwrap_or_default();
        self.shown = c.clone();
        self.saved = c;
        self.warnings = warnings;
        self.error = None;
        self.preview = preview(&self.shown.shadow);
    }

    /// Writes each setting that changed since the last save.
    fn save(&mut self) {
        let (new, old) = (&self.shown, &self.saved);
        if new == old {
            return;
        }
        let result = config::edit(|doc| write_changes(doc, new, old));
        match result {
            Ok(()) => {
                self.saved = self.shown.clone();
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn shadow_changed(&mut self) {
        self.preview = preview(&self.shown.shadow);
    }

    fn view_window(&self) -> Element<'_, Msg> {
        let space = cosmic::theme::spacing();
        let c = &self.shown;
        let mut page = widget::Column::new().spacing(space.space_m).padding(space.space_m).max_width(640);

        for w in &self.warnings {
            page = page.push(widget::warning(w.clone()));
        }
        if let Some(e) = &self.error {
            page = page.push(widget::warning(e.clone()));
        }

        // Screenshots
        let default_dir = Config::default().save_dir().display().to_string();
        let dir_input = widget::text_input(default_dir, c.save_dir.clone().unwrap_or_default())
            .on_input(Msg::SaveDir)
            .width(Length::Fill);
        let mut dir_help = String::from("Where screenshots are saved. Leave empty for the default.");
        if std::env::var_os("SNAPMARK_DIR").is_some() {
            dir_help.push_str(" Right now the SNAPMARK_DIR environment variable overrides it.");
        } else if c.save_dir().is_file() {
            dir_help = "That is a file, not a folder: saving will fail.".into();
        }
        let shots = settings::section()
            .title("Screenshots")
            .add(settings::item_row(vec![
                widget::Column::new()
                    .spacing(space.space_xxs)
                    .push(widget::text::body("Save to"))
                    .push(dir_input)
                    .push(widget::text::caption(dir_help))
                    .into(),
            ]))
            .add(
                settings::item::builder("Left-handed")
                    .description(
                        "Mouse in your left hand: the letter shortcuts move to the right half of the keyboard.",
                    )
                    .toggler(c.left_handed, Msg::LeftHanded),
            );
        page = page.push(shots);
        page = page.push(self.hotkey_section());

        // Drop shadow
        let s = &c.shadow;
        let preview =
            widget::container(widget::image(self.preview.clone()).content_fit(cosmic::iced::ContentFit::ScaleDown))
                .center(Length::Fill)
                .height(200)
                .padding(space.space_s)
                .class(cosmic::theme::Container::custom(|_| cosmic::iced::widget::container::Style {
                    // A light backdrop in light and dark themes alike, so the shadow shows.
                    background: Some(cosmic::iced::Color::from_rgb8(0xe8, 0xe8, 0xeb).into()),
                    border: cosmic::iced::Border { radius: 8.0.into(), ..Default::default() },
                    ..Default::default()
                }));
        let slider = |label: &'static str, shown: String, w: Element<'static, Msg>| {
            settings::item_row(vec![
                widget::text::body(label).width(Length::Fixed(90.0)).into(),
                w,
                widget::text::body(shown).width(Length::Fixed(48.0)).align_x(Alignment::End).into(),
            ])
        };
        let mut shadow = settings::section()
            .title("Drop shadow")
            .add(settings::item::builder("Shadow around saved screenshots").toggler(s.enabled, Msg::ShadowOn));
        if s.enabled {
            shadow = shadow
                .add(slider(
                    "Softness",
                    format!("{} px", s.radius),
                    widget::slider(0..=RADIUS_MAX, s.radius.min(RADIUS_MAX), Msg::Radius)
                        .on_release(Msg::Commit)
                        .into(),
                ))
                .add(slider(
                    "Drop",
                    format!("{} px", s.offset_y),
                    widget::slider(-OFFSET_MAX..=OFFSET_MAX, s.offset_y.clamp(-OFFSET_MAX, OFFSET_MAX), Msg::Offset)
                        .on_release(Msg::Commit)
                        .into(),
                ))
                .add(slider(
                    "Darkness",
                    format!("{}%", percent(s.opacity)),
                    widget::slider(0..=100, percent(s.opacity), Msg::Opacity).on_release(Msg::Commit).into(),
                ));
        }
        page = page.push(shadow);
        if s.enabled {
            page = page.push(preview);
        }

        // Buttons
        let path = config::path();
        page = page.push(
            widget::Column::new()
                .spacing(space.space_xs)
                .push(widget::text::caption(format!(
                    "Saved as you go to {}. Key rebinding and every other setting are \
                     in that file.",
                    path.display()
                )))
                .push(
                    widget::Row::new()
                        .spacing(space.space_xs)
                        .push(widget::button::standard("Edit config file").on_press(Msg::EditFile))
                        .push(widget::button::standard("Reload").on_press(Msg::Reload)),
                ),
        );

        let page = widget::container(page).center_x(Length::Fill);
        widget::scrollable(page).height(Length::Fill).into()
    }

    /// macOS and Windows: the global capture shortcut. Linux binds it in the desktop.
    #[cfg(not(target_os = "linux"))]
    fn hotkey_section(&self) -> Element<'_, Msg> {
        use crate::platform::agent::DEFAULT_HOTKEY;
        let space = cosmic::theme::spacing();
        let help = match parse_hotkey(&self.hotkey_text) {
            Ok(_) => format!(
                "Applies when this window closes. Leave empty for the default ({DEFAULT_HOTKEY}). \
                 Examples: cmd+shift+2, ctrl+alt+S, F13."
            ),
            Err(e) => format!("Not saved: {e}"),
        };
        settings::section()
            .title("Capture shortcut")
            .add(settings::item_row(vec![
                widget::Column::new()
                    .spacing(space.space_xxs)
                    .push(widget::text_input(DEFAULT_HOTKEY, &self.hotkey_text).on_input(Msg::Hotkey))
                    .push(widget::text::caption(help))
                    .into(),
            ]))
            .into()
    }

    #[cfg(target_os = "linux")]
    fn hotkey_section(&self) -> Element<'_, Msg> {
        settings::section()
            .title("Capture shortcut")
            .add(widget::text::body(
                "Set it in your desktop's keyboard settings: add a custom shortcut that runs \
                 snapmark. On COSMIC: Settings → Keyboard → Custom shortcuts.",
            ))
            .into()
    }
}

/// "" is the default; anything else must parse as a global hotkey.
#[cfg(not(target_os = "linux"))]
fn parse_hotkey(s: &str) -> Result<Option<String>, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    s.parse::<global_hotkey::hotkey::HotKey>().map(|_| Some(s.to_string())).map_err(|e| e.to_string())
}

/// Changes `doc` (the config file) from `old` to `new`, setting by setting. A setting put
/// back to its default is removed from the file rather than written out.
fn write_changes(doc: &mut toml_edit::DocumentMut, new: &Config, old: &Config) {
    let (d, ds) = (Config::default(), ShadowCfg::default());
    let root = doc.as_table_mut();
    if new.save_dir != old.save_dir {
        put(root, "save_dir", new.save_dir.clone().map(toml_edit::value));
    }
    if new.left_handed != old.left_handed {
        put(root, "left_handed", (new.left_handed != d.left_handed).then(|| toml_edit::value(new.left_handed)));
    }
    if new.hotkey != old.hotkey {
        put(root, "hotkey", new.hotkey.clone().map(toml_edit::value));
    }
    let (s, o) = (&new.shadow, &old.shadow);
    if s == o {
        return;
    }
    if !root.contains_key("shadow") {
        root.insert("shadow", toml_edit::table());
    }
    let Some(t) = root.get_mut("shadow").and_then(|t| t.as_table_like_mut()) else { return };
    if s.enabled != o.enabled {
        put(t, "enabled", (s.enabled != ds.enabled).then(|| toml_edit::value(s.enabled)));
    }
    if s.radius != o.radius {
        put(t, "radius", (s.radius != ds.radius).then(|| toml_edit::value(i64::from(s.radius))));
    }
    if s.offset_y != o.offset_y {
        put(t, "offset_y", (s.offset_y != ds.offset_y).then(|| toml_edit::value(i64::from(s.offset_y))));
    }
    if s.opacity != o.opacity {
        put(t, "opacity", (s.opacity != ds.opacity).then(|| toml_edit::value(two_decimals(s.opacity))));
    }
}

/// Sets `key`, or removes it for `None` (the default).
fn put(table: &mut dyn toml_edit::TableLike, key: &str, value: Option<toml_edit::Item>) {
    match value {
        Some(v) => {
            table.insert(key, v);
        }
        None => {
            table.remove(key);
        }
    }
}

fn percent(opacity: f32) -> u32 {
    (opacity.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// 0.55 rather than 0.550000011920929 in the file.
fn two_decimals(x: f32) -> f64 {
    format!("{x:.2}").parse().unwrap_or(f64::from(x))
}

/// A small sample "screenshot" with the shadow as it will be saved, at 1:1.
fn preview(shadow: &ShadowCfg) -> widget::image::Handle {
    let img = shadow.apply(sample(), 1.0);
    widget::image::Handle::from_rgba(img.width, img.height, img.data)
}

/// A light window with a title bar and a few lines of "text".
fn sample() -> Rgba {
    use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};
    let (w, h) = (180u32, 108u32);
    let mut pm = Pixmap::new(w, h).expect("pixmap");
    pm.fill(Color::WHITE);
    let mut paint = Paint::default();
    let mut rect = |x: f32, y: f32, rw: f32, rh: f32, rgb: (u8, u8, u8)| {
        paint.set_color_rgba8(rgb.0, rgb.1, rgb.2, 255);
        if let Some(r) = Rect::from_xywh(x, y, rw, rh) {
            pm.fill_rect(r, &paint, Transform::identity(), None);
        }
    };
    rect(0.0, 0.0, w as f32, 22.0, (0x3a, 0x3f, 0x4b));
    for (i, len) in [120.0, 148.0, 96.0, 130.0].into_iter().enumerate() {
        rect(16.0, 34.0 + i as f32 * 17.0, len, 8.0, (0xc9, 0xcd, 0xd6));
    }
    // An annotation, for flavour.
    rect(120.0, 62.0, 44.0, 32.0, (0xe5, 0x39, 0x35));
    rect(123.0, 65.0, 38.0, 26.0, (0xff, 0xff, 0xff));
    Rgba { width: w, height: h, data: crate::render::rgba_from_pixmap(&pm) }
}

impl cosmic::Application for Window {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Msg;
    const APP_ID: &'static str = "dev.snapmark.Snapmark";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, _flags: ()) -> (Self, Task<Msg>) {
        core.window.show_maximize = false;
        let mut w = Window {
            core,
            shown: Config::default(),
            saved: Config::default(),
            hotkey_text: String::new(),
            warnings: Vec::new(),
            error: None,
            preview: preview(&ShadowCfg::default()),
        };
        w.load();
        w.set_header_title("Snapmark Settings".into());
        let title = match w.core.main_window_id() {
            Some(id) => w.set_window_title("Snapmark Settings".into(), id),
            None => Task::none(),
        };
        // macOS: a process started from the menu bar doesn't come to the front by itself.
        #[cfg(target_os = "macos")]
        let title = match w.core.main_window_id() {
            Some(id) => title.chain(
                cosmic::iced::window::run_with_handle(id, |_| crate::platform::macos::overlay::bring_to_front())
                    .discard(),
            ),
            None => title,
        };
        (w, title)
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::SaveDir(s) => {
                let s = s.trim().to_string();
                self.shown.save_dir = (!s.is_empty()).then_some(s);
                self.save();
            }
            Msg::LeftHanded(on) => {
                self.shown.left_handed = on;
                self.save();
            }
            #[cfg(not(target_os = "linux"))]
            Msg::Hotkey(s) => {
                if let Ok(spec) = parse_hotkey(&s) {
                    self.shown.hotkey = spec;
                    self.save();
                }
                self.hotkey_text = s;
            }
            #[cfg(target_os = "linux")]
            Msg::Hotkey(_) => {}
            Msg::ShadowOn(on) => {
                self.shown.shadow.enabled = on;
                self.shadow_changed();
                self.save();
            }
            Msg::Radius(r) => {
                self.shown.shadow.radius = r;
                self.shadow_changed();
            }
            Msg::Offset(o) => {
                self.shown.shadow.offset_y = o;
                self.shadow_changed();
            }
            Msg::Opacity(p) => {
                self.shown.shadow.opacity = p as f32 / 100.0;
                self.shadow_changed();
            }
            Msg::Commit => self.save(),
            Msg::EditFile => config::open_in_editor(),
            Msg::Reload => self.load(),
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Msg> {
        self.view_window()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(file: &str, f: impl FnOnce(&mut Config)) -> String {
        let (old, warnings) = Config::parse(file);
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut new = old.clone();
        f(&mut new);
        let mut doc: toml_edit::DocumentMut = file.parse().unwrap();
        write_changes(&mut doc, &new, &old);
        let out = doc.to_string();
        assert_eq!(Config::parse(&out).0, new, "{out}");
        out
    }

    #[test]
    fn edits_keep_comments_and_other_settings() {
        let file = "# mine\nsave_dir = \"~/Shots\" # here\n\n[keys]\ncopy_save = \"Space\"\n\n[shadow]\nradius = 30\n";
        let out = changed(file, |c| {
            c.left_handed = true;
            c.shadow.opacity = 0.3;
        });
        assert!(out.starts_with("# mine\nsave_dir = \"~/Shots\" # here\n"), "{out}");
        assert!(out.contains("copy_save = \"Space\""), "{out}");
        assert!(out.contains("opacity = 0.3\n"), "{out}");
    }

    #[test]
    fn a_default_value_is_removed_not_written() {
        let out = changed("left_handed = true\n[shadow]\nradius = 30\n", |c| {
            c.left_handed = false;
            c.shadow.radius = ShadowCfg::default().radius;
        });
        assert!(!out.contains("left_handed") && !out.contains("radius"), "{out}");
    }

    #[test]
    fn an_empty_file_gets_just_the_change() {
        let out = changed("", |c| c.shadow.enabled = false);
        assert_eq!(out.trim(), "[shadow]\nenabled = false");
        let out = changed("", |c| c.save_dir = Some("/tmp/x".into()));
        assert_eq!(out.trim(), "save_dir = \"/tmp/x\"");
    }

    #[test]
    fn an_inline_shadow_table_is_edited_in_place() {
        let out = changed("shadow = { radius = 5 }\n", |c| c.shadow.offset_y = 2);
        assert!(out.contains("offset_y = 2") && out.contains("radius = 5"), "{out}");
    }

    #[test]
    fn opacity_is_written_short() {
        assert_eq!(two_decimals(0.55), 0.55);
        assert_eq!(percent(0.55), 55);
    }

    #[test]
    fn preview_has_a_shadow_margin() {
        let s = ShadowCfg::default();
        let p = s.apply(sample(), 1.0);
        assert!(p.width > 180 && p.height > 108);
        let off = ShadowCfg { enabled: false, ..s }.apply(sample(), 1.0);
        assert_eq!((off.width, off.height), (180, 108));
    }
}
