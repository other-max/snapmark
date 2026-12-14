//! Single-key shortcuts, by physical key position so they stay under the same fingers
//! on any layout. The default set sits on the left half of the keyboard, leaving the
//! right hand on the mouse. `left_handed = true` mirrors it onto the right half, and
//! a `[keys]` table in the config can rebind any of them.

use std::collections::BTreeMap;

use cosmic::iced::keyboard::Key;
use cosmic::iced::keyboard::key::{Code, Named, Physical};

use crate::tools::{TOOLS, Tool};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Tool(Tool),
    Smaller,
    Bigger,
    NextColor,
    PrevColor,
    StepDown,
    StepUp,
    Delete,
    /// Copy to the clipboard only.
    Copy,
    /// Save a file and copy.
    CopySave,
}

/// Ctrl shortcuts that have a mirrored twin for left-handed use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CtrlAction {
    Undo,
    Redo,
    Copy,
    Save,
}

/// A key position plus whether Shift is held.
pub type Chord = (Code, bool);

/// Single-key shortcuts besides the tools (whose keys are in `tools::TOOLS`):
/// (config name, action, default left-hand key, needs Shift).
const OTHER: [(&str, Action, Code, bool); 9] = [
    ("smaller", Action::Smaller, Code::KeyD, false),
    ("bigger", Action::Bigger, Code::KeyF, false),
    ("next_color", Action::NextColor, Code::KeyR, false),
    ("prev_color", Action::PrevColor, Code::KeyR, true),
    ("step_down", Action::StepDown, Code::KeyQ, false),
    ("step_up", Action::StepUp, Code::KeyW, false),
    ("delete", Action::Delete, Code::KeyG, false),
    ("copy", Action::Copy, Code::KeyZ, false),
    ("copy_save", Action::CopySave, Code::KeyZ, true),
];

/// Every single-key shortcut: (config name, action, default left-hand key, needs Shift).
fn defaults() -> Vec<(&'static str, Action, Code, bool)> {
    TOOLS.iter().map(|t| (t.name, Action::Tool(t.tool), t.key, false)).chain(OTHER).collect()
}

/// Ctrl+key shortcuts, left-hand layout: these are the usual ones and always work.
const LEFT_CTRL: [(CtrlAction, Code, bool); 4] = [
    (CtrlAction::Undo, Code::KeyZ, false),
    (CtrlAction::Redo, Code::KeyZ, true),
    (CtrlAction::Copy, Code::KeyC, false),
    (CtrlAction::Save, Code::KeyS, false),
];

/// The same key position on the other half of a QWERTY-shaped keyboard.
pub fn mirror(c: Code) -> Code {
    use Code::*;
    const PAIRS: [(Code, Code); 15] = [
        (KeyQ, KeyP),
        (KeyW, KeyO),
        (KeyE, KeyI),
        (KeyR, KeyU),
        (KeyT, KeyY),
        (KeyA, Semicolon),
        (KeyS, KeyL),
        (KeyD, KeyK),
        (KeyF, KeyJ),
        (KeyG, KeyH),
        (KeyZ, Slash),
        (KeyX, Period),
        (KeyC, Comma),
        (KeyV, KeyM),
        (KeyB, KeyN),
    ];
    PAIRS
        .iter()
        .find_map(|&(a, b)| {
            if a == c {
                Some(b)
            } else if b == c {
                Some(a)
            } else {
                None
            }
        })
        .unwrap_or(c)
}

/// Linux evdev key numbers 0..=88, as key codes (None where there is no key we name).
const EVDEV: [Option<Code>; 89] = {
    use Code::*;
    [
        None,
        Some(Escape),
        Some(Digit1),
        Some(Digit2),
        Some(Digit3),
        Some(Digit4),
        Some(Digit5),
        Some(Digit6),
        Some(Digit7),
        Some(Digit8),
        Some(Digit9),
        Some(Digit0),
        Some(Minus),
        Some(Equal),
        Some(Backspace),
        Some(Tab),
        Some(KeyQ),
        Some(KeyW),
        Some(KeyE),
        Some(KeyR),
        Some(KeyT),
        Some(KeyY),
        Some(KeyU),
        Some(KeyI),
        Some(KeyO),
        Some(KeyP),
        Some(BracketLeft),
        Some(BracketRight),
        Some(Enter),
        Some(ControlLeft),
        Some(KeyA),
        Some(KeyS),
        Some(KeyD),
        Some(KeyF),
        Some(KeyG),
        Some(KeyH),
        Some(KeyJ),
        Some(KeyK),
        Some(KeyL),
        Some(Semicolon),
        Some(Quote),
        Some(Backquote),
        Some(ShiftLeft),
        Some(Backslash),
        Some(KeyZ),
        Some(KeyX),
        Some(KeyC),
        Some(KeyV),
        Some(KeyB),
        Some(KeyN),
        Some(KeyM),
        Some(Comma),
        Some(Period),
        Some(Slash),
        Some(ShiftRight),
        Some(NumpadMultiply),
        Some(AltLeft),
        Some(Space),
        Some(CapsLock),
        Some(F1),
        Some(F2),
        Some(F3),
        Some(F4),
        Some(F5),
        Some(F6),
        Some(F7),
        Some(F8),
        Some(F9),
        Some(F10),
        Some(NumLock),
        Some(ScrollLock),
        Some(Numpad7),
        Some(Numpad8),
        Some(Numpad9),
        Some(NumpadSubtract),
        Some(Numpad4),
        Some(Numpad5),
        Some(Numpad6),
        Some(NumpadAdd),
        Some(Numpad1),
        Some(Numpad2),
        Some(Numpad3),
        Some(Numpad0),
        Some(NumpadDecimal),
        None,
        None,
        Some(IntlBackslash),
        Some(F11),
        Some(F12),
    ]
};

/// The code 8 evdev numbers higher, where the key code arrived 8 too low.
fn up8(c: Code) -> Option<Code> {
    let i = EVDEV.iter().position(|x| *x == Some(c))?;
    EVDEV.get(i + 8).copied().flatten()
}

const MODIFIER_CODES: [Code; 5] = [Code::ShiftLeft, Code::ShiftRight, Code::ControlLeft, Code::AltLeft, Code::AltRight];

/// Puts physical key codes back where they belong.
///
/// libcosmic's Wayland backend takes 8 off key numbers that smithay-client-toolkit has
/// already given without the X11 offset, so every key arrives 8 evdev numbers low: V reads
/// as `;`, A as U, and Shift as G. The modifier keys say which case we're in (their
/// logical name is never wrong), and so do Space, Enter, Tab, Backspace and Escape, so if
/// libcosmic gets fixed this stops correcting at the first such key.
///
/// Seen with libcosmic b713738 (pinned in Cargo.toml). Not yet reported upstream; once it
/// is, link the issue here, and drop this when a fixed libcosmic is pinned.
#[derive(Clone, Debug)]
pub struct PhysicalFix {
    low_by_8: bool,
}

#[allow(clippy::derivable_impls)] // derivable on macOS only, where cfg! is false
impl Default for PhysicalFix {
    fn default() -> Self {
        // The bug is in the Wayland path only; macOS goes through winit, which is right.
        PhysicalFix { low_by_8: cfg!(target_os = "linux") }
    }
}

impl PhysicalFix {
    pub fn apply(&mut self, key: &Key, k: Physical) -> Physical {
        // Keys whose name says where they are on any layout.
        let truth: &[Code] = match key {
            Key::Named(Named::Shift | Named::Control | Named::Alt) => &MODIFIER_CODES,
            Key::Character(s) if s.as_str() == " " => &[Code::Space],
            Key::Named(Named::Enter) => &[Code::Enter],
            Key::Named(Named::Tab) => &[Code::Tab],
            Key::Named(Named::Backspace) => &[Code::Backspace],
            Key::Named(Named::Escape) => &[Code::Escape],
            _ => &[],
        };
        if !truth.is_empty() {
            match k {
                Physical::Code(c) if truth.contains(&c) => self.low_by_8 = false,
                Physical::Code(c) if up8(c).is_some_and(|u| truth.contains(&u)) => self.low_by_8 = true,
                // Escape is evdev 1: taking 8 off leaves nothing to name it by.
                Physical::Unidentified(_) if truth == [Code::Escape] => self.low_by_8 = true,
                _ => {}
            }
        }
        let Physical::Code(c) = k else { return k };
        if !self.low_by_8 {
            return k;
        }
        up8(c).map_or(k, Physical::Code)
    }
}

fn code_of(k: &Physical) -> Option<Code> {
    match k {
        Physical::Code(c) => Some(*c),
        Physical::Unidentified(_) => None,
    }
}

/// How the Ctrl-style modifier is written in tooltips: Cmd on macOS.
#[cfg(target_os = "macos")]
const CMD: &str = "Cmd+";
#[cfg(not(target_os = "macos"))]
const CMD: &str = "Ctrl+";

/// Key names accepted in the config, and shown in tooltips.
const NAMES: [(&str, Code); 61] = {
    use Code::*;
    [
        ("A", KeyA),
        ("B", KeyB),
        ("C", KeyC),
        ("D", KeyD),
        ("E", KeyE),
        ("F", KeyF),
        ("G", KeyG),
        ("H", KeyH),
        ("I", KeyI),
        ("J", KeyJ),
        ("K", KeyK),
        ("L", KeyL),
        ("M", KeyM),
        ("N", KeyN),
        ("O", KeyO),
        ("P", KeyP),
        ("Q", KeyQ),
        ("R", KeyR),
        ("S", KeyS),
        ("T", KeyT),
        ("U", KeyU),
        ("V", KeyV),
        ("W", KeyW),
        ("X", KeyX),
        ("Y", KeyY),
        ("Z", KeyZ),
        ("0", Digit0),
        ("1", Digit1),
        ("2", Digit2),
        ("3", Digit3),
        ("4", Digit4),
        ("5", Digit5),
        ("6", Digit6),
        ("7", Digit7),
        ("8", Digit8),
        ("9", Digit9),
        (";", Semicolon),
        ("/", Slash),
        (".", Period),
        (",", Comma),
        ("'", Quote),
        ("[", BracketLeft),
        ("]", BracketRight),
        ("-", Minus),
        ("=", Equal),
        ("`", Backquote),
        ("\\", Backslash),
        ("Space", Space),
        ("Tab", Tab),
        ("F1", F1),
        ("F2", F2),
        ("F3", F3),
        ("F4", F4),
        ("F5", F5),
        ("F6", F6),
        ("F7", F7),
        ("F8", F8),
        ("F9", F9),
        ("F10", F10),
        ("F11", F11),
        ("F12", F12),
    ]
};

fn code_label(c: Code) -> String {
    NAMES.iter().find(|(_, x)| *x == c).map_or_else(|| format!("{c:?}"), |(n, _)| n.to_string())
}

/// Parses "A", "shift+r", "Space", ";" and so on. Key names are case-insensitive.
pub fn parse_chord(s: &str) -> Option<Chord> {
    let s = s.trim();
    let (shift, key) = match s.rsplit_once('+') {
        Some((m, k)) if m.trim().eq_ignore_ascii_case("shift") && !k.trim().is_empty() => (true, k.trim()),
        Some(_) => return None,
        None => (false, s),
    };
    NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)).map(|(_, c)| (*c, shift))
}

fn chord_label((c, shift): Chord) -> String {
    let k = code_label(c);
    if shift { format!("Shift+{k}") } else { k }
}

/// The active single-key bindings.
#[derive(Clone, Debug)]
pub struct Keymap {
    binds: Vec<(Action, Chord)>,
    left_handed: bool,
}

impl Keymap {
    /// The defaults (mirrored when left-handed), then each `[keys]` entry from the
    /// config. A rebound key is taken away from whatever action had it before.
    /// Returns the keymap and a warning for each entry it couldn't use.
    pub fn new(left_handed: bool, overrides: &BTreeMap<String, String>) -> (Keymap, Vec<String>) {
        let defaults = defaults();
        let mut binds: Vec<(Action, Chord)> =
            defaults.iter().map(|&(_, a, c, s)| (a, (if left_handed { mirror(c) } else { c }, s))).collect();
        let mut warnings = Vec::new();
        for (name, key) in overrides {
            let Some(&(_, action, _, _)) = defaults.iter().find(|d| d.0 == name) else {
                warnings.push(format!("unknown action \"{name}\" in [keys]"));
                continue;
            };
            let Some(chord) = parse_chord(key) else {
                warnings.push(format!("can't read key \"{key}\" for {name} in [keys]"));
                continue;
            };
            binds.retain(|(a, c)| *a != action && *c != chord);
            binds.push((action, chord));
        }
        (Keymap { binds, left_handed }, warnings)
    }

    /// The single-key action for a press (no Ctrl/Alt/Super held).
    pub fn action(&self, k: &Physical, shift: bool) -> Option<Action> {
        let c = code_of(k)?;
        self.binds.iter().find(|(_, ch)| *ch == (c, shift)).map(|(a, _)| *a)
    }

    /// Key name for a tooltip, e.g. "A" or "Shift+R"; "none" if unbound.
    pub fn label(&self, a: Action) -> String {
        self.binds.iter().find(|(x, _)| *x == a).map_or_else(|| "none".into(), |(_, c)| chord_label(*c))
    }

    /// The mirrored Ctrl shortcut for a press with Ctrl held. Only in left-handed mode:
    /// the usual Ctrl+Z/C/S are matched by character elsewhere and work in both modes.
    pub fn ctrl_action(&self, k: &Physical, shift: bool) -> Option<CtrlAction> {
        if !self.left_handed {
            return None;
        }
        let c = code_of(k)?;
        LEFT_CTRL.iter().find(|(_, key, s)| mirror(*key) == c && *s == shift).map(|(a, _, _)| *a)
    }

    /// Tooltip text for a Ctrl shortcut: the usual key, plus its mirror when left-handed.
    pub fn ctrl_label(&self, a: CtrlAction) -> String {
        let Some((_, c, shift)) = LEFT_CTRL.iter().find(|(x, _, _)| *x == a) else { return String::new() };
        let fmt = |c: Code| format!("{CMD}{}{}", if *shift { "Shift+" } else { "" }, code_label(c));
        if self.left_handed { format!("{} or {}", fmt(*c), fmt(mirror(*c))) } else { fmt(*c) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: Code) -> Physical {
        Physical::Code(c)
    }

    fn map(lh: bool, pairs: &[(&str, &str)]) -> (Keymap, Vec<String>) {
        let o = pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        Keymap::new(lh, &o)
    }

    #[test]
    fn left_layout_is_on_the_left_half() {
        use Code::*;
        let left = [KeyQ, KeyW, KeyE, KeyR, KeyT, KeyA, KeyS, KeyD, KeyF, KeyG, KeyZ, KeyX, KeyC, KeyV, KeyB];
        let codes = defaults().into_iter().map(|d| d.2).chain(LEFT_CTRL.iter().map(|b| b.1));
        for c in codes {
            assert!(left.contains(&c), "{c:?} is not a left-hand key");
        }
    }

    #[test]
    fn no_duplicate_defaults() {
        let all = defaults();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert!(!(a.2 == b.2 && a.3 == b.3), "{} and {} share a key", a.0, b.0);
            }
        }
    }

    #[test]
    fn mirror_round_trips_and_switches_hands() {
        let (right, _) = map(false, &[]);
        let (left, _) = map(true, &[]);
        assert_eq!(right.action(&k(Code::KeyA), false), Some(Action::Tool(Tool::Arrow)));
        assert_eq!(left.action(&k(Code::KeyA), false), None);
        assert_eq!(left.action(&k(Code::Semicolon), false), Some(Action::Tool(Tool::Arrow)));
        assert_eq!(left.action(&k(Code::KeyU), true), Some(Action::PrevColor));
        assert_eq!(right.action(&k(Code::KeyZ), false), Some(Action::Copy));
        assert_eq!(right.action(&k(Code::KeyZ), true), Some(Action::CopySave));
        assert_eq!(left.action(&k(Code::Slash), true), Some(Action::CopySave));
        assert_eq!(left.ctrl_action(&k(Code::Slash), true), Some(CtrlAction::Redo));
        assert_eq!(right.ctrl_action(&k(Code::Slash), true), None);
        for d in defaults() {
            assert_eq!(mirror(mirror(d.2)), d.2);
            assert_ne!(mirror(d.2), d.2);
        }
        assert_eq!(left.label(Action::PrevColor), "Shift+U");
        assert_eq!(left.label(Action::Tool(Tool::Arrow)), ";");
        assert_eq!(left.ctrl_label(CtrlAction::Undo), format!("{CMD}Z or {CMD}/"));
    }

    #[test]
    fn config_rebinds_keys() {
        let (m, warn) = map(false, &[("copy_save", "space"), ("arrow", "Shift+A"), ("line", "a")]);
        assert!(warn.is_empty());
        assert_eq!(m.action(&k(Code::Space), false), Some(Action::CopySave));
        assert_eq!(m.action(&k(Code::KeyZ), true), None);
        assert_eq!(m.action(&k(Code::KeyA), true), Some(Action::Tool(Tool::Arrow)));
        assert_eq!(m.action(&k(Code::KeyA), false), Some(Action::Tool(Tool::Line)));
        assert_eq!(m.action(&k(Code::KeyS), false), None);
        assert_eq!(m.label(Action::CopySave), "Space");
        assert_eq!(m.label(Action::Tool(Tool::Arrow)), "Shift+A");
    }

    #[test]
    fn config_steals_a_key_from_another_action() {
        let (m, _) = map(false, &[("delete", "X")]);
        assert_eq!(m.action(&k(Code::KeyX), false), Some(Action::Delete));
        assert_eq!(m.label(Action::Tool(Tool::XBox)), "none");
        assert_eq!(m.action(&k(Code::KeyG), false), None);
    }

    #[test]
    fn bad_entries_warn_and_keep_defaults() {
        let (m, warn) = map(false, &[("arow", "A"), ("text", "Ctrl+T"), ("emoji", "Hyper")]);
        assert_eq!(warn.len(), 3);
        assert_eq!(m.label(Action::Tool(Tool::Text)), "T");
        assert_eq!(m.label(Action::Tool(Tool::Emoji)), "E");
    }

    #[test]
    fn undoes_libcosmic_off_by_8() {
        let mut f = PhysicalFix { low_by_8: true };
        let ch = |s: &str| Key::Character(s.into());
        // V (evdev 47) arrives as ; (39), Shift (42) as G (34), A (30) as U (22).
        assert_eq!(f.apply(&ch("v"), k(Code::Semicolon)), k(Code::KeyV));
        assert_eq!(f.apply(&Key::Named(Named::Shift), k(Code::KeyG)), k(Code::ShiftLeft));
        assert_eq!(f.apply(&ch("a"), k(Code::KeyU)), k(Code::KeyA));
        assert_eq!(f.apply(&ch("z"), k(Code::KeyJ)), k(Code::KeyZ));
        // A correct Shift code means the backend is fixed: stop correcting.
        assert_eq!(f.apply(&Key::Named(Named::Shift), k(Code::ShiftLeft)), k(Code::ShiftLeft));
        assert_eq!(f.apply(&ch("v"), k(Code::KeyV)), k(Code::KeyV));
        // And a wrong one turns it back on.
        f.apply(&Key::Named(Named::Control), k(Code::KeyY));
        assert_eq!(f.apply(&ch("s"), k(Code::KeyI)), k(Code::KeyS));
        // Space, Enter and Escape also tell, so a fixed backend is noticed without a modifier.
        let mut g = PhysicalFix { low_by_8: true };
        g.apply(&ch(" "), k(Code::Space));
        assert_eq!(g.apply(&ch("v"), k(Code::KeyV)), k(Code::KeyV));
        g.apply(&Key::Named(Named::Enter), k(Code::KeyT));
        assert_eq!(g.apply(&ch("v"), k(Code::Semicolon)), k(Code::KeyV));
        g.low_by_8 = false;
        g.apply(&Key::Named(Named::Escape), Physical::Unidentified(cosmic::iced::keyboard::key::NativeCode::Xkb(0)));
        assert_eq!(g.apply(&ch("v"), k(Code::Semicolon)), k(Code::KeyV));
        // Every default key survives the round trip.
        for c in defaults().iter().flat_map(|d| [d.2, mirror(d.2)]) {
            let low = EVDEV[EVDEV.iter().position(|x| *x == Some(c)).unwrap() - 8].unwrap();
            assert_eq!(f.apply(&ch("x"), k(low)), k(c));
        }
    }

    #[test]
    fn parses_key_names() {
        assert_eq!(parse_chord("a"), Some((Code::KeyA, false)));
        assert_eq!(parse_chord(" Shift + ; "), Some((Code::Semicolon, true)));
        assert_eq!(parse_chord("f5"), Some((Code::F5, false)));
        assert_eq!(parse_chord("Ctrl+A"), None);
        assert_eq!(parse_chord(""), None);
    }
}
